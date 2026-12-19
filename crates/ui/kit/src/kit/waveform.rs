// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared sample waveform renderer. Callers own decoding, invalidation, and their multiresolution peak cache; this
//! module maps that data to device-pixel columns and draws either a peak envelope or interpolated PCM.

use crate::{Canvas, Color, Rect};

/// A stereo PCM view. When PCM is unavailable, the renderer still draws the supplied multiresolution envelope.
#[derive(Clone, Copy)]
pub struct Pcm<'a> {
    pub left: &'a [f32],
    pub right: &'a [f32],
    pub mode: PcmMode,
}

/// Which channels the line renderer displays when exact samples are available.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcmMode {
    Stereo,
    Left,
    Right,
    Mid,
}

const MAX_COLUMNS: usize = 65_536;

/// Bounded-size multiresolution min/max summary. The base blocks preserve transients; successive levels combine
/// adjacent blocks so a device-pixel envelope can query large files without rescanning their entire summary.
#[derive(Clone, Debug, Default)]
pub struct Pyramid {
    pub frames: usize,
    pub per: usize,
    bins: Vec<(f32, f32)>,
    levels: Vec<Vec<(f32, f32)>>,
}

impl Pyramid {
    pub fn new(frames: usize, per: usize, bins: Vec<(f32, f32)>) -> Self {
        let per = per.max(1);
        let mut levels = Vec::new();
        let mut level = bins.clone();
        while level.len() > 1 {
            level = level
                .chunks(2)
                .map(|pair| pair.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &(a, b)| (lo.min(a), hi.max(b))))
                .collect();
            levels.push(level.clone());
        }
        Self { frames, per, bins, levels }
    }

    /// Build exact stereo min/max blocks directly from decoded PCM. `per` controls the base resolution.
    pub fn from_stereo(left: &[f32], right: &[f32], per: usize) -> Self {
        let frames = left.len().min(right.len());
        let per = per.max(1);
        let bins = left[..frames]
            .chunks(per)
            .zip(right[..frames].chunks(per))
            .map(|(left, right)| {
                left.iter().zip(right).fold((f32::MAX, f32::MIN), |(lo, hi), (&l, &r)| {
                    let l = if l.is_finite() { l } else { 0.0 };
                    let r = if r.is_finite() { r } else { 0.0 };
                    (lo.min(l.min(r)), hi.max(l.max(r)))
                })
            })
            .collect();
        Self::new(frames, per, bins)
    }

    pub fn len(&self) -> usize {
        self.bins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bins.is_empty()
    }

    pub fn storage_bytes(&self) -> usize {
        self.bins.capacity() * std::mem::size_of::<(f32, f32)>()
            + self.levels.iter().map(|l| l.capacity() * std::mem::size_of::<(f32, f32)>()).sum::<usize>()
    }

    /// Exact extrema across base bins `[start, end)` using the range hierarchy.
    pub fn range(&self, start: usize, end: usize) -> Option<(f32, f32)> {
        let end = end.min(self.bins.len());
        if start >= end {
            return None;
        }
        let mut lo = f32::MAX;
        let mut hi = f32::MIN;
        let mut at = start;
        while at < end {
            let remaining = end - at;
            let largest = (usize::BITS - 1 - remaining.leading_zeros()) as usize;
            let aligned = if at == 0 { usize::BITS as usize } else { at.trailing_zeros() as usize };
            let level = largest.min(aligned).min(self.levels.len());
            let ((a, b), width) =
                if level == 0 { (self.bins[at], 1) } else { (self.levels[level - 1][at >> level], 1 << level) };
            lo = lo.min(a);
            hi = hi.max(b);
            at += width;
        }
        Some((lo, hi))
    }
}

