//! The few raw OpenGL calls the app makes itself (mpv does its own GL work).

use std::ffi::{CStr, c_void};

const GL_FRAMEBUFFER_BINDING: u32 = 0x8CA6;
const GL_RGBA: u32 = 0x1908;
const GL_UNSIGNED_BYTE: u32 = 0x1401;

type GetIntegerv = unsafe extern "C" fn(pname: u32, data: *mut i32);
type ReadPixels = unsafe extern "C" fn(x: i32, y: i32, w: i32, h: i32, format: u32, ty: u32, data: *mut c_void);

#[derive(Clone, Copy)]
pub struct Gl {
    get_integerv: GetIntegerv,
    read_pixels: ReadPixels,
}

impl Gl {
    pub fn load(get_proc_address: &dyn Fn(&CStr) -> *const c_void) -> Option<Self> {
        let gi = get_proc_address(c"glGetIntegerv");
        let rp = get_proc_address(c"glReadPixels");
        if gi.is_null() || rp.is_null() {
            return None;
        }
        // SAFETY: non-null pointers to the named GL entry points, which have these signatures.
        unsafe {
            Some(Self {
                get_integerv: std::mem::transmute::<*const c_void, GetIntegerv>(gi),
                read_pixels: std::mem::transmute::<*const c_void, ReadPixels>(rp),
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
