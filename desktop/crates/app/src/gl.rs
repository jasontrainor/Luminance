//! The few raw OpenGL calls the app makes itself (mpv does its own GL work).

use std::ffi::{CStr, c_void};

const GL_FRAMEBUFFER_BINDING: u32 = 0x8CA6;
const GL_RGBA: u32 = 0x1908;
const GL_UNSIGNED_BYTE: u32 = 0x1401;

const GL_READ_FRAMEBUFFER: u32 = 0x8CA8;
const GL_DRAW_FRAMEBUFFER: u32 = 0x8CA9;
const GL_RENDERBUFFER: u32 = 0x8D41;
const GL_RGBA8: u32 = 0x8058;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
const GL_LINEAR: u32 = 0x2601;
const GL_SCISSOR_TEST: u32 = 0x0C11;
const GL_READ_FRAMEBUFFER_BINDING: u32 = 0x8CAA;

type GetIntegerv = unsafe extern "C" fn(pname: u32, data: *mut i32);
type ReadPixels = unsafe extern "C" fn(x: i32, y: i32, w: i32, h: i32, format: u32, ty: u32, data: *mut c_void);
type Gen = unsafe extern "C" fn(n: i32, ids: *mut u32);
type Bind = unsafe extern "C" fn(target: u32, id: u32);
type RenderbufferStorage = unsafe extern "C" fn(target: u32, format: u32, w: i32, h: i32);
type FramebufferRenderbuffer = unsafe extern "C" fn(target: u32, attachment: u32, rb_target: u32, rb: u32);
type BlitFramebuffer =
    unsafe extern "C" fn(sx0: i32, sy0: i32, sx1: i32, sy1: i32, dx0: i32, dy0: i32, dx1: i32, dy1: i32, mask: u32, filter: u32);
type IsEnabled = unsafe extern "C" fn(cap: u32) -> u8;
type Cap = unsafe extern "C" fn(cap: u32);

/// The calls for copying a small version of the picture (ambient light); all or none.
#[derive(Clone, Copy)]
struct Blit {
    gen_framebuffers: Gen,
    gen_renderbuffers: Gen,
    bind_framebuffer: Bind,
    bind_renderbuffer: Bind,
    renderbuffer_storage: RenderbufferStorage,
    framebuffer_renderbuffer: FramebufferRenderbuffer,
    blit_framebuffer: BlitFramebuffer,
    is_enabled: IsEnabled,
    enable: Cap,
    disable: Cap,
}

#[derive(Clone, Copy)]
pub struct Gl {
    get_integerv: GetIntegerv,
    read_pixels: ReadPixels,
    blit: Option<Blit>,
}

