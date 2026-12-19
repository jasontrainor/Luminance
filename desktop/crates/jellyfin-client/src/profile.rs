//! Device profile sent with `PlaybackInfo`: mpv plays nearly everything, so direct play is
//! allowed for every common container with any codec; transcoding (HLS h264/hevc) is only a fallback.

use serde_json::{Value, json};

const VIDEO_CONTAINERS: &str =
    "mkv,webm,mp4,m4v,mov,avi,ts,mts,m2ts,mpegts,mpeg,mpg,vob,wmv,asf,flv,3gp,3g2,ogv,ogg,divx,xvid,dvr-ms,wtv,mxf,rm,rmvb,iso";
const AUDIO_CONTAINERS: &str = "mp3,flac,aac,m4a,m4b,mka,ogg,oga,opus,wav,wma,alac,ape,wv,dsf,dff,aiff,aif,ac3,eac3,dts,mpc,webma";

/// Formats mpv can load as a separate file.
const EXTERNAL_SUBS: [&str; 7] = ["srt", "ass", "ssa", "vtt", "sub", "smi", "sup"];
/// Formats mpv can read from inside the container.
const EMBEDDED_SUBS: [&str; 12] =
    ["srt", "subrip", "ass", "ssa", "vtt", "webvtt", "pgs", "pgssub", "dvdsub", "dvbsub", "mov_text", "sub"];

/// The `DeviceProfile` JSON object.
pub(crate) fn device_profile() -> Value {
    let mut subs: Vec<Value> = EMBEDDED_SUBS.iter().map(|f| json!({ "Format": f, "Method": "Embed" })).collect();
    subs.extend(EXTERNAL_SUBS.iter().map(|f| json!({ "Format": f, "Method": "External" })));
    json!({
        "Name": "Luminance (mpv)",
        "MaxStreamingBitrate": 1_000_000_000i64,
        "MaxStaticBitrate": 1_000_000_000i64,
        "MusicStreamingTranscodingBitrate": 320_000,
        "DirectPlayProfiles": [
            { "Container": VIDEO_CONTAINERS, "Type": "Video" },
            { "Container": AUDIO_CONTAINERS, "Type": "Audio" }
        ],
        "TranscodingProfiles": [
            {
                "Container": "ts", "Type": "Video", "Protocol": "hls", "Context": "Streaming",
                "VideoCodec": "hevc,h264", "AudioCodec": "aac,ac3,eac3,mp3,opus,flac",
                "MaxAudioChannels": "8", "MinSegments": 1, "BreakOnNonKeyFrames": true,
                "CopyTimestamps": false, "EnableSubtitlesInManifest": false
            },
            {
                "Container": "flac", "Type": "Audio", "Protocol": "http", "Context": "Streaming",
                "AudioCodec": "flac", "MaxAudioChannels": "8"
            }
        ],
        "ContainerProfiles": [],
        "CodecProfiles": [],
        "SubtitleProfiles": subs
    })
}
