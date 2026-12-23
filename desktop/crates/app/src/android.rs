//! Android TV: what differs from the desktop.
//!
//! - Video goes to the TV's own video layer: `TvActivity` (Java) puts a SurfaceView behind the
//!   translucent window Slint draws in, and mpv decodes onto it (`vo=mediacodec_embed`). The
//!   picture never passes through the GPU, so 4K plays smoothly and the TV handles HDR.
//!   mpv can't draw on that layer, so the app draws subtitles itself (`caption_tick`).
//! - Folders: the app's private storage, through the XDG variables the rest of the app uses.
//! - Audio outputs and what they can play come from Android's AudioManager.
//! - The remote's media keys and gamepad buttons (which Slint doesn't map) arrive from Java.
//!
//! The JNI entry points are thin functions in the `androidtv` crate that call into here.

use crate::app::{App, with_app};
use crate::audio_caps::OutputCaps;
use crate::nav::Nav;
use jni::JNIEnv;
use jni::objects::{GlobalRef, JObject, JString};
use player::Player;
use slint::ComponentHandle;
use std::cell::Cell;
use std::ffi::{CString, c_int, c_void};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[link(name = "avcodec")]
unsafe extern "C" {
    /// Gives ffmpeg (and through it mpv's MediaCodec and AudioTrack code) the Java VM.
    fn av_jni_set_java_vm(vm: *mut c_void, log_ctx: *mut c_void) -> c_int;
}

static VM: OnceLock<jni::JavaVM> = OnceLock::new();
/// The activity, for calls into `TvActivity` (audio outputs).
static ACTIVITY: OnceLock<GlobalRef> = OnceLock::new();
/// mpv's handle, for the video-surface callback on Java's UI thread. libmpv's API is
/// thread-safe, and `Player` keeps the handle for the life of the process.
static MPV: AtomicPtr<libmpv2_sys::mpv_handle> = AtomicPtr::new(std::ptr::null_mut());
/// The surface mpv draws on, held while mpv uses it.
static SURFACE: Mutex<Option<GlobalRef>> = Mutex::new(None);
static VIDEO_READY: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn pipe(fds: *mut i32) -> i32;
    fn dup2(old: i32, new: i32) -> i32;
}
#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
}

/// The app's messages (`eprintln!`, mpv's) go to the system log, readable with
/// `adb logcat -s Luminance`. Android sends stderr nowhere otherwise.
fn stderr_to_logcat() {
    use std::io::BufRead;
    use std::os::fd::FromRawFd;
    let mut fds = [0i32; 2];
    // SAFETY: plain POSIX calls on fds this process owns; the read end is handed to File.
    unsafe {
        if pipe(fds.as_mut_ptr()) != 0 || dup2(fds[1], 2) < 0 {
            return;
        }
    }
    let read = unsafe { std::fs::File::from_raw_fd(fds[0]) };
    let _ = std::thread::Builder::new().name("logcat".into()).spawn(move || {
        const WARN: i32 = 5;
        for line in std::io::BufReader::new(read).lines().map_while(Result::ok) {
            if let Ok(text) = std::ffi::CString::new(line) {
                // SAFETY: both are valid NUL-terminated strings.
                unsafe { __android_log_write(WARN, c"Luminance".as_ptr(), text.as_ptr()) };
            }
        }
    });
}

/// Before Slint starts: folders, and the Java VM for ffmpeg and our own calls.
pub fn init(app: &slint::android::AndroidApp) {
    stderr_to_logcat();
    if let Some(base) = app.internal_data_path() {
        // SAFETY: called on the main thread before any other thread starts.
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", base.join("config"));
            std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
            std::env::set_var("XDG_DATA_HOME", base.join("data"));
            std::env::set_var("HOME", &base);
        }
    }
    // The interface's icons are symbols (▶ ✓ ★ ↺ ⓘ …). Android keeps them in fallback fonts
    // that Slint's font library doesn't pick up from fonts.xml, so the fonts are listed for
    // Slint: the TV's own Roboto first (it stays the interface font, every weight), then
    // the symbol and emoji fonts for what Roboto lacks. Must be set before Slint loads fonts.
    let fonts = std::path::Path::new("/system/fonts");
    let mut list: Vec<std::path::PathBuf> = Vec::new();
    if fonts.join("Roboto-Regular.ttf").exists() {
        list.push(fonts.join("Roboto-Regular.ttf"));
        let mut weights: Vec<std::path::PathBuf> = std::fs::read_dir(fonts)
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        weights.retain(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            name.starts_with("Roboto-") && name.ends_with(".ttf") && name != "Roboto-Regular.ttf"
        });
        weights.sort();
        list.extend(weights);
        for f in [
            "NotoSansSymbols-Regular.ttf",
            "NotoSansSymbols-Regular-Subsetted.ttf",
            "NotoSansSymbols-Regular-Subsetted2.ttf",
            "NotoColorEmoji.ttf",
        ] {
            if fonts.join(f).exists() {
                list.push(fonts.join(f));
            }
        }
        if let Ok(paths) = std::env::join_paths(&list) {
            // SAFETY: as above, before other threads.
            unsafe { std::env::set_var("SLINT_FONT_PATH", paths) };
        }
    }
    // SAFETY: the VM and activity pointers come from the running activity and stay valid
    // for the life of the process.
    unsafe {
        av_jni_set_java_vm(app.vm_as_ptr(), std::ptr::null_mut());
        if let Ok(vm) = jni::JavaVM::from_raw(app.vm_as_ptr().cast()) {
            if let Ok(env) = vm.attach_current_thread_permanently() {
                let activity = JObject::from_raw(app.activity_as_ptr().cast());
                if let Ok(global) = env.new_global_ref(activity) {
                    let _ = ACTIVITY.set(global);
                }
            }
            let _ = VM.set(vm);
        }
    }
}

