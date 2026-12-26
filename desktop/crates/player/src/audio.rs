//! Audio processing presets, expressed as ffmpeg lavfi filter graphs that mpv runs through its
//! `af` property. mpv can swap the chain while playing, so presets apply instantly.
//!
//! Every chain that alters dynamics ends in a limiter, so nothing ever clips.

use crate::custom::CustomSound;
use std::fmt::Write as _;

/// Final stage of every processing chain: a brick-wall limiter just under full scale.
/// `level=0` turns off alimiter's auto-level, which would otherwise raise quiet audio to the limit.
#[cfg(test)]
const LIMITER: &str = "alimiter=limit=-1dB:level=0:attack=5:release=50";

/// The limiter with its ceiling in dBFS, after a soft or psychoacoustic clipper for those
/// styles (see [`crate::custom::LIMITER_STYLES`]); the limiter stays as a safety net.
fn limiter_styled(ceiling_db: f32, style: usize) -> String {
    let hard = format!("alimiter=limit={ceiling_db}dB:level=0:attack=5:release=50");
    let amp = 10f32.powf(ceiling_db / 20.0);
    match style {
        1 => format!("asoftclip=type=tanh:threshold={amp:.4},{hard}"),
        2 => format!("apsyclip=clip={amp:.4},{hard}"),
        _ => hard,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompressorParams {
    /// Level above which gain reduction starts, in dBFS (-60..0).
    pub threshold_db: f32,
    /// Compression ratio (1..20).
    pub ratio: f32,
    /// Attack time in milliseconds (0.01..2000).
    pub attack_ms: f32,
    /// Release time in milliseconds (0.01..9000).
    pub release_ms: f32,
    /// Gain added after compression, in dB (0..36).
    pub makeup_db: f32,
}

impl CompressorParams {
    pub const NIGHT: Self = Self {
        threshold_db: -24.0,
        ratio: 6.0,
        attack_ms: 5.0,
        release_ms: 200.0,
        // Tuned so Night keeps roughly the untouched loudness (measured -15.0 vs -15.2 LUFS on a
        // TV episode) while the loudness range drops from 7.0 to 3.1 LU.
        makeup_db: 10.0,
    };

    pub const DIALOG: Self = Self {
        threshold_db: -20.0,
        ratio: 3.0,
        attack_ms: 10.0,
        release_ms: 250.0,
        makeup_db: 4.0,
    };

    /// Values limited to the ranges ffmpeg's acompressor accepts.
    pub fn clamped(self) -> Self {
        Self {
            threshold_db: self.threshold_db.clamp(-60.0, 0.0),
            ratio: self.ratio.clamp(1.0, 20.0),
            attack_ms: self.attack_ms.clamp(0.01, 2000.0),
            release_ms: self.release_ms.clamp(0.01, 9000.0),
            makeup_db: self.makeup_db.clamp(0.0, 36.0),
        }
    }

    fn to_filter(self) -> String {
        let p = self.clamped();
        format!(
            "acompressor=threshold={}dB:ratio={}:attack={}:release={}:makeup={}dB",
            p.threshold_db, p.ratio, p.attack_ms, p.release_ms, p.makeup_db
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
// Custom carries its ~70 values inline so a preset stays Copy (it lives in a Cell); a few
// hundred bytes copied on a preset change costs nothing.
#[allow(clippy::large_enum_variant)]
pub enum AudioPreset {
    /// Untouched audio.
    #[default]
    Off,
    /// Gentle, slow loudness evening-out.
    Normalize,
    /// Heavy compression: loud scenes come down, quiet speech comes up.
    Night,
    /// Surround folded to stereo with the center (dialog) channel raised, a presence boost
    /// and light compression.
    DialogBoost,
    /// The user's own chain (see [`crate::custom`]).
    Custom(CustomSound),
}

impl AudioPreset {
    pub const BUILT_IN: [AudioPreset; 4] = [
        AudioPreset::Off,
        AudioPreset::Normalize,
        AudioPreset::Night,
        AudioPreset::DialogBoost,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            AudioPreset::Off => "Off",
            AudioPreset::Normalize => "Normalize",
            AudioPreset::Night => "Night",
            AudioPreset::DialogBoost => "Dialog boost",
            AudioPreset::Custom(_) => "Custom",
        }
    }

    /// Protocol/settings name: off, normalize, night, dialog_boost, custom.
    pub fn key(&self) -> &'static str {
        match self {
            AudioPreset::Off => "off",
            AudioPreset::Normalize => "normalize",
            AudioPreset::Night => "night",
            AudioPreset::DialogBoost => "dialog_boost",
            AudioPreset::Custom(_) => "custom",
        }
    }

    /// Built-in preset by name (see [`AudioPreset::key`]).
    pub fn from_key(key: &str) -> Option<AudioPreset> {
        AudioPreset::BUILT_IN.into_iter().find(|p| p.key() == key)
    }

    /// The lavfi graph for this preset, given the playing track's channel layout as mpv
    /// reports it in `audio-params/channels` (e.g. "stereo", "5.1(side)", "fl-fr-fc-lfe-bl-br").
    /// `None` means no filtering. Ends in the limiter.
    pub fn filter_graph(&self, channel_layout: &str) -> Option<String> {
        self.fx_graph(channel_layout).map(|g| format!("{g},{}", self.limiter()))
    }

    /// The final peak stage for this preset.
    fn limiter(&self) -> String {
        match self {
            AudioPreset::Custom(c) => limiter_styled(c.ceiling_db(), c.limiter_style()),
            _ => limiter_styled(-1.0, 0),
        }
    }

    #[cfg(test)]
    pub(crate) fn limiter_for_tests(&self) -> String {
        self.limiter()
    }

    /// The dialogue level a matched preset is held at instead of the show's own, if set.
    pub fn target_lufs(&self) -> Option<f32> {
        match self {
            AudioPreset::Custom(c) => c.target_lufs(),
            _ => None,
        }
    }

    /// Peak ceiling of this preset's limiter, in dBFS.
    pub fn ceiling_db(&self) -> f32 {
        match self {
            AudioPreset::Custom(c) => c.ceiling_db(),
            _ => -1.0,
        }
    }

    /// The processing without the limiter.
    fn fx_graph(&self, channel_layout: &str) -> Option<String> {
        match self {
            AudioPreset::Off => None,
            AudioPreset::Normalize => Some("dynaudnorm=f=250:g=15:m=10:p=0.9".into()),
            AudioPreset::Night => Some(CompressorParams::NIGHT.to_filter()),
            AudioPreset::Custom(c) => c.graph(channel_layout),
            AudioPreset::DialogBoost => {
                let mut graph = String::new();
                if let Some(pan) = dialog_downmix(channel_layout) {
                    graph.push_str(&pan);
                    graph.push(',');
                }
                // Speech presence boost, one and a half octaves wide around 2 kHz.
                graph.push_str("equalizer=f=2000:t=o:w=1.5:g=4,");
                graph.push_str(&CompressorParams::DIALOG.to_filter());
                Some(graph)
            }
        }
    }

    /// The value for mpv's `af` property. Empty string clears the chain.
    pub fn mpv_af(&self, channel_layout: &str) -> String {
        match self.filter_graph(channel_layout) {
            Some(graph) => format!("lavfi=[{graph}]"),
            None => String::new(),
        }
    }

    /// The part of a show's levelling gain you hear. Levelling only turns loud shows down:
    /// raising a quiet one would need a limiter to stop it clipping, and a limiter squashes
    /// the loud moments.
    pub fn level_gain(&self, gain_db: f32) -> f32 {
        let _ = self;
        gain_db.min(0.0)
    }

    /// Whether this preset's output is steered back to the original's typical loudness, so
    /// choosing it changes how even the sound is, not how loud. Custom keeps the user's makeup.
    pub fn matches_loudness(&self) -> bool {
        match self {
            AudioPreset::Normalize | AudioPreset::Night | AudioPreset::DialogBoost => true,
            AudioPreset::Custom(c) => c.keep_loudness(),
            AudioPreset::Off => false,
        }
    }

    /// Gain before the preset. A matched preset takes the whole levelling gain, so its
    /// fixed thresholds see shows at an even level; the match stage takes the volume back.
    fn input_gain(&self, gain_db: f32) -> f32 {
        if self.matches_loudness() { gain_db } else { self.level_gain(gain_db) }
    }

    /// Typical (median short-term) loudness this preset puts out for input at `lufs`, before
    /// the match stage. Measured on TV episodes at -16 and -27 LUFS.
    fn expected_out(&self, lufs: f32) -> f32 {
        match self {
            AudioPreset::Normalize => -13.5,
            AudioPreset::Night => -14.9 + 0.345 * (lufs + 16.0),
            AudioPreset::DialogBoost => -15.5 + 0.51 * (lufs + 16.0),
            AudioPreset::Custom(c) => c.expected_out(lufs),
            AudioPreset::Off => lufs,
        }
    }

    /// The match gain to start from, for a show whose typical loudness is `typical_lufs`,
    /// until readings of what comes out refine it.
    pub fn initial_match(&self, typical_lufs: f32, gain_db: f32) -> f32 {
        if !self.matches_loudness() {
            return 0.0;
        }
        let input = typical_lufs + self.input_gain(gain_db);
        let wanted = self.target_lufs().unwrap_or(typical_lufs + self.level_gain(gain_db));
        (wanted - self.expected_out(input)).clamp(MATCH_MIN_DB, MATCH_MAX_DB)
    }

    /// The full `af` chain: a loudness meter on the original sound, the show's levelling gain,
    /// this preset, the match stage (matched presets), and a second meter on what comes out.
    /// The meters pass audio through untouched; mpv reports their readings as
    /// `af-metadata/<label>`.
    pub fn metered_af(&self, channel_layout: &str, gain_db: f32, match_db: f32) -> String {
        let gain_db = self.input_gain(gain_db);
        let mut stages: Vec<String> = Vec::new();
        if gain_db.abs() >= 0.1 {
            stages.push(format!("volume={gain_db:.1}dB"));
        }
        let graph = self.fx_graph(channel_layout);
        let matched = self.matches_loudness() && graph.is_some();
        if let Some(graph) = graph {
            stages.push(graph);
            // A matched preset's limiter moves after the match gain.
            if !matched {
                stages.push(self.limiter());
            }
        }
        let mut chain = format!("@{METER_IN}:lavfi=[{METER}]");
        if !stages.is_empty() {
            let _ = write!(chain, ",@{FX}:lavfi=[{}]", stages.join(","));
        }
        if matched {
            let _ = write!(chain, ",@{MATCH}:lavfi=[volume={match_db:.1}dB,{}]", self.limiter());
        }
        let _ = write!(chain, ",@{METER_OUT}:lavfi=[{METER}]");
        chain
    }
}

/// mpv filter label of the match stage, whose gain changes with `af-command` while playing.
pub const MATCH: &str = "luminance-match";
/// mpv filter label of the processing stage, which `af-command` changes while playing.
pub const FX: &str = "luminance-fx";
/// Range of the match gain, in dB.
pub const MATCH_MIN_DB: f32 = -24.0;
pub const MATCH_MAX_DB: f32 = 12.0;

/// EBU R128 loudness meter that only reports, as frame metadata (`lavfi.r128.M`, `.S`, …).
const METER: &str = "ebur128=metadata=1:framelog=quiet";
/// mpv filter labels of the meters before and after processing.
pub const METER_IN: &str = "luminance-in";
pub const METER_OUT: &str = "luminance-out";

/// Loudness the levelling aims for, in LUFS: between broadcast TV (-24) and loud streaming mixes (-16).
pub const LEVEL_TARGET_LUFS: f32 = -20.0;
/// Most the levelling raises or lowers a show, in dB.
pub const LEVEL_MAX_DB: f32 = 10.0;

/// The gain that brings a show measured at `lufs` to the target, rounded to half a dB.
pub fn level_gain(lufs: f32) -> f32 {
    ((LEVEL_TARGET_LUFS - lufs).clamp(-LEVEL_MAX_DB, LEVEL_MAX_DB) * 2.0).round() / 2.0
}

/// Mean loudness of short-term readings (LUFS), the way EBU R128 gates them: readings below
/// -70 are silence, then anything 10 LU below the first mean is left out. None with too
/// few readings to say.
pub fn integrated_loudness(short_term: &[f32]) -> Option<f32> {
    let audible: Vec<f32> = short_term.iter().copied().filter(|v| *v > -70.0).collect();
    if audible.len() < 10 {
        return None;
    }
    let ungated = energy_mean(&audible);
    let gated: Vec<f32> = audible.into_iter().filter(|v| *v > ungated - 10.0).collect();
    Some(energy_mean(&gated))
}

/// Loudness range (LU) of short-term readings: the spread between the quieter 10% and the
/// loudest 5%, after gating out silence and anything 20 LU below the mean (EBU Tech 3342).
pub fn loudness_range(short_term: &[f32]) -> Option<f32> {
    let audible: Vec<f32> = short_term.iter().copied().filter(|v| *v > -70.0).collect();
    if audible.len() < 10 {
        return None;
    }
    let mean = energy_mean(&audible);
    let mut gated: Vec<f32> = audible.into_iter().filter(|v| *v > mean - 20.0).collect();
    if gated.len() < 10 {
        return None;
    }
    gated.sort_by(f32::total_cmp);
    let at = |q: f32| gated[((gated.len() - 1) as f32 * q).round() as usize];
    Some(at(0.95) - at(0.10))
}

fn energy_mean(lufs: &[f32]) -> f32 {
    let sum: f64 = lufs.iter().map(|v| 10f64.powf(f64::from(*v) / 10.0)).sum();
    (10.0 * (sum / lufs.len() as f64).log10()) as f32
}

/// Speaker names (ffmpeg spelling, upper case) for an mpv channel layout string.
pub fn speakers(channel_layout: &str) -> Vec<String> {
    let named: &[&str] = match channel_layout {
        "mono" => &["FC"],
        "stereo" => &["FL", "FR"],
        "2.1" => &["FL", "FR", "LFE"],
        "3.0" => &["FL", "FR", "FC"],
        "4.0" => &["FL", "FR", "FC", "BC"],
        "quad" => &["FL", "FR", "BL", "BR"],
        "5.0" => &["FL", "FR", "FC", "BL", "BR"],
        "5.0(side)" => &["FL", "FR", "FC", "SL", "SR"],
        "5.1" => &["FL", "FR", "FC", "LFE", "BL", "BR"],
        "5.1(side)" => &["FL", "FR", "FC", "LFE", "SL", "SR"],
        "6.1" => &["FL", "FR", "FC", "LFE", "BC", "SL", "SR"],
        "7.1" => &["FL", "FR", "FC", "LFE", "BL", "BR", "SL", "SR"],
        "7.1(wide)" => &["FL", "FR", "FC", "LFE", "BL", "BR", "FLC", "FRC"],
        _ => &[],
    };
    if !named.is_empty() {
        return named.iter().map(|s| s.to_string()).collect();
    }
    // Explicit form such as "fl-fr-fc-lfe-sl-sr".
    channel_layout
        .split('-')
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|s| s.to_ascii_uppercase())
        .collect()
}

/// A `pan` filter folding a layout with a center channel down to stereo, with the center
/// weighted above the fronts. `<` makes ffmpeg renormalize the gains so the sum can't clip.
/// `None` for layouts without a center plus left/right (stereo is boosted by EQ only).
fn dialog_downmix(channel_layout: &str) -> Option<String> {
    dialog_downmix_weighted(channel_layout, 1.6, 0.3).map(|args| format!("pan={args}"))
}

/// The `pan` description (without `pan=`) folding to stereo with the centre at `centre` and
/// the LFE at `lfe` against the fronts at 1.
pub(crate) fn dialog_downmix_weighted(channel_layout: &str, centre: f32, lfe: f32) -> Option<String> {
    let sp = speakers(channel_layout);
    let has = |name: &str| sp.iter().any(|s| s == name);
    if !(has("FC") && has("FL") && has("FR")) {
        return None;
    }
    // (left source, right source, weight)
    let pairs: [(&str, &str, f32); 4] = [
        ("FL", "FR", 1.0),
        ("SL", "SR", 0.6),
        ("BL", "BR", 0.6),
        ("FLC", "FRC", 0.8),
    ];
    let centre = (centre * 100.0).round() / 100.0;
    let mut left = format!("{centre}*FC");
    let mut right = format!("{centre}*FC");
    for (l, r, w) in pairs {
        if has(l) && has(r) {
            let _ = write!(left, "+{w}*{l}");
            let _ = write!(right, "+{w}*{r}");
        }
    }
    let lfe = (lfe * 100.0).round() / 100.0;
    for (name, w) in [("BC", 0.5), ("LFE", lfe)] {
        if has(name) {
            let _ = write!(left, "+{w}*{name}");
            let _ = write!(right, "+{w}*{name}");
        }
    }
    Some(format!("stereo|FL<{left}|FR<{right}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn keys_round_trip() {
        for p in AudioPreset::BUILT_IN {
            assert_eq!(AudioPreset::from_key(p.key()), Some(p));
        }
        assert_eq!(AudioPreset::from_key("loud"), None);
    }

    #[test]
    fn off_clears_chain() {
        assert_eq!(AudioPreset::Off.mpv_af("stereo"), "");
    }

    #[test]
    fn every_processing_chain_ends_in_limiter() {
        for p in AudioPreset::BUILT_IN.iter().skip(1) {
            for layout in ["stereo", "5.1(side)", "7.1"] {
                assert!(p.filter_graph(layout).unwrap().ends_with(LIMITER), "{p:?} {layout}");
            }
        }
    }

    #[test]
    fn dialog_boost_downmixes_only_with_center() {
        let surround = AudioPreset::DialogBoost.filter_graph("5.1(side)").unwrap();
        assert!(surround.starts_with("pan=stereo|FL<1.6*FC+1*FL+0.6*SL+0.3*LFE|"));
        let stereo = AudioPreset::DialogBoost.filter_graph("stereo").unwrap();
        assert!(!stereo.contains("pan="));
    }

    #[test]
    fn explicit_layouts_parse() {
        assert_eq!(speakers("fl-fr-fc-lfe-bl-br"), ["FL", "FR", "FC", "LFE", "BL", "BR"]);
        assert!(dialog_downmix("fl-fr-fc-lfe-bl-br").unwrap().contains("0.6*BL"));
        assert!(dialog_downmix("quad").is_none());
    }

    #[test]
    fn custom_params_are_clamped() {
        let wild = CompressorParams { threshold_db: -90.0, ratio: 50.0, attack_ms: 0.0, release_ms: 1e6, makeup_db: 99.0 };
        assert_eq!(
            wild.clamped(),
            CompressorParams { threshold_db: -60.0, ratio: 20.0, attack_ms: 0.01, release_ms: 9000.0, makeup_db: 36.0 }
        );
    }

    #[test]
    fn metered_chain_has_meters_gain_and_limiter() {
        let off = AudioPreset::Off.metered_af("stereo", 0.0, 0.0);
        assert_eq!(off.matches("ebur128").count(), 2);
        assert!(!off.contains("volume="));
        // Original never raises (that would need a limiter), only lowers.
        let raised = AudioPreset::Off.metered_af("stereo", 3.5, 0.0);
        assert!(!raised.contains("volume=") && !raised.contains("alimiter"), "{raised}");
        let lowered = AudioPreset::Off.metered_af("stereo", -3.5, 0.0);
        assert!(lowered.contains("volume=-3.5dB]") && !lowered.contains("alimiter"), "{lowered}");
        // Matched presets: full gain in, then the match gain and the limiter in their own stage.
        let night = AudioPreset::Night.metered_af("5.1", 3.5, -6.0);
        assert!(night.contains("[volume=3.5dB,acompressor"), "{night}");
        assert!(night.contains("makeup=10dB],@luminance-match:lavfi=[volume=-6.0dB,alimiter"), "{night}");
        assert_eq!(night.matches("alimiter").count(), 1);
        let mut own = CustomSound::default();
        own.set_id("keep-loudness", 0.0);
        let custom = AudioPreset::Custom(own).metered_af("stereo", 3.5, 0.0);
        assert!(!custom.contains("luminance-match") && !custom.contains("volume=3.5"), "{custom}");
        assert!(custom.contains("acompressor@comp=") && custom.ends_with("alimiter=limit=-1dB:level=0:attack=5:release=50],@luminance-out:lavfi=[ebur128=metadata=1:framelog=quiet]"), "{custom}");
        own.set_id("keep-loudness", 1.0);
        own.set_id("ceiling-db", -3.0);
        let kept = AudioPreset::Custom(own).metered_af("stereo", 3.5, 0.0);
        assert!(kept.contains("volume=3.5dB,acompressor") && kept.contains("dB,alimiter=limit=-3dB"), "{kept}");
    }

    #[test]
    fn initial_match_keeps_the_original_level() {
        // A quiet show: the presets' makeup would raise it, so the match takes it back down.
        for p in [AudioPreset::Normalize, AudioPreset::Night, AudioPreset::DialogBoost] {
            let m = p.initial_match(-27.0, 0.0);
            assert!(m < -4.0, "{p:?} {m}");
            assert!((p.expected_out(-27.0) + m - -27.0).abs() < 0.01);
        }
        // Levelling a loud show down applies to presets too.
        let m = AudioPreset::Night.initial_match(-14.0, -6.0);
        assert!((AudioPreset::Night.expected_out(-20.0) + m - -20.0).abs() < 0.01);
        assert_eq!(AudioPreset::Off.initial_match(-27.0, 0.0), 0.0);
    }

    #[test]
    fn loudness_maths() {
        assert_eq!(integrated_loudness(&[-20.0; 5]), None);
        let steady = [-23.0f32; 40];
        assert!((integrated_loudness(&steady).unwrap() + 23.0).abs() < 0.01);
        // Silence and very quiet stretches don't drag the mean down.
        let mut mixed = vec![-23.0f32; 40];
        mixed.extend([-80.0; 20]);
        mixed.extend([-45.0; 20]);
        assert!((integrated_loudness(&mixed).unwrap() + 23.0).abs() < 0.01);
        let spread: Vec<f32> = (0..100).map(|i| -30.0 + i as f32 * 0.1).collect();
        let lra = loudness_range(&spread).unwrap();
        assert!((lra - 8.5).abs() < 0.2, "{lra}");
        assert_eq!(level_gain(-26.0), 6.0);
        assert_eq!(level_gain(-50.0), LEVEL_MAX_DB);
        assert_eq!(level_gain(-16.3), -3.5);
    }

    /// Runs each graph through ffmpeg on generated silence, writing to the null muxer:
    /// proves ffmpeg accepts the filter syntax for each layout. No audio device is used.
    #[test]
    fn ffmpeg_accepts_every_graph() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("ffmpeg not installed; skipping");
            return;
        }
        let mut presets = AudioPreset::BUILT_IN.to_vec();
        presets.push(AudioPreset::Custom(CustomSound::default()));
        for layout in ["mono", "stereo", "5.1", "5.1(side)", "7.1"] {
            for p in &presets {
                let Some(graph) = p.filter_graph(layout) else { continue };
                let out = Command::new("ffmpeg")
                    .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-f", "lavfi", "-i"])
                    .arg(format!("anullsrc=channel_layout={layout}:sample_rate=48000"))
                    .args(["-t", "0.5", "-af", &graph, "-f", "null", "-"])
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{p:?} on {layout} rejected: {graph}\n{}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
        // The meter and gain stages too, as one plain lavfi graph.
        let graph = format!("{METER},volume=3.0dB,{LIMITER},{METER}");
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", "anullsrc=channel_layout=5.1"])
            .args(["-t", "0.5", "-af", &graph, "-f", "null", "-"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
}
