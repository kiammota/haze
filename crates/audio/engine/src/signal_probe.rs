// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Opt-in stage-by-stage signal instrumentation for diagnosing live playback vs offline export divergence.
//!
//! When `Engine::set_signal_probe` is left `None`, zero overhead is incurred on the audio path. When enabled for a
//! diagnostic run, every major DSP boundary records sample peak, RMS, 4x inter-sample true peak, and clipping count.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

const TP_RING: usize = 7;

/// 8-tap Blackman-sinc 4x polyphase FIR coefficients for inter-sample true-peak estimation (phases 0.25, 0.50, 0.75).
fn true_peak_taps() -> &'static [[f64; 8]; 3] {
    static TAPS: OnceLock<[[f64; 8]; 3]> = OnceLock::new();
    TAPS.get_or_init(|| {
        let half = 4.0f64;
        std::array::from_fn(|phase| {
            let mu = 0.25 * (phase + 1) as f64;
            let mut row = [0.0f64; 8];
            let mut sum = 0.0;
            for (k, slot) in row.iter_mut().enumerate() {
                let t = k as f64 - (3.0 + mu);
                let sinc = if t == 0.0 {
                    1.0
                } else {
                    (std::f64::consts::PI * t).sin() / (std::f64::consts::PI * t)
                };
                let x = std::f64::consts::PI * t / half;
                let win = 0.42 + 0.5 * x.cos() + 0.08 * (2.0 * x).cos();
                *slot = sinc * win;
                sum += *slot;
            }
            let inv = if sum != 0.0 { 1.0 / sum } else { 1.0 };
            std::array::from_fn(|k| row[k] * inv)
        })
    })
}

/// Accumulated amplitude, RMS, true-peak, and clipping statistics for an audio stream at one pipeline stage.
#[derive(Debug, Clone)]
pub struct SignalStats {
    pub frames: u64,
    pub peak: [f64; 2],
    pub true_peak: [f64; 2],
    pub sum_sq: [f64; 2],
    pub clipped: u64,
    pub non_finite: u64,
    tp_hist: [[f64; TP_RING]; 2],
    tp_pos: usize,
}

impl Default for SignalStats {
    fn default() -> Self {
        Self {
            frames: 0,
            peak: [0.0; 2],
            true_peak: [0.0; 2],
            sum_sq: [0.0; 2],
            clipped: 0,
            non_finite: 0,
            tp_hist: [[0.0; TP_RING]; 2],
            tp_pos: 0,
        }
    }
}

impl SignalStats {
    /// Accumulates interleaved stereo frames (`[L, R, ...]`).
    pub fn push_interleaved(&mut self, stereo: &[f32]) {
        let taps = true_peak_taps();
        for frame in stereo.as_chunks::<2>().0 {
            self.push_frame(f64::from(frame[0]), f64::from(frame[1]), taps);
        }
    }

    /// Accumulates up to `limit` total frames when `limit > 0` (0 means unlimited).
    pub fn push_interleaved_limited(&mut self, stereo: &[f32], limit: u64) {
        let avail = stereo.len() / 2;
        let take = if limit == 0 {
            avail
        } else {
            let rem = limit.saturating_sub(self.frames) as usize;
            avail.min(rem)
        };
        if take > 0 {
            self.push_interleaved(&stereo[..take * 2]);
        }
    }

    /// Accumulates multi-channel frames taking the first stereo pair (`width >= 2`) or duplicating mono (`width == 1`).
    pub fn push_wide(&mut self, interleaved: &[f32], width: usize) {
        self.push_wide_limited(interleaved, width, 0);
    }

    /// Accumulates multi-channel frames up to `limit` total frames when `limit > 0`.
    pub fn push_wide_limited(&mut self, interleaved: &[f32], width: usize, limit: u64) {
        if width == 0 {
            return;
        }
        let avail = interleaved.len() / width;
        let take = if limit == 0 {
            avail
        } else {
            let rem = limit.saturating_sub(self.frames) as usize;
            avail.min(rem)
        };
        if take == 0 {
            return;
        }
        let taps = true_peak_taps();
        for frame in interleaved[..take * width].chunks_exact(width) {
            let l = f64::from(frame[0]);
            let r = f64::from(if width > 1 { frame[1] } else { frame[0] });
            self.push_frame(l, r, taps);
        }
    }

