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
    /// Stable id for this install, sent to Jellyfin as DeviceId.
    pub device_id: String,
    /// Let the phone remote connect.
    pub remote_enabled: bool,
    /// Values for the Custom sound preset.
    pub custom_sound: CustomSound,
    /// Sort and filters per library, keyed by library id.
    pub library_views: BTreeMap<String, crate::screens::filters::LibraryView>,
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
            device_id: String::new(),
            remote_enabled: true,
            custom_sound: CustomSound::default(),
            library_views: BTreeMap::new(),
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
