//! Android TV feasibility test for Luminance, second version: the TV's video layer.
//!
//! The first version drew video the desktop way (mpv into Slint's OpenGL surface). On the
//! Bravia that was perfect at 1080p but dropped frames at 4K, and could only ever show 1080p
//! SDR. Here mpv decodes straight onto a SurfaceView behind the window (MediaCodec, the TV's
//! own video layer: full 4K, HDR handled by the TV), and Slint draws the interface on the
//! translucent window above it. mpv can't draw on the picture this way, so the app draws the
//! subtitles itself from mpv's current subtitle text.
//!
//! It plays the test files pushed to the app's folder, with live sound presets from the
//! desktop's `player` crate and a running readout, also written to `probe.log` there.

#![cfg(target_os = "android")]

use jni::JNIEnv;
use jni::objects::{GlobalRef, JClass, JObject};
use jni::sys::jint;
use player::{AudioPreset, Player};
use slint::platform::Key;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::ffi::{CString, c_int, c_void};
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::time::{Duration, Instant};

slint::include_modules!();

#[link(name = "avcodec")]
unsafe extern "C" {
    /// Gives ffmpeg (and through it mpv's MediaCodec and AudioTrack code) the Java VM.
    fn av_jni_set_java_vm(vm: *mut c_void, log_ctx: *mut c_void) -> c_int;
}

/// mpv's handle, for the video-surface callback on Java's UI thread. libmpv's API is
/// thread-safe; the handle lives for the whole process (`Player` leaks it on purpose).
static MPV: AtomicPtr<libmpv2_sys::mpv_handle> = AtomicPtr::new(std::ptr::null_mut());
/// The video surface mpv draws on, kept alive while mpv uses it.
static SURFACE: Mutex<Option<GlobalRef>> = Mutex::new(None);
/// Whether mpv has a surface (files load only then).
static VIDEO_READY: AtomicBool = AtomicBool::new(false);
/// Video-surface events, for the log on the main thread.
static SURFACE_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn mpv_set(name: &str, value: &str) -> c_int {
    let ctx = MPV.load(Ordering::Acquire);
    if ctx.is_null() {
        return -1;
    }
    let (Ok(n), Ok(v)) = (CString::new(name), CString::new(value)) else { return -1 };
    // SAFETY: ctx is the live mpv handle; strings are NUL-terminated and outlive the call.
    unsafe { libmpv2_sys::mpv_set_property_string(ctx, n.as_ptr(), v.as_ptr()) }
}

/// Called by `TvActivity` on Java's UI thread when the video surface appears, changes size
/// or goes away. Follows mpv-android: `wid` is the surface's global reference, and the video
/// output is switched on after it and off before it goes.
#[unsafe(no_mangle)]
extern "system" fn Java_app_luminance_tvprobe_TvActivity_nativeVideoSurface(
    env: JNIEnv,
    _class: JClass,
    surface: JObject,
    width: jint,
    height: jint,
) {
    let mut slot = SURFACE.lock().unwrap_or_else(|e| e.into_inner());
    let mut log = Vec::new();
    if surface.is_null() {
        VIDEO_READY.store(false, Ordering::Release);
        // Leaving (input switched, Home): stop the sound with the picture.
        mpv_set("pause", "yes");
        let r = mpv_set("vo", "null");
        mpv_set("force-window", "no");
        mpv_set("wid", "0");
        *slot = None;
        log.push(format!("video surface gone (vo off: {r})"));
    } else {
        if slot.is_none() {
            match env.new_global_ref(&surface) {
                Ok(global) => {
                    let wid = global.as_obj().as_raw() as isize as i64;
                    *slot = Some(global);
                    let w = mpv_set("wid", &wid.to_string());
                    mpv_set("force-window", "yes");
                    let v = mpv_set("vo", "mediacodec_embed");
                    log.push(format!("video surface {width}×{height} attached (wid {w}, vo {v})"));
                    VIDEO_READY.store(true, Ordering::Release);
                }
                Err(e) => log.push(format!("video surface: no global ref: {e}")),
            }
        } else {
            log.push(format!("video surface now {width}×{height}"));
        }
        mpv_set("android-surface-size", &format!("{width}x{height}"));
    }
    SURFACE_LOG.lock().unwrap_or_else(|e| e.into_inner()).extend(log);
}

