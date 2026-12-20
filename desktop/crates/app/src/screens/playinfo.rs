//! Playback info: the technical side of what's playing (how it's delivered, video, audio,
//! subtitles, display, player health), from the server's playback info and mpv's live
//! properties. Shown in a corner over the video ("i", or More → Playback info) and on the
//! phone's Now Playing screen, which asks for it with `playback_info`.

use crate::app::App;
use crate::InfoRowVm;
use crate::PlayerState;
use jellyfin_client::{MediaStream, PlayMethod};
use player::TrackKind;
use slint::ComponentHandle;
use std::time::{Duration, Instant};

/// How often the overlay refreshes while it shows.
const REFRESH: Duration = Duration::from_secs(1);

/// A titled group of (label, value) rows.
#[derive(Clone, Debug, PartialEq)]
pub struct InfoSection {
    pub title: String,
    pub rows: Vec<(String, String)>,
}

impl InfoSection {
    fn new(title: &str) -> Self {
        InfoSection { title: title.into(), rows: Vec::new() }
    }

    /// Adds a row unless the value is empty.
    fn row(&mut self, label: &str, value: impl Into<String>) {
        let v: String = value.into();
        if !v.trim().is_empty() {
            self.rows.push((label.into(), v));
        }
    }
}

/// "12.4 Mbit/s", "640 kbit/s".
pub fn bitrate(bits_per_second: f64) -> String {
    if bits_per_second <= 0.0 {
        String::new()
    } else if bits_per_second >= 1_000_000.0 {
        format!("{:.1} Mbit/s", bits_per_second / 1_000_000.0)
    } else {
        format!("{:.0} kbit/s", bits_per_second / 1000.0)
    }
}

/// "4.21 GB", "700 MB".
pub fn size(bytes: f64) -> String {
    if bytes <= 0.0 {
        String::new()
    } else if bytes >= 1e9 {
        format!("{:.2} GB", bytes / 1e9)
    } else {
        format!("{:.0} MB", bytes / 1e6)
    }
}

