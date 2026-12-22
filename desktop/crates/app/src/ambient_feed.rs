//! Ambient light where the picture can't be read (Android TV, where the video is on the TV's
//! own layer): a second, silent mpv plays a tiny copy of the same item from Jellyfin, renders
//! each frame into memory with libmpv's software renderer, and hands it to the HyperHDR link.
//! The main player's position and pause are mirrored onto it, so the lights follow the film.
//!
//! Everything about the second mpv lives on its own thread; the UI thread only sends it the
//! main player's position. Dropping the [`Feed`] stops it.

use crate::ambient::Frame;
use libmpv2_sys as sys;
use std::ffi::{CString, c_char, c_void};
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Keeping in step. Small drift is evened out by playing the copy a little faster or slower
/// (no seeking, so the server's transcode isn't restarted); only a big gap, like after a
/// skip, is a seek, aimed ahead by how long the last seek took to start playing.
const SEEK_GAP: f64 = 3.0;
/// Close enough: no correction.
const IN_STEP: f64 = 0.05;
/// Speed change per second of drift, and its limits.
const SPEED_PER_SECOND: f64 = 0.4;
const SPEED_MIN: f64 = 0.75;
const SPEED_MAX: f64 = 1.25;
/// After the main player jumps (a skip), wait this long for more skips before seeking once.
const SETTLE: Duration = Duration::from_millis(700);
/// First guess at how long the copy takes to start playing after a seek or load.
const FIRST_LEAD: f64 = 1.5;

enum Cmd {
    /// The main player's position (seconds) and whether it's paused.
    Sync { pos: f64, paused: bool },
}

pub struct Feed {
    tx: Sender<Cmd>,
    /// The Jellyfin play session of the copy (to stop its transcode afterwards).
    pub play_session: String,
    /// The item it follows.
    pub item_id: String,
}

impl Feed {
    /// Starts playing `url` (the tiny copy) from `start` seconds, sending at most `fps`
    /// frames a second, `width` wide, to `out`.
    pub fn start(url: String, start: f64, width: u32, fps: u32, out: SyncSender<Frame>, play_session: String, item_id: String) -> Feed {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new()
            .name("ambient-feed".into())
            .spawn(move || run(&url, start, width, fps.max(1), out, rx));
        Feed { tx, play_session, item_id }
    }

    pub fn sync(&self, pos: f64, paused: bool) {
        let _ = self.tx.send(Cmd::Sync { pos, paused });
    }
}

/// New-frame flag that mpv's update callback raises.
type Wake = (Mutex<bool>, Condvar);

unsafe extern "C" fn on_update(ctx: *mut c_void) {
    // SAFETY: ctx is the Arc<Wake> pointer handed over in `run`, alive until the render
    // context is freed (after which mpv calls this no more).
    let wake = unsafe { &*(ctx as *const Wake) };
    if let Ok(mut f) = wake.0.lock() {
        *f = true;
    }
    wake.1.notify_one();
}

struct Mpv(*mut sys::mpv_handle);

impl Mpv {
    fn set_option(&self, k: &str, v: &str) {
        let (k, v) = (CString::new(k).unwrap_or_default(), CString::new(v).unwrap_or_default());
        // SAFETY: live handle; NUL-terminated strings that outlive the call.
        unsafe { sys::mpv_set_option_string(self.0, k.as_ptr(), v.as_ptr()) };
    }
    fn set(&self, k: &str, v: &str) {
        let (k, v) = (CString::new(k).unwrap_or_default(), CString::new(v).unwrap_or_default());
        // SAFETY: as above.
        unsafe { sys::mpv_set_property_string(self.0, k.as_ptr(), v.as_ptr()) };
    }
    fn double(&self, k: &str) -> Option<f64> {
        let k = CString::new(k).ok()?;
        let mut v = 0f64;
        // SAFETY: live handle; MPV_FORMAT_DOUBLE writes one f64.
        let r = unsafe { sys::mpv_get_property(self.0, k.as_ptr(), sys::mpv_format_MPV_FORMAT_DOUBLE, (&mut v as *mut f64).cast()) };
        (r >= 0).then_some(v)
    }
    fn string(&self, k: &str) -> Option<String> {
        let k = CString::new(k).ok()?;
        // SAFETY: live handle; mpv returns an allocated string or null, freed with mpv_free.
        unsafe {
            let p = sys::mpv_get_property_string(self.0, k.as_ptr());
            if p.is_null() {
                return None;
            }
            let v = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            sys::mpv_free(p.cast());
            Some(v)
        }
    }
    fn command(&self, args: &[&str]) {
        let owned: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap_or_default()).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(std::ptr::null());
        // SAFETY: NULL-terminated array of NUL-terminated strings, alive for the call.
        unsafe { sys::mpv_command(self.0, ptrs.as_mut_ptr()) };
    }
}

