//! Startup report: how long each step of starting up took, this time and usually, so a slip
//! in speed doesn't go unnoticed. Settings › About › Startup report.
//!
//! Steps are stamped with the time since the process started (see `app::STARTED`). Once Home
//! is up to date and its first picture shows, the run is saved with the last 20 in stats.json.

use crate::app::STARTED;
use crate::stats::StartupRun;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Steps in the order they usually happen: (key, what it means).
pub const STEPS: [(&str, &str); 6] = [
    ("settings", "Settings read, player ready"),
    ("signed-in", "Signed in with the saved session"),
    ("home-cache", "Home rows ready from the cache"),
    ("window", "Window open, first frame drawn"),
    ("first-image", "First picture shown"),
    ("home-server", "Home up to date from the server"),
];

static REACHED: Mutex<Vec<(&'static str, u64)>> = Mutex::new(Vec::new());
static SAVED: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    STARTED.get().map(|s| s.elapsed().as_millis() as u64).unwrap_or(0)
}

/// Marks a step reached (the first time only, and only while starting up).
pub fn step(key: &'static str) {
    if SAVED.load(Ordering::Relaxed) {
        return;
    }
    let t = now_ms();
    if let Ok(mut r) = REACHED.lock()
        && !r.iter().any(|(k, _)| *k == key)
    {
        r.push((key, t));
        crate::app::timing(&format!("startup: {key}"));
    }
}

/// Steps reached this time, in ms.
pub fn reached() -> Vec<(&'static str, u64)> {
    REACHED.lock().map(|r| r.clone()).unwrap_or_default()
}

/// The run to save, once startup is over (Home up to date and a picture shown, or a minute
/// gone by). Returns it once.
pub fn finished_run() -> Option<StartupRun> {
    if SAVED.load(Ordering::Relaxed) {
        return None;
    }
    let r = reached();
    let has = |k: &str| r.iter().any(|(s, _)| *s == k);
    if !(has("home-server") && has("first-image")) && now_ms() < 60_000 {
        return None;
    }
    SAVED.store(true, Ordering::Relaxed);
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().saturating_sub(now_ms() / 1000))
        .unwrap_or(0);
    Some(StartupRun { at, steps: r.into_iter().map(|(k, t)| (k.to_string(), t)).collect() })
}

/// When Home was on screen: the window drawn and its rows ready.
pub fn ready_at(steps: &std::collections::BTreeMap<String, u64>) -> Option<u64> {
    let rows = ["home-cache", "home-server"].iter().filter_map(|k| steps.get(*k).copied()).min()?;
    Some(rows.max(steps.get("window").copied().unwrap_or(0)))
}

/// Middle value of a step over earlier runs.
pub fn usual(runs: &[StartupRun], key: &str) -> Option<u64> {
    let mut v: Vec<u64> = runs.iter().filter_map(|r| r.steps.get(key).copied()).collect();
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    Some(v[v.len() / 2])
}

/// "245 ms", "1.4 s".
pub fn ms_text(ms: u64) -> String {
    if ms < 1000 { format!("{ms} ms") } else { format!("{:.1} s", ms as f64 / 1000.0) }
}

/// Noticeably slower than usual: half as long again, and at least a tenth of a second more.
pub fn is_slow(now: u64, usual: u64) -> bool {
    now > usual + usual / 2 && now > usual + 100
}

impl crate::app::App {
    pub(crate) fn about_rows(&self) -> Vec<crate::screens::settings::Row> {
        use crate::screens::settings::{Id, Page, Row};
        let home = ready_at(&reached().into_iter().map(|(k, t)| (k.to_string(), t)).collect());
        let mut rows = vec![
            Row::action(
                Id::Key("about"),
                "Luminance",
                format!("Version {}", env!("CARGO_PKG_VERSION")),
                "A fast Jellyfin player for the TV · with Resonance for music and ROMora for games",
            ),
            Row::link(
                Page::Startup,
                &match home {
                    Some(t) => format!("Ready to watch {} after starting, this time", ms_text(t)),
                    None => "How long starting up took, this time and usually".into(),
                },
            ),
        ];
        rows.extend(self.update_rows());
        rows
    }

    pub(crate) fn startup_rows(&self) -> Vec<crate::screens::settings::Row> {
        use crate::screens::settings::{Id, Row};
        let now = reached();
        // Earlier starts only: this one is saved with them once it's over.
        let runs = &self.stats.startups;
        let earlier = if SAVED.load(Ordering::Relaxed) && !runs.is_empty() { &runs[..runs.len() - 1] } else { &runs[..] };
        let mut rows = Vec::new();
        let this_ready = ready_at(&now.iter().map(|(k, t)| (k.to_string(), *t)).collect());
        let usual_ready = {
            let mut v: Vec<u64> = earlier.iter().filter_map(|r| ready_at(&r.steps)).collect();
            v.sort_unstable();
            v.get(v.len() / 2).copied()
        };
        if let Some(t) = this_ready {
            let hint = match usual_ready {
                Some(u) if is_slow(t, u) => format!("⚠ Slower than usual ({})", ms_text(u)),
                Some(u) => format!("Usually {}", ms_text(u)),
                None => "Window drawn and Home's rows ready".into(),
            };
            rows.push(Row::action(Id::Key("about"), "Ready to watch", ms_text(t), hint).in_section("Summary"));
        }
        for (i, (key, label)) in STEPS.iter().enumerate() {
            let this = now.iter().find(|(k, _)| k == key).map(|(_, t)| *t);
            let usual = usual(earlier, key);
            let (value, hint) = match (this, usual) {
                (Some(t), Some(u)) if is_slow(t, u) => (ms_text(t), format!("⚠ Slower than usual ({})", ms_text(u))),
                (Some(t), Some(u)) => (ms_text(t), format!("Usually {}", ms_text(u))),
                (Some(t), None) => (ms_text(t), "No earlier starts to compare with yet".into()),
                (None, Some(u)) => ("—".into(), format!("Not reached this time · usually {}", ms_text(u))),
                (None, None) => ("—".into(), "Not reached this time".into()),
            };
            let row = Row::action(Id::Key("about"), *label, value, hint);
            rows.push(if i == 0 { row.in_section("Each step, from launching the app") } else { row });
        }
        let homes: Vec<u64> = runs.iter().filter_map(|r| ready_at(&r.steps)).collect();
        if let (Some(min), Some(max)) = (homes.iter().min(), homes.iter().max()) {
            rows.push(
                Row::action(
                    Id::Key("about"),
                    format!("Last {} starts", homes.len()),
                    format!("{} – {}", ms_text(*min), ms_text(*max)),
                    "Time until Home was on screen, fastest to slowest",
                )
                .in_section("History"),
            );
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usual_and_slow() {
        let run = |t: u64| StartupRun { at: 0, steps: [("home-cache".to_string(), t)].into_iter().collect() };
        let runs = vec![run(300), run(100), run(200)];
        assert_eq!(usual(&runs, "home-cache"), Some(200));
        assert_eq!(usual(&runs, "window"), None);
        assert!(is_slow(400, 200));
        assert!(!is_slow(250, 200));
        assert!(!is_slow(60, 30)); // twice as long, but only 30 ms
        assert_eq!(ms_text(245), "245 ms");
        assert_eq!(ms_text(1420), "1.4 s");
    }
}
