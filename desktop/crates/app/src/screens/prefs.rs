//! Rows and effects of the settings sections beyond the basics: video, audio, speaker test,
//! languages & subtitles, playback, home screen, account. `screens::settings` asks these
//! for their rows and hands back changes by key.

use crate::app::{App, sync_list};
use crate::screens::settings::{Id, Page, Row};
use crate::{SettingsState, SpeakerVm};
use slint::ComponentHandle;

/// Passthrough formats: (mpv audio-spdif codec, label).
const PASSTHROUGH: &[(&str, &str)] = &[
    ("ac3", "Dolby Digital"),
    ("eac3", "Dolby Digital Plus"),
    ("truehd", "Dolby TrueHD (Atmos)"),
    ("dts", "DTS"),
    ("dts-hd", "DTS-HD"),
];

/// Where each speaker sits in the room diagram (0..1, TV at the top).
fn speaker_position(channel: &str, layout: &str) -> (f32, f32) {
    match (channel, layout) {
        ("FL", _) => (0.2, 0.14),
        ("FC", _) => (0.5, 0.08),
        ("FR", _) => (0.8, 0.14),
        ("LFE", _) => (0.33, 0.2),
        ("SL", _) => (0.08, 0.56),
        ("SR", _) => (0.92, 0.56),
        ("BL", "7.1") => (0.25, 0.9),
        ("BR", "7.1") => (0.75, 0.9),
        ("BL", _) => (0.1, 0.78),
        ("BR", _) => (0.9, 0.78),
        _ => (0.5, 0.5),
    }
}

