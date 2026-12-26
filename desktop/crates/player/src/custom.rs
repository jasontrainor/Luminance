//! The Custom sound: a processing chain the user sets up stage by stage, from the TV or the
//! phone. Every setting is a [`Control`] in one table, so the TV's panel, the phone's Sound
//! screen and the settings file all read the same ids, ranges and steps.
//!
//! Stages, in order: noise reduction, dialog (centre lift for surround, voice extraction for
//! stereo, speech leveller, de-esser), leveller, compressor, multiband compressor, dynamic EQ,
//! tone (shelves and cuts), 10-band equalizer, bass (sub boost, virtual bass), stereo (width,
//! crossfeed, upmix to 5.1), speakers (level and delay per speaker), then the limiter. Most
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
    /// "dB", "ms", "Hz", "kHz", ":1", "%", "LUFS" or empty.
    pub unit: &'static str,
    /// Sliders work on a log scale (times, frequencies).
    pub log: bool,
    /// At this value the stage is off (shown as "Off").
    pub off_at: Option<f32>,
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
    Control {
        id,
        section,
        label,
        hint,
        kind: ControlKind::Slider,
        min,
        max,
        step,
        nudges: &[],
        unit,
        log: false,
        off_at: None,
        default,
    }
}

/// A slider whose `off` value turns its stage off.
const fn amount(
    id: &'static str,
    section: &'static str,
    label: &'static str,
    hint: &'static str,
    range: (f32, f32, f32),
    unit: &'static str,
    off: f32,
) -> Control {
    Control { off_at: Some(off), ..slider(id, section, label, hint, range, unit, off) }
}

const fn toggle(id: &'static str, section: &'static str, label: &'static str, hint: &'static str, on: bool) -> Control {
    Control {
        kind: ControlKind::Toggle,
        ..slider(id, section, label, hint, (0.0, 1.0, 1.0), "", if on { 1.0 } else { 0.0 })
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
        kind: ControlKind::Choice(options),
        ..slider(id, section, label, hint, (0.0, (options.len() - 1) as f32, 1.0), "", default)
    }
}

const fn eq_band(id: &'static str, label: &'static str) -> Control {
    slider(id, EQ, label, "", (-12.0, 12.0, 0.5), "dB", 0.0)
}

const fn trim(id: &'static str, label: &'static str) -> Control {
    slider(id, SPEAKERS, label, "", (-12.0, 12.0, 0.5), "dB", 0.0)
}

const fn delay(id: &'static str, label: &'static str) -> Control {
    slider(id, SPEAKERS, label, "", (0.0, 30.0, 0.5), "ms", 0.0)
}

const CLEAN: &str = "Clean-up";
const DIALOG: &str = "Dialog";
const LEVELLER: &str = "Leveller";
const COMP: &str = "Compressor";
const MULTI: &str = "Multiband";
const DYNEQ: &str = "Dynamic EQ";
const TONE: &str = "Tone";
const EQ: &str = "Equalizer";
/// The equalizer's section name.
pub const EQ_SECTION: &str = EQ;
const BASS: &str = "Bass";
const SPACE: &str = "Stereo";
const SPEAKERS: &str = "Speakers";
const OUTPUT: &str = "Output";

/// Leveller strengths: (dynaudnorm window in 250 ms frames, most it raises, as a factor).
const LEVELLER_SETTINGS: [(u32, f32); 4] = [(0, 1.0), (31, 3.0), (21, 5.0), (15, 10.0)];

/// Multiband strengths: (threshold dB, ratio) for every band.
const MULTIBAND_SETTINGS: [(f32, f32); 4] = [(0.0, 1.0), (-30.0, 2.0), (-35.0, 3.0), (-40.0, 5.0)];

