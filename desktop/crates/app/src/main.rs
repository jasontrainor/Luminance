//! jf_fe desktop. Phase 0: a test app proving mpv video can play under a Slint UI, with live
//! audio preset switching and the start-mode setting.

mod gl;
mod settings;

use player::{AudioPreset, Player};
use player::render::{OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType};
use settings::{Settings, StartMode};
use slint::{ComponentHandle, GraphicsAPI, RenderingState};
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, CString, c_void};
use std::rc::Rc;
use std::time::{Duration, Instant};

slint::include_modules!();

const OVERLAY_HIDE_AFTER: Duration = Duration::from_secs(3);

/// Slint's GL proc-address lookup, passed to mpv as its context value.
///
/// Only valid during the `RenderingSetup` callback that made it. That is enough: libmpv resolves
/// all GL functions inside `mpv_render_context_create` and frees the init params straight after.
struct GlLookup(*const (dyn Fn(&CStr) -> *const c_void + 'static));

fn gl_proc_address(lookup: &GlLookup, name: &str) -> *mut c_void {
    let Ok(name) = CString::new(name) else { return std::ptr::null_mut() };
    // SAFETY: called only from within mpv_render_context_create, which runs inside the
    // RenderingSetup callback while the referenced closure is alive (see GlLookup).
    unsafe { (*lookup.0)(&name) as *mut c_void }
}

fn format_time(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

fn main() -> anyhow::Result<()> {
    // mpv draws through the render notifier, which needs Slint on OpenGL.
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into())
        .require_opengl()
        .select()?;

    let settings = Rc::new(RefCell::new(Settings::load()));
    let player = Rc::new(Player::new()?);
    let ui = MainWindow::new()?;

    // --- Window mode: the setting decides the start; runtime toggles don't touch it. ---
    {
        let s = settings.borrow();
        ui.set_start_fullscreen(s.start_mode == StartMode::Fullscreen);
        ui.window().set_size(slint::LogicalSize::new(s.window_width, s.window_height));
        if s.start_mode == StartMode::Fullscreen {
            ui.window().set_fullscreen(true);
        }
        ui.set_is_fullscreen(s.start_mode == StartMode::Fullscreen);
    }

    // --- mpv renders under the Slint scene. ---
    let mut render_ctx: Option<RenderContext<'static>> = None;
    // mpv can only start video output once the render context exists; files wait for it.
    let video_ready = Rc::new(Cell::new(false));
    let mut gl_fns: Option<gl::Gl> = None;
    // Debug aid: JF_FE_SNAPSHOT=/some/dir saves a frame of the window every 5 s (up to 8).
    let snapshot_dir = std::env::var_os("JF_FE_SNAPSHOT").map(std::path::PathBuf::from);
    let mut snapshots_taken = 0u32;
    let mut last_snapshot = Instant::now();
    let weak = ui.as_weak();
    ui.window().set_rendering_notifier({
        let player = player.clone();
        let video_ready = video_ready.clone();
        move |state, api| match state {
            RenderingState::RenderingSetup => {
                let GraphicsAPI::NativeOpenGL { get_proc_address } = api else {
                    eprintln!("renderer is not OpenGL; video disabled");
                    return;
                };
                gl_fns = gl::Gl::load(*get_proc_address);
                // SAFETY: lifetime erased for the duration of this call only; see GlLookup.
                let lookup = GlLookup(unsafe {
                    std::mem::transmute::<
                        *const (dyn Fn(&CStr) -> *const c_void + '_),
                        *const (dyn Fn(&CStr) -> *const c_void + 'static),
                    >(*get_proc_address as *const _)
                });
                match player.mpv().create_render_context(vec![
                    RenderParam::ApiType(RenderParamApiType::OpenGl),
                    RenderParam::InitParams(OpenGLInitParams { get_proc_address: gl_proc_address, ctx: lookup }),
                ]) {
                    Ok(mut ctx) => {
                        let weak = weak.clone();
                        ctx.set_update_callback(move || {
                            let _ = weak.upgrade_in_event_loop(|ui| ui.window().request_redraw());
                        });
                        render_ctx = Some(ctx);
                        video_ready.set(true);
                    }
                    Err(e) => eprintln!("mpv render context: {e}"),
                }
            }
            RenderingState::BeforeRendering => {
                if let (Some(ctx), Some(ui)) = (&render_ctx, weak.upgrade()) {
                    let size = ui.window().size();
                    let fbo = gl_fns.map_or(0, |g| g.current_framebuffer());
                    if let Err(e) = ctx.render::<GlLookup>(fbo, size.width as i32, size.height as i32, true) {
                        eprintln!("mpv render: {e}");
                    }
                }
            }
            RenderingState::AfterRendering => {
                if let Some(ctx) = &render_ctx {
                    ctx.report_swap();
                }
                if let (Some(dir), Some(g), Some(ui)) = (&snapshot_dir, gl_fns, weak.upgrade())
                    && snapshots_taken < 8
                    && last_snapshot.elapsed() >= Duration::from_secs(5)
                {
                    last_snapshot = Instant::now();
                    snapshots_taken += 1;
                    let size = ui.window().size();
                    let path = dir.join(format!("frame{snapshots_taken}.ppm"));
                    match g.write_ppm(size.width, size.height, &path) {
                        Ok(()) => eprintln!("snapshot: {} (fbo {})", path.display(), g.current_framebuffer()),
                        Err(e) => eprintln!("snapshot: {e}"),
                    }
                }
            }
            RenderingState::RenderingTeardown => {
                render_ctx = None;
                video_ready.set(false);
            }
            _ => {}
        }
    })?;

    // --- UI callbacks. ---
    let last_activity = Rc::new(Cell::new(Instant::now()));

    ui.on_activity({
        let (weak, last) = (ui.as_weak(), last_activity.clone());
        move || {
            last.set(Instant::now());
            if let Some(ui) = weak.upgrade() {
                ui.set_overlay_visible(true);
            }
        }
    });
    ui.on_toggle_pause({
        let p = player.clone();
        move || log_err("pause", p.toggle_pause())
    });
    ui.on_seek_by({
        let p = player.clone();
        move |s| log_err("seek", p.seek_relative(s as f64))
    });
    ui.on_seek_to({
        let p = player.clone();
        move |s| log_err("seek", p.seek_absolute(s as f64))
    });
    ui.on_select_preset({
        let (p, weak) = (player.clone(), ui.as_weak());
        move |i| {
            let Some(&preset) = AudioPreset::BUILT_IN.get(i as usize) else { return };
            log_err("audio preset", p.set_audio_preset(preset));
            if let Some(ui) = weak.upgrade() {
                ui.set_preset_index(i);
                ui.set_active_filters(p.active_audio_filters().into());
            }
        }
    });
    ui.on_toggle_fullscreen({
        let weak = ui.as_weak();
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let full = !ui.window().is_fullscreen();
            ui.window().set_fullscreen(full);
            ui.set_is_fullscreen(full);
        }
    });
    ui.on_set_start_fullscreen({
        let (settings, weak) = (settings.clone(), ui.as_weak());
        move |full| {
            let mut s = settings.borrow_mut();
            s.start_mode = if full { StartMode::Fullscreen } else { StartMode::Windowed };
            if let Err(e) = s.save() {
                eprintln!("settings: {e:#}");
            }
            if let Some(ui) = weak.upgrade() {
                ui.set_start_fullscreen(full);
            }
        }
    });

    // --- Poll playback state for the overlay (events replace this in Phase 1). ---
    // Debug aids: JF_FE_DEBUG=1 prints playback/video status; JF_FE_DEMO=1 cycles the
    // audio presets every 4 s.
    let debug = std::env::var_os("JF_FE_DEBUG").is_some();
    let demo = std::env::var_os("JF_FE_DEMO").is_some();
    let started = Instant::now();
    let ticks = Cell::new(0u32);
    let poll = slint::Timer::default();
    poll.start(slint::TimerMode::Repeated, Duration::from_millis(200), {
        let (weak, p, last, settings) = (ui.as_weak(), player.clone(), last_activity.clone(), settings.clone());
        move || {
            let Some(ui) = weak.upgrade() else { return };
            let tick = ticks.get() + 1;
            ticks.set(tick);
            if demo && tick.is_multiple_of(20) {
                let i = (ui.get_preset_index() + 1) % AudioPreset::BUILT_IN.len() as i32;
                ui.invoke_select_preset(i);
                ui.invoke_activity();
                eprintln!("demo: preset {} -> af={}", AudioPreset::BUILT_IN[i as usize].label(), p.active_audio_filters());
            }
            if debug && tick.is_multiple_of(5) {
                eprintln!(
                    "[{:5.1}s] pos={} vo-configured={} video={}x{} hwdec={} frame={} drops={} channels={} window={:?}",
                    started.elapsed().as_secs_f32(),
                    p.property_string("time-pos"),
                    p.property_string("vo-configured"),
                    p.property_string("video-params/w"),
                    p.property_string("video-params/h"),
                    p.property_string("hwdec-current"),
                    p.property_string("estimated-frame-number"),
                    p.property_string("frame-drop-count"),
                    p.property_string("audio-params/channels"),
                    ui.window().size(),
                );
            }
            let st = p.state();
            ui.set_loaded(st.loaded);
            ui.set_paused(st.paused);
            ui.set_position(st.position as f32);
            ui.set_duration(st.duration as f32);
            ui.set_position_text(format_time(st.position).into());
            ui.set_duration_text(format_time(st.duration).into());
            ui.set_media_title(st.title.into());
            log_err("audio chain", p.refresh_audio_chain());
            ui.set_active_filters(p.active_audio_filters().into());

            let idle = last.get().elapsed() > OVERLAY_HIDE_AFTER;
            if st.loaded && !st.paused && idle && ui.get_overlay_visible() {
                ui.set_overlay_visible(false);
            }

            // Remember the windowed size for the next windowed start.
            let fullscreen = ui.window().is_fullscreen();
            ui.set_is_fullscreen(fullscreen);
            if !fullscreen && !ui.window().is_maximized() {
                let size = ui.window().size().to_logical(ui.window().scale_factor());
                let mut s = settings.borrow_mut();
                s.window_width = size.width;
                s.window_height = size.height;
            }
        }
    });

    let pending_url = RefCell::new(std::env::args().nth(1));
    let loader = slint::Timer::default();
    loader.start(slint::TimerMode::Repeated, Duration::from_millis(16), {
        let p = player.clone();
        move || {
            if video_ready.get()
                && let Some(url) = pending_url.borrow_mut().take()
            {
                log_err("load", p.load(&url));
            }
        }
    });

    ui.run()?;

    if let Err(e) = settings.borrow().save() {
        eprintln!("settings: {e:#}");
    }
    Ok(())
}

fn log_err(what: &str, r: Result<(), player::MpvError>) {
    if let Err(e) = r {
        eprintln!("{what}: {e}");
    }
}
