//! Playing an item: Jellyfin playback info -> mpv, progress reporting, skip segments,
//! track and sound panels, next episode.

use crate::app::{App, format_time};
use crate::data::Media;
use crate::nav::Nav;
use crate::mpris::MprisUpdate;
use crate::{ChoiceVm, PlayerState, Screen};
use jellyfin_client::{MediaSegment, PlaybackInfo, PlaybackOptions, PlaybackReport, SegmentType, Source, seconds_to_ticks};
use player::{AudioPreset, TrackKind};
use slint::{ComponentHandle, SharedString};
use std::time::{Duration, Instant};

/// Highest app volume (mpv allows boosting above 100%).
const MAX_VOLUME: f64 = 130.0;
/// Volume change per wheel notch, in percent.
const VOLUME_STEP: f64 = 5.0;

const REPORT_EVERY: Duration = Duration::from_secs(10);
const OVERLAY_HIDE_AFTER: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Audio,
    Subtitles,
    Sound,
    /// Sliders for the Custom sound preset.
    Custom,
    /// Speed, timing, aspect, zoom, and links to the lists below.
    More,
    Chapters,
    Versions,
    Quality,
    SubtitleSearch,
}

/// Rows of the TV's Custom panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum CustomRow {
    Profile,
    Bypass,
    Control(usize),
    NewProfile,
    BindOutput,
    DeleteProfile,
    Reset,
    Done,
}

pub struct PlaybackData {
    pub media: Media,
    pub info: Option<PlaybackInfo>,
    /// Item ids to play after this one (rest of the season).
    pub queue: Vec<String>,
    pub start_at: f64,
    /// The URL was handed to mpv (only once the video output exists).
    pub sent_to_mpv: bool,
    pub loaded: bool,
    pub reported_start: bool,
    pub subs_added: bool,
    pub last_report: Instant,
    pub segments: Vec<MediaSegment>,
    pub overlay: bool,
    pub zone: i32,
    pub index: i32,
    pub panel: Option<Panel>,
    pub panel_focus: i32,
    pub controls: Vec<&'static str>,
    pub osd_until: Option<Instant>,
    pub preset_key: String,
    pub ending: bool,
    /// Version (media source) asked for; None for the server's default.
    pub version: Option<String>,
    /// Up next / still watching card.
    pub prompt: Option<crate::screens::upnext::Prompt>,
    /// The viewer turned Up next down for this episode.
    pub upnext_cancelled: bool,
    /// Start times of segments already skipped automatically.
    pub auto_skipped: Vec<f64>,
    /// Loudness readings, for learning the show's level and the Sound panel's meter.
    pub loudness: crate::screens::loudness::LoudnessLog,
    /// Seconds of intros, recaps and credits skipped in this episode.
    pub skipped: f64,
    /// Presets being compared on the current scene.
    pub compare: Option<crate::screens::compare::Compare>,
}

fn segment_label(kind: SegmentType) -> Option<&'static str> {
    match kind {
        SegmentType::Intro => Some("Skip intro"),
        SegmentType::Recap => Some("Skip recap"),
        SegmentType::Outro => Some("Skip credits"),
        SegmentType::Preview => Some("Skip preview"),
        SegmentType::Commercial => Some("Skip ad"),
        _ => None,
    }
}

pub fn preset_description(p: AudioPreset) -> &'static str {
    match p {
        AudioPreset::Off => "Original mix",
        AudioPreset::Normalize => "Evens out loudness between scenes",
        AudioPreset::Night => "Loud scenes quieter, quiet voices louder",
        AudioPreset::DialogBoost => "Clearer voices, quieter effects",
        AudioPreset::Custom(_) => "Your own chain: leveller, compressor, EQ, stereo",
    }
}

impl App {
    /// Starts playing `m` (an episode, movie, video). `resume` continues from the saved
    /// position. `queue` holds the ids to play next.
    pub fn play_media(&mut self, m: &Media, resume: bool, queue: Vec<String>) {
        self.play_media_from(m, if resume { m.resume } else { 0.0 }, queue, None);
    }

    /// Plays a web video (an online trailer) through mpv and yt-dlp. Nothing is reported to
    /// the server.
    pub fn play_web(&mut self, url: &str, title: &str) {
        let m = Media { id: format!("web:{url}"), name: title.to_string(), kind: "Web".into(), ..Default::default() };
        if let Some(old) = self.playback.take() {
            self.report_stopped(&old);
        }
        self.play_media_from(&m, 0.0, Vec::new(), None);
        if let Some(pb) = self.playback.as_mut() {
            pb.info = Some(jellyfin_client::PlaybackInfo {
                item_id: m.id.clone(),
                play_session_id: None,
                media_source: Default::default(),
                url: url.to_string(),
                play_method: jellyfin_client::PlayMethod::DirectPlay,
                versions: Vec::new(),
            });
        }
    }

