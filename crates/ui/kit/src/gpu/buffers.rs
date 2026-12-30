// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Persistent GPU buffer management for instanced UI rendering.

use bytemuck::{Pod, Zeroable};

/// Uniforms uploaded once per frame.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct GlobalsUniform {
    pub viewport: [f32; 2],
    pub _pad: [f32; 2],
}

/// GPU instance data for an SDF rounded rectangle.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct RectInstance {
    pub rect: [f32; 4],
    pub fill: [f32; 4],
    pub border_color: [f32; 4],
    pub gradient_bottom: [f32; 4],
    pub params: [f32; 4], // radius, border_width, opacity, _pad
}

/// GPU instance data for a textured quad.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct TexInstance {
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub tint: [f32; 4],
}

/// Owns persistent resizable instance buffers and the frame globals uniform buffer.
pub struct BufferManager {
    pub globals_buffer: wgpu::Buffer,
    pub rect_buffer: wgpu::Buffer,
    rect_capacity: usize,
    pub tex_buffer: wgpu::Buffer,
    tex_capacity: usize,
}

impl BufferManager {
    pub fn new(device: &wgpu::Device) -> Self {
        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("haze-globals-uniform"),
            size: std::mem::size_of::<GlobalsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let rect_capacity = 2048;
        let rect_buffer = Self::alloc_instance_buffer(
            device,
            "haze-rect-instances",
            rect_capacity,
            std::mem::size_of::<RectInstance>(),
        );

        let tex_capacity = 512;
        let tex_buffer = Self::alloc_instance_buffer(
            device,
            "haze-tex-instances",
            tex_capacity,
            std::mem::size_of::<TexInstance>(),
        );

        Self {
            globals_buffer,
            rect_buffer,
            rect_capacity,
            tex_buffer,
            tex_capacity,
        }
    }

    fn alloc_instance_buffer(
        device: &wgpu::Device,
        label: &str,
        count: usize,
        elem_size: usize,
    ) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (count.max(1) * elem_size) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub fn write_globals(&self, queue: &wgpu::Queue, width: f32, height: f32) {
        let u = GlobalsUniform {
            viewport: [width, height],
            _pad: [0.0, 0.0],
        };
        queue.write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&u));
    }

    pub fn upload_rects(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rects: &[RectInstance],
    ) {
        if rects.is_empty() {
            return;
        }
        if rects.len() > self.rect_capacity {
            self.rect_capacity = rects.len().next_power_of_two();
            self.rect_buffer = Self::alloc_instance_buffer(
                device,
                "haze-rect-instances",
                self.rect_capacity,
                std::mem::size_of::<RectInstance>(),
            );
        }
        queue.write_buffer(&self.rect_buffer, 0, bytemuck::cast_slice(rects));
    }

    pub fn upload_tex(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        quads: &[TexInstance],
    ) {
        if quads.is_empty() {
            return;
        }
        if quads.len() > self.tex_capacity {
            self.tex_capacity = quads.len().next_power_of_two();
            self.tex_buffer = Self::alloc_instance_buffer(
                device,
                "haze-tex-instances",
                self.tex_capacity,
                std::mem::size_of::<TexInstance>(),
            );
        }
        queue.write_buffer(&self.tex_buffer, 0, bytemuck::cast_slice(quads));
    }

    pub fn estimated_bytes(&self) -> usize {
        std::mem::size_of::<GlobalsUniform>()
            + self.rect_capacity * std::mem::size_of::<RectInstance>()
            + self.tex_capacity * std::mem::size_of::<TexInstance>()
    }
}
