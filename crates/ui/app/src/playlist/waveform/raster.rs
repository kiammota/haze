use ui::{Canvas, Color, Rect};

use super::{geometry, peaks::Peak};

pub(super) fn draw(
    canvas: &mut Canvas,
    peaks: &[Peak],
    body: Rect,
    bounds: Rect,
    gain: impl Fn(f64) -> f64,
    colour: Color,
    colours: Option<&mut dyn FnMut(f64) -> Color>,
) {
    let (Some(first), Some(last)) = (peaks.first(), peaks.last()) else { return };
    canvas.push_clip(bounds);
    // A one-device-pixel center line keeps silence and subpixel amplitudes continuous.
    let pixel = 1.0 / canvas.scale.max(1.0);
    let mid = body.cy();
    canvas.fill_rect(
        Rect::new(first.x as f32, mid - pixel * 0.5, (last.x - first.x) as f32, pixel),
        colour.with_alpha((f32::from(colour.a) * 0.55) as u8),
    );
    geometry::with_polygon(peaks, body, gain, |polygon| {
        if polygon.len() < 4 {
            return;
        }
        if let Some(colours) = colours {
            canvas.fill_polygon_columns(polygon, &mut |x| colours(f64::from(x)));
        } else {
            canvas.fill_polygon(polygon, colour);
        }
    });
    canvas.pop_clip();
}
