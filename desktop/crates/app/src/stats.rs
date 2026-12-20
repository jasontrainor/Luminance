//! Things Luminance keeps count of, in `$XDG_CONFIG_HOME/luminance/stats.json`: time saved by
//! skipping intros, recaps and credits, and how long recent startups took.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Startups kept for the report.
const RUNS_KEPT: usize = 20;

/// How long one startup took to reach each step, in milliseconds since the process started.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StartupRun {
    /// Seconds since 1970, when it started.
    pub at: u64,
    pub steps: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    /// Everything skipped, in seconds.
    pub skipped_seconds: f64,
    /// Season id (or film id) -> seconds skipped in it.
    pub skipped_by_season: BTreeMap<String, f64>,
    /// Recent startups, oldest first.
    pub startups: Vec<StartupRun>,
    /// When updates were last looked for (seconds since 1970).
    pub last_update_check: u64,
}

impl Stats {
    fn path() -> Option<PathBuf> {
        crate::settings::Settings::config_dir().map(|d| d.join("stats.json"))
    }

    pub fn load() -> Self {
        Self::path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        let Ok(text) = serde_json::to_string_pretty(self) else { return };
        let tmp = path.with_extension("json.tmp");
        if std::fs::create_dir_all(path.parent().unwrap()).is_ok() && std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    pub fn add_skipped(&mut self, season: &str, seconds: f64) {
        if seconds <= 0.0 {
            return;
        }
        self.skipped_seconds += seconds;
        *self.skipped_by_season.entry(season.to_string()).or_default() += seconds;
    }

    pub fn add_startup(&mut self, run: StartupRun) {
        self.startups.push(run);
        if self.startups.len() > RUNS_KEPT {
            let extra = self.startups.len() - RUNS_KEPT;
            self.startups.drain(..extra);
        }
    }
}

/// "14 min", "1 h 05 min", "40 s".
pub fn saved_text(seconds: f64) -> String {
    let s = seconds.round() as u64;
    if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min", s / 60)
    } else {
        format!("{} h {:02} min", s / 3600, (s / 60) % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_trims() {
        let mut s = Stats::default();
        s.add_skipped("season", 80.0);
        s.add_skipped("season", 40.0);
        s.add_skipped("other", -5.0);
        assert_eq!(s.skipped_seconds, 120.0);
        assert_eq!(s.skipped_by_season["season"], 120.0);
        assert!(!s.skipped_by_season.contains_key("other"));
        for i in 0..25 {
            s.add_startup(StartupRun { at: i, steps: BTreeMap::new() });
        }
        assert_eq!(s.startups.len(), RUNS_KEPT);
        assert_eq!(s.startups[0].at, 5);
        assert_eq!(saved_text(45.0), "45 s");
        assert_eq!(saved_text(14.0 * 60.0 + 20.0), "14 min");
        assert_eq!(saved_text(3900.0), "1 h 05 min");
    }
}
