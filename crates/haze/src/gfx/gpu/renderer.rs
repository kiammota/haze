//! Batched instanced 2D GPU renderer built on `wgpu`.

use std::ops::Range;

use super::buffers::{BufferManager, RectInstance, TexInstance};
use super::context::GpuContext;
use super::pipelines::PipelineManager;
use super::shaders::ShaderManager;
use super::surface::SurfaceManager;
use super::textures::TextureManager;

/// A scissor-clipped batch submitted inside a single render pass.
#[derive(Debug, Clone)]
pub enum DrawBatch {
    Rects { scissor: [u32; 4], range: Range<u32> },
    Tex { scissor: [u32; 4], texture_id: u64, range: Range<u32> },
}

/// Statistics collected during a single GPU render submission.
#[derive(Debug, Clone, Copy, Default)]
pub struct RenderStats {
    pub draw_calls: u32,
    pub batches: u32,
    pub rect_instances: u32,
    pub tex_instances: u32,
}

/// Native `wgpu` 2D renderer with persistent buffers, batching, and scissor rects.
pub struct GpuRenderer {
    pub ctx: GpuContext,
    pub surface: SurfaceManager,
    pub shaders: ShaderManager,
    pub pipelines: PipelineManager,
    pub buffers: BufferManager,
    pub textures: TextureManager,
    globals_bind_group: wgpu::BindGroup,
    rects: Vec<RectInstance>,
    tex_quads: Vec<TexInstance>,
    batches: Vec<DrawBatch>,
    pub last_stats: RenderStats,
}

impl GpuRenderer {
    pub fn new(ctx: GpuContext, raw_surface: wgpu::Surface<'static>, width: u32, height: u32) -> Self {
        let surface = SurfaceManager::new(raw_surface, &ctx.adapter, &ctx.device, width, height);
        let shaders = ShaderManager::new(&ctx.device);
        let pipelines = PipelineManager::new(&ctx.device, &shaders, surface.format);
        let buffers = BufferManager::new(&ctx.device);
        let textures = TextureManager::new(&ctx.device);
        let globals_bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("haze-globals-bg"),
            layout: &pipelines.globals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffers.globals_buffer.as_entire_binding() }],
        });

        Self {
            ctx,
            surface,
            shaders,
            pipelines,
            buffers,
            textures,
            globals_bind_group,
            rects: Vec::with_capacity(1024),
            tex_quads: Vec::with_capacity(256),
            batches: Vec::with_capacity(32),
            last_stats: RenderStats::default(),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.surface.resize(&self.ctx.device, width, height);
    }

    pub fn begin_frame(&mut self) {
        self.rects.clear();
        self.tex_quads.clear();
        self.batches.clear();
        self.last_stats = RenderStats::default();
    }

    /// Queues an SDF rounded rectangle instance, merging with the previous batch when possible.
    pub fn push_rect(&mut self, inst: RectInstance, scissor: [u32; 4]) {
        let idx = self.rects.len() as u32;
        self.rects.push(inst);
        if let Some(DrawBatch::Rects { scissor: s, range }) = self.batches.last_mut() {
            if *s == scissor {
                range.end = idx + 1;
                return;
            }
        }
        self.batches.push(DrawBatch::Rects { scissor, range: idx..(idx + 1) });
    }

    /// Queues a textured quad instance, merging with the previous batch when texture & scissor match.
    pub fn push_tex(&mut self, texture_id: u64, inst: TexInstance, scissor: [u32; 4]) {
        let idx = self.tex_quads.len() as u32;
        self.tex_quads.push(inst);
        if let Some(DrawBatch::Tex { scissor: s, texture_id: tid, range }) = self.batches.last_mut() {
            if *s == scissor && *tid == texture_id {
                range.end = idx + 1;
                return;
            }
        }
        self.batches.push(DrawBatch::Tex { scissor, texture_id, range: idx..(idx + 1) });
    }

    /// Uploads batched instance buffers and renders them in a single render pass.
    pub fn present(&mut self, clear: wgpu::Color) -> Result<RenderStats, wgpu::SurfaceError> {
        let frame = self.surface.surface.get_current_texture()?;
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());

        let w = self.surface.config.width;
        let h = self.surface.config.height;
        self.buffers.write_globals(&self.ctx.queue, w as f32, h as f32);
        self.buffers.upload_rects(&self.ctx.device, &self.ctx.queue, &self.rects);
        self.buffers.upload_tex(&self.ctx.device, &self.ctx.queue, &self.tex_quads);

        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("haze-frame-encoder") });

        let mut draw_calls = 0u32;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("haze-ui2d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);

            for batch in &self.batches {
                match batch {
                    DrawBatch::Rects { scissor: [x, y, sw, sh], range } => {
                        pass.set_scissor_rect(
                            (*x).min(w),
                            (*y).min(h),
                            (*sw).min(w.saturating_sub(*x)),
                            (*sh).min(h.saturating_sub(*y)),
                        );
                        pass.set_pipeline(&self.pipelines.rect_pipeline);
                        pass.set_vertex_buffer(0, self.buffers.rect_buffer.slice(..));
                        pass.draw(0..6, range.clone());
                        draw_calls += 1;
                    }
                    DrawBatch::Tex { scissor: [x, y, sw, sh], texture_id, range } => {
                        if let Some(tex) = self.textures.get(*texture_id) {
                            pass.set_scissor_rect(
                                (*x).min(w),
                                (*y).min(h),
                                (*sw).min(w.saturating_sub(*x)),
                                (*sh).min(h.saturating_sub(*y)),
                            );
                            pass.set_pipeline(&self.pipelines.tex_pipeline);
                            pass.set_bind_group(1, &tex.bind_group, &[]);
                            pass.set_vertex_buffer(0, self.buffers.tex_buffer.slice(..));
                            pass.draw(0..6, range.clone());
                            draw_calls += 1;
                        }
                    }
                }
            }
        }

        self.ctx.queue.submit(Some(encoder.finish()));
        frame.present();

        let stats = RenderStats {
            draw_calls,
            batches: self.batches.len() as u32,
            rect_instances: self.rects.len() as u32,
            tex_instances: self.tex_quads.len() as u32,
        };
        self.last_stats = stats;
        Ok(stats)
    }

    pub fn estimated_vram_bytes(&self) -> usize {
        self.surface.estimated_bytes() + self.buffers.estimated_bytes() + self.textures.estimated_bytes()
    }
}
