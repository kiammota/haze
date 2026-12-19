//! Playlist waveform rendering from the session's existing peak summaries.

mod cache;
mod clip;
mod geometry;
mod interpolation;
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
    // Include neighboring pixels so a partial repaint has the same contour as a full repaint.
    let left = start.max(((f64::from(visible.x) * scale).floor() - 2.0) / scale);
    let right = end.min(((f64::from(visible.right()) * scale).ceil() + 2.0) / scale);
    if visible.w <= 0.0 || visible.h <= 0.0 || left >= right {
        return;
    }
    let peaks = cache::get(wave, source, left, right, scale);
    raster::draw(canvas, &peaks, body, bounds, gain, colour, colours);
}