/// Draw a close-zoom mono trace when sample data comes from a segmented or streaming source that cannot be represented
/// as two contiguous PCM slices. `sample_at` must return the interpolated sample for an absolute source frame.
#[allow(clippy::too_many_arguments)]
pub fn draw_samples(
    canvas: &mut Canvas,
    bounds: Rect,
    origin_x: f64,
    frames: usize,
    frame0: f64,
    frames_per_x: f64,
    amplitude: f32,
    width: f32,
    color: Color,
    sample_at: impl Fn(f64) -> f32,
) {
    if bounds.is_empty() || frames == 0 || !frame0.is_finite() || !frames_per_x.is_finite() || frames_per_x == 0.0 {
        return;
    }
    let Some(paint) = canvas.paint_bounds() else { return };
    let visible = bounds.intersect(&paint);
    if visible.is_empty() {
        return;
    }
    let x_at = |frame: f64| origin_x + (frame - frame0) / frames_per_x;
    let a = x_at(0.0);
    let b = x_at(frames as f64);
    let left = visible.x.max(a.min(b) as f32);
    let right = visible.right().min(a.max(b) as f32);
    if left >= right {
        return;
    }
    let scale = f64::from(canvas.scale.max(1.0));
    let cols = ((f64::from(right - left) * scale).ceil() as usize).clamp(1, MAX_COLUMNS);
    let right = right.min(left + cols as f32 / scale as f32);
    let count = ((f64::from(right - left) * frames_per_x.abs()).ceil() as usize + 1).min(cols + 1).min(MAX_COLUMNS + 1);
    let mut points = Vec::with_capacity(count);
    let mid = bounds.cy();
    for i in 0..count {
        let x = f64::from(left) + f64::from(right - left) * i as f64 / count.saturating_sub(1).max(1) as f64;
        let frame = frame0 + (x - origin_x) * frames_per_x;
        let value = sample_at(frame).clamp(-1.0, 1.0);
        points.push((x as f32, mid - value * amplitude.max(0.5)));
    }
    canvas.push_clip(bounds);
    canvas.polyline_smooth(&points, width.max((1.0 / scale as f32).min(0.5)), color);
    canvas.pop_clip();
}

/// Draw a visible source window. `frame0` is the source frame at `origin_x`; signed `frames_per_x` supports reverse.
/// `range` returns exact min/max across peak bins `[first, end)`, with its own hierarchy/cache.
///
/// At zoomed-out scales each physical pixel receives an envelope, so narrow transients survive. At zoomed-in scales
/// the actual PCM is linearly interpolated and stroked at device-pixel width. All geometry stays in logical pixels;
/// sampling density follows the canvas scale for HiDPI.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    canvas: &mut Canvas,
    bounds: Rect,
    origin_x: f64,
    frames: usize,
    peak_frames: usize,
    peak_count: usize,
    pcm: Option<Pcm<'_>>,
    frame0: f64,
    frames_per_x: f64,
    amplitude: f32,
    line_width: f32,
    gain: impl Fn(f64) -> f64,
    color: Color,
    colors: Option<&mut dyn FnMut(f64) -> Color>,
    range: impl Fn(usize, usize) -> Option<(f32, f32)>,
) {
    let scale = f64::from(canvas.scale.max(1.0));
    if bounds.is_empty()
        || frames == 0
        || peak_frames == 0
        || peak_count == 0
        || !frame0.is_finite()
        || !frames_per_x.is_finite()
        || frames_per_x == 0.0
    {
        return;
    }
    let Some(paint) = canvas.paint_bounds() else { return };
    let visible = bounds.intersect(&paint);
    if visible.is_empty() {
        return;
    }
    let source_end = frames as f64;
    let x_at = |frame: f64| origin_x + (frame - frame0) / frames_per_x;
    let a = x_at(0.0);
    let b = x_at(source_end);
    let left = visible.x.max(a.min(b) as f32);
    let right = visible.right().min(a.max(b) as f32);
    if left >= right {
        return;
    }
    let device_cols = ((f64::from(right - left) * scale).ceil() as usize).clamp(1, MAX_COLUMNS);
    let right = right.min(left + device_cols as f32 / scale as f32);
    let pcm = pcm.filter(|pcm| pcm.left.len() >= frames && pcm.right.len() >= frames);

    canvas.push_clip(bounds);
    let frames_per_device_pixel = frames_per_x.abs() / scale;
    if let Some(pcm) = pcm.filter(|_| frames_per_device_pixel < 1.0) {
        draw_pcm(
            canvas,
            bounds,
            origin_x,
            left,
            right,
            frames,
            frame0,
            frames_per_x,
            scale,
            amplitude,
            line_width,
            pcm,
            &gain,
            color,
            colors,
            device_cols,
        );
    } else {
        draw_envelope(
            canvas,
            bounds,
            origin_x,
            left,
            right,
            frames,
            peak_frames,
            peak_count,
            frame0,
            frames_per_x,
            scale,
            amplitude,
            &gain,
            color,
            colors,
            &range,
        );
    }
    canvas.pop_clip();
}

