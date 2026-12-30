// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Presentation controller wrapping the active swapchain/surface backend.
//!
//! Currently drives `softbuffer` with buffer-age checking, pixel-shift blitting, and
//! incremental `present_with_damage`. The optional `wgpu` renderer lives in `ui::gpu`;
//! this shell path remains CPU-rendered until a complete GPU compositor is selected.

use std::num::NonZeroU32;

use ui::Canvas;
use winit::window::Window;

use super::damage::DamageTracker;
use super::resources::ResourceManager;

/// Manages surface sizing, buffer-age validation, pixel shifts, and damage-aware presentation.
pub struct PresentationController {
    monitor: Option<winit::monitor::MonitorHandle>,
}

impl PresentationController {
    pub fn new() -> Self {
        Self { monitor: None }
    }

    /// Updates the tracked monitor if the window moved to another display.
    /// Returns `Some(refresh_rate_millihertz)` when the monitor changed.
    pub fn sync_monitor(&mut self, window: &Window) -> Option<Option<u32>> {
        let monitor = window.current_monitor();
        if monitor != self.monitor {
            let mhz = monitor.as_ref().and_then(|m| m.refresh_rate_millihertz());
            self.monitor = monitor;
            Some(mhz)
        } else {
            None
        }
    }

    /// Presents the rendered canvas to the `softbuffer` surface using incremental damage
    /// when `buffer.age() == 1` and nothing external exposed the window.
    #[allow(clippy::too_many_arguments)]
    pub fn present_softbuffer(
        &mut self,
        surface: &mut shell::surface::WindowSurface,
        canvas: &Canvas,
        w: NonZeroU32,
        h: NonZeroU32,
        cw: u32,
        ch: u32,
        stride: usize,
        off: (usize, usize),
        inset: (u32, u32, u32, u32),
        damage: &Option<Option<Vec<ui::Rect>>>,
        moved: &[::app::app::Moved],
        exposed: bool,
        resources: &mut ResourceManager,
        tracker: &mut DamageTracker,
        draw_border: impl FnOnce(&mut [u32], usize, usize, (u32, u32, u32, u32)),
    ) {
        resources.record_surface_size(w.get(), h.get());
        if shell::surface::resize_nonzero(surface, w, h).is_err() {
            return;
        }
        let Ok(mut buf) = surface.buffer_mut() else {
            return;
        };
        let age = buf.age();
        resources.begin_present();
        match damage {
            Some(Some(rects)) if age == 1 && !exposed => {
                let (ox, oy) = (off.0 as i32, off.1 as i32);
                let at =
                    |(x0, y0, x1, y1): (i32, i32, i32, i32)| (x0 + ox, y0 + oy, x1 + ox, y1 + oy);
                for m in moved {
                    let (x0, y0, x1, y1) = ui::shift_area(m.area, canvas.scale, (cw, ch));
                    resources.keep_areas.clear();
                    for k in &m.keep {
                        resources
                            .keep_areas
                            .push(at(ui::keep_area(*k, canvas.scale, (cw, ch))));
                    }
                    ui::shift_pixels(
                        &mut buf[..],
                        stride,
                        at((x0, y0, x1, y1)),
                        m.dx,
                        m.dy,
                        &resources.keep_areas,
                    );
                    let a = (
                        x0 as usize,
                        y0 as usize,
                        (x1 - x0).max(0) as usize,
                        (y1 - y0).max(0) as usize,
                    );
                    resources.moved_areas.push(a);
                    if let (Some(width), Some(height)) =
                        (NonZeroU32::new(a.2 as u32), NonZeroU32::new(a.3 as u32))
                    {
                        resources.present_rects.push(shell::surface::Rect {
                            x: (a.0 + off.0) as u32,
                            y: (a.1 + off.1) as u32,
                            width,
                            height,
                        });
                    }
                }
                let merged = tracker.merge(rects.iter().map(|r| canvas.device_rect(*r)));
                for &px in merged {
                    canvas.copy_region_to_xrgb_at(&mut buf, stride, px, off);
                    let inside_moved = resources.moved_areas.iter().any(|a| {
                        a.0 <= px.0
                            && a.1 <= px.1
                            && px.0 + px.2 <= a.0 + a.2
                            && px.1 + px.3 <= a.1 + a.3
                    });
                    if !inside_moved
                        && let (Some(width), Some(height)) =
                            (NonZeroU32::new(px.2 as u32), NonZeroU32::new(px.3 as u32))
                    {
                        resources.present_rects.push(shell::surface::Rect {
                            x: (px.0 + off.0) as u32,
                            y: (px.1 + off.1) as u32,
                            width,
                            height,
                        });
                    }
                }
                let _ = if resources.present_rects.is_empty() {
                    buf.present()
                } else {
                    buf.present_with_damage(&resources.present_rects)
                };
            }
            None => {
                tracker.clear();
                if age != 1 || (cfg!(target_os = "linux") && exposed) {
                    canvas.copy_region_to_xrgb_at(
                        &mut buf,
                        stride,
                        (0, 0, cw as usize, ch as usize),
                        off,
                    );
                    draw_border(&mut buf, stride, h.get() as usize, inset);
                }
                let _ = buf.present();
            }
            _ => {
                tracker.mark_full();
                canvas.copy_region_to_xrgb_at(
                    &mut buf,
                    stride,
                    (0, 0, cw as usize, ch as usize),
                    off,
                );
                draw_border(&mut buf, stride, h.get() as usize, inset);
                let _ = buf.present();
            }
        }
    }
}

impl Default for PresentationController {
    fn default() -> Self {
        Self::new()
    }
}