    #[inline]
    fn push_frame(&mut self, l: f64, r: f64, taps: &[[f64; 8]; 3]) {
        self.frames += 1;
        if !l.is_finite() || !r.is_finite() {
            self.non_finite += 1;
            return;
        }
        let al = l.abs();
        let ar = r.abs();
        self.peak[0] = self.peak[0].max(al);
        self.peak[1] = self.peak[1].max(ar);
        self.true_peak[0] = self.true_peak[0].max(al);
        self.true_peak[1] = self.true_peak[1].max(ar);
        if al > 1.0 {
            self.clipped += 1;
        }
        if ar > 1.0 {
            self.clipped += 1;
        }
        self.sum_sq[0] += l * l;
        self.sum_sq[1] += r * r;

        let pos = self.tp_pos;
        for phase in taps {
            let mut yl = l * phase[7];
            let mut yr = r * phase[7];
            for (k, &coef) in phase[..7].iter().enumerate() {
                let idx = (pos + k) % TP_RING;
                yl += self.tp_hist[0][idx] * coef;
                yr += self.tp_hist[1][idx] * coef;
            }
            self.true_peak[0] = self.true_peak[0].max(yl.abs());
            self.true_peak[1] = self.true_peak[1].max(yr.abs());
        }
        self.tp_hist[0][pos] = l;
        self.tp_hist[1][pos] = r;
        self.tp_pos = (pos + 1) % TP_RING;
    }

    pub fn peak_max(&self) -> f64 {
        self.peak[0].max(self.peak[1])
    }

    pub fn true_peak_max(&self) -> f64 {
        self.true_peak[0].max(self.true_peak[1])
    }

    pub fn rms_stereo(&self) -> f64 {
        if self.frames == 0 {
            0.0
        } else {
            ((self.sum_sq[0] + self.sum_sq[1]) / (2.0 * self.frames as f64)).sqrt()
        }
    }

    pub fn peak_db(&self) -> f64 {
        to_db(self.peak_max())
    }

    pub fn true_peak_db(&self) -> f64 {
        to_db(self.true_peak_max())
    }

    pub fn rms_db(&self) -> f64 {
        to_db(self.rms_stereo())
    }

    /// Compares `other` relative to `self` (`other_db - self_db`, e.g. export minus live).
    pub fn delta_db(&self, other: &Self) -> (f64, f64, f64) {
        (
            other.peak_db() - self.peak_db(),
            other.rms_db() - self.rms_db(),
            other.true_peak_db() - self.true_peak_db(),
        )
    }
}

pub fn to_db(linear: f64) -> f64 {
    if linear > 1e-12 {
        20.0 * linear.log10()
    } else {
        -240.0
    }
}

/// Complete per-stage snapshot captured by [`SignalProbe`].
#[derive(Debug, Clone, Default)]
pub struct StageSnapshot {
    /// Hosted instrument output by channel index (post channel level / pad, entering mixer bus).
    pub instruments_by_channel: BTreeMap<usize, SignalStats>,
    /// Combined generator / sampler / audio-clip input entering each mixer track `t` before FX, EQ, or faders.
    pub generators_by_track: BTreeMap<usize, SignalStats>,
    /// Summed generator / sampler outputs across all mixer tracks before any FX, EQ, or faders.
    pub generators_total: SignalStats,
    /// Effect slot input keyed by `(track_index, slot_index)`.
    pub effects_in: BTreeMap<(usize, usize), SignalStats>,
    /// Effect slot output keyed by `(track_index, slot_index)`.
    pub effects_out: BTreeMap<(usize, usize), SignalStats>,
    /// Track 3-band EQ input by track index.
    pub eq_in: BTreeMap<usize, SignalStats>,
    /// Track 3-band EQ output by track index.
    pub eq_out: BTreeMap<usize, SignalStats>,
    /// Individual mixer channel output (post-fader and post-mute) by track index (`t >= 1`).
    pub tracks_out: BTreeMap<usize, SignalStats>,
    /// Bus input signal before processing (`t >= 1` tracks that receive sends from other tracks).
    pub buses_in: BTreeMap<usize, SignalStats>,
    /// Bus output signal post-fader/mute (`t >= 1` tracks that receive sends from other tracks).
    pub buses_out: BTreeMap<usize, SignalStats>,
    /// Master bus (`bus[0]`) after `Engine::mix` and before `main_gain`.
    pub master_pre_gain: SignalStats,
    /// Master output (`self.out`) after `finalize_master_output` applies `main_gain`.
    pub master_post_gain: SignalStats,
    /// Samples delivered from `Engine` (export: written to export vec; live: handed to transport queue).
    pub engine_delivered: SignalStats,
}

/// Thread-safe accumulator attached optionally to [`crate::Engine`] for signal-flow diagnostics.
#[derive(Default)]
pub struct SignalProbe {
    inner: Mutex<StageSnapshot>,
    max_frames: AtomicU64,
    delivered_any: AtomicBool,
}

impl SignalProbe {
    pub fn new() -> Self {
        Self::default()
    }

    /// Caps per-stage capture at `limit` frames (`None` or `Some(0)` = unlimited).
    pub fn set_max_frames(&self, limit: Option<u64>) {
        self.max_frames.store(limit.unwrap_or(0), Ordering::Relaxed);
    }

