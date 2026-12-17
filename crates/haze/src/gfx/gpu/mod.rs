//! Native `wgpu` GPU rendering engine for Haze.
//!
//! Enable with `--features gpu` once `wgpu`, `bytemuck`, and `pollster` are resolved
//! into `Cargo.lock`. Falls back cleanly across OS-preferred backends (`DX12`/`Vulkan`/
//! `GL`/`Metal`) and reports errors so the shell can fall back to the CPU renderer.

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
