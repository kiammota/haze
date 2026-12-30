// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Batched instanced 2D GPU renderer built on `wgpu`.

use std::ops::Range;

use super::buffers::{BufferManager, RectInstance, TexInstance};
use super::context::GpuContext;
use super::pipelines::PipelineManager;
use super::shaders::ShaderManager;
use super::surface::SurfaceManager;
use super::textures::TextureManager;
use crate::{DrawCommand, DrawList, Rect};

fn recover_surface_acquisition<T>(
    first: Result<T, wgpu::SurfaceError>,
    reconfigure: impl FnOnce(),
    retry: impl FnOnce() -> Result<T, wgpu::SurfaceError>,
) -> Result<T, wgpu::SurfaceError> {
    match first {
        Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
            reconfigure();
            retry()
        }
        result => result,
    }
}

fn color_rgba(color: theme::Color) -> [f32; 4] {
    [
        color.r as f32 / 255.0,
        color.g as f32 / 255.0,
        color.b as f32 / 255.0,
        color.a as f32 / 255.0,
    ]
}

fn device_rect(rect: Rect, scale: f32) -> [f32; 4] {
    [
        rect.x * scale,
        rect.y * scale,
        rect.w * scale,
        rect.h * scale,
    ]
}

fn device_scissor(rect: Rect, scale: f32) -> [u32; 4] {
    let x = (rect.x * scale).floor().max(0.0) as u32;
    let y = (rect.y * scale).floor().max(0.0) as u32;
    let right = (rect.right() * scale).ceil().max(0.0) as u32;
    let bottom = (rect.bottom() * scale).ceil().max(0.0) as u32;
    [x, y, right.saturating_sub(x), bottom.saturating_sub(y)]
}

/// A scissor-clipped batch submitted inside a single render pass.
#[derive(Debug, Clone)]
pub enum DrawBatch {
    Rects {
        scissor: [u32; 4],
        range: Range<u32>,
    },
    Tex {
        scissor: [u32; 4],
        texture_id: u64,
        range: Range<u32>,
    },
}

/// Statistics collected during a single GPU render submission.
#[derive(Debug, Clone, Copy, Default)]
pub struct RenderStats {
    pub draw_calls: u32,
    pub batches: u32,
    pub rect_instances: u32,
    pub tex_instances: u32,
}

