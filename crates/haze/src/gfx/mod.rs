//! Haze Graphics Backend: centralizes frame scheduling, monitor refresh-rate sync,
//! incremental damage tracking, presentation, resource reuse, CPU/GPU work dispatch,
//! and lightweight frame telemetry for Haze.

#[cfg(feature = "gpu")]
pub mod gpu;
pub mod damage;
pub mod metrics;
pub mod presentation;
pub mod resources;
pub mod scheduler;

use std::time::{Duration, Instant};

pub use damage::{DamageTracker, DeviceRect};
pub use metrics::{FrameMetrics, MetricsSnapshot};
pub use presentation::{BackendKind, PresentationController};
pub use resources::{ResourceManager, WorkDispatcher, WorkKind, WorkTarget};
pub use scheduler::{AnimationScheduler, FrameDecision, FrameScheduler};

/// Active rendering path selected by the Haze graphics backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendererKind {
    /// Hardware-accelerated `wgpu` rendering engine (`--features gpu`).
    Gpu,
    /// CPU rasterization via `tiny-skia` presented through `softbuffer`.
    CpuSoftbuffer,
}

/// Returns the compiled-in default renderer kind.
pub const fn compiled_renderer() -> RendererKind {
    if cfg!(feature = "gpu") {
        RendererKind::Gpu
    } else {
        RendererKind::CpuSoftbuffer
    }
}

/// Unified graphics backend owned by the Haze shell.
pub struct GraphicsBackend {
    pub scheduler: FrameScheduler,
    pub presenter: PresentationController,
    pub damage: DamageTracker,
    pub resources: ResourceManager,
    pub metrics: FrameMetrics,
}

impl GraphicsBackend {
    pub fn new(now: Instant) -> Self {
        Self {
            scheduler: FrameScheduler::new(now),
            presenter: PresentationController::new(),
            damage: DamageTracker::new(),
            resources: ResourceManager::new(),
            metrics: FrameMetrics::new(),
        }
    }

    /// Synchronizes target refresh rate when the window moves to another monitor.
    pub fn sync_monitor(&mut self, window: &winit::window::Window) -> bool {
        if let Some(mhz) = self.presenter.sync_monitor(window) {
            self.scheduler.set_refresh_rate_millihertz(mhz)
        } else {
            false
        }
    }

    /// Records completed frame timing into telemetry and scheduler state.
    pub fn finish_frame(&mut self, paint: Duration, present: Duration, now: Instant) {
        self.scheduler.end_frame(now);
        self.metrics.record_frame(
            paint,
            present,
            now,
            self.damage.rect_count(),
            self.damage.total_pixels(),
        );
    }

    /// Returns a lightweight telemetry snapshot without allocating.
    pub fn snapshot(&self) -> MetricsSnapshot {
        self.metrics.snapshot(
            self.scheduler.refresh_hz(),
            self.scheduler.missed_frames(),
            self.resources.surface_bytes(),
        )
    }
}
