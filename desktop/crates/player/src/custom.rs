//! The Custom sound: a processing chain the user sets up stage by stage, from the TV or the
//! phone. Every setting is a [`Control`] in one table, so the TV's panel, the phone's Sound
//! screen and the settings file all read the same ids, ranges and steps.
//!
//! Stages, in order: dialog lift (surround folded to stereo, centre raised), leveller,
//! compressor, 10-band equalizer, stereo width, headphone crossfeed, then the limiter. Most
//! values change while playing without rebuilding the chain (see [`CustomSound::live_changes`]),
//! so dragging a slider doesn't interrupt the sound.

use std::collections::BTreeMap;
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ControlKind {
    /// A number between `min` and `max`.
    Slider,
    /// 0 off, 1 on.
    Toggle,
    /// An index into these names.
    Choice(&'static [&'static str]),
}

#[derive(Debug, Clone, Copy)]
pub struct Control {
    /// Wire and settings name.
    pub id: &'static str,
    /// The stage it belongs to; heads a group on the TV and the phone.
    pub section: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub kind: ControlKind,
    pub min: f32,
    pub max: f32,
    /// Finest step: values snap to it.
    pub step: f32,
    /// Values ‹ › steps through on the TV, where `step` would be too fine. Empty: `step`.
    pub nudges: &'static [f32],
    pub unit: &'static str,
    /// Sliders work on a log scale (times).
    pub log: bool,
    pub default: f32,
}

const fn slider(
    id: &'static str,
    section: &'static str,
    label: &'static str,
    hint: &'static str,
    (min, max, step): (f32, f32, f32),
    unit: &'static str,
    default: f32,
) -> Control {
    Control { id, section, label, hint, kind: ControlKind::Slider, min, max, step, nudges: &[], unit, log: false, default }
}

const fn toggle(id: &'static str, section: &'static str, label: &'static str, hint: &'static str, on: bool) -> Control {
    Control {
        id,
        section,
        label,
        hint,
        kind: ControlKind::Toggle,
        min: 0.0,
        max: 1.0,
        step: 1.0,
        nudges: &[],
        unit: "",
        log: false,
        default: if on { 1.0 } else { 0.0 },
    }
}

const fn choice(
    id: &'static str,
    section: &'static str,
    label: &'static str,
    hint: &'static str,
    options: &'static [&'static str],
    default: f32,
) -> Control {
    Control {
        id,
        section,
        label,
        hint,
        kind: ControlKind::Choice(options),
        min: 0.0,
        max: (options.len() - 1) as f32,
        step: 1.0,
        nudges: &[],
        unit: "",
        log: false,
        default,
    }
}

const fn eq_band(id: &'static str, label: &'static str) -> Control {
    slider(id, EQ, label, "", (-12.0, 12.0, 0.5), "dB", 0.0)
}

const DIALOG: &str = "Dialog";
const LEVELLER: &str = "Leveller";
const COMP: &str = "Compressor";
const EQ: &str = "Equalizer";
/// The equalizer's section name.
pub const EQ_SECTION: &str = EQ;
const SPACE: &str = "Stereo";
const OUTPUT: &str = "Output";

/// Leveller strengths: (dynaudnorm window in 250 ms frames, most it raises, as a factor).
const LEVELLER_SETTINGS: [(u32, f32); 4] = [(0, 1.0), (31, 3.0), (21, 5.0), (15, 10.0)];

