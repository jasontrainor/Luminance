//! Thin wrapper over libmpv for embedding: mpv renders into the host's OpenGL context
//! (`vo=libmpv`), and the host owns the window.

use crate::audio::AudioPreset;
use libmpv2::Mpv;
use std::cell::{Cell, RefCell};

pub use libmpv2::Error as MpvError;
pub use libmpv2::render;

/// An audio or subtitle track as mpv lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    /// mpv track id (`aid`/`sid` value).
    pub id: i64,
    pub kind: TrackKind,
    pub title: String,
    pub lang: String,
    pub codec: String,
    pub channels: i64,
    pub external: bool,
    pub selected: bool,
    pub default: bool,
    /// Subtitles for foreign-language parts only.
    pub forced: bool,
}

/// An audio output mpv can use.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioDevice {
    /// mpv `audio-device` value ("auto", "pipewire/alsa_output.pci-…").
    pub name: String,
    pub description: String,
}

/// A chapter of the loaded file.
#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub start: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Audio,
    Subtitle,
}

impl Track {
    /// "English · AC3 5.1", "Commentary · English", "Track 2".
    pub fn label(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.title.is_empty() {
            parts.push(self.title.clone());
        }
        if !self.lang.is_empty() && !self.title.to_lowercase().contains(&self.lang.to_lowercase()) {
            parts.push(language_name(&self.lang).to_string());
        }
        if self.kind == TrackKind::Audio {
            let ch = match self.channels {
                0 => String::new(),
                1 => "Mono".into(),
                2 => "Stereo".into(),
                6 => "5.1".into(),
                8 => "7.1".into(),
                n => format!("{n} ch"),
            };
            let codec = self.codec.to_uppercase();
            let tech = [codec, ch].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
            if !tech.is_empty() {
                parts.push(tech);
            }
        } else if self.external {
            parts.push("External".into());
        }
        if parts.is_empty() {
            format!("Track {}", self.id)
        } else {
            parts.join(" · ")
        }
    }
}

/// English name for common ISO 639 codes; the code itself otherwise.
pub fn language_name(code: &str) -> &str {
    match code {
        "eng" | "en" => "English",
        "jpn" | "ja" => "Japanese",
        "spa" | "es" => "Spanish",
        "fre" | "fra" | "fr" => "French",
        "ger" | "deu" | "de" => "German",
        "ita" | "it" => "Italian",
        "por" | "pt" => "Portuguese",
        "rus" | "ru" => "Russian",
        "chi" | "zho" | "zh" => "Chinese",
        "kor" | "ko" => "Korean",
        "dut" | "nld" | "nl" => "Dutch",
        "swe" | "sv" => "Swedish",
        "nor" | "no" => "Norwegian",
        "dan" | "da" => "Danish",
        "fin" | "fi" => "Finnish",
        "pol" | "pl" => "Polish",
        "hin" | "hi" => "Hindi",
        "ara" | "ar" => "Arabic",
        "mao" | "mri" | "mi" => "Māori",
        "und" => "Unknown",
        other => other,
    }
}

/// A snapshot of what the UI shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlaybackState {
    pub loaded: bool,
    pub paused: bool,
    pub position: f64,
    pub duration: f64,
    pub title: String,
    pub buffering: bool,
    pub eof: bool,
    pub volume: f64,
    pub muted: bool,
}

pub struct Player {
    mpv: &'static Mpv,
    preset: Cell<AudioPreset>,
    /// Layout the current `af` chain was built for, so a track change can rebuild it.
    applied_layout: RefCell<String>,
}

impl Player {
    /// Creates the mpv instance. It lives for the rest of the process: render contexts borrow
    /// it for `'static`, and one instance is reused for every file.
    pub fn new() -> Result<Self, MpvError> {
        let mpv = Mpv::with_initializer(|init| {
            init.set_property("vo", "libmpv")?;
            init.set_property("hwdec", "auto-safe")?;
            init.set_property("keep-open", "yes")?;
            init.set_property("idle", "yes")?;
            init.set_property("osc", false)?;
            init.set_property("input-default-bindings", false)?;
            init.set_property("input-vo-keyboard", false)?;
            init.set_property("terminal", false)?;
            // Debug aid: LUMINANCE_MPV_LOG=/path/to/mpv.log writes mpv's verbose log.
            if let Ok(path) = std::env::var("LUMINANCE_MPV_LOG") {
                init.set_property("log-file", path.as_str())?;
                init.set_property("msg-level", "all=v")?;
            }
            // Debug aid: LUMINANCE_SILENT=1 sends audio nowhere (tests that play video).
            if std::env::var_os("LUMINANCE_SILENT").is_some() {
                init.set_property("ao", "null")?;
            }
            Ok(())
        })?;
        Ok(Self {
            mpv: Box::leak(Box::new(mpv)),
            preset: Cell::new(AudioPreset::Off),
            applied_layout: RefCell::new(String::new()),
        })
    }