/// Centre frequencies of the equalizer bands, in Hz.
pub const EQ_FREQS: [f32; 10] = [31.0, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

/// Speakers with their own level and delay: (ffmpeg name, level id, delay id).
const SPEAKER_IDS: [(&str, &str, &str); 8] = [
    ("FL", "trim-fl", "delay-fl"),
    ("FR", "trim-fr", "delay-fr"),
    ("FC", "trim-fc", "delay-fc"),
    ("LFE", "trim-lfe", "delay-lfe"),
    ("SL", "trim-sl", "delay-sl"),
    ("SR", "trim-sr", "delay-sr"),
    ("BL", "trim-bl", "delay-bl"),
    ("BR", "trim-br", "delay-br"),
];

/// Limiter styles.
pub const LIMITER_STYLES: [&str; 3] = ["Limiter", "Soft clip", "Psychoacoustic"];

pub const CONTROLS: &[Control] = &[
    // Clean-up
    amount(
        "denoise-db",
        CLEAN,
        "Noise reduction",
        "Takes out steady hiss and hum (old or low-budget recordings)",
        (0.0, 40.0, 1.0),
        "dB",
        0.0,
    ),
    // Dialog
    amount(
        "dialog-db",
        DIALOG,
        "Centre lift",
        "Raises the voice channel and folds the sound to stereo. 0 leaves the layout alone",
        (0.0, 12.0, 0.5),
        "dB",
        0.0,
    ),
    toggle(
        "voice-extract",
        DIALOG,
        "Find voices in stereo",
        "Stereo tracks: pulls a voice channel out of the mix so Centre lift works on them too",
        false,
    ),
    toggle("speech", DIALOG, "Speech leveller", "Raises quiet lines phrase by phrase", false),
    slider("speech-raise-db", DIALOG, "Most raise", "How far quiet speech may be raised", (1.0, 24.0, 1.0), "dB", 12.0),
    slider("speech-cut-db", DIALOG, "Most cut", "How far loud speech may be lowered", (0.0, 24.0, 1.0), "dB", 6.0),
    amount("deess-pct", DIALOG, "De-esser", "Softens harsh “s” sounds", (0.0, 100.0, 5.0), "%", 0.0),
    // Leveller
    choice(
        "leveller",
        LEVELLER,
        "Leveller",
        "Slowly evens out quiet and loud scenes before the compressor",
        &["Off", "Gentle", "Medium", "Strong"],
        0.0,
    ),
    // Compressor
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
    choice("detection", COMP, "Detection", "RMS follows loudness; Peak catches short bangs", &["RMS", "Peak"], 0.0),
    // Multiband
    choice(
        "multiband",
        MULTI,
        "Multiband",
        "Compresses bass, middle and treble on their own, like a soundbar's night mode",
        &["Off", "Light", "Medium", "Strong"],
        0.0,
    ),
    Control {
        log: true,
        ..slider("mb-low-hz", MULTI, "Bass split", "Where bass ends and the middle starts", (60.0, 500.0, 10.0), "Hz", 200.0)
    },
    Control {
        log: true,
        ..slider("mb-high-hz", MULTI, "Treble split", "Where the middle ends and treble starts", (1000.0, 8000.0, 100.0), "Hz", 3000.0)
    },
    // Dynamic EQ
    toggle("dyneq", DYNEQ, "Dynamic EQ", "Cuts one band only while it's loud: tames booms without thinning the sound", false),
    Control {
        log: true,
        nudges: &[40.0, 60.0, 80.0, 100.0, 150.0, 200.0, 300.0, 500.0, 1000.0, 2000.0, 3000.0, 5000.0, 8000.0],
        ..slider("dyneq-hz", DYNEQ, "Frequency", "The band it watches and cuts", (20.0, 16000.0, 1.0), "Hz", 100.0)
    },
    slider("dyneq-q", DYNEQ, "Width", "Q: low is wide, high is narrow", (0.3, 8.0, 0.1), "", 1.0),
    slider("dyneq-threshold-db", DYNEQ, "Threshold", "The band is cut when it's louder than this", (-60.0, 0.0, 1.0), "dB", -30.0),
    slider("dyneq-ratio", DYNEQ, "Ratio", "How hard it cuts", (1.0, 20.0, 0.5), ":1", 4.0),
    slider("dyneq-range-db", DYNEQ, "Most cut", "The deepest cut it makes", (1.0, 24.0, 1.0), "dB", 9.0),
    // Tone
    slider("bass-db", TONE, "Bass", "Low shelf at 100 Hz", (-12.0, 12.0, 0.5), "dB", 0.0),
    slider("treble-db", TONE, "Treble", "High shelf at 8 kHz", (-12.0, 12.0, 0.5), "dB", 0.0),
    amount(
        "low-cut-hz",
        TONE,
        "Low cut",
        "Removes rumble below this; stops small speakers distorting",
        (0.0, 300.0, 5.0),
        "Hz",
        0.0,
    ),
    Control {
        off_at: Some(20.0),
        ..slider("high-cut-khz", TONE, "High cut", "Removes treble above this", (4.0, 20.0, 0.5), "kHz", 20.0)
    },
    // Equalizer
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
    // Bass
    amount("sub-boost-db", BASS, "Sub boost", "Fuller low end on speakers without a subwoofer", (0.0, 12.0, 0.5), "dB", 0.0),
    slider("sub-hz", BASS, "Sub frequency", "Bass below this is boosted", (50.0, 200.0, 5.0), "Hz", 100.0),
    amount(
        "virtual-bass-pct",
        BASS,
        "Virtual bass",
        "Stereo: adds overtones so small speakers seem to play bass they can't",
        (0.0, 100.0, 5.0),
        "%",
        0.0,
    ),
    // Stereo
    slider("width-pct", SPACE, "Width", "Stereo output: 0 is mono, 100 as mixed, above widens", (0.0, 200.0, 5.0), "%", 100.0),
    choice(
        "crossfeed-style",
        SPACE,
        "Crossfeed",
        "For headphones: a little of each side in the other, like speakers. Natural, Chu Moy and Jan Meier are bs2b's settings",
        &["Off", "Adjustable", "Natural", "Chu Moy", "Jan Meier"],
        0.0,
    ),
    slider("crossfeed-pct", SPACE, "Crossfeed amount", "For Adjustable crossfeed", (5.0, 100.0, 5.0), "%", 40.0),
    toggle("upmix", SPACE, "Upmix to 5.1", "Stereo tracks spread over a surround system", false),
    // Speakers
    trim("trim-fl", "Front left level"),
    trim("trim-fr", "Front right level"),
    trim("trim-fc", "Centre level"),
    trim("trim-lfe", "Subwoofer (LFE) level"),
    trim("trim-sl", "Side left level"),
    trim("trim-sr", "Side right level"),
    trim("trim-bl", "Back left level"),
    trim("trim-br", "Back right level"),
    delay("delay-fl", "Front left delay"),
    delay("delay-fr", "Front right delay"),
    delay("delay-fc", "Centre delay"),
    delay("delay-lfe", "Subwoofer delay"),
    delay("delay-sl", "Side left delay"),
    delay("delay-sr", "Side right delay"),
    delay("delay-bl", "Back left delay"),
    delay("delay-br", "Back right delay"),
    // Output
    toggle(
        "keep-loudness",
        OUTPUT,
        "Keep loudness",
        "Steers the result back to the show's own loudness, so changes alter evenness, not volume",
        true,
    ),
    toggle("target", OUTPUT, "Aim for a level", "Holds every show's dialogue at the level below instead", false),
    slider("target-lufs", OUTPUT, "Dialogue level", "Typical loudness to hold (TV is about −24, streaming −16)", (-31.0, -12.0, 1.0), "LUFS", -22.0),
    choice(
        "limiter-style",
        OUTPUT,
        "Peak control",
        "Limiter is cleanest; soft clip and psychoacoustic squash peaks more gently",
        &LIMITER_STYLES,
        0.0,
    ),
    slider("ceiling-db", OUTPUT, "Ceiling", "Peaks never go above this", (-12.0, 0.0, 0.5), "dB", -1.0),
];

pub const N: usize = CONTROLS.len();

/// Every control, in order.
pub fn controls() -> impl Iterator<Item = &'static Control> {
    CONTROLS.iter()
}

