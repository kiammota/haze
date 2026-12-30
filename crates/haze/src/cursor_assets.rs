// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Modern FL Studio 21-style editing cursors rendered as crisp dark-filled white-line 32x32 RGBA bitmaps.

use shell::cursor::{CursorManager, EditCursor};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};
use winit::event_loop::ActiveEventLoop;

const SIZE: u16 = 32;
const ORIGIN: f32 = 1.5;
const SCALE: f32 = 0.85;

struct ToolSpec {
    hotspot: (u16, u16),
    fills: &'static [&'static str],
    strokes: &'static [(&'static str, f32)],
    circles: &'static [(f32, f32, f32)],
}

fn spec(tool: EditCursor) -> ToolSpec {
    match tool {
        EditCursor::Draw => ToolSpec {
            hotspot: (3, 3),
            fills: &[
                "M 2 2 L 8.2 3.2 L 20.2 15.2 C 21.4 16.4 21.4 18.3 20.2 19.5 L 19.5 20.2 C 18.3 21.4 16.4 21.4 15.2 20.2 L 3.2 8.2 Z",
            ],
            strokes: &[
                ("M 4.4 8.8 L 8.8 4.4", 1.1),
                ("M 7.0 7.0 L 17.2 17.2", 1.1),
                ("M 14.0 18.6 L 18.6 14.0", 1.1),
            ],
            circles: &[],
        },
        EditCursor::Paint => ToolSpec {
            hotspot: (5, 5),
            fills: &[
                "M 2 7.5 L 7.5 2 L 13.8 8.3 L 12.2 10.6 L 20.4 17.4 C 21.3 18.2 21.3 19.5 20.4 20.4 C 19.5 21.3 18.2 21.3 17.4 20.4 L 10.6 12.2 L 8.3 13.8 Z",
            ],
            strokes: &[
                ("M 7.2 12.4 L 12.4 7.2", 1.25),
                ("M 4.5 5.2 L 7.4 8.1", 1.0),
                ("M 6.5 3.6 L 9.2 6.3", 1.0),
            ],
            circles: &[],
        },
        EditCursor::Delete => ToolSpec {
            hotspot: (11, 11),
            fills: &[],
            strokes: &[("M 5.6 5.6 L 16.4 16.4", 1.55)],
            circles: &[(11.0, 11.0, 7.6)],
        },
        EditCursor::Mute => ToolSpec {
            hotspot: (10, 11),
            fills: &[
                "M 3 8.5 L 6.5 8.5 L 11.8 4.2 C 12.4 3.7 13.2 4.1 13.2 4.9 L 13.2 17.1 C 13.2 17.9 12.4 18.3 11.8 17.8 L 6.5 13.5 L 3 13.5 C 2.4 13.5 2 13.1 2 12.5 L 2 9.5 C 2 8.9 2.4 8.5 3 8.5 Z",
            ],
            strokes: &[
                ("M 16.4 8.2 L 21.6 13.4", 1.5),
                ("M 21.6 8.2 L 16.4 13.4", 1.5),
            ],
            circles: &[],
        },
        EditCursor::Slip => ToolSpec {
            hotspot: (11, 11),
            fills: &[
                "M 2 11 L 7.5 6.2 L 7.5 9.0 L 14.5 9.0 L 14.5 6.2 L 20 11 L 14.5 15.8 L 14.5 13.0 L 7.5 13.0 L 7.5 15.8 Z",
            ],
            strokes: &[("M 11 8.8 L 11 13.2", 1.1)],
            circles: &[],
        },
        EditCursor::Slice => ToolSpec {
            hotspot: (3, 3),
            fills: &["M 2 2 L 13.5 2 L 18.5 7 L 18.5 19.5 L 11.5 19.5 L 2 6.5 Z"],
            strokes: &[("M 11.5 2.4 L 11.5 19.2", 1.15)],
            circles: &[(15.0, 9.2, 1.4)],
        },
        EditCursor::Select => ToolSpec {
            hotspot: (11, 11),
            fills: &[],
            strokes: &[
                ("M 3 8.5 L 3 5 C 3 3.9 3.9 3 5 3 L 8.5 3", 1.5),
                ("M 13.5 3 L 17 3 C 18.1 3 19 3.9 19 5 L 19 8.5", 1.5),
                ("M 19 13.5 L 19 17 C 19 18.1 18.1 19 17 19 L 13.5 19", 1.5),
                ("M 8.5 19 L 5 19 C 3.9 19 3 18.1 3 17 L 3 13.5", 1.5),
                ("M 9.3 11 L 12.7 11", 1.15),
                ("M 11 9.3 L 11 12.7", 1.15),
            ],
            circles: &[],
        },
        EditCursor::Zoom => ToolSpec {
            hotspot: (10, 10),
            fills: &[],
            strokes: &[
                ("M 14.2 14.2 L 20.5 20.5", 2.1),
                ("M 6.8 9.5 L 12.2 9.5", 1.2),
                ("M 9.5 6.8 L 9.5 12.2", 1.2),
            ],
            circles: &[(9.5, 9.5, 6.5)],
        },
        EditCursor::Playback => ToolSpec {
            hotspot: (6, 11),
            fills: &[
                "M 3 8.5 L 6.5 8.5 L 11.8 4.2 C 12.4 3.7 13.2 4.1 13.2 4.9 L 13.2 17.1 C 13.2 17.9 12.4 18.3 11.8 17.8 L 6.5 13.5 L 3 13.5 C 2.4 13.5 2 13.1 2 12.5 L 2 9.5 C 2 8.9 2.4 8.5 3 8.5 Z",
            ],
            strokes: &[
                ("M 16.6 7.5 L 16.6 14.5", 1.5),
                ("M 20.0 5.5 L 20.0 16.5", 1.5),
            ],
            circles: &[],
        },
    }
}

