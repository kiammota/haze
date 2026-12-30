// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Sample-voice rendering and resampling.

use super::{ChannelState, Voice, KEYBOARD_PREVIEW_LIMIT_SECONDS, RELEASE_SECONDS};
use super::routing::RouteFade;
use crate::laws;
use crate::sample::Sample;
use std::sync::OnceLock;

/// The sampler window and whether to evaluate its weights exactly. Exports
/// retain the original double-precision formula.
#[derive(Clone, Copy)]
pub(super) struct Resampling {
    width: f64,
    exact: bool,
}

impl Resampling {
    pub(super) fn new(width: f64, exact: bool) -> Self {
        Self { width, exact }
    }
}

// Live playback interpolates the same sinc and Blackman functions used for
// exports. At 4096 points per source frame the sinc interpolation error is
// below 3e-8 per coefficient. Windows wider than the table use the formula.
const SINC_RES: usize = 4096;
const SINC_SPAN: usize = 32;
const WINDOW_RES: usize = 8192;
const PHASES: usize = 4096;
const TAPS: usize = 27;
const SIN_CYCLE: usize = 16384;

struct Tables {
    sinc: Box<[f64]>,
    window: Box<[f64]>,
    /// Window divided by pi times the tap distance, in contiguous phase rows.
    factors: Box<[[f64; TAPS]]>,
    sin: Box<[f64]>,
}

static TABLES: OnceLock<Tables> = OnceLock::new();

impl Tables {
    fn new() -> Self {
        let sinc = (0..=SINC_SPAN * SINC_RES + 1)
            .map(|i| sinc(i as f64 / SINC_RES as f64))
            .collect();
        let window = (0..=WINDOW_RES + 1)
            .map(|i| blackman(i as f64 / WINDOW_RES as f64, 1.0))
            .collect();
        let factors = (0..=PHASES)
            .map(|phase| {
                let fraction = phase as f64 / PHASES as f64 - 0.5;
                std::array::from_fn(|tap| {
                    let distance = tap as f64 - 13.0 - fraction;
                    if tap == 13 {
                        0.0
                    } else {
                        blackman(distance, 13.5) / (std::f64::consts::PI * distance)
                    }
                })
            })
            .collect();
        let sin = (0..=SIN_CYCLE + 1)
            .map(|i| (std::f64::consts::TAU * (i % SIN_CYCLE) as f64 / SIN_CYCLE as f64).sin())
            .collect();
        Self {
            sinc,
            window,
            factors,
            sin,
        }
    }

    #[inline]
    fn interpolate(table: &[f64], position: f64) -> f64 {
        let i = position as usize;
        let a = table[i];
        a + (table[i + 1] - a) * (position - i as f64)
    }

    #[inline]
    fn weight(&self, t: f64, scale: f64, w: f64) -> f64 {
        let t = t.abs();
        if t >= w {
            return 0.0;
        }
        let s = Self::interpolate(&self.sinc, t / scale * SINC_RES as f64);
        let window = Self::interpolate(&self.window, t / w * WINDOW_RES as f64);
        s / scale * window
    }

    /// Sine of pi*x, with a periodic table so negative phases wrap safely.
    #[inline]
    fn sin_pi(&self, x: f64) -> f64 {
        let phase = (x * 0.5).rem_euclid(1.0) * SIN_CYCLE as f64;
        Self::interpolate(&self.sin, phase)
    }

