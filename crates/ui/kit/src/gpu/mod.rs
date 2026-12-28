// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Native `wgpu` rendering primitives used by Haze's UI layer.

pub mod buffers;
pub mod context;
pub mod pipelines;
pub mod renderer;
pub mod shaders;
pub mod surface;
pub mod textures;

pub use buffers::{GlobalsUniform, RectInstance, TexInstance};
pub use context::{preferred_backends, AdapterDiagnostics, GpuContext};
pub use pipelines::PipelineManager;
pub use renderer::{DrawBatch, GpuRenderer, RenderStats};
pub use shaders::ShaderManager;
pub use surface::SurfaceManager;
pub use textures::{GpuTexture, TextureManager};
