// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Incremental damage tracking and rectangle merging for minimal buffer copies.

/// A device-pixel rectangle `(x, y, width, height)`.
pub type DeviceRect = (usize, usize, usize, usize);

/// Upper bound on distinct merged damage rectangles per frame.
/// Beyond this threshold, merging collapses into a single bounding rectangle for the
/// remainder of the frame to keep merge complexity, copy calls, and `present_with_damage`
/// slices strictly bounded.
const MAX_MERGED_RECTS: usize = 32;

/// Baseline capacity retained across idle trims.
const BASELINE_CAPACITY: usize = 16;

/// Tracks dirty regions for a single frame and merges overlapping or touching
/// rectangles so fewer copy and `present_with_damage` operations are submitted.
#[derive(Debug, Default)]
pub struct DamageTracker {
    merged: Vec<DeviceRect>,
    full_frame: bool,
}

impl DamageTracker {
    pub fn new() -> Self {
        Self {
            merged: Vec::with_capacity(BASELINE_CAPACITY),
            full_frame: false,
        }
    }

    pub fn clear(&mut self) {
        self.merged.clear();
        self.full_frame = false;
    }

    pub fn mark_full(&mut self) {
        self.merged.clear();
        self.full_frame = true;
    }

    pub fn is_full(&self) -> bool {
        self.full_frame
    }

    /// Merges a list of device rectangles into a compact non-overlapping set.
    /// Returns the merged slice ready for copying and presentation.
    pub fn merge(&mut self, rects: impl IntoIterator<Item = DeviceRect>) -> &[DeviceRect] {
        self.merged.clear();
        self.full_frame = false;
        let mut collapsed = false;
        for r in rects {
            if r.2 == 0 || r.3 == 0 {
                continue;
            }
            if collapsed {
                self.merged[0] = union_rect(self.merged[0], r);
                continue;
            }
            self.push_merged(r);
            if self.merged.len() > MAX_MERGED_RECTS {
                self.collapse_to_bounds();
                collapsed = true;
            }
        }
        &self.merged
    }

    fn push_merged(&mut self, mut r: DeviceRect) {
        let mut i = 0;
        while i < self.merged.len() {
            let o = self.merged[i];
            if overlaps_or_touches(r, o) {
                r = union_rect(r, o);
                self.merged.swap_remove(i);
                i = 0;
            } else {
                i += 1;
            }
        }
        self.merged.push(r);
    }

    fn collapse_to_bounds(&mut self) {
        let Some(first) = self.merged.first().copied() else {
            return;
        };
        let bounds = self.merged.iter().skip(1).copied().fold(first, union_rect);
        self.merged.clear();
        self.merged.push(bounds);
    }

    /// Releases excess scratch capacity after high-damage bursts.
    pub fn trim_idle(&mut self) {
        self.merged.clear();
        if self.merged.capacity() > BASELINE_CAPACITY * 2 {
            self.merged.shrink_to(BASELINE_CAPACITY);
        }
    }

    /// Total number of merged damage rectangles currently tracked.
    pub fn rect_count(&self) -> usize {
        self.merged.len()
    }

    /// Total device pixels covered by the merged damage rectangles.
    pub fn total_pixels(&self) -> u64 {
        self.merged
            .iter()
            .map(|&(_, _, w, h)| (w as u64) * (h as u64))
            .sum()
    }
}

fn overlaps_or_touches(a: DeviceRect, b: DeviceRect) -> bool {
    let ax1 = a.0.saturating_add(a.2);
    let ay1 = a.1.saturating_add(a.3);
    let bx1 = b.0.saturating_add(b.2);
    let by1 = b.1.saturating_add(b.3);
    a.0 <= bx1 && b.0 <= ax1 && a.1 <= by1 && b.1 <= ay1
}

fn union_rect(a: DeviceRect, b: DeviceRect) -> DeviceRect {
    let x0 = a.0.min(b.0);
    let y0 = a.1.min(b.1);
    let x1 = a.0.saturating_add(a.2).max(b.0.saturating_add(b.2));
    let y1 = a.1.saturating_add(a.3).max(b.1.saturating_add(b.3));
    (x0, y0, x1 - x0, y1 - y0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_overlapping_and_adjacent_rects() {
        let mut t = DamageTracker::new();
        let out = t.merge([(10, 10, 20, 20), (25, 15, 20, 20), (100, 100, 10, 10)]);
        assert_eq!(out.len(), 2);
        assert!(out.contains(&(10, 10, 35, 25)));
        assert!(out.contains(&(100, 100, 10, 10)));
    }

    #[test]
    fn drops_empty_rects() {
        let mut t = DamageTracker::new();
        let out = t.merge([(0, 0, 0, 10), (5, 5, 10, 0), (2, 2, 4, 4)]);
        assert_eq!(out, &[(2, 2, 4, 4)]);
    }

    #[test]
    fn collapses_excessive_disjoint_rects_to_bounding_box() {
        let mut t = DamageTracker::new();
        let rects = (0..64).map(|i| (i * 10, 0, 2, 4));
        let out = t.merge(rects);
        assert_eq!(out, &[(0, 0, 632, 4)]);
    }

    #[test]
    fn trim_idle_releases_excess_capacity() {
        let mut t = DamageTracker::new();
        t.merged = Vec::with_capacity(256);
        t.trim_idle();
        assert!(t.merged.capacity() <= BASELINE_CAPACITY * 2);
    }
}
