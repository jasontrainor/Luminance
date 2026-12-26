//! Lip sync per audio output: TV speakers, a soundbar and an AV receiver each have their own
//! delay, so the audio timing is saved for each output and set again whenever it's in use.
//!
//! With the output on "System default" the device is whatever PipeWire/PulseAudio's default
//! sink is, read with `pactl`, so switching outputs in the desktop's sound settings works too.

use crate::app::App;
use crate::screens::settings::{Id, Row};

/// The output the sound goes to: a stable key for saving, and a name to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioOutput {
    pub key: String,
    pub label: String,
    /// The device's active port when it has several (speakers or headphones on one sound
    /// card): (name, description). Sound profiles follow the port; lip sync the device.
    pub port: Option<(String, String)>,
}

impl AudioOutput {
    /// What a sound profile binds to: the device, and its port if it has several.
    pub fn profile_key(&self) -> String {
        match &self.port {
            Some((name, _)) => format!("{}#{name}", self.key),
            None => self.key.clone(),
        }
    }

    /// The device's name, and the port's when it has several.
    pub fn profile_label(&self) -> String {
        match &self.port {
            Some((_, desc)) => format!("{} · {desc}", self.label),
            None => self.label.clone(),
        }
    }
}

/// The active port of a PipeWire/PulseAudio sink, when it has more than one.
fn active_port(sink: &str) -> Option<(String, String)> {
    let out = std::process::Command::new("pactl").args(["--format=json", "list", "sinks"]).output().ok()?;
    let sinks: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let s = sinks.as_array()?.iter().find(|s| s["name"] == sink)?;
    let ports = s["ports"].as_array()?;
    if ports.len() < 2 {
        return None;
    }
    let active = s["active_port"].as_str()?;
    let desc = ports.iter().find(|p| p["name"] == active).and_then(|p| p["description"].as_str()).unwrap_or(active);
    Some((active.to_string(), desc.to_string()))
}

/// Lip sync choices: -500 to +500 ms, in 25 ms steps (the player's Audio timing steps the same).
pub const STEP_MS: i32 = 25;
const MAX_MS: i32 = 500;

/// "pipewire/alsa_output.pci-…" -> "alsa_output.pci-…": the same device under any backend.
pub fn device_key(mpv_name: &str) -> String {
    mpv_name.split_once('/').map(|(_, n)| n).unwrap_or(mpv_name).to_string()
}

fn default_sink() -> Option<String> {
    let out = std::process::Command::new("pactl").arg("get-default-sink").output().ok()?;
    let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Which device `setting` (mpv `audio-device`) means right now. Runs a process: call it off
/// the UI thread.
fn resolve(setting: &str, devices: &[player::AudioDevice]) -> AudioOutput {
    let key = if setting.is_empty() || setting == "auto" {
        default_sink().unwrap_or_else(|| "auto".into())
    } else {
        device_key(setting)
    };
    let label = devices
        .iter()
        .find(|d| d.name != "auto" && device_key(&d.name) == key)
        .map(|d| d.description.clone())
        .unwrap_or_else(|| if key == "auto" { "System default".into() } else { key.clone() });
    let port = if key == "auto" { None } else { active_port(&key) };
    AudioOutput { key, label, port }
}

/// "+40 ms (sound later)", "0 ms", "−60 ms (sound earlier)".
pub fn delay_text(ms: i32) -> String {
    match ms {
        0 => "0 ms (as it is)".into(),
        m if m > 0 => format!("+{m} ms (sound later)"),
        m => format!("−{} ms (sound earlier)", -m),
    }
}

impl App {
    /// Works out the output in use (in the background), then sets its saved delay.
    pub(crate) fn refresh_audio_output(&mut self) {
        let setting = self.settings.audio.device.clone();
        let devices = self.player.audio_devices();
        self.spawn(
            async move { tokio::task::spawn_blocking(move || resolve(&setting, &devices)).await.ok() },
            |app, out| {
                let Some(out) = out else { return };
                let changed = app.audio_output.as_ref() != Some(&out);
                app.audio_output = Some(out);
                app.apply_lip_sync();
                if changed {
                    app.apply_output_profile();
                }
                if changed && app.screen == crate::Screen::Settings {
                    app.refresh_settings();
                }
            },
        );
    }

    /// The saved delay for the output in use, in seconds.
    fn saved_delay(&self) -> f64 {
        self.audio_output.as_ref().and_then(|o| self.settings.audio.delays.get(&o.key)).copied().unwrap_or(0.0)
    }

    /// Sets mpv's audio delay to the output's saved value.
    pub(crate) fn apply_lip_sync(&self) {
        let _ = self.player.set("audio-delay", &format!("{:.3}", self.saved_delay()));
    }

    /// The player's Audio timing changed: save it for this output.
    pub(crate) fn save_lip_sync(&mut self, seconds: f64) {
        let Some(out) = self.audio_output.as_ref() else { return };
        let v = (seconds * 1000.0).round() / 1000.0;
        if v.abs() < 0.001 {
            self.settings.audio.delays.remove(&out.key);
        } else {
            self.settings.audio.delays.insert(out.key.clone(), v);
        }
        self.save_settings();
    }

    /// Who the player's Audio timing is saved for.
    pub(crate) fn lip_sync_owner(&self) -> String {
        self.audio_output.as_ref().map(|o| format!("Saved for {}", o.label)).unwrap_or_else(|| "Move the sound earlier or later".into())
    }

    pub(crate) fn lip_sync_row(&self) -> Row {
        let ms = (self.saved_delay() * 1000.0).round() as i32;
        let mut opts: Vec<(String, String)> =
            (-MAX_MS..=MAX_MS).step_by(STEP_MS as usize).map(|m| (m.to_string(), delay_text(m))).collect();
        // A value set in the player between the steps still shows.
        if !opts.iter().any(|(k, _)| *k == ms.to_string()) {
            opts.push((ms.to_string(), delay_text(ms)));
            opts.sort_by_key(|(k, _)| k.parse::<i32>().unwrap_or(0));
        }
        let who = self.audio_output.as_ref().map(|o| o.label.clone()).unwrap_or_else(|| "this output".into());
        Row::choice_owned(
            Id::Key("lip-sync"),
            "Lip sync",
            opts,
            &ms.to_string(),
            format!("For {who} · each output keeps its own"),
        )
    }

    pub(crate) fn set_lip_sync_ms(&mut self, value: &str) {
        let ms: i32 = value.parse().unwrap_or(0);
        self.save_lip_sync(f64::from(ms) / 1000.0);
        self.apply_lip_sync();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_text() {
        assert_eq!(device_key("pipewire/alsa_output.hdmi"), "alsa_output.hdmi");
        assert_eq!(device_key("alsa_output.hdmi"), "alsa_output.hdmi");
        assert_eq!(delay_text(40), "+40 ms (sound later)");
        assert_eq!(delay_text(-60), "−60 ms (sound earlier)");
        let devices = vec![player::AudioDevice { name: "pulse/sink.tv".into(), description: "TV".into() }];
        assert_eq!(resolve("pipewire/sink.tv", &devices), AudioOutput { key: "sink.tv".into(), label: "TV".into(), port: None });
    }
}
