// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::Wave;

/// Linear mapping from canvas coordinates to frames in the original sample.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Source {
    pub x0: f64,
    pub x1: f64,
    pub frame0: f64,
    pub frames_per_x: f64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Peak {
    pub x: f64,
    pub lo: f32,
    pub hi: f32,
}

impl Source {
    pub(crate) fn frame(self, x: f64) -> f64 {
        self.frame0 + (x - self.x0) * self.frames_per_x
    }

    /// Restrict the clip's window to actual sample frames, including reversed windows.
    pub(super) fn bounds(self, wave: &Wave) -> Option<(f64, f64)> {
        if wave.per == 0
            || wave.peaks.is_empty()
            || !self.frames_per_x.is_finite()
            || self.frames_per_x == 0.0
        {
            return None;
        }
        let a = self.x0 - self.frame0 / self.frames_per_x;
        let b = self.x0 + (wave.frames as f64 - self.frame0) / self.frames_per_x;
        let left = self.x0.max(a.min(b));
        let right = self.x1.min(a.max(b));
        (left.is_finite() && right.is_finite() && left < right).then_some((left, right))
    }
}

/// Exact extrema of the stored peak bins intersecting a frame interval.
pub(super) fn range(wave: &Wave, a: f64, b: f64) -> Option<(f32, f32)> {
    let per = wave.per as f64;
    let lo = a.min(b).clamp(0.0, wave.frames as f64) / per;
    let hi = a.max(b).clamp(0.0, wave.frames as f64) / per;
    let first = (lo.floor() as usize).min(wave.peaks.len().checked_sub(1)?);
    let end = (hi.ceil() as usize).max(first + 1).min(wave.peaks.len());
    wave.range(first, end)
}
