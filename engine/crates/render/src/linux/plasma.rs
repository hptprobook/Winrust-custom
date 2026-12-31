//! Vulkan can render offscreen even when Qt's nested Wayland compositor
//! accepts only wl_shm. Keep one readback buffer per output.
use std::cell::RefCell;
use std::time::Duration;

use crate::{GpuContext, RenderError, Result};
use frame_video::{ShmBuffers, ShmTarget, VideoError};

impl From<VideoError> for RenderError {
    fn from(err: VideoError) -> Self {
        Self::SurfaceCreation(err.to_string())
    }
}

pub(crate) struct PlasmaSurface {
    frames: RefCell<ShmBuffers>,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
    stride: u32,
}

impl PlasmaSurface {
    pub fn new(
        gpu: &GpuContext,
        target: ShmTarget,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<Self> {
        let device = gpu.device();
        let limits = device.limits();
        if width.max(height) > limits.max_texture_dimension_2d {
            return Err(RenderError::SurfaceCreation(
                "Plasma output exceeds GPU texture limit".into(),
            ));
        }
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let size = u64::from(stride) * u64::from(height);
        if size > limits.max_buffer_size {
            return Err(RenderError::SurfaceCreation(
                "Plasma output exceeds GPU buffer limit".into(),
            ));
        }
        let frames = RefCell::new(ShmBuffers::new(target, width, height)?);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Plasma wallpaper"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Plasma wallpaper readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(Self {
            frames,
            texture,
            view,
            readback,
            stride,
        })
    }

    pub fn resize(&mut self, gpu: &GpuContext, width: u32, height: u32) -> Result<()> {
        if (width, height) != (self.texture.width(), self.texture.height()) {
            *self = Self::new(
                gpu,
                self.frames.get_mut().target(),
                width,
                height,
                self.texture.format(),
            )?;
        }
        Ok(())
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.texture.format()
    }

    pub fn draw(
        &self,
        gpu: &GpuContext,
        draw: impl FnOnce(&wgpu::TextureView, u32, u32),
    ) -> Result<()> {
        self.frames.borrow_mut().present::<RenderError>(|canvas| {
            let extent = self.texture.size();
            draw(&self.view, extent.width, extent.height);
            let mut encoder = gpu.device().create_command_encoder(&Default::default());
            encoder.copy_texture_to_buffer(
                self.texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &self.readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(self.stride),
                        rows_per_image: None,
                    },
                },
                extent,
            );
            let submission_index = gpu.queue().submit([encoder.finish()]);
            let slice = self.readback.slice(..);
            slice.map_async(wgpu::MapMode::Read, |_| {});
            let result = (|| {
                gpu.device()
                    .poll(wgpu::PollType::Wait {
                        submission_index,
                        timeout: Some(Duration::from_secs(2)),
                    })
                    .map_err(|e| RenderError::Io(format!("Plasma GPU wait: {e}")))?;
                let pixels = slice
                    .get_mapped_range()
                    .map_err(|e| RenderError::Io(format!("Plasma readback: {e}")))?;
                let row = extent.width as usize * 4;
                if row == self.stride as usize {
                    canvas.copy_from_slice(&pixels);
                } else {
                    for (dst, src) in canvas
                        .chunks_exact_mut(row)
                        .zip(pixels.chunks_exact(self.stride as usize))
                    {
                        dst.copy_from_slice(&src[..row]);
                    }
                }
                Ok(())
            })();
            self.readback.unmap();
            result
        })?;
        Ok(())
    }
}
