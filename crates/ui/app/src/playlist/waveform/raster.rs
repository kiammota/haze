use ui::{Canvas, Color, Rect};

use super::peaks::Peak;

pub(super) fn draw(
    canvas: &mut Canvas,
    peaks: &[Peak],
    body: Rect,
    bounds: Rect,
    gain: impl Fn(f64) -> f64,
    colour: Color,
    mut colours: Option<&mut dyn FnMut(f64) -> Color>,
) {
    let (Some(first), Some(last)) = (peaks.first(), peaks.last()) else { return };
    canvas.push_clip(bounds);
    let scale = f64::from(canvas.scale.max(1.0));
    let pixel = 1.0 / scale;
    let mid = f64::from(body.y) + f64::from(body.h) * 0.5;
    let half = f64::from(body.h) * 0.5;
    let body_top = f64::from(body.y);
    let body_bot = f64::from(body.bottom());
    // A one-device-pixel center line keeps silence and subpixel amplitudes continuous.
    canvas.fill_rect(
        Rect::new(first.x as f32, (mid - pixel * 0.5) as f32, (last.x - first.x) as f32, pixel as f32),
        colour.with_alpha((f32::from(colour.a) * 0.55) as u8),
    );
    // Direct 1-device-pixel vertical bars bypass tiny-skia's CPU polygon path builder and
    // coverage-mask allocator, cutting per-clip waveform raster cost dramatically during zoom/pan.
    let col_w = pixel as f32;
    let half_px = pixel * 0.5;
    for p in peaks {
        let k = gain(p.x) * half;
        if !k.is_finite() || !p.lo.is_finite() || !p.hi.is_finite() {
            continue;
        }
        let top = (mid - f64::from(p.hi.max(0.0)) * k).clamp(body_top, body_bot);
        let bot = (mid - f64::from(p.lo.min(0.0)) * k).clamp(body_top, body_bot);
        let h = (bot - top).max(pixel);
        let c = match colours.as_deref_mut() {
            Some(f) => f(p.x),
            None => colour,
        };
        canvas.fill_rect(Rect::new((p.x - half_px) as f32, top as f32, col_w, h as f32), c);
    }
    canvas.pop_clip();
}
