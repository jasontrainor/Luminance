//! The Custom sound on the phone: every control with its range, value and whether it's in
//! use, plus the loudness meters while something plays (`sound`, `set_sound`).

use crate::app::App;
use crate::remote::preset_name;
use player::{AudioPreset, ControlKind};
use remote_server::{ErrorCode, SoundControl, SoundControlKind, SoundMeter, SoundPage};
use std::collections::BTreeMap;

impl App {
    /// Answers `sound`, and `set_sound` after applying it.
    pub(crate) fn remote_sound(
        &mut self,
        values: BTreeMap<String, f64>,
        reset: Option<String>,
    ) -> Result<SoundPage, (ErrorCode, String)> {
        if let Some(id) = values.keys().find(|id| player::custom::index_of(id).is_none()) {
            return Err((ErrorCode::NotFound, format!("No sound setting {id}")));
        }
        if let Some(section) = reset.as_deref()
            && section != "all"
            && !player::custom::controls().any(|c| c.section == section)
        {
            return Err((ErrorCode::NotFound, format!("No sound section {section}")));
        }
        if !values.is_empty() || reset.is_some() {
            let mut c = self.settings.custom_sound;
            if let Some(section) = reset.as_deref() {
                c.reset(if section == "all" { None } else { Some(section) });
            }
            for (id, v) in &values {
                c.set_id(id, *v as f32);
            }
            // Picks Custom even when nothing changed (the phone asked for it).
            self.end_compare();
            self.apply_custom(c);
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
            let untouched = self.player.audio_preset() == AudioPreset::Off && self.player.level_gain() == 0.0;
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
            preset: preset_name(self.player.audio_preset()),
            playing: self.playback.is_some(),
            controls,
            meter,
        }
    }
}