    pub fn mpv(&self) -> &'static Mpv {
        self.mpv
    }

    pub fn load(&self, url: &str) -> Result<(), MpvError> {
        self.load_at(url, 0.0)
    }

    /// Loads `url` and starts at `start` seconds (0 = beginning).
    pub fn load_at(&self, url: &str, start: f64) -> Result<(), MpvError> {
        let start = if start > 0.0 { format!("{start:.3}") } else { "none".into() };
        self.mpv.set_property("start", start.as_str())?;
        self.mpv.command("loadfile", &[url, "replace"])
    }

    pub fn set_pause(&self, paused: bool) -> Result<(), MpvError> {
        self.mpv.set_property("pause", paused)
    }

    pub fn set_volume(&self, percent: f64) -> Result<(), MpvError> {
        self.mpv.set_property("volume", percent.clamp(0.0, 130.0))
    }

    pub fn set_mute(&self, muted: bool) -> Result<(), MpvError> {
        self.mpv.set_property("mute", muted)
    }

    /// Selects an audio track by mpv id.
    pub fn set_audio_track(&self, id: i64) -> Result<(), MpvError> {
        self.mpv.set_property("aid", id)
    }

    /// Selects a subtitle track by mpv id, or turns subtitles off.
    pub fn set_subtitle_track(&self, id: Option<i64>) -> Result<(), MpvError> {
        match id {
            Some(id) => self.mpv.set_property("sid", id),
            None => self.mpv.set_property("sid", "no"),
        }
    }

    /// Adds an external subtitle file without selecting it.
    pub fn add_subtitle(&self, url: &str, title: &str, lang: &str) -> Result<(), MpvError> {
        self.mpv.command("sub-add", &[url, "auto", title, lang])
    }

    /// Audio and subtitle tracks of the loaded file.
    pub fn tracks(&self) -> Vec<Track> {
        let n = self.mpv.get_property::<i64>("track-list/count").unwrap_or(0);
        let mut out = Vec::new();
        for i in 0..n {
            let get = |k: &str| self.mpv.get_property::<String>(&format!("track-list/{i}/{k}")).unwrap_or_default();
            let flag = |k: &str| self.mpv.get_property::<bool>(&format!("track-list/{i}/{k}")).unwrap_or(false);
            let kind = match get("type").as_str() {
                "audio" => TrackKind::Audio,
                "sub" => TrackKind::Subtitle,
                _ => continue,
            };
            out.push(Track {
                id: self.mpv.get_property::<i64>(&format!("track-list/{i}/id")).unwrap_or(0),
                kind,
                title: get("title"),
                lang: get("lang"),
                codec: get("codec"),
                channels: self.mpv.get_property::<i64>(&format!("track-list/{i}/demux-channel-count")).unwrap_or(0),
                external: flag("external"),
                selected: flag("selected"),
                default: flag("default"),
                // External files can't carry the flag; their names usually do.
                forced: flag("forced") || get("title").to_lowercase().contains("forced"),
            });
        }
        out
    }

    pub fn toggle_pause(&self) -> Result<(), MpvError> {
        self.mpv.command("cycle", &["pause"])
    }

    pub fn seek_relative(&self, seconds: f64) -> Result<(), MpvError> {
        self.mpv.command("seek", &[&seconds.to_string(), "relative"])
    }

    pub fn seek_absolute(&self, seconds: f64) -> Result<(), MpvError> {
        self.mpv.command("seek", &[&seconds.to_string(), "absolute"])
    }

    pub fn stop(&self) -> Result<(), MpvError> {
        self.mpv.command("stop", &[])
    }

    pub fn audio_preset(&self) -> AudioPreset {
        self.preset.get()
    }

    /// Switches the audio chain immediately, even mid-playback.
    pub fn set_audio_preset(&self, preset: AudioPreset) -> Result<(), MpvError> {
        self.preset.set(preset);
        self.apply_audio_chain(&self.channel_layout())
    }

    /// Call periodically (or on audio track change): rebuilds the chain when the track's
    /// channel layout differs from the one it was built for.
    pub fn refresh_audio_chain(&self) -> Result<(), MpvError> {
        let layout = self.channel_layout();
        if *self.applied_layout.borrow() != layout {
            self.apply_audio_chain(&layout)?;
        }
        Ok(())
    }

    /// The af chain in effect, as mpv reports it.
    pub fn active_audio_filters(&self) -> String {
        self.mpv.get_property::<String>("af").unwrap_or_default()
    }

    fn channel_layout(&self) -> String {
        self.mpv
            .get_property::<String>("audio-params/channels")
            .unwrap_or_else(|_| "stereo".into())
    }

    fn apply_audio_chain(&self, layout: &str) -> Result<(), MpvError> {
        let af = self.preset.get().mpv_af(layout);
        self.mpv.set_property("af", af.as_str())?;
        *self.applied_layout.borrow_mut() = layout.to_string();
        Ok(())
    }

    /// Sets an mpv option or property from a string (`audio-channels` = `5.1`).
    pub fn set(&self, name: &str, value: &str) -> Result<(), MpvError> {
        self.mpv.set_property(name, value)
    }

    /// An mpv property as a string, if it has one.
    pub fn get(&self, name: &str) -> Option<String> {
        self.mpv.get_property::<String>(name).ok()
    }

    /// An mpv property as a number.
    pub fn get_f64(&self, name: &str) -> Option<f64> {
        self.mpv.get_property::<f64>(name).ok()
    }

    /// Audio outputs mpv can see (the first is "auto", the system default).
    pub fn audio_devices(&self) -> Vec<AudioDevice> {
        let n = self.mpv.get_property::<i64>("audio-device-list/count").unwrap_or(0);
        (0..n)
            .map(|i| AudioDevice {
                name: self.mpv.get_property::<String>(&format!("audio-device-list/{i}/name")).unwrap_or_default(),
                description: self
                    .mpv
                    .get_property::<String>(&format!("audio-device-list/{i}/description"))
                    .unwrap_or_default(),
            })
            .filter(|d| !d.name.is_empty())
            .collect()
    }

    /// Chapters of the loaded file.
    pub fn chapters(&self) -> Vec<Chapter> {
        let n = self.mpv.get_property::<i64>("chapter-list/count").unwrap_or(0);
        (0..n)
            .map(|i| Chapter {
                title: self.mpv.get_property::<String>(&format!("chapter-list/{i}/title")).unwrap_or_default(),
                start: self.mpv.get_property::<f64>(&format!("chapter-list/{i}/time")).unwrap_or(0.0),
            })
            .collect()
    }

    /// Read any mpv property as a string, for diagnostics.
    pub fn property_string(&self, name: &str) -> String {
        self.mpv.get_property::<String>(name).unwrap_or_else(|e| format!("<{e}>"))
    }

    pub fn state(&self) -> PlaybackState {
        let m = self.mpv;
        let idle = m.get_property::<bool>("idle-active").unwrap_or(true);
        PlaybackState {
            loaded: !idle,
            paused: m.get_property::<bool>("pause").unwrap_or(false),
            position: m.get_property::<f64>("time-pos").unwrap_or(0.0),
            duration: m.get_property::<f64>("duration").unwrap_or(0.0),
            title: m.get_property::<String>("media-title").unwrap_or_default(),
            buffering: m.get_property::<bool>("paused-for-cache").unwrap_or(false)
                || (!idle && m.get_property::<bool>("seeking").unwrap_or(false)),
            eof: m.get_property::<bool>("eof-reached").unwrap_or(false),
            volume: m.get_property::<f64>("volume").unwrap_or(100.0),
            muted: m.get_property::<bool>("mute").unwrap_or(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Creates an idle mpv (nothing loaded, nothing played) and checks it accepts each
    /// preset's `af` string.
    #[test]
    fn mpv_accepts_preset_chains() {
        let p = Player::new().expect("libmpv init");
        for preset in AudioPreset::BUILT_IN {
            p.set_audio_preset(preset).unwrap_or_else(|e| panic!("{preset:?}: {e}"));
            let active = p.active_audio_filters();
            assert_eq!(active.is_empty(), preset == AudioPreset::Off, "{preset:?}: {active}");
        }
        assert!(!p.state().loaded);
    }

    /// Every option the app's settings set must be accepted by mpv, or the setting would
    /// silently do nothing.
    #[test]
    fn mpv_accepts_settings_options() {
        let p = Player::new().expect("libmpv init");
        let opts = [
            ("audio-device", "auto"), ("audio-channels", "auto-safe"), ("audio-channels", "5.1"),
            ("audio-channels", "7.1"), ("audio-spdif", "ac3,eac3,truehd,dts,dts-hd"), ("audio-spdif", ""),
            ("hwdec", "auto-safe"), ("hwdec", "no"),
            ("scale", "bilinear"), ("scale", "lanczos"), ("scale", "ewa_lanczossharp"),
            ("cscale", "ewa_lanczossharp"), ("dscale", "mitchell"), ("dscale", "hermite"),
            ("deband", "yes"), ("dither-depth", "auto"), ("dither-depth", "no"),
            ("correct-downscaling", "yes"), ("sigmoid-upscaling", "yes"),
            ("video-sync", "display-resample"), ("video-sync", "audio"), ("interpolation", "yes"),
            ("tscale", "oversample"),
            ("alang", "eng,en"), ("slang", "eng,en"), ("sub-scale", "1.25"), ("sub-font", "sans-serif"),
            ("sub-color", "#FFFFFF00"), ("sub-border-style", "opaque-box"), ("sub-border-style", "outline-and-shadow"),
            ("sub-back-color", "#C0000000"), ("sub-shadow-offset", "2"), ("sub-pos", "90"),
            ("sub-ass-override", "force"), ("sub-ass-override", "yes"),
            ("speed", "1.25"), ("audio-delay", "0.1"), ("sub-delay", "-0.2"),
            ("video-aspect-override", "16:9"), ("video-aspect-override", "-1"), ("panscan", "1.0"),
            ("video-zoom", "0.1"),
        ];
        for (k, v) in opts {
            p.set(k, v).unwrap_or_else(|e| panic!("{k}={v}: {e}"));
        }
    }
}
