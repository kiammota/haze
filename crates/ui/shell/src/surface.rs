// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Window-owned CPU presentation surfaces. Renderer policy stays in the caller.

use softbuffer::{Context, Surface};
use std::rc::Rc;
use winit::window::Window;

pub use softbuffer::Rect;
pub type WindowSurface = Surface<Rc<Window>, Rc<Window>>;

pub fn create_window_surface(window: Rc<Window>) -> Result<WindowSurface, String> {
    let context = Context::new(window.clone()).map_err(|error| error.to_string())?;
    Surface::new(&context, window).map_err(|error| error.to_string())
}

pub fn resize(surface: &mut WindowSurface, width: u32, height: u32) -> Result<(), String> {
    resize_nonzero(
        surface,
        std::num::NonZeroU32::new(width.max(1)).expect("nonzero width"),
        std::num::NonZeroU32::new(height.max(1)).expect("nonzero height"),
    )
}

pub fn resize_nonzero(
    surface: &mut WindowSurface,
    width: std::num::NonZeroU32,
    height: std::num::NonZeroU32,
) -> Result<(), String> {
    surface
        .resize(width, height)
        .map_err(|error| error.to_string())
}

/// Resizes `surface` only when the physical pixel dimensions actually changed, avoiding redundant
/// platform buffer reallocations during rapid real-time window drags across Windows, macOS, and Linux.
pub fn resize_if_changed(
    surface: &mut WindowSurface,
    cached_size: &mut (u32, u32),
    width: u32,
    height: u32,
) -> Result<bool, String> {
    let target = (width.max(1), height.max(1));
    if *cached_size == target {
        return Ok(false);
    }
    resize(surface, target.0, target.1)?;
    *cached_size = target;
    Ok(true)
}
