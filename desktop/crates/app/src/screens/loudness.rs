//! Loudness learning per show, and the Sound panel's meter.
//!
//! Two meters sit around the sound processing (see `player::AudioPreset::metered_af`). Once a
//! second while sound plays, their 3-second readings are kept. When playback stops, the
//! original sound's readings give the episode's loudness, which is folded into what is known
//! about the show; its next episode starts with a gain that brings it to an even level.

use crate::app::App;
use crate::screens::playback::{Panel, PlaybackData};
use crate::{MeterVm, PlayerState};
use player::{AudioPreset, Loudness, PlaybackState};
use slint::ComponentHandle;
use std::time::{Duration, Instant};

/// Readings needed before an episode counts (two minutes of sound).
const MIN_READINGS: usize = 120;
/// The newest episode weighs as much as this many earlier ones together, so a show keeps
/// adapting if its mix changes.
const MEMORY: u32 = 4;
/// After a rebuild the meters need their 3-second window filled before readings mean anything.
const SETTLE: Duration = Duration::from_millis(3500);
/// Readings (seconds) the loudness match compares: long enough to span a scene's dialogue.
const MATCH_WINDOW: usize = 45;
/// Readings needed before the match moves from its starting estimate.
const MATCH_MIN: usize = 8;
/// Most the match gain moves per reading, in dB, so it drifts rather than jumps.
const MATCH_STEP: f32 = 0.5;

#[derive(Default)]
pub struct LoudnessLog {
    /// Short-term loudness of the original sound, one reading a second (LUFS).
    pub original: Vec<f32>,
    /// The same for what comes out, since the sound settings last changed.
    pub heard: Vec<f32>,
    /// What comes out before the match gain (heard minus the match gain at the time).
    processed: Vec<f32>,
    last_reading: Option<Instant>,
    /// Meter age at the last tick: when it goes down, the chain was rebuilt.
    last_age: Duration,
    pub latest: Option<Loudness>,
}

/// Median of the latest readings above silence: the level most of the sound sits at, which
/// in TV and film is dialogue.
fn typical(readings: &[f32]) -> Option<f32> {
    let mut v: Vec<f32> = readings[readings.len().saturating_sub(MATCH_WINDOW)..]
        .iter()
        .copied()
        .filter(|r| *r > -70.0)
        .collect();
    if v.len() < MATCH_MIN {
        return None;
    }
    v.sort_by(f32::total_cmp);
    Some(v[v.len() / 2])
}

/// The match gain that puts a preset's typical level where the original's would be heard
/// (with `level_gain`): the presets change how even the sound is, not how loud. With a
/// `target` (Custom's dialogue level) the typical level goes there instead.
fn match_target(original: &[f32], processed: &[f32], level_gain: f32, target: Option<f32>) -> Option<f32> {
    // The same seconds of both: processed only goes back to the last preset change.
    let n = processed.len().min(original.len());
    let wanted = match target {
        Some(t) => t,
        None => typical(&original[original.len() - n..])? + level_gain,
    };
    Some(wanted - typical(processed)?)
}

/// Bar length for a momentary reading: -50 LUFS (near silence) to -5 (very loud).
fn bar(lufs: f32) -> f32 {
    ((lufs + 50.0) / 45.0).clamp(0.0, 1.0)
}

fn lufs_text(lufs: f32) -> String {
    if lufs <= -70.0 { "—".into() } else { format!("{:.0}", lufs).replace('-', "−") }
}

fn signed_db(db: f32) -> String {
    if db > 0.0 { format!("+{db:.1} dB") } else { format!("−{:.1} dB", -db) }
}

impl App {
    /// The gain a show starts with: its learned loudness brought to the target level.
    pub(crate) fn show_level_gain(&self, key: &str) -> f32 {
        if !self.settings.audio.level_shows {
            return 0.0;
        }
        self.settings.loudness.get(key).map(|l| player::level_gain(l.lufs)).unwrap_or(0.0)
    }

