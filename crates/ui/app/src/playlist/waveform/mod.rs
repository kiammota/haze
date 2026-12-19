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
pub(crate) fn render(
    canvas: &mut Canvas,
    wave: &Rc<Wave>,
    body: Rect,
    bounds: Rect,
    source: Source,
    gain: impl Fn(f64) -> f64,
    colour: Color,
    colours: Option<&mut dyn FnMut(f64) -> Color>,
) {
    let Some(paint) = canvas.paint_bounds() else { return };
    let visible = bounds.intersect(&paint);
    let Some((start, end)) = source.bounds(wave) else { return };
    let scale = f64::from(canvas.scale.max(1.0));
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
