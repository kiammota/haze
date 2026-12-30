// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Platform-neutral geometry reported by the native window shell.
//!
//! The shell (winit / the native window system) translates platform events into this snapshot. The application and
//! its views never need to know whether the window is Wayland, X11 or Win32. A Wayland toplevel intentionally has no
//! globally observable position: `position` is `None` there, while its size and scale remain available.

/// Window backend selected by the native window handle at runtime.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowSystem {
    Wayland,
    X11,
    Windows,
    MacOS,
    #[default]
    Unknown,
}

/// Kind of native change delivered to the application.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowChange {
    #[default]
    Initial,
    Resized,
    Moved,
    ScaleFactorChanged,
    FocusChanged,
    StateChanged,
}

/// A complete, OS-independent snapshot of the main window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowMetrics {
    pub system: WindowSystem,
    /// Full client area in physical pixels.
    pub window_size_px: (u32, u32),
    /// Area available to the app canvas after any app-managed insets, in physical pixels.
    pub canvas_size_px: (u32, u32),
    /// Canvas size in Haze UI coordinates, after the user's Main GUI scaling setting.
    pub logical_size: (f32, f32),
    /// Top-left of the outer window in the native desktop coordinate space, when exposed by the platform.
    pub position: Option<(i32, i32)>,
    /// Current monitor size in the same coordinate convention as `position`.
    pub monitor_size: Option<(u32, u32)>,
    /// Native display scale (physical pixels per native logical unit).
    pub system_scale: f32,
    /// Actual canvas scale, including Haze's Main GUI scaling preference.
    pub ui_scale: f32,
    pub maximized: bool,
    pub focused: bool,
}

impl Default for WindowMetrics {
    fn default() -> Self {
        Self {
            system: WindowSystem::Unknown,
            window_size_px: (1920, 1080),
            canvas_size_px: (1920, 1080),
            logical_size: (1920.0, 1080.0),
            position: None,
            monitor_size: None,
            system_scale: 1.0,
            ui_scale: 1.0,
            maximized: true,
            focused: false,
        }
    }
}

/// Compact-layout multiplier for controls whose reference dimensions were measured at 1440x900.
///
/// Large windows keep the user's selected scale. Smaller windows progressively tighten the toolbar and docked
/// browser, but never shrink those elements below 82% of their reference size.
pub fn compact_scale((width, height): (f32, f32)) -> f32 {
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return 1.0;
    }
    (width / 1440.0).min(height / 900.0).clamp(0.82, 1.0)
}

/// Clamps a floating window's `(x, y, w, h)` to fit inside `bounds` without losing its minimum usable
/// footprint or letting it drift off-screen when the main window or monitor shrinks.
pub fn clamp_rect_in_bounds(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    bounds: ui::Rect,
    min_w: f32,
    min_h: f32,
) -> ui::Rect {
    let avail_w = bounds.w.max(1.0);
    let avail_h = bounds.h.max(1.0);
    let rw = w.min(avail_w).max(min_w.min(avail_w));
    let rh = h.min(avail_h).max(min_h.min(avail_h));
    let max_x = (bounds.right() - rw).max(bounds.x);
    let max_y = (bounds.bottom() - rh).max(bounds.y);
    let rx = x.clamp(bounds.x, max_x).round();
    let ry = y.clamp(bounds.y, max_y).round();
    ui::Rect::new(rx, ry, rw.round(), rh.round())
}

#[cfg(test)]
mod tests {
    use super::{clamp_rect_in_bounds, compact_scale};

    #[test]
    fn compact_layout_tracks_the_available_viewport() {
        assert_eq!(compact_scale((1920.0, 1080.0)), 1.0);
        assert!((compact_scale((1280.0, 720.0)) - 0.82).abs() < f32::EPSILON);
        assert!((compact_scale((960.0, 1080.0)) - 0.82).abs() < f32::EPSILON);
        assert_eq!(compact_scale((0.0, 0.0)), 1.0);
    }

    #[test]
    fn clamp_rect_keeps_floating_windows_inside_small_workspaces() {
        let work = ui::Rect::new(160.0, 124.0, 540.0, 480.0);
        let r = clamp_rect_in_bounds(260.0, 140.0, 819.0, 520.0, work, 320.0, 180.0);
        assert_eq!(r.x, work.x);
        assert_eq!(r.y, work.y);
        assert_eq!(r.w, work.w);
        assert_eq!(r.h, work.h);
    }
}