#[allow(clippy::too_many_arguments)]
fn draw_envelope(
    canvas: &mut Canvas,
    bounds: Rect,
    origin_x: f64,
    left: f32,
    right: f32,
    frames: usize,
    peak_frames: usize,
    peak_count: usize,
    frame0: f64,
    frames_per_x: f64,
    scale: f64,
    amplitude: f32,
    gain: &impl Fn(f64) -> f64,
    color: Color,
    mut colors: Option<&mut dyn FnMut(f64) -> Color>,
    range: &impl Fn(usize, usize) -> Option<(f32, f32)>,
) {
    let mid = bounds.cy();
    let half = amplitude.max(0.5);
    let first_device = (f64::from(left) * scale).floor() as i64;
    let end_device = (f64::from(right) * scale).ceil() as i64;
    for d in first_device..end_device {
        let x0 = (d as f64 / scale).max(f64::from(left));
        let x1 = ((d + 1) as f64 / scale).min(f64::from(right));
        if x0 >= x1 {
            continue;
        }
        let f0 = frame0 + (x0 - origin_x) * frames_per_x;
        let f1 = frame0 + (x1 - origin_x) * frames_per_x;
        let lo_frame = f0.min(f1).clamp(0.0, frames as f64);
        let hi_frame = f0.max(f1).clamp(0.0, frames as f64);
        let first = ((lo_frame / peak_frames as f64).floor() as usize).min(peak_count.saturating_sub(1));
        let end = ((hi_frame / peak_frames as f64).ceil() as usize).max(first + 1).min(peak_count);
        let Some((lo, hi)) = range(first, end) else { continue };
        let k = gain((x0 + x1) * 0.5).max(0.0) as f32;
        let a = mid - (hi * k).clamp(-1.0, 1.0) * half;
        let b = mid - (lo * k).clamp(-1.0, 1.0) * half;
        let height = (b.max(a) - b.min(a)).max(1.0 / canvas.scale.max(1.0));
        let y = (a.min(b) + a.max(b) - height) * 0.5;
        let ink = colors.as_mut().map_or(color, |f| f((x0 + x1) * 0.5));
        // Cell edges are snapped together in device space, so adjacent min/max columns do not stripe at fractional DPI.
        canvas.fill_cell(Rect::new(x0 as f32, y, (x1 - x0) as f32, height), ink);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pcm(
    canvas: &mut Canvas,
    bounds: Rect,
    origin_x: f64,
    left: f32,
    right: f32,
    frames: usize,
    frame0: f64,
    frames_per_x: f64,
    scale: f64,
    amplitude: f32,
    line_width: f32,
    pcm: Pcm<'_>,
    gain: &impl Fn(f64) -> f64,
    color: Color,
    mut colors: Option<&mut dyn FnMut(f64) -> Color>,
    device_cols: usize,
) {
    let span_frames = (f64::from(right - left) * frames_per_x.abs()).ceil() as usize;
    let count = span_frames.saturating_add(1).min(device_cols.saturating_add(1)).min(65_537);
    if count < 2 {
        return;
    }
    let mid = bounds.cy();
    let half = amplitude.max(0.5);
    let sample_at = |at: f64| {
        let at = at.clamp(0.0, frames.saturating_sub(1) as f64);
        let i = at.floor() as usize;
        let j = (i + 1).min(frames - 1);
        let t = (at - i as f64) as f32;
        let l = pcm.left[i] + (pcm.left[j] - pcm.left[i]) * t;
        let r = pcm.right[i] + (pcm.right[j] - pcm.right[i]) * t;
        match pcm.mode {
            PcmMode::Stereo => (l, r),
            PcmMode::Left => (l, l),
            PcmMode::Right => (r, r),
            PcmMode::Mid => {
                let mid = (l + r) * 0.5;
                (mid, mid)
            }
        }
    };
    let mut left_points = Vec::with_capacity(count);
    let mut right_points = Vec::with_capacity(count);
    for i in 0..count {
        let x = f64::from(left) + f64::from(right - left) * i as f64 / (count - 1) as f64;
        let frame = frame0 + (x - origin_x) * frames_per_x;
        let (left, right) = sample_at(frame);
        let k = gain(x).max(0.0) as f32;
        left_points.push((x as f32, mid - (left * k).clamp(-1.0, 1.0) * half));
        right_points.push((x as f32, mid - (right * k).clamp(-1.0, 1.0) * half));
    }
    let width = line_width.max((1.0 / scale as f32).min(0.5));
    if let Some(colors) = colors.as_mut() {
        canvas.polyline_columns(&left_points, width, &mut |x| colors(f64::from(x)));
        canvas.polyline_columns(&right_points, width, &mut |x| colors(f64::from(x)));
    } else {
        canvas.polyline_smooth(&left_points, width, color);
        canvas.polyline_smooth(&right_points, width, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BG: Color = Color::rgb(0x101010);
    const WAVE: Color = Color::rgb(0xf0f0f0);

    fn draw_case(
        viewport: (f32, Rect),
        frames: usize,
        per: usize,
        peaks: &[(f32, f32)],
        pcm: Option<Pcm<'_>>,
        frame0: f64,
        frames_per_x: f64,
    ) -> Canvas {
        let (scale, bounds) = viewport;
        let mut canvas = Canvas::new((bounds.right() * scale) as u32, (bounds.bottom() * scale) as u32, scale).unwrap();
        canvas.clear(BG);
        draw(
            &mut canvas,
            bounds,
            f64::from(bounds.x),
            frames,
            per,
            peaks.len(),
            pcm,
            frame0,
            frames_per_x,
            (bounds.h * 0.5 - 0.5).max(0.5),
            1.0 / scale,
            |_| 1.0,
            WAVE,
            None,
            |a, b| {
                let values = &peaks[a..b.min(peaks.len())];
                (!values.is_empty())
                    .then(|| values.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &(a, b)| (lo.min(a), hi.max(b))))
            },
        );
        canvas
    }

    fn has_light(canvas: &Canvas, x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> bool {
        let scale = canvas.scale as u32;
        let width = canvas.pixmap.width() as usize;
        (y.start * scale..y.end * scale).any(|py| {
            (x.start * scale..x.end * scale).any(|px| {
                let i = (py as usize * width + px as usize) * 4;
                canvas.pixmap.data()[i..i + 3].iter().any(|&v| v > 50)
            })
        })
    }

    #[test]
    fn a_single_transient_survives_distant_zoom_and_silence_stays_on_the_centerline() {
        let mut peaks = vec![(0.0, 0.0); 128];
        peaks[67] = (-0.92, 1.0);
        let transient = draw_case((1.0, Rect::new(0.0, 0.0, 128.0, 40.0)), 128 * 64, 64, &peaks, None, 0.0, 64.0);
        assert!(has_light(&transient, 66..69, 0..5), "the transient reaches near the upper edge");
        assert!(has_light(&transient, 66..69, 35..40), "the opposite polarity reaches near the lower edge");

        let silent =
            draw_case((1.0, Rect::new(0.0, 0.0, 128.0, 40.0)), 128 * 64, 64, &vec![(0.0, 0.0); 128], None, 0.0, 64.0);
        assert!(!has_light(&silent, 39..41, 0..10), "silence has no artificial amplitude");
    }

    #[test]
    fn close_zoom_uses_interpolated_stereo_pcm_and_supports_reverse() {
        let left: Vec<f32> = (0..128).map(|i| (i as f32 / 127.0) * 2.0 - 1.0).collect();
        let right: Vec<f32> = left.iter().map(|v| -*v).collect();
        let peaks = vec![(-0.8, 0.8); 2];
        let pcm = Pcm { left: &left, right: &right, mode: PcmMode::Stereo };
        let forward = draw_case((2.0, Rect::new(4.0, 4.0, 64.0, 40.0)), 128, 64, &peaks, Some(pcm), 0.0, 0.25);
        let reverse = draw_case((2.0, Rect::new(4.0, 4.0, 64.0, 40.0)), 128, 64, &peaks, Some(pcm), 16.0, -0.25);
        assert!(has_light(&forward, 10..14, 3..9), "stereo signal survives at close zoom");
        assert!(has_light(&forward, 10..14, 39..44), "opposite phase is drawn as two channels rather than cancelling");
        assert_ne!(
            forward.pixmap.data(),
            reverse.pixmap.data(),
            "signed frame mapping changes sample order for reverse"
        );
    }

    #[test]
    fn device_pixel_density_controls_column_count_with_a_bounded_work_set() {
        assert_eq!(MAX_COLUMNS * std::mem::size_of::<(f32, f32)>(), 512 * 1024);
        let peaks = vec![(0.0, 0.0); 1];
        let one = draw_case((1.0, Rect::new(0.0, 0.0, 64.0, 24.0)), 64, 64, &peaks, None, 0.0, 1.0);
        let two = draw_case((2.0, Rect::new(0.0, 0.0, 64.0, 24.0)), 64, 64, &peaks, None, 0.0, 1.0);
        assert_ne!(one.pixmap.data(), two.pixmap.data(), "HiDPI changes sampling density");
    }

    #[test]
    fn multiresolution_ranges_preserve_stereo_transients_and_bound_summary_memory() {
        let mut left = vec![0.0; 48_000 * 60];
        let mut right = vec![0.0; left.len()];
        left[48_000 * 37 + 11] = 0.875;
        right[48_000 * 37 + 11] = -0.625;
        let pyramid = Pyramid::from_stereo(&left, &right, 64);
        let bin = (48_000 * 37 + 11) / 64;
        assert_eq!(pyramid.range(bin, bin + 1), Some((-0.625, 0.875)));
        assert_eq!(pyramid.range(0, pyramid.len()), Some((-0.625, 0.875)));
        assert!(
            pyramid.storage_bytes() < pyramid.len() * 24,
            "base bins and range hierarchy stay within a small constant factor"
        );
        assert_eq!(Pyramid::from_stereo(&[f32::NAN], &[f32::INFINITY], 1).range(0, 1), Some((0.0, 0.0)));
    }
}
