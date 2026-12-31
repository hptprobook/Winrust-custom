//! Present a hardware-rendered video frame to a compositor without DMA-BUF import.
//! OpenGL reads directly into a free wl_shm buffer. The host dispatches releases.

use crate::error::{Result, VideoError};
use smithay_client_toolkit::shm::{
    Shm,
    slot::{Buffer, SlotPool},
};
use std::ffi::c_void;
use wayland_client::{
    Proxy,
    protocol::{
        wl_shm::{Format, WlShm},
        wl_surface::WlSurface,
    },
};

pub type Target = (WlSurface, WlShm);

type ReadPixels = unsafe extern "system" fn(i32, i32, i32, i32, u32, u32, i32, *mut c_void);
const BUFFERS: usize = 3;
const GL_BGRA: u32 = 0x80e1;
const GL_UNSIGNED_BYTE: u32 = 0x1401;

fn render_error(err: impl std::fmt::Display) -> VideoError {
    VideoError::Render(format!("Plasma wallpaper buffers: {err}"))
}

pub(super) fn layout(width: u32, height: u32) -> Result<(i32, i32)> {
    let stride = width
        .checked_mul(4)
        .ok_or_else(|| render_error("stride overflow"))?;
    let len = stride
        .checked_mul(height)
        .ok_or_else(|| render_error("frame overflow"))?;
    // wl_shm_pool sizes and glReadnPixels' byte count are signed 32-bit.
    // SlotPool rounds each allocation up to a 64-byte boundary.
    const MAX_FRAME: usize = (i32::MAX as usize / BUFFERS) & !63;
    if len == 0 || len as usize > MAX_FRAME {
        return Err(render_error("invalid buffer dimensions"));
    }
    Ok((stride as i32, len as i32))
}

/// A bounded set of packed XRGB frames shared with the wallpaper compositor.
pub struct ShmBuffers {
    target: Target,
    pool: SlotPool,
    buffers: Vec<Buffer>,
    width: i32,
    height: i32,
    bytes: i32,
}

impl ShmBuffers {
    pub fn new(target: Target, width: u32, height: u32) -> Result<Self> {
        let (stride, bytes) = layout(width, height)?;
        let mut pool = SlotPool::new(
            (bytes as usize).next_multiple_of(64) * BUFFERS,
            &Shm::from(target.1.clone()),
        )
        .map_err(render_error)?;
        let mut buffers = Vec::with_capacity(BUFFERS);
        for _ in 0..BUFFERS {
            let (buffer, _) = pool
                .create_buffer(width as i32, height as i32, stride, Format::Xrgb8888)
                .map_err(render_error)?;
            buffers.push(buffer);
        }
        Ok(Self {
            target,
            pool,
            buffers,
            width: width as i32,
            height: height as i32,
            bytes,
        })
    }

    pub fn target(&self) -> Target {
        self.target.clone()
    }

    /// Never wait for a hidden desktop to release a buffer or grow the pool.
    pub fn present<E>(
        &mut self,
        write: impl FnOnce(&mut [u8]) -> std::result::Result<(), E>,
    ) -> std::result::Result<bool, E>
    where
        E: From<VideoError>,
    {
        let surface = &self.target.0;
        for buffer in &self.buffers {
            let Some(canvas) = buffer.canvas(&mut self.pool) else {
                continue;
            };
            write(canvas)?;
            buffer.attach_to(surface).map_err(render_error)?;
            surface.damage(0, 0, i32::MAX, i32::MAX);
            surface.commit();
            // The host also flushes on its next poll if the socket is busy.
            if let Some(backend) = surface.backend().upgrade() {
                let _ = backend.flush();
            }
            return Ok(true);
        }
        Ok(false)
    }
}

pub(super) struct Presenter {
    frames: ShmBuffers,
    read_pixels: ReadPixels,
}

impl Presenter {
    pub(super) fn new(
        target: Target,
        width: u32,
        height: u32,
        egl: &khronos_egl::DynamicInstance<khronos_egl::EGL1_5>,
    ) -> Result<Self> {
        let read = egl
            .get_proc_address("glReadnPixels")
            .ok_or_else(|| render_error("missing glReadnPixels"))?;
        // SAFETY: The offscreen context is desktop OpenGL 4.5 or newer.
        let read_pixels = unsafe { std::mem::transmute::<extern "system" fn(), ReadPixels>(read) };
        Ok(Self {
            frames: ShmBuffers::new(target, width, height)?,
            read_pixels,
        })
    }

    pub(super) fn target(&self) -> Target {
        self.frames.target()
    }

    pub(super) fn present(&mut self) -> Result<bool> {
        let (width, height, bytes) = (self.frames.width, self.frames.height, self.frames.bytes);
        self.frames.present(|canvas| {
            // SAFETY: mpv has returned with the pbuffer current and default GL pack
            // state. SCTK grants exclusive access until attach. The bounded read
            // writes at most width * height * 4 bytes, with row zero at the top
            // because the render call omitted the usual window Y flip.
            unsafe {
                (self.read_pixels)(
                    0,
                    0,
                    width,
                    height,
                    GL_BGRA,
                    GL_UNSIGNED_BYTE,
                    bytes,
                    canvas.as_mut_ptr().cast(),
                );
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_frames_fit_the_wayland_pool() {
        assert_eq!(layout(1920, 1200).unwrap(), (7680, 9_216_000));
        assert!(layout(0, 1).is_err());
        assert!(layout(u32::MAX, 1).is_err());
        assert!(layout(16384, 16384).is_err());
    }
}
