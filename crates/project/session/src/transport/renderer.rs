// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;
use engine::play_trace::{self as trace, Mark};

use crate::device::{MasterTap, Source};

use super::queue::Queue;
use super::{now_ms, Ctl, Feeder, Pace, PaceReport, Shared, SILENT, STOPPED, MASTER_WAKER};

/// Seconds a stream takes to fade out (pause, stop) or in (resume): no clicks.
const FADE_SECONDS: f64 = 0.006;

/// 8-tap Blackman-sinc 4x polyphase FIR coefficients for inter-sample true-peak estimation (phases 0.25, 0.50, 0.75).
fn true_peak_taps() -> &'static [[f32; 8]; 3] {
    static TAPS: OnceLock<[[f32; 8]; 3]> = OnceLock::new();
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
            std::array::from_fn(|k| (row[k] * inv) as f32)
        })
    })
}

/// Unified Master Bus observer: captures the summed output of all active streams (playback, live notes,
/// instruments, plugins, and File Browser audition) for real-time toolbar and Mixer Master monitoring.
pub(super) struct MasterBusTap(pub(super) Arc<Shared>);

impl MasterTap for MasterBusTap {
    fn on_block(&self, stereo: &[f32], w: usize, block: u64, at: Instant) {
        let prev_l = f32::from_bits(self.0.peak_l.load(Ordering::Relaxed));
        let prev_r = f32::from_bits(self.0.peak_r.load(Ordering::Relaxed));
        let (mut pl, mut pr) = (0.0f32, 0.0f32);
        let (mut tpl, mut tpr) = (0.0f32, 0.0f32);
        let (mut sq_l, mut sq_r) = (0.0f32, 0.0f32);
        let mut clipped = 0u64;
        let mut n = 0usize;
        let taps = true_peak_taps();
        let mut hist_l: [f32; 7] =
            std::array::from_fn(|i| f32::from_bits(self.0.tp_hist[0][i].load(Ordering::Relaxed)));
        let mut hist_r: [f32; 7] =
            std::array::from_fn(|i| f32::from_bits(self.0.tp_hist[1][i].load(Ordering::Relaxed)));
        let mut pos = self.0.tp_pos.load(Ordering::Relaxed) % 7;
        for f in stereo.chunks_exact(w.max(2)) {
            let (l, r) = (f[0], f[1]);
            let (al, ar) = (l.abs(), r.abs());
            pl = pl.max(al);
            pr = pr.max(ar);
            tpl = tpl.max(al);
            tpr = tpr.max(ar);
            if al > 1.0 {
                clipped += 1;
            }
            if ar > 1.0 {
                clipped += 1;
            }
            for phase in taps {
                let (mut yl, mut yr) = (l * phase[7], r * phase[7]);
                for (k, &coef) in phase[..7].iter().enumerate() {
                    let idx = (pos + k) % 7;
                    yl += hist_l[idx] * coef;
                    yr += hist_r[idx] * coef;
                }
                tpl = tpl.max(yl.abs());
                tpr = tpr.max(yr.abs());
            }
            hist_l[pos] = l;
            hist_r[pos] = r;
            pos = (pos + 1) % 7;
            sq_l += l * l;
            sq_r += r * r;
            n += 1;
        }
        for i in 0..7 {
            self.0.tp_hist[0][i].store(hist_l[i].to_bits(), Ordering::Relaxed);
            self.0.tp_hist[1][i].store(hist_r[i].to_bits(), Ordering::Relaxed);
        }
        self.0.tp_pos.store(pos, Ordering::Relaxed);
        let (rl, rr) = if n > 0 {
            ((sq_l / n as f32).sqrt(), (sq_r / n as f32).sqrt())
        } else {
            (0.0, 0.0)
        };
        self.0.peak_l.store(pl.to_bits(), Ordering::Relaxed);
        self.0.peak_r.store(pr.to_bits(), Ordering::Relaxed);
        self.0
            .monitor_peak_l
            .fetch_max(pl.to_bits(), Ordering::Relaxed);
        self.0
            .monitor_peak_r
            .fetch_max(pr.to_bits(), Ordering::Relaxed);
        self.0.true_peak_l.store(tpl.to_bits(), Ordering::Relaxed);
        self.0.true_peak_r.store(tpr.to_bits(), Ordering::Relaxed);
        self.0
            .monitor_true_peak_l
            .fetch_max(tpl.to_bits(), Ordering::Relaxed);
        self.0
            .monitor_true_peak_r
            .fetch_max(tpr.to_bits(), Ordering::Relaxed);
        if clipped > 0 {
            self.0.clipped_samples.fetch_add(clipped, Ordering::Relaxed);
        }
        self.0.rms_l.store(rl.to_bits(), Ordering::Relaxed);
        self.0.rms_r.store(rr.to_bits(), Ordering::Relaxed);
        self.0.master_block.store(block, Ordering::Release);
        #[cfg(any(test, feature = "test-util"))]
        if self.0.signal_check.load(Ordering::Acquire) {
            self.0.signal_blocks.fetch_add(1, Ordering::Relaxed);
            if pl.max(pr) <= 0.001 {
                self.0.silent_blocks.fetch_add(1, Ordering::Relaxed);
            }
        }

        if pl > 0.0 || pr > 0.0 {
            self.0
                .mixer_master_l
                .fetch_max(pl.to_bits(), Ordering::Relaxed);
            self.0
                .mixer_master_r
                .fetch_max(pr.to_bits(), Ordering::Relaxed);
        }
        if let Ok(slot) = self.0.live_probe.try_lock()
            && let Some(probe) = slot.as_ref()
        {
            probe.record_device_block(stereo, w.max(2));
        }
        if (pl > 1e-7 || pr > 1e-7)
            && let Ok(mut t) = self.0.tap.try_lock()
        {
            t.push(
                stereo,
                w,
                block,
                at,
                self.0.sample_rate.load(Ordering::Relaxed),
            );
        }
        let active = pl > 1e-7 || pr > 1e-7;
        let was_active = prev_l > 1e-7 || prev_r > 1e-7;
        if active || was_active {
            crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::MasterMeter);
            if pl > 0.0 || pr > 0.0 {
                crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::Mixer);
            }
            if let Some(wake) = MASTER_WAKER.get() {
                wake();
            }
        }
    }
}

