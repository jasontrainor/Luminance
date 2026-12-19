//! Voice clarity check: the Sound panel's "Compare presets" plays the same few seconds of the
//! current scene with each preset in turn, so they can be heard side by side before choosing.
//! Select keeps the one playing; leaving the panel goes back to the preset from before.

use crate::app::App;
use crate::screens::playback::Panel;
use player::{AudioPreset, PlaybackState};

/// Seconds of the scene each preset plays for.
pub const COMPARE_SECS: f64 = 6.0;

#[derive(Clone, Debug)]
pub struct Compare {
    /// Where the scene starts (seconds).
    start: f64,
    /// The preset before comparing, put back when it ends without a choice.
    original: AudioPreset,
    presets: Vec<AudioPreset>,
    pub step: usize,
}

impl Compare {
    /// The preset playing now.
    pub fn current(&self) -> AudioPreset {
        self.presets[self.step]
    }
}

impl App {
    /// Presets to compare: the built-in ones, and Custom once it has been changed.
    fn compare_presets(&self) -> Vec<AudioPreset> {
        let mut v = AudioPreset::BUILT_IN.to_vec();
        if self.settings.custom_sound != crate::settings::CustomSound::default() {
            v.push(AudioPreset::Custom(self.settings.custom_sound.params()));
        }
        v
    }

    /// Row of the Sound panel for a preset.
    fn sound_row(p: AudioPreset) -> i32 {
        AudioPreset::BUILT_IN.iter().position(|b| *b == p).unwrap_or(AudioPreset::BUILT_IN.len()) as i32
    }

    pub(crate) fn start_compare(&mut self) {
        let st = self.player.state();
        let presets = self.compare_presets();
        let original = self.player.audio_preset();
        let Some(pb) = self.playback.as_mut() else { return };
        // A second back, so the first preset doesn't start mid-word.
        pb.compare = Some(Compare { start: (st.position - 1.0).max(0.0), original, presets, step: 0 });
        if st.paused {
            let _ = self.player.set_pause(false);
        }
        self.compare_step();
    }

    /// Plays the scene with the current step's preset.
    fn compare_step(&mut self) {
        let Some(c) = self.playback.as_ref().and_then(|pb| pb.compare.clone()) else { return };
        let p = c.current();
        let _ = self.player.set_audio_preset(p);
        let _ = self.player.seek_absolute(c.start);
        if let Some(pb) = self.playback.as_mut() {
            pb.panel_focus = App::sound_row(p);
        }
        self.osd(format!("Comparing {} of {}: {}", c.step + 1, c.presets.len(), p.label()));
        self.sync_panel();
        self.sync_player_controls();
    }

    /// Ends comparing without a choice: back to the preset from before.
    pub(crate) fn cancel_compare(&mut self) {
        let Some(c) = self.playback.as_mut().and_then(|pb| pb.compare.take()) else { return };
        let _ = self.player.set_audio_preset(c.original);
        self.sync_player_controls();
    }

    /// A preset was chosen while comparing: keep it (the caller applies and remembers it).
    pub(crate) fn end_compare(&mut self) {
        if let Some(pb) = self.playback.as_mut() {
            pb.compare = None;
        }
    }

    /// Every tick: move to the next preset when its few seconds are up.
    pub(crate) fn compare_tick(&mut self, st: &PlaybackState) {
        let Some(pb) = self.playback.as_ref() else { return };
        let Some(c) = pb.compare.as_ref() else { return };
        if pb.panel != Some(Panel::Sound) {
            return self.cancel_compare();
        }
        if st.position < c.start + COMPARE_SECS || st.paused {
            return;
        }
        if c.step + 1 < c.presets.len() {
            if let Some(c) = self.playback.as_mut().and_then(|pb| pb.compare.as_mut()) {
                c.step += 1;
            }
            return self.compare_step();
        }
        // Heard them all: back to the start of the scene with the old preset, to choose.
        let Some(c) = self.playback.as_mut().and_then(|pb| pb.compare.take()) else { return };
        let _ = self.player.set_audio_preset(c.original);
        let _ = self.player.seek_absolute(c.start);
        if let Some(pb) = self.playback.as_mut() {
            pb.panel_focus = App::sound_row(c.original);
        }
        self.osd("Choose the one that sounded clearest".into());
        self.sync_panel();
        self.sync_player_controls();
    }
}
