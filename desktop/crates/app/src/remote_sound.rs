//! The Custom sound on the phone: every control with its range, value and whether it's in
//! use, plus the loudness meters while something plays (`sound`, `set_sound`).

use crate::app::App;
use crate::remote::preset_name;
use player::{AudioPreset, ControlKind};
use remote_server::{ErrorCode, SoundChange, SoundControl, SoundControlKind, SoundMeter, SoundPage};

impl App {
    /// Answers `sound`, and `set_sound` after applying it.
    pub(crate) fn remote_sound(&mut self, change: SoundChange) -> Result<SoundPage, (ErrorCode, String)> {
        if let Some(id) = change.values.keys().find(|id| player::custom::index_of(id).is_none()) {
            return Err((ErrorCode::NotFound, format!("No sound setting {id}")));
        }
        if let Some(section) = change.reset.as_deref()
            && section != "all"
            && section != "sound"
            && !player::custom::controls().any(|c| c.section == section)
        {
            return Err((ErrorCode::NotFound, format!("No sound section {section}")));
        }
        if let Some(p) = change.profile.as_deref()
            && !self.settings.sound_profiles.iter().any(|x| x.name == p)
        {
            return Err((ErrorCode::NotFound, format!("No sound profile {p}")));
        }
        let bad = |m: String| (ErrorCode::BadRequest, m);
        // Picks Custom: anything but naming and binding.
        let mut pick = !change.values.is_empty() || change.reset.is_some() || change.profile.is_some();
        match change.action.as_deref() {
            None => {}
            Some("new") => {
                self.new_profile(change.name.as_deref());
                pick = true;
            }
            Some("rename") => self.rename_profile(change.name.as_deref().unwrap_or("")).map_err(bad)?,
            Some("delete") => {
                self.delete_profile().map_err(bad)?;
                pick = true;
            }
            Some("bind") => self.bind_profile_to_output(true).map_err(bad)?,
            Some("unbind") => self.bind_profile_to_output(false).map_err(bad)?,
            Some(a) => return Err(bad(format!("No profile action {a}"))),
        }
        if let Some(p) = change.profile.as_deref() {
            self.switch_profile(p);
        }
        if pick {
            let mut c = self.settings.custom_sound;
            match change.reset.as_deref() {
                Some("all") => c.reset(None),
                // Everything but the room: speaker levels and delays, and the output stage.
                Some("sound") => {
                    let mut sections: Vec<&str> = player::custom::controls().map(|c| c.section).collect();
                    sections.dedup();
                    for s in sections.into_iter().filter(|s| !matches!(*s, "Speakers" | "Output")) {
                        c.reset(Some(s));
                    }
                }
                Some(section) => c.reset(Some(section)),
                None => {}
            }
            for (id, v) in &change.values {
                c.set_id(id, *v as f32);
            }
            self.end_compare();
            self.apply_custom(c);
        } else if change.action.is_some() {
            self.save_settings();
            self.sync_panel();
        }
        if let Some(on) = change.bypass {
            self.set_sound_bypass(on);
        }
        Ok(self.sound_page())
    }

    fn sound_page(&self) -> SoundPage {
        let c = &self.settings.custom_sound;
        let controls = player::custom::controls()
            .enumerate()
            .map(|(i, ctl)| {
                let (kind, options) = match ctl.kind {
                    ControlKind::Slider => (SoundControlKind::Slider, Vec::new()),
                    ControlKind::Toggle => (SoundControlKind::Toggle, Vec::new()),
                    ControlKind::Choice(names) => (SoundControlKind::Choice, names.iter().map(|s| s.to_string()).collect()),
                };
                SoundControl {
                    id: ctl.id.into(),
                    section: ctl.section.into(),
                    label: ctl.label.into(),
                    hint: ctl.hint.into(),
                    kind,
                    min: ctl.min.into(),
                    max: ctl.max.into(),
                    step: ctl.step.into(),
                    unit: ctl.unit.into(),
                    log: ctl.log,
                    value: c.get(i).into(),
                    display: c.display(i),
                    options,
                    active: c.applies(i),
                }
            })
            .collect();
        let meter = self.playback.as_ref().map(|pb| {
            let log = &pb.loudness;
            let l = log.latest;
            let r = |v: Option<f32>| v.map(|x| ((x * 10.0).round() / 10.0) as f64);
            let untouched = self.chosen_preset() == AudioPreset::Off && self.player.level_gain() == 0.0;
            let range_in = r(player::loudness_range(&log.original));
            SoundMeter {
                in_momentary: l.map_or(-120.0, |l| l.in_momentary).into(),
                out_momentary: l.map_or(-120.0, |l| l.out_momentary).into(),
                in_short: l.map_or(-120.0, |l| l.in_short).into(),
                out_short: l.map_or(-120.0, |l| l.out_short).into(),
                range_in,
                range_out: if untouched { range_in } else { r(player::loudness_range(&log.heard)) },
                level_db: self.player.level_gain().into(),
                match_db: self.player.match_db().into(),
                note: self.level_note(),
            }
        });
        SoundPage {
            preset: preset_name(self.chosen_preset()),
            playing: self.playback.is_some(),
            controls,
            meter,
            profile: self.settings.sound_profile.clone(),
            profiles: self.settings.sound_profiles.iter().map(|p| p.name.clone()).collect(),
            output: self.audio_output.as_ref().map(|o| o.profile_label()),
            bound: self.profile_bound_here(),
            bypass: self.sound_bypass.is_some(),
        }
    }
}
