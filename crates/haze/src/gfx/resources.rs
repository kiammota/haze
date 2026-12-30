// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Resource reuse, subsystem surface/canvas/GPU memory accounting, and idle buffer trimming.

use super::damage::DeviceRect;

const BASELINE_PRESENT_RECTS: usize = 16;
const BASELINE_MOVED_AREAS: usize = 4;
const BASELINE_KEEP_AREAS: usize = 8;

/// Breakdown of runtime-owned graphics and surface memory by category.
/// Distinguishes CPU canvas buffers, softbuffer swapchain surfaces, GPU textures,
/// and detached window allocations.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemoryBreakdown {
    pub main_canvas_bytes: usize,
    pub main_surface_bytes: usize,
    pub gpu_texture_bytes: usize,
    pub detached_canvas_bytes: usize,
    pub detached_surface_bytes: usize,
    pub peak_tracked_bytes: usize,
    pub trim_count: u64,
}

impl MemoryBreakdown {
    pub fn total_cpu_bytes(&self) -> usize {
        self.main_canvas_bytes
            .saturating_add(self.main_surface_bytes)
            .saturating_add(self.detached_canvas_bytes)
            .saturating_add(self.detached_surface_bytes)
    }

    pub fn total_bytes(&self) -> usize {
        self.total_cpu_bytes()
            .saturating_add(self.gpu_texture_bytes)
    }
}

/// Manages reusable presentation buffers and tracks surface/canvas/GPU memory footprint
/// so hot frames avoid per-frame heap allocations and memory peaks remain observable.
#[derive(Debug)]
pub struct ResourceManager {
    pub present_rects: Vec<shell::surface::Rect>,
    pub moved_areas: Vec<DeviceRect>,
    pub keep_areas: Vec<(i32, i32, i32, i32)>,
    memory: MemoryBreakdown,
    memory_budget_bytes: usize,
    budget_warned: bool,
}

impl ResourceManager {
    /// Creates a manager with a default 256 MiB total tracked surface/canvas/GPU budget.
    pub fn new() -> Self {
        Self {
            present_rects: Vec::with_capacity(BASELINE_PRESENT_RECTS),
            moved_areas: Vec::with_capacity(BASELINE_MOVED_AREAS),
            keep_areas: Vec::with_capacity(BASELINE_KEEP_AREAS),
            memory: MemoryBreakdown::default(),
            memory_budget_bytes: 256 * 1024 * 1024,
            budget_warned: false,
        }
    }

    pub fn begin_present(&mut self) {
        self.present_rects.clear();
        self.moved_areas.clear();
    }

    pub fn record_surface_size(&mut self, width: u32, height: u32) {
        // XRGB8888 = 4 bytes per device pixel.
        self.memory.main_surface_bytes = rgba_bytes(width, height);
        self.update_peak_and_budget();
    }

    pub fn record_canvas_size(&mut self, width: u32, height: u32) {
        // tiny-skia Pixmap = RGBA8888 (4 bytes per pixel).
        self.memory.main_canvas_bytes = rgba_bytes(width, height);
        self.update_peak_and_budget();
    }

    #[cfg(any(target_os = "linux", test))]
    pub fn record_gpu_texture_size(&mut self, bytes: usize) {
        self.memory.gpu_texture_bytes = bytes;
        self.update_peak_and_budget();
    }

    pub fn record_detached_bytes(&mut self, canvas_bytes: usize, surface_bytes: usize) {
        self.memory.detached_canvas_bytes = canvas_bytes;
        self.memory.detached_surface_bytes = surface_bytes;
        self.update_peak_and_budget();
    }

    pub fn surface_bytes(&self) -> usize {
        if self.memory.gpu_texture_bytes > 0 {
            self.memory.gpu_texture_bytes
        } else {
            self.memory.main_surface_bytes
        }
    }

    pub fn breakdown(&self) -> MemoryBreakdown {
        self.memory
    }

    #[cfg(test)]
    pub fn within_budget(&self) -> bool {
        self.memory.total_bytes() <= self.memory_budget_bytes
    }

    /// Shrinks scratch presentation vectors back to baseline capacities during idle periods.
    pub fn trim_idle(&mut self) {
        self.present_rects.clear();
        self.moved_areas.clear();
        self.keep_areas.clear();
        if self.present_rects.capacity() > BASELINE_PRESENT_RECTS * 4 {
            self.present_rects.shrink_to(BASELINE_PRESENT_RECTS);
        }
        if self.moved_areas.capacity() > BASELINE_MOVED_AREAS * 4 {
            self.moved_areas.shrink_to(BASELINE_MOVED_AREAS);
        }
        if self.keep_areas.capacity() > BASELINE_KEEP_AREAS * 4 {
            self.keep_areas.shrink_to(BASELINE_KEEP_AREAS);
        }
        self.memory.trim_count = self.memory.trim_count.saturating_add(1);
    }

    fn update_peak_and_budget(&mut self) {
        let total = self.memory.total_bytes();
        if total > self.memory.peak_tracked_bytes {
            self.memory.peak_tracked_bytes = total;
        }
        if total > self.memory_budget_bytes {
            if !self.budget_warned {
                self.budget_warned = true;
                eprintln!(
                    "Haze graphics memory ({} bytes) exceeds its {} byte budget (canvas={} surface={} gpu={} detached={})",
                    total,
                    self.memory_budget_bytes,
                    self.memory.main_canvas_bytes,
                    self.memory.main_surface_bytes,
                    self.memory.gpu_texture_bytes,
                    self.memory.detached_canvas_bytes + self.memory.detached_surface_bytes
                );
            }
        } else {
            self.budget_warned = false;
        }
    }
}

pub fn rgba_bytes(width: u32, height: u32) -> usize {
    (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4)
}

impl Default for ResourceManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_subsystem_memory_peaks_and_idle_trims() {
        let mut mgr = ResourceManager::new();
        mgr.record_canvas_size(1920, 1080);
        mgr.record_surface_size(1920, 1080);
        mgr.record_detached_bytes(800 * 600 * 4, 800 * 600 * 4);
        let b = mgr.breakdown();
        assert_eq!(b.main_canvas_bytes, 1920 * 1080 * 4);
        assert_eq!(b.main_surface_bytes, 1920 * 1080 * 4);
        assert_eq!(b.peak_tracked_bytes, b.total_bytes());
        assert!(mgr.within_budget());

        mgr.record_detached_bytes(0, 0);
        assert!(mgr.breakdown().peak_tracked_bytes > mgr.breakdown().total_bytes());

        mgr.moved_areas = Vec::with_capacity(128);
        mgr.trim_idle();
        assert!(mgr.moved_areas.capacity() <= BASELINE_MOVED_AREAS * 4);
        assert_eq!(mgr.breakdown().trim_count, 1);
    }
}
