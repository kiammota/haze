// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! GPU presentation for the existing CPU-rasterized canvas. The texture survives frames so
//! damaged regions and scroll blits can be uploaded independently.

use std::num::NonZeroU32;
use std::rc::Rc;

use ui::Canvas;
use ui::gpu::GpuContext;
use winit::window::Window;

const SHADER: &str = r#"
@group(0) @binding(0) var image: texture_2d<f32>;
@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}
fn linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4)),
                  c / 12.92, c <= vec3<f32>(0.04045));
}
@fragment fn srgb(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(linear(textureLoad(image, vec2<i32>(p.xy), 0).rgb), 1.0);
}
@fragment fn raw(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(image, vec2<i32>(p.xy), 0).rgb, 1.0);
}
"#;

/// Outcome of attempting to present a frame through [`LinuxGpu`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentOutcome {
    /// The frame was submitted and presented to the swapchain.
    Presented,
    /// Swapchain acquisition timed out (for example, while a Wayland compositor suspends
    /// `wl_surface.frame` callbacks on an inactive workspace). The backing canvas texture
    /// already holds the latest pixels and GPU presentation remains active.
    Skipped,
}

/// Selects a swapchain presentation mode that avoids blocking the main event loop when a Wayland
/// compositor (such as Hyprland) suspends frame callbacks for windows on hidden workspaces.
///
/// - On Wayland, compositors present atomically (no tearing unless explicitly requested), so
///   `Mailbox` and `Immediate` both avoid `VK_PRESENT_MODE_FIFO_KHR` acquisition stalls while
///   Haze's `FrameScheduler` paces frames to the monitor refresh rate.
/// - On X11/other backends, prefer tear-free `Mailbox` before falling back to `Fifo`.
pub(crate) fn select_present_mode(
    modes: &[wgpu::PresentMode],
    is_wayland: bool,
) -> wgpu::PresentMode {
    if modes.contains(&wgpu::PresentMode::Mailbox) {
        wgpu::PresentMode::Mailbox
    } else if is_wayland && modes.contains(&wgpu::PresentMode::Immediate) {
        wgpu::PresentMode::Immediate
    } else if modes.contains(&wgpu::PresentMode::Fifo) {
        wgpu::PresentMode::Fifo
    } else {
        modes.first().copied().unwrap_or(wgpu::PresentMode::Fifo)
    }
}

pub struct LinuxGpu {
    surface: wgpu::Surface<'static>,
    ctx: GpuContext,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    texture: wgpu::Texture,
    binding: wgpu::BindGroup,
    inset: Option<(u32, u32, u32, u32)>,
    // The raw window handles used by GpuContext::init remain valid for the surface's lifetime.
    _window: Rc<Window>,
}

fn image(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    w: u32,
    h: u32,
) -> (wgpu::Texture, wgpu::BindGroup) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Haze canvas"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Haze canvas binding"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(&view),
        }],
    });
    (texture, binding)
}

