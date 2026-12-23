//! User settings, stored as TOML in `$XDG_CONFIG_HOME/luminance/settings.toml`.

use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum StartMode {
    #[default]
    Windowed,
    Fullscreen,
}

/// The Custom sound preset's compressor values.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct CustomSound {
    pub threshold_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub makeup_db: f32,
}

impl Default for CustomSound {
    fn default() -> Self {
        let p = player::CompressorParams::NIGHT;
        Self { threshold_db: p.threshold_db, ratio: p.ratio, attack_ms: p.attack_ms, release_ms: p.release_ms, makeup_db: p.makeup_db }
    }
}

impl CustomSound {
    pub fn params(&self) -> player::CompressorParams {
        player::CompressorParams {
            threshold_db: self.threshold_db,
            ratio: self.ratio,
            attack_ms: self.attack_ms,
            release_ms: self.release_ms,
            makeup_db: self.makeup_db,
        }
        .clamped()
    }
}

/// Video output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct VideoSettings {
    /// mpv hwdec: "auto-safe" or "no".
    pub hwdec: String,
    /// Scaling quality: "fast", "default" or "high".
    pub quality: String,
    /// Resample audio to the display and blend frames (smoother pans).
    pub smooth_motion: bool,
    /// Switch the display's refresh rate to suit the video while playing (KDE).
    pub match_refresh: bool,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self { hwdec: "auto-safe".into(), quality: "default".into(), smooth_motion: false, match_refresh: false }
    }
}

/// Ambient light: the playing picture sent to HyperHDR, which lights LEDs behind the TV.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct AmbientSettings {
    pub enabled: bool,
    /// HyperHDR's FlatBuffers server, "host:port".
    pub address: String,
    /// HyperHDR priority, 50–250: lower wins over its other inputs (its own capture is 240+).
    pub priority: i32,
    /// Pictures per second.
    pub fps: u32,
    /// Lights ahead of (positive) or behind the picture, in ms, where they come from a copy
    /// of the film (Android TV): evens out the TV's own picture delay.
    pub offset_ms: i32,
}

impl Default for AmbientSettings {
    fn default() -> Self {
        Self { enabled: false, address: "localhost:19400".into(), priority: 100, fps: 25, offset_ms: 0 }
    }
}

/// Audio output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct AudioSettings {
    /// mpv audio-device name; "auto" for the system default.
    pub device: String,
    /// Speaker layout: "auto", "stereo", "5.1" or "7.1".
    pub channels: String,
    /// Formats sent untouched to an AV receiver or soundbar: ac3, eac3, dts, dts-hd, truehd.
    pub passthrough: Vec<String>,
    /// Learn how loud each show is and start the next episode at an even level.
    pub level_shows: bool,
    /// Lip sync: audio delay in seconds for each output (keyed by device name).
    pub delays: BTreeMap<String, f64>,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self { device: "auto".into(), channels: "auto".into(), passthrough: Vec::new(), level_shows: true, delays: BTreeMap::new() }
    }
}

/// How loud a show (or film) turned out, learned while it played.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct LearnedLoudness {
    /// Integrated loudness of the original sound, in LUFS.
    pub lufs: f32,
    /// Episodes it was learned from.
    pub plays: u32,
}

/// Preferred languages and how subtitles look.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct SubtitleSettings {
    /// ISO 639-2 code, empty for the file's default.
    pub audio_language: String,
    pub subtitle_language: String,
    /// "off", "on", "forced" (foreign parts only) or "smart" (on when the audio isn't
    /// in the subtitle language).
    pub mode: String,
    /// "small", "normal", "large", "huge".
    pub size: String,
    /// Font family ("" for the default).
    pub font: String,
    /// "white", "yellow", "cyan", "green".
    pub color: String,
    /// "outline", "shadow", "box".
    pub background: String,
    /// "bottom", "raised", "high".
    pub position: String,
    /// Apply these to styled (ASS) subtitles too.
    pub override_styled: bool,
}

impl Default for SubtitleSettings {
    fn default() -> Self {
        Self {
            audio_language: String::new(),
            subtitle_language: String::new(),
            mode: "smart".into(),
            size: "normal".into(),
            font: String::new(),
            color: "white".into(),
            background: "outline".into(),
            position: "bottom".into(),
            override_styled: false,
        }
    }
}

/// Playback behaviour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct PlaybackSettings {
    pub skip_back_seconds: u32,
    pub skip_forward_seconds: u32,
    /// Play the next episode when one ends.
    pub autoplay_next: bool,
    /// When to offer the next episode: "credits", "end" (last 30 s) or "off".
    pub next_prompt: String,
    /// Ask "Still watching?" after this many episodes in a row without input; 0 = never.
    pub still_watching_after: u32,
    /// Intros and recaps: "ask" (button), "auto" or "off".
    pub skip_intro: String,
    /// Maximum streaming bitrate in Mbit/s; 0 = original quality (direct play).
    pub max_bitrate_mbps: u32,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            skip_back_seconds: 10,
            skip_forward_seconds: 30,
            autoplay_next: true,
            next_prompt: "credits".into(),
            still_watching_after: 3,
            skip_intro: "ask".into(),
            max_bitrate_mbps: 0,
        }
    }
}

