//! Refresh-rate matching on KDE Plasma: while a video plays, the display runs at a rate the
//! video's frame rate divides into evenly (23.976 Hz for film), and goes back afterwards.
//! Uses `kscreen-doctor`; the output changed is the primary one (where the TV usually is).

use serde::Deserialize;
use std::process::Command;

#[derive(Debug, Clone, Deserialize)]
struct Doctor {
    outputs: Vec<Output>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Output {
    name: String,
    #[serde(default)]
    connected: bool,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    priority: i64,
    #[serde(default)]
    current_mode_id: String,
    #[serde(default)]
    modes: Vec<Mode>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Mode {
    pub id: String,
    pub refresh_rate: f64,
    pub size: Size,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Size {
    pub width: i64,
    pub height: i64,
}

/// The mode to switch to for `fps`: same size as `current`, the highest rate that's a whole
/// multiple of the frame rate (within 0.1%). None if the current one already fits or none does.
pub fn best_mode<'a>(modes: &'a [Mode], current: &Mode, fps: f64) -> Option<&'a Mode> {
    if fps < 10.0 {
        return None;
    }
    let fits = |r: f64| {
        let k = (r / fps).round();
        k >= 1.0 && (r - k * fps).abs() <= r * 0.001
    };
    if fits(current.refresh_rate) {
        return None;
    }
    modes
        .iter()
        .filter(|m| m.size == current.size && fits(m.refresh_rate))
        .max_by(|a, b| a.refresh_rate.total_cmp(&b.refresh_rate))
}

/// What was changed, to undo it.
#[derive(Debug, Clone, PartialEq)]
pub struct Switched {
    pub output: String,
    pub original_mode: String,
    pub rate: f64,
}

fn read() -> Result<Output, String> {
    let out = Command::new("kscreen-doctor").arg("-j").output().map_err(|e| format!("kscreen-doctor: {e}"))?;
    let doc: Doctor = serde_json::from_slice(&out.stdout).map_err(|e| format!("kscreen-doctor output: {e}"))?;
    let mut outs: Vec<Output> = doc.outputs.into_iter().filter(|o| o.connected && o.enabled).collect();
    outs.sort_by_key(|o| if o.priority <= 0 { i64::MAX } else { o.priority });
    outs.into_iter().next().ok_or_else(|| "no display found".into())
}

fn set_mode(output: &str, mode: &str) -> Result<(), String> {
    let st = Command::new("kscreen-doctor")
        .arg(format!("output.{output}.mode.{mode}"))
        .output()
        .map_err(|e| format!("kscreen-doctor: {e}"))?;
    if st.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&st.stderr).trim().to_string()) }
}

/// Switches the primary display for `fps`. Blocking (runs a command); call off the UI thread.
pub fn match_rate(fps: f64) -> Result<Option<Switched>, String> {
    // KDE's kscreen-doctor; Android TV switches through the video surface instead (later).
    if cfg!(target_os = "android") {
        return Ok(None);
    }
    let o = read()?;
    let current = o.modes.iter().find(|m| m.id == o.current_mode_id).ok_or("current mode unknown")?;
    let Some(best) = best_mode(&o.modes, current, fps) else { return Ok(None) };
    set_mode(&o.name, &best.id)?;
    Ok(Some(Switched { output: o.name, original_mode: current.id.clone(), rate: best.refresh_rate }))
}

/// Puts the display back. Blocking.
pub fn restore(s: &Switched) -> Result<(), String> {
    set_mode(&s.output, &s.original_mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(id: &str, r: f64) -> Mode {
        Mode { id: id.into(), refresh_rate: r, size: Size { width: 3840, height: 2160 } }
    }

    fn tv() -> Vec<Mode> {
        vec![m("1", 60.0), m("6", 59.94), m("7", 50.0), m("8", 29.97), m("9", 25.0), m("10", 23.976)]
    }

    #[test]
    fn picks_the_matching_rate() {
        let modes = tv();
        let cur = &modes[0];
        assert_eq!(best_mode(&modes, cur, 23.976).map(|m| m.id.as_str()), Some("10"));
        assert_eq!(best_mode(&modes, cur, 25.0).map(|m| m.id.as_str()), Some("7"), "50 Hz for 25 fps");
        assert_eq!(best_mode(&modes, cur, 29.97).map(|m| m.id.as_str()), Some("6"), "59.94 for 29.97");
        // 60 fps on a 60 Hz display: nothing to do.
        assert_eq!(best_mode(&modes, cur, 60.0), None);
        // 24.000 fps doesn't fit 23.976 within 0.1%.
        assert_eq!(best_mode(&modes, cur, 24.0), None);
    }

    #[test]
    fn other_sizes_are_ignored() {
        let mut modes = tv();
        modes.push(Mode { id: "x".into(), refresh_rate: 24.0, size: Size { width: 1920, height: 1080 } });
        assert_eq!(best_mode(&modes, &modes[0], 24.0), None);
    }

    #[test]
    fn parses_kscreen_doctor() {
        let json = r#"{"outputs":[{"name":"HDMI-A-1","connected":true,"enabled":true,"priority":1,
            "currentModeId":"1","modes":[{"id":"1","name":"3840x2160@60","refreshRate":60,
            "size":{"height":2160,"width":3840}}],"pos":{"x":0,"y":0}}],"screen":{}}"#;
        let d: Doctor = serde_json::from_str(json).unwrap();
        assert_eq!(d.outputs[0].modes[0].refresh_rate, 60.0);
    }
}