struct State {
    files: Vec<PathBuf>,
    focus: usize,
    preset: usize,
    passthrough: bool,
    subtitles: bool,
    playing: Option<usize>,
    last_error: String,
    log: Option<std::fs::File>,
    started: Instant,
    first_frame: Option<Duration>,
    load_started: Option<Instant>,
}

enum Row {
    File(usize),
    Sound,
    Subtitles,
    Passthrough,
    PlayPause,
    HidePanel,
}

impl State {
    fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = (0..self.files.len()).map(Row::File).collect();
        rows.extend([Row::Sound, Row::Subtitles, Row::Passthrough, Row::PlayPause, Row::HidePanel]);
        rows
    }

    fn label(&self, row: &Row, player: &Player) -> String {
        match row {
            Row::File(i) => {
                let name = self.files[*i].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let mark = if self.playing == Some(*i) { "▶ " } else { "    " };
                format!("{mark}{name}")
            }
            Row::Sound => format!("Sound: {}", AudioPreset::BUILT_IN[self.preset].label()),
            Row::Subtitles => format!("Subtitles: {}", if self.subtitles { "on (drawn by the app)" } else { "off" }),
            Row::Passthrough => format!("Passthrough: {}", if self.passthrough { "on (AC3/E-AC3/DTS)" } else { "off" }),
            Row::PlayPause => if player.state().paused { "Play".into() } else { "Pause".into() },
            Row::HidePanel => "Hide panel".into(),
        }
    }

    fn log(&mut self, line: &str) {
        if let Some(f) = &mut self.log {
            let _ = writeln!(f, "[{:7.1}s] {line}", self.started.elapsed().as_secs_f32());
        }
    }
}

