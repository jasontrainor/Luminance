//! The player's More panel: speed, audio and subtitle timing, aspect ratio, zoom, and the
//! Chapters, Version and Quality lists.

use crate::app::{App, format_time};
use crate::screens::playback::Panel;
use crate::ChoiceVm;

const SPEEDS: [f64; 7] = [0.5, 0.75, 1.0, 1.1, 1.25, 1.5, 2.0];
const ASPECTS: [(&str, &str); 5] = [("-1", "Original"), ("16:9", "16:9"), ("4:3", "4:3"), ("2.35:1", "2.35:1 (wide)"), ("1.85:1", "1.85:1")];
/// Streaming quality choices in Mbit/s (0 = original).
pub const QUALITIES: [u32; 11] = [0, 120, 80, 60, 40, 20, 10, 8, 4, 2, 1];

/// Rows of the More panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoreRow {
    Speed,
    AudioSync,
    SubSync,
    Aspect,
    Zoom,
    Chapters,
    Version,
    Quality,
    FindSubtitles,
    PlaybackInfo,
    SendTo,
    WatchTogether,
}

impl App {
    pub(crate) fn more_rows(&self) -> Vec<MoreRow> {
        let mut rows = vec![MoreRow::Speed, MoreRow::AudioSync, MoreRow::SubSync, MoreRow::Aspect, MoreRow::Zoom];
        if !self.player.chapters().is_empty() {
            rows.push(MoreRow::Chapters);
        }
        if self.playback.as_ref().and_then(|pb| pb.info.as_ref()).is_some_and(|i| i.versions.len() > 1) {
            rows.push(MoreRow::Version);
        }
        rows.push(MoreRow::Quality);
        rows.push(MoreRow::FindSubtitles);
        rows.push(MoreRow::PlaybackInfo);
        rows.push(MoreRow::SendTo);
        rows.push(MoreRow::WatchTogether);
        rows
    }

    fn speed(&self) -> f64 {
        self.player.get_f64("speed").unwrap_or(1.0)
    }