/// mpv options for the subtitle look, and the matching preview style.
pub(crate) fn subtitle_look(s: &crate::settings::SubtitleSettings) -> (Vec<(&'static str, String)>, crate::SubPreviewVm) {
    let scale: f32 = match s.size.as_str() {
        "small" => 0.8,
        "large" => 1.3,
        "huge" => 1.6,
        _ => 1.0,
    };
    let (rgb, color) = match s.color.as_str() {
        "yellow" => ("#FFFF00", slint::Color::from_rgb_u8(255, 255, 0)),
        "cyan" => ("#00FFFF", slint::Color::from_rgb_u8(0, 255, 255)),
        "green" => ("#80FF80", slint::Color::from_rgb_u8(128, 255, 128)),
        _ => ("#FFFFFF", slint::Color::from_rgb_u8(255, 255, 255)),
    };
    let pos = match s.position.as_str() {
        "raised" => 92,
        "high" => 84,
        _ => 100,
    };
    let mut opts: Vec<(&'static str, String)> = vec![
        ("sub-scale", format!("{scale}")),
        ("sub-font", if s.font.is_empty() { "sans-serif".into() } else { s.font.clone() }),
        ("sub-color", rgb.into()),
        ("sub-pos", pos.to_string()),
        ("sub-ass-override", if s.override_styled { "force".into() } else { "yes".into() }),
    ];
    match s.background.as_str() {
        "box" => opts.extend([
            ("sub-border-style", "opaque-box".into()),
            ("sub-back-color", "#C0000000".into()),
            ("sub-border-color", "#C0000000".into()),
            ("sub-border-size", "4".into()),
            ("sub-shadow-offset", "0".into()),
        ]),
        "shadow" => opts.extend([
            ("sub-border-style", "outline-and-shadow".into()),
            ("sub-border-color", "#000000".into()),
            ("sub-border-size", "1.5".into()),
            ("sub-shadow-offset", "3".into()),
            ("sub-shadow-color", "#A0000000".into()),
        ]),
        _ => opts.extend([
            ("sub-border-style", "outline-and-shadow".into()),
            ("sub-border-color", "#000000".into()),
            ("sub-border-size", "3".into()),
            ("sub-shadow-offset", "0".into()),
        ]),
    }
    let preview = crate::SubPreviewVm {
        scale,
        color,
        font: s.font.clone().into(),
        background: s.background.clone().into(),
        raise: (100 - pos) as f32 / 100.0,
    };
    (opts, preview)
}

impl App {
    pub(crate) fn video_rows(&self) -> Vec<Row> {
        // Android TV decodes onto its own video layer: these are mpv rendering settings.
        if cfg!(target_os = "android") {
            return vec![
                Row::action(
                    Id::Key("video-layer"),
                    "Picture",
                    "",
                    "Video goes straight to the TV's own video layer: full resolution, with HDR and motion handled by the TV's picture settings",
                ),
                Row::link(Page::Ambient, &self.ambient_summary()),
            ];
        }
        let v = &self.settings.video;
        vec![
            Row::choice(
                Id::Key("hwdec"),
                "Hardware decoding",
                &[("auto-safe", "On"), ("no", "Off")],
                &v.hwdec,
                "Decode on the graphics card. Turn off only if a video shows glitches.",
            ),
            Row::choice(
                Id::Key("quality"),
                "Picture quality",
                &[("fast", "Fast"), ("default", "Balanced"), ("high", "High")],
                &v.quality,
                "Scaling and debanding. High looks best but needs a strong graphics card.",
            ),
            Row::toggle(
                Id::Key("smooth"),
                "Smooth motion",
                v.smooth_motion,
                "Fits frames to the display's rate, so slow pans don't stutter.",
            ),
            Row::toggle(
                Id::Key("match-refresh"),
                "Match refresh rate",
                v.match_refresh,
                "Switches the TV to suit the video while it plays (KDE Plasma); the screen may blank briefly.",
            ),
            Row::link(Page::Ambient, &self.ambient_summary()),
        ]
    }

    pub(crate) fn audio_rows(&self) -> Vec<Row> {
        let a = &self.settings.audio;
        let mut devices: Vec<(String, String)> = vec![("auto".into(), "System default".into())];
        for d in &self.audio_devices {
            if d.name != "auto" {
                devices.push((d.name.clone(), d.description.clone()));
            }
        }
        if !devices.iter().any(|(k, _)| *k == a.device) {
            devices.push((a.device.clone(), format!("{} (not connected)", a.device)));
        }
        let mut rows = vec![
            Row::choice_owned(Id::Key("audio-device"), "Output device", devices, &a.device, "Where the sound goes")
                .in_section("Output"),
            Row::choice(
                Id::Key("audio-channels"),
                "Speakers",
                &[("auto", "Automatic"), ("stereo", "Stereo"), ("5.1", "5.1 surround"), ("7.1", "7.1 surround")],
                &a.channels,
                "Automatic uses what the output reports; pick yours if surround comes out as stereo",
            ),
            Row::link(Page::SpeakerTest, "Play a sound from each speaker in turn"),
            self.lip_sync_row(),
        ];
        // What the TV, receiver or soundbar says it accepts.
        if self.audio_caps.is_empty() {
            rows.push(
                Row::action(
                    Id::Key("audio-caps"),
                    "No details reported",
                    "Check again",
                    "TVs and receivers report what they accept over HDMI; built-in and analogue outputs usually don't",
                )
                .in_section("What the output can play"),
            );
        }
        for (i, caps) in self.audio_caps.iter().enumerate() {
            let row = Row::action(Id::KeyArg("audio-caps", i.to_string()), caps.title(), "", caps.summary());
            rows.push(if i == 0 { row.in_section("What the output can play") } else { row });
        }
        for (i, (codec, label)) in PASSTHROUGH.iter().enumerate() {
            let mut hint = self.passthrough_hint(codec);
            if i == 0 {
                hint = format!(
                    "Send this format untouched to an AV receiver or soundbar. Sound presets and volume don't apply to it. {hint}"
                );
            }
            let row = Row::toggle(Id::KeyArg("passthrough", codec.to_string()), label, a.passthrough.iter().any(|c| c == codec), hint);
            rows.push(if i == 0 { row.in_section("Passthrough (HDMI / optical)") } else { row });
        }
        rows
    }

    /// Whether the connected output says it takes `codec` ("" when nothing is reported).
    fn passthrough_hint(&self, codec: &str) -> String {
        let Some(first) = self.audio_caps.first() else { return String::new() };
        match self.audio_caps.iter().find(|c| c.supports(codec)) {
            Some(c) => format!("Supported by {}.", c.title()),
            None if cfg!(target_os = "android") => format!("Not supported by {}: left decoded, so you still hear it.", first.title()),
            None => format!("Not reported by {}: you may hear nothing.", first.title()),
        }
    }

    /// Layout the speaker test uses: the Speakers setting, or 5.1 when that's automatic.
    fn test_layout(&self) -> String {
        match self.settings.audio.channels.as_str() {
            "stereo" | "5.1" | "7.1" => self.settings.audio.channels.clone(),
            _ => "5.1".into(),
        }
    }

    pub(crate) fn speaker_test_rows(&self) -> Vec<Row> {
        let layout = self.test_layout();
        let status = match self.speaker_test.as_ref().and_then(|t| t.output_layout()) {
            Some(out) if out != layout => format!("The output opened as {out}: some speakers will be mixed into others"),
            Some(out) => format!("The output opened as {out}"),
            None => "Each speaker plays a short burst of noise; listen for it from the right place".into(),
        };
        let mut rows = vec![
            Row::choice(
                Id::Key("audio-channels"),
                "Speakers",
                &[("stereo", "Stereo"), ("5.1", "5.1 surround"), ("7.1", "7.1 surround")],
                &layout,
                "Also sets the Speakers setting",
            ),
            Row::action(Id::Key("test-all"), "Play all in turn", "▶", status),
        ];
        let playing = self.speaker_test.as_ref().and_then(|t| t.playing()).map(|s| s.channel);
        for (i, sp) in player::speakers(&layout).into_iter().enumerate() {
            let row = Row::action(
                Id::KeyArg("test-one", sp.channel.to_string()),
                sp.label,
                if playing == Some(sp.channel) { "Playing…" } else { "Play" },
                "",
            );
            rows.push(if i == 0 { row.in_section("Speakers") } else { row });
        }
        rows
    }

    /// Plays one speaker (or all, for None), starting the test player when needed.
    fn speaker_test_play(&mut self, channel: Option<&str>) {
        let layout = self.test_layout();
        if self.speaker_test.as_ref().is_none_or(|t| t.layout() != layout) {
            // The video player stops so the two don't fight over the output.
            if self.playback.is_none() {
                let _ = self.player.stop();
            }
            match player::SpeakerTest::new(&self.settings.audio.device, &layout) {
                Ok(t) => self.speaker_test = Some(t),
                Err(e) => return self.notify(format!("Speaker test: {e}")),
            }
        }
        if let Some(t) = self.speaker_test.as_mut()
            && let Err(e) = t.play(channel)
        {
            self.notify(format!("Speaker test: {e}"));
        }
    }

    pub fn speaker_clicked(&mut self, i: i32) {
        let layout = self.test_layout();
        if let Some(sp) = player::speakers(&layout).get(i as usize) {
            self.speaker_test_play(Some(sp.channel));
            self.refresh_settings();
        }
    }

    /// Redraws the test page while a tone plays (the highlight follows the speaker).
    pub(crate) fn speaker_test_tick(&mut self) {
        let Some(t) = self.speaker_test.as_ref() else { return };
        let now = t.playing().map(|s| s.channel);
        if now != self.speaker_last_playing {
            self.speaker_last_playing = now;
            if self.screen == crate::Screen::Settings {
                self.refresh_settings();
            }
        }
    }

    pub(crate) fn subtitle_rows(&self) -> Vec<Row> {
        let s = &self.settings.subtitles;
        let langs = |none: &str| {
            let mut v: Vec<(String, String)> = vec![(String::new(), none.to_string())];
            v.extend(player::LANGUAGES.iter().map(|(code, _, name)| (code.to_string(), name.to_string())));
            v
        };
        let mode_hint = match s.mode.as_str() {
            "off" => "Subtitles start off; you can still turn them on in the player.",
            "on" => "Always on, in your subtitle language when the video has it.",
            "forced" => "Only for parts in another language (signs, foreign dialogue).",
            _ => "Full subtitles when the audio isn't in your subtitle language; otherwise only foreign parts.",
        };
        vec![
            Row::choice_owned(Id::Key("alang"), "Audio language", langs("The video's default"), &s.audio_language, "")
                .in_section("Languages"),
            Row::choice_owned(Id::Key("slang"), "Subtitle language", langs("Any"), &s.subtitle_language, ""),
            Row::choice(
                Id::Key("sub-mode"),
                "Show subtitles",
                &[("smart", "Smart"), ("on", "Always"), ("forced", "Foreign parts only"), ("off", "Off")],
                &s.mode,
                mode_hint,
            )
            .in_section("When"),
            Row::choice(
                Id::Key("sub-size"),
                "Size",
                &[("small", "Small"), ("normal", "Normal"), ("large", "Large"), ("huge", "Huge")],
                &s.size,
                "",
            )
            .in_section("Look"),
            Row::choice(
                Id::Key("sub-font"),
                "Font",
                &[("", "Default"), ("sans-serif", "Sans serif"), ("serif", "Serif"), ("monospace", "Monospace")],
                &s.font,
                "",
            ),
            Row::choice(
                Id::Key("sub-color"),
                "Colour",
                &[("white", "White"), ("yellow", "Yellow"), ("cyan", "Cyan"), ("green", "Green")],
                &s.color,
                "",
            ),
            Row::choice(
                Id::Key("sub-bg"),
                "Background",
                &[("outline", "Outline"), ("shadow", "Drop shadow"), ("box", "Dark box")],
                &s.background,
                "",
            ),
            Row::choice(
                Id::Key("sub-pos"),
                "Position",
                &[("bottom", "Bottom"), ("raised", "Raised"), ("high", "Higher")],
                &s.position,
                "",
            ),
            Row::toggle(
                Id::Key("sub-override"),
                "Use these for styled subtitles too",
                s.override_styled,
                "Anime and some films come with their own fonts and colours; this replaces them.",
            ),
        ]
    }

    pub(crate) fn playback_rows(&self) -> Vec<Row> {
        let p = &self.settings.playback;
        let secs = |v: &[u32]| v.iter().map(|s| (s.to_string(), format!("{s} seconds"))).collect::<Vec<_>>();
        let mut quality: Vec<(String, String)> = vec![("0".into(), "Original (no conversion)".into())];
        quality.extend([120, 80, 60, 40, 20, 10, 8, 4, 2, 1].iter().map(|m| (m.to_string(), format!("{m} Mbit/s"))));
        vec![
            Row::choice_owned(Id::Key("skip-back"), "Skip back", secs(&[5, 10, 15, 30]), &p.skip_back_seconds.to_string(), "")
                .in_section("Skipping"),
            Row::choice_owned(
                Id::Key("skip-forward"),
                "Skip forward",
                secs(&[10, 15, 30, 60]),
                &p.skip_forward_seconds.to_string(),
                "",
            ),
            Row::choice(
                Id::Key("skip-intro"),
                "Intros and recaps",
                &[("ask", "Show a Skip button"), ("auto", "Skip automatically"), ("off", "Play them")],
                &p.skip_intro,
                "Uses the intro markers your server has found",
            ),
            Row::action(
                Id::Key("skip-stats"),
                "Time saved by skipping",
                crate::stats::saved_text(self.stats.skipped_seconds),
                "Intros, recaps and credits you've skipped so far",
            ),
            Row::toggle(Id::Key("autoplay"), "Play the next episode", p.autoplay_next, "").in_section("Episodes"),
            Row::choice(
                Id::Key("next-prompt"),
                "Up next",
                &[("credits", "At the credits"), ("end", "Last 30 seconds"), ("off", "Only when it ends")],
                &p.next_prompt,
                "When to show the next episode with a countdown",
            ),
            Row::choice(
                Id::Key("still-watching"),
                "Ask if you're still watching",
                &[("0", "Never"), ("2", "After 2 episodes"), ("3", "After 3 episodes"), ("5", "After 5 episodes")],
                &p.still_watching_after.to_string(),
                "Counts episodes played in a row with no button pressed",
            ),
            Row::choice_owned(
                Id::Key("bitrate"),
                "Streaming quality",
                quality,
                &p.max_bitrate_mbps.to_string(),
                "Above this the server converts the video. Original plays the file as it is.",
            )
            .in_section("Quality"),
        ]
    }

    pub(crate) fn home_rows(&self) -> Vec<Row> {
        let layout = crate::screens::home::home_layout(&self.settings.home, &self.libraries);
        let mut rows = Vec::new();
        let n = layout.len();
        for (i, r) in layout.into_iter().enumerate() {
            let mut opts: Vec<(&str, &str)> = vec![("shown", "Shown"), ("hidden", "Hidden")];
            if i > 0 {
                opts.push(("up", "Move up"));
            }
            if i + 1 < n {
                opts.push(("down", "Move down"));
            }
            // Always a picker, so Move up/down are there for the mouse too.
            if opts.len() < 4 {
                opts.push(("keep", "—"));
            }
            let row = Row::choice(
                Id::KeyArg("home-row", r.key.clone()),
                &r.title,
                &opts,
                if r.shown { "shown" } else { "hidden" },
                if i == 0 { "Select a row to show, hide or move it" } else { "" },
            );
            rows.push(if i == 0 { row.in_section("Rows, top to bottom") } else { row });
        }
        let libs: Vec<_> = self.libraries.iter().filter(|l| crate::screens::home::is_video_library(&l.collection_type)).collect();
        for (i, l) in libs.into_iter().enumerate() {
            let row = Row::toggle(
                Id::KeyArg("library", l.id.clone()),
                &l.name,
                !self.settings.home.hidden_libraries.contains(&l.id),
                if i == 0 { "Off hides the library from the top bar and its Latest row" } else { "" },
            );
            rows.push(if i == 0 { row.in_section("Libraries") } else { row });
        }
        rows
    }

    /// Show, hide or move a Home row; the arrangement is saved in full so it stays put.
    fn home_row_choice(&mut self, key: &str, value: &str) {
        let layout = crate::screens::home::home_layout(&self.settings.home, &self.libraries);
        let mut prefs: Vec<crate::settings::HomeRowPref> =
            layout.iter().map(|r| crate::settings::HomeRowPref { key: r.key.clone(), shown: r.shown }).collect();
        let Some(i) = prefs.iter().position(|p| p.key == key) else { return };
        match value {
            "shown" => prefs[i].shown = true,
            "hidden" => prefs[i].shown = false,
            "up" if i > 0 => {
                prefs.swap(i, i - 1);
                self.settings_ui.focus -= 1;
            }
            "down" if i + 1 < prefs.len() => {
                prefs.swap(i, i + 1);
                self.settings_ui.focus += 1;
            }
            _ => return,
        }
        // Keep rows of hidden libraries, so they come back where they were.
        for old in &self.settings.home.rows {
            if !prefs.iter().any(|p| p.key == old.key) {
                prefs.push(old.clone());
            }
        }
        self.settings.home.rows = prefs;
        self.home.loaded_once = false;
    }

    pub(crate) fn set_toggle_key(&mut self, key: &str, arg: Option<&str>, on: bool) {
        match (key, arg) {
            ("passthrough", Some(codec)) => {
                let list = &mut self.settings.audio.passthrough;
                list.retain(|c| c != codec);
                if on {
                    list.push(codec.to_string());
                }
            }
            ("smooth", _) => self.settings.video.smooth_motion = on,
            ("ambient", _) => {
                self.settings.ambient.enabled = on;
                self.ambient_test = None;
            }
            ("level-shows", _) => self.settings.audio.level_shows = on,
            ("check-updates", _) => self.settings.check_updates = on,
            ("sub-override", _) => self.settings.subtitles.override_styled = on,
            ("autoplay", _) => self.settings.playback.autoplay_next = on,
            ("theme-music", _) => self.settings.theme_music = on,
            ("library", Some(id)) => {
                let h = &mut self.settings.home.hidden_libraries;
                h.retain(|x| x != id);
                if !on {
                    h.push(id.to_string());
                }
                let libs = self.libraries.clone();
                self.set_tabs(libs);
                self.home.loaded_once = false;
            }
            ("match-refresh", _) => {
                self.settings.video.match_refresh = on;
                if !on {
                    self.restore_refresh_rate();
                }
            }
            _ => {}
        }
    }

    pub(crate) fn set_choice_key(&mut self, key: &str, arg: Option<&str>, value: &str) {
        if let ("home-row", Some(row)) = (key, arg) {
            return self.home_row_choice(row, value);
        }
        if let ("saved-account", Some(acc)) = (key, arg) {
            return self.saved_account_choice(acc, value);
        }
        match key {
            "audio-device" => {
                self.settings.audio.device = value.into();
                self.stop_speaker_test();
                self.refresh_audio_output();
            }
            "lip-sync" => self.set_lip_sync_ms(value),
            "audio-channels" => {
                self.settings.audio.channels = value.into();
                self.stop_speaker_test();
            }
            "hwdec" => self.settings.video.hwdec = value.into(),
            "alang" => self.settings.subtitles.audio_language = value.into(),
            "slang" => self.settings.subtitles.subtitle_language = value.into(),
            "sub-mode" => {
                self.settings.subtitles.mode = value.into();
                self.apply_track_preferences();
            }
            "sub-size" => self.settings.subtitles.size = value.into(),
            "sub-font" => self.settings.subtitles.font = value.into(),
            "sub-color" => self.settings.subtitles.color = value.into(),
            "sub-bg" => self.settings.subtitles.background = value.into(),
            "sub-pos" => self.settings.subtitles.position = value.into(),
            "skip-back" => self.settings.playback.skip_back_seconds = value.parse().unwrap_or(10),
            "skip-forward" => self.settings.playback.skip_forward_seconds = value.parse().unwrap_or(30),
            "skip-intro" => self.settings.playback.skip_intro = value.into(),
            "next-prompt" => self.settings.playback.next_prompt = value.into(),
            "still-watching" => self.settings.playback.still_watching_after = value.parse().unwrap_or(0),
            "bitrate" => self.settings.playback.max_bitrate_mbps = value.parse().unwrap_or(0),
            "screensaver" => self.settings.screensaver_minutes = value.parse().unwrap_or(0),
            "quality" => self.settings.video.quality = value.into(),
            "ambient-priority" => self.settings.ambient.priority = value.parse().unwrap_or(100),
            "ambient-fps" => self.settings.ambient.fps = value.parse().unwrap_or(25),
            "ambient-offset" => self.settings.ambient.offset_ms = value.parse().unwrap_or(0),
            _ => {}
        }
    }

    pub(crate) fn settings_action_key(&mut self, key: &str, arg: Option<String>) {
        match key {
            "test-all" => self.speaker_test_play(None),
            "add-account" => self.add_account(),
            "quick-connect" => self.start_quick_connect_approval(),
            "test-one" => self.speaker_test_play(arg.as_deref()),
            "update" => self.update_action(),
            "ambient-address" => self.ambient_edit_address(),
            "ambient-test" => self.ambient_run_test(),
            "audio-caps" => {
                self.audio_caps = crate::audio_caps::detect();
                self.refresh_settings();
            }
            k => {
                self.profile_action(k);
            }
        }
    }

    pub(crate) fn settings_page_opened(&mut self, page: Page) {
        if page == Page::Account {
            self.load_me();
        }
        if page == Page::Audio {
            self.audio_devices = self.player.audio_devices();
            self.audio_caps = crate::audio_caps::detect();
            self.refresh_audio_output();
        }
    }

    pub(crate) fn settings_page_closed(&mut self, page: Page) {
        if page == Page::SpeakerTest {
            self.stop_speaker_test();
        }
    }

    fn stop_speaker_test(&mut self) {
        if let Some(mut t) = self.speaker_test.take() {
            t.stop();
        }
        self.speaker_last_playing = None;
    }

    pub(crate) fn sync_speaker_test(&self) {
        let Some(ui) = self.ui() else { return };
        let s = ui.global::<SettingsState>();
        s.set_sub_preview_on(self.settings_ui.page == Page::Subtitles);
        s.set_sub_preview(subtitle_look(&self.settings.subtitles).1);
        let on = self.settings_ui.page == Page::SpeakerTest;
        s.set_speaker_test(on);
        if !on {
            return;
        }
        let layout = self.test_layout();
        let playing = self.speaker_test.as_ref().and_then(|t| t.playing()).map(|s| s.channel);
        let items: Vec<SpeakerVm> = player::speakers(&layout)
            .into_iter()
            .map(|sp| {
                let (x, y) = speaker_position(sp.channel, &layout);
                SpeakerVm {
                    label: sp.label.into(),
                    short: sp.channel.into(),
                    x,
                    y,
                    playing: playing == Some(sp.channel),
                    sub: sp.channel == "LFE",
                }
            })
            .collect();
        sync_list(s.get_speakers(), items, |m| s.set_speakers(m));
    }

    /// Applies the video, audio and subtitle settings to mpv (now and for the next file).
    pub(crate) fn apply_player_settings(&mut self) {
        let a = &self.settings.audio;
        let p = &self.player;
        let _ = p.set("audio-device", if a.device.is_empty() { "auto" } else { &a.device });
        let _ = p.set("audio-channels", if a.channels == "auto" { "auto-safe" } else { &a.channels });
        // On Android a format the output can't take plays as silence: those stay decoded.
        #[cfg(target_os = "android")]
        let caps = crate::audio_caps::detect();
        let spdif: Vec<&str> = PASSTHROUGH
            .iter()
            .map(|(c, _)| *c)
            .filter(|c| a.passthrough.iter().any(|x| x == c))
            .filter(|_c| {
                #[cfg(target_os = "android")]
                return caps.iter().any(|o| o.supports(_c));
                #[cfg(not(target_os = "android"))]
                true
            })
            .collect();
        let _ = p.set("audio-spdif", &spdif.join(","));

        let v = &self.settings.video;
        let _ = p.set("hwdec", if v.hwdec.is_empty() { "auto-safe" } else { &v.hwdec });
        let quality: &[(&str, &str)] = match v.quality.as_str() {
            "fast" => &[("scale", "bilinear"), ("cscale", "bilinear"), ("dscale", "bilinear"), ("deband", "no"), ("dither-depth", "no"), ("correct-downscaling", "no"), ("sigmoid-upscaling", "no")],
            "high" => &[("scale", "ewa_lanczossharp"), ("cscale", "ewa_lanczossharp"), ("dscale", "mitchell"), ("deband", "yes"), ("dither-depth", "auto"), ("correct-downscaling", "yes"), ("sigmoid-upscaling", "yes")],
            _ => &[("scale", "lanczos"), ("cscale", "lanczos"), ("dscale", "hermite"), ("deband", "no"), ("dither-depth", "auto"), ("correct-downscaling", "yes"), ("sigmoid-upscaling", "yes")],
        };
        for (k, val) in quality {
            let _ = p.set(k, val);
        }
        let sub = &self.settings.subtitles;
        let langs = |c: &str| if c.is_empty() { String::new() } else { player::language_codes(c).join(",") };
        let _ = p.set("alang", &langs(&sub.audio_language));
        let _ = p.set("slang", &langs(&sub.subtitle_language));
        let (look, _) = subtitle_look(sub);
        for (k, val) in look {
            let _ = p.set(k, &val);
        }
        if v.smooth_motion {
            let _ = p.set("video-sync", "display-resample");
            let _ = p.set("interpolation", "yes");
            let _ = p.set("tscale", "oversample");
        } else {
            let _ = p.set("video-sync", "audio");
            let _ = p.set("interpolation", "no");
        }
        // Where the app draws subtitles itself, in the same look.
        if let Some(ui) = self.ui() {
            ui.global::<crate::PlayerState>().set_caption_look(subtitle_look(sub).1);
        }
        // Android TV: the TV's decoder straight onto its video layer; the picture settings
        // above are for mpv's own rendering, which isn't used there.
        #[cfg(target_os = "android")]
        {
            let _ = p.set("hwdec", "mediacodec");
            let _ = p.set("video-sync", "audio");
            let _ = p.set("interpolation", "no");
        }
    }
}
