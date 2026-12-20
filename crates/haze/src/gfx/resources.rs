//! Resource reuse, surface memory tracking, and CPU/GPU work classification.

use super::damage::DeviceRect;

/// Manages reusable presentation buffers and tracks surface memory footprint
/// so hot frames avoid per-frame heap allocations.
#[derive(Debug)]
pub struct ResourceManager {
    pub present_rects: Vec<shell::surface::Rect>,
    pub moved_areas: Vec<DeviceRect>,
    pub keep_areas: Vec<(i32, i32, i32, i32)>,
    surface_bytes: usize,
    memory_budget_bytes: usize,
}

impl ResourceManager {
    /// Creates a manager with a default 256 MiB surface/cache budget.
    pub fn new() -> Self {
        Self {
            present_rects: Vec::with_capacity(16),
            moved_areas: Vec::with_capacity(4),
            keep_areas: Vec::with_capacity(8),
            surface_bytes: 0,
            memory_budget_bytes: 256 * 1024 * 1024,
        }
    }

    pub fn begin_present(&mut self) {
        self.present_rects.clear();
        self.moved_areas.clear();
    }

    pub fn record_surface_size(&mut self, width: u32, height: u32) {
        // XRGB8888 = 4 bytes per device pixel.
        let was_within_budget = self.within_budget();
        self.surface_bytes = (width as usize).saturating_mul(height as usize).saturating_mul(4);
        if was_within_budget && !self.within_budget() {
            eprintln!("Haze graphics surface exceeds its {} byte budget", self.memory_budget_bytes);
        }
    }

    pub fn surface_bytes(&self) -> usize {
        self.surface_bytes
    }

    pub fn within_budget(&self) -> bool {
        self.surface_bytes <= self.memory_budget_bytes
    }
}

impl Default for ResourceManager {
    fn default() -> Self {
        Self::new()
    }
}
