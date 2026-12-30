// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

/// A stream's queue: samples (interleaved stereo) and ticks it can hold, and the room the feeder leaves for one more
/// tick (a tick at 10 BPM and 24 PPQ at 192 kHz is 96 000 samples).
pub(super) const QUEUE_SAMPLES: usize = 1 << 19;
pub(super) const QUEUE_TICKS: usize = 1 << 12;
const TICK_ROOM: usize = 1 << 17;

/// Whole ticks handed from a stream's feeder thread to its device callback: one writer, one reader, no locks. With
/// each tick the feeder records where it starts in the queue, its tick and the engine's frame there, so the callback
/// can publish the position of what is being heard.
pub(super) struct Queue {
    /// Samples in a frame: 2 × the device's output pairs (`Engine::width`).
    pub(super) w: usize,
    samples: Box<[AtomicU32]>,
    /// Samples written / read since the start.
    pub(super) written: AtomicU64,
    pub(super) read: AtomicU64,
    /// Samples visible to the callback. A new engine's first ticks are staged until its queue epoch is committed.
    pub(super) visible_written: AtomicU64,
    /// Per tick: first sample, length in samples, tick (f64 bits), engine frame, and 1 for a held tick (paused: the
    /// position does not move through it).
    ticks: Box<[[AtomicU64; 6]]>,
    pub(super) ticks_written: AtomicU64,
    pub(super) visible_ticks_written: AtomicU64,
    /// The tick record the reader is in.
    ticks_read: AtomicU64,
    /// The engine has played everything out (a live engine starts again with its next note).
    pub(super) ended: AtomicBool,
    /// Largest number of frames the device asked for at once (0 until it asked).
    pub(super) block: AtomicUsize,
    /// The newest engine the feeder has started on (`Slot::epoch`), the sample its first tick starts at, and whether
    /// it comes in from silence; the one the callback plays.
    pub(super) epoch: AtomicU64,
    epoch_at: AtomicU64,
    pub(super) fade_in: AtomicBool,
    pub(super) playing: AtomicU64,
}

impl Queue {
    pub(super) fn new(w: usize) -> Queue {
        Queue {
            w,
            samples: (0..QUEUE_SAMPLES).map(|_| AtomicU32::new(0)).collect(),
            written: AtomicU64::new(0),
            read: AtomicU64::new(0),
            visible_written: AtomicU64::new(0),
            ticks: (0..QUEUE_TICKS).map(|_| Default::default()).collect(),
            ticks_written: AtomicU64::new(0),
            visible_ticks_written: AtomicU64::new(0),
            ticks_read: AtomicU64::new(0),
            ended: AtomicBool::new(false),
            block: AtomicUsize::new(0),
            epoch: AtomicU64::new(0),
            epoch_at: AtomicU64::new(0),
            fade_in: AtomicBool::new(false),
            playing: AtomicU64::new(0),
        }
    }

    /// Feeder: engine `epoch` starts at sample `at` (its first ticks are pushed already).
    pub(super) fn begin(&self, epoch: u64, at: u64, fade_in: bool) {
        self.fade_in.store(fade_in, Ordering::Relaxed);
        self.epoch_at.store(at, Ordering::Release);
        self.epoch.store(epoch, Ordering::Release);
        self.visible_ticks_written.store(
            self.ticks_written.load(Ordering::Relaxed),
            Ordering::Release,
        );
        self.visible_written
            .store(self.written.load(Ordering::Relaxed), Ordering::Release);
    }

    /// Where engine `epoch` starts in the queue, once the feeder has started on it.
    pub(super) fn start_of(&self, epoch: u64) -> Option<u64> {
        let e = self.epoch.load(Ordering::Acquire);
        let at = self.epoch_at.load(Ordering::Acquire);
        (e == epoch && self.epoch.load(Ordering::Acquire) == e).then_some(at)
    }

    /// Samples waiting.
    pub(super) fn queued(&self) -> u64 {
        self.visible_written
            .load(Ordering::Acquire)
            .saturating_sub(self.read.load(Ordering::Acquire))
    }

