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

impl App {
    pub(crate) fn video_rows(&self) -> Vec<Row> {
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
        ];
        for (i, (codec, label)) in PASSTHROUGH.iter().enumerate() {
            let row = Row::toggle(
                Id::KeyArg("passthrough", codec.to_string()),
                label,
                a.passthrough.iter().any(|c| c == codec),
                if i == 0 {
                    "Send this format untouched to an AV receiver or soundbar. Sound presets and volume don't apply to it."
                } else {
                    ""
                },
            );
            rows.push(if i == 0 { row.in_section("Passthrough (HDMI / optical)") } else { row });
        }
        rows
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
        Vec::new()
    }

    pub(crate) fn playback_rows(&self) -> Vec<Row> {
        Vec::new()
    }

    pub(crate) fn home_rows(&self) -> Vec<Row> {
        Vec::new()
    }

    pub(crate) fn account_rows(&self) -> Vec<Row> {
        let s = self.client.as_ref().and_then(|c| c.session());
        vec![
            Row::action(
                Id::Key("account"),
                s.as_ref().map(|s| s.user_name.clone()).unwrap_or_default(),
                s.as_ref().and_then(|s| s.server_name.clone()).unwrap_or_default(),
                s.map(|s| s.server_url).unwrap_or_default(),
            ),
            Row::action(Id::SignOut, "Sign out", "", ""),
        ]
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
        let _ = arg;
        match key {
            "audio-device" => {
                self.settings.audio.device = value.into();
                self.stop_speaker_test();
            }
            "audio-channels" => {
                self.settings.audio.channels = value.into();
                self.stop_speaker_test();
            }
            "hwdec" => self.settings.video.hwdec = value.into(),
            "quality" => self.settings.video.quality = value.into(),
            _ => {}
        }
    }

    pub(crate) fn settings_action_key(&mut self, key: &str, arg: Option<String>) {
        match key {
            "test-all" => self.speaker_test_play(None),
            "test-one" => self.speaker_test_play(arg.as_deref()),
            _ => {}
        }
    }

    pub(crate) fn settings_page_opened(&mut self, page: Page) {
        if page == Page::Audio {
            self.audio_devices = self.player.audio_devices();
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
        let spdif: Vec<&str> =
            PASSTHROUGH.iter().map(|(c, _)| *c).filter(|c| a.passthrough.iter().any(|x| x == c)).collect();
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
        if v.smooth_motion {
            let _ = p.set("video-sync", "display-resample");
            let _ = p.set("interpolation", "yes");
            let _ = p.set("tscale", "oversample");
        } else {
            let _ = p.set("video-sync", "audio");
            let _ = p.set("interpolation", "no");
        }
    }
}
