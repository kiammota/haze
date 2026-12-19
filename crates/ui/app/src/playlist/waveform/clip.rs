//! Map a Playlist clip's sample, fades and gain onto the waveform renderer.

use model::Clip;
use theme::waves::Waves;
use ui::{Canvas, Color, Rect};

use crate::playlist::{self as pl, PGeom};
use crate::session::Session;

use super::{render, Source};

/// Draw the visible part of an audio clip using its source window and individual gain.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_clip(
    canvas: &mut Canvas,
    session: &Session,
    grid: &PGeom,
    clip: &Clip,
    channel: u16,
    extent: (f64, f64),
    body: Rect,
    colour: Color,
    colours: Option<(&Waves, &dyn Fn(Color) -> Color)>,
) {
    let (c, g, s) = (clip, grid, session);
    let (ch, col) = (channel, colour);
    let (body_x, body_w) = extent;
    let Some(channel) = s.project.channel(ch) else { return };
    let Some(path) = channel.sample_path.as_deref() else { return };
    let sample_reversed = channel.sound.fx.flags & model::SampleFx::REVERSE != 0;
    let Some(wave) = s.samples.wave(&s.settings, path) else { return };
    let (w0, w1) = pl::window(s, c);
    let rev = c.reversed();
    let ppt = f64::from(g.ppt);
    let ms_per_x = pl::to_src(s, c.source, 1.0) * pl::clip_pitch_speed(s, c) / ppt;
    if !ms_per_x.is_finite() || ms_per_x <= 0.0 || w1 <= w0 {
        return;
    }
    let frames_per_ms = f64::from(wave.rate) / 1000.0;
    let first_ms = waveform_source_ms(if rev { w1 } else { w0 }, wave.frames, wave.rate, sample_reversed);
    let direction = if rev ^ sample_reversed { -1.0 } else { 1.0 };
    let source = Source {
        x0: body_x,
        x1: body_x + body_w.min((w1 - w0) / ms_per_x),
        frame0: first_ms * frames_per_ms,
        frames_per_x: direction * ms_per_x * frames_per_ms,
    };
    let side = body_x - g.x64(f64::from(c.position));
    let fade_ms = pl::fade_ms_per_tick(s);
    let total_ms = f64::from(c.length) * fade_ms;
    let (fin, fout, gain) = (c.stored_fade_in(), c.stored_fade_out(), f64::from(c.gain()));
    let shape = |x: f64| {
        let ms = (side + x - body_x) / ppt * fade_ms;
        let mut k = gain;
        if let Some((l, t)) = fin {
            k *= model::fade_curve(ms / f64::from(l), f64::from(t));
        }
        if let Some((l, t)) = fout {
            k *= model::fade_curve((total_ms - ms) / f64::from(l), f64::from(t));
        }
        k
    };
    let tones = colours.filter(|(w, _)| w.on()).and_then(|_| s.samples.tones(&s.settings, path));
    let pixel = 1.0 / f64::from(canvas.scale.max(1.0));
    let mut colour_at = |x: f64| {
        let (Some((waves, dim)), Some(tones)) = (colours, tones.as_ref()) else { return col };
        let a = source.frame(x);
        let b = source.frame(x + pixel);
        let t = tones.span(a.min(b), a.max(b));
        waves.colour(t.centroid(), t.band_powers()).map_or(col, dim)
    };
    let colour_fn = tones.as_ref().map(|_| &mut colour_at as &mut dyn FnMut(f64) -> Color);
    render(canvas, &wave, body, body.intersect(&g.grid), source, shape, col, colour_fn);
}

pub(super) fn waveform_source_ms(ms: f64, frames: usize, rate: u32, reversed: bool) -> f64 {
    if reversed && rate != 0 { frames as f64 * 1000.0 / f64::from(rate) - ms } else { ms }
}