/// "VideoCodecNotSupported" → "Video codec not supported".
fn humanize(reason: &str) -> String {
    let mut out = String::new();
    for (i, c) in reason.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Why the server converts, from the `TranscodeReasons` of a transcoding URL.
pub fn transcode_reasons(url: &str) -> Vec<String> {
    let Some(at) = url.find("TranscodeReasons=") else { return Vec::new() };
    let raw = &url[at + "TranscodeReasons=".len()..];
    let raw = raw.split('&').next().unwrap_or("");
    raw.replace("%2C", ",").replace("%2c", ",").split(',').filter(|s| !s.is_empty()).map(humanize).collect()
}

/// "48 kHz", "44.1 kHz".
fn khz(hz: f64) -> String {
    format!("{:.1} kHz", hz / 1000.0).replace(".0 kHz", " kHz")
}

/// "6 ch" / "5.1" / "Stereo" from a channel count.
fn channels(n: i64) -> String {
    match n {
        0 => String::new(),
        1 => "Mono".into(),
        2 => "Stereo".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        n => format!("{n} ch"),
    }
}

/// A codec name as people know it.
fn codec_name(codec: &str) -> String {
    match codec.to_ascii_lowercase().as_str() {
        "" => String::new(),
        "h264" | "avc" => "H.264 (AVC)".into(),
        "hevc" | "h265" => "H.265 (HEVC)".into(),
        "av1" => "AV1".into(),
        "vp9" => "VP9".into(),
        "mpeg2video" => "MPEG-2".into(),
        "vc1" => "VC-1".into(),
        "ac3" => "Dolby Digital (AC-3)".into(),
        "eac3" => "Dolby Digital Plus (E-AC-3)".into(),
        "truehd" => "Dolby TrueHD".into(),
        "dts" => "DTS".into(),
        "aac" => "AAC".into(),
        "opus" => "Opus".into(),
        "flac" => "FLAC".into(),
        "mp3" => "MP3".into(),
        "subrip" | "srt" => "SubRip (SRT)".into(),
        "ass" | "ssa" => "ASS".into(),
        "hdmv_pgs_subtitle" | "pgssub" => "PGS (picture)".into(),
        "dvd_subtitle" | "dvdsub" => "VobSub (picture)".into(),
        "webvtt" => "WebVTT".into(),
        "mov_text" => "MP4 text".into(),
        other => other.to_uppercase(),
    }
}

impl App {
    /// Everything the info panel shows, section by section. Empty when nothing plays.
    pub fn playback_info_sections(&self) -> Vec<InfoSection> {
        let Some(pb) = self.playback.as_ref() else { return Vec::new() };
        let p = &self.player;
        let get = |name: &str| p.get(name).unwrap_or_default();
        let num = |name: &str| p.get_f64(name);
        let info = pb.info.as_ref();
        let source = info.map(|i| &i.media_source);
        let streams: &[MediaStream] = source.map(|s| s.media_streams.as_slice()).unwrap_or(&[]);
        let src_video = streams.iter().find(|s| s.is_video());
        let tracks = p.tracks();
        let audio = tracks.iter().find(|t| t.kind == TrackKind::Audio && t.selected);
        let sub = tracks.iter().find(|t| t.kind == TrackKind::Subtitle && t.selected);
        // The server's view of the playing audio track: mpv numbers embedded tracks in order.
        let src_audio = audio.and_then(|a| {
            if a.external {
                return None;
            }
            let nth = tracks.iter().filter(|t| t.kind == TrackKind::Audio && !t.external).position(|t| t.id == a.id)?;
            streams.iter().filter(|s| s.is_audio() && !s.is_external).nth(nth)
        });
        let mut out = Vec::new();

        // ---------------------------------------------------------------- delivery
        let mut d = InfoSection::new("Playback");
        let method = info.map(|i| i.play_method);
        d.row(
            "Method",
            match method {
                Some(PlayMethod::DirectPlay) if pb.media.kind == "Web" => "Online video (yt-dlp)",
                Some(PlayMethod::DirectPlay) => "Direct play: the original file",
                Some(PlayMethod::DirectStream) => "Direct stream: the server repackages it",
                Some(PlayMethod::Transcode) => "Transcode: the server converts it",
                None => "Starting…",
            },
        );
        if let Some(i) = info.filter(|i| i.play_method == PlayMethod::Transcode) {
            let reasons = transcode_reasons(&i.url);
            d.row("Why", reasons.join(", "));
        }
        let cap = self.settings.playback.max_bitrate_mbps;
        d.row("Quality limit", if cap == 0 { "None (original)".to_string() } else { format!("{cap} Mbit/s") });
        if let Some(s) = source {
            let file = s.path.as_deref().and_then(|p| p.rsplit(['/', '\\']).next()).unwrap_or_default();
            d.row("File", file);
            d.row("Container", s.container.clone().unwrap_or_default().to_uppercase());
            d.row("Size", size(s.size.unwrap_or(0) as f64));
            d.row("Overall bitrate", bitrate(s.bitrate.unwrap_or(0) as f64));
        }
        let received = get("file-format");
        if method == Some(PlayMethod::Transcode) || method == Some(PlayMethod::DirectStream) {
            d.row("Received as", received.to_uppercase());
        }
        if let Some(ahead) = num("demuxer-cache-duration") {
            d.row("Buffered ahead", format!("{ahead:.1} s"));
        }
        if let Some(speed) = num("cache-speed").filter(|s| *s > 0.0) {
            d.row("Network", bitrate(speed * 8.0));
        }
        out.push(d);

        // ---------------------------------------------------------------- video
        if num("video-params/w").is_some() || src_video.is_some() {
            let mut v = InfoSection::new("Video");
            if let Some(sv) = src_video {
                let mut codec = codec_name(sv.codec.as_deref().unwrap_or(""));
                if let Some(prof) = sv.profile.as_deref().filter(|p| !p.is_empty()) {
                    codec = format!("{codec} · {prof}");
                }
                v.row("Source codec", codec);
                if let (Some(w), Some(h)) = (sv.width, sv.height) {
                    v.row("Source size", format!("{w}×{h}"));
                }
                v.row("Source bitrate", bitrate(sv.bit_rate.unwrap_or(0) as f64));
                v.row("Dynamic range", sv.video_range_type.clone().unwrap_or_default());
                if let Some(b) = sv.bit_depth {
                    v.row("Bit depth", format!("{b}-bit"));
                }
            }
            let playing_codec = codec_name(&get("video-format"));
            if method == Some(PlayMethod::Transcode) || src_video.is_none() {
                v.row("Playing as", playing_codec);
            }
            if let (Some(w), Some(h)) = (num("video-params/w"), num("video-params/h")) {
                v.row("Decoded size", format!("{w:.0}×{h:.0}"));
            }
            if let (Some(w), Some(h)) = (num("osd-width"), num("osd-height")) {
                v.row("Shown at", format!("{w:.0}×{h:.0}"));
            }
            let fps = num("container-fps").map(|f| format!("{f:.3} fps")).unwrap_or_default();
            let est = num("estimated-vf-fps").map(|f| format!(" (measured {f:.2})")).unwrap_or_default();
            v.row("Frame rate", format!("{fps}{est}"));
            let pix = get("video-params/pixelformat");
            let hw_pix = get("video-params/hw-pixelformat");
            v.row("Pixel format", if hw_pix.is_empty() { pix } else { format!("{hw_pix} ({pix})") });
            let colour = [get("video-params/colormatrix"), get("video-params/primaries"), get("video-params/gamma")]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            v.row("Colour", colour);
            if let Some(peak) = num("video-params/sig-peak").filter(|p| *p > 1.0) {
                v.row("HDR peak", format!("{:.0} nits", peak * 203.0));
            }
            v.row("Bitrate now", bitrate(num("video-bitrate").unwrap_or(0.0)));
            let hw = get("hwdec-current");
            v.row(
                "Decoder",
                match hw.as_str() {
                    "" | "no" => "Software (CPU)".to_string(),
                    h => format!("Hardware ({h})"),
                },
            );
            out.push(v);
        }

        // ---------------------------------------------------------------- audio
        let mut a = InfoSection::new("Audio");
        match audio {
            Some(t) => {
                a.row("Track", t.label());
                let mut codec = codec_name(&t.codec);
                if let Some(prof) = src_audio.and_then(|s| s.profile.clone()).filter(|p| !p.is_empty()) {
                    codec = format!("{codec} · {prof}");
                }
                a.row("Codec", codec);
                let src_ch = channels(t.channels);
                a.row("Channels", if src_ch.is_empty() { get("audio-params/channels") } else { src_ch });
                if let Some(sr) = num("audio-params/samplerate") {
                    a.row("Sample rate", khz(sr));
                }
                let br = src_audio.and_then(|s| s.bit_rate).map(|b| b as f64).or(num("audio-bitrate")).unwrap_or(0.0);
                a.row("Bitrate", bitrate(br));
                let out_format = get("audio-out-params/format");
                if out_format.starts_with("spdif") {
                    a.row("Output", "Passthrough: the receiver decodes it");
                } else {
                    let out_ch = get("audio-out-params/channels");
                    let out_sr = num("audio-out-params/samplerate").map(|s| format!(" · {}", khz(s))).unwrap_or_default();
                    a.row("Output", format!("{out_ch}{out_sr}"));
                }
                let device = get("audio-device");
                let desc = self
                    .audio_devices
                    .iter()
                    .find(|d| d.name == device)
                    .map(|d| d.description.clone())
                    .unwrap_or_else(|| if device == "auto" { "System default".into() } else { device.clone() });
                a.row("Device", format!("{desc} ({})", get("current-ao")).replace(" ()", ""));
                let preset = self.player.audio_preset();
                let level = self.player.level_gain();
                let mut sound =
                    if preset == player::AudioPreset::Off { "Original (no preset)".to_string() } else { preset.label().to_string() };
                if level.abs() >= 0.1 {
                    sound.push_str(&format!(" · levelled {level:+.1} dB"));
                }
                a.row("Sound", sound);
                if let Some(delay) = num("audio-delay").filter(|d| d.abs() > 0.0005) {
                    a.row("Audio timing", format!("{:+.0} ms", delay * 1000.0));
                }
            }
            None => a.row("Track", "None"),
        }
        out.push(a);

        // ---------------------------------------------------------------- subtitles
        let mut s = InfoSection::new("Subtitles");
        match sub {
            Some(t) => {
                s.row("Track", t.label());
                s.row("Format", codec_name(&t.codec));
                s.row("Source", if t.external { "Separate file" } else { "In the video file" });
                if let Some(delay) = num("sub-delay").filter(|d| d.abs() > 0.0005) {
                    s.row("Timing", format!("{:+.0} ms", delay * 1000.0));
                }
            }
            None => s.row("Track", "Off"),
        }
        out.push(s);

        // ---------------------------------------------------------------- display and health
        let mut h = InfoSection::new("Display & smoothness");
        if let Some(hz) = num("display-fps") {
            h.row("Refresh rate", format!("{hz:.3} Hz"));
        }
        h.row("Video sync", get("video-sync"));
        let drops = num("frame-drop-count").unwrap_or(0.0);
        let dec_drops = num("decoder-frame-drop-count").unwrap_or(0.0);
        h.row("Dropped frames", format!("{drops:.0} by the output · {dec_drops:.0} by the decoder"));
        if let Some(late) = num("vo-delayed-frame-count") {
            h.row("Late frames", format!("{late:.0}"));
        }
        if let Some(mis) = num("mistimed-frame-count").filter(|m| *m > 0.0) {
            h.row("Mistimed frames", format!("{mis:.0}"));
        }
        if let Some(sync) = num("avsync") {
            h.row("A/V sync", format!("{:+.0} ms", sync * 1000.0));
        }
        if let Some(speed) = num("speed").filter(|s| (s - 1.0).abs() > 0.001) {
            h.row("Speed", format!("{speed}×"));
        }
        out.push(h);
        out
    }

    /// Answers the phone's `playback_info`.
    pub(crate) fn remote_playback_info(&self) -> remote_server::PlaybackInfoPage {
        let Some(pb) = self.playback.as_ref() else { return Default::default() };
        let title = if pb.media.is_episode() {
            format!("{} · {}", pb.media.series_name, pb.media.episode_label.clone().unwrap_or_else(|| pb.media.name.clone()))
        } else {
            pb.media.name.clone()
        };
        remote_server::PlaybackInfoPage {
            playing: true,
            title,
            sections: self
                .playback_info_sections()
                .into_iter()
                .map(|s| remote_server::InfoSection {
                    title: s.title,
                    rows: s.rows.into_iter().map(|(label, value)| remote_server::InfoRow { label, value }).collect(),
                })
                .collect(),
        }
    }

    /// The sections as the info panel's two columns of rows (headings between them):
    /// delivery and video on the left, the rest on the right.
    fn playback_info_rows(&self) -> (Vec<InfoRowVm>, Vec<InfoRowVm>) {
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for (i, sec) in self.playback_info_sections().into_iter().enumerate() {
            let col = if i < 2 { &mut left } else { &mut right };
            col.push(InfoRowVm { heading: true, label: sec.title.to_uppercase().into(), value: Default::default() });
            for (l, v) in sec.rows {
                col.push(InfoRowVm { heading: false, label: l.into(), value: v.into() });
            }
        }
        (left, right)
    }

    /// Shows or hides the info panel over the video ("i", More → Playback info).
    pub fn toggle_playback_info(&mut self) {
        self.info_overlay = !self.info_overlay;
        self.info_updated = None;
        self.playback_info_tick();
        self.osd(if self.info_overlay { "Playback info on".into() } else { "Playback info off".into() });
    }

    /// Refreshes the panel about once a second while it shows.
    pub(crate) fn playback_info_tick(&mut self) {
        let Some(ui) = self.ui() else { return };
        let p = ui.global::<PlayerState>();
        let show = self.info_overlay && self.playback.is_some();
        p.set_info_visible(show);
        if !show || self.info_updated.is_some_and(|t| t.elapsed() < REFRESH) {
            return;
        }
        self.info_updated = Some(Instant::now());
        let (left, right) = self.playback_info_rows();
        crate::app::sync_list(p.get_info_rows(), left, |m| p.set_info_rows(m));
        crate::app::sync_list(p.get_info_rows_right(), right, |m| p.set_info_rows_right(m));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_transcode_reasons() {
        let url = "http://s/videos/1/master.m3u8?a=1&TranscodeReasons=VideoCodecNotSupported%2CContainerBitrateExceedsLimit&b=2";
        assert_eq!(transcode_reasons(url), vec!["Video codec not supported", "Container bitrate exceeds limit"]);
        assert!(transcode_reasons("http://s/stream?static=true").is_empty());
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(bitrate(12_400_000.0), "12.4 Mbit/s");
        assert_eq!(bitrate(640_000.0), "640 kbit/s");
        assert_eq!(bitrate(0.0), "");
        assert_eq!(size(4_210_000_000.0), "4.21 GB");
        assert_eq!(size(700_000_000.0), "700 MB");
        assert_eq!(codec_name("hevc"), "H.265 (HEVC)");
        assert_eq!(codec_name("xyz"), "XYZ");
    }
}
