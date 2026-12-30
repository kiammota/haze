// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Map a Playlist clip's sample, fades and gain onto the waveform renderer.

use model::Clip;
use theme::waves::Waves;
use ui::{Canvas, Color, Rect};

use crate::playlist::{self as pl, PGeom};
use crate::session::Session;

use super::{render_window, Source};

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
    // A playhead repaint can also damage the clock far away from the clip. Render
    // each intersecting region separately so the gap never becomes waveform work.
    let regions: Vec<_> = canvas
        .paint_regions_in(body.intersect(&grid.grid))
        .collect();
    for region in regions {
        canvas.push_clip(region);
        render_clip_region(
            canvas, session, grid, clip, channel, extent, body, colour, colours,
        );
        canvas.pop_clip();
    }
}

#[allow(clippy::too_many_arguments)]
fn render_clip_region(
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
    let Some(row) = s.project.channels.iter().position(|c| c.index == ch) else {
        return;
    };
    let channel = &s.project.channels[row];
    let Some(path) = channel.sample_path.as_deref() else {
        return;
    };
    let want_tones = colours.is_some_and(|(w, _)| w.on());
    let raw_wave = s.samples.display_wave(&s.settings, path);
    let processed = s.samples.channel_wave(&s.plugins, ch, row, want_tones);
    let (w0, w1) = pl::window(s, c);
    let rev = c.reversed();
    let ppt = f64::from(g.ppt);
    let ms_per_x = pl::to_src(s, c.source, 1.0) * pl::clip_pitch_speed(s, c) / ppt;
    if !ms_per_x.is_finite() || ms_per_x <= 0.0 || w1 <= w0 {
        return;
    }
    let bounds = body.intersect(&g.grid);
    let (wave, source, window, tones) = if let Some(cw) = processed {
        let raw_frames = raw_wave.as_ref().map_or(0.0, |w| w.frames as f64);
        let raw_ms = raw_wave
            .as_ref()
            .map(|w| w.secs() * 1000.0)
            .filter(|&ms| ms > 0.0);
        let stretched =
            raw_frames > 0.0 && cw.file_frames > 0.0 && (cw.file_frames - raw_frames).abs() > 1.0;
        let frames_per_ms = match raw_ms {
            Some(ms) if stretched => cw.file_frames / ms,
            _ => f64::from(cw.wave.rate) / 1000.0,
        };
        let source = clip_source_processed(
            (w0, w1),
            cw.wave.frames,
            frames_per_ms,
            rev,
            cw.start_offset,
            ms_per_x,
            (body_x, body_w),
        );
        (
            cw.wave,
            source,
            None,
            if want_tones { cw.tones } else { None },
        )
    } else {
        let Some(wave) = raw_wave else { return };
        let sample_reversed = channel.sound.fx.flags & model::SampleFx::REVERSE != 0;
        let source = clip_source(
            (w0, w1),
            wave.frames,
            wave.rate,
            rev,
            sample_reversed,
            ms_per_x,
            (body_x, body_w),
        );
        let window = if wave.pcm().is_none()
            && source.frames_per_x.abs() / f64::from(canvas.scale.max(1.0)) < wave.per as f64
        {
            canvas
                .paint_bounds()
                .map(|paint| bounds.intersect(&paint))
                .filter(|visible| !visible.is_empty())
                .and_then(|visible| {
                    let a = source.frame(f64::from(visible.x));
                    let b = source.frame(f64::from(visible.right()));
                    let first = (a.min(b).floor() - 2.0).max(0.0) as usize;
                    let end = (a.max(b).ceil() + 2.0).max(0.0) as usize;
                    s.samples
                        .display_window(&s.settings, path, first, end, wave.frames)
                })
        } else {
            None
        };
        let tones = want_tones
            .then(|| s.samples.display_tones(&s.settings, path))
            .flatten();
        (wave, source, window, tones)
    };
    let (clip_start, clip_end) = c.precise_range();
    let side = body_x - g.x64(clip_start);
    let fade_ms = pl::fade_ms_per_tick(s);
    let total_ms = (clip_end - clip_start) * fade_ms;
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
    let pixel = 1.0 / f64::from(canvas.scale.max(1.0));
    let mut colour_at = |x: f64| {
        let (Some((waves, dim)), Some(tones)) = (colours, tones.as_ref()) else {
            return col;
        };
        let a = source.frame(x);
        let b = source.frame(x + pixel);
        let t = tones.span(a.min(b), a.max(b));
        waves.colour(t.centroid(), t.band_powers()).map_or(col, dim)
    };
    let colour_fn = tones
        .as_ref()
        .map(|_| &mut colour_at as &mut dyn FnMut(f64) -> Color);
    render_window(
        canvas, &wave, body, bounds, source, window, shape, col, colour_fn,
    );
}