    /// Every tick while playing: take readings, and keep the meter moving if it shows.
    pub(crate) fn loudness_tick(&mut self, st: &PlaybackState) {
        // Outputs change while playing (headphones in, a soundbar on): lip sync and the
        // sound profile follow.
        if cfg!(not(target_os = "android")) && self.output_checked.elapsed() >= Duration::from_secs(5) {
            self.output_checked = Instant::now();
            self.refresh_audio_output();
        }
        let age = self.player.meter_age();
        let reading = self.player.loudness();
        let Some(pb) = self.playback.as_mut() else { return };
        let log = &mut pb.loudness;
        if age < log.last_age {
            // New preset, gain or track: what comes out is a different sound now.
            log.heard.clear();
            log.processed.clear();
        }
        log.last_age = age;
        log.latest = reading;
        let playing = pb.loaded && !st.paused && !st.buffering && pb.media.kind != "Web";
        if let Some(r) = reading
            && playing
            && age >= SETTLE
            && log.last_reading.is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            log.last_reading = Some(Instant::now());
            log.original.push(r.in_short);
            log.heard.push(r.out_short);
            log.processed.push(r.out_short - self.player.match_db());
            let typical = typical(&log.original);
            self.player.set_typical_loudness(typical);
            let aim = self.player.audio_preset().target_lufs();
            if let Some(target) = match_target(&log.original, &log.processed, self.player.level_gain(), aim)
                && self.player.audio_preset().matches_loudness()
            {
                let now = self.player.match_db();
                let _ = self.player.set_match_db(now + (target - now).clamp(-MATCH_STEP, MATCH_STEP));
                if log.heard.len() % 10 == 0 {
                    crate::app::timing(&format!(
                        "loudness match: original {:.1}, heard {:.1}, match {:+.1} dB",
                        typical.unwrap_or(f32::NAN),
                        self::typical(&log.heard).unwrap_or(f32::NAN),
                        self.player.match_db()
                    ));
                }
            }
        }
        self.sync_meter();
    }

    /// Folds a finished (or stopped) episode's loudness into what's known about its show.
    pub(crate) fn learn_loudness(&mut self, pb: &PlaybackData) {
        if pb.loudness.original.len() < MIN_READINGS {
            return;
        }
        let Some(lufs) = player::integrated_loudness(&pb.loudness.original) else { return };
        let entry = self
            .settings
            .loudness
            .entry(pb.preset_key.clone())
            .or_insert(crate::settings::LearnedLoudness { lufs, plays: 0 });
        let weight = entry.plays.min(MEMORY) as f32;
        entry.lufs = (entry.lufs * weight + lufs) / (weight + 1.0);
        entry.plays += 1;
        self.save_settings();
    }

    /// What the show's levelling is doing, in words (the Sound panel and the phone).
    pub(crate) fn level_note(&self) -> String {
        let Some(pb) = self.playback.as_ref() else { return String::new() };
        let learned = self.settings.loudness.get(&pb.preset_key);
        let gain = self.player.level_gain();
        if !self.settings.audio.level_shows {
            "Show levelling is off (Settings › Audio)".to_string()
        } else {
            match learned {
                Some(l) if gain != 0.0 => format!(
                    "Levelled {} for this show · learned from {} {}",
                    signed_db(gain),
                    l.plays,
                    if l.plays == 1 { "play" } else { "plays" }
                ),
                Some(l) if player::level_gain(l.lufs) > 0.0 => {
                    "This show is mixed quietly · it plays as made; raise the volume if needed".into()
                }
                Some(_) => "This show is already at an even level".into(),
                None => "Learning how loud this show is, for next time".into(),
            }
        }
    }

    /// The Sound panel's meter: shown under the Sound and Custom panels.
    pub(crate) fn sync_meter(&self) {
        let Some(ui) = self.ui() else { return };
        let ps = ui.global::<PlayerState>();
        let Some(pb) = self.playback.as_ref().filter(|pb| matches!(pb.panel, Some(Panel::Sound | Panel::Custom))) else {
            if ps.get_meter().visible {
                ps.set_meter(MeterVm::default());
            }
            return;
        };
        let log = &pb.loudness;
        let (in_m, out_m) = log.latest.map(|l| (l.in_momentary, l.out_momentary)).unwrap_or((-120.0, -120.0));
        let untouched = self.player.audio_preset() == AudioPreset::Off && self.player.level_gain() == 0.0;
        let range = match (player::loudness_range(&log.original), player::loudness_range(&log.heard)) {
            (Some(a), _) if untouched => format!("Range {a:.0} LU · the sound is untouched"),
            (Some(a), Some(b)) => {
                let how = if b < a - 1.0 { "quiet and loud parts closer together" } else { "about the same spread" };
                format!("Range {a:.0} LU → {b:.0} LU · {how}")
            }
            _ => "Measuring the range of quiet to loud…".into(),
        };
        let level = self.level_note();
        ps.set_meter(MeterVm {
            visible: true,
            in_level: bar(in_m),
            out_level: bar(out_m),
            in_text: lufs_text(in_m).into(),
            out_text: lufs_text(out_m).into(),
            range: range.into(),
            level: level.into(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_follows_typical_level() {
        // A preset 8 dB louder than the original most of the time, with loud moments.
        let original: Vec<f32> = (0..60).map(|i| if i % 10 == 0 { -12.0 } else { -27.0 }).collect();
        let processed: Vec<f32> = original.iter().map(|v| if *v > -20.0 { v + 2.0 } else { v + 8.0 }).collect();
        assert_eq!(match_target(&original, &processed, 0.0, None), Some(-8.0));
        assert_eq!(match_target(&original, &processed, -3.0, None), Some(-11.0));
        // Only the readings since the preset changed count.
        let mut longer = vec![-10.0; 100];
        longer.extend(&original);
        assert_eq!(match_target(&longer, &processed, 0.0, None), Some(-8.0));
        assert_eq!(match_target(&original, &processed[..3], 0.0, None), None);
        assert_eq!(typical(&[-80.0; 20]), None);
        // A dialogue level target: the typical processed level goes to it.
        assert_eq!(match_target(&original, &processed, -3.0, Some(-20.0)), Some(-20.0 - -19.0));
    }

    #[test]
    fn meter_text() {
        assert_eq!(lufs_text(-18.4), "−18");
        assert_eq!(lufs_text(-90.0), "—");
        assert_eq!(signed_db(3.5), "+3.5 dB");
        assert_eq!(signed_db(-2.0), "−2.0 dB");
        assert_eq!(bar(-50.0), 0.0);
        assert_eq!(bar(0.0), 1.0);
    }
}
