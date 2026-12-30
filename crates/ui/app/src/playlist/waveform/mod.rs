// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Playlist waveform rendering from the session's existing peak summaries.

mod cache;
mod clip;
mod geometry;
mod columns;
mod peaks;
mod raster;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use ui::{Canvas, Color, Rect};

use super::Wave;
pub(crate) use clip::render_clip;
use peaks::Source;

/// Draw only the damaged, visible part of a clip. `gain` and `colour` use canvas coordinates.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_window(
    canvas: &mut Canvas,
    wave: &Rc<Wave>,
    body: Rect,
    bounds: Rect,
    source: Source,
    window: Option<(usize, std::sync::Arc<engine::Sample>)>,
    gain: impl Fn(f64) -> f64,
    colour: Color,
    colours: Option<&mut dyn FnMut(f64) -> Color>,
) {
    let Some(paint) = canvas.paint_bounds() else {
        return;
    };
    let visible = bounds.intersect(&paint);
    let Some((start, end)) = source.bounds(wave) else {
        return;
    };
    let scale = f64::from(canvas.scale.max(1.0));
    if source.frames_per_x.abs() / scale < wave.per as f64
        && let Some((offset, sample)) = window.as_ref()
        && sample.frames() > 0
    {
        // The visible window is decoded in the background and indexed relative to the original file.
        // Its exact PCM replaces coarse bins without changing the clip's source mapping.
        ui::kit::waveform::draw(
            canvas,
            bounds,
            source.x0,
            sample.frames(),
            wave.per,
            sample.frames().div_ceil(wave.per.max(1)),
            Some(ui::kit::waveform::Pcm {
                left: &sample.left,
                right: &sample.right,
                mode: ui::kit::waveform::PcmMode::Stereo,
            }),
            source.frame0 - *offset as f64,
            source.frames_per_x,
            (body.h * 0.5 - 0.5).max(0.5),
            1.0 / canvas.scale.max(1.0),
            gain,
            colour,
            colours,
            |_, _| None,
        );
        return;
    }
    // The summary envelope is ideal when a device pixel covers many samples. When the user zooms past
    // one sample per device pixel, use the shared PCM line renderer instead of stretching 64-frame bins.
    if source.frames_per_x.abs() / scale < 1.0
        && let Some(sample) = wave.pcm()
    {
        let left = start.max(f64::from(visible.x));
        let right = end.min(f64::from(visible.right()));
        if left >= right {
            return;
        }
        let area = Rect::new(left as f32, body.y, (right - left) as f32, body.h).intersect(&bounds);
        ui::kit::waveform::draw(
            canvas,
            area,
            f64::from(body.x),
            wave.frames,
            wave.per,
            wave.peaks.len(),
            Some(ui::kit::waveform::Pcm {
                left: &sample.left,
                right: &sample.right,
                mode: ui::kit::waveform::PcmMode::Stereo,
            }),
            source.frame(f64::from(body.x)),
            source.frames_per_x,
            (body.h * 0.5 - 0.5).max(0.5),
            1.0 / canvas.scale.max(1.0),
            gain,
            colour,
            colours,
            |a, b| wave.range(a, b),
        );
        return;
    }
    // Include neighboring pixels so a partial repaint has the same contour as a full repaint.
    let left = start.max(((f64::from(visible.x) * scale).floor() - 2.0) / scale);
    let right = end.min(((f64::from(visible.right()) * scale).ceil() + 2.0) / scale);
    if visible.w <= 0.0 || visible.h <= 0.0 || left >= right {
        return;
    }
    let peaks = cache::get(wave, source, left, right, scale);
    raster::draw(canvas, &peaks, body, bounds, gain, colour, colours);
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn render(
    canvas: &mut Canvas,
    wave: &Rc<Wave>,
    body: Rect,
    bounds: Rect,
    source: Source,
    gain: impl Fn(f64) -> f64,
    colour: Color,
    colours: Option<&mut dyn FnMut(f64) -> Color>,
) {
    render_window(
        canvas, wave, body, bounds, source, None, gain, colour, colours,
    );
}