    /// Room for one more tick.
    pub(super) fn has_room(&self) -> bool {
        self.written
            .load(Ordering::Relaxed)
            .saturating_sub(self.read.load(Ordering::Acquire)) as usize
            + TICK_ROOM
            <= QUEUE_SAMPLES
            && self.ticks_written.load(Ordering::Relaxed) - self.ticks_read.load(Ordering::Acquire)
                < QUEUE_TICKS as u64 - 1
    }

    /// Feeder: appends one tick (call `has_room` first).
    pub(super) fn push(&self, s: &[f32], tick: f64, frame: u64, held: bool, tick_frames: u64) {
        self.write(s, tick, frame, held, tick_frames, true);
    }

    /// Feeder: appends a first tick without exposing it until `begin` commits the engine's queue epoch.
    pub(super) fn push_staged(
        &self,
        s: &[f32],
        tick: f64,
        frame: u64,
        held: bool,
        tick_frames: u64,
    ) {
        self.write(s, tick, frame, held, tick_frames, false);
    }

    fn write(&self, s: &[f32], tick: f64, frame: u64, held: bool, tick_frames: u64, publish: bool) {
        let w = self.written.load(Ordering::Relaxed);
        for (i, &v) in s.iter().enumerate() {
            self.samples[(w as usize + i) % QUEUE_SAMPLES].store(v.to_bits(), Ordering::Relaxed);
        }
        let tw = self.ticks_written.load(Ordering::Relaxed);
        let rec = &self.ticks[tw as usize % QUEUE_TICKS];
        rec[0].store(w, Ordering::Relaxed);
        rec[1].store(s.len() as u64, Ordering::Relaxed);
        rec[2].store(tick.to_bits(), Ordering::Relaxed);
        rec[3].store(frame, Ordering::Relaxed);
        rec[4].store(u64::from(held), Ordering::Relaxed);
        rec[5].store(tick_frames, Ordering::Relaxed);
        self.ticks_written.store(tw + 1, Ordering::Release);
        self.written.store(w + s.len() as u64, Ordering::Release);
        if publish {
            self.visible_ticks_written.store(tw + 1, Ordering::Release);
            self.visible_written
                .store(w + s.len() as u64, Ordering::Release);
        }
    }

    /// Callback: copies up to `out.len()` samples, none from `until` on, and returns how many.
    pub(super) fn pop(&self, out: &mut [f32], until: Option<u64>) -> usize {
        let r = self.read.load(Ordering::Relaxed);
        let w = self
            .visible_written
            .load(Ordering::Acquire)
            .min(until.unwrap_or(u64::MAX));
        let n = (w.saturating_sub(r) as usize).min(out.len());
        for (i, o) in out[..n].iter_mut().enumerate() {
            *o = f32::from_bits(
                self.samples[(r as usize + i) % QUEUE_SAMPLES].load(Ordering::Relaxed),
            );
        }
        self.read.store(r + n as u64, Ordering::Release);
        n
    }

    /// Callback: the engine frame and the tick of the next sample to be read (the position being heard).
    pub(super) fn heard(&self) -> Option<(u64, f64)> {
        let r = self.read.load(Ordering::Relaxed);
        let tw = self.visible_ticks_written.load(Ordering::Acquire);
        let mut at = self.ticks_read.load(Ordering::Relaxed);
        while at + 1 < tw
            && self.ticks[(at + 1) as usize % QUEUE_TICKS][0].load(Ordering::Relaxed) <= r
        {
            at += 1;
        }
        self.ticks_read.store(at, Ordering::Release);
        if at >= tw {
            return None;
        }
        let rec = &self.ticks[at as usize % QUEUE_TICKS];
        // The samples a whole tick lasts: a block delay compensation cut short still moves at the song's pace.
        let w = self.w as u64;
        let (start, len) = (
            rec[0].load(Ordering::Relaxed),
            w * rec[5].load(Ordering::Relaxed).max(1),
        );
        // A held tick is heard at its start all through (the paused position stays put).
        let into = if rec[4].load(Ordering::Relaxed) != 0 {
            0
        } else {
            r.saturating_sub(start)
        };
        Some((
            rec[3].load(Ordering::Relaxed) + into / w,
            f64::from_bits(rec[2].load(Ordering::Relaxed)) + into as f64 / len as f64,
        ))
    }
}
