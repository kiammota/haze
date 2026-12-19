// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Sample the cached peak envelope into physical pixel columns.

use super::peaks::{self, Peak, Source};
use super::Wave;

/// Each column retains the minimum and maximum of every source bin it intersects.
/// Repeated x coordinates produce vertical edges between columns without interpolating peaks.
pub(super) fn sample(wave: &Wave, source: Source, left: f64, right: f64, scale: f64) -> Vec<Peak> {
    let Some((start, end)) = source.bounds(wave) else { return Vec::new() };
    let first = (left * scale).floor() as i64;
    let last = (right * scale).ceil() as i64;
    let mut points = Vec::with_capacity((last - first).max(0) as usize * 2);
    for pixel in first..last {
        let a = (pixel as f64 / scale).max(start);
        let b = ((pixel + 1) as f64 / scale).min(end);
        let x0 = a.max(left);
        let x1 = b.min(right);
        if x0 >= x1 {
            continue;
        }
        if let Some((lo, hi)) = peaks::range(wave, source.frame(a), source.frame(b)) {
            points.push(Peak { x: x0, lo, hi });
            points.push(Peak { x: x1, lo, hi });
        }
    }
    points
}