impl LinuxGpu {
    pub fn new(window: Rc<Window>) -> Result<Self, String> {
        let (ctx, surface) = GpuContext::init_hardware(&window)?;
        if ctx.adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return Err("Only a software GPU adapter is available".into());
        }
        let caps = surface.get_capabilities(&ctx.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .ok_or("No supported surface format")?;
        let alpha_mode = *caps
            .alpha_modes
            .first()
            .ok_or("No supported surface alpha mode")?;
        let is_wayland = shell::display::backend(&window) == shell::display::Backend::Wayland;
        let present_mode = select_present_mode(&caps.present_modes, is_wayland);
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&ctx.device, &config);
        let layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Haze canvas layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }],
            });
        let pipeline_layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Haze canvas pipeline layout"),
                bind_group_layouts: &[&layout],
                push_constant_ranges: &[],
            });
        let shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Haze canvas shader"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
        let pipeline = ctx
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Haze canvas pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(if format.is_srgb() { "srgb" } else { "raw" }),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            });
        let (texture, binding) = image(&ctx.device, &layout, config.width, config.height);
        eprintln!(
            "Haze graphics: {} ({})",
            ctx.diagnostics.backend, ctx.diagnostics.name
        );
        Ok(Self {
            surface,
            ctx,
            config,
            pipeline,
            layout,
            texture,
            binding,
            inset: None,
            _window: window,
        })
    }

    /// Size in bytes of the backing GPU canvas texture (`Rgba8Unorm`).
    pub fn texture_bytes(&self) -> usize {
        (self.config.width as usize)
            .saturating_mul(self.config.height as usize)
            .saturating_mul(4)
    }

    fn upload(
        &self,
        bytes: &[u8],
        (x, y, w, h): (usize, usize, usize, usize),
        stride: usize,
        off: (usize, usize),
    ) {
        if w == 0 || h == 0 {
            return;
        }
        let start = (y * stride + x) * 4;
        let end = start + ((h - 1) * stride + w) * 4;
        let Some(data) = bytes.get(start..end) else {
            return;
        };
        self.ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: (x + off.0) as u32,
                    y: (y + off.1) as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some((stride * 4) as u32),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: w as u32,
                height: h as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn present(
        &mut self,
        canvas: &Canvas,
        w: NonZeroU32,
        h: NonZeroU32,
        off: (usize, usize),
        inset: (u32, u32, u32, u32),
        damage: &Option<Option<Vec<ui::Rect>>>,
        moved: &[::app::app::Moved],
        border: impl FnOnce(&mut [u32], usize, usize, (u32, u32, u32, u32)),
    ) -> Result<PresentOutcome, String> {
        let (w, h) = (w.get(), h.get());
        let reset = self.config.width != w || self.config.height != h || self.inset != Some(inset);
        if reset {
            self.config.width = w;
            self.config.height = h;
            self.surface.configure(&self.ctx.device, &self.config);
            (self.texture, self.binding) = image(&self.ctx.device, &self.layout, w, h);
            // Only allocate and upload a border frame when a client-side border actually exists.
            // On Linux `inset` is (0, 0, 0, 0), so skipping this avoids allocating ~2 × W × H × 4 bytes
            // (up to 66 MiB at 4K) and a redundant full-frame texture upload on every resize event.
            if inset != (0, 0, 0, 0) {
                let mut pixels = vec![0u32; w as usize * h as usize];
                border(&mut pixels, w as usize, h as usize, inset);
                let mut bytes = Vec::with_capacity(pixels.len() * 4);
                for p in pixels {
                    bytes.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
                }
                self.upload(&bytes, (0, 0, w as usize, h as usize), w as usize, (0, 0));
            }
            self.inset = Some(inset);
        }
        let stride = canvas.pixmap.width() as usize;
        let bytes = canvas.pixmap.data();
        if reset || matches!(damage, Some(None)) {
            self.upload(
                bytes,
                (0, 0, stride, canvas.pixmap.height() as usize),
                stride,
                off,
            );
        } else if let Some(Some(rects)) = damage {
            for r in rects.iter().copied().chain(moved.iter().map(|m| m.area)) {
                let (x, y, w, h) = canvas.device_rect(r);
                self.upload(bytes, (x, y, w, h), stride, off);
            }
        }
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.ctx.device, &self.config);
                match self.surface.get_current_texture() {
                    Ok(frame) => frame,
                    Err(wgpu::SurfaceError::Timeout) => return Ok(PresentOutcome::Skipped),
                    Err(e) => return Err(e.to_string()),
                }
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(PresentOutcome::Skipped),
            Err(e) => return Err(e.to_string()),
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.ctx.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Haze presentation"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.binding, &[]);
            pass.draw(0..3, 0..1);
        }
        self.ctx.queue.submit(Some(encoder.finish()));
        frame.present();
        Ok(PresentOutcome::Presented)
    }
}

#[cfg(test)]
mod tests {
    use super::select_present_mode;

    #[test]
    fn presentation_shader_validates() {
        let module = naga::front::wgsl::parse_str(super::SHADER).expect("valid WGSL");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("valid presentation shader");
    }

    #[test]
    fn wayland_prefers_non_blocking_present_modes_over_fifo() {
        use wgpu::PresentMode::*;
        assert_eq!(
            select_present_mode(&[Fifo, Mailbox, Immediate], true),
            Mailbox
        );
        assert_eq!(select_present_mode(&[Fifo, Immediate], true), Immediate);
        assert_eq!(select_present_mode(&[Fifo], true), Fifo);
    }

    #[test]
    fn x11_prefers_mailbox_and_keeps_fifo_over_tearing_immediate() {
        use wgpu::PresentMode::*;
        assert_eq!(
            select_present_mode(&[Fifo, Mailbox, Immediate], false),
            Mailbox
        );
        assert_eq!(select_present_mode(&[Fifo, Immediate], false), Fifo);
    }
}
