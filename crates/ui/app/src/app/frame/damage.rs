// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

/// What needs repainting before the next present.
#[derive(Clone, PartialEq)]
pub(in crate::app) enum Damage {
    None,
    /// Separate regions (a playhead, the clock and a meter are far apart: one bounding box would cover most of the
    /// frame).
    Rects(Vec<Rect>),
    Full,
}

/// Something drawn over the playlist (`App::playlist_covers`): what it may paint or hit, the window it is (None for
/// the toolbar) and the part of it its frame fills with opaque colour first, while it floats (`App::win_solid`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::app) struct Cover {
    pub(in crate::app) bounds: Rect,
    pub(in crate::app) win: Option<Win>,
    pub(in crate::app) solid: Option<Rect>,
}

/// A canvas area a paint moved instead of repainting it (a playlist scroll): by `dx`, `dy` device pixels right and
/// down, except the pixels wholly inside `keep` (windows over it that did not change, `ui::keep_area`).
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub area: Rect,
    pub dx: i32,
    pub dy: i32,
    pub keep: Vec<Rect>,
}

/// The smallest scroll step whose move is whole device pixels on the playlist's drawing grid (1/256 px) at `scale`:
/// 1 px at 100 %, 2 at 150 %, 4 at 125 % and 175 %. None at a scale off that grid (no move is exact there).
pub(in crate::app) fn blit_step(scale: f32) -> Option<f32> {
    (0..=16)
        .map(|e| 2f32.powi(e - 8))
        .find(|q| (f64::from(*q) * f64::from(scale)).fract() == 0.0)
}

/// `r` moved by (dx, dy).
pub(in crate::app) fn moved_by(r: Rect, dx: f64, dy: f64) -> Rect {
    Rect::new(r.x + dx as f32, r.y + dy as f32, r.w, r.h)
}

pub(in crate::app) use ui::damage::{add_damage, rect_minus};