/// Centre frequencies of the equalizer bands, in Hz.
pub const EQ_FREQS: [f32; 10] = [31.0, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

pub const CONTROLS: [Control; 26] = [
    slider(
        "dialog-db",
        DIALOG,
        "Centre lift",
        "Surround tracks: folds to stereo with the voice channel raised. 0 leaves the layout alone",
        (0.0, 12.0, 0.5),
        "dB",
        0.0,
    ),
    choice(
        "leveller",
        LEVELLER,
        "Leveller",
        "Slowly evens out quiet and loud scenes before the compressor",
        &["Off", "Gentle", "Medium", "Strong"],
        0.0,
    ),
    toggle("compressor", COMP, "Compressor", "Turns loud moments down", true),
    slider("threshold-db", COMP, "Threshold", "Sounds louder than this get turned down", (-60.0, 0.0, 1.0), "dB", -24.0),
    Control {
        nudges: &[1.0, 1.2, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 15.0, 20.0],
        ..slider("ratio", COMP, "Ratio", "How hard loud sounds are turned down", (1.0, 20.0, 0.1), ":1", 6.0)
    },
    slider("knee-db", COMP, "Knee", "How gradually it starts: 0 is sudden, higher is softer", (0.0, 18.0, 0.5), "dB", 9.0),
    Control {
        nudges: &[0.5, 1.0, 2.0, 3.0, 5.0, 7.0, 10.0, 15.0, 20.0, 30.0, 50.0, 75.0, 100.0, 150.0, 200.0],
        log: true,
        ..slider("attack-ms", COMP, "Attack", "How fast it reacts to a loud sound", (0.5, 200.0, 0.1), "ms", 5.0)
    },
    Control {
        nudges: &[10.0, 25.0, 50.0, 75.0, 100.0, 150.0, 200.0, 250.0, 300.0, 400.0, 500.0, 750.0, 1000.0, 1500.0, 2000.0, 3000.0],
        log: true,
        ..slider("release-ms", COMP, "Release", "How fast it lets go afterwards", (10.0, 3000.0, 1.0), "ms", 200.0)
    },
    slider(
        "makeup-db",
        COMP,
        "Makeup gain",
        "Raises everything after compressing (automatic while Keep loudness is on)",
        (0.0, 24.0, 0.5),
        "dB",
        10.0,
    ),
    slider(
        "mix-pct",
        COMP,
        "Blend",
        "How much compressed sound is mixed with the original (parallel compression)",
        (0.0, 100.0, 1.0),
        "%",
        100.0,
    ),
    choice(
        "detection",
        COMP,
        "Detection",
        "RMS follows loudness; Peak catches short bangs",
        &["RMS", "Peak"],
        0.0,
    ),
    toggle("eq", EQ, "Equalizer", "Ten bands, from deep bass to air", false),
    eq_band("eq-31", "31 Hz"),
    eq_band("eq-63", "63 Hz"),
    eq_band("eq-125", "125 Hz"),
    eq_band("eq-250", "250 Hz"),
    eq_band("eq-500", "500 Hz"),
    eq_band("eq-1k", "1 kHz"),
    eq_band("eq-2k", "2 kHz"),
    eq_band("eq-4k", "4 kHz"),
    eq_band("eq-8k", "8 kHz"),
    eq_band("eq-16k", "16 kHz"),
    slider(
        "width-pct",
        SPACE,
        "Width",
        "Stereo output: 0 is mono, 100 as mixed, above widens",
        (0.0, 200.0, 5.0),
        "%",
        100.0,
    ),
    slider(
        "crossfeed-pct",
        SPACE,
        "Crossfeed",
        "For headphones: blends a little of each side into the other, like speakers",
        (0.0, 100.0, 5.0),
        "%",
        0.0,
    ),
    toggle(
        "keep-loudness",
        OUTPUT,
        "Keep loudness",
        "Steers the result back to the show's own loudness, so changes alter evenness, not volume",
        true,
    ),
    slider("ceiling-db", OUTPUT, "Limiter ceiling", "Peaks never go above this", (-12.0, 0.0, 0.5), "dB", -1.0),
];

/// Every control, in order.
pub fn controls() -> impl Iterator<Item = &'static Control> {
    CONTROLS.iter()
}

pub const N: usize = CONTROLS.len();