fn paint(r: u8, g: u8, b: u8, a: u8) -> Paint<'static> {
    let mut p = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    p.set_color(Color::from_rgba8(r, g, b, a));
    p
}

fn stroke(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

fn circle_path(cx: f32, cy: f32, r: f32, ox: f32, oy: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.push_circle(ox + cx * SCALE, oy + cy * SCALE, r * SCALE);
    pb.finish()
}

/// Produce straight-alpha RGBA for the native cursor API into a freshly allocated buffer,
/// reusing the provided `Pixmap` to avoid repeated surface allocations across all tools.
fn render_into(tool: EditCursor, image: &mut Pixmap) -> Vec<u8> {
    image.data_mut().fill(0);
    let tf = Transform::identity();
    let s = spec(tool);

    let shadow_fill = paint(0, 0, 0, 88);
    let shadow_stroke = paint(0, 0, 0, 72);
    let halo = paint(12, 14, 18, 228);
    let interior = paint(26, 30, 36, 232);
    let circle_interior = paint(26, 30, 36, 206);
    let ink = paint(245, 247, 250, 255);

    // 1. Soft modern drop shadow offset slightly down-right.
    let (sx, sy) = (ORIGIN + 0.7, ORIGIN + 1.2);
    for d in s.fills {
        if let Some(p) = ui::path_data(d, sx, sy, SCALE) {
            image.fill_path(&p, &shadow_fill, FillRule::Winding, tf, None);
            image.stroke_path(&p, &shadow_stroke, &stroke(3.6), tf, None);
        }
    }
    for &(cx, cy, r) in s.circles {
        if let Some(p) = circle_path(cx, cy, r, sx, sy) {
            image.fill_path(&p, &shadow_fill, FillRule::Winding, tf, None);
            image.stroke_path(&p, &shadow_stroke, &stroke(3.6), tf, None);
        }
    }
    for &(d, w) in s.strokes {
        if let Some(p) = ui::path_data(d, sx, sy, SCALE) {
            image.stroke_path(&p, &shadow_stroke, &stroke(w + 2.0), tf, None);
        }
    }

    // 2. Crisp dark outer halo + dark charcoal interior fill.
    for d in s.fills {
        if let Some(p) = ui::path_data(d, ORIGIN, ORIGIN, SCALE) {
            image.stroke_path(&p, &halo, &stroke(3.0), tf, None);
            image.fill_path(&p, &interior, FillRule::Winding, tf, None);
        }
    }
    for &(cx, cy, r) in s.circles {
        if let Some(p) = circle_path(cx, cy, r, ORIGIN, ORIGIN) {
            image.stroke_path(&p, &halo, &stroke(3.1), tf, None);
            image.fill_path(&p, &circle_interior, FillRule::Winding, tf, None);
        }
    }
    for &(d, w) in s.strokes {
        if let Some(p) = ui::path_data(d, ORIGIN, ORIGIN, SCALE) {
            image.stroke_path(&p, &halo, &stroke(w + 1.5), tf, None);
        }
    }

    // 3. Sharp pure-white vector linework on top.
    for d in s.fills {
        if let Some(p) = ui::path_data(d, ORIGIN, ORIGIN, SCALE) {
            image.stroke_path(&p, &ink, &stroke(1.5), tf, None);
        }
    }
    for &(cx, cy, r) in s.circles {
        if let Some(p) = circle_path(cx, cy, r, ORIGIN, ORIGIN) {
            image.stroke_path(&p, &ink, &stroke(1.55), tf, None);
        }
    }
    for &(d, w) in s.strokes {
        if let Some(p) = ui::path_data(d, ORIGIN, ORIGIN, SCALE) {
            image.stroke_path(&p, &ink, &stroke(w), tf, None);
        }
    }

    let mut out = Vec::with_capacity(usize::from(SIZE) * usize::from(SIZE) * 4);
    for p in image.pixels() {
        let a = u32::from(p.alpha());
        let straight = |v: u8| {
            (u32::from(v) * 255 + a / 2)
                .checked_div(a)
                .unwrap_or(0)
                .min(255) as u8
        };
        out.extend_from_slice(&[
            straight(p.red()),
            straight(p.green()),
            straight(p.blue()),
            a as u8,
        ]);
    }
    out
}

#[cfg(test)]
fn render(tool: EditCursor) -> Vec<u8> {
    let mut image = Pixmap::new(u32::from(SIZE), u32::from(SIZE)).expect("valid cursor size");
    render_into(tool, &mut image)
}

pub fn register_tools(manager: &mut CursorManager, event_loop: &ActiveEventLoop) {
    if manager.has_tool(EditCursor::Draw) {
        return;
    }
    let mut image = Pixmap::new(u32::from(SIZE), u32::from(SIZE)).expect("valid cursor size");
    for tool in EditCursor::ALL {
        let rgba = render_into(tool, &mut image);
        let _ = manager.register_tool(event_loop, tool, rgba, (SIZE, SIZE), spec(tool).hotspot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_images_are_distinct_and_have_valid_hotspots() {
        let mut images = std::collections::HashSet::new();
        for tool in EditCursor::ALL {
            let (hx, hy) = spec(tool).hotspot;
            assert!(
                hx < SIZE && hy < SIZE,
                "hotspot out of bounds for {tool:?}: ({hx}, {hy})"
            );
            let rgba = render(tool);
            assert_eq!(rgba.len(), usize::from(SIZE).pow(2) * 4);
            let idx = (usize::from(hy) * usize::from(SIZE) + usize::from(hx)) * 4;
            assert!(
                rgba[idx + 3] > 0,
                "hotspot pixel is transparent for {tool:?}"
            );
            assert!(images.insert(rgba), "duplicate image for {tool:?}");
        }
    }
}
