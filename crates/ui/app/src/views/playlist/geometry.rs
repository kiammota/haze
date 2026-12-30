// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Snap a logical coordinate to the nearest device-pixel boundary.
pub(super) fn pixel_snap(v: f32, scale: f32) -> f32 {
    (v * scale).round() / scale
}

/// A rectangle whose shared edges are rounded once to device pixels.
pub(super) fn pixel_rect(x0: f32, x1: f32, y0: f32, y1: f32, scale: f32) -> Rect {
    let (x0, x1) = (pixel_snap(x0, scale), pixel_snap(x1, scale));
    let (y0, y1) = (pixel_snap(y0, scale), pixel_snap(y1, scale));
    Rect::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
}

/// A one-device-pixel vertical line with square ends.
pub(super) fn pixel_line(x: f32, y0: f32, y1: f32, scale: f32) -> Rect {
    let x = pixel_snap(x, scale);
    let y0 = pixel_snap(y0, scale);
    let y1 = pixel_snap(y1, scale);
    Rect::new(x, y0, 1.0 / scale, (y1 - y0).max(0.0))
}

/// The overview bar above `grid` (a miniature of the clips that is also the horizontal scroll bar, §1).
pub fn overview_rect(s: &State, grid: Rect) -> Rect {
    let lane_y = grid.y
        - if pl::markers(&s.session).is_empty() {
            0.0
        } else {
            MARKER_H
        };
    Rect::new(grid.x, lane_y - 41.0, grid.w, bar_sizes().0)
}

/// The time ruler above `grid`, 3 px under the overview bar: 17 px tall, taller by what thin scroll bars free.
pub fn ruler_rect(s: &State, grid: Rect) -> Rect {
    let o = overview_rect(s, grid);
    Rect::new(grid.x, o.bottom() + 3.0, grid.w, 17.0 + 18.0 - o.h)
}

/// Thickness of the overview bar (the horizontal scroll bar) and of the vertical scroll bar: 18 px, or 9 and 10 px
/// with "Small scrollbars in editors" (FL measured 17 → 9 and about 19 → 10 px; spec: ui/settings-choices.md
/// "Miscellaneous").
pub(super) fn bar_sizes() -> (f32, f32) {
    if crate::views::small_scrollbars() {
        (9.0, 10.0)
    } else {
        (18.0, 18.0)
    }
}

/// The grid the playlist would paint now: None while it is collapsed to its title bar.
pub fn grid_of(s: &State) -> Option<Rect> {
    let (fr, fc) = crate::views::frame_rects(s, Win::Playlist, s.win_rect(Win::Playlist));
    (fr.h >= 2.0 * crate::app::TITLE_H).then(|| grid_rect(s, fr, fc))
}

/// The picker panel rect the playlist would paint now: None while collapsed to its title bar.
pub fn picker_rect(s: &State) -> Option<Rect> {
    let (fr, fc) = crate::views::frame_rects(s, Win::Playlist, s.win_rect(Win::Playlist));
    (fr.h >= 2.0 * crate::app::TITLE_H).then(|| Rect::new(fr.x, fc.y, PICK_W, fc.h))
}

/// The parts of a playlist painted with its grid at `grid` that follow the view (`App::playlist_scrolled`): the
/// grid, the ruler and marker lane above it (sideways), the track headers (up and down); and the scroll bars.
pub struct ScrollParts {
    pub grid: Rect,
    pub ruler: Rect,
    pub lane: Option<Rect>,
    pub heads: Rect,
    pub overview: Rect,
    /// The vertical scroll bar's column.
    pub vbar: Rect,
}

pub fn scroll_parts(s: &State, grid: Rect) -> ScrollParts {
    let overview = overview_rect(s, grid);
    ScrollParts {
        grid,
        ruler: ruler_rect(s, grid),
        lane: (!pl::markers(&s.session).is_empty())
            .then(|| Rect::new(grid.x, overview.y + 41.0, grid.w, MARKER_H)),
        heads: Rect::new(grid.x - HEAD_W - HEAD_GAP, grid.y, HEAD_W, grid.h),
        vbar: Rect::new(
            grid.right(),
            overview.y,
            4.0 + bar_sizes().1,
            grid.bottom() - overview.y,
        ),
        overview,
    }
}

/// The arrangement grid in a window laid out at `r` with client rect `client` (see `crate::views::frame_rects`).
pub(super) fn grid_rect(s: &State, r: Rect, client: Rect) -> Rect {
    let grid_x = r.x + HEAD_X_OFF + HEAD_W + HEAD_GAP;
    let grid_w = (r.right() - grid_x - 4.0 - bar_sizes().1).max(1.0);
    let grid_y = client.y
        + 42.0
        + if pl::markers(&s.session).is_empty() {
            0.0
        } else {
            MARKER_H
        };
    Rect::new(grid_x, grid_y, grid_w, (r.bottom() - grid_y).max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::{Canvas, Color};

    #[test]
    fn playlist_boundaries_share_device_pixel_edges_at_fractional_scales() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let top = pixel_snap(37.3, scale);
            let middle = pixel_snap(51.7, scale);
            let bottom = pixel_snap(68.2, scale);
            let first = pixel_rect(12.4, 150.6, top, middle, scale);
            let second = pixel_rect(12.4, 150.6, middle, bottom, scale);
            let line = pixel_line(88.3, top, bottom, scale);

            assert_eq!(first.bottom(), second.y, "scale={scale}");
            for edge in [
                first.x,
                first.right(),
                first.y,
                first.bottom(),
                line.x,
                line.y,
                line.bottom(),
            ] {
                assert!(
                    (edge * scale - (edge * scale).round()).abs() < 1e-5,
                    "scale={scale}, edge={edge}"
                );
            }
            assert!((line.w * scale - 1.0).abs() < 1e-5, "scale={scale}");

            let mut canvas = Canvas::new(400, 200, scale).unwrap();
            canvas.fill_rect(first, Color::rgb(0xff0000));
            canvas.fill_rect(second, Color::rgb(0x0000ff));

            let edge_y = (middle * scale).round() as u32;
            for x in (20.0 * scale) as u32..(140.0 * scale) as u32 {
                let p = canvas.pixmap.pixel(x, edge_y).unwrap();
                assert_eq!(
                    (p.red(), p.green(), p.blue()),
                    (0, 0, 255),
                    "scale={scale}, x={x}"
                );
            }
            let mut canvas = Canvas::new(400, 200, scale).unwrap();
            canvas.fill_rect(line, Color::rgb(0xffffff));
            let line_x = (line.x * scale).round() as u32;
            let line_y = (45.0 * scale) as u32;
            assert_eq!(
                canvas.pixmap.pixel(line_x, line_y).unwrap().red(),
                255,
                "scale={scale}"
            );
            assert_ne!(
                canvas.pixmap.pixel(line_x + 1, line_y).unwrap().red(),
                255,
                "scale={scale}"
            );
        }
    }
}
