//! Speaker test: pink noise on one speaker at a time, from a separate audio-only mpv, so the
//! video player's state is never touched.

use libmpv2::{Error as MpvError, Mpv};

/// One speaker of a layout: ffmpeg channel name and a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Speaker {
    pub channel: &'static str,
    pub label: &'static str,
}

const fn sp(channel: &'static str, label: &'static str) -> Speaker {
    Speaker { channel, label }
}

/// Speakers of a layout ("stereo", "5.1", "7.1"), in the order a receiver's test goes round
/// the room.
pub fn speakers(layout: &str) -> Vec<Speaker> {
    match layout {
        "stereo" => vec![sp("FL", "Front left"), sp("FR", "Front right")],
        "7.1" => vec![
            sp("FL", "Front left"),
            sp("FC", "Centre"),
            sp("FR", "Front right"),
            sp("SR", "Side right"),
            sp("BR", "Rear right"),
            sp("BL", "Rear left"),
            sp("SL", "Side left"),
            sp("LFE", "Subwoofer"),
        ],
        _ => vec![
            sp("FL", "Front left"),
            sp("FC", "Centre"),
            sp("FR", "Front right"),
            sp("BR", "Surround right"),
            sp("BL", "Surround left"),
            sp("LFE", "Subwoofer"),
        ],
    }
}

/// The lavfi source for a burst of pink noise on one channel of `layout`.
pub fn tone_url(layout: &str, channel: &str) -> String {
    let lfe = channel == "LFE";
    // Low-passed (and louder) noise for the subwoofer; full-range for the rest.
    let shape = if lfe { ",lowpass=f=120,volume=2.5" } else { "" };
    format!(
        "av://lavfi:anoisesrc=color=pink:amplitude=0.25:duration=1.8:sample_rate=48000{shape},\
         afade=t=in:d=0.05,afade=t=out:st=1.65:d=0.15,pan={layout}|{channel}=c0"
    )
}

pub struct SpeakerTest {
    mpv: Mpv,
    layout: String,
    /// Speakers queued, in play order.
    queue: Vec<Speaker>,
}

impl SpeakerTest {
    /// An audio-only mpv on `device` ("auto" for the default) set to `layout` speakers.
    pub fn new(device: &str, layout: &str) -> Result<Self, MpvError> {
        let mpv = Mpv::with_initializer(|init| {
            init.set_property("vo", "null")?;
            init.set_property("video", "no")?;
            init.set_property("idle", "yes")?;
            init.set_property("terminal", false)?;
            init.set_property("input-default-bindings", false)?;
            init.set_property("audio-display", "no")?;
            if std::env::var_os("LUMINANCE_SILENT").is_some() {
                init.set_property("ao", "null")?;
            }
            Ok(())
        })?;
        mpv.set_property("audio-device", if device.is_empty() { "auto" } else { device })?;
        // Ask the output for exactly this layout, so nothing is downmixed.
        mpv.set_property("audio-channels", layout)?;
        Ok(Self { mpv, layout: layout.into(), queue: Vec::new() })
    }

    pub fn layout(&self) -> &str {
        &self.layout
    }

    /// Plays one speaker, or every speaker in turn when `only` is None.
    pub fn play(&mut self, only: Option<&str>) -> Result<(), MpvError> {
        self.queue = speakers(&self.layout).into_iter().filter(|s| only.is_none_or(|c| c == s.channel)).collect();
        self.mpv.command("playlist-clear", &[])?;
        for (i, s) in self.queue.iter().enumerate() {
            let url = tone_url(&self.layout, s.channel);
            self.mpv.command("loadfile", &[&url, if i == 0 { "replace" } else { "append" }])?;
        }
        Ok(())
    }

    /// The speaker playing now, if any.
    pub fn playing(&self) -> Option<Speaker> {
        if self.mpv.get_property::<bool>("idle-active").unwrap_or(true) {
            return None;
        }
        let pos = self.mpv.get_property::<i64>("playlist-pos").unwrap_or(-1);
        usize::try_from(pos).ok().and_then(|p| self.queue.get(p).copied())
    }

    /// Channel layout the output actually opened ("5.1", "stereo"), once playing.
    pub fn output_layout(&self) -> Option<String> {
        self.mpv.get_property::<String>("audio-out-params/channels").ok()
    }

    pub fn stop(&mut self) {
        let _ = self.mpv.command("stop", &[]);
        self.queue.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_list_their_speakers() {
        assert_eq!(speakers("stereo").len(), 2);
        assert_eq!(speakers("5.1").len(), 6);
        assert_eq!(speakers("7.1").len(), 8);
        assert!(tone_url("5.1", "LFE").contains("lowpass"));
        assert!(tone_url("7.1", "SL").ends_with("pan=7.1|SL=c0"));
    }

    /// Plays a tone through mpv's null output and checks it opened with the asked layout.
    #[test]
    fn tone_plays_with_the_layout() {
        // SAFETY of env: tests in this crate don't read LUMINANCE_SILENT concurrently.
        unsafe { std::env::set_var("LUMINANCE_SILENT", "1") };
        let mut t = SpeakerTest::new("auto", "5.1").expect("mpv");
        t.play(Some("BL")).unwrap();
        let mut seen = None;
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            if let Some(s) = t.playing() {
                seen = Some(s);
                if t.output_layout().is_some() {
                    break;
                }
            }
        }
        assert_eq!(seen.map(|s| s.channel), Some("BL"));
        assert_eq!(t.output_layout().as_deref(), Some("5.1"));
        t.stop();
    }
}
