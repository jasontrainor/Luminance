//! What the connected audio output can play: PCM channels and rates, and which encoded formats
//! it accepts for passthrough.
//!
//! Linux reads the ELD the TV or receiver sends over HDMI (`/proc/asound/card*/eld#*`).
//! Android asks the AudioManager for its output devices and which encodings each can take
//! directly (see `android::audio_outputs`).

/// One audio output and what it reports it can play.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OutputCaps {
    /// "SONY TV", "TV speakers", "Soundbar".
    pub name: String,
    /// "HDMI", "HDMI ARC", "Built-in", "Bluetooth", "USB", "Optical".
    pub connection: String,
    /// Most PCM channels (0 = not reported).
    pub pcm_channels: u32,
    /// Highest PCM sample rate in Hz (0 = not reported).
    pub pcm_max_rate: u32,
    /// Passthrough formats it accepts, as mpv `audio-spdif` names (ac3, eac3, truehd, dts, dts-hd).
    pub codecs: Vec<&'static str>,
}

impl OutputCaps {
    pub fn supports(&self, codec: &str) -> bool {
        self.codecs.contains(&codec)
    }

    /// "SONY TV (HDMI)".
    pub fn title(&self) -> String {
        match (self.name.is_empty(), self.connection.is_empty()) {
            (false, false) => format!("{} ({})", self.name, self.connection),
            (false, true) => self.name.clone(),
            (true, false) => self.connection.clone(),
            (true, true) => "Audio output".into(),
        }
    }

    /// "Up to 6-channel PCM at 192 kHz · Dolby Digital · DTS · Dolby Digital Plus".
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.pcm_channels > 0 {
            let ch = match self.pcm_channels {
                1 => "Mono".to_string(),
                2 => "Stereo".to_string(),
                6 => "5.1".to_string(),
                8 => "7.1".to_string(),
                n => format!("{n}-channel"),
            };
            if self.pcm_max_rate > 0 {
                parts.push(format!("{ch} PCM up to {} kHz", self.pcm_max_rate / 1000));
            } else {
                parts.push(format!("{ch} PCM"));
            }
        }
        parts.extend(self.codecs.iter().map(|c| codec_label(c).to_string()));
        if parts.is_empty() { "Nothing reported".into() } else { parts.join(" · ") }
    }
}

/// Display name of a passthrough format.
pub fn codec_label(codec: &str) -> &str {
    match codec {
        "ac3" => "Dolby Digital",
        "eac3" => "Dolby Digital Plus",
        "truehd" => "Dolby TrueHD",
        "dts" => "DTS",
        "dts-hd" => "DTS-HD",
        other => other,
    }
}

/// The outputs that report their abilities now. Blocking (reads files or asks Android);
/// cheap enough for opening a settings page.
pub fn detect() -> Vec<OutputCaps> {
    #[cfg(target_os = "android")]
    {
        crate::android::audio_outputs()
    }
    #[cfg(not(target_os = "android"))]
    {
        let mut out = Vec::new();
        let Ok(cards) = std::fs::read_dir("/proc/asound") else { return out };
        for card in cards.flatten() {
            let Ok(files) = std::fs::read_dir(card.path()) else { continue };
            for f in files.flatten() {
                if f.file_name().to_string_lossy().starts_with("eld#")
                    && let Ok(text) = std::fs::read_to_string(f.path())
                    && let Some(caps) = parse_eld(&text)
                    // A card can report the same display on more than one pin.
                    && !out.contains(&caps)
                {
                    out.push(caps);
                }
            }
        }
        out
    }
}

/// Parses an ALSA ELD file; None unless a display or receiver is connected and reported.
#[cfg_attr(target_os = "android", allow(dead_code))]
pub fn parse_eld(text: &str) -> Option<OutputCaps> {
    let field = |key: &str| {
        text.lines().find_map(|l| {
            let mut it = l.splitn(2, char::is_whitespace);
            (it.next()? == key).then(|| it.next().unwrap_or("").trim().to_string())
        })
    };
    if field("monitor_present")? != "1" || field("eld_valid")? != "1" {
        return None;
    }
    let mut caps = OutputCaps {
        name: field("monitor_name").unwrap_or_default().split("  ").next().unwrap_or("").trim().to_string(),
        connection: field("connection_type").unwrap_or_else(|| "HDMI".into()),
        ..Default::default()
    };
    let count: usize = field("sad_count").and_then(|n| n.parse().ok()).unwrap_or(0);
    for i in 0..count {
        let Some(coding) = field(&format!("sad{i}_coding_type")) else { continue };
        let channels: u32 = field(&format!("sad{i}_channels")).and_then(|c| c.parse().ok()).unwrap_or(0);
        // "[0x1] LPCM": the code in brackets.
        let code = coding.trim_start_matches('[').split(']').next().unwrap_or("");
        let codec = match code {
            "0x1" => {
                caps.pcm_channels = caps.pcm_channels.max(channels);
                let rates = field(&format!("sad{i}_rates")).unwrap_or_default();
                let max = rates.split_whitespace().filter_map(|r| r.parse::<u32>().ok()).max().unwrap_or(0);
                caps.pcm_max_rate = caps.pcm_max_rate.max(max);
                continue;
            }
            "0x2" => "ac3",
            "0x7" => "dts",
            "0xa" => "eac3",
            "0xb" => "dts-hd",
            "0xc" => "truehd",
            _ => continue,
        };
        if !caps.codecs.contains(&codec) {
            caps.codecs.push(codec);
        }
    }
    Some(caps)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SONY: &str = "monitor_present\t\t1\neld_valid\t\t1\nmonitor_name\t\tSONY TV  *00\nconnection_type\t\tHDMI\n\
sad_count\t\t5\nsad0_coding_type\t[0x1] LPCM\nsad0_channels\t\t6\nsad0_rates\t\t[0x1ee0] 32000 44100 48000 88200 96000 176400 192000\n\
sad1_coding_type\t[0x2] AC-3\nsad1_channels\t\t6\nsad2_coding_type\t[0x7] DTS\nsad2_channels\t\t6\n\
sad3_coding_type\t[0xa] E-AC-3/DD+ (Dolby Digital Plus)\nsad3_channels\t\t8\nsad4_coding_type\t[0xc] MLP (Dolby TrueHD)\nsad4_channels\t\t8\n";

    #[test]
    fn reads_a_tv_eld() {
        let c = parse_eld(SONY).unwrap();
        assert_eq!(c.name, "SONY TV");
        assert_eq!(c.title(), "SONY TV (HDMI)");
        assert_eq!((c.pcm_channels, c.pcm_max_rate), (6, 192000));
        assert_eq!(c.codecs, vec!["ac3", "dts", "eac3", "truehd"]);
        assert!(c.supports("eac3") && !c.supports("dts-hd"));
        assert_eq!(c.summary(), "5.1 PCM up to 192 kHz · Dolby Digital · DTS · Dolby Digital Plus · Dolby TrueHD");
    }

    #[test]
    fn nothing_connected_is_none() {
        assert!(parse_eld("monitor_present\t\t0\neld_valid\t\t0\n").is_none());
    }
}
