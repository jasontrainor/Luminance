//! User settings, stored as TOML in `$XDG_CONFIG_HOME/jf_fe/settings.toml`.

use anyhow::Context;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum StartMode {
    #[default]
    Windowed,
    Fullscreen,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    /// How the app opens. Toggling full-screen at runtime does not change this.
    pub start_mode: StartMode,
    /// Last windowed size in logical pixels, restored on the next windowed start.
    pub window_width: f32,
    pub window_height: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { start_mode: StartMode::Windowed, window_width: 1280.0, window_height: 720.0 }
    }
}

impl Settings {
    pub fn path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("jf_fe").join("settings.toml"))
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