/// The copy's side of keeping in step with the main player.
struct Sync {
    /// A seek or load is under way since then: no measuring until the copy plays again.
    waiting_since: Option<Instant>,
    speed: f64,
    last_log: Instant,
    paused: Option<bool>,
    /// The last target position and when it came, to notice the main player jumping.
    last_target: Option<(f64, Instant)>,
    /// When the main player last jumped.
    jumped: Option<Instant>,
}

impl Sync {
    /// `pos` is where the copy should be (the main player's position plus the lights' offset).
    fn step(&mut self, mpv: &Mpv, pos: f64, paused: bool, lead: &mut f64) {
        // A jump in the main player's position (more than it could have played) is a skip.
        if let Some((last, at)) = self.last_target
            && (pos - last - at.elapsed().as_secs_f64()).abs() > 1.0
        {
            self.jumped = Some(Instant::now());
        }
        self.last_target = Some((pos, Instant::now()));
        if self.paused != Some(paused) {
            mpv.set("pause", if paused { "yes" } else { "no" });
            self.paused = Some(paused);
        }
        if paused {
            return;
        }
        let flag = |k: &str| mpv.string(k).as_deref() == Some("yes");
        let busy = flag("seeking") || flag("paused-for-cache") || mpv.double("time-pos").is_none();
        if let Some(since) = self.waiting_since {
            if busy || since.elapsed() < Duration::from_millis(300) {
                return;
            }
            // Playing again: next time, aim this much further ahead.
            *lead = since.elapsed().as_secs_f64().clamp(0.3, 6.0);
            self.waiting_since = None;
        }
        if busy {
            return;
        }
        let Some(mine) = mpv.double("time-pos") else { return };
        let drift = mine - pos;
        if drift.abs() > SEEK_GAP {
            // Skips come in runs: seek once, after the last.
            if self.jumped.is_some_and(|t| t.elapsed() < SETTLE) {
                return;
            }
            eprintln!("ambient feed: {drift:+.1} s out, seeking {lead:.1} s ahead");
            mpv.command(&["seek", &format!("{:.3}", pos + *lead), "absolute"]);
            self.waiting_since = Some(Instant::now());
            self.set_speed(mpv, 1.0);
            return;
        }
        let speed = if drift.abs() < IN_STEP { 1.0 } else { (1.0 - drift * SPEED_PER_SECOND).clamp(SPEED_MIN, SPEED_MAX) };
        self.set_speed(mpv, speed);
        if self.last_log.elapsed() >= Duration::from_secs(10) {
            self.last_log = Instant::now();
            eprintln!("ambient feed: {drift:+.2} s from the picture, speed {speed:.2}");
        }
    }

    fn set_speed(&mut self, mpv: &Mpv, speed: f64) {
        if (speed - self.speed).abs() >= 0.01 {
            mpv.set("speed", &format!("{speed:.3}"));
            self.speed = speed;
        }
    }
}

fn param(kind: sys::mpv_render_param_type, data: *mut c_void) -> sys::mpv_render_param {
    sys::mpv_render_param { type_: kind, data }
}

