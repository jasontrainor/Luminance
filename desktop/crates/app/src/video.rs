//! mpv draws the video into Slint's OpenGL context, under the UI (see the rendering notifier).

use crate::gl;
use player::Player;
use player::render::{OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType};
use slint::{ComponentHandle, GraphicsAPI, RenderingState};
use std::cell::Cell;
use std::ffi::{CStr, CString, c_void};
use std::rc::Rc;
use std::time::{Duration, Instant};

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

/// Hooks mpv rendering into the window. Returns a flag that turns true once mpv can show video;
/// files must not be loaded before then, or mpv starts without a video output.
pub fn attach<T: ComponentHandle + 'static>(ui: &T, player: Rc<Player>) -> Result<Rc<Cell<bool>>, slint::SetRenderingNotifierError> {
    let video_ready = Rc::new(Cell::new(false));
    let mut render_ctx: Option<RenderContext<'static>> = None;
    let mut gl_fns: Option<gl::Gl> = None;
    // Debug aid: LUMINANCE_SNAPSHOT=/some/dir saves a frame of the window every
    // LUMINANCE_SNAPSHOT_EVERY seconds (default 5), up to 12 frames.
    let snapshot_dir = std::env::var_os("LUMINANCE_SNAPSHOT").map(std::path::PathBuf::from);
    let every = std::env::var("LUMINANCE_SNAPSHOT_EVERY").ok().and_then(|s| s.parse::<f64>().ok()).unwrap_or(5.0);
    let mut snapshots_taken = 0u32;
    let mut last_snapshot = Instant::now();
    let window = ui.as_weak();
    let ready = video_ready.clone();

    ui.window().set_rendering_notifier(move |state, api| match state {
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
                    let window = window.clone();
                    ctx.set_update_callback(move || {
                        let _ = window.upgrade_in_event_loop(|ui| ui.window().request_redraw());
                    });
                    render_ctx = Some(ctx);
                    ready.set(true);
                    crate::app::timing("first frame / video ready");
                }
                Err(e) => eprintln!("mpv render context: {e}"),
            }
        }
        RenderingState::BeforeRendering => {
            if let (Some(ctx), Some(ui)) = (&render_ctx, window.upgrade()) {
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
            if let (Some(dir), Some(g), Some(ui)) = (&snapshot_dir, gl_fns, window.upgrade())
                && snapshots_taken < 12
                && last_snapshot.elapsed() >= Duration::from_secs_f64(every)
            {
                last_snapshot = Instant::now();
                snapshots_taken += 1;
                let size = ui.window().size();
                let path = dir.join(format!("frame{snapshots_taken}.ppm"));
                match g.write_ppm(size.width, size.height, &path) {
                    Ok(()) => eprintln!("snapshot: {}", path.display()),
                    Err(e) => eprintln!("snapshot: {e}"),
                }
            }
        }
        RenderingState::RenderingTeardown => {
            render_ctx = None;
            ready.set(false);
        }
        _ => {}
    })?;
    Ok(video_ready)
}