mod ix {
    pub const DIALOG: usize = 0;
    pub const LEVELLER: usize = 1;
    pub const COMP: usize = 2;
    pub const THRESHOLD: usize = 3;
    pub const RATIO: usize = 4;
    pub const KNEE: usize = 5;
    pub const ATTACK: usize = 6;
    pub const RELEASE: usize = 7;
    pub const MAKEUP: usize = 8;
    pub const MIX: usize = 9;
    pub const DETECTION: usize = 10;
    pub const EQ: usize = 11;
    pub const EQ0: usize = 12;
    pub const WIDTH: usize = 22;
    pub const CROSSFEED: usize = 23;
    pub const KEEP: usize = 24;
    pub const CEILING: usize = 25;
}

pub fn control(i: usize) -> &'static Control {
    &CONTROLS[i]
}

/// Index of a control by id.
pub fn index_of(id: &str) -> Option<usize> {
    controls().position(|c| c.id == id)
}

/// One filter of the chain: `name@inst=key=value:…`. `live` options can change while playing.
#[derive(Debug, Clone, PartialEq)]
struct Filter {
    name: &'static str,
    inst: &'static str,
    opts: Vec<(&'static str, String)>,
    live: bool,
}

impl Filter {
    fn new(name: &'static str, inst: &'static str, live: bool) -> Self {
        Self { name, inst, opts: Vec::new(), live }
    }

    fn opt(mut self, key: &'static str, value: impl std::fmt::Display) -> Self {
        self.opts.push((key, value.to_string()));
        self
    }

    fn target(&self) -> String {
        if self.inst.is_empty() { self.name.to_string() } else { format!("{}@{}", self.name, self.inst) }
    }

    fn render(&self) -> String {
        let mut s = self.target();
        for (i, (k, v)) in self.opts.iter().enumerate() {
            s.push(if i == 0 { '=' } else { ':' });
            if k.is_empty() {
                s.push_str(v);
            } else {
                let _ = write!(s, "{k}={v}");
            }
        }
        s
    }
}

/// The Custom sound's settings, one value per control.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CustomSound {
    v: [f32; N],
}

impl Default for CustomSound {
    fn default() -> Self {
        let mut v = [0.0; N];
        for (i, c) in controls().enumerate() {
            v[i] = c.default;
        }
        Self { v }
    }
}

/// Round to a step, without float dust (0.30000001).
fn snap(v: f32, step: f32) -> f32 {
    let r = (v / step).round() * step;
    (r * 1000.0).round() / 1000.0
}

fn fmt_num(v: f32, step: f32) -> String {
    let s = if step >= 1.0 || v.fract() == 0.0 {
        format!("{v:.0}")
    } else if step >= 0.1 || v >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    s.replace('-', "−")
}

impl CustomSound {
    pub fn get(&self, i: usize) -> f32 {
        self.v[i]
    }

    pub fn get_id(&self, id: &str) -> Option<f32> {
        index_of(id).map(|i| self.v[i])
    }

    /// Sets a value, kept within range and snapped to its step.
    pub fn set(&mut self, i: usize, value: f32) {
        let c = control(i);
        let value = if value.is_finite() { value } else { c.default };
        self.v[i] = snap(value.clamp(c.min, c.max), c.step);
    }

    pub fn set_id(&mut self, id: &str, value: f32) -> bool {
        match index_of(id) {
            Some(i) => {
                self.set(i, value);
                true
            }
            None => false,
        }
    }

    /// One press of ‹ (dir -1) or › (+1) on the TV.
    pub fn nudge(&mut self, i: usize, dir: i32) {
        let c = control(i);
        let v = self.v[i];
        let next = match c.kind {
            ControlKind::Toggle => 1.0 - v,
            _ if !c.nudges.is_empty() => {
                if dir > 0 {
                    c.nudges.iter().copied().find(|n| *n > v + 1e-4).unwrap_or(c.max)
                } else {
                    c.nudges.iter().rev().copied().find(|n| *n < v - 1e-4).unwrap_or(c.min)
                }
            }
            _ => v + c.step * dir as f32,
        };
        self.set(i, next);
    }