/// One Home row: its key ("resume", "nextup", "latest:<library id>", "upcoming",
/// "favourites") and whether it shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct HomeRowPref {
    pub key: String,
    pub shown: bool,
}

/// Home screen layout.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct HomeSettings {
    /// Row order and visibility; rows not listed show after these, in the usual order.
    pub rows: Vec<HomeRowPref>,
    /// Library ids left out of the top bar and Home.
    pub hidden_libraries: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    /// How the app opens. Toggling full-screen at runtime does not change this.
    pub start_mode: StartMode,
    /// Last windowed size in logical pixels, restored on the next windowed start.
    pub window_width: f32,
    pub window_height: f32,
    /// Sound preset for anything without a remembered one: off, normalize, night, dialog_boost.
    pub default_audio_preset: String,
    /// Remember the sound preset per series (and per movie).
    pub remember_audio_preset: bool,
    /// Remembered presets, keyed by series id or movie id.
    pub audio_presets: BTreeMap<String, String>,
    /// Remember the volume per series (and per movie).
    pub remember_volume: bool,
    /// Remembered volumes (mpv percent), keyed by series id or movie id.
    pub volumes: BTreeMap<String, f64>,
    /// Learned loudness, keyed by series id or movie id.
    pub loudness: BTreeMap<String, LearnedLoudness>,
    /// Stable id for this install, sent to Jellyfin as DeviceId.
    pub device_id: String,
    /// Let the phone remote connect.
    pub remote_enabled: bool,
    /// Values for the Custom sound preset.
    pub custom_sound: CustomSound,
    /// Sort and filters per library, keyed by library id.
    pub library_views: BTreeMap<String, crate::screens::filters::LibraryView>,
    /// Clock style: "system", "24h" or "12h".
    pub time_format: String,
    /// Play a show's or film's theme music on its page.
    pub theme_music: bool,
    /// Minutes without input before the screensaver starts; 0 = never.
    pub screensaver_minutes: u32,
    /// Look for a new version once a day.
    pub check_updates: bool,
    /// Episodes by theme: what follows an episode started from the list is the rest of the
    /// list in a random order (else in the list's order).
    pub theme_shuffle: bool,
    pub video: VideoSettings,
    pub ambient: AmbientSettings,
    pub audio: AudioSettings,
    pub subtitles: SubtitleSettings,
    pub playback: PlaybackSettings,
    pub home: HomeSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            start_mode: StartMode::Windowed,
            window_width: 1280.0,
            window_height: 720.0,
            default_audio_preset: "off".into(),
            remember_audio_preset: true,
            audio_presets: BTreeMap::new(),
            remember_volume: true,
            volumes: BTreeMap::new(),
            loudness: BTreeMap::new(),
            device_id: String::new(),
            remote_enabled: true,
            custom_sound: CustomSound::default(),
            library_views: BTreeMap::new(),
            time_format: "system".into(),
            theme_music: false,
            screensaver_minutes: 0,
            check_updates: true,
            theme_shuffle: false,
            video: VideoSettings::default(),
            ambient: AmbientSettings::default(),
            audio: AudioSettings::default(),
            subtitles: SubtitleSettings::default(),
            playback: PlaybackSettings::default(),
            home: HomeSettings::default(),
        }
    }
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("luminance").join("settings.toml"))
    }

    /// Missing or unreadable settings fall back to defaults; a broken file is reported, not fatal.
    pub fn load() -> Self {
        let Some(path) = Self::path() else { return Self::default() };
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                eprintln!("settings: ignoring {}: {e}", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// Loads settings and makes sure a device id exists.
    pub fn load_or_init() -> Self {
        let mut s = Self::load();
        if s.device_id.is_empty() {
            s.device_id = uuid::Uuid::new_v4().simple().to_string();
            let _ = s.save();
        }
        s
    }

    /// The app was called jf_fe before it was named Luminance: move its settings, sign-in and
    /// caches to the new folders once, so nobody has to sign in again.
    pub fn migrate_old_dirs() {
        for base in [dirs::config_dir(), dirs::cache_dir()].into_iter().flatten() {
            let (old, new) = (base.join("jf_fe"), base.join("luminance"));
            if old.is_dir()
                && !new.exists()
                && let Err(e) = std::fs::rename(&old, &new)
            {
                eprintln!("moving {} to {}: {e}", old.display(), new.display());
            }
        }
    }

    pub fn config_dir() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("luminance"))
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::path().context("no config directory")?;
        std::fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, toml::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_fills_missing_fields() {
        let s = Settings { start_mode: StartMode::Fullscreen, ..Default::default() };
        let text = toml::to_string_pretty(&s).unwrap();
        assert!(text.contains("start-mode = \"fullscreen\""));
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), s);
        let partial: Settings = toml::from_str("start-mode = \"fullscreen\"").unwrap();
        assert_eq!(partial.window_width, 1280.0);
    }
}