fn mpv_set(name: &str, value: &str) -> c_int {
    let ctx = MPV.load(Ordering::Acquire);
    if ctx.is_null() {
        return -1;
    }
    let (Ok(n), Ok(v)) = (CString::new(name), CString::new(value)) else { return -1 };
    // SAFETY: ctx is the live mpv handle; both strings are NUL-terminated and outlive the call.
    unsafe { libmpv2_sys::mpv_set_property_string(ctx, n.as_ptr(), v.as_ptr()) }
}

/// Sets mpv up for the video layer. The returned flag turns true once the surface exists;
/// files load only then (as on the desktop, where it waits for the GL context).
pub fn attach_video(player: &Player) -> Rc<Cell<bool>> {
    let _ = player.set("vo", "null");
    let _ = player.set("hwdec", "mediacodec");
    let _ = player.set("ao", "audiotrack,opensles");
    MPV.store(player.mpv().ctx.as_ptr(), Ordering::Release);
    let ready = Rc::new(Cell::new(VIDEO_READY.load(Ordering::Acquire)));
    let flag = ready.clone();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(50), move || {
        flag.set(VIDEO_READY.load(Ordering::Acquire));
    });
    // Lives as long as the app.
    std::mem::forget(timer);
    ready
}

/// The video surface appeared or changed size (`surface` not null), or is going away.
/// Runs on Java's UI thread and must let go of the surface before returning.
pub fn video_surface(env: &mut JNIEnv, surface: &JObject, width: i32, height: i32) {
    let mut slot = SURFACE.lock().unwrap_or_else(|e| e.into_inner());
    if surface.is_null() {
        VIDEO_READY.store(false, Ordering::Release);
        // Leaving (input switched, Home): the sound stops with the picture.
        mpv_set("pause", "yes");
        mpv_set("vo", "null");
        mpv_set("force-window", "no");
        mpv_set("wid", "0");
        *slot = None;
        return;
    }
    if slot.is_none()
        && let Ok(global) = env.new_global_ref(surface)
    {
        let wid = global.as_obj().as_raw() as isize as i64;
        *slot = Some(global);
        mpv_set("wid", &wid.to_string());
        mpv_set("force-window", "yes");
        mpv_set("vo", "mediacodec_embed");
        VIDEO_READY.store(true, Ordering::Release);
    }
    mpv_set("android-surface-size", &format!("{width}x{height}"));
}

/// Closes the app the Android way (the activity finishes; `run_android` then returns).
pub fn finish() {
    let (Some(vm), Some(activity)) = (VM.get(), ACTIVITY.get()) else { return };
    if let Ok(mut env) = vm.attach_current_thread()
        && env.call_method(activity.as_obj(), "finish", "()V", &[]).is_err()
    {
        let _ = env.exception_clear();
    }
}

/// A key Slint doesn't map (media keys, gamepad buttons), as a navigation action name.
pub fn key(env: &mut JNIEnv, action: &JString) {
    let Ok(name) = env.get_string(action) else { return };
    let name: String = name.into();
    if let Some(n) = Nav::parse(&name) {
        let _ = slint::invoke_from_event_loop(move || with_app(move |a| a.nav(n)));
    }
}

/// Audio outputs and their abilities, from `TvActivity.audioOutputs()`: one line per output,
/// `type|name|encodings|channel counts|sample rates|direct formats`.
/// Hands a downloaded update to Android's package installer (`TvActivity.installApk`).
/// `Ok(true)`: the installer has it; `Ok(false)`: the user must first allow Luminance to
/// install apps (the setting has been opened).
pub fn install_apk(path: &std::path::Path) -> anyhow::Result<bool> {
    use anyhow::Context;
    let (vm, activity) = (VM.get().context("no Java VM")?, ACTIVITY.get().context("no activity")?);
    let mut env = vm.attach_current_thread()?;
    let arg = env.new_string(path.to_string_lossy())?;
    let reply = env
        .call_method(activity.as_obj(), "installApk", "(Ljava/lang/String;)Ljava/lang/String;", &[(&arg).into()])
        .and_then(|v| v.l())
        .and_then(|o| env.get_string(&JString::from(o)).map(String::from));
    let reply = match reply {
        Ok(r) => r,
        Err(e) => {
            let _ = env.exception_clear();
            anyhow::bail!("the installer couldn't start: {e}");
        }
    };
    match reply.as_str() {
        "started" => Ok(true),
        "permission" => Ok(false),
        other => anyhow::bail!("{}", other.trim_start_matches("error: ")),
    }
}