    /// The value as shown: "−24 dB", "6:1", "On", "Gentle".
    pub fn display(&self, i: usize) -> String {
        let c = control(i);
        let v = self.v[i];
        match c.kind {
            ControlKind::Toggle => if v >= 0.5 { "On" } else { "Off" }.into(),
            ControlKind::Choice(names) => names.get(v as usize).copied().unwrap_or("?").into(),
            ControlKind::Slider => {
                if i == ix::MAKEUP && self.keep_loudness() {
                    return "Auto".into();
                }
                if i == ix::DIALOG && v == 0.0 {
                    return "Off".into();
                }
                if i == ix::CROSSFEED && v == 0.0 {
                    return "Off".into();
                }
                let n = if c.unit == "dB" && v > 0.0 && c.min < 0.0 {
                    format!("+{}", fmt_num(v, c.step))
                } else {
                    fmt_num(v, c.step)
                };
                match c.unit {
                    ":1" => format!("{n}:1"),
                    "%" => format!("{n}%"),
                    u => format!("{n} {u}"),
                }
            }
        }
    }

    /// Whether a control does anything with the other settings as they are (the TV dims the
    /// rest). Stage switches and the output rows always apply.
    pub fn applies(&self, i: usize) -> bool {
        match i {
            ix::THRESHOLD..=ix::DETECTION => self.on(ix::COMP) && !(i == ix::MAKEUP && self.keep_loudness()),
            ix::EQ0..ix::WIDTH => self.on(ix::EQ),
            _ => true,
        }
    }

    fn on(&self, i: usize) -> bool {
        self.v[i] >= 0.5
    }

    pub fn keep_loudness(&self) -> bool {
        self.on(ix::KEEP)
    }

    pub fn ceiling_db(&self) -> f32 {
        self.v[ix::CEILING]
    }

    /// Back to the defaults for one stage (`section`), or all of them.
    pub fn reset(&mut self, section: Option<&str>) {
        let d = CustomSound::default();
        for (i, c) in controls().enumerate() {
            if section.is_none_or(|s| s == c.section) {
                self.v[i] = d.v[i];
            }
        }
    }

    /// For the settings file: id → value.
    pub fn to_map(&self) -> BTreeMap<String, f32> {
        controls().enumerate().map(|(i, c)| (c.id.to_string(), self.v[i])).collect()
    }

    /// From the settings file; missing or unknown ids keep their defaults.
    pub fn from_map(map: &BTreeMap<String, f32>) -> Self {
        let mut s = CustomSound::default();
        for (k, v) in map {
            s.set_id(k, *v);
        }
        s
    }