fn run(url: &str, start: f64, width: u32, fps: u32, out: SyncSender<Frame>, rx: Receiver<Cmd>) {
    // SAFETY (whole function): one mpv handle and render context, used only on this thread
    // (the update callback only touches `wake`), freed before returning.
    unsafe {
        let mpv = Mpv(sys::mpv_create());
        if mpv.0.is_null() {
            return;
        }
        for (k, v) in [
            ("vo", "libmpv"),
            ("hwdec", "no"),
            ("ao", "null"),
            ("aid", "no"),
            ("sid", "no"),
            ("terminal", "no"),
            ("config", "no"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("sw-fast", "yes"),
            ("vd-lavc-threads", "2"),
            ("cache", "yes"),
            ("demuxer-readahead-secs", "20"),
            ("input-default-bindings", "no"),
        ] {
            mpv.set_option(k, v);
        }
        if sys::mpv_initialize(mpv.0) < 0 {
            sys::mpv_terminate_destroy(mpv.0);
            return;
        }
        let sw = CString::new("sw").unwrap_or_default();
        let mut create = [
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE, sw.as_ptr() as *mut c_void),
            param(sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, std::ptr::null_mut()),
        ];
        let mut ctx: *mut sys::mpv_render_context = std::ptr::null_mut();
        if sys::mpv_render_context_create(&mut ctx, mpv.0, create.as_mut_ptr()) < 0 {
            sys::mpv_terminate_destroy(mpv.0);
            return;
        }
        let wake: Arc<Wake> = Arc::new((Mutex::new(false), Condvar::new()));
        sys::mpv_render_context_set_update_callback(ctx, Some(on_update), Arc::as_ptr(&wake) as *mut c_void);

        // Aim ahead: the main player keeps going while the copy loads.
        let mut lead = FIRST_LEAD;
        mpv.set("start", &format!("{:.3}", start + lead));
        mpv.command(&["loadfile", url, "replace"]);
        let mut sync = Sync {
            waiting_since: Some(Instant::now()),
            speed: 1.0,
            last_log: Instant::now(),
            paused: None,
            last_target: None,
            jumped: None,
        };

        let every = Duration::from_secs_f64(1.0 / f64::from(fps));
        let mut last_sent: Option<Instant> = None;
        let format = CString::new("rgb0").unwrap_or_default();
        let mut buf: Vec<u8> = Vec::new();
        'outer: loop {
            // Wait for a frame (or a little while, to look at the main player's position).
            {
                let (lock, cv) = &*wake;
                if let Ok(g) = lock.lock() {
                    let _ = cv.wait_timeout_while(g, Duration::from_millis(100), |f| !*f);
                }
            }
            // Only the newest position matters.
            let mut latest = None;
            loop {
                match rx.try_recv() {
                    Ok(Cmd::Sync { pos, paused }) => latest = Some((pos, paused)),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => break 'outer,
                }
            }
            if let Some((pos, paused)) = latest {
                sync.step(&mpv, pos, paused, &mut lead);
            }
            let new_frame = {
                let (lock, _) = &*wake;
                lock.lock().map(|mut f| std::mem::replace(&mut *f, false)).unwrap_or(false)
            };
            if !new_frame {
                continue;
            }
            let flags = sys::mpv_render_context_update(ctx);
            if flags & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) == 0 {
                continue;
            }
            // The picture's shape decides the height; every frame is rendered (mpv expects it),
            // and sent at the chosen rate.
            let (dw, dh) = (mpv.double("video-params/dw").unwrap_or(16.0), mpv.double("video-params/dh").unwrap_or(9.0));
            let w = width as i32;
            let h = ((f64::from(w) * dh / dw.max(1.0)).round() as i32).clamp(8, w * 2);
            let stride = (w as usize) * 4;
            buf.resize(stride * h as usize, 0);
            let mut size = [w, h];
            let mut stride_v = stride;
            let mut render = [
                param(sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE, size.as_mut_ptr().cast()),
                param(sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT, format.as_ptr() as *mut c_void),
                param(sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE, (&mut stride_v as *mut usize).cast()),
                param(sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER, buf.as_mut_ptr().cast()),
                param(sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID, std::ptr::null_mut()),
            ];
            if sys::mpv_render_context_render(ctx, render.as_mut_ptr()) < 0 {
                continue;
            }
            if last_sent.is_some_and(|t| t.elapsed() < every) {
                continue;
            }
            last_sent = Some(Instant::now());
            let rgb: Vec<u8> = buf.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            let _ = out.try_send(Frame { width: w as u32, height: h as u32, rgb });
        }
        sys::mpv_render_context_free(ctx);
        sys::mpv_terminate_destroy(mpv.0);
        drop(wake);
    }
}
