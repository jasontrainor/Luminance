//! Audio processing presets, expressed as ffmpeg lavfi filter graphs that mpv runs through its
//! `af` property. mpv can swap the chain while playing, so presets apply instantly.
//!
//! Every chain that alters dynamics ends in a limiter, so nothing ever clips.

use std::fmt::Write as _;

/// Final stage of every processing chain: a brick-wall limiter just under full scale.
/// `level=0` turns off alimiter's auto-level, which would otherwise raise quiet audio to the limit.
const LIMITER: &str = "alimiter=limit=-1dB:level=0:attack=5:release=50";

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
    Custom(CompressorParams),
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
    /// `None` means no filtering.
    pub fn filter_graph(&self, channel_layout: &str) -> Option<String> {
        match self {
            AudioPreset::Off => None,
            AudioPreset::Normalize => Some(format!("dynaudnorm=f=250:g=15:m=10:p=0.9,{LIMITER}")),
            AudioPreset::Night => {
                Some(format!("{},{LIMITER}", CompressorParams::NIGHT.to_filter()))
            }
            AudioPreset::Custom(p) => Some(format!("{},{LIMITER}", p.to_filter())),
            AudioPreset::DialogBoost => {
                let mut graph = String::new();
                if let Some(pan) = dialog_downmix(channel_layout) {
                    graph.push_str(&pan);
                    graph.push(',');
                }
                // Speech presence boost, one and a half octaves wide around 2 kHz.
                graph.push_str("equalizer=f=2000:t=o:w=1.5:g=4,");
                graph.push_str(&CompressorParams::DIALOG.to_filter());
                graph.push(',');
                graph.push_str(LIMITER);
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
    let mut left = String::from("1.6*FC");
    let mut right = String::from("1.6*FC");
    for (l, r, w) in pairs {
        if has(l) && has(r) {
            let _ = write!(left, "+{w}*{l}");
            let _ = write!(right, "+{w}*{r}");
        }
    }
    for (name, w) in [("BC", 0.5), ("LFE", 0.3)] {
        if has(name) {
            let _ = write!(left, "+{w}*{name}");
            let _ = write!(right, "+{w}*{name}");
        }
    }
    Some(format!("pan=stereo|FL<{left}|FR<{right}"))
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

    /// Runs each graph through ffmpeg on generated silence, writing to the null muxer:
    /// proves ffmpeg accepts the filter syntax for each layout. No audio device is used.
    #[test]
    fn ffmpeg_accepts_every_graph() {
        if Command::new("ffmpeg").arg("-version").output().is_err() {
            eprintln!("ffmpeg not installed; skipping");
            return;
        }
        let mut presets = AudioPreset::BUILT_IN.to_vec();
        presets.push(AudioPreset::Custom(CompressorParams::NIGHT));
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
    }
}