    /// The filters for a track with this channel layout (mpv's `audio-params/channels`),
    /// without the limiter.
    fn filters(&self, channel_layout: &str) -> Vec<Filter> {
        let mut out = Vec::new();
        let mut stereo = matches!(super::audio::speakers(channel_layout).as_slice(), [a, b] if a == "FL" && b == "FR");
        let lift = self.v[ix::DIALOG];
        if lift > 0.0
            && let Some(pan) = super::audio::dialog_downmix_weighted(channel_layout, 0.707 * 10f32.powf(lift / 20.0))
        {
            out.push(Filter::new("pan", "", false).opt("", pan));
            stereo = true;
        }
        let lev = self.v[ix::LEVELLER] as usize;
        if lev > 0 {
            let (g, m) = LEVELLER_SETTINGS[lev.min(3)];
            out.push(Filter::new("dynaudnorm", "lev", false).opt("f", 250).opt("g", g).opt("m", m).opt("p", 0.9));
        }
        if self.on(ix::COMP) {
            let makeup = if self.keep_loudness() { 0.0 } else { self.v[ix::MAKEUP] };
            out.push(
                Filter::new("acompressor", "comp", true)
                    .opt("threshold", format!("{}dB", self.v[ix::THRESHOLD]))
                    .opt("ratio", self.v[ix::RATIO])
                    .opt("knee", format!("{}dB", self.v[ix::KNEE]))
                    .opt("attack", self.v[ix::ATTACK])
                    .opt("release", self.v[ix::RELEASE])
                    .opt("makeup", format!("{makeup}dB"))
                    .opt("mix", self.v[ix::MIX] / 100.0)
                    .opt("detection", if self.on(ix::DETECTION) { "peak" } else { "rms" }),
            );
        }
        if self.on(ix::EQ) {
            const INST: [&str; 10] = ["eq0", "eq1", "eq2", "eq3", "eq4", "eq5", "eq6", "eq7", "eq8", "eq9"];
            for (b, f) in EQ_FREQS.iter().enumerate() {
                // An octave wide each, so neighbouring bands join into a smooth curve.
                out.push(
                    Filter::new("equalizer", INST[b], true)
                        .opt("f", f)
                        .opt("t", "o")
                        .opt("w", 1)
                        .opt("g", self.v[ix::EQ0 + b]),
                );
            }
        }
        if stereo {
            // Always there on stereo output, so the slider moves through 100% without a rebuild.
            out.push(Filter::new("extrastereo", "width", true).opt("m", self.v[ix::WIDTH] / 100.0).opt("c", 0));
            let cf = self.v[ix::CROSSFEED];
            if cf > 0.0 {
                out.push(
                    Filter::new("crossfeed", "cf", true).opt("strength", cf / 100.0 * 0.8).opt("range", 0.5).opt("level_in", 1),
                );
            }
        }
        out
    }

    /// The lavfi graph (no limiter); `None` when nothing is switched on.
    pub fn graph(&self, channel_layout: &str) -> Option<String> {
        let f = self.filters(channel_layout);
        if f.is_empty() {
            return None;
        }
        Some(f.iter().map(Filter::render).collect::<Vec<_>>().join(","))
    }

    /// What has to be sent to the running chain to turn `self` into `new`: (filter, option,
    /// value) for `af-command`. `None` when the chain has to be rebuilt (a stage switched on
    /// or off, a fixed value changed, or a different limiter).
    pub fn live_changes(&self, new: &CustomSound, channel_layout: &str) -> Option<Vec<(String, String, String)>> {
        if self.keep_loudness() != new.keep_loudness() || self.ceiling_db() != new.ceiling_db() {
            return None;
        }
        let (a, b) = (self.filters(channel_layout), new.filters(channel_layout));
        if a.len() != b.len() {
            return None;
        }
        let mut cmds = Vec::new();
        for (fa, fb) in a.iter().zip(&b) {
            if fa.name != fb.name || fa.inst != fb.inst || fa.opts.len() != fb.opts.len() {
                return None;
            }
            for ((ka, va), (kb, vb)) in fa.opts.iter().zip(&fb.opts) {
                if ka != kb {
                    return None;
                }
                if va != vb {
                    if !fa.live {
                        return None;
                    }
                    cmds.push((fb.target(), kb.to_string(), vb.clone()));
                }
            }
        }
        Some(cmds)
    }

