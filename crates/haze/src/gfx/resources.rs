//! Resource reuse, surface memory tracking, and CPU/GPU work classification.

use super::damage::DeviceRect;

/// Execution target selected by [`WorkDispatcher`] to avoid costly CPU<->GPU churn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkTarget {
    /// State, event handling, hit-testing, audio IPC, and layout stay on CPU.
    Cpu,
    /// Parallelizable operations that benefit from a hardware GPU backend once active.
    GpuPreferred,
}

/// Categories of UI work submitted by Haze.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkKind {
    StateUpdate,
    InputEvent,
    Layout,
    TextShaping,
    LayerComposite,
    TransformScale,
    OpacityBlend,
    VisualEffect,
    ImageBlit,
    SurfacePresent,
}

/// Classifies Haze UI operations between CPU and GPU execution targets.
pub struct WorkDispatcher;

impl WorkDispatcher {
    pub const fn target(kind: WorkKind) -> WorkTarget {
        match kind {
            WorkKind::StateUpdate
            | WorkKind::InputEvent
            | WorkKind::Layout
            | WorkKind::TextShaping => WorkTarget::Cpu,
            WorkKind::LayerComposite
            | WorkKind::TransformScale
            | WorkKind::OpacityBlend
            | WorkKind::VisualEffect
            | WorkKind::ImageBlit
            | WorkKind::SurfacePresent => WorkTarget::GpuPreferred,
        }
    }
}

/// Manages reusable presentation buffers and tracks surface memory footprint
/// so hot frames avoid per-frame heap allocations.
#[derive(Debug)]
pub struct ResourceManager {
    pub present_rects: Vec<softbuffer::Rect>,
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
        self.surface_bytes = (width as usize)
            .saturating_mul(height as usize)
            .saturating_mul(4);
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