    /// Render the standard window using a sine recurrence across adjacent taps.
    /// The factor rows are contiguous, avoiding scattered reads of both kernel
    /// tables for every tap. `rotation` is sin/cos(pi / scale) for this span.
    #[inline]
    fn frame(&self, sample: &Sample, pos: f64, scale: f64, rotation: (f64, f64)) -> (f32, f32) {
        let center = pos.round() as usize;
        let fraction = pos - center as f64;
        let phase = ((fraction + 0.5) * PHASES as f64).clamp(0.0, PHASES as f64);
        let row = (phase as usize).min(PHASES - 1);
        let blend = phase - row as f64;
        let (a, b) = (&self.factors[row], &self.factors[row + 1]);
        let start = center.saturating_sub(13);
        let end = center.saturating_add(13).min(sample.frames() - 1);
        let first_tap = 13 - (center - start);
        let first_angle = (first_tap as f64 - 13.0 - fraction) / scale;
        let (mut sin, mut cos) = (self.sin_pi(first_angle), self.sin_pi(first_angle + 0.5));
        let (sin_step, cos_step) = rotation;
        let (mut l, mut r) = (0.0, 0.0);
        for (index, tap) in (start..=end).zip(first_tap..) {
            let k = if tap == 13 {
                self.weight(fraction, scale, 13.5)
            } else {
                sin * (a[tap] + (b[tap] - a[tap]) * blend)
            };
            l += f64::from(sample.left[index]) * k;
            r += f64::from(sample.right[index]) * k;
            (sin, cos) = (
                sin * cos_step + cos * sin_step,
                cos * cos_step - sin * sin_step,
            );
        }
        (l as f32, r as f32)
    }
}

/// Called when an engine is built, before its first audio callback.
pub(super) fn prepare() {
    TABLES.get_or_init(Tables::new);
}

#[inline]
fn sinc_frame(s: &Sample, pos: f64, scale: f64, w: f64, tables: Option<&Tables>) -> (f32, f32) {
    let i0 = (pos - w).ceil().max(0.0) as usize;
    let i1 = ((pos + w).floor() as usize).min(s.frames() - 1);
    match tables {
        Some(tables) => sum_sinc(s, pos, i0, i1, |t| tables.weight(t, scale, w)),
        None => sum_sinc(s, pos, i0, i1, |t| sinc(t / scale) / scale * blackman(t, w)),
    }
}

#[inline]
fn sum_sinc(s: &Sample, pos: f64, i0: usize, i1: usize, weight: impl Fn(f64) -> f64) -> (f32, f32) {
    let (mut l, mut r) = (0.0f64, 0.0f64);
    for i in i0..=i1 {
        let k = weight(i as f64 - pos);
        l += f64::from(s.left[i]) * k;
        r += f64::from(s.right[i]) * k;
    }
    (l as f32, r as f32)
}

pub(super) fn render_voice(
    v: &mut Voice,
    channels: &[ChannelState],
    bus: &mut [Vec<f32>],
    span: usize,
    offset: usize,
    end: usize,
    resampling: Resampling,
) -> bool {
    let output = VoiceOutput::routed(bus, &channels[v.channel]);
    render_voice_into(v, channels, output, span, offset, end, resampling)
}

/// One voice's mixer input. During a route change, the same rendered sample is
/// distributed to both inputs, preserving its phase and avoiding a second render.
pub(super) struct VoiceOutput<'a> {
    current: &'a mut [f32],
    previous: Option<(&'a mut [f32], RouteFade)>,
}

impl<'a> VoiceOutput<'a> {
    pub(super) fn plain(current: &'a mut [f32]) -> Self {
        Self {
            current,
            previous: None,
        }
    }

    pub(super) fn routed(bus: &'a mut [Vec<f32>], channel: &ChannelState) -> Self {
        let current = channel.insert;
        let Some(fade) = channel.route_fade.filter(|fade| fade.from != current) else {
            return Self::plain(&mut bus[current]);
        };
        let (low, high) = bus.split_at_mut(current.max(fade.from));
        let (current, previous) = if current < fade.from {
            (&mut low[current], &mut high[0])
        } else {
            (&mut high[0], &mut low[fade.from])
        };
        Self {
            current,
            previous: Some((previous, fade)),
        }
    }

    #[inline]
    fn add(&mut self, frame: usize, left: f32, right: f32) {
        if let Some((previous, fade)) = &mut self.previous {
            let gain = fade.target_gain(frame);
            previous[2 * frame] += left * (1.0 - gain);
            previous[2 * frame + 1] += right * (1.0 - gain);
            self.current[2 * frame] += left * gain;
            self.current[2 * frame + 1] += right * gain;
        } else {
            self.current[2 * frame] += left;
            self.current[2 * frame + 1] += right;
        }
    }