    /// Typical loudness out for input at `lufs`, before the match stage: a rough static model
    /// the meters refine while playing.
    pub fn expected_out(&self, lufs: f32) -> f32 {
        let mut l = lufs;
        let lev = self.v[ix::LEVELLER] as usize;
        if lev > 0 {
            let most = 20.0 * LEVELLER_SETTINGS[lev.min(3)].1.log10();
            if l < -13.5 {
                l = (l + most).min(-13.5);
            }
        }
        if self.on(ix::COMP) {
            let (t, r) = (self.v[ix::THRESHOLD], self.v[ix::RATIO]);
            let squeezed = if l > t { t + (l - t) / r } else { l };
            let makeup = if self.keep_loudness() { 0.0 } else { self.v[ix::MAKEUP] };
            let wet = squeezed + makeup;
            let mix = self.v[ix::MIX] / 100.0;
            let amp = mix * 10f32.powf(wet / 20.0) + (1.0 - mix) * 10f32.powf(l / 20.0);
            l = 20.0 * amp.max(1e-6).log10();
        }
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn table_lines_up() {
        assert_eq!(control(ix::THRESHOLD).id, "threshold-db");
        assert_eq!(control(ix::EQ0).id, "eq-31");
        assert_eq!(control(ix::EQ0 + 9).id, "eq-16k");
        assert_eq!(control(ix::WIDTH).id, "width-pct");
        assert_eq!(control(ix::KEEP).id, "keep-loudness");
        assert_eq!(control(ix::CEILING).id, "ceiling-db");
        let mut ids: Vec<_> = controls().map(|c| c.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), N);
        for c in controls() {
            assert!(c.default >= c.min && c.default <= c.max, "{}", c.id);
        }
    }

    #[test]
    fn set_snaps_and_clamps() {
        let mut s = CustomSound::default();
        s.set(ix::RATIO, 3.13);
        assert_eq!(s.get(ix::RATIO), 3.1);
        s.set(ix::THRESHOLD, -99.0);
        assert_eq!(s.get(ix::THRESHOLD), -60.0);
        s.set(ix::LEVELLER, 7.0);
        assert_eq!(s.get(ix::LEVELLER), 3.0);
        s.set(ix::ATTACK, f32::NAN);
        assert_eq!(s.get(ix::ATTACK), 5.0);
    }

    #[test]
    fn nudges_step_through_lists_from_any_value() {
        let mut s = CustomSound::default();
        s.set(ix::ATTACK, 12.0);
        s.nudge(ix::ATTACK, 1);
        assert_eq!(s.get(ix::ATTACK), 15.0);
        s.nudge(ix::ATTACK, -1);
        s.nudge(ix::ATTACK, -1);
        assert_eq!(s.get(ix::ATTACK), 7.0);
        s.nudge(ix::EQ, 1);
        assert!(s.on(ix::EQ));
        s.nudge(ix::THRESHOLD, -1);
        assert_eq!(s.get(ix::THRESHOLD), -25.0);
    }

    #[test]
    fn display_text() {
        let mut s = CustomSound::default();
        assert_eq!(s.display(ix::THRESHOLD), "−24 dB");
        assert_eq!(s.display(ix::RATIO), "6:1");
        assert_eq!(s.display(ix::MAKEUP), "Auto");
        assert_eq!(s.display(ix::LEVELLER), "Off");
        s.set(ix::EQ0, 3.5);
        assert_eq!(s.display(ix::EQ0), "+3.5 dB");
        s.set(ix::ATTACK, 0.5);
        assert_eq!(s.display(ix::ATTACK), "0.5 ms");
    }

    #[test]
    fn map_round_trip_and_old_settings() {
        let mut s = CustomSound::default();
        s.set(ix::EQ0 + 3, -4.0);
        assert_eq!(CustomSound::from_map(&s.to_map()), s);
        // The settings file of earlier versions held only the compressor's five values.
        let old: BTreeMap<String, f32> =
            [("threshold-db", -30.0), ("ratio", 4.0), ("bogus", 1.0)].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let s = CustomSound::from_map(&old);
        assert_eq!(s.get(ix::THRESHOLD), -30.0);
        assert_eq!(s.get(ix::RATIO), 4.0);
    }