pub fn control(i: usize) -> &'static Control {
    &CONTROLS[i]
}

/// Index of a control by id.
pub fn index_of(id: &str) -> Option<usize> {
    CONTROLS.iter().position(|c| c.id == id)
}

/// One filter of the chain: `name@inst=key=value:…`. `live` options can change while playing.
#[derive(Debug, Clone, PartialEq)]
struct Filter {
    name: &'static str,
    inst: &'static str,
    opts: Vec<(&'static str, String)>,
    live: bool,
    /// Pad labels before and after, for the parts of the graph that split and join
    /// (`[mbl]acompressor…[mba]`). A filter with `post` labels ends its chain.
    pre: &'static str,
    post: &'static str,
}

impl Filter {
    fn new(name: &'static str, inst: &'static str, live: bool) -> Self {
        Self { name, inst, opts: Vec::new(), live, pre: "", post: "" }
    }

    fn pads(mut self, pre: &'static str, post: &'static str) -> Self {
        self.pre = pre;
        self.post = post;
        self
    }

    fn opt(mut self, key: &'static str, value: impl std::fmt::Display) -> Self {
        self.opts.push((key, value.to_string()));
        self
    }

    fn target(&self) -> String {
        if self.inst.is_empty() { self.name.to_string() } else { format!("{}@{}", self.name, self.inst) }
    }

