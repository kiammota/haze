// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Sample the cached peak envelope into physical pixel columns.

use super::peaks::{self, Peak, Source};
use super::Wave;

/// Preserve the extrema of every physical pixel. Use exact PCM when a pixel is narrower than a peak block.
pub(super) fn sample(wave: &Wave, source: Source, left: f64, right: f64, scale: f64) -> Vec<Peak> {
    let Some((start, end)) = source.bounds(wave) else {
        return Vec::new();
    };
    let first = (left * scale).floor() as i64;
    let last = (right * scale).ceil() as i64;
    let pcm = wave
        .pcm()
        .filter(|_| source.frames_per_x.abs() / scale < wave.per as f64);
    let mut points = Vec::with_capacity((last - first).max(0) as usize + 2);
    for pixel in first..last {
        let a = (pixel as f64 / scale).max(start).max(left);
        let b = ((pixel + 1) as f64 / scale).min(end).min(right);
        if a >= b {
            continue;
        }
        let (f0, f1) = (source.frame(a), source.frame(b));
        let range = pcm
            .as_ref()
            .and_then(|sample| {
                let first =
                    (f0.min(f1).floor().max(0.0) as usize).min(wave.frames.saturating_sub(1));
                let last = (f0.max(f1).ceil() as usize).max(first + 1).min(wave.frames);
                sample
                    .left
                    .get(first..last)
                    .zip(sample.right.get(first..last))
                    .map(|(l, r)| {
                        l.iter()
                            .zip(r)
                            .fold((f32::MAX, f32::MIN), |(lo, hi), (&l, &r)| {
                                (lo.min(l.min(r)), hi.max(l.max(r)))
                            })
                    })
            })
            .or_else(|| peaks::range(wave, f0, f1));
        if let Some((lo, hi)) = range {
            if points.is_empty() {
                points.push(Peak { x: a, lo, hi });
            }
            points.push(Peak {
                x: (a + b) * 0.5,
                lo,
                hi,
            });
            if b >= right.min(end) {
                points.push(Peak { x: b, lo, hi });
            }
        }
    }
    points
}