/// What one output stream does per block: copy the queued ticks, fade out what the engine before left queued when
/// another is handed in, publish the position. (Separate from the device so it can be tested without one.)
pub(super) struct Renderer {
    pub(super) queue: Arc<Queue>,
    /// The feeder thread, woken after each block; tests fill the queue in the callback instead (`inline`).
    pub(super) wake: Option<std::thread::Thread>,
    pub(super) inline: Option<Feeder>,
    pub(super) ctl: Arc<Ctl>,
    shared: Arc<Shared>,
    /// The engine it plays (`Slot::epoch`).
    epoch: u64,
    /// Output gain, ramped toward 1 (playing) or 0 (another engine was handed in) by `step` per frame.
    pub(super) gain: f32,
    pub(super) step: f32,
    /// Record block length and ahead-of-device stats (main playback stream only).
    pub(super) stats: bool,
    pub(super) preview: bool,
    /// Standalone unit-test fallback: feed `shared.tap` directly when not running inside `Mix`.
    pub(super) tap: bool,
    /// Its stream let go of it (`Detach`): the device no longer plays it.
    pub(super) detach: Arc<AtomicBool>,
    /// When the device last asked for a block (monitored streams, for `Ahead::gap`).
    asked: Option<Instant>,
    /// A block in the queue's width, for a device of another (opened anew with other pairs while it plays).
    other: Vec<f32>,
    /// The peak of the last block it handed the device: a gap after a silent one is not heard.
    peak: f32,
}

impl Renderer {
    pub(super) fn new(
        queue: Arc<Queue>,
        ctl: Arc<Ctl>,
        shared: Arc<Shared>,
        rate: u32,
    ) -> Renderer {
        let step = (1.0 / (f64::from(rate.max(1)) * FADE_SECONDS)) as f32;
        let other = Vec::with_capacity(queue.w * 2 * 8192);
        Renderer {
            queue,
            wake: None,
            inline: None,
            ctl,
            shared,
            epoch: 0,
            gain: 1.0,
            step,
            stats: false,
            preview: false,
            tap: false,
            detach: Arc::new(AtomicBool::new(false)),
            asked: None,
            other,
            peak: 0.0,
        }
    }

    /// Renders one block (see `render_block`) and copies it to the monitor tap, unless it played nothing.
    #[cfg(test)]
    pub(super) fn render(&mut self, stereo: &mut [f32]) {
        self.render_at(stereo, None);
    }

    fn render_at(&mut self, stereo: &mut [f32], playback_at: Option<Instant>) {
        let played = self.render_block_at(stereo, playback_at);
        if self.preview && played {
            let peak = stereo.iter().fold(0.0f32, |p, x| p.max(x.abs()));
            self.shared
                .preview_peak
                .fetch_max(peak.to_bits(), Ordering::Relaxed);
        }
        if self.tap
            && played
            && let Ok(mut t) = self.shared.tap.try_lock()
        {
            t.push(
                stereo,
                self.queue.w,
                crate::device::blocks(),
                Instant::now(),
                self.shared.sample_rate.load(Ordering::Relaxed),
            );
        }
    }