/// The TV's name from its settings, else its model: shown on the phone remote and in
/// Jellyfin's dashboard (Android has no `/etc/hostname`).
pub fn device_name() -> Option<String> {
    let (vm, activity) = (VM.get()?, ACTIVITY.get()?);
    let mut env = vm.attach_current_thread().ok()?;
    match env
        .call_method(activity.as_obj(), "deviceName", "()Ljava/lang/String;", &[])
        .and_then(|v| v.l())
        .and_then(|o| env.get_string(&JString::from(o)).map(String::from))
    {
        Ok(name) => Some(name.trim().to_string()).filter(|n| !n.is_empty()),
        Err(e) => {
            let _ = env.exception_clear();
            eprintln!("device name: {e}");
            None
        }
    }
}

pub fn audio_outputs() -> Vec<OutputCaps> {
    let (Some(vm), Some(activity)) = (VM.get(), ACTIVITY.get()) else { return Vec::new() };
    let Ok(mut env) = vm.attach_current_thread() else { return Vec::new() };
    let text: String = match env
        .call_method(activity.as_obj(), "audioOutputs", "()Ljava/lang/String;", &[])
        .and_then(|v| v.l())
        .and_then(|o| env.get_string(&JString::from(o)).map(String::from))
    {
        Ok(t) => t,
        Err(e) => {
            let _ = env.exception_clear();
            eprintln!("audio outputs: {e}");
            return Vec::new();
        }
    };
    text.lines().filter_map(parse_output).collect()
}

/// One line of `audioOutputs()`.
fn parse_output(line: &str) -> Option<OutputCaps> {
    let mut f = line.split('|');
    let kind: i32 = f.next()?.parse().ok()?;
    let name = f.next().unwrap_or("").trim().to_string();
    let nums = |s: Option<&str>| -> Vec<i64> { s.unwrap_or("").split(',').filter_map(|n| n.trim().parse().ok()).collect() };
    let encodings = nums(f.next());
    let channels = nums(f.next());
    let rates = nums(f.next());
    // Formats AudioTrack says it can send untouched right now (isDirectPlaybackSupported).
    let direct = nums(f.next());
    let connection = match kind {
        // AudioDeviceInfo.TYPE_*.
        2 => "Built-in",
        3 | 4 => "Headphones",
        5 | 19 => "Line out",
        6 => "Optical / digital",
        8 | 26 | 27 => "Bluetooth",
        9 => "HDMI",
        10 => "HDMI ARC",
        29 => "HDMI eARC",
        11 | 12 => "USB",
        22 => "USB headset",
        _ => "",
    };
    // AudioFormat encodings → mpv passthrough names.
    let mut codecs = Vec::new();
    for e in encodings.iter().chain(direct.iter()) {
        let c = match e {
            5 => "ac3",
            6 | 18 => "eac3",
            7 => "dts",
            8 => "dts-hd",
            14 => "truehd",
            _ => continue,
        };
        if !codecs.contains(&c) {
            codecs.push(c);
        }
    }
    // The built-in speakers carry the TV's model name.
    let name = match (kind, name.is_empty()) {
        (2, true) => "TV speakers".to_string(),
        (2, false) => format!("{name} speakers"),
        _ => name,
    };
    Some(OutputCaps {
        name,
        connection: connection.into(),
        pcm_channels: channels.iter().copied().max().unwrap_or(0) as u32,
        pcm_max_rate: rates.iter().copied().max().unwrap_or(0) as u32,
        codecs,
    })
}

impl App {
    /// Subtitles: mpv still reads them; the app draws the current line (ten times a second).
    pub(crate) fn caption_tick(&mut self) {
        let Some(ui) = self.ui() else { return };
        let text = if self.playback.is_some() { self.player.get("sub-text").unwrap_or_default() } else { String::new() };
        let p = ui.global::<crate::PlayerState>();
        if p.get_caption().as_str() != text {
            p.set_caption(text.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_outputs() {
        let tv = parse_output("2|BRAVIA 4K UR2|2,4|1,2|48000|").unwrap();
        assert_eq!(tv.title(), "BRAVIA 4K UR2 speakers (Built-in)");
        assert!(tv.codecs.is_empty());
        let bar = parse_output("10|Soundbar|2,5,6,18|2,6,8|44100,48000|5,6").unwrap();
        assert_eq!(bar.codecs, vec!["ac3", "eac3"]);
        assert_eq!((bar.pcm_channels, bar.pcm_max_rate), (8, 48000));
    }
}