impl Gl {
    pub fn load(get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> Option<Self> {
        let gi = get_proc_address(c"glGetIntegerv");
        let rp = get_proc_address(c"glReadPixels");
        if gi.is_null() || rp.is_null() {
            return None;
        }
        let blit = (|| {
            macro_rules! f {
                ($name:literal, $ty:ty) => {{
                    let p = get_proc_address($name);
                    if p.is_null() {
                        return None;
                    }
                    // SAFETY: a non-null GL entry point with this signature.
                    unsafe { std::mem::transmute::<*const c_void, $ty>(p) }
                }};
            }
            Some(Blit {
                gen_framebuffers: f!(c"glGenFramebuffers", Gen),
                gen_renderbuffers: f!(c"glGenRenderbuffers", Gen),
                bind_framebuffer: f!(c"glBindFramebuffer", Bind),
                bind_renderbuffer: f!(c"glBindRenderbuffer", Bind),
                renderbuffer_storage: f!(c"glRenderbufferStorage", RenderbufferStorage),
                framebuffer_renderbuffer: f!(c"glFramebufferRenderbuffer", FramebufferRenderbuffer),
                blit_framebuffer: f!(c"glBlitFramebuffer", BlitFramebuffer),
                is_enabled: f!(c"glIsEnabled", IsEnabled),
                enable: f!(c"glEnable", Cap),
                disable: f!(c"glDisable", Cap),
            })
        })();
        // SAFETY: non-null pointers to the named GL entry points, which have these signatures.
        unsafe {
            Some(Self {
                get_integerv: std::mem::transmute::<*const c_void, GetIntegerv>(gi),
                read_pixels: std::mem::transmute::<*const c_void, ReadPixels>(rp),
                blit,
            })
        }
    }

    /// The framebuffer currently bound for drawing (0 = the window's back buffer).
    /// Must be called with the GL context current (inside a rendering notifier callback).
    pub fn current_framebuffer(&self) -> i32 {
        let mut fbo = 0;
        // SAFETY: the context is current inside the notifier; one i32 is written.
        unsafe { (self.get_integerv)(GL_FRAMEBUFFER_BINDING, &mut fbo) };
        fbo
    }

    /// Reads the bound framebuffer and writes it as a binary PPM, top row first.
    pub fn write_ppm(&self, width: u32, height: u32, path: &std::path::Path) -> std::io::Result<()> {
        let (w, h) = (width as usize, height as usize);
        let mut rgba = vec![0u8; w * h * 4];
        // SAFETY: buffer holds exactly w*h RGBA8 pixels; context is current.
        unsafe { (self.read_pixels)(0, 0, w as i32, h as i32, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_mut_ptr().cast()) };
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        out.reserve(w * h * 3);
        for row in (0..h).rev() {
            for px in rgba[row * w * 4..(row + 1) * w * 4].chunks_exact(4) {
                out.extend_from_slice(&px[..3]);
            }
        }
        std::fs::write(path, out)
    }
}

/// Copies a small version of the video for ambient light: the video area of the window's
/// framebuffer, scaled down on the GPU in two linear steps (one big step would skip most
/// pixels and flicker), then read back. Its framebuffers live as long as the GL context.
#[derive(Default)]
pub struct Grabber {
    /// (framebuffer, renderbuffer, size) for the middle and final steps.
    steps: [(u32, u32, (i32, i32)); 2],
}

impl Grabber {
    /// `src` is the video area in GL coordinates (x0, y0, x1, y1; y up) of framebuffer
    /// `from`. Returns RGB, top row first. Must run with the context current; leaves `from`
    /// bound for drawing and reading.
    pub fn grab(&mut self, gl: &Gl, from: i32, src: (i32, i32, i32, i32), width: i32, height: i32) -> Option<Vec<u8>> {
        let b = gl.blit?;
        let (sw, sh) = (src.2 - src.0, src.3 - src.1);
        if sw <= 0 || sh <= 0 || width <= 0 || height <= 0 {
            return None;
        }
        let mid = ((width * 4).min(sw), (height * 4).min(sh));
        // SAFETY (whole block): the context is current; ids come from glGen*; the buffer
        // holds exactly width × height RGBA8 pixels.
        unsafe {
            for (i, size) in [mid, (width, height)].into_iter().enumerate() {
                let step = &mut self.steps[i];
                if step.0 == 0 {
                    (b.gen_framebuffers)(1, &mut step.0);
                    (b.gen_renderbuffers)(1, &mut step.1);
                }
                if step.2 != size {
                    (b.bind_renderbuffer)(GL_RENDERBUFFER, step.1);
                    (b.renderbuffer_storage)(GL_RENDERBUFFER, GL_RGBA8, size.0, size.1);
                    (b.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, step.0);
                    (b.framebuffer_renderbuffer)(GL_DRAW_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, step.1);
                    step.2 = size;
                }
            }
            let scissor = (b.is_enabled)(GL_SCISSOR_TEST) != 0;
            if scissor {
                (b.disable)(GL_SCISSOR_TEST);
            }
            let mut read_before = 0;
            (gl.get_integerv)(GL_READ_FRAMEBUFFER_BINDING, &mut read_before);
            let [(mid_fb, _, _), (out_fb, _, _)] = self.steps;
            (b.bind_framebuffer)(GL_READ_FRAMEBUFFER, from as u32);
            (b.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, mid_fb);
            (b.blit_framebuffer)(src.0, src.1, src.2, src.3, 0, 0, mid.0, mid.1, GL_COLOR_BUFFER_BIT, GL_LINEAR);
            (b.bind_framebuffer)(GL_READ_FRAMEBUFFER, mid_fb);
            (b.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, out_fb);
            (b.blit_framebuffer)(0, 0, mid.0, mid.1, 0, 0, width, height, GL_COLOR_BUFFER_BIT, GL_LINEAR);
            (b.bind_framebuffer)(GL_READ_FRAMEBUFFER, out_fb);
            let (w, h) = (width as usize, height as usize);
            let mut rgba = vec![0u8; w * h * 4];
            (gl.read_pixels)(0, 0, width, height, GL_RGBA, GL_UNSIGNED_BYTE, rgba.as_mut_ptr().cast());
            (b.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, from as u32);
            (b.bind_framebuffer)(GL_READ_FRAMEBUFFER, read_before as u32);
            if scissor {
                (b.enable)(GL_SCISSOR_TEST);
            }
            let mut rgb = Vec::with_capacity(w * h * 3);
            for row in (0..h).rev() {
                for px in rgba[row * w * 4..(row + 1) * w * 4].chunks_exact(4) {
                    rgb.extend_from_slice(&px[..3]);
                }
            }
            Some(rgb)
        }
    }
}
