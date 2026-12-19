// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// The overview bar above `grid` (a miniature of the clips that is also the horizontal scroll bar, §1).
pub fn overview_rect(s: &State, grid: Rect) -> Rect {
    let lane_y = grid.y - if pl::markers(&s.session).is_empty() { 0.0 } else { MARKER_H };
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
    if crate::views::small_scrollbars() { (9.0, 10.0) } else { (18.0, 18.0) }
}

/// The grid the playlist would paint now: None while it is collapsed to its title bar.
pub fn grid_of(s: &State) -> Option<Rect> {
    let (fr, fc) = crate::views::frame_rects(s, Win::Playlist, s.win_rect(Win::Playlist));
    (fr.h >= 2.0 * crate::app::TITLE_H).then(|| grid_rect(s, fr, fc))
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
        lane: (!pl::markers(&s.session).is_empty()).then(|| Rect::new(grid.x, overview.y + 41.0, grid.w, MARKER_H)),
        heads: Rect::new(grid.x - HEAD_W - HEAD_GAP, grid.y, HEAD_W, grid.h),
        vbar: Rect::new(grid.right(), overview.y, 4.0 + bar_sizes().1, grid.bottom() - overview.y),
        overview,
    }
}

/// The arrangement grid in a window laid out at `r` with client rect `client` (see `crate::views::frame_rects`).
pub(super) fn grid_rect(s: &State, r: Rect, client: Rect) -> Rect {
    let grid_x = r.x + HEAD_X_OFF + HEAD_W + HEAD_GAP;
    let grid_w = (r.right() - grid_x - 4.0 - bar_sizes().1).max(1.0);
    let grid_y = client.y + 42.0 + if pl::markers(&s.session).is_empty() { 0.0 } else { MARKER_H };
    Rect::new(grid_x, grid_y, grid_w, (r.bottom() - grid_y).max(0.0))
}
