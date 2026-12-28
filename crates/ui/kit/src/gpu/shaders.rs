// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! WGSL shader module loading for UI rendering.

pub struct ShaderManager {
    pub ui2d: wgpu::ShaderModule,
}

impl ShaderManager {
    pub fn new(device: &wgpu::Device) -> Self {
        let ui2d = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("haze-ui2d-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ui2d.wgsl").into()),
        });
        Self { ui2d }
    }
}
