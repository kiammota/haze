// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Sample-voice rendering and resampling.

use super::{ChannelState, Voice, KEYBOARD_PREVIEW_LIMIT_SECONDS, RELEASE_SECONDS};
use crate::laws;

pub(super) fn render_voice(
    v: &mut Voice,
    channels: &[ChannelState],
    bus: &mut [Vec<f32>],
    span: usize,
    offset: usize,
    end: usize,
    w: f64,
) -> bool {
    render_voice_into(v, channels, &mut bus[channels[v.channel].insert], span, offset, end, w)
}

/// `render_voice` into `out`, its track's input (or a buffer of its own, added into it later).
pub(super) fn render_voice_into(
    v: &mut Voice,
    channels: &[ChannelState],
    out: &mut [f32],
    span: usize,
    offset: usize,
    end: usize,
    w: f64,
) -> bool {
    v.activity_peak = 0.0;
    let ch = &channels[v.channel];
    let Some(s) = ch.buffer(v.buf) else { return false };
    let n = s.frames();
    let glide = ch.ramp.filter(|r| v.serial < r.id);
    // A layer's note: the layer's volume and crossfade gain multiply, its pan and pitch add (spec: audio/note-rules.md
    // "Layer channels").
    let layer = v.via.and_then(|w| channels.get(w.layer).map(|l| (l.layer_adds(), w.gain)));
    let (lv, lp) = layer.map_or((1.0, 0.0), |(a, g)| (a.volume * g, a.pan));
    let target = ch.start_gain_via(v.vel, v.pan, layer);
    if glide.is_none() && target != v.dest {
        // Any edit smooths over this span (a control point's glide is handled per frame below).
        let len = end.saturating_sub(offset).max(1) as u32;
        v.dest = target;
        v.delta = ((target.0 - v.gain.0) / len as f32, (target.1 - v.gain.1) / len as f32);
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
            return v.activity_peak > 0.0;
        }
        let t_s = v.age as f64 * ch.frame_s;
        if v.release.is_none() {
            if let Some((_, fade)) = preview_fade.filter(|(at, _)| v.age >= *at) {
                v.release = Some((fade, fade));
            }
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
                    return v.activity_peak > 0.0;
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
            (s.left[i] + (s.left[j] - s.left[i]) * x, s.right[i] + (s.right[j] - s.right[i]) * x)
        } else {
            let i0 = (pos - w).ceil().max(0.0) as usize;
            let i1 = ((pos + w).floor() as usize).min(n - 1);
            let (mut l, mut r) = (0.0f64, 0.0f64);
            for i in i0..=i1 {
                let t = i as f64 - pos;
                let k = sinc(t / scale) / scale * blackman(t, w);
                l += f64::from(s.left[i]) * k;
                r += f64::from(s.right[i]) * k;
            }
            (l as f32, r as f32)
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
        let (l, r) = (l * gl * fade * env_gain * shape, r * gr * fade * env_gain * shape);
        out[f * 2] += l;
        out[f * 2 + 1] += r;
        if v.playlist_track.is_some() {
            v.activity_peak = v.activity_peak.max(l.abs()).max(r.abs());
        }
        pos += step;
    }
    v.pos = pos;
    v.gain = (gl, gr);
    v.ramp_left = left;
    pos < n as f64 || v.activity_peak > 0.0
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
