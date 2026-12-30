// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! UI GPU adapter discovery, backend prioritization, and device initialization.

use winit::window::Window;

/// Adapter diagnostic metadata exposed to Haze diagnostics.
#[derive(Debug, Clone)]
pub struct AdapterDiagnostics {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    pub driver_info: String,
}

/// Core `wgpu` runtime objects owned by the UI renderer.
pub struct GpuContext {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub backend: wgpu::Backend,
    pub diagnostics: AdapterDiagnostics,
}

/// Returns the preferred backend priority order for the current OS.
pub fn preferred_backends() -> Vec<wgpu::Backend> {
    #[cfg(target_os = "windows")]
    {
        vec![
            wgpu::Backend::Dx12,
            wgpu::Backend::Vulkan,
            wgpu::Backend::Gl,
        ]
    }
    #[cfg(target_os = "linux")]
    {
        vec![wgpu::Backend::Vulkan, wgpu::Backend::Gl]
    }
    #[cfg(target_os = "macos")]
    {
        vec![wgpu::Backend::Metal, wgpu::Backend::Vulkan]
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        vec![wgpu::Backend::Vulkan, wgpu::Backend::Gl]
    }
}

fn parse_backend_env(val: &str) -> Option<wgpu::Backend> {
    match val.trim().to_ascii_lowercase().as_str() {
        "dx12" | "d3d12" | "directx12" => Some(wgpu::Backend::Dx12),
        "vulkan" | "vk" => Some(wgpu::Backend::Vulkan),
        "gl" | "opengl" | "gles" => Some(wgpu::Backend::Gl),
        "metal" | "mtl" => Some(wgpu::Backend::Metal),
        _ => None,
    }
}

fn device_type_score(dt: wgpu::DeviceType) -> u32 {
    match dt {
        wgpu::DeviceType::DiscreteGpu => 4,
        wgpu::DeviceType::IntegratedGpu => 3,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Cpu => 1,
        wgpu::DeviceType::Other => 0,
    }
}

fn backend_name(b: wgpu::Backend) -> &'static str {
    match b {
        wgpu::Backend::Dx12 => "DirectX 12",
        wgpu::Backend::Vulkan => "Vulkan",
        wgpu::Backend::Metal => "Metal",
        wgpu::Backend::Gl => "OpenGL",
        wgpu::Backend::BrowserWebGpu => "WebGPU",
        wgpu::Backend::Noop => "Noop",
    }
}

fn device_type_name(dt: wgpu::DeviceType) -> &'static str {
    match dt {
        wgpu::DeviceType::DiscreteGpu => "Discrete GPU",
        wgpu::DeviceType::IntegratedGpu => "Integrated GPU",
        wgpu::DeviceType::VirtualGpu => "Virtual GPU",
        wgpu::DeviceType::Cpu => "CPU Software",
        wgpu::DeviceType::Other => "Other",
    }
}

impl GpuContext {
    /// Initializes `wgpu` for the given window, honoring `HAZE_GPU_BACKEND` and
    /// `HAZE_GPU_ADAPTER` overrides and falling back through OS-preferred backends.
    /// Returns `(GpuContext, wgpu::Surface<'static>)` on success, or an error log.
    pub fn init(window: &Window) -> Result<(Self, wgpu::Surface<'static>), String> {
        Self::init_with_policy(window, false)
    }

    /// Select a hardware adapter, trying the next backend when only software is available.
    pub fn init_hardware(window: &Window) -> Result<(Self, wgpu::Surface<'static>), String> {
        Self::init_with_policy(window, true)
    }

    fn init_with_policy(
        window: &Window,
        hardware_only: bool,
    ) -> Result<(Self, wgpu::Surface<'static>), String> {
        let mut backends = preferred_backends();
        if let Ok(env) = std::env::var("HAZE_GPU_BACKEND")
            && let Some(forced) = parse_backend_env(&env)
        {
            backends.retain(|backend| *backend != forced);
            backends.insert(0, forced);
        }
        let adapter_filter = std::env::var("HAZE_GPU_ADAPTER")
            .ok()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        let mut errors = Vec::new();
        for backend in backends {
            let desc = wgpu::InstanceDescriptor {
                backends: wgpu::Backends::from(backend),
                ..Default::default()
            };
            let instance = wgpu::Instance::new(&desc);
            let target = match unsafe { wgpu::SurfaceTargetUnsafe::from_window(window) } {
                Ok(target) => target,
                Err(e) => {
                    errors.push(format!(
                        "{}: window handle error: {e}",
                        backend_name(backend)
                    ));
                    continue;
                }
            };
            let surface = match unsafe { instance.create_surface_unsafe(target) } {
                Ok(s) => s,
                Err(e) => {
                    errors.push(format!("{}: surface error: {e}", backend_name(backend)));
                    continue;
                }
            };

            let mut candidates: Vec<_> = instance
                .enumerate_adapters(wgpu::Backends::from(backend))
                .into_iter()
                .filter(|a| a.is_surface_supported(&surface))
                .filter(|a| !hardware_only || a.get_info().device_type != wgpu::DeviceType::Cpu)
                .filter(|a| {
                    adapter_filter
                        .as_deref()
                        .is_none_or(|f| a.get_info().name.to_ascii_lowercase().contains(f))
                })
                .collect();

            candidates
                .sort_by_key(|a| std::cmp::Reverse(device_type_score(a.get_info().device_type)));

            let adapter = match candidates.into_iter().next() {
                Some(a) => a,
                None => {
                    errors.push(format!("{}: no compatible adapter", backend_name(backend)));
                    continue;
                }
            };

            let info = adapter.get_info();
            let device_desc = wgpu::DeviceDescriptor {
                label: Some("haze-ui-gpu-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            };
            let (device, queue) = match pollster::block_on(adapter.request_device(&device_desc)) {
                Ok(pair) => pair,
                Err(e) => {
                    errors.push(format!(
                        "{} ({}): request_device failed: {e}",
                        backend_name(backend),
                        info.name
                    ));
                    continue;
                }
            };

            let diagnostics = AdapterDiagnostics {
                name: info.name,
                vendor: info.vendor,
                device: info.device,
                backend: backend_name(info.backend).to_string(),
                device_type: device_type_name(info.device_type).to_string(),
                driver: info.driver,
                driver_info: info.driver_info,
            };

            return Ok((
                Self {
                    instance,
                    adapter,
                    device,
                    queue,
                    backend: info.backend,
                    diagnostics,
                },
                surface,
            ));
        }

        Err(format!(
            "No wgpu backend initialized: {}",
            errors.join(" | ")
        ))
    }
}