fn video_files(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
                    matches!(ext.as_str(), "mkv" | "mp4" | "ts" | "m2ts" | "mov" | "webm")
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

fn info_text(player: &Player, st: &State, window: (u32, u32), scale: f32) -> String {
    let g = |n: &str| player.get(n).unwrap_or_default();
    let f = |n: &str| player.get_f64(n);
    let mut out = String::new();
    let mut line = |k: &str, v: String| {
        if !v.is_empty() {
            out.push_str(&format!("{k}: {v}\n"));
        }
    };
    line("Video path", "TV video layer (MediaCodec onto a SurfaceView)".into());
    line("Interface surface", format!("{}×{} px (scale {scale:.2})", window.0, window.1));
    line("File", g("filename"));
    if let (Some(p), Some(d)) = (f("time-pos"), f("duration")) {
        line("Position", format!("{p:.0} / {d:.0} s"));
    }
    if let Some(t) = st.first_frame {
        line("Load to first frame", format!("{} ms", t.as_millis()));
    }
    line("Video", format!("{} {}×{}", g("video-codec-name"), g("video-params/w"), g("video-params/h")));
    line("Colour", format!("{} / {} / {}", g("video-params/primaries"), g("video-params/gamma"), g("video-params/colormatrix")));
    line("Decoder", format!("{} via {}", g("hwdec-current"), g("current-vo")));
    line(
        "Frame rate",
        format!("file {:.3}, shown {:.3}", f("container-fps").unwrap_or(0.0), f("estimated-vf-fps").unwrap_or(0.0)),
    );
    line(
        "Dropped",
        format!("decoder {}, output {}, late {}", g("decoder-frame-drop-count"), g("frame-drop-count"), g("vo-delayed-frame-count")),
    );
    if let Some(a) = f("avsync") {
        line("A/V sync", format!("{:+.0} ms", a * 1000.0));
    }
    line("Audio", format!("{} {} ch {} Hz", g("audio-codec-name"), g("audio-params/channel-count"), g("audio-params/samplerate")));
    line("Audio out", format!("{} via {} ({} ch)", g("audio-out-params/format"), g("current-ao"), g("audio-out-params/channel-count")));
    line("Sound preset", AudioPreset::BUILT_IN[st.preset].label().to_string());
    line("Filters", player.active_audio_filters());
    if let Some(l) = player.loudness() {
        line("Loudness", format!("in {:.1} LUFS → out {:.1} LUFS", l.in_short, l.out_short));
    }
    line("Subtitle track", g("current-tracks/sub/title").to_string() + &g("current-tracks/sub/external-filename").rsplit('/').next().unwrap_or("").to_string());
    if !st.last_error.is_empty() {
        line("Last error", st.last_error.clone());
    }
    out
}

#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    let dir = app.external_data_path().unwrap_or_else(|| PathBuf::from("/sdcard/Android/data/app.luminance.tvprobe/files"));
    let _ = std::fs::create_dir_all(&dir);
    let log = std::fs::File::create(dir.join("probe.log")).ok();

    // SAFETY: the VM pointer comes from the activity and stays valid for the process.
    unsafe { av_jni_set_java_vm(app.vm_as_ptr(), std::ptr::null_mut()) };
    if let Err(e) = slint::android::init(app) {
        if let Some(mut f) = log {
            let _ = writeln!(f, "slint init failed: {e}");
        }
        return;
    }

    let player = match Player::new() {
        Ok(p) => Rc::new(p),
        Err(e) => {
            if let Some(mut f) = log {
                let _ = writeln!(f, "mpv init failed: {e}");
            }
            return;
        }
    };
    let _ = player.set("log-file", &dir.join("mpv.log").to_string_lossy());
    let _ = player.set("msg-level", "all=info,vd=v,vo=v,ao=v,af=v");
    // No video output until the surface exists (TvActivity calls back with it).
    let _ = player.set("vo", "null");
    let _ = player.set("hwdec", "mediacodec");
    let _ = player.set("ao", "audiotrack,opensles");
    // Subtitles are read as text and drawn by the app.
    let _ = player.set("sub-auto", "fuzzy");
    MPV.store(player.mpv().ctx.as_ptr(), Ordering::Release);

    let state = Rc::new(RefCell::new(State {
        files: video_files(&dir),
        focus: 0,
        preset: 0,
        passthrough: false,
        subtitles: true,
        playing: None,
        last_error: String::new(),
        log,
        started: Instant::now(),
        first_frame: None,
        load_started: None,
    }));
    {
        let mut st = state.borrow_mut();
        let n = st.files.len();
        let ver = player.get("mpv-version").unwrap_or_default();
        st.log(&format!("start (video layer version): {n} test files in {} ({ver})", dir.display()));
    }

    let ui = Probe::new().expect("ui");
    let rows_model = Rc::new(VecModel::<SharedString>::default());
    ui.set_rows(ModelRc::from(rows_model.clone()));

    let refresh: Rc<dyn Fn()> = {
        let (ui, state, player, rows_model) = (ui.as_weak(), state.clone(), player.clone(), rows_model.clone());
        Rc::new(move || {
            let Some(ui) = ui.upgrade() else { return };
            let st = state.borrow();
            let rows: Vec<SharedString> = st.rows().iter().map(|r| st.label(r, &player).into()).collect();
            if rows_model.row_count() != rows.len() {
                rows_model.set_vec(rows);
            } else {
                for (i, r) in rows.into_iter().enumerate() {
                    if rows_model.row_data(i).as_ref() != Some(&r) {
                        rows_model.set_row_data(i, r);
                    }
                }
            }
            ui.set_focus_index(st.focus as i32);
            let status = if st.files.is_empty() {
                format!("No test files. Push videos to {}", dir.display())
            } else {
                "Video goes straight to the TV's video layer; this panel is drawn above it.".to_string()
            };
            ui.set_status(status.into());
        })
    };

    let play = {
        let (player, state, refresh) = (player.clone(), state.clone(), refresh.clone());
        Rc::new(move |i: usize| {
            let path = state.borrow().files[i].clone();
            let mut st = state.borrow_mut();
            st.first_frame = None;
            st.load_started = Some(Instant::now());
            match player.load(&path.to_string_lossy()) {
                Ok(()) => {
                    st.playing = Some(i);
                    st.log(&format!("load {}", path.display()));
                }
                Err(e) => {
                    st.last_error = format!("load: {e}");
                    let msg = st.last_error.clone();
                    st.log(&msg);
                }
            }
            drop(st);
            refresh();
        })
    };

    ui.on_key({
        let (ui_weak, state, player, refresh, play) = (ui.as_weak(), state.clone(), player.clone(), refresh.clone(), play.clone());
        move |text| {
            let Some(ui) = ui_weak.upgrade() else { return false };
            let is = |k: Key| text == SharedString::from(k);
            let rows = state.borrow().rows();
            if !ui.get_panel_visible() {
                if is(Key::LeftArrow) {
                    let _ = player.seek_relative(-10.0);
                } else if is(Key::RightArrow) {
                    let _ = player.seek_relative(10.0);
                } else if is(Key::Return) || text == " " {
                    let _ = player.toggle_pause();
                } else if is(Key::Back) || is(Key::Escape) || is(Key::UpArrow) || is(Key::DownArrow) {
                    ui.set_panel_visible(true);
                } else {
                    return false;
                }
                return true;
            }
            if is(Key::UpArrow) {
                let mut st = state.borrow_mut();
                st.focus = st.focus.saturating_sub(1);
            } else if is(Key::DownArrow) {
                let mut st = state.borrow_mut();
                st.focus = (st.focus + 1).min(rows.len() - 1);
            } else if is(Key::LeftArrow) {
                let _ = player.seek_relative(-10.0);
            } else if is(Key::RightArrow) {
                let _ = player.seek_relative(10.0);
            } else if is(Key::Back) || is(Key::Escape) {
                // Back with the panel showing leaves the app (Android handles it).
                return false;
            } else if is(Key::Return) {
                let focus = state.borrow().focus;
                match rows[focus] {
                    Row::File(i) => play(i),
                    Row::Sound => {
                        let mut st = state.borrow_mut();
                        st.preset = (st.preset + 1) % AudioPreset::BUILT_IN.len();
                        let preset = AudioPreset::BUILT_IN[st.preset];
                        let t = Instant::now();
                        let r = player.set_audio_preset(preset);
                        let msg = format!(
                            "preset {} → {:?} in {} ms; af = {}",
                            preset.label(),
                            r,
                            t.elapsed().as_millis(),
                            player.active_audio_filters()
                        );
                        if let Err(e) = r {
                            st.last_error = format!("preset: {e}");
                        }
                        st.log(&msg);
                    }
                    Row::Subtitles => {
                        let mut st = state.borrow_mut();
                        st.subtitles = !st.subtitles;
                    }
                    Row::Passthrough => {
                        let mut st = state.borrow_mut();
                        st.passthrough = !st.passthrough;
                        let r = player.set("audio-spdif", if st.passthrough { "ac3,eac3,dts" } else { "" });
                        let msg = format!("passthrough {} → {r:?}", st.passthrough);
                        st.log(&msg);
                    }
                    Row::PlayPause => {
                        let _ = player.toggle_pause();
                    }
                    Row::HidePanel => ui.set_panel_visible(false),
                }
            } else {
                return false;
            }
            refresh();
            true
        }
    });

    // Ten times a second: subtitles, surface events, first-frame time; the readout each second.
    let timer = slint::Timer::default();
    {
        let (ui_weak, state, player, refresh, play) = (ui.as_weak(), state.clone(), player.clone(), refresh.clone(), play.clone());
        let mut ticks = 0u32;
        let mut autoplayed = false;
        let mut last_size = (0u32, 0u32);
        timer.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            for line in std::mem::take(&mut *SURFACE_LOG.lock().unwrap_or_else(|e| e.into_inner())) {
                state.borrow_mut().log(&line);
            }
            let size = ui.window().size();
            if (size.width, size.height) != last_size {
                last_size = (size.width, size.height);
                state.borrow_mut().log(&format!("interface surface {}×{}", size.width, size.height));
            }
            // Start with the 4K HDR film clip: the case this version is for.
            if !autoplayed && VIDEO_READY.load(Ordering::Acquire) && !state.borrow().files.is_empty() {
                autoplayed = true;
                let first = state.borrow().files.iter().position(|f| f.to_string_lossy().contains("HDR10")).unwrap_or(0);
                play(first);
            }
            {
                let mut st = state.borrow_mut();
                if st.first_frame.is_none()
                    && let Some(t0) = st.load_started
                    && player.get_f64("time-pos").unwrap_or(0.0) > 0.0
                    && player.get("video-params/w").is_some_and(|w| !w.is_empty())
                {
                    st.first_frame = Some(t0.elapsed());
                }
                let sub = if st.subtitles { player.get("sub-text").unwrap_or_default() } else { String::new() };
                if ui.get_subtitle().as_str() != sub {
                    ui.set_subtitle(sub.into());
                }
            }
            ticks += 1;
            if ticks % 10 != 0 {
                return;
            }
            let size = ui.window().size();
            let text = info_text(&player, &state.borrow(), (size.width, size.height), ui.window().scale_factor());
            ui.set_info(text.clone().into());
            refresh();
            if ticks % 50 == 0 {
                state.borrow_mut().log(&format!("readout:\n{text}"));
            }
        });
    }

    refresh();
    ui.run().expect("event loop");
    // The activity is gone. Slint can't start twice in one process, and Android may reuse
    // this one for the next launch, so end it.
    state.borrow_mut().log("activity destroyed: exiting");
    std::process::exit(0);
}