    pub fn has_delivered(&self) -> bool {
        self.delivered_any.load(Ordering::Acquire)
    }

    pub fn clear(&self) {
        self.delivered_any.store(false, Ordering::Release);
        if let Ok(mut g) = self.inner.lock() {
            *g = StageSnapshot::default();
        }
    }

    pub fn snapshot(&self) -> StageSnapshot {
        self.inner
            .lock()
            .map_or_else(|_| StageSnapshot::default(), |g| g.clone())
    }

    pub fn record_instrument(&self, channel: usize, stereo: &[f32]) {
        let limit = self.max_frames.load(Ordering::Relaxed);
        if let Ok(mut g) = self.inner.lock() {
            g.instruments_by_channel
                .entry(channel)
                .or_default()
                .push_interleaved_limited(stereo, limit);
        }
    }

    pub fn record_generators_total(&self, buses: &[Vec<f32>], len: usize) {
        if len == 0 {
            return;
        }
        let limit = self.max_frames.load(Ordering::Relaxed);
        let samples = len * 2;
        let mut summed = vec![0.0f32; samples];
        if let Ok(mut g) = self.inner.lock() {
            let cap_take = if limit == 0 {
                len
            } else {
                len.min(limit.saturating_sub(g.generators_total.frames) as usize)
            };
            if cap_take == 0 {
                return;
            }
            let cap_samples = cap_take * 2;
            for (t, bus) in buses.iter().enumerate() {
                if bus.len() >= samples && bus[..cap_samples].iter().any(|&s| s != 0.0) {
                    g.generators_by_track
                        .entry(t)
                        .or_default()
                        .push_interleaved_limited(&bus[..cap_samples], limit);
                    for (acc, &v) in summed[..cap_samples].iter_mut().zip(&bus[..cap_samples]) {
                        *acc += v;
                    }
                }
            }
            g.generators_total.push_interleaved(&summed[..cap_samples]);
        }
    }

    pub fn record_effect_in(&self, track: usize, slot: usize, stereo: &[f32]) {
        let limit = self.max_frames.load(Ordering::Relaxed);
        if let Ok(mut g) = self.inner.lock() {
            g.effects_in
                .entry((track, slot))
                .or_default()
                .push_interleaved_limited(stereo, limit);
        }
    }

    pub fn record_effect_out(&self, track: usize, slot: usize, stereo: &[f32]) {
        let limit = self.max_frames.load(Ordering::Relaxed);
        if let Ok(mut g) = self.inner.lock() {
            g.effects_out
                .entry((track, slot))
                .or_default()
                .push_interleaved_limited(stereo, limit);
        }
    }

    pub fn record_eq(&self, track: usize, input: &[f32], after: bool) {
        let limit = self.max_frames.load(Ordering::Relaxed);
        if let Ok(mut g) = self.inner.lock() {
            let map = if after { &mut g.eq_out } else { &mut g.eq_in };
            map.entry(track)
                .or_default()
                .push_interleaved_limited(input, limit);
        }
    }

    pub fn record_bus_in(&self, track: usize, stereo: &[f32]) {
        let limit = self.max_frames.load(Ordering::Relaxed);
        if let Ok(mut g) = self.inner.lock() {
            g.buses_in
                .entry(track)
                .or_default()
                .push_interleaved_limited(stereo, limit);
        }
    }

    pub fn record_track_out(&self, track: usize, is_bus: bool, stereo: &[f32]) {
        if track == 0 {
            return;
        }
        let limit = self.max_frames.load(Ordering::Relaxed);
        if let Ok(mut g) = self.inner.lock() {
            g.tracks_out
                .entry(track)
                .or_default()
                .push_interleaved_limited(stereo, limit);
            if is_bus {
                g.buses_out
                    .entry(track)
                    .or_default()
                    .push_interleaved_limited(stereo, limit);
            }
        }
    }

    pub fn record_master_pre_gain(&self, stereo: &[f32]) {
        let limit = self.max_frames.load(Ordering::Relaxed);
        if let Ok(mut g) = self.inner.lock() {
            g.master_pre_gain.push_interleaved_limited(stereo, limit);
        }
    }

    pub fn record_master_post_gain(&self, stereo: &[f32]) {
        let limit = self.max_frames.load(Ordering::Relaxed);
        if let Ok(mut g) = self.inner.lock() {
            g.master_post_gain.push_interleaved_limited(stereo, limit);
        }
    }

    pub fn record_engine_delivered(&self, interleaved: &[f32], width: usize) {
        if !interleaved.is_empty() {
            self.delivered_any.store(true, Ordering::Release);
        }
        let limit = self.max_frames.load(Ordering::Relaxed);
        if let Ok(mut g) = self.inner.lock() {
            g.engine_delivered
                .push_wide_limited(interleaved, width, limit);
        }
    }
}