    pub(crate) fn more_choices(&self, panel: Panel) -> Vec<ChoiceVm> {
        let row = |label: &str, value: String, detail: &str, more: bool| ChoiceVm {
            label: label.into(),
            value: value.into(),
            detail: detail.into(),
            more,
            ..Default::default()
        };
        let lip_sync_owner = self.lip_sync_owner();
        match panel {
            Panel::More => self
                .more_rows()
                .into_iter()
                .map(|r| match r {
                    MoreRow::Speed => row("Speed", format!("‹ {}× ›", trim(self.speed())), "", false),
                    MoreRow::AudioSync => row(
                        "Audio timing",
                        format!("‹ {} ›", ms(self.player.get_f64("audio-delay").unwrap_or(0.0))),
                        &lip_sync_owner,
                        false,
                    ),
                    MoreRow::SubSync => row(
                        "Subtitle timing",
                        format!("‹ {} ›", ms(self.player.get_f64("sub-delay").unwrap_or(0.0))),
                        "Move subtitles earlier or later",
                        false,
                    ),
                    MoreRow::Aspect => {
                        let cur = self.player.get("video-aspect-override").unwrap_or_else(|| "-1".into());
                        let label = ASPECTS.iter().find(|(k, _)| aspect_eq(k, &cur)).map(|(_, l)| *l).unwrap_or("Original");
                        row("Aspect ratio", format!("‹ {label} ›"), "", false)
                    }
                    MoreRow::Zoom => {
                        let fill = self.player.get_f64("panscan").unwrap_or(0.0) > 0.5;
                        row("Zoom", format!("‹ {} ›", if fill { "Fill the screen" } else { "Fit" }), "Fill crops the edges", false)
                    }
                    MoreRow::Chapters => row("Chapters", self.current_chapter_title(), "", true),
                    MoreRow::Version => {
                        let name = self
                            .playback
                            .as_ref()
                            .and_then(|pb| pb.info.as_ref())
                            .and_then(|i| {
                                let id = i.media_source.id.as_deref()?;
                                i.versions.iter().find(|(v, _)| v == id).map(|(_, n)| n.clone())
                            })
                            .unwrap_or_default();
                        row("Version", name, "", true)
                    }
                    MoreRow::Quality => row("Quality", quality_label(self.settings.playback.max_bitrate_mbps), self.play_method_text(), true),
                    MoreRow::FindSubtitles => row("Find subtitles", String::new(), "Search online and download through your server", true),
                    MoreRow::PlaybackInfo => row(
                        "Playback info",
                        format!("‹ {} ›", if self.info_overlay { "On" } else { "Off" }),
                        "Codecs, bitrates, dropped frames · also on the phone",
                        false,
                    ),
                    MoreRow::SendTo => row("Play on another device", String::new(), "Hand this over to a phone, TV or browser", true),
                    MoreRow::WatchTogether => row(
                        "Watch together",
                        self.syncplay.as_ref().map(|s| s.group_name.clone()).unwrap_or_default(),
                        "SyncPlay: stay in step with friends on other Jellyfin apps",
                        true,
                    ),
                })
                .collect(),
            Panel::Chapters => {
                let pos = self.player.state().position;
                let chapters = self.player.chapters();
                let current = chapters.iter().rposition(|c| c.start <= pos + 0.5);
                chapters
                    .iter()
                    .enumerate()
                    .map(|(i, c)| ChoiceVm {
                        label: if c.title.is_empty() { format!("Chapter {}", i + 1) } else { c.title.clone() }.into(),
                        value: format_time(c.start).into(),
                        selected: current == Some(i),
                        ..Default::default()
                    })
                    .collect()
            }
            Panel::Versions => {
                let info = self.playback.as_ref().and_then(|pb| pb.info.as_ref());
                let cur = info.and_then(|i| i.media_source.id.clone());
                info.map(|i| i.versions.clone())
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(id, name)| ChoiceVm { label: name.into(), selected: Some(&id) == cur.as_ref(), ..Default::default() })
                    .collect()
            }
            Panel::SubtitleSearch => self.subtitle_search_choices(),
            Panel::Quality => QUALITIES
                .iter()
                .map(|q| ChoiceVm {
                    label: quality_label(*q).into(),
                    detail: if *q == 0 { "Plays the file as it is" } else { "" }.into(),
                    selected: *q == self.settings.playback.max_bitrate_mbps,
                    ..Default::default()
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn play_method_text(&self) -> &'static str {
        match self.playback.as_ref().and_then(|pb| pb.info.as_ref()).map(|i| i.play_method) {
            Some(jellyfin_client::PlayMethod::Transcode) => "Converted by the server",
            Some(_) => "Playing the original file",
            None => "",
        }
    }

    fn current_chapter_title(&self) -> String {
        let pos = self.player.state().position;
        let chapters = self.player.chapters();
        chapters
            .iter()
            .enumerate()
            .rev()
            .find(|(_, c)| c.start <= pos + 0.5)
            .map(|(i, c)| if c.title.is_empty() { format!("Chapter {}", i + 1) } else { c.title.clone() })
            .unwrap_or_default()
    }

    /// Left / Right on a More row. Returns false if the row has no value to step.
    pub(crate) fn more_adjust(&mut self, i: i32, dir: i32) -> bool {
        let Some(row) = self.more_rows().get(i as usize).copied() else { return false };
        match row {
            MoreRow::Speed => {
                let cur = self.speed();
                let at = SPEEDS.iter().position(|s| (s - cur).abs() < 0.01).unwrap_or(2) as i32;
                let next = SPEEDS[(at + dir).clamp(0, SPEEDS.len() as i32 - 1) as usize];
                let _ = self.player.set("speed", &next.to_string());
                self.osd(format!("Speed {}×", trim(next)));
            }
            MoreRow::AudioSync => {
                let step = f64::from(crate::screens::lipsync::STEP_MS) / 1000.0;
                let v = self.player.get_f64("audio-delay").unwrap_or(0.0) + f64::from(dir) * step;
                let _ = self.player.set("audio-delay", &format!("{v:.3}"));
                self.save_lip_sync(v);
            }
            MoreRow::SubSync => {
                let v = self.player.get_f64("sub-delay").unwrap_or(0.0) + f64::from(dir) * 0.1;
                let _ = self.player.set("sub-delay", &format!("{v:.3}"));
            }
            MoreRow::Aspect => {
                let cur = self.player.get("video-aspect-override").unwrap_or_else(|| "-1".into());
                let at = ASPECTS.iter().position(|(k, _)| aspect_eq(k, &cur)).unwrap_or(0) as i32;
                let n = ASPECTS.len() as i32;
                let next = ASPECTS[((at + dir) % n + n) as usize % ASPECTS.len()].0;
                let _ = self.player.set("video-aspect-override", next);
            }
            MoreRow::Zoom => {
                let fill = self.player.get_f64("panscan").unwrap_or(0.0) > 0.5;
                let _ = self.player.set("panscan", if fill { "0" } else { "1" });
            }
            MoreRow::PlaybackInfo => self.toggle_playback_info(),
            _ => return false,
        }
        true
    }

    /// Select on a More row: open its list, or step its value.
    pub(crate) fn more_choose(&mut self, panel: Panel, i: i32) {
        match panel {
            Panel::More => {
                let Some(row) = self.more_rows().get(i as usize).copied() else { return };
                match row {
                    MoreRow::Chapters => self.open_panel(Panel::Chapters),
                    MoreRow::Version => self.open_panel(Panel::Versions),
                    MoreRow::Quality => self.open_panel(Panel::Quality),
                    MoreRow::FindSubtitles => self.open_subtitle_search(),
                    MoreRow::WatchTogether => {
                        self.close_panel();
                        self.open_syncplay();
                    }
                    MoreRow::SendTo => {
                        let id = self.playback.as_ref().map(|pb| pb.media.id.clone());
                        let pos = self.player.state().position;
                        self.close_panel();
                        if let Some(id) = id {
                            self.open_send_to(vec![id], pos);
                        }
                    }
                    _ => {
                        self.more_adjust(i, 1);
                        self.sync_panel();
                    }
                }
            }
            Panel::Chapters => {
                if let Some(c) = self.player.chapters().get(i as usize) {
                    let _ = self.player.seek_absolute(c.start);
                }
                self.close_panel();
            }
            Panel::Versions => {
                let v = self
                    .playback
                    .as_ref()
                    .and_then(|pb| pb.info.as_ref())
                    .and_then(|info| info.versions.get(i as usize).map(|(id, _)| id.clone()));
                if let Some(v) = v {
                    self.restart_stream(Some(v));
                }
            }
            Panel::SubtitleSearch => self.subtitle_search_choose(i),
            Panel::Quality => {
                if let Some(q) = QUALITIES.get(i as usize) {
                    if *q != self.settings.playback.max_bitrate_mbps {
                        self.settings.playback.max_bitrate_mbps = *q;
                        self.save_settings();
                        let v = self.playback.as_ref().and_then(|pb| pb.version.clone());
                        self.restart_stream(v);
                    } else {
                        self.close_panel();
                    }
                }
            }
            _ => {}
        }
    }

    /// Starts the stream again from here (another version or quality).
    fn restart_stream(&mut self, version: Option<String>) {
        let Some(pb) = self.playback.as_ref() else { return };
        let (m, queue) = (pb.media.clone(), pb.queue.clone());
        let pos = self.player.state().position;
        self.play_media_from(&m, pos, queue, version);
    }

    /// Back from a list opened from More goes back to More.
    pub(crate) fn more_parent(panel: Panel) -> Option<Panel> {
        match panel {
            Panel::Chapters | Panel::Versions | Panel::Quality | Panel::SubtitleSearch => Some(Panel::More),
            _ => None,
        }
    }

    /// Per-file settings go back to normal for a new file (speed stays).
    pub(crate) fn reset_per_file_options(&self) {
        for (k, v) in [("sub-delay", "0"), ("video-aspect-override", "-1"), ("panscan", "0")] {
            let _ = self.player.set(k, v);
        }
        // Audio timing belongs to the output, not the file.
        self.apply_lip_sync();
    }
}

/// Subtitle search in the player.
#[derive(Default)]
pub struct SubSearch {
    pub language: String,
    pub results: Vec<jellyfin_client::RemoteSubtitle>,
    /// "Searching…", "Nothing found", an error, or "" with results.
    pub status: String,
}

impl App {
    pub(crate) fn open_subtitle_search(&mut self) {
        if self.sub_search.language.is_empty() {
            let pref = &self.settings.subtitles.subtitle_language;
            self.sub_search.language = if pref.is_empty() { "eng".into() } else { pref.clone() };
        }
        self.open_panel(Panel::SubtitleSearch);
        self.run_subtitle_search();
    }

    fn run_subtitle_search(&mut self) {
        let (Some(client), Some(item)) = (self.client.clone(), self.playback.as_ref().map(|pb| pb.media.id.clone())) else { return };
        let lang = self.sub_search.language.clone();
        self.sub_search.results.clear();
        self.sub_search.status = "Searching…".into();
        self.sync_panel();
        let want = lang.clone();
        self.spawn_for_screen(async move { client.search_subtitles(&item, &lang).await }, move |app, r| {
            if app.sub_search.language != want {
                return;
            }
            match r {
                Ok(list) => {
                    app.sub_search.status = if list.is_empty() { "Nothing found in this language".into() } else { String::new() };
                    app.sub_search.results = list;
                }
                Err(e) => app.sub_search.status = format!("Search failed: {e}"),
            }
            app.sync_panel();
        });
    }

    fn subtitle_search_choices(&self) -> Vec<ChoiceVm> {
        let s = &self.sub_search;
        let mut rows = vec![ChoiceVm {
            label: "Language".into(),
            value: format!("‹ {} ›", player::language_name(&s.language)).into(),
            ..Default::default()
        }];
        if !s.status.is_empty() {
            rows.push(ChoiceVm { label: s.status.clone().into(), ..Default::default() });
        }
        for r in &s.results {
            let mut detail: Vec<String> = Vec::new();
            if let Some(p) = &r.provider_name {
                detail.push(p.clone());
            }
            if let Some(f) = &r.format {
                detail.push(f.to_uppercase());
            }
            if let Some(c) = r.community_rating.filter(|c| *c > 0.0) {
                detail.push(format!("★ {c:.1}"));
            }
            if let Some(d) = r.download_count.filter(|d| *d > 0) {
                detail.push(format!("{d} downloads"));
            }
            if r.is_hash_match == Some(true) {
                detail.push("matches this file".into());
            }
            rows.push(ChoiceVm {
                label: r.name.clone().unwrap_or_else(|| r.id.clone()).into(),
                detail: detail.join(" · ").into(),
                ..Default::default()
            });
        }
        rows
    }

    /// Left / Right on the language row.
    pub(crate) fn subtitle_search_language(&mut self, dir: i32) {
        let n = player::LANGUAGES.len() as i32;
        let at = player::LANGUAGES.iter().position(|(c, ..)| player::same_language(c, &self.sub_search.language)).unwrap_or(0) as i32;
        self.sub_search.language = player::LANGUAGES[((at + dir) % n + n) as usize % player::LANGUAGES.len()].0.into();
        self.run_subtitle_search();
    }

    fn subtitle_search_choose(&mut self, i: i32) {
        if i == 0 {
            return self.subtitle_search_language(1);
        }
        let offset = if self.sub_search.status.is_empty() { 1 } else { 2 };
        let Some(r) = self.sub_search.results.get((i - offset) as usize).cloned() else { return };
        let (Some(client), Some(pb)) = (self.client.clone(), self.playback.as_ref()) else { return };
        let item = pb.media.id.clone();
        let version = pb.version.clone();
        let known: Vec<i32> = pb
            .info
            .as_ref()
            .map(|info| client.external_subtitle_urls(info).into_iter().map(|(i, ..)| i).collect())
            .unwrap_or_default();
        self.sub_search.status = "Downloading…".into();
        self.sync_panel();
        self.spawn_for_screen(
            async move {
                client.download_subtitle(&item, &r.id).await?;
                let opts = jellyfin_client::PlaybackOptions { media_source_id: version, ..Default::default() };
                let info = client.playback_info(&item, opts).await?;
                Ok::<_, jellyfin_client::Error>(client.external_subtitle_urls(&info))
            },
            move |app, res| match res {
                Ok(subs) => {
                    let new: Vec<_> = subs.into_iter().filter(|(i, ..)| !known.contains(i)).collect();
                    if new.is_empty() {
                        app.sub_search.status = "Downloaded, but the server didn't list it yet".into();
                        return app.sync_panel();
                    }
                    for (_, url, label, lang) in &new {
                        let _ = app.player.add_subtitle(url, label, lang);
                    }
                    // Turn on the one just added.
                    let newest = app.player.tracks().into_iter().filter(|t| t.kind == player::TrackKind::Subtitle).map(|t| t.id).max();
                    let _ = app.player.set_subtitle_track(newest);
                    app.sub_search.status.clear();
                    app.osd("Subtitles added".into());
                    app.close_panel();
                }
                Err(e) => {
                    app.sub_search.status = match e {
                        jellyfin_client::Error::Http(403, _) => "Your account isn't allowed to download subtitles (a server setting)".into(),
                        e => format!("Download failed: {e}"),
                    };
                    app.sync_panel();
                }
            },
        );
    }
}

fn trim(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn ms(seconds: f64) -> String {
    let ms = (seconds * 1000.0).round() as i64;
    if ms == 0 { "0 ms".into() } else { format!("{ms:+} ms") }
}

fn aspect_eq(key: &str, mpv: &str) -> bool {
    if key == "-1" {
        return mpv == "-1" || mpv.is_empty() || mpv == "no";
    }
    let ratio = |s: &str| -> Option<f64> {
        let (a, b) = s.split_once(':')?;
        Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?)
    };
    match (ratio(key), mpv.parse::<f64>().ok().or_else(|| ratio(mpv))) {
        (Some(a), Some(b)) => (a - b).abs() < 0.01,
        _ => false,
    }
}

pub fn quality_label(mbps: u32) -> String {
    if mbps == 0 { "Original".into() } else { format!("{mbps} Mbit/s") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(trim(1.25), "1.25");
        assert_eq!(trim(1.0), "1");
        assert_eq!(ms(0.05), "+50 ms");
        assert_eq!(ms(-0.1), "-100 ms");
        assert_eq!(ms(0.0), "0 ms");
        assert!(aspect_eq("16:9", "1.777778"));
        assert!(aspect_eq("-1", "-1"));
        assert!(!aspect_eq("4:3", "1.777778"));
    }
}