    #[test]
    fn slider_moves_are_live_and_switches_rebuild() {
        let mut a = CustomSound::default();
        a.set(ix::EQ, 1.0);
        let mut b = a;
        b.set(ix::THRESHOLD, -30.0);
        b.set(ix::EQ0 + 2, 4.0);
        b.set(ix::WIDTH, 140.0);
        let cmds = a.live_changes(&b, "stereo").unwrap();
        assert_eq!(
            cmds,
            vec![
                ("acompressor@comp".into(), "threshold".into(), "-30dB".into()),
                ("equalizer@eq2".into(), "g".into(), "4".into()),
                ("extrastereo@width".into(), "m".into(), "1.4".into()),
            ]
        );
        let mut c = b;
        c.set(ix::LEVELLER, 1.0);
        assert!(b.live_changes(&c, "stereo").is_none());
        let mut d = b;
        d.set(ix::CEILING, -3.0);
        assert!(b.live_changes(&d, "stereo").is_none());
        // The dialog lift's pan gains are fixed once built.
        let mut e = b;
        e.set(ix::DIALOG, 6.0);
        let mut f = e;
        f.set(ix::DIALOG, 8.0);
        assert!(e.live_changes(&f, "5.1").is_none());
        // On stereo there's no centre to lift: nothing changes.
        assert_eq!(e.live_changes(&f, "stereo"), Some(vec![]));
    }

    #[test]
    fn expected_out_model() {
        let mut s = CustomSound::default();
        // -24 threshold, 6:1, keep loudness: -12 in comes out 10 dB lower.
        assert!((s.expected_out(-12.0) - -22.0).abs() < 0.01);
        assert_eq!(s.expected_out(-30.0), -30.0);
        s.set(ix::COMP, 0.0);
        assert_eq!(s.expected_out(-12.0), -12.0);
    }

    /// Every stage on, on every layout, through ffmpeg; then the live commands sent with
    /// asendcmd, proving ffmpeg takes each option change by these names and values.
    #[test]
    fn ffmpeg_accepts_graphs_and_commands() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("ffmpeg not installed; skipping");
            return;
        }
        let mut all = CustomSound::default();
        all.set(ix::DIALOG, 6.0);
        all.set(ix::LEVELLER, 2.0);
        all.set(ix::EQ, 1.0);
        all.set(ix::CROSSFEED, 40.0);
        all.set(ix::DETECTION, 1.0);
        let mut moved = all;
        for i in [ix::THRESHOLD, ix::KNEE, ix::MIX, ix::EQ0 + 4, ix::WIDTH, ix::CROSSFEED] {
            moved.nudge(i, -1);
        }
        moved.nudge(ix::DETECTION, -1);
        moved.nudge(ix::ATTACK, 1);
        for layout in ["mono", "stereo", "5.1", "5.1(side)", "7.1"] {
            let graph = all.graph(layout).unwrap();
            let cmds = all.live_changes(&moved, layout).unwrap();
            let sends: Vec<String> = cmds.iter().map(|(t, k, v)| format!("0.2 {t} {k} {v}")).collect();
            let full = if sends.is_empty() {
                graph.clone()
            } else {
                format!("asendcmd=c='{}',{graph}", sends.join(";"))
            };
            let out = Command::new("ffmpeg")
                .args(["-hide_banner", "-nostdin", "-loglevel", "verbose", "-f", "lavfi", "-i"])
                .arg(format!("sine=f=300:sample_rate=48000,aformat=channel_layouts={layout}"))
                .args(["-t", "0.5", "-af", &full, "-f", "null", "-"])
                .output()
                .unwrap();
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success() && !err.contains("[error]"), "{layout}: {full}\n{err}");
            let replies: Vec<&str> = err.lines().filter(|l| l.contains("Command reply")).collect();
            assert_eq!(replies.len(), cmds.len(), "{layout}: {full}\n{err}");
            assert!(replies.iter().all(|l| l.contains("ret:Success")), "{layout}: {replies:?}");
            if layout == "stereo" {
                assert!(cmds.len() >= 8, "{cmds:?}");
            }
        }
    }
}
