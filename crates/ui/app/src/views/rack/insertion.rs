// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Channel Rack drop positions and their visual indicators.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drop {
    Insert(usize),
    Replace(usize),
}

fn band(s: &State, p: &RowPos) -> f32 {
    row_y(s, p) - (ROW_H - 22.0) / 2.0
}

/// A sampler's name is its replacement target. The upper and lower halves of every row insert channels.
pub(crate) fn at(s: &State, x: f32, y: f32, allow_replace: bool) -> Option<Drop> {
    let panel = panel(rect(s));
    if !panel.contains(x, y) {
        return None;
    }
    let rows = layout(s);
    if let Some(p) = rows
        .iter()
        .find(|p| y >= band(s, p) && y < band(s, p) + p.pitch())
    {
        if allow_replace
            && !p.zipped
            && s.session.project.channels[p.row].kind.is_sampler()
            && name_rect(s, p.row).is_some_and(|r| r.contains(x, y) && (y - r.cy()).abs() <= 4.0)
        {
            return Some(Drop::Replace(p.row));
        }
        let after = y >= band(s, p) + p.pitch() / 2.0;
        return Some(Drop::Insert(p.row + usize::from(after)));
    }
    let pos = rows.first().filter(|p| y < band(s, p)).map_or_else(
        || {
            rows.last()
                .map_or(s.session.project.channels.len(), |p| p.row + 1)
        },
        |p| p.row,
    );
    Some(Drop::Insert(pos))
}

/// A clipped, thin line for insertion or a distinct outline for replacement.
pub(crate) fn indicator(s: &State, target: Drop) -> Option<Rect> {
    let panel = panel(rect(s));
    match target {
        Drop::Replace(row) => name_rect(s, row)
            .map(|r| r.intersect(&panel))
            .filter(|r| !r.is_empty()),
        Drop::Insert(pos) => {
            let rows = layout(s);
            let y = rows
                .iter()
                .find(|p| p.row >= pos)
                .map(|p| band(s, p))
                .or_else(|| rows.last().map(|p| band(s, p) + p.pitch()))
                .unwrap_or(panel.y + 2.0);
            let y = y.clamp(panel.y, panel.bottom());
            Some(Rect::new(
                panel.x + 2.0,
                (y - 1.0).max(panel.y),
                (panel.w - 14.0).max(0.0),
                2.0,
            ))
        }
    }
}

/// Scroll only within the panel's edge zones while a drag is held.
pub(crate) fn scroll_delta(s: &State, x: f32, y: f32) -> f32 {
    let p = panel(rect(s));
    if !p.contains(x, y) {
        return 0.0;
    }
    let edge = 24.0_f32.min(p.h / 3.0);
    if y < p.y + edge {
        -12.0 * (p.y + edge - y) / edge
    } else if y > p.bottom() - edge {
        12.0 * (y - (p.bottom() - edge)) / edge
    } else {
        0.0
    }
}