/// Native `wgpu` UI renderer with persistent buffers, batching, and scissor rects.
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
    pub fn new(
        ctx: GpuContext,
        raw_surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Self {
        let surface = SurfaceManager::new(raw_surface, &ctx.adapter, &ctx.device, width, height);
        let shaders = ShaderManager::new(&ctx.device);
        let pipelines = PipelineManager::new(&ctx.device, &shaders, surface.format);
        let buffers = BufferManager::new(&ctx.device);
        let textures = TextureManager::new(&ctx.device);
        let globals_bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("haze-globals-bg"),
            layout: &pipelines.globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffers.globals_buffer.as_entire_binding(),
            }],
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
        self.textures.begin_glyph_frame();
        self.textures.begin_rasters();
        self.rects.clear();
        self.tex_quads.clear();
        self.batches.clear();
        self.last_stats = RenderStats::default();
    }

    /// Converts the backend-neutral UI draw list into reusable GPU instances.
    /// This is the integration boundary for real application widgets and panels.
    pub fn submit_draw_list(&mut self, list: &DrawList) {
        let text_glyphs = list
            .commands()
            .iter()
            .map(|command| match command {
                DrawCommand::TextRun(command) => command.run.glyphs.len(),
                _ => 0,
            })
            .sum::<usize>();
        self.rects.reserve(list.len());
        self.tex_quads
            .reserve(list.len().saturating_add(text_glyphs));
        self.batches.reserve(list.len().saturating_add(text_glyphs));
        let scale = list.frame().scale();
        for command in list.commands() {
            match command {
                DrawCommand::RoundedRect(command) => {
                    let rect = device_rect(command.rect, scale);
                    let scissor = device_scissor(command.clip, scale);
                    let border = command
                        .border
                        .map_or((0.0, [0.0, 0.0, 0.0, 0.0]), |border| {
                            (border.width * scale, color_rgba(border.color))
                        });
                    self.push_rect(
                        RectInstance {
                            rect,
                            fill: color_rgba(command.fill),
                            border_color: border.1,
                            gradient_bottom: command
                                .gradient_bottom
                                .map_or([0.0, 0.0, 0.0, 0.0], color_rgba),
                            params: [
                                command.radius * scale,
                                border.0,
                                command.opacity,
                                if command.gradient_bottom.is_some() {
                                    1.0
                                } else {
                                    0.0
                                },
                            ],
                        },
                        scissor,
                    );
                }
                DrawCommand::TextureQuad(command) => {
                    let rect = device_rect(command.rect, scale);
                    let scissor = device_scissor(command.clip, scale);
                    self.push_tex(
                        command.texture.raw(),
                        TexInstance {
                            rect,
                            uv: command.uv,
                            tint: color_rgba(command.tint),
                        },
                        scissor,
                    );
                }
                DrawCommand::Raster(command) => {
                    let scissor = device_scissor(command.clip, scale);
                    if let Some(id) = self.textures.raster_texture(
                        &self.ctx.device,
                        &self.ctx.queue,
                        &self.pipelines.texture_layout,
                        command,
                    ) {
                        self.push_tex(
                            id,
                            TexInstance {
                                rect: device_rect(command.rect, scale),
                                uv: [0.0, 0.0, 1.0, 1.0],
                                tint: [1.0; 4],
                            },
                            scissor,
                        );
                    } else {
                        // Preserve painter order and clipping when the GPU cache
                        // is full or the device cannot represent this texture.
                        let dx = command.rect.w / command.width as f32;
                        let dy = command.rect.h / command.height as f32;
                        for (y, row) in command
                            .pixels
                            .chunks_exact(command.width as usize)
                            .enumerate()
                        {
                            let mut x = 0;
                            while x < row.len() {
                                let color = row[x];
                                let mut end = x + 1;
                                while end < row.len() && row[end] == color {
                                    end += 1;
                                }
                                let rect = Rect::new(
                                    command.rect.x + x as f32 * dx,
                                    command.rect.y + y as f32 * dy,
                                    (end - x) as f32 * dx,
                                    dy,
                                );
                                self.push_rect(
                                    RectInstance {
                                        rect: device_rect(rect, scale),
                                        fill: color_rgba(theme::Color::rgb(color)),
                                        border_color: [0.0; 4],
                                        gradient_bottom: [0.0; 4],
                                        params: [0.0, 0.0, 1.0, 0.0],
                                    },
                                    scissor,
                                );
                                x = end;
                            }
                        }
                    }
                }
                DrawCommand::TextRun(command) => {
                    let scissor = device_scissor(command.clip, scale);
                    let mut pen = 0.0f32;
                    for glyph in &command.run.glyphs {
                        let Some((texture_id, uv)) = self.textures.glyph_uv(
                            &self.ctx.device,
                            &self.ctx.queue,
                            &self.pipelines.texture_layout,
                            glyph.key,
                            (glyph.width, glyph.height),
                            &glyph.coverage,
                        ) else {
                            pen += glyph.advance;
                            continue;
                        };
                        let gx = pen.round() + glyph.xmin as f32;
                        let gy =
                            command.run.ascent as f32 - glyph.ymin as f32 - glyph.height as f32;
                        let (logical_x, logical_y, width, height) = if command.vertical {
                            (
                                command.x + gy / scale,
                                command.y - gx / scale,
                                glyph.height as f32 / scale,
                                glyph.width as f32 / scale,
                            )
                        } else {
                            (
                                command.x + gx / scale,
                                command.y + gy / scale,
                                glyph.width as f32 / scale,
                                glyph.height as f32 / scale,
                            )
                        };
                        let rect = [
                            logical_x * scale,
                            logical_y * scale,
                            width * scale,
                            height * scale,
                        ];
                        self.push_tex(
                            texture_id,
                            TexInstance {
                                rect,
                                uv,
                                tint: color_rgba(command.color),
                            },
                            scissor,
                        );
                        pen += glyph.advance;
                    }
                }
            }
        }
    }

    /// Queues an SDF rounded rectangle instance, merging with the previous batch when possible.
    pub fn push_rect(&mut self, inst: RectInstance, scissor: [u32; 4]) {
        let idx = self.rects.len() as u32;
        self.rects.push(inst);
        if let Some(DrawBatch::Rects { scissor: s, range }) = self.batches.last_mut()
            && *s == scissor
        {
            range.end = idx + 1;
            return;
        }
        self.batches.push(DrawBatch::Rects {
            scissor,
            range: idx..(idx + 1),
        });
    }

    /// Queues a textured quad instance, merging with the previous batch when texture & scissor match.
    pub fn push_tex(&mut self, texture_id: u64, inst: TexInstance, scissor: [u32; 4]) {
        let idx = self.tex_quads.len() as u32;
        self.tex_quads.push(inst);
        if let Some(DrawBatch::Tex {
            scissor: s,
            texture_id: tid,
            range,
        }) = self.batches.last_mut()
            && *s == scissor
            && *tid == texture_id
        {
            range.end = idx + 1;
            return;
        }
        self.batches.push(DrawBatch::Tex {
            scissor,
            texture_id,
            range: idx..(idx + 1),
        });
    }

    /// Uploads batched instance buffers and renders them in a single render pass.
    pub fn present(&mut self, clear: wgpu::Color) -> Result<RenderStats, wgpu::SurfaceError> {
        let frame = recover_surface_acquisition(
            self.surface.surface.get_current_texture(),
            || self.surface.reconfigure(&self.ctx.device),
            || self.surface.surface.get_current_texture(),
        )?;
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let w = self.surface.config.width;
        let h = self.surface.config.height;
        self.buffers
            .write_globals(&self.ctx.queue, w as f32, h as f32);
        self.buffers
            .upload_rects(&self.ctx.device, &self.ctx.queue, &self.rects);
        self.buffers
            .upload_tex(&self.ctx.device, &self.ctx.queue, &self.tex_quads);

        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("haze-frame-encoder"),
            });

        let mut draw_calls = 0u32;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("haze-ui2d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_bind_group(0, &self.globals_bind_group, &[]);

            for batch in &self.batches {
                match batch {
                    DrawBatch::Rects {
                        scissor: [x, y, sw, sh],
                        range,
                    } => {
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
                    DrawBatch::Tex {
                        scissor: [x, y, sw, sh],
                        texture_id,
                        range,
                    } => {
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
        self.surface.estimated_bytes()
            + self.buffers.estimated_bytes()
            + self.textures.estimated_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn reconfigures_and_retries_once_for_lost_or_outdated_surfaces() {
        for error in [wgpu::SurfaceError::Lost, wgpu::SurfaceError::Outdated] {
            let reconfigured = Cell::new(false);
            let retries = Cell::new(0);
            let frame = recover_surface_acquisition(
                Err(error),
                || reconfigured.set(true),
                || {
                    retries.set(retries.get() + 1);
                    Ok(())
                },
            );

            assert!(frame.is_ok());
            assert!(reconfigured.get());
            assert_eq!(retries.get(), 1);
        }
    }

    #[test]
    fn propagates_nonrecoverable_and_retry_errors() {
        let timeout: Result<(), _> = recover_surface_acquisition(
            Err(wgpu::SurfaceError::Timeout),
            || panic!("timeout must not reconfigure the surface"),
            || panic!("timeout must not retry surface acquisition"),
        );
        assert!(matches!(timeout, Err(wgpu::SurfaceError::Timeout)));

        let reconfigured = Cell::new(false);
        let retry: Result<(), _> = recover_surface_acquisition(
            Err(wgpu::SurfaceError::Lost),
            || reconfigured.set(true),
            || Err(wgpu::SurfaceError::Outdated),
        );
        assert!(reconfigured.get());
        assert!(matches!(retry, Err(wgpu::SurfaceError::Outdated)));
    }
}