    /// Goes on to engine `want` once the feeder has a block of it queued (or it has nothing to play): what the engine
    /// before left queued is skipped.
    fn take_epoch(&mut self, want: u64, samples: usize) -> bool {
        let Some(at) = self.queue.start_of(want) else {
            return false;
        };
        let r = self.queue.read.load(Ordering::Relaxed).max(at);
        let ready = self
            .queue
            .visible_written
            .load(Ordering::Acquire)
            .saturating_sub(r)
            >= samples as u64
            || self.queue.ended.load(Ordering::Acquire);
        if !ready {
            return false;
        }
        self.queue.read.store(r, Ordering::Release);
        self.queue.playing.store(want, Ordering::Release);
        self.epoch = want;
        self.gain = if self.queue.fade_in.load(Ordering::Relaxed) {
            0.0
        } else {
            1.0
        };
        true
    }

    /// Plays `stereo.len() / w` frames (interleaved, the queue's `w` channels) from the queue; false when it played
    /// nothing. Once another engine is handed in, what is left of the one before fades out over `FADE_SECONDS` and
    /// the new one follows (from silence when it asked to): the time between is silence, not a dropout.
    #[cfg(test)]
    pub(super) fn render_block(&mut self, stereo: &mut [f32]) -> bool {
        self.render_block_at(stereo, None)
    }