fn clip_source(
    window: (f64, f64),
    frames: usize,
    rate: u32,
    clip_reversed: bool,
    sample_reversed: bool,
    ms_per_x: f64,
    extent: (f64, f64),
) -> Source {
    let (w0, w1) = window;
    let (x0, width) = extent;
    let frames_per_ms = f64::from(rate) / 1000.0;
    let first_ms = waveform_source_ms(
        if clip_reversed { w1 } else { w0 },
        frames,
        rate,
        sample_reversed,
    );
    let direction = if clip_reversed ^ sample_reversed {
        -1.0
    } else {
        1.0
    };
    Source {
        x0,
        x1: x0 + width.min((w1 - w0) / ms_per_x),
        frame0: first_ms * frames_per_ms,
        frames_per_x: direction * ms_per_x * frames_per_ms,
    }
}

fn clip_source_processed(
    window: (f64, f64),
    frames: usize,
    frames_per_ms: f64,
    clip_reversed: bool,
    start_offset: f32,
    ms_per_x: f64,
    extent: (f64, f64),
) -> Source {
    let (w0, w1) = window;
    let (x0, width) = extent;
    let offset_frames = f64::from(start_offset.clamp(0.0, 1.0)) * frames as f64;
    let frame0 = if clip_reversed {
        w1 * frames_per_ms - offset_frames
    } else {
        offset_frames + w0 * frames_per_ms
    };
    let direction = if clip_reversed { -1.0 } else { 1.0 };
    Source {
        x0,
        x1: x0 + width.min((w1 - w0) / ms_per_x),
        frame0,
        frames_per_x: direction * ms_per_x * frames_per_ms,
    }
}

pub(super) fn waveform_source_ms(ms: f64, frames: usize, rate: u32, reversed: bool) -> f64 {
    if reversed && rate != 0 {
        frames as f64 * 1000.0 / f64::from(rate) - ms
    } else {
        ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_and_clip_reverse_compose_on_the_trimmed_pitched_window() {
        // The window already reflects the sample's start/length and stretch settings; ms_per_x also
        // includes source conversion and the clip's pitch.
        let map = |clip_reverse, sample_reverse| {
            clip_source(
                (125.0, 625.0),
                96_000,
                48_000,
                clip_reverse,
                sample_reverse,
                5.0,
                (11.0, 200.0),
            )
        };
        let forward = map(false, false);
        assert_eq!(
            (forward.frame0, forward.frames_per_x, forward.x1),
            (6_000.0, 240.0, 111.0)
        );

        let channel_reverse = map(false, true);
        assert_eq!(
            (channel_reverse.frame0, channel_reverse.frames_per_x),
            (90_000.0, -240.0)
        );

        let clip_reverse = map(true, false);
        assert_eq!(
            (clip_reverse.frame0, clip_reverse.frames_per_x),
            (30_000.0, -240.0)
        );

        let both = map(true, true);
        assert_eq!((both.frame0, both.frames_per_x), (66_000.0, 240.0));
    }

    #[test]
    fn reverse_keeps_real_clip_cut_offset_pitch_and_stretch_mapping() {
        let mut app = crate::app::App::new(None);
        let row = app
            .state
            .session
            .project
            .channels
            .iter()
            .position(|ch| ch.kind.is_sampler())
            .unwrap();
        let channel = app.state.session.project.channels[row].index;
        app.state.session.project.project_mut_for_test().channels[row]
            .sound
            .set_stretch_multiplier(2.0);
        let mut clip = model::Clip::new(0, 960, 0, model::ClipSource::Channel(channel));
        clip.window = Some((125.0, 625.0));
        clip.set_pitch_semitones(12);

        let (w0, w1) = pl::window(&app.state.session, &clip);
        let pitch_speed = pl::clip_pitch_speed(&app.state.session, &clip);
        let ms_per_x = pl::to_src(&app.state.session, clip.source, 1.0) * pitch_speed / 10.0;
        assert_eq!((w0, w1, pitch_speed), (125.0, 625.0, 2.0));
        assert!(
            app.state.session.project.channels[row]
                .sound
                .stretch_multiplier()
                > 1.99
        );

        let source = clip_source(
            (w0, w1),
            96_000,
            48_000,
            true,
            true,
            ms_per_x,
            (11.0, 200.0),
        );
        let frames_per_ms = 48.0;
        assert_eq!(source.frame0, (2000.0 - w1) * frames_per_ms);
        assert_eq!(source.frames_per_x, ms_per_x * frames_per_ms);
        assert_eq!(source.x1, 11.0 + 200.0_f64.min((w1 - w0) / ms_per_x));
    }
}