    /// Add a voice rendered on a worker to the same route used by the serial path.
    pub(super) fn add_buffer(&mut self, samples: &[f32]) {
        if self.previous.is_none() {
            for (dst, src) in self.current.iter_mut().zip(samples) {
                *dst += *src;
            }
        } else {
            for (frame, pair) in samples.as_chunks::<2>().0.iter().enumerate() {
                self.add(frame, pair[0], pair[1]);
            }
        }
    }
}

/// `render_voice` into `out`, its track's input (or a buffer of its own, added into it later).
pub(super) fn render_voice_into(
    v: &mut Voice,
    channels: &[ChannelState],
    mut output: VoiceOutput<'_>,
    span: usize,
    offset: usize,
    end: usize,
    resampling: Resampling,
) -> bool {
    v.activity_peak = 0.0;
    let span_len = end.saturating_sub(offset);
    if v.delay_frames >= span_len {
        v.delay_frames -= span_len;
        return true;
    }
    let offset = offset + v.delay_frames;
    v.delay_frames = 0;
    let cut_here = v.cut_after.is_some_and(|n| n <= end.saturating_sub(offset));
    let end = if let Some(n) = v.cut_after.as_mut() {
        let len = end.saturating_sub(offset);
        let n_here = (*n).min(len);
        *n = n.saturating_sub(len);
        offset + n_here
    } else {
        end
    };
    let ch = &channels[v.channel];
    let Some(s) = ch.buffer(v.buf) else {
        return false;
    };
    let n = s.frames();
    let glide = ch.ramp.filter(|r| v.serial < r.id);
    // A layer's note: the layer's volume and crossfade gain multiply, its pan and pitch add (spec: audio/note-rules.md
    // "Layer channels").
    let layer = v
        .via
        .and_then(|w| channels.get(w.layer).map(|l| (l.layer_adds(), w.gain)));
    let (lv, lp) = layer.map_or((1.0, 0.0), |(a, g)| (a.volume * g, a.pan));
    let target = ch.start_gain_via(v.vel, v.pan, layer);
    if glide.is_none() && target != v.dest {
        // Any edit smooths over this span (a control point's glide is handled per frame below).
        let len = end.saturating_sub(offset).max(1) as u32;
        v.dest = target;
        v.delta = (
            (target.0 - v.gain.0) / len as f32,
            (target.1 - v.gain.1) / len as f32,
        );
        v.ramp_left = len;
    }
    let (mut gl, mut gr) = v.gain;
    let (dl, dr) = v.delta;
    let mut left = v.ramp_left;
    let base_step = ch.base_rate * v.step * layer.map_or(1.0, |(a, _)| laws::cents_rate(a.cents));
    let mut step = base_step;
    // Rate 1 copies samples only while the position is whole (a voice that was pitched keeps its fraction).
    let exact = step == 1.0 && v.pos.fract() == 0.0 && ch.pitch_env.is_none();
    let mut scale = step.max(1.0);
    let w = resampling.width;
    // `get` is non-blocking. The builder prepares the tables before playback.
    let tables = (!resampling.exact && w > 1.0 && w <= SINC_SPAN as f64)
        .then(|| TABLES.get().expect("resampler prepared by engine builder"));
    // Pitch envelopes vary the scale per frame and retain the general kernel.
    let rotation = (tables.is_some() && w == 13.5 && ch.pitch_env.is_none())
        .then(|| (std::f64::consts::PI / scale).sin_cos());
    let off_s = v.off.map(|o| o as f64 * ch.frame_s);
    // A keyboard note using a long volume-envelope release still has a preview deadline.
    let preview_fade = v.live.and(v.off).map(|off| {
        let fade = (RELEASE_SECONDS / ch.frame_s).round().max(1.0) as u32;
        let limit = (KEYBOARD_PREVIEW_LIMIT_SECONDS as f64 / ch.frame_s).round() as u64;
        (limit.saturating_sub(u64::from(fade)).max(off), fade)
    });
    let mut pos = v.pos;
    for f in offset..end {
        if pos >= n as f64 {
            v.pos = pos;
            v.gain = (gl, gr);
            // Keep the final non-silent tick available to the Playlist meter.
            return v.playlist_track.is_some() && v.activity_peak > 0.0;
        }
        let t_s = v.age as f64 * ch.frame_s;
        if v.release.is_none()
            && let Some((_, fade)) = preview_fade.filter(|(at, _)| v.age >= *at)
        {
            v.release = Some((fade, fade));
        }
        let shape = v.shape.map_or(1.0, |s| s.at(v.age));
        v.age += 1;
        let env_gain = match &ch.vol_env {
            None => 1.0,
            Some(p) => match p.level(t_s, off_s) {
                Some(l) => l as f32,
                None => {
                    v.pos = pos;
                    v.gain = (gl, gr);
                    v.ramp_left = left;
                    return v.playlist_track.is_some() && v.activity_peak > 0.0;
                }
            },
        };
        if let Some(p) = &ch.pitch_env {
            step = base_step * 2f64.powf(p.level(t_s, off_s).unwrap_or(0.0) * p.amount / 1200.0);
            scale = step.max(1.0);
        }
        let fade = match v.release.as_mut() {
            None => 1.0,
            Some((0, _)) => return false,
            Some((left, len)) => {
                *left -= 1;
                *left as f32 / *len as f32
            }
        };
        let (l, r) = if exact {
            let i = pos as usize;
            (s.left[i], s.right[i])
        } else if w <= 1.0 {
            // Linear (an export's 2-point resampling).
            let i = pos as usize;
            let (j, x) = ((i + 1).min(n - 1), (pos - i as f64) as f32);
            (
                s.left[i] + (s.left[j] - s.left[i]) * x,
                s.right[i] + (s.right[j] - s.right[i]) * x,
            )
        } else if let (Some(tables), Some(rotation)) = (tables, rotation) {
            tables.frame(s, pos, scale, rotation)
        } else {
            sinc_frame(s, pos, scale, w, tables)
        };
        if let Some(r) = glide {
            // The volume parameter glides linearly and the volume law applies to it; the pan glides linearly
            // in the left / right gains (spec: audio/pattern-controls.md).
            let frames = f64::from(r.pos) + (f - span) as f64 + 1.0;
            let g = ch.vol_gain(r.v0 + (r.v1 - r.v0) * r.volume_at(frames)) * v.vel * lv;
            let law = ch.pan_law;
            let (a, b) = (
                laws::channel_pan_law(ch.pan_of(r.p0) + v.pan + lp, law),
                laws::channel_pan_law(ch.pan_of(r.p1) + v.pan + lp, law),
            );
            let x = r.pan_at(frames);
            let (pl, pr) = (a.0 + (b.0 - a.0) * x, a.1 + (b.1 - a.1) * x);
            (gl, gr) = ((g * pl) as f32, (g * pr) as f32);
            v.dest = (gl, gr);
            left = 0;
        } else if left > 0 {
            gl += dl;
            gr += dr;
            left -= 1;
            if left == 0 {
                (gl, gr) = v.dest;
            }
        }
        let (l, r) = (
            l * gl * fade * env_gain * shape,
            r * gr * fade * env_gain * shape,
        );
        output.add(f, l, r);
        v.activity_peak = v.activity_peak.max(l.abs()).max(r.abs());
        pos += step;
    }
    v.pos = pos;
    v.gain = (gl, gr);
    v.ramp_left = left;
    !cut_here && (pos < n as f64 || (v.playlist_track.is_some() && v.activity_peak > 0.0))
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

fn blackman(t: f64, w: f64) -> f64 {
    if t.abs() >= w {
        return 0.0;
    }
    let x = std::f64::consts::PI * t / w;
    0.42 + 0.5 * x.cos() + 0.08 * (2.0 * x).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference(s: &Sample, pos: f64, scale: f64, w: f64) -> (f32, f32) {
        let i0 = (pos - w).ceil().max(0.0) as usize;
        let i1 = ((pos + w).floor() as usize).min(s.frames() - 1);
        let (mut l, mut r) = (0.0f64, 0.0f64);
        for i in i0..=i1 {
            let t = i as f64 - pos;
            let k = sinc(t / scale) / scale * blackman(t, w);
            l += f64::from(s.left[i]) * k;
            r += f64::from(s.right[i]) * k;
        }
        (l as f32, r as f32)
    }

    fn signal() -> Sample {
        let left = (0..1024)
            .map(|i| (i as f64 * 0.47).sin() as f32 * 0.75)
            .collect();
        let right = (0..1024)
            .map(|i| (i as f64 * 2.81).cos() as f32 * 0.5)
            .collect();
        Sample {
            rate: 48_000,
            left,
            right,
        }
    }

    #[test]
    fn interpolated_weights_match_the_windowed_sinc() {
        let tables = Tables::new();
        let mut error = 0.0f64;
        for w in [1.0001, 2.0, 13.5, 31.99, 32.0] {
            for scale in [1.0, 1.01, 1.5, 2.0, 4.0, 128.0] {
                for i in 0..=20_000 {
                    let t = w * (i as f64 / 20_000.0);
                    let expected = sinc(t / scale) / scale * blackman(t, w);
                    error = error.max((tables.weight(t, scale, w) - expected).abs());
                    assert_eq!(tables.weight(t, scale, w), tables.weight(-t, scale, w));
                }
            }
        }
        assert!(error < 5e-8, "maximum coefficient error {error}");
    }

    #[test]
    fn live_and_export_sinc_match_reference_at_edges_and_fractional_rates() {
        let tables = Tables::new();
        let signal = signal();
        let mut max_error = 0.0f64;
        let mut sum_error = 0.0f64;
        let mut count = 0;
        for w in [1.25, 13.5, 31.99, 64.0] {
            for scale in [1.0, 1.0001, 1.3, 2.0, 5.75, 100.0] {
                for i in 0..1024 {
                    // Include both edges and a broad range of fractional positions.
                    let pos = i as f64 + ((i * 77 % 1024) as f64 / 1024.0);
                    let expected = reference(&signal, pos, scale, w);
                    let exact = sinc_frame(&signal, pos, scale, w, None);
                    assert_eq!(
                        (exact.0.to_bits(), exact.1.to_bits()),
                        (expected.0.to_bits(), expected.1.to_bits())
                    );
                    let live = sinc_frame(
                        &signal,
                        pos,
                        scale,
                        w,
                        (w <= SINC_SPAN as f64).then_some(&tables),
                    );
                    for (a, b) in [(live.0, expected.0), (live.1, expected.1)] {
                        let err = f64::from(a) - f64::from(b);
                        max_error = max_error.max(err.abs());
                        sum_error += err * err;
                        count += 1;
                    }
                }
            }
        }
        let rms = (sum_error / count as f64).sqrt();
        assert!(
            max_error < 2e-6 && rms < 3e-7,
            "maximum {max_error}, RMS {rms}"
        );
    }

    #[test]
    fn contiguous_live_kernel_matches_the_reference() {
        let tables = Tables::new();
        let sample = signal();
        let (mut max, mut square, mut count) = (0.0f64, 0.0f64, 0usize);
        for scale in [1.0, 1.00001, 1.13, 1.5, 2.0, 3.7, 10.0, 128.0] {
            let rotation = (std::f64::consts::PI / scale).sin_cos();
            for i in 0..1024 {
                let pos = i as f64 + (i * 77 % 1024) as f64 / 1024.0;
                let expected = reference(&sample, pos, scale, 13.5);
                let actual = tables.frame(&sample, pos, scale, rotation);
                for (a, b) in [(actual.0, expected.0), (actual.1, expected.1)] {
                    let error = f64::from(a) - f64::from(b);
                    max = max.max(error.abs());
                    square += error * error;
                    count += 1;
                }
            }
        }
        let rms = (square / count as f64).sqrt();
        assert!(max < 2e-6 && rms < 3e-7, "maximum {max}, RMS {rms}");
    }
}