    /// Plays `m` from `start_at` seconds; `version` picks a media source.
    pub fn play_media_from(&mut self, m: &Media, start_at: f64, queue: Vec<String>, version: Option<String>) {
        let Some(client) = self.client.clone() else { return };
        // An episode with nothing after it: the rest of its show follows. Not after a
        // playlist's other items, which end where the playlist does.
        let queued_after = self.queued_after.take();
        // Started from an Episodes-by-theme list: the rest of the list follows.
        let queue = if queue.is_empty() && queued_after.is_none() { self.theme_queue_after(&m.id) } else { queue };
        if queue.is_empty()
            && m.kind == "Episode"
            && queued_after.is_none_or(|prev| prev.is_some() && prev == m.series_id)
        {
            self.queue_rest_of_series(m);
        }
        // A version or quality change continues the same item with the same settings.
        let mut same_item = false;
        if let Some(old) = self.playback.take() {
            same_item = old.media.id == m.id;
            self.report_stopped(&old);
        }
        if !same_item {
            self.reset_per_file_options();
        }
        // The output may have changed since (a soundbar switched on): its own lip sync.
        self.refresh_audio_output();
        // Sound preset: remembered for the series/movie, else the default.
        let preset_key = m.series_id.clone().unwrap_or_else(|| m.id.clone());
        self.sound_bypass = None;
        let remembered = self
            .settings
            .audio_presets
            .get(&preset_key)
            .filter(|_| self.settings.remember_audio_preset)
            .cloned()
            .unwrap_or_else(|| self.settings.default_audio_preset.clone());
        let preset = self.take_remembered_preset(&remembered).unwrap_or_default();
        // What's known of the show's loudness, so a preset starts near the right level.
        self.player.set_typical_loudness(self.settings.loudness.get(&preset_key).map(|l| l.lufs));
        // Levelling first, so the chain is built once.
        let _ = self.player.set_level_gain(self.show_level_gain(&preset_key));
        if let Err(e) = self.player.set_audio_preset(preset) {
            eprintln!("audio preset: {e}");
        }
        // Volume: remembered for the series/movie, else full.
        let volume = self.settings.volumes.get(&preset_key).copied().filter(|_| self.settings.remember_volume).unwrap_or(100.0);
        let _ = self.player.set_volume(volume);
        self.playback = Some(PlaybackData {
            media: m.clone(),
            info: None,
            queue,
            start_at,
            sent_to_mpv: false,
            loaded: false,
            reported_start: false,
            subs_added: false,
            last_report: Instant::now(),
            segments: Vec::new(),
            overlay: true,
            zone: 1,
            index: 0,
            panel: None,
            panel_focus: 0,
            controls: Vec::new(),
            osd_until: None,
            preset_key,
            ending: false,
            version: version.clone(),
            prompt: None,
            upnext_cancelled: false,
            auto_skipped: Vec::new(),
            loudness: Default::default(),
            compare: None,
            skipped: 0.0,
        });
        self.last_activity = Instant::now();
        if self.screen != Screen::Player {
            self.show(Screen::Player, true);
        } else {
            self.generation += 1;
        }
        if let Some(ui) = self.ui() {
            let p = ui.global::<PlayerState>();
            p.set_title(m.wide_title().into());
            p.set_subtitle(if m.is_episode() { m.wide_subtitle() } else { m.meta_line() }.into());
            p.set_position(start_at as f32);
            p.set_duration(m.runtime.unwrap_or(0.0) as f32);
            p.set_buffering(true);
            p.set_skip_label(SharedString::new());
            p.set_osd(SharedString::new());
        }
        self.sync_player_controls();

        if m.kind == "Web" {
            return;
        }
        let id = m.id.clone();
        let mbps = self.settings.playback.max_bitrate_mbps;
        let opts = PlaybackOptions {
            start_ticks: Some(seconds_to_ticks(start_at)),
            media_source_id: version,
            max_streaming_bitrate: (mbps > 0).then_some(i64::from(mbps) * 1_000_000),
            ..Default::default()
        };
        self.spawn_for_screen(
            async move {
                let (info, segments) = tokio::join!(client.playback_info(&id, opts), client.media_segments(&id));
                (info, segments.unwrap_or_default())
            },
            move |app, (info, segments)| {
                let Some(pb) = app.playback.as_mut() else { return };
                match info {
                    Ok(info) => {
                        pb.segments = segments;
                        let ms_id = info.media_source.id.clone().unwrap_or_else(|| info.item_id.clone());
                        let item_id = info.item_id.clone();
                        pb.info = Some(info);
                        app.load_trickplay(item_id, ms_id);
                        app.player_tick();
                    }
                    Err(e) => {
                        app.notify(format!("Can't play: {e}"));
                        app.playback = None;
                        app.back();
                    }
                }
            },
        );
    }

    fn report(&self, pb: &PlaybackData, kind: u8) {
        if pb.media.kind == "Web" {
            return;
        }
        let (Some(client), Some(info)) = (self.client.clone(), pb.info.as_ref()) else { return };
        let st = self.player.state();
        let r = PlaybackReport {
            item_id: pb.media.id.clone(),
            media_source_id: info.media_source.id.clone(),
            play_session_id: info.play_session_id.clone(),
            position_ticks: seconds_to_ticks(st.position),
            is_paused: st.paused,
            is_muted: st.muted,
            volume_level: Some(st.volume.round() as i32),
            play_method: info.play_method,
            ..Default::default()
        };
        self.rt.spawn(async move {
            let res = match kind {
                0 => client.report_start(&r).await,
                1 => client.report_progress(&r).await,
                _ => client.report_stopped(&r).await,
            };
            if let Err(e) = res {
                eprintln!("playback report: {e}");
            }
        });
    }

    fn report_stopped(&mut self, pb: &PlaybackData) {
        if pb.reported_start {
            self.report(pb, 2);
        }
        self.learn_loudness(pb);
        if pb.skipped > 0.0 {
            let season = pb.media.season_id.clone().unwrap_or_else(|| pb.media.id.clone());
            self.stats.add_skipped(&season, pb.skipped);
            self.stats.save();
        }
        // Keeps a volume set during playback.
        if self.settings.volumes.contains_key(&pb.preset_key) {
            self.save_settings();
        }
    }

    fn mpris_send(&self, u: MprisUpdate) {
        if let Some(tx) = &self.mpris {
            let _ = tx.send(u);
        }
    }

    fn mpris_track(&mut self, duration: f64) {
        let Some(pb) = self.playback.as_ref() else { return };
        let m = &pb.media;
        let art = match (&self.client, &m.primary) {
            (Some(c), Some((id, tag))) => Some(c.image_url(id, jellyfin_client::ImageType::Primary, Some(tag), 400)),
            _ => None,
        };
        let u = MprisUpdate::Track {
            id: m.id.clone(),
            title: if m.is_episode() { m.name.clone() } else { m.wide_title() },
            subtitle: if m.is_episode() { format!("{} · {}", m.series_name, m.episode_label.clone().unwrap_or_default()) } else { m.year.map(|y| y.to_string()).unwrap_or_default() },
            duration: if duration > 0.0 { duration } else { m.runtime.unwrap_or(0.0) },
            art,
        };
        self.mpris_last = None;
        self.mpris_send(u);
    }

    /// Sends play state on change, and the position every few seconds.
    fn mpris_status(&mut self, playing: bool, position: f64) {
        let now = (playing, position as i64 / 5);
        if self.mpris_last != Some(now) {
            self.mpris_last = Some(now);
            self.mpris_send(MprisUpdate::Status { playing, position });
        }
    }

    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub fn mpris_set_paused(&mut self, paused: bool) {
        if self.playback.is_some() {
            let _ = self.player.set_pause(paused);
        }
    }

    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub fn mpris_stop(&mut self) {
        if self.playback.is_some() {
            self.stop_playback();
        }
    }

    pub fn mpris_next(&mut self) {
        if self.playback.as_ref().is_some_and(|pb| !pb.queue.is_empty()) {
            self.play_next_in_queue();
        }
    }

    pub fn mpris_seek_by(&mut self, s: f64) {
        if self.playback.is_some() {
            self.seek_by(s);
        }
    }

    pub fn mpris_seek_to(&mut self, s: f64) {
        if self.playback.is_some() {
            let _ = self.player.seek_absolute(s.max(0.0));
            self.mpris_send(MprisUpdate::Seeked(s.max(0.0)));
        }
    }

