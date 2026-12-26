//! Saved Custom sounds ("Headphones", "Late night"), switched by hand, per show, or by the
//! audio output in use; and the A/B switch that plays the original while held.

use crate::app::App;
use crate::settings::SoundProfile;
use player::AudioPreset;

impl App {
    pub(crate) fn active_profile(&self) -> usize {
        self.settings.sound_profiles.iter().position(|p| p.name == self.settings.sound_profile).unwrap_or(0)
    }

    /// The profile bound to the output in use, if any.
    pub(crate) fn output_profile(&self) -> Option<String> {
        let key = self.audio_output.as_ref()?.profile_key();
        self.settings.sound_profiles.iter().find(|p| p.outputs.contains(&key)).map(|p| p.name.clone())
    }

    /// Makes `name` the active profile; Custom, if playing, changes to it at once.
    pub(crate) fn switch_profile(&mut self, name: &str) -> bool {
        let Some(i) = self.settings.sound_profiles.iter().position(|p| p.name == name) else { return false };
        let cur = self.active_profile();
        if let Some(p) = self.settings.sound_profiles.get_mut(cur) {
            p.sound = self.settings.custom_sound;
        }
        self.settings.sound_profile = name.to_string();
        self.settings.custom_sound = self.settings.sound_profiles[i].sound;
        if matches!(self.player.audio_preset(), AudioPreset::Custom(_)) && self.sound_bypass.is_none() {
            let _ = self.player.set_audio_preset(AudioPreset::Custom(self.settings.custom_sound));
        }
        if let Some(AudioPreset::Custom(_)) = self.sound_bypass {
            self.sound_bypass = Some(AudioPreset::Custom(self.settings.custom_sound));
        }
        true
    }

    /// A copy of the active profile under a new name (the next free "Profile N" without one),
    /// made active.
    pub(crate) fn new_profile(&mut self, name: Option<&str>) -> String {
        let taken = |n: &str, ps: &[SoundProfile]| ps.iter().any(|p| p.name == n);
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) if !taken(n, &self.settings.sound_profiles) => n.to_string(),
            Some(n) => (2..).map(|i| format!("{n} {i}")).find(|c| !taken(c, &self.settings.sound_profiles)).unwrap_or_default(),
            None => (2..).map(|i| format!("Profile {i}")).find(|c| !taken(c, &self.settings.sound_profiles)).unwrap_or_default(),
        };
        self.settings.sound_profiles.push(SoundProfile { name: name.clone(), sound: self.settings.custom_sound, outputs: Vec::new() });
        self.switch_profile(&name);
        name
    }

    /// Renames the active profile, and what remembers it per show.
    pub(crate) fn rename_profile(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A profile needs a name".into());
        }
        if self.settings.sound_profiles.iter().any(|p| p.name == name) {
            return Err(format!("There's already a profile called {name}"));
        }
        let old = self.settings.sound_profile.clone();
        let i = self.active_profile();
        self.settings.sound_profiles[i].name = name.to_string();
        self.settings.sound_profile = name.to_string();
        let (from, to) = (format!("custom:{old}"), format!("custom:{name}"));
        for v in self.settings.audio_presets.values_mut() {
            if *v == from {
                *v = to.clone();
            }
        }
        Ok(())
    }

    /// Deletes the active profile (never the last one); the first other becomes active.
    pub(crate) fn delete_profile(&mut self) -> Result<(), String> {
        if self.settings.sound_profiles.len() < 2 {
            return Err("The last profile can't be deleted".into());
        }
        let i = self.active_profile();
        let gone = self.settings.sound_profiles.remove(i).name;
        let next = self.settings.sound_profiles[0].name.clone();
        // Switching saves the current values into the active profile: point it at the new one first.
        self.settings.sound_profile = next.clone();
        self.settings.custom_sound = self.settings.sound_profiles[0].sound;
        self.switch_profile(&next);
        let from = format!("custom:{gone}");
        for v in self.settings.audio_presets.values_mut() {
            if *v == from {
                *v = "custom".into();
            }
        }
        Ok(())
    }

    /// Binds the active profile to the output in use (or unbinds it). An output belongs to
    /// one profile at a time.
    pub(crate) fn bind_profile_to_output(&mut self, on: bool) -> Result<(), String> {
        let key = self.audio_output.as_ref().map(|o| o.profile_key()).ok_or("The sound output isn't known yet")?;
        let i = self.active_profile();
        for p in &mut self.settings.sound_profiles {
            p.outputs.retain(|o| *o != key);
        }
        if on {
            self.settings.sound_profiles[i].outputs.push(key);
        }
        Ok(())
    }

    /// Whether the active profile is the one for the output in use.
    pub(crate) fn profile_bound_here(&self) -> bool {
        self.output_profile().is_some_and(|n| n == self.settings.sound_profile)
    }

    /// When the output changes: its profile becomes active (Custom, if playing, follows).
    pub(crate) fn apply_output_profile(&mut self) {
        if let Some(name) = self.output_profile()
            && name != self.settings.sound_profile
        {
            self.switch_profile(&name);
            self.save_settings();
            if self.playback.is_some() && matches!(self.player.audio_preset(), AudioPreset::Custom(_)) {
                self.osd(format!("Sound: {name}"));
            }
            self.sync_panel();
            self.push_remote_state();
        }
    }

    /// The sound a show remembers ("custom:Headphones"), made ready: its profile becomes
    /// active unless the output has its own.
    pub(crate) fn take_remembered_preset(&mut self, key: &str) -> Option<AudioPreset> {
        if let Some(name) = key.strip_prefix("custom:") {
            let name = self.output_profile().unwrap_or_else(|| name.to_string());
            self.switch_profile(&name);
            return Some(AudioPreset::Custom(self.settings.custom_sound));
        }
        if key == "custom"
            && let Some(name) = self.output_profile()
        {
            self.switch_profile(&name);
        }
        self.preset_from_key(key)
    }

    /// How a show remembers its sound: Custom with the profile's name.
    pub(crate) fn preset_memory_key(&self, p: AudioPreset) -> String {
        match p {
            AudioPreset::Custom(_) => format!("custom:{}", self.settings.sound_profile),
            p => p.key().to_string(),
        }
    }

    /// A/B: plays the original while on, then goes back. Nothing is remembered.
    pub(crate) fn set_sound_bypass(&mut self, on: bool) {
        match (on, self.sound_bypass) {
            (true, None) => {
                let cur = self.player.audio_preset();
                if cur != AudioPreset::Off {
                    self.sound_bypass = Some(cur);
                    let _ = self.player.set_audio_preset(AudioPreset::Off);
                    self.osd("Sound: original (A/B)".into());
                }
            }
            (false, Some(prev)) => {
                self.sound_bypass = None;
                let _ = self.player.set_audio_preset(prev);
                self.osd(format!("Sound: {}", prev.label()));
            }
            _ => {}
        }
        self.sync_panel();
        self.push_remote_state();
    }

    /// The sound chosen, even while A/B plays the original.
    pub(crate) fn chosen_preset(&self) -> AudioPreset {
        self.sound_bypass.unwrap_or_else(|| self.player.audio_preset())
    }
}
