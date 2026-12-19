//! Theme music on show and film pages: a quiet, audio-only mpv of its own.

use libmpv2::{Error as MpvError, Mpv};

pub struct ThemePlayer {
    mpv: Mpv,
}

impl ThemePlayer {
    pub fn new(device: &str) -> Result<Self, MpvError> {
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
        // Fade in so it doesn't start abruptly.
        mpv.set_property("af", "afade=t=in:d=2")?;
        Ok(Self { mpv })
    }

    /// Plays `url` once at `volume` percent.
    pub fn play(&self, url: &str, volume: f64) -> Result<(), MpvError> {
        self.mpv.set_property("volume", volume)?;
        self.mpv.command("loadfile", &[url, "replace"])
    }

    pub fn stop(&self) {
        let _ = self.mpv.command("stop", &[]);
    }
}