    /// Sets the app's volume (mpv's, not the system's), shows it, and remembers it for
    /// this show/movie. Used by the wheel, the phone, Jellyfin casting and MPRIS.
    pub fn set_volume(&mut self, percent: f64) {
        let v = percent.clamp(0.0, MAX_VOLUME);
        let st = self.player.state();
        if st.muted && v > st.volume {
            let _ = self.player.set_mute(false);
        }
        if let Err(e) = self.player.set_volume(v) {
            return self.notify(format!("Volume: {e}"));
        }
        if let Some(pb) = self.playback.as_ref()
            && self.settings.remember_volume
        {
            // Saved when playback stops (the wheel sends many small steps).
            self.settings.volumes.insert(pb.preset_key.clone(), v.round());
        }
        self.osd(format!("Volume {}%", v.round() as i64));
        self.push_remote_state();
    }

    /// Mouse wheel / touchpad over the video: one notch (60 px) is 5%.
    pub fn player_wheel(&mut self, delta_px: f32) {
        if self.playback.is_none() {
            return;
        }
        let v = self.player.state().volume + f64::from(delta_px) / 60.0 * VOLUME_STEP;
        self.set_volume(v);
    }

    /// Refresh-rate matching: switch the display for this video's frame rate.
    fn match_refresh_rate(&mut self) {
        if !self.settings.video.match_refresh {
            return;
        }
        let Some(fps) = self.player.get_f64("container-fps").filter(|f| *f > 0.0) else { return };
        self.spawn(
            async move { tokio::task::spawn_blocking(move || crate::display::match_rate(fps)).await },
            move |app, r| match r {
                Ok(Ok(Some(s))) => {
                    app.osd(format!("Display: {} Hz", (s.rate * 1000.0).round() / 1000.0));
                    // Keep the first original mode when episodes follow each other.
                    if app.refresh_switched.is_none() {
                        app.refresh_switched = Some(s);
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(e)) => app.notify(format!("Couldn't match the refresh rate: {e}")),
                Err(e) => eprintln!("refresh rate: {e}"),
            },
        );
    }

    /// Puts the display back after refresh-rate matching.
    pub fn restore_refresh_rate(&mut self) {
        if let Some(s) = self.refresh_switched.take() {
            self.rt.spawn_blocking(move || {
                if let Err(e) = crate::display::restore(&s) {
                    eprintln!("refresh rate restore: {e}");
                }
            });
        }
    }

    /// Stops playback and leaves the player.
    pub fn stop_playback(&mut self) {
        self.restore_refresh_rate();
        self.mpris_send(MprisUpdate::Stopped);
        if let Some(pb) = self.playback.take() {
            self.report_stopped(&pb);
        }
        let _ = self.player.stop();
        self.back();
    }

    /// Fills the queue of an episode that started without one (resumed from Continue
    /// Watching, its own page or the phone) with the episodes after it, across seasons.
    fn queue_rest_of_series(&mut self, m: &Media) {
        let (Some(client), Some(series)) = (self.client.clone(), m.series_id.clone()) else { return };
        let id = m.id.clone();
        self.spawn(async move { client.episodes(&series, None, Source::Network).await }, move |app, r| {
            let Ok(eps) = r else { return };
            let Some(at) = eps.iter().position(|e| e.id == id) else { return };
            if let Some(pb) = app.playback.as_mut().filter(|pb| pb.media.id == id && pb.queue.is_empty()) {
                pb.queue = eps[at + 1..].iter().map(|e| e.id.clone()).collect();
            }
        });
    }

    pub(crate) fn play_next_in_queue(&mut self) {
        let Some(pb) = self.playback.take() else { return };
        self.mpris_send(MprisUpdate::Stopped);
        self.report_stopped(&pb);
        let mut queue = pb.queue;
        if queue.is_empty() {
            let _ = self.player.stop();
            self.restore_refresh_rate();
            if pb.ending {
                self.season_summary(&pb.media);
            }
            return self.back();
        }
        let next = queue.remove(0);
        let Some(client) = self.client.clone() else { return };
        let series = pb.media.series_id.clone();
        self.spawn(async move { client.item(&next, Source::Network).await }, move |app, r| match r {
            Ok(item) => {
                app.queued_after = Some(series);
                app.play_media(&Media::from(&item), false, queue)
            }
            Err(e) => {
                app.notify(format!("Couldn't start the next episode: {e}"));
                let _ = app.player.stop();
                app.back();
            }
        });
    }

    pub fn player_tick(&mut self) {
        if self.screen != Screen::Player {
            return;
        }
        let Some(ui) = self.ui() else { return };
        let st = self.player.state();
        let mut need_controls = false;
        let mut finished = false;
        let mut report_start = false;
        let mut report_progress = false;
        // Hand the URL to mpv once both the stream info and the video output are ready.
        if self.video_ready.get()
            && let Some(pb) = self.playback.as_mut()
            && !pb.sent_to_mpv
            && let Some(url) = pb.info.as_ref().map(|i| i.url.clone())
        {
            pb.sent_to_mpv = true;
            let start = pb.start_at;
            if let Err(e) = self.player.load_at(&url, start) {
                self.notify(format!("Can't play: {e}"));
            }
            return;
        }
        {
            let Some(pb) = self.playback.as_mut() else { return };
            if st.loaded && pb.sent_to_mpv {
                if !pb.loaded {
                    pb.loaded = true;
                    need_controls = true;
                }
                if !pb.reported_start && st.position > 0.0 {
                    pb.reported_start = true;
                    pb.last_report = Instant::now();
                    report_start = true;
                }
                if pb.reported_start && pb.last_report.elapsed() >= REPORT_EVERY {
                    pb.last_report = Instant::now();
                    report_progress = true;
                }
                if st.eof && !pb.ending {
                    pb.ending = true;
                    finished = true;
                }
            }
            // Overlay auto-hide while playing.
            if pb.overlay && !st.paused && pb.panel.is_none() && self.last_activity.elapsed() > OVERLAY_HIDE_AFTER {
                pb.overlay = false;
            }
            if let Some(t) = pb.osd_until
                && Instant::now() >= t
            {
                pb.osd_until = None;
                ui.global::<PlayerState>().set_osd(SharedString::new());
            }
        }
        if report_start {
            let pb = self.playback.as_ref().unwrap();
            self.report(pb, 0);
        }
        if report_progress {
            let pb = self.playback.as_ref().unwrap();
            self.report(pb, 1);
        }
        if need_controls {
            self.match_refresh_rate();
            self.add_external_subtitles();
            self.apply_track_preferences();
            self.sync_player_controls();
            self.mpris_track(st.duration);
        }
        self.mpris_status(!st.paused, st.position);
        let _ = self.player.refresh_audio_chain();
        self.loudness_tick(&st);
        self.compare_tick(&st);

        let p = ui.global::<PlayerState>();
        let pb = self.playback.as_ref().unwrap();
        p.set_paused(st.paused);
        p.set_buffering(!pb.loaded || st.buffering);
        if pb.loaded {
            p.set_position(st.position as f32);
            if st.duration > 0.0 {
                p.set_duration(st.duration as f32);
            }
            p.set_position_text(format_time(st.position).into());
            p.set_duration_text(format_time(st.duration).into());
            let left = (st.duration - st.position).max(0.0);
            let ends = chrono_like_clock(left, &self.settings.time_format);
            p.set_ends_at_text(if st.duration > 0.0 { format!("Ends at {ends}") } else { String::new() }.into());
        }
        p.set_overlay_visible(pb.overlay);
        // Subtitles move up out of the way of the controls while they show.
        if self.subs_raised != pb.overlay {
            self.subs_raised = pb.overlay;
            let _ = self.player.set("sub-margin-y", if pb.overlay { "150" } else { "22" });
        }
        // Up next replaces Skip credits.
        let skip = self
            .current_segment()
            .filter(|s| !(s.kind == SegmentType::Outro && pb.prompt.is_some()))
            .and_then(|s| segment_label(s.kind))
            .unwrap_or("");
        p.set_skip_label(skip.into());
        p.set_skip_focused(!pb.overlay && !skip.is_empty());
        if pb.controls.first() == Some(&"pp") {
            // Keep the play/pause label in step.
            self.sync_player_controls();
        }
        self.push_remote_state();
        self.playback_info_tick();
        self.upnext_tick();
        if finished {
            self.playback_finished();
        }
    }

    fn current_segment(&self) -> Option<&MediaSegment> {
        let pb = self.playback.as_ref()?;
        let pos = self.player.state().position;
        let intros = self.settings.playback.skip_intro != "off";
        pb.segments.iter().find(|s| {
            pos >= s.start
                && pos < s.end - 2.0
                && segment_label(s.kind).is_some()
                && (intros || !matches!(s.kind, SegmentType::Intro | SegmentType::Recap))
        })
    }

    /// "Skip automatically": jumps past an intro or recap once, as it starts.
    pub(crate) fn auto_skip(&mut self) {
        if self.settings.playback.skip_intro != "auto" {
            return;
        }
        let Some(seg) = self.current_segment().cloned() else { return };
        if !matches!(seg.kind, SegmentType::Intro | SegmentType::Recap) {
            return;
        }
        let Some(pb) = self.playback.as_mut() else { return };
        if pb.auto_skipped.contains(&seg.start) {
            return;
        }
        pb.auto_skipped.push(seg.start);
        pb.skipped += (seg.end - self.player.state().position).max(0.0);
        let _ = self.player.seek_absolute(seg.end);
        self.osd(if seg.kind == SegmentType::Intro { "Skipped the intro".into() } else { "Skipped the recap".into() });
    }

    fn skip_segment(&mut self) {
        if let Some(end) = self.current_segment().map(|s| s.end) {
            let pos = self.player.state().position;
            if let Some(pb) = self.playback.as_mut() {
                pb.skipped += (end - pos).max(0.0);
            }
            let _ = self.player.seek_absolute(end);
        }
    }

    /// Moving on before the end (Up next): the rest counts as skipped credits.
    pub(crate) fn count_skipped_rest(&mut self) {
        let st = self.player.state();
        let left = st.duration - st.position;
        if let Some(pb) = self.playback.as_mut()
            && left > 1.0
        {
            pb.skipped += left;
        }
    }

    /// The last episode of a season ended: how much time skipping saved in it.
    fn season_summary(&mut self, m: &Media) {
        let (Some(client), Some(season), Some(series)) = (self.client.clone(), m.season_id.clone(), m.series_id.clone()) else {
            return;
        };
        let saved = self.stats.skipped_by_season.get(&season).copied().unwrap_or(0.0);
        if saved < 30.0 {
            return;
        }
        let (id, name, show) = (m.id.clone(), m.season_name.clone(), m.series_name.clone());
        // Only when it really was the season's last episode.
        self.spawn(
            async move { client.episodes(&series, Some(&season), Source::Cache).await },
            move |app, r| {
                if r.ok().and_then(|eps| eps.last().map(|e| e.id.clone())) == Some(id) {
                    let what = if name.is_empty() { "Season".to_string() } else { name };
                    app.notify_for(
                        format!(
                            "{what} of {show} done · skipping intros and credits saved you {}",
                            crate::stats::saved_text(saved)
                        ),
                        10,
                    );
                }
            },
        );
    }

    /// Picks the subtitle track for the user's language and "Show subtitles" settings.
    /// (mpv picks the audio track itself from `alang`.)
    pub fn apply_track_preferences(&mut self) {
        if self.playback.is_none() {
            return;
        }
        let s = &self.settings.subtitles;
        let sid = player::pick_subtitle(&self.player.tracks(), player::SubtitleMode::from_key(&s.mode), &s.subtitle_language);
        let _ = self.player.set_subtitle_track(sid);
    }

    fn add_external_subtitles(&mut self) {
        let (Some(client), Some(pb)) = (self.client.as_ref(), self.playback.as_mut()) else { return };
        if pb.subs_added {
            return;
        }
        pb.subs_added = true;
        if let Some(info) = &pb.info {
            for (_, url, label, lang) in client.external_subtitle_urls(info) {
                let _ = self.player.add_subtitle(&url, &label, &lang);
            }
        }
    }

    pub fn sync_player_controls(&mut self) {
        let st = self.player.state();
        let preset = self.player.audio_preset();
        let full = self.ui().is_some_and(|ui| ui.window().is_fullscreen());
        let Some(pb) = self.playback.as_mut() else { return };
        // (id, tooltip, icon). The left group ends at "vol"; the rest sit on the right.
        let mut list: Vec<(&'static str, String, &'static str)> = vec![
            if st.paused { ("pp", "Play".into(), "play") } else { ("pp", "Pause".into(), "pause") },
            ("back", format!("Back {} seconds", self.settings.playback.skip_back_seconds), "replay"),
            ("fwd", format!("Forward {} seconds", self.settings.playback.skip_forward_seconds), "forward"),
        ];
        if !pb.queue.is_empty() {
            list.push(("next", "Next episode".into(), "next"));
        }
        list.push(if st.muted { ("vol", "Unmute".into(), "muted") } else { ("vol", "Mute".into(), "volume") });
        let left = list.len();
        list.extend([
            ("sound", if preset == AudioPreset::Off { "Original sound".into() } else { preset.label().into() }, "sound"),
            ("audio", "Audio track".into(), "audio"),
            ("subs", "Subtitles".into(), "subs"),
            ("more", "More: speed, timing, chapters, quality".into(), "tune"),
            if full { ("full", "Exit full screen".into(), "fullscreen-exit") } else { ("full", "Full screen".into(), "fullscreen") },
        ]);
        pb.controls = list.iter().map(|(id, ..)| *id).collect();
        pb.index = pb.index.min(pb.controls.len() as i32 - 1);
        let (zone, index) = (pb.zone, pb.index);
        let panel_open = pb.panel.is_some();
        let Some(ui) = self.ui() else { return };
        let p = ui.global::<PlayerState>();
        let buttons = App::buttons(&list.iter().map(|(id, l, i)| (*id, l.as_str(), *i)).collect::<Vec<_>>());
        let (l, r) = buttons.split_at(left);
        crate::app::sync_list(p.get_controls(), l.to_vec(), |m| p.set_controls(m));
        crate::app::sync_list(p.get_controls_right(), r.to_vec(), |m| p.set_controls_right(m));
        p.set_volume(st.volume as f32);
        p.set_muted(st.muted);
        p.set_focus_zone(if panel_open { 2 } else { zone });
        p.set_focus_index(index);
        p.set_skip_back_text(self.settings.playback.skip_back_seconds.to_string().into());
        p.set_skip_forward_text(self.settings.playback.skip_forward_seconds.to_string().into());
    }

    pub(crate) fn panel_choices(&self, panel: Panel) -> Vec<ChoiceVm> {
        match panel {
            Panel::More | Panel::Chapters | Panel::Versions | Panel::Quality | Panel::SubtitleSearch => self.more_choices(panel),
            Panel::Sound => {
                let current = self.player.audio_preset();
                let comparing = self.playback.as_ref().and_then(|pb| pb.compare.as_ref()).map(|c| c.current());
                let detail = |p: AudioPreset, normal: &str| -> SharedString {
                    let same = match (comparing, p) {
                        (Some(AudioPreset::Custom(_)), AudioPreset::Custom(_)) => true,
                        (Some(c), p) => c == p,
                        _ => false,
                    };
                    if same { "▶ Playing now · Select keeps this one".into() } else { normal.into() }
                };
                let mut list: Vec<ChoiceVm> = AudioPreset::BUILT_IN
                    .iter()
                    .map(|p| ChoiceVm {
                        label: p.label().into(),
                        detail: detail(*p, preset_description(*p)),
                        selected: *p == current && comparing.is_none(),
                        ..Default::default()
                    })
                    .collect();
                let custom = AudioPreset::Custom(self.settings.custom_sound);
                list.push(ChoiceVm {
                    label: "Custom…".into(),
                    detail: detail(custom, "Compressor, EQ and more, set yourself (also on the phone)"),
                    selected: matches!(current, AudioPreset::Custom(_)) && comparing.is_none(),
                    ..Default::default()
                });
                list.push(ChoiceVm {
                    label: if comparing.is_some() { "Stop comparing".into() } else { "Compare presets on this scene".into() },
                    detail: format!("Hear each for {} seconds, then pick the clearest voices", crate::screens::compare::COMPARE_SECS)
                        .into(),
                    ..Default::default()
                });
                list
            }
            Panel::Custom => self.custom_choices(),
            Panel::Audio | Panel::Subtitles => {
                let kind = if panel == Panel::Audio { TrackKind::Audio } else { TrackKind::Subtitle };
                let tracks: Vec<_> = self.player.tracks().into_iter().filter(|t| t.kind == kind).collect();
                let mut out = Vec::new();
                if panel == Panel::Subtitles {
                    out.push(ChoiceVm { label: "Off".into(), detail: SharedString::new(), selected: !tracks.iter().any(|t| t.selected), ..Default::default() });
                }
                for t in tracks {
                    out.push(ChoiceVm { label: t.label().into(), detail: SharedString::new(), selected: t.selected, ..Default::default() });
                }
                out
            }
        }
    }

    /// Scrolls the panel to its focused row (keys, gamepad, remote; never hover).
    fn reveal_panel(&self) {
        if let Some(ui) = self.ui() {
            let p = ui.global::<PlayerState>();
            p.set_panel_reveal(p.get_panel_reveal() + 1);
        }
    }

    pub(crate) fn close_panel(&mut self) {
        if let Some(pb) = self.playback.as_mut() {
            pb.panel = None;
        }
        self.sync_panel();
    }

    pub(crate) fn open_panel(&mut self, panel: Panel) {
        let choices = self.panel_choices(panel);
        let focus = choices.iter().position(|c| c.selected).unwrap_or(0) as i32;
        if let Some(pb) = self.playback.as_mut() {
            pb.panel = Some(panel);
            pb.panel_focus = focus;
            pb.overlay = true;
        }
        self.sync_panel();
        self.reveal_panel();
    }

    pub(crate) fn sync_panel(&self) {
        let Some(ui) = self.ui() else { return };
        let p = ui.global::<PlayerState>();
        let Some(pb) = self.playback.as_ref() else { return };
        match pb.panel {
            Some(panel) => {
                p.set_panel_title(match panel {
                    Panel::Sound => "Sound",
                    Panel::Custom => "Custom sound",
                    Panel::Audio => "Audio track",
                    Panel::Subtitles => "Subtitles",
                    Panel::More => "More",
                    Panel::Chapters => "Chapters",
                    Panel::Versions => "Version",
                    Panel::Quality => "Quality",
                    Panel::SubtitleSearch => "Find subtitles",
                }.into());
                crate::app::sync_list(p.get_panel_items(), self.panel_choices(panel), |m| p.set_panel_items(m));
                p.set_panel_focus(pb.panel_focus);
                p.set_panel_open(true);
            }
            None => p.set_panel_open(false),
        }
        self.sync_meter();
        p.set_overlay_visible(pb.overlay);
        // Only one thing looks focused: the panel while it's open.
        p.set_focus_zone(if pb.panel.is_some() { 2 } else { pb.zone });
    }

    fn choose_in_panel(&mut self, i: i32) {
        let Some(panel) = self.playback.as_ref().and_then(|pb| pb.panel) else { return };
        match panel {
            Panel::More | Panel::Chapters | Panel::Versions | Panel::Quality | Panel::SubtitleSearch => return self.more_choose(panel, i),
            Panel::Sound => {
                let n = AudioPreset::BUILT_IN.len() as i32;
                if i == n + 1 {
                    // Compare presets / Stop comparing.
                    if self.playback.as_ref().is_some_and(|pb| pb.compare.is_some()) {
                        self.cancel_compare();
                    } else {
                        self.start_compare();
                    }
                    return self.sync_panel();
                }
                // Choosing while comparing keeps that one.
                self.end_compare();
                if let Some(p) = AudioPreset::BUILT_IN.get(i as usize).copied() {
                    self.set_audio_preset(p);
                } else {
                    self.set_audio_preset(AudioPreset::Custom(self.settings.custom_sound));
                    self.open_panel(Panel::Custom);
                    if let Some(pb) = self.playback.as_mut() {
                        pb.panel_focus = 0;
                    }
                    return self.sync_panel();
                }
            }
            Panel::Custom => {
                if let Some(row) = self.custom_rows().get(i as usize).copied()
                    && row != CustomRow::Done
                {
                    return self.custom_row_step(row, 1, true);
                }
            }
            Panel::Audio => {
                let tracks: Vec<_> = self.player.tracks().into_iter().filter(|t| t.kind == TrackKind::Audio).collect();
                if let Some(t) = tracks.get(i as usize) {
                    let _ = self.player.set_audio_track(t.id);
                }
            }
            Panel::Subtitles => {
                let tracks: Vec<_> = self.player.tracks().into_iter().filter(|t| t.kind == TrackKind::Subtitle).collect();
                let id = if i == 0 { None } else { tracks.get(i as usize - 1).map(|t| t.id) };
                let _ = self.player.set_subtitle_track(id);
            }
        }
        if let Some(pb) = self.playback.as_mut() {
            pb.panel = None;
        }
        self.sync_panel();
    }

    pub(crate) fn custom_rows(&self) -> Vec<CustomRow> {
        let mut rows = vec![CustomRow::Profile, CustomRow::Bypass];
        rows.extend((0..player::custom::N).map(CustomRow::Control));
        rows.push(CustomRow::NewProfile);
        if self.audio_output.is_some() {
            rows.push(CustomRow::BindOutput);
        }
        if self.settings.sound_profiles.len() > 1 {
            rows.push(CustomRow::DeleteProfile);
        }
        rows.extend([CustomRow::Reset, CustomRow::Done]);
        rows
    }

    fn custom_choices(&self) -> Vec<ChoiceVm> {
        let c = &self.settings.custom_sound;
        let mut section = "";
        let onoff = |on: bool| if on { "‹ On ›" } else { "‹ Off ›" };
        self.custom_rows()
            .into_iter()
            .map(|row| match row {
                CustomRow::Profile => ChoiceVm {
                    label: "Profile".into(),
                    value: format!("‹ {} ›", self.settings.sound_profile).into(),
                    detail: format!("← → switch between saved sounds ({} saved)", self.settings.sound_profiles.len()).into(),
                    ..Default::default()
                },
                CustomRow::Bypass => ChoiceVm {
                    label: "Hear the original".into(),
                    value: onoff(self.sound_bypass.is_some()).into(),
                    detail: "A/B: the sound as made, to compare".into(),
                    ..Default::default()
                },
                CustomRow::Control(i) => {
                    let ctl = player::custom::control(i);
                    let first = ctl.section != section;
                    section = ctl.section;
                    let label = if ctl.section == player::custom::EQ_SECTION && ctl.label != ctl.section {
                        format!("EQ {}", ctl.label)
                    } else if first && ctl.label != ctl.section {
                        format!("{} · {}", ctl.section, ctl.label)
                    } else {
                        ctl.label.to_string()
                    };
                    let detail = if c.applies(i) { ctl.hint.to_string() } else { format!("Not in use as {} is set", ctl.section) };
                    ChoiceVm { label: label.into(), value: format!("‹ {} ›", c.display(i)).into(), detail: detail.into(), ..Default::default() }
                }
                CustomRow::NewProfile => ChoiceVm {
                    label: "Save as a new profile".into(),
                    detail: "A copy of these settings (rename it on the phone)".into(),
                    ..Default::default()
                },
                CustomRow::BindOutput => ChoiceVm {
                    label: format!("Use on {}", self.audio_output.as_ref().map(|o| o.profile_label()).unwrap_or_default()).into(),
                    value: onoff(self.profile_bound_here()).into(),
                    detail: "Switches to this profile whenever this output is in use".into(),
                    ..Default::default()
                },
                CustomRow::DeleteProfile => {
                    ChoiceVm { label: "Delete this profile".into(), detail: "The next profile takes over".into(), ..Default::default() }
                }
                CustomRow::Reset => {
                    ChoiceVm { label: "Reset to defaults".into(), detail: "Every value in this profile back to where it started".into(), ..Default::default() }
                }
                CustomRow::Done => ChoiceVm { label: "Done".into(), detail: "← → change the focused value".into(), ..Default::default() },
            })
            .collect()
    }

    /// ← → (`dir`) or Select on a Custom panel row.
    pub(crate) fn custom_row_step(&mut self, row: CustomRow, dir: i32, select: bool) {
        match row {
            CustomRow::Control(i) => {
                let mut c = self.settings.custom_sound;
                let ctl = player::custom::control(i);
                // Select steps up like Right; a list wraps round.
                if select && matches!(ctl.kind, player::ControlKind::Choice(_)) && c.get(i) >= ctl.max {
                    c.set(i, ctl.min);
                } else {
                    c.nudge(i, dir);
                }
                return self.apply_custom(c);
            }
            CustomRow::Profile => {
                let n = self.settings.sound_profiles.len() as i32;
                let i = (self.active_profile() as i32 + dir).rem_euclid(n) as usize;
                let name = self.settings.sound_profiles[i].name.clone();
                self.switch_profile(&name);
                self.osd(format!("Sound profile: {name}"));
                // Picking a profile picks Custom.
                return self.apply_custom(self.settings.custom_sound);
            }
            CustomRow::Bypass => return self.set_sound_bypass(self.sound_bypass.is_none()),
            CustomRow::NewProfile if select => {
                let name = self.new_profile(None);
                self.osd(format!("Saved as {name}"));
            }
            CustomRow::BindOutput => {
                let on = !self.profile_bound_here();
                if let Err(e) = self.bind_profile_to_output(on) {
                    self.notify(e);
                }
            }
            CustomRow::DeleteProfile if select => {
                if let Err(e) = self.delete_profile() {
                    self.notify(e);
                }
                return self.apply_custom(self.settings.custom_sound);
            }
            CustomRow::Reset if select => return self.apply_custom(player::CustomSound::default()),
            _ => return,
        }
        let n = self.custom_rows().len() as i32;
        if let Some(pb) = self.playback.as_mut() {
            pb.panel_focus = pb.panel_focus.min(n - 1);
        }
        self.save_settings();
        self.sync_panel();
        self.push_remote_state();
    }

    /// New Custom values: kept, chosen as this show's sound, and heard at once (slider moves
    /// change the running filters without a gap).
    pub(crate) fn apply_custom(&mut self, c: player::CustomSound) {
        self.sound_bypass = None;
        self.settings.custom_sound = c;
        let i = self.active_profile();
        if let Some(p) = self.settings.sound_profiles.get_mut(i) {
            p.sound = c;
        }
        if let Err(e) = self.player.set_audio_preset(AudioPreset::Custom(c)) {
            self.notify(format!("Sound: {e}"));
        }
        if let Some(pb) = self.playback.as_ref()
            && self.settings.remember_audio_preset
        {
            let key = self.preset_memory_key(AudioPreset::Custom(c));
            self.settings.audio_presets.insert(pb.preset_key.clone(), key);
        }
        self.save_settings();
        if let Some(pb) = self.playback.as_mut()
            && pb.panel == Some(Panel::Custom)
        {
            let n = self.custom_rows().len() as i32;
            if let Some(pb) = self.playback.as_mut() {
                pb.panel_focus = pb.panel_focus.min(n - 1);
            }
        }
        self.sync_panel();
        self.sync_player_controls();
        self.push_remote_state();
    }

    /// Preset by settings name, including the user's Custom values.
    pub fn preset_from_key(&self, key: &str) -> Option<AudioPreset> {
        if key == "custom" {
            Some(AudioPreset::Custom(self.settings.custom_sound))
        } else if let Some(name) = key.strip_prefix("custom:") {
            let p = self.settings.sound_profiles.iter().find(|p| p.name == name);
            Some(AudioPreset::Custom(p.map_or(self.settings.custom_sound, |p| p.sound)))
        } else {
            AudioPreset::from_key(key)
        }
    }

    /// Applies a sound preset now and remembers it for this show/movie.
    pub fn set_audio_preset(&mut self, p: AudioPreset) {
        self.sound_bypass = None;
        if let Err(e) = self.player.set_audio_preset(p) {
            return self.notify(format!("Sound: {e}"));
        }
        if let Some(pb) = self.playback.as_ref()
            && self.settings.remember_audio_preset
        {
            let key = self.preset_memory_key(p);
            self.settings.audio_presets.insert(pb.preset_key.clone(), key);
            self.save_settings();
        }
        self.osd(format!("Sound: {}", p.label()));
        self.sync_player_controls();
        self.push_remote_state();
    }

    pub(crate) fn osd(&mut self, text: String) {
        if let Some(pb) = self.playback.as_mut() {
            pb.osd_until = Some(Instant::now() + Duration::from_millis(1500));
        }
        if let Some(ui) = self.ui() {
            ui.global::<PlayerState>().set_osd(text.into());
        }
    }

    /// Preview frame at the position being seeked to (keys on the seek bar).
    fn preview_current(&mut self) {
        let st = self.player.state();
        if st.duration > 0.0 {
            self.preview_at((st.position / st.duration) as f32);
        }
    }

    pub fn skip_back_secs(&self) -> f64 {
        f64::from(self.settings.playback.skip_back_seconds.max(1))
    }

    pub fn skip_forward_secs(&self) -> f64 {
        f64::from(self.settings.playback.skip_forward_seconds.max(1))
    }

    /// Play/pause from this app's controls (in a SyncPlay group, the server decides).
    pub(crate) fn user_toggle_pause(&mut self) {
        if self.in_syncplay() {
            self.syncplay_request_toggle();
        } else {
            let _ = self.player.toggle_pause();
        }
    }

    fn seek_by(&mut self, s: f64) {
        if self.in_syncplay() {
            let target = self.player.state().position + s;
            return self.syncplay_request_seek(target);
        }
        let _ = self.player.seek_relative(s);
        let target = (self.player.state().position + s).max(0.0);
        self.mpris_send(MprisUpdate::Seeked(target));
        self.osd(if s < 0.0 { format!("−{} s", -s as i64) } else { format!("+{} s", s as i64) });
    }

    fn activate_control(&mut self, i: i32) {
        let Some(id) = self.playback.as_ref().and_then(|pb| pb.controls.get(i as usize).copied()) else { return };
        match id {
            "pp" => {
                self.user_toggle_pause();
            }
            "back" => self.seek_by(-self.skip_back_secs()),
            "fwd" => self.seek_by(self.skip_forward_secs()),
            "sound" => self.open_panel(Panel::Sound),
            "audio" => self.open_panel(Panel::Audio),
            "subs" => self.open_panel(Panel::Subtitles),
            "next" => self.play_next_in_queue(),
            "vol" => {
                let muted = !self.player.state().muted;
                let _ = self.player.set_mute(muted);
                self.osd(if muted { "Muted".into() } else { format!("Volume {}%", self.player.state().volume.round() as i64) });
            }
            "full" => self.toggle_fullscreen(),
            "more" => self.open_panel(Panel::More),
            _ => {}
        }
        self.sync_player_controls();
    }

    pub fn player_nav(&mut self, nav: Nav) {
        let Some(pb) = self.playback.as_mut() else {
            if nav == Nav::Back {
                self.back();
            }
            return;
        };
        if pb.prompt.is_some() && pb.panel.is_none() && self.prompt_nav(nav) {
            return;
        }
        let Some(pb) = self.playback.as_mut() else { return };
        // Side panel.
        if let Some(panel) = pb.panel {
            let n = self.panel_choices(panel).len() as i32;
            let pb = self.playback.as_mut().unwrap();
            match nav {
                Nav::Up => pb.panel_focus = (pb.panel_focus - 1).max(0),
                Nav::Down => pb.panel_focus = (pb.panel_focus + 1).min(n - 1),
                Nav::Select => {
                    let f = pb.panel_focus;
                    return self.choose_in_panel(f);
                }
                Nav::Left | Nav::Right if panel == Panel::Custom => {
                    let f = pb.panel_focus as usize;
                    if let Some(row) = self.custom_rows().get(f).copied() {
                        return self.custom_row_step(row, if nav == Nav::Left { -1 } else { 1 }, false);
                    }
                    return;
                }
                Nav::Left | Nav::Right if panel == Panel::More => {
                    let f = pb.panel_focus;
                    if self.more_adjust(f, if nav == Nav::Left { -1 } else { 1 }) {
                        self.sync_panel();
                    } else if nav == Nav::Right {
                        self.more_choose(Panel::More, f);
                    } else {
                        self.close_panel();
                    }
                    return;
                }
                Nav::Left | Nav::Right if panel == Panel::SubtitleSearch && pb.panel_focus == 0 => {
                    return self.subtitle_search_language(if nav == Nav::Left { -1 } else { 1 });
                }
                Nav::Back | Nav::Left if App::more_parent(panel).is_some() => {
                    return self.open_panel(App::more_parent(panel).unwrap());
                }
                Nav::Back | Nav::Left | Nav::Menu => pb.panel = None,
                Nav::PlayPause => {
                    self.user_toggle_pause();
                }
                _ => {}
            }
            self.sync_panel();
            return self.reveal_panel();
        }
        match nav {
            Nav::PlayPause => {
                pb.overlay = true;
                self.user_toggle_pause();
            }
            Nav::SeekBack => self.seek_by(-self.skip_back_secs()),
            Nav::SeekForward => self.seek_by(self.skip_forward_secs()),
            Nav::Menu => return self.open_panel(Panel::Sound),
            _ if !pb.overlay => match nav {
                Nav::Left => self.seek_by(-self.skip_back_secs()),
                Nav::Right => self.seek_by(self.skip_forward_secs()),
                Nav::Select => {
                    if self.current_segment().is_some() {
                        self.skip_segment();
                    } else {
                        self.user_toggle_pause();
                        let pb = self.playback.as_mut().unwrap();
                        pb.overlay = true;
                    }
                }
                Nav::Up | Nav::Down => {
                    pb.overlay = true;
                    pb.zone = 1;
                }
                Nav::Back => return self.stop_playback(),
                _ => {}
            },
            _ => match (pb.zone, nav) {
                (0, Nav::Left) => {
                    self.seek_by(-self.skip_back_secs());
                    self.preview_current();
                }
                (0, Nav::Right) => {
                    self.seek_by(self.skip_forward_secs());
                    self.preview_current();
                }
                (0, Nav::Down) => pb.zone = 1,
                (0, Nav::Select) => {
                    self.user_toggle_pause();
                }
                (_, Nav::Up) => pb.zone = 0,
                (_, Nav::Left) => pb.index = (pb.index - 1).max(0),
                (_, Nav::Right) => pb.index = (pb.index + 1).min(pb.controls.len() as i32 - 1),
                (_, Nav::Down) => pb.overlay = false,
                (_, Nav::Select) => {
                    let i = pb.index;
                    return self.activate_control(i);
                }
                (_, Nav::Back) => pb.overlay = false,
                _ => {}
            },
        }
        self.sync_player_controls();
        if let (Some(ui), Some(pb)) = (self.ui(), self.playback.as_ref()) {
            ui.global::<PlayerState>().set_overlay_visible(pb.overlay);
        }
    }

    pub fn player_activity(&mut self) {
        self.autoplay_streak = 0;
        if let Some(pb) = self.playback.as_mut()
            && !pb.overlay
        {
            pb.overlay = true;
            if let Some(ui) = self.ui() {
                ui.global::<PlayerState>().set_overlay_visible(true);
            }
        }
        self.sync_cursor();
    }

    pub fn player_control_hovered(&mut self, i: i32) {
        if let Some(pb) = self.playback.as_mut() {
            pb.zone = 1;
            pb.index = i;
        }
        self.sync_player_controls();
    }

    pub fn player_control_clicked(&mut self, i: i32) {
        self.player_control_hovered(i);
        self.activate_control(i);
    }

    pub fn player_panel_hovered(&mut self, i: i32) {
        if let Some(pb) = self.playback.as_mut() {
            pb.panel_focus = i;
        }
        self.sync_panel();
    }

    pub fn player_panel_clicked(&mut self, i: i32) {
        self.choose_in_panel(i);
    }

    pub fn player_seek_to(&mut self, t: f32) {
        if self.in_syncplay() {
            return self.syncplay_request_seek(t as f64);
        }
        let _ = self.player.seek_absolute(t as f64);
    }

    pub fn player_skip_clicked(&mut self) {
        self.skip_segment();
    }
}

/// Local wall-clock time `seconds` from now, as "21:45".
fn chrono_like_clock(seconds: f64, format: &str) -> String {
    // Local time via libc-free approach: read the UTC offset from the `date` of now.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let t = now + seconds as i64 + local_offset_seconds();
    let day = t.rem_euclid(86_400);
    let (h, m) = (day / 3600, (day / 60) % 60);
    if uses_12h(format) {
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        format!("{h12}:{m:02} {}", if h < 12 { "am" } else { "pm" })
    } else {
        format!("{h:02}:{m:02}")
    }
}

/// "12h", "24h", or "system": 12-hour for locales that use it (US, Canada, Australia, …).
fn uses_12h(format: &str) -> bool {
    match format {
        "12h" => true,
        "24h" => false,
        _ => {
            let locale = ["LC_ALL", "LC_TIME", "LANG"]
                .iter()
                .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
                .unwrap_or_default();
            ["en_US", "en_CA", "en_AU", "en_NZ", "en_PH", "en_IN", "hi_IN", "ar_"]
                .iter()
                .any(|p| locale.starts_with(p))
        }
    }
}

/// The local UTC offset, read once from /etc/localtime via the TZ database (falls back to 0).
/// A server time (epoch ms) as a local clock time in the user's format.
pub fn local_clock(epoch_ms: i64, format: &str) -> String {
    clock_at(epoch_ms.div_euclid(1000), format)
}

/// Local clock time for epoch seconds.
fn clock_at(epoch_secs: i64, format: &str) -> String {
    let day = (epoch_secs + local_offset_seconds()).rem_euclid(86_400);
    let (h, m) = (day / 3600, (day / 60) % 60);
    if uses_12h(format) {
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        format!("{h12}:{m:02} {}", if h < 12 { "am" } else { "pm" })
    } else {
        format!("{h:02}:{m:02}")
    }
}

fn local_offset_seconds() -> i64 {
    use std::sync::OnceLock;
    static OFFSET: OnceLock<i64> = OnceLock::new();
    *OFFSET.get_or_init(|| {
        std::process::Command::new("date")
            .arg("+%z")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| {
                let s = s.trim();
                let sign = if s.starts_with('-') { -1 } else { 1 };
                let digits = s.trim_start_matches(['+', '-']);
                let h: i64 = digits.get(0..2)?.parse().ok()?;
                let m: i64 = digits.get(2..4)?.parse().ok()?;
                Some(sign * (h * 3600 + m * 60))
            })
            .unwrap_or(0)
    })
}