    fn render(&self) -> String {
        let mut s = format!("{}{}", self.pre, self.target());
        for (i, (k, v)) in self.opts.iter().enumerate() {
            s.push(if i == 0 { '=' } else { ':' });
            if k.is_empty() {
                s.push_str(v);
            } else {
                let _ = write!(s, "{k}={v}");
            }
        }
        s.push_str(self.post);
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

fn db_to_amp(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// A number for a filter option: short, no float dust.
fn num(v: f32) -> String {
    let s = format!("{:.4}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

impl CustomSound {
    pub fn get(&self, i: usize) -> f32 {
        self.v[i]
    }

    pub fn get_id(&self, id: &str) -> Option<f32> {
        index_of(id).map(|i| self.v[i])
    }

    /// A value by id. Panics on an unknown id (a typo here, caught by the tests).
    fn val(&self, id: &str) -> f32 {
        self.v[index_of(id).unwrap_or_else(|| panic!("no control {id}"))]
    }

    fn on(&self, id: &str) -> bool {
        self.val(id) >= 0.5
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

    /// The value as shown: "−24 dB", "6:1", "On", "Gentle", "2.5 kHz".
    pub fn display(&self, i: usize) -> String {
        let c = control(i);
        let v = self.v[i];
        match c.kind {
            ControlKind::Toggle => if v >= 0.5 { "On" } else { "Off" }.into(),
            ControlKind::Choice(names) => names.get(v as usize).copied().unwrap_or("?").into(),
            ControlKind::Slider => {
                if c.id == "makeup-db" && self.keep_loudness() {
                    return "Auto".into();
                }
                if c.off_at == Some(v) {
                    return "Off".into();
                }
                if c.unit == "Hz" && v >= 1000.0 {
                    return format!("{} kHz", fmt_num(v / 1000.0, 0.1));
                }
                let n = if c.unit == "dB" && v > 0.0 && c.min < 0.0 {
                    format!("+{}", fmt_num(v, c.step))
                } else {
                    fmt_num(v, c.step)
                };
                match c.unit {
                    ":1" => format!("{n}:1"),
                    "%" => format!("{n}%"),
                    "" => n,
                    u => format!("{n} {u}"),
                }
            }
        }
    }

    /// Whether a control does anything with the other settings as they are (the TV and the
    /// phone dim the rest).
    pub fn applies(&self, i: usize) -> bool {
        let id = control(i).id;
        match id {
            "voice-extract" => self.val("dialog-db") > 0.0,
            "speech-raise-db" | "speech-cut-db" => self.on("speech"),
            "makeup-db" => self.on("compressor") && !self.keep_loudness(),
            "threshold-db" | "ratio" | "knee-db" | "attack-ms" | "release-ms" | "mix-pct" | "detection" => {
                self.on("compressor")
            }
            "mb-low-hz" | "mb-high-hz" => self.val("multiband") > 0.0,
            "sub-hz" => self.val("sub-boost-db") > 0.0,
            "crossfeed-pct" => self.val("crossfeed-style") == 1.0,
            "target" => self.keep_loudness(),
            "target-lufs" => self.keep_loudness() && self.on("target"),
            _ if id.starts_with("eq-") => self.on("eq"),
            _ if id.starts_with("dyneq-") => self.on("dyneq"),
            _ => true,
        }
    }

    pub fn keep_loudness(&self) -> bool {
        self.on("keep-loudness")
    }

    /// The dialogue level to hold, when one is set (instead of the show's own).
    pub fn target_lufs(&self) -> Option<f32> {
        (self.keep_loudness() && self.on("target")).then(|| self.val("target-lufs"))
    }

    pub fn ceiling_db(&self) -> f32 {
        self.val("ceiling-db")
    }

    /// Index into [`LIMITER_STYLES`].
    pub fn limiter_style(&self) -> usize {
        self.val("limiter-style") as usize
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
        // 0.5.0 turned crossfeed on with its amount alone.
        if !map.contains_key("crossfeed-style") && map.get("crossfeed-pct").is_some_and(|v| *v > 0.0) {
            s.set_id("crossfeed-style", 1.0);
        }
        s
    }

    /// The filters for a track with this channel layout (mpv's `audio-params/channels`),
    /// without the limiter.
    fn filters(&self, channel_layout: &str) -> Vec<Filter> {
        let mut out = Vec::new();
        let mut chans = super::audio::speakers(channel_layout);
        let is_stereo = |c: &[String]| matches!(c, [a, b] if a == "FL" && b == "FR");
        let stereo_names = || vec!["FL".to_string(), "FR".to_string()];

        let nr = self.val("denoise-db");
        if nr > 0.0 {
            out.push(Filter::new("afftdn", "nr", true).opt("nr", nr).opt("nf", -50).opt("tn", 1));
        }

        let lift = self.val("dialog-db");
        if lift > 0.0 {
            let centre = 0.707 * db_to_amp(lift);
            let lfe = 0.3 * db_to_amp(self.val("trim-lfe"));
            if let Some(pan) = super::audio::dialog_downmix_weighted(channel_layout, centre, lfe) {
                out.push(Filter::new("pan", "", false).opt("", pan));
                chans = stereo_names();
            } else if is_stereo(&chans) && self.on("voice-extract") {
                out.push(Filter::new("dialoguenhance", "voice", false));
                let w = num(centre);
                out.push(Filter::new("pan", "", false).opt("", format!("stereo|FL<FL+{w}*FC|FR<FR+{w}*FC")));
            }
        }
        if self.on("speech") {
            out.push(
                Filter::new("speechnorm", "speech", true)
                    .opt("e", num(db_to_amp(self.val("speech-raise-db"))))
                    .opt("c", num(db_to_amp(self.val("speech-cut-db"))))
                    .opt("p", 0.95)
                    .opt("l", 1),
            );
        }
        let deess = self.val("deess-pct");
        if deess > 0.0 {
            out.push(Filter::new("deesser", "", false).opt("i", num(deess / 100.0)));
        }

        let lev = self.val("leveller") as usize;
        if lev > 0 {
            let (g, m) = LEVELLER_SETTINGS[lev.min(3)];
            out.push(Filter::new("dynaudnorm", "lev", false).opt("f", 250).opt("g", g).opt("m", m).opt("p", 0.9));
        }

        if self.on("compressor") {
            let makeup = if self.keep_loudness() { 0.0 } else { self.val("makeup-db") };
            out.push(
                Filter::new("acompressor", "comp", true)
                    .opt("threshold", format!("{}dB", self.val("threshold-db")))
                    .opt("ratio", self.val("ratio"))
                    .opt("knee", format!("{}dB", self.val("knee-db")))
                    .opt("attack", self.val("attack-ms"))
                    .opt("release", self.val("release-ms"))
                    .opt("makeup", format!("{makeup}dB"))
                    .opt("mix", num(self.val("mix-pct") / 100.0))
                    .opt("detection", if self.on("detection") { "peak" } else { "rms" }),
            );
        }

        let mb = self.val("multiband") as usize;
        if mb > 0 {
            // Three bands, each with its own compressor, mixed back together. (ffmpeg's
            // mcompand does the same in one filter but runs away after the leveller.)
            let (t, r) = MULTIBAND_SETTINGS[mb.min(3)];
            out.push(
                Filter::new("acrossover", "mb", false)
                    .opt("split", format!("{} {}", num(self.val("mb-low-hz")), num(self.val("mb-high-hz"))))
                    .pads("", "[mbl][mbm][mbh]"),
            );
            let bands = [("mb0", "[mbl]", "[mba]", 10, 150), ("mb1", "[mbm]", "[mbb]", 5, 100), ("mb2", "[mbh]", "[mbc]", 2, 50)];
            for (inst, pre, post, attack, release) in bands {
                out.push(
                    Filter::new("acompressor", inst, true)
                        .opt("threshold", format!("{t}dB"))
                        .opt("ratio", r)
                        .opt("attack", attack)
                        .opt("release", release)
                        .pads(pre, post),
                );
            }
            out.push(Filter::new("amix", "mbmix", false).opt("inputs", 3).opt("normalize", 0).pads("[mba][mbb][mbc]", ""));
        }

        if self.on("dyneq") {
            let f = self.val("dyneq-hz");
            let q = self.val("dyneq-q");
            out.push(
                Filter::new("adynamicequalizer", "dyneq", true)
                    .opt("threshold", num(db_to_amp(self.val("dyneq-threshold-db"))))
                    .opt("dfrequency", f)
                    .opt("dqfactor", q)
                    .opt("tfrequency", f)
                    .opt("tqfactor", q)
                    .opt("attack", 10)
                    .opt("release", 200)
                    .opt("ratio", self.val("dyneq-ratio"))
                    .opt("range", num(db_to_amp(self.val("dyneq-range-db"))))
                    .opt("mode", "cutabove"),
            );
        }

        let (bass, treble) = (self.val("bass-db"), self.val("treble-db"));
        if bass != 0.0 || treble != 0.0 {
            out.push(Filter::new("bass", "bass", true).opt("f", 100).opt("g", bass));
            out.push(Filter::new("treble", "treble", true).opt("f", 8000).opt("g", treble));
        }
        let low = self.val("low-cut-hz");
        if low > 0.0 {
            out.push(Filter::new("highpass", "lowcut", true).opt("f", low));
        }
        let high = self.val("high-cut-khz");
        if high < 20.0 {
            out.push(Filter::new("lowpass", "highcut", true).opt("f", num(high * 1000.0)));
        }

        if self.on("eq") {
            const INST: [&str; 10] = ["eq0", "eq1", "eq2", "eq3", "eq4", "eq5", "eq6", "eq7", "eq8", "eq9"];
            let eq0 = index_of("eq-31").unwrap_or(0);
            for (b, f) in EQ_FREQS.iter().enumerate() {
                // An octave wide each, so neighbouring bands join into a smooth curve.
                out.push(Filter::new("equalizer", INST[b], true).opt("f", f).opt("t", "o").opt("w", 1).opt("g", self.v[eq0 + b]));
            }
        }

        let sub = self.val("sub-boost-db");
        if sub > 0.0 {
            out.push(
                Filter::new("asubboost", "sub", true)
                    .opt("boost", num(db_to_amp(sub)))
                    .opt("cutoff", self.val("sub-hz"))
                    .opt("dry", 1)
                    .opt("wet", 1),
            );
        }
        let vb = self.val("virtual-bass-pct");
        if vb > 0.0 && is_stereo(&chans) {
            // Adds a bass channel of overtones; folded back into both sides.
            out.push(Filter::new("virtualbass", "vbass", true).opt("strength", num(0.5 + vb / 100.0 * 2.5)));
            out.push(Filter::new("pan", "", false).opt("", "stereo|FL=FL+0.7*LFE|FR=FR+0.7*LFE"));
        }

        if is_stereo(&chans) {
            // Always there on stereo output, so the slider moves through 100% without a rebuild.
            out.push(Filter::new("extrastereo", "width", true).opt("m", num(self.val("width-pct") / 100.0)).opt("c", 0));
            match self.val("crossfeed-style") as usize {
                1 => out.push(
                    Filter::new("crossfeed", "cf", true)
                        .opt("strength", num(self.val("crossfeed-pct") / 100.0 * 0.8))
                        .opt("range", 0.5)
                        .opt("level_in", 1),
                ),
                p @ 2..=4 => out.push(Filter::new("bs2b", "", false).opt("profile", p - 1)),
                _ => {}
            }
            if self.on("upmix") {
                out.push(Filter::new("surround", "", false).opt("chl_out", "5.1"));
                chans = super::audio::speakers("5.1");
            }
        }

        // Speakers: levels (a pan with each gain) and delays, on the layout as it is now.
        let ids: Vec<(&str, &str)> = chans
            .iter()
            .map(|ch| SPEAKER_IDS.iter().find(|(n, ..)| n == ch).map_or(("", ""), |(_, t, d)| (*t, *d)))
            .collect();
        let trims: Vec<f32> = ids.iter().map(|(t, _)| if t.is_empty() { 0.0 } else { self.val(t) }).collect();
        if trims.iter().any(|t| *t != 0.0) {
            let mut pan = chans.join("+");
            for (ch, t) in chans.iter().zip(&trims) {
                let _ = write!(pan, "|{ch}={}*{ch}", num(db_to_amp(*t)));
            }
            out.push(Filter::new("pan", "", false).opt("", pan));
        }
        let delays: Vec<f32> = ids.iter().map(|(_, d)| if d.is_empty() { 0.0 } else { self.val(d) }).collect();
        if delays.iter().any(|d| *d != 0.0) {
            let list: Vec<String> = delays.iter().map(|d| num(*d)).collect();
            out.push(Filter::new("adelay", "delay", true).opt("delays", list.join("|")));
        }
        out
    }

    /// The lavfi graph (no limiter); `None` when nothing is switched on.
    pub fn graph(&self, channel_layout: &str) -> Option<String> {
        let f = self.filters(channel_layout);
        if f.is_empty() {
            return None;
        }
        let mut g = String::new();
        for (i, filter) in f.iter().enumerate() {
            if i > 0 {
                g.push(if f[i - 1].post.is_empty() { ',' } else { ';' });
            }
            g.push_str(&filter.render());
        }
        Some(g)
    }

    /// What has to be sent to the running chain to turn `self` into `new`: (filter, option,
    /// value) for `af-command`. `None` when the chain has to be rebuilt (a stage switched on
    /// or off, a fixed value changed, or a different limiter or loudness target).
    pub fn live_changes(&self, new: &CustomSound, channel_layout: &str) -> Option<Vec<(String, String, String)>> {
        if self.keep_loudness() != new.keep_loudness()
            || self.ceiling_db() != new.ceiling_db()
            || self.limiter_style() != new.limiter_style()
        {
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
        let lev = self.val("leveller") as usize;
        if lev > 0 {
            let most = 20.0 * LEVELLER_SETTINGS[lev.min(3)].1.log10();
            if l < -13.5 {
                l = (l + most).min(-13.5);
            }
        }
        if self.on("compressor") {
            let (t, r) = (self.val("threshold-db"), self.val("ratio"));
            let squeezed = if l > t { t + (l - t) / r } else { l };
            let makeup = if self.keep_loudness() { 0.0 } else { self.val("makeup-db") };
            let wet = squeezed + makeup;
            let mix = self.val("mix-pct") / 100.0;
            let amp = mix * 10f32.powf(wet / 20.0) + (1.0 - mix) * 10f32.powf(l / 20.0);
            l = 20.0 * amp.max(1e-6).log10();
        }
        l
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::process::Command;

    fn ix(id: &str) -> usize {
        index_of(id).unwrap()
    }

    /// Every stage switched on (and every speaker moved).
    pub(crate) fn everything() -> CustomSound {
        let mut s = CustomSound::default();
        for (id, v) in [
            ("denoise-db", 12.0),
            ("dialog-db", 6.0),
            ("voice-extract", 1.0),
            ("speech", 1.0),
            ("deess-pct", 50.0),
            ("leveller", 2.0),
            ("detection", 1.0),
            ("multiband", 2.0),
            ("dyneq", 1.0),
            ("bass-db", 3.0),
            ("treble-db", -2.0),
            ("low-cut-hz", 40.0),
            ("high-cut-khz", 16.0),
            ("eq", 1.0),
            ("sub-boost-db", 4.0),
            ("virtual-bass-pct", 50.0),
            ("crossfeed-style", 1.0),
            ("trim-fl", -1.0),
            ("trim-lfe", 2.0),
            ("delay-fc", 2.5),
            ("delay-bl", 6.0),
            ("target", 1.0),
            ("limiter-style", 1.0),
        ] {
            assert!(s.set_id(id, v), "{id}");
        }
        s
    }

    #[test]
    fn table_is_sound() {
        let mut ids: Vec<_> = controls().map(|c| c.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), N);
        for c in controls() {
            assert!(c.default >= c.min && c.default <= c.max, "{}", c.id);
            assert!(!c.log || c.min > 0.0, "{}", c.id);
        }
        // Sections stay together, in table order.
        let mut seen: Vec<&str> = Vec::new();
        for c in controls() {
            if seen.last() != Some(&c.section) {
                assert!(!seen.contains(&c.section), "{} split", c.section);
                seen.push(c.section);
            }
        }
        // Every id the code reads exists (val panics otherwise).
        for layout in ["mono", "stereo", "5.1", "7.1"] {
            let _ = everything().graph(layout);
        }
        for i in 0..N {
            let _ = everything().applies(i);
        }
    }

    #[test]
    fn set_snaps_and_clamps() {
        let mut s = CustomSound::default();
        s.set(ix("ratio"), 3.13);
        assert_eq!(s.get(ix("ratio")), 3.1);
        s.set(ix("threshold-db"), -99.0);
        assert_eq!(s.get(ix("threshold-db")), -60.0);
        s.set(ix("leveller"), 7.0);
        assert_eq!(s.get(ix("leveller")), 3.0);
        s.set(ix("attack-ms"), f32::NAN);
        assert_eq!(s.get(ix("attack-ms")), 5.0);
    }

    #[test]
    fn nudges_step_through_lists_from_any_value() {
        let mut s = CustomSound::default();
        let a = ix("attack-ms");
        s.set(a, 12.0);
        s.nudge(a, 1);
        assert_eq!(s.get(a), 15.0);
        s.nudge(a, -1);
        s.nudge(a, -1);
        assert_eq!(s.get(a), 7.0);
        s.nudge(ix("eq"), 1);
        assert!(s.on("eq"));
        s.nudge(ix("threshold-db"), -1);
        assert_eq!(s.get(ix("threshold-db")), -25.0);
    }

    #[test]
    fn display_text() {
        let mut s = CustomSound::default();
        assert_eq!(s.display(ix("threshold-db")), "−24 dB");
        assert_eq!(s.display(ix("ratio")), "6:1");
        assert_eq!(s.display(ix("makeup-db")), "Auto");
        assert_eq!(s.display(ix("leveller")), "Off");
        assert_eq!(s.display(ix("denoise-db")), "Off");
        assert_eq!(s.display(ix("high-cut-khz")), "Off");
        s.set_id("eq-31", 3.5);
        assert_eq!(s.display(ix("eq-31")), "+3.5 dB");
        s.set_id("attack-ms", 0.5);
        assert_eq!(s.display(ix("attack-ms")), "0.5 ms");
        s.set_id("mb-high-hz", 2500.0);
        assert_eq!(s.display(ix("mb-high-hz")), "2.5 kHz");
        assert_eq!(s.display(ix("target-lufs")), "−22 LUFS");
    }

    #[test]
    fn applies_follows_stage_switches() {
        let mut s = CustomSound::default();
        assert!(!s.applies(ix("eq-2k")));
        assert!(!s.applies(ix("makeup-db")));
        assert!(!s.applies(ix("target-lufs")));
        s.set_id("eq", 1.0);
        s.set_id("keep-loudness", 0.0);
        assert!(s.applies(ix("eq-2k")));
        assert!(s.applies(ix("makeup-db")));
        assert!(!s.applies(ix("target")));
        assert_eq!(s.target_lufs(), None);
        s.set_id("keep-loudness", 1.0);
        s.set_id("target", 1.0);
        assert_eq!(s.target_lufs(), Some(-22.0));
    }

    #[test]
    fn map_round_trip_and_old_settings() {
        let s = everything();
        assert_eq!(CustomSound::from_map(&s.to_map()), s);
        // Earlier versions held fewer values; crossfeed was on with an amount alone.
        let old: BTreeMap<String, f32> = [("threshold-db", -30.0), ("crossfeed-pct", 45.0), ("bogus", 1.0)]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        let s = CustomSound::from_map(&old);
        assert_eq!(s.get(ix("threshold-db")), -30.0);
        assert_eq!(s.get(ix("crossfeed-style")), 1.0);
        assert_eq!(s.get(ix("crossfeed-pct")), 45.0);
    }

    #[test]
    fn slider_moves_are_live_and_switches_rebuild() {
        let a = everything();
        let mut b = a;
        b.set_id("threshold-db", -30.0);
        b.set_id("eq-125", 4.0);
        b.set_id("width-pct", 140.0);
        b.set_id("delay-bl", 8.0);
        let cmds = a.live_changes(&b, "5.1").unwrap();
        assert!(cmds.contains(&("acompressor@comp".into(), "threshold".into(), "-30dB".into())), "{cmds:?}");
        assert!(cmds.contains(&("equalizer@eq2".into(), "g".into(), "4".into())), "{cmds:?}");
        // 5.1 is folded to stereo by the centre lift, so the speakers are the stereo pair.
        assert!(cmds.contains(&("extrastereo@width".into(), "m".into(), "1.4".into())), "{cmds:?}");
        let mut c = b;
        c.set_id("leveller", 1.0);
        assert!(b.live_changes(&c, "stereo").is_none());
        let mut d = b;
        d.set_id("ceiling-db", -3.0);
        assert!(b.live_changes(&d, "stereo").is_none());
        let mut e = b;
        e.set_id("limiter-style", 2.0);
        assert!(b.live_changes(&e, "stereo").is_none());
        // Speaker delays change live on a surround track left as it is.
        let mut f = CustomSound::default();
        f.set_id("delay-fc", 3.0);
        let mut g = f;
        g.set_id("delay-fc", 4.5);
        assert_eq!(f.live_changes(&g, "5.1").unwrap(), vec![("adelay@delay".into(), "delays".into(), "0|0|4.5|0|0|0".into())]);
    }

    #[test]
    fn layouts_change_through_the_chain() {
        let mut s = CustomSound::default();
        s.set_id("compressor", 0.0);
        s.set_id("upmix", 1.0);
        s.set_id("trim-bl", -2.0);
        // Stereo upmixed to 5.1, then the back left speaker trimmed.
        let g = s.graph("stereo").unwrap();
        assert!(g.contains("surround=chl_out=5.1,pan=FL+FR+FC+LFE+BL+BR|FL=1*FL"), "{g}");
        assert!(g.contains("|BL=0.7943*BL"), "{g}");
        // A 5.1 track isn't upmixed, and has no stereo stages.
        let g = s.graph("5.1").unwrap();
        assert!(!g.contains("surround") && !g.contains("extrastereo"), "{g}");
        // Voice extraction only on stereo, then folded back to stereo.
        let mut v = CustomSound::default();
        v.set_id("dialog-db", 6.0);
        v.set_id("voice-extract", 1.0);
        let g = v.graph("stereo").unwrap();
        assert!(g.starts_with("dialoguenhance@voice,pan=stereo|FL<FL+1.4107*FC"), "{g}");
    }

    #[test]
    fn expected_out_model() {
        let mut s = CustomSound::default();
        // -24 threshold, 6:1, keep loudness: -12 in comes out 10 dB lower.
        assert!((s.expected_out(-12.0) - -22.0).abs() < 0.01);
        assert_eq!(s.expected_out(-30.0), -30.0);
        s.set_id("compressor", 0.0);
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
        let mut variants = vec![everything()];
        let mut surround = everything();
        surround.set_id("dialog-db", 0.0);
        surround.set_id("upmix", 1.0);
        variants.push(surround);
        let mut bs2b = everything();
        bs2b.set_id("crossfeed-style", 3.0);
        bs2b.set_id("limiter-style", 2.0);
        variants.push(bs2b);
        for all in variants {
            let mut moved = all;
            for id in [
                "denoise-db",
                "speech-raise-db",
                "threshold-db",
                "knee-db",
                "mix-pct",
                "dyneq-hz",
                "dyneq-threshold-db",
                "bass-db",
                "low-cut-hz",
                "high-cut-khz",
                "eq-500",
                "sub-boost-db",
                "virtual-bass-pct",
                "width-pct",
                "crossfeed-pct",
                "delay-bl",
                "delay-fc",
            ] {
                moved.nudge(ix(id), -1);
            }
            moved.nudge(ix("detection"), -1);
            moved.nudge(ix("multiband"), 1);
            moved.nudge(ix("attack-ms"), 1);
            for layout in ["mono", "stereo", "5.1", "5.1(side)", "7.1"] {
                let mut graph = all.graph(layout).unwrap();
                graph.push(',');
                graph.push_str(&crate::audio::AudioPreset::Custom(all).limiter_for_tests());
                let cmds = all.live_changes(&moved, layout).unwrap();
                let sends: Vec<String> = cmds.iter().map(|(t, k, v)| format!("0.2 {t} {k} {v}")).collect();
                let full = if sends.is_empty() { graph.clone() } else { format!("asendcmd=c='{}',{graph}", sends.join(";")) };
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
                assert!(replies.iter().all(|l| l.contains("ret:Success")), "{layout}: {replies:?}\n{full}");
            }
        }
    }
}
