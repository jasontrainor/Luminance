//! Thin wrapper over libmpv for embedding: mpv renders into the host's OpenGL context
//! (`vo=libmpv`), and the host owns the window.

use crate::audio::AudioPreset;
use libmpv2::Mpv;
use std::cell::{Cell, RefCell};

pub use libmpv2::Error as MpvError;
pub use libmpv2::render;

/// A snapshot of what the UI shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlaybackState {
    pub loaded: bool,
    pub paused: bool,
    pub position: f64,
    pub duration: f64,
    pub title: String,
}

pub struct Player {
    mpv: &'static Mpv,
    preset: Cell<AudioPreset>,
    /// Layout the current `af` chain was built for, so a track change can rebuild it.
    applied_layout: RefCell<String>,
}

impl Player {
    /// Creates the mpv instance. It lives for the rest of the process: render contexts borrow
    /// it for `'static`, and one instance is reused for every file.
    pub fn new() -> Result<Self, MpvError> {
        let mpv = Mpv::with_initializer(|init| {
            init.set_property("vo", "libmpv")?;
            init.set_property("hwdec", "auto-safe")?;
            init.set_property("keep-open", "yes")?;
            init.set_property("idle", "yes")?;
            init.set_property("osc", false)?;
            init.set_property("input-default-bindings", false)?;
            init.set_property("input-vo-keyboard", false)?;
            init.set_property("terminal", false)?;
            // Debug aid: JF_FE_MPV_LOG=/path/to/mpv.log writes mpv's verbose log.
            if let Ok(path) = std::env::var("JF_FE_MPV_LOG") {
                init.set_property("log-file", path.as_str())?;
                init.set_property("msg-level", "all=v")?;
            }
            Ok(())
        })?;
        Ok(Self {
            mpv: Box::leak(Box::new(mpv)),
            preset: Cell::new(AudioPreset::Off),
            applied_layout: RefCell::new(String::new()),
        })
    }

    pub fn mpv(&self) -> &'static Mpv {
        self.mpv
    }

    pub fn load(&self, url: &str) -> Result<(), MpvError> {
        self.mpv.command("loadfile", &[url, "replace"])
    }

    pub fn toggle_pause(&self) -> Result<(), MpvError> {
        self.mpv.command("cycle", &["pause"])
    }

    pub fn seek_relative(&self, seconds: f64) -> Result<(), MpvError> {
        self.mpv.command("seek", &[&seconds.to_string(), "relative"])
    }

    pub fn seek_absolute(&self, seconds: f64) -> Result<(), MpvError> {
        self.mpv.command("seek", &[&seconds.to_string(), "absolute"])
    }

    pub fn stop(&self) -> Result<(), MpvError> {
        self.mpv.command("stop", &[])
    }

    pub fn audio_preset(&self) -> AudioPreset {
        self.preset.get()
    }

    /// Switches the audio chain immediately, even mid-playback.
    pub fn set_audio_preset(&self, preset: AudioPreset) -> Result<(), MpvError> {
        self.preset.set(preset);
        self.apply_audio_chain(&self.channel_layout())
    }

    /// Call periodically (or on audio track change): rebuilds the chain when the track's
    /// channel layout differs from the one it was built for.
    pub fn refresh_audio_chain(&self) -> Result<(), MpvError> {
        let layout = self.channel_layout();
        if *self.applied_layout.borrow() != layout {
            self.apply_audio_chain(&layout)?;
        }
        Ok(())
    }

    /// The af chain in effect, as mpv reports it.
    pub fn active_audio_filters(&self) -> String {
        self.mpv.get_property::<String>("af").unwrap_or_default()
    }

    fn channel_layout(&self) -> String {
        self.mpv
            .get_property::<String>("audio-params/channels")
            .unwrap_or_else(|_| "stereo".into())
    }

    fn apply_audio_chain(&self, layout: &str) -> Result<(), MpvError> {
        let af = self.preset.get().mpv_af(layout);
        self.mpv.set_property("af", af.as_str())?;
        *self.applied_layout.borrow_mut() = layout.to_string();
        Ok(())
    }

    /// Read any mpv property as a string, for diagnostics.
    pub fn property_string(&self, name: &str) -> String {
        self.mpv.get_property::<String>(name).unwrap_or_else(|e| format!("<{e}>"))
    }

    pub fn state(&self) -> PlaybackState {
        let m = self.mpv;
        let idle = m.get_property::<bool>("idle-active").unwrap_or(true);
        PlaybackState {
            loaded: !idle,
            paused: m.get_property::<bool>("pause").unwrap_or(false),
            position: m.get_property::<f64>("time-pos").unwrap_or(0.0),
            duration: m.get_property::<f64>("duration").unwrap_or(0.0),
            title: m.get_property::<String>("media-title").unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Creates an idle mpv (nothing loaded, nothing played) and checks it accepts each
    /// preset's `af` string.
    #[test]
    fn mpv_accepts_preset_chains() {
        let p = Player::new().expect("libmpv init");
        for preset in AudioPreset::BUILT_IN {
            p.set_audio_preset(preset).unwrap_or_else(|e| panic!("{preset:?}: {e}"));
            let active = p.active_audio_filters();
            assert_eq!(active.is_empty(), preset == AudioPreset::Off, "{preset:?}: {active}");
        }
        assert!(!p.state().loaded);
    }
}
