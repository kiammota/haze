// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Haze Graphics Backend: centralizes frame scheduling, monitor refresh-rate sync,
//! incremental damage tracking, presentation, resource reuse, CPU/GPU work dispatch,
//! and lightweight frame telemetry for Haze.

pub mod damage;
#[cfg(any(target_os = "linux", test))]
pub mod linux_gpu;
pub mod metrics;
pub mod presentation;
pub mod resources;
pub mod scheduler;

use std::time::{Duration, Instant};

pub use damage::DamageTracker;
pub use metrics::{FrameMetrics, MetricsSnapshot};
pub use presentation::PresentationController;
pub use resources::{MemoryBreakdown, ResourceManager};
pub use scheduler::{FrameDecision, FrameScheduler};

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

    /// Releases excess scratch buffer capacities during idle periods.
    pub fn trim_idle_buffers(&mut self) {
        self.resources.trim_idle();
        self.damage.trim_idle();
    }

    /// Records completed frame timing into telemetry and scheduler state.
    pub fn finish_frame(&mut self, paint: Duration, present: Duration, now: Instant) {
        self.scheduler.end_frame(now);
        let (rects, pixels) = if self.damage.is_full() {
            (1, (self.resources.surface_bytes() / 4) as u64)
        } else {
            (self.damage.rect_count(), self.damage.total_pixels())
        };
        self.metrics
            .record_frame(paint, present, now, rects, pixels);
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
