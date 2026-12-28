// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Backend-independent damage tracking and dirty-region coalescing.
//!
//! Keeps partial repaint regions bounded and non-overlapping without coupling to any windowing
//! system or GPU/CPU backend. Used by the application frame scheduler and testable headlessly.

use crate::Rect;

/// Maximum number of disjoint damage rectangles tracked before merging the cheapest pair.
pub const MAX_DAMAGE_RECTS: usize = 32;

/// Area slack (in logical px²) allowed when coalescing adjacent or overlapping damage rects.
const MERGE_SLACK_AREA: f32 = 2048.0;

/// Returns the parts of `a` outside `b` (up to four rectangles: top, bottom, left, right).
pub fn rect_minus(a: Rect, b: Rect) -> Vec<Rect> {
    let o = a.intersect(&b);
    if o.is_empty() {
        return if a.is_empty() { Vec::new() } else { vec![a] };
    }
    let ltrb = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::new(x0, y0, x1 - x0, y1 - y0);
    [
        ltrb(a.x, a.y, a.right(), o.y),
        ltrb(a.x, o.bottom(), a.right(), a.bottom()),
        ltrb(a.x, o.y, o.x, o.bottom()),
        ltrb(o.right(), o.y, a.right(), o.bottom()),
    ]
    .into_iter()
    .filter(|r| !r.is_empty())
    .collect()
}

/// Adds `r` to a damage list, coalescing overlapping/nearby rectangles and capping total count
/// at [`MAX_DAMAGE_RECTS`] by merging the pair that adds the least area.
pub fn add_damage(v: &mut Vec<Rect>, r: Rect) {
    if r.is_empty() {
        return;
    }
    let area = |r: &Rect| r.w * r.h;
    let mut r = r;
    loop {
        let mut merged = false;
        v.retain(|o| {
            let u = o.union(&r);
            if area(&u) <= area(o) + area(&r) + MERGE_SLACK_AREA {
                r = u;
                merged = true;
                false
            } else {
                true
            }
        });
        if !merged {
            break;
        }
    }
    v.push(r);
    while v.len() > MAX_DAMAGE_RECTS {
        let mut best = (f32::MAX, 0, 1);
        for i in 0..v.len() {
            for j in i + 1..v.len() {
                let cost = area(&v[i].union(&v[j])) - area(&v[i]) - area(&v[j]);
                if cost < best.0 {
                    best = (cost, i, j);
                }
            }
        }
        let b = v.swap_remove(best.2);
        v[best.1] = v[best.1].union(&b);
    }
}

/// Coalesced dirty state for a single surface or window.
#[derive(Debug, Default, Clone, PartialEq)]
pub enum DamageState {
    #[default]
    Clean,
    Rects(Vec<Rect>),
    Full,
}

impl DamageState {
    /// Whether any repaint is required.
    #[inline]
    pub fn is_dirty(&self) -> bool {
        !matches!(self, Self::Clean)
    }

    /// Marks the entire surface dirty, discarding finer rects.
    pub fn invalidate_all(&mut self) {
        *self = Self::Full;
    }

    /// Marks a localized region dirty, coalescing with existing rects.
    pub fn invalidate_rect(&mut self, r: Rect) {
        if r.is_empty() {
            return;
        }
        match self {
            Self::Full => {}
            Self::Clean => *self = Self::Rects(vec![r]),
            Self::Rects(v) => add_damage(v, r),
        }
    }

    /// Consumes and resets the accumulated damage.
    pub fn take(&mut self) -> Self {
        std::mem::take(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_overlapping_and_caps_rect_count() {
        let mut v = Vec::new();
        add_damage(&mut v, Rect::new(0.0, 0.0, 40.0, 40.0));
        add_damage(&mut v, Rect::new(20.0, 20.0, 40.0, 40.0));
        assert_eq!(v, vec![Rect::new(0.0, 0.0, 60.0, 60.0)]);

        for i in 0..64 {
            let x = (i % 8) as f32 * 500.0;
            let y = (i / 8) as f32 * 500.0;
            add_damage(&mut v, Rect::new(x, y, 20.0, 20.0));
        }
        assert!(v.len() <= MAX_DAMAGE_RECTS);
    }

    #[test]
    fn rect_minus_splits_around_occluder() {
        let outer = Rect::new(0.0, 0.0, 100.0, 100.0);
        let hole = Rect::new(25.0, 25.0, 50.0, 50.0);
        let parts = rect_minus(outer, hole);
        assert_eq!(parts.len(), 4);
        let total_area: f32 = parts.iter().map(|r| r.w * r.h).sum();
        assert!((total_area - (100.0 * 100.0 - 50.0 * 50.0)).abs() < 1e-3);
    }

    #[test]
    fn damage_state_transitions_cleanly() {
        let mut d = DamageState::default();
        assert!(!d.is_dirty());
        d.invalidate_rect(Rect::new(0.0, 0.0, 0.0, 10.0));
        assert!(!d.is_dirty(), "empty rect must not dirty the surface");
        d.invalidate_rect(Rect::new(10.0, 10.0, 20.0, 20.0));
        assert!(d.is_dirty());
        d.invalidate_all();
        assert_eq!(d.take(), DamageState::Full);
        assert!(!d.is_dirty());
    }
}