    fn render_block_at(&mut self, stereo: &mut [f32], playback_at: Option<Instant>) -> bool {
        let w = self.queue.w;
        // First: the feeder renders a block ahead of the device's size, which the next engine waits for.
        self.queue
            .block
            .fetch_max(stereo.len() / w, Ordering::Relaxed);
        if let Some(f) = &mut self.inline {
            f.fill(0);
        }
        let want = self.ctl.want.load(Ordering::Acquire);
        // The engine handed in carries on from this one (`Stream::follow`): no fade, the queue read on into it.
        let follow = want != self.epoch && self.ctl.follow.load(Ordering::Acquire) == want;
        if want != self.epoch && !follow && self.gain == 0.0 && !self.take_epoch(want, stereo.len())
        {
            stereo.fill(0.0);
            self.peak = 0.0;
            if let Some(t) = &self.wake {
                t.unpark();
            }
            return false;
        }
        let switching = want != self.epoch;
        let queue_epoch = self.queue.epoch.load(Ordering::Acquire);
        let waiting_for_commit = queue_epoch != self.epoch && queue_epoch != want;
        let target = if switching && !follow { 0.0 } else { 1.0 };
        if self.stats {
            self.shared
                .block
                .store((stereo.len() / w) as u32, Ordering::Relaxed);
        }
        let idle = self.queue.queued() == 0 && self.queue.ended.load(Ordering::Acquire);
        if self.stats && !idle {
            let now = Instant::now();
            self.shared
                .ahead
                .record(self.queue.queued() / w as u64, self.asked.map(|t| now - t));
            self.asked = Some(now);
        }
        // Where the block starts (the playback's position moves from here to its end while the device plays it).
        let from = self.queue.heard();
        let read = self.queue.read.load(Ordering::Relaxed) / w as u64;
        // Fading out, it stops where the next engine's ticks start; carried on, it reads on into them.
        let until = if switching && !follow {
            self.queue.start_of(want)
        } else if waiting_for_commit {
            self.queue.start_of(queue_epoch)
        } else {
            None
        };
        let got = self.queue.pop(stereo, until);
        if follow
            && self
                .queue
                .start_of(want)
                .is_some_and(|at| self.queue.read.load(Ordering::Acquire) >= at)
        {
            self.queue.playing.store(want, Ordering::Release);
            self.epoch = want;
        }
        let ended = self.queue.ended.load(Ordering::Acquire);
        let peak = stereo[..got].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        if got < stereo.len() {
            stereo[got..].fill(0.0);
            if switching && !follow {
                self.gain = 0.0;
            } else if !ended && !waiting_for_commit {
                self.shared.underruns.fetch_add(1, Ordering::Relaxed);
                self.shared.feeder_late.fetch_add(1, Ordering::Relaxed);
                if peak > SILENT || self.peak > SILENT {
                    self.shared.heard.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        self.peak = peak;
        if peak > SILENT {
            self.shared.sound_at.store(now_ms(), Ordering::Relaxed);
        }
        if (!idle || switching)
            && let Some(t) = &self.wake
        {
            t.unpark();
        }
        if ended && self.queue.queued() == 0 && !switching {
            self.ctl.done.store(self.epoch + 1, Ordering::Release);
        }
        if got == 0 {
            return false;
        }
        // Every stream frees the tick records it has played (`heard`); only playback publishes where it is, and not
        // from what an engine before left (the next publishes from its start).
        let heard = self.queue.heard();
        let generation = self.shared.generation.load(Ordering::Acquire);
        if self.ctl.report.load(Ordering::Relaxed)
            && !switching
            && !self.detach.load(Ordering::Acquire)
            && let Some((frame, tick)) = heard
            && self.shared.state.load(Ordering::Acquire) != STOPPED
            && self.ctl.position_is_current(self.epoch, generation)
        {
            let rate = self.shared.sample_rate.load(Ordering::Relaxed);
            let _ = self.shared.pace_reports.0.force_push(PaceReport {
                generation,
                block: Pace {
                    from: from.unwrap_or((frame, tick)),
                    to: (frame, tick),
                    read: (read, read + (got / w) as u64),
                    frames: (got / w) as u64,
                    at: playback_at.unwrap_or_else(Instant::now),
                    rate,
                },
            });
        }
        if self.gain != 1.0 || target != 1.0 {
            for f in stereo.chunks_exact_mut(w) {
                self.gain = if self.gain < target {
                    (self.gain + self.step).min(target)
                } else {
                    (self.gain - self.step).max(target)
                };
                // Smoothstep S-curve (zero slope at 0 and 1) eliminates derivative-corner clicks on engine swaps.
                let g = self.gain * self.gain * (3.0 - 2.0 * self.gain);
                for s in f {
                    *s *= g;
                }
            }
        }
        true
    }
}

/// What the device plays of a stream: its block, and its own peaks (the first pair's) for the meters.
impl Source for Renderer {
    fn play(&mut self, out: &mut [f32], width: usize) {
        self.play_at(out, width, None);
    }

    fn play_at(&mut self, out: &mut [f32], width: usize, playback_at: Option<Instant>) {
        let w = self.queue.w;
        if width == w {
            self.render_at(out, playback_at);
        } else {
            // The pairs both have; the device's others are silent.
            let mut other = std::mem::take(&mut self.other);
            other.resize(out.len() / width * w, 0.0);
            self.render_at(&mut other, playback_at);
            for (o, f) in out.chunks_exact_mut(width).zip(other.chunks_exact(w)) {
                let n = width.min(w);
                o[..n].copy_from_slice(&f[..n]);
                o[n..].fill(0.0);
            }
            self.other = other;
        }
        let (mut pl, mut pr) = (0.0f32, 0.0f32);
        let tracing = self.ctl.report.load(Ordering::Relaxed)
            && trace::has(Mark::QueueReady)
            && !trace::has(Mark::FirstSample)
            && self.epoch != 0
            && self.epoch == self.ctl.want.load(Ordering::Acquire);
        if tracing {
            trace::mark(Mark::Callback);
            if let Some(frame) = out
                .chunks_exact(width)
                .position(|s| s.iter().any(|v| v.abs() > 1e-7))
            {
                trace::mark(Mark::FirstSample);
                if let Some(at) = playback_at {
                    let rate = self.shared.sample_rate.load(Ordering::Relaxed).max(1);
                    trace::mark_at(
                        Mark::DevicePlayback,
                        at + std::time::Duration::from_secs_f64(frame as f64 / f64::from(rate)),
                    );
                }
            }
        }
        if self.ctl.report.load(Ordering::Relaxed)
            && trace::has(Mark::QueueReady)
            && !trace::has(Mark::Signal)
            && self.epoch == self.ctl.want.load(Ordering::Acquire)
            && out.iter().any(|v| v.abs() > 0.0005)
        {
            trace::mark(Mark::Signal);
        }
        if self.ctl.report.load(Ordering::Relaxed)
            && trace::has(Mark::QueueReady)
            && self.epoch == self.ctl.want.load(Ordering::Acquire)
        {
            trace::capture_output(out, width);
        }
        for s in out.chunks_exact(width) {
            pl = pl.max(s[0].abs());
            pr = pr.max(s[1].abs());
        }
        // Meter peaks: the largest since the monitor last read them (non-negative f32 bits order like u32s).
        self.ctl
            .level
            .fetch_max(pl.max(pr).to_bits(), Ordering::Relaxed);
        if self.tap && self.ctl.report.load(Ordering::Relaxed) {
            self.shared.peak_l.store(pl.to_bits(), Ordering::Relaxed);
            self.shared.peak_r.store(pr.to_bits(), Ordering::Relaxed);
        }
    }

    fn detached(&self) -> bool {
        self.detach.load(Ordering::Acquire)
    }
}
