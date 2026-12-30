// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Plugin delay compensation: how late each place in the mixer is, from the delays the plugins report and the tracks'
//! latency settings; the pads that delay the earlier paths to match; the head of the stream an export (and live
//! playback) skips so the file shows no delay; and the automation values held back for late audio.
//!
// spec: audio/delay-compensation.md, audio/timing.md ("Where the file ends")

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crossbeam_queue::ArrayQueue;
use model::target::Target;

use super::{lock_busy, Engine, Fx};

/// A plain delay line of whole stereo frames, empty at the start; one of length 0 is none (spec: "Pads").
#[derive(Debug, Default)]
pub(super) struct Pad {
    line: Vec<[f32; 2]>,
    at: usize,
    realtime: bool,
    mailbox: Option<Arc<PadMailbox>>,
    retired: Option<Vec<[f32; 2]>>,
}

impl Clone for Pad {
    fn clone(&self) -> Self {
        Self {
            line: self.line.clone(),
            at: self.at,
            ..Self::default()
        }
    }
}

#[derive(Debug)]
struct PadMailbox {
    pending: AtomicBool,
    ready: ArrayQueue<Vec<[f32; 2]>>,
}

#[derive(Debug)]
enum PadJob {
    Prepare(Arc<PadMailbox>, usize),
    Retire(Vec<[f32; 2]>),
}

/// One bounded worker serves all delay lines. The audio thread only exchanges already allocated buffers.
static PAD_WORKER: OnceLock<Option<Arc<ArrayQueue<PadJob>>>> = OnceLock::new();
/// Small latency changes can be applied immediately using storage reserved by the control thread.
const PAD_GROWTH_MARGIN: usize = 4096;

fn prepare_pad_worker() {
    PAD_WORKER.get_or_init(|| {
        let queue = Arc::new(ArrayQueue::new(1024));
        let worker = queue.clone();
        std::thread::Builder::new()
            .name("haze-delay-lines".into())
            .spawn(move || {
                loop {
                    while let Some(job) = worker.pop() {
                        match job {
                            PadJob::Prepare(mailbox, n) => {
                                let mut line = Vec::new();
                                if line.try_reserve_exact(n).is_ok() {
                                    line.resize(n, [0.0; 2]);
                                    let _ = mailbox.ready.push(line);
                                }
                                mailbox.pending.store(false, Ordering::Release);
                            }
                            PadJob::Retire(line) => drop(line),
                        }
                    }
                    std::thread::park_timeout(Duration::from_millis(1));
                }
            })
            .ok()
            .map(|_| queue)
    });
}

impl Pad {
    /// Switch modes only on the control thread, after the initial delay lines have been sized.
    fn set_realtime(&mut self, realtime: bool) {
        if realtime && self.mailbox.is_none() {
            self.mailbox = Some(Arc::new(PadMailbox {
                pending: AtomicBool::new(false),
                ready: ArrayQueue::new(1),
            }));
        }
        if realtime && !self.line.is_empty() {
            self.line.reserve_exact(PAD_GROWTH_MARGIN);
        }
        if !realtime {
            self.retired = None;
        }
        self.realtime = realtime;
    }

    fn retire_old(&mut self) {
        if let Some(line) = self.retired.take() {
            match PAD_WORKER.get().and_then(Option::as_ref) {
                Some(worker) => {
                    if let Err(PadJob::Retire(line)) = worker.push(PadJob::Retire(line)) {
                        self.retired = Some(line);
                    }
                }
                None => self.retired = Some(line),
            }
        }
    }

    pub fn len(&self) -> usize {
        self.line.len()
    }

    /// A pad whose length changes starts empty; one that keeps its length keeps what it holds.
    pub fn set_len(&mut self, n: usize) -> bool {
        if self.realtime {
            // Keep the old allocation until the worker can dispose of it. A full queue never blocks audio.
            self.retire_old();
            if n > self.line.capacity()
                && self.retired.is_none()
                && let Some(mailbox) = &self.mailbox
                && let Some(line) = mailbox.ready.pop()
            {
                let old = std::mem::replace(&mut self.line, line);
                if old.capacity() != 0 {
                    self.retired = Some(old);
                    self.retire_old();
                }
            }
            if n > self.line.capacity() {
                if let (Some(worker), Some(mailbox)) =
                    (PAD_WORKER.get().and_then(Option::as_ref), &self.mailbox)
                    && mailbox.ready.is_empty()
                    && !mailbox.pending.swap(true, Ordering::AcqRel)
                    && worker.push(PadJob::Prepare(mailbox.clone(), n)).is_err()
                {
                    mailbox.pending.store(false, Ordering::Release);
                }
                // Until the new line is ready, bypass this pad and request another plan next tick.
                self.line.clear();
                self.at = 0;
                return false;
            }
        }
        if n != self.line.len() {
            self.line.resize(n, [0.0; 2]);
            self.line.fill([0.0; 2]);
            self.at = 0;
        }
        true
    }

    pub fn clear(&mut self) {
        self.line.fill([0.0; 2]);
        self.at = 0;
    }

    /// Delays interleaved stereo `buf` in place by the pad's length.
    pub fn run(&mut self, buf: &mut [f32]) {
        let n = self.line.len();
        if n == 0 {
            return;
        }
        for f in buf.as_chunks_mut::<2>().0 {
            let d = &mut self.line[self.at];
            let out = *d;
            *d = [f[0], f[1]];
            f[0] = out[0];
            f[1] = out[1];
            self.at += 1;
            if self.at == n {
                self.at = 0;
            }
        }
    }
}

/// `smp(x)`: `x` milliseconds in samples, `Round(x * rate * double(single(0.001)))` (spec: "Milliseconds and
/// samples").
pub(super) fn smp(x: f64, rate: u32) -> i64 {
    (x * f64::from(rate) * f64::from(0.001f32)).round_ties_even() as i64
}

/// `ms(n)`: `n` samples in milliseconds.
pub(super) fn ms(n: i64, rate: u32) -> f64 {
    n as f64 * 1000.0 / f64::from(rate)
}

/// What one mixer track's lateness depends on.
#[derive(Debug, Clone, Default)]
pub(super) struct TrackIn {
    /// The output and input latency settings in milliseconds, either sign (event 236).
    pub out: f32,
    pub inp: f32,
    /// The tracks it sends to: every route, whatever its level.
    pub sends: Vec<usize>,
    /// The largest delay among the instrument channels assigned to it, switched off or not.
    pub chan: u32,
    /// The delays of its slots that run, summed.
    pub slots: u64,
}

/// How late each mixer track is, in samples, and where the export starts.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Lateness {
    /// `arriving(t)`, `leaving(t)` (spec: "How late each place is").
    pub arriving: Vec<i64>,
    pub leaving: Vec<i64>,
    /// The further delay of what the channels play into the track: `smp(|in|)` for a negative input latency, else 0.
    pub extra: Vec<i64>,
    /// The samples skipped at the head of the stream (spec: "Where the export starts").
    pub start: u64,
}

impl Lateness {
    /// The pad of a channel whose instrument reports `delay`, playing into track `t`.
    pub fn channel_pad(&self, t: usize, delay: u32) -> usize {
        (self.arriving[t] - i64::from(delay) + self.extra[t]).max(0) as usize
    }

    /// The pad of a send from `s` into `d`.
    pub fn send_pad(&self, s: usize, d: usize) -> usize {
        (self.arriving[d] - self.leaving[s]).max(0) as usize
    }

    /// The pad of track `t`'s direct device output, to be as late as the master's output.
    pub fn direct_pad(&self, t: usize) -> usize {
        (self.leaving[0] - self.leaving[t]).max(0) as usize
    }
}

/// Works out how late each track is, visiting the tracks in `order` (every track before the tracks it sends to); track
/// 0 is the master. The lateness is counted in samples, the export start apart in milliseconds (spec: "How late each
/// place is", "Where the export starts").
fn lateness_into(
    tracks: &[TrackIn],
    order: &[usize],
    rate: u32,
    l: &mut Lateness,
    from: &mut [i64],
    total_from: &mut [f64],
    total: &mut [f64],
) {
    let n = tracks.len();
    l.arriving.fill(0);
    l.leaving.fill(0);
    l.extra.fill(0);
    l.start = 0;
    // The largest `leaving` and `total` of the tracks sending into each track, as the sources are visited.
    from.fill(0);
    total_from.fill(f64::NEG_INFINITY);
    total.fill(0.0);
    for &t in order {
        let tr = &tracks[t];
        let (inp, out) = (f64::from(tr.inp), f64::from(tr.out));
        let c = ms(i64::from(tr.chan), rate);
        // The channel lateness: at least the input latency when it is positive, more by it when it is negative.
        let chan = if inp >= 0.0 {
            smp(c.max(inp), rate)
        } else {
            smp(c + inp.abs(), rate)
        };
        l.arriving[t] = chan.max(from[t]);
        l.leaving[t] = l.arriving[t] + tr.slots as i64 + smp(out, rate);
        if inp < 0.0 {
            l.extra[t] = smp(inp.abs(), rate);
        }
        total[t] = inp.max(total_from[t]).max(c) + out + ms(tr.slots as i64, rate);
        for &d in tr.sends.iter().filter(|&&d| d < n) {
            from[d] = from[d].max(l.leaving[t]);
            total_from[d] = total_from[d].max(total[t]);
        }
    }
    if n > 0 {
        l.start = smp(f64::from(total[0] as f32), rate).max(0) as u64;
    }
}

/// Planning storage is allocated with the project and reused on every delay change.
/// Fixed 256-bit mask covering up to [`model::MAX_MIXER_SLOTS`] slots with zero heap allocations.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct SlotMask([u64; 4]);

impl SlotMask {
    const EMPTY: Self = Self([0; 4]);

    fn from_slice(bits: &[bool]) -> Self {
        let mut out = Self::EMPTY;
        for (i, &on) in bits.iter().enumerate().take(model::MAX_MIXER_SLOTS) {
            if on {
                out.0[i >> 6] |= 1u64 << (i & 63);
            }
        }
        out
    }

    fn from_negated_slice(bits: &[bool]) -> Self {
        let mut out = Self::EMPTY;
        for (i, &on) in bits.iter().enumerate().take(model::MAX_MIXER_SLOTS) {
            if !on {
                out.0[i >> 6] |= 1u64 << (i & 63);
            }
        }
        out
    }

    fn get(self, slot: usize) -> bool {
        slot < model::MAX_MIXER_SLOTS && ((self.0[slot >> 6] >> (slot & 63)) & 1) != 0
    }
}

#[derive(Debug, Default)]
struct PlanScratch {
    tracks: Vec<TrackIn>,
    late: Lateness,
    from: Vec<i64>,
    total_from: Vec<f64>,
    total: Vec<f64>,
    runs: Vec<bool>,
    switches: Vec<SlotMask>,
    keyed: Vec<bool>,
}

impl PlanScratch {
    fn new(n: usize) -> Self {
        Self {
            tracks: vec![TrackIn::default(); n],
            late: Lateness {
                arriving: vec![0; n],
                leaving: vec![0; n],
                extra: vec![0; n],
                start: 0,
            },
            from: vec![0; n],
            total_from: vec![0.0; n],
            total: vec![0.0; n],
            runs: vec![false; n],
            switches: vec![SlotMask::EMPTY; n],
            keyed: vec![false; n],
        }
    }
}

#[cfg(test)]
fn lateness(tracks: &[TrackIn], order: &[usize], rate: u32) -> Lateness {
    let mut scratch = PlanScratch::new(tracks.len());
    lateness_into(
        tracks,
        order,
        rate,
        &mut scratch.late,
        &mut scratch.from,
        &mut scratch.total_from,
        &mut scratch.total,
    );
    scratch.late
}

/// Where the stream was in the song while it rendered one tick (the playhead follows what is heard).
#[derive(Debug, Clone, Copy)]
struct Mark {
    /// The tick's first frame in the stream, and its length.
    at: u64,
    len: u64,
    tick: u64,
    frame: u64,
    held: bool,
}

/// The engine's delay compensation state (spec: audio/delay-compensation.md).
#[derive(Debug, Default)]
pub(super) struct Pdc {
    scratch: PlanScratch,
    /// Retain sidechain buffers while their input is unselected.
    key_spares: Vec<Vec<f32>>,
    /// Per channel: the delay its instrument last reported, and the pad between it and its mixer track.
    pub chan_delay: Vec<u32>,
    pub chan_pad: Vec<Pad>,
    /// Per channel, per extra output: the pad between it and the mixer track it plays into (spec:
    /// audio/multi-output.md).
    pub out_pads: Vec<Vec<Pad>>,
    /// What the pads were last worked out with, for the automation waits: per track `leaving`, per slot `arriving`
    /// plus the delays of the slots above it that ran.
    leaving: Vec<i64>,
    slot_late: Vec<[i64; model::MAX_MIXER_SLOTS]>,
    /// The effective slot switches in the last delay plan, including the track's slots switch.
    slot_switches: Vec<SlotMask>,
    /// Slots that were off when the project was loaded: values for them never wait.
    off_at_load: Vec<SlotMask>,
    /// The longest a sound takes through the pads, and the frames a live engine still plays after its last sound.
    reach: u64,
    pub drain: u64,
    /// Work the pads out again at the start of the next tick, before its values arrive: a delay changed.
    pub due: bool,
    /// The next tick is the engine's first or a seek's: the pads are worked out after its slot values arrived, with
    /// the delays read there and then.
    pub first: bool,
    /// ... and a new head of the stream is skipped (not when an engine takes over playback).
    pub fresh: bool,
    /// The engine follows another one's tails on the stream (`Engine::carry_on`): its head is not skipped, as it is
    /// those tails going on; its song comes in that much later, the position heard as ever (`lag`).
    pub follows: bool,
    /// A slot or a track's slots were switched; compare the effective switches before replanning.
    pub switched: bool,
    /// The first tick's slot values have reached the slots already.
    pub delivered: bool,
    /// The pass's export start: the frames skipped at the head of the stream, and those still to skip. Once the tail
    /// rule has ended the song, the frames still to hand out of what follows (the file keeps its length).
    pub lag: u64,
    pub head: u64,
    pub flush: Option<u64>,
    /// Frames of the stream rendered in this pass, and where the ticks still to be heard were in the song.
    stream: u64,
    marks: VecDeque<Mark>,
    /// Automation values waiting for late audio: the tick they take effect on, the target, the value.
    pub waiting: Vec<(u64, Target, i64)>,
    /// Values superseded when an unusually large delay exceeds the prepared queue.
    pub waiting_dropped: u64,
    /// Split mixer tracks: per track, frames of its output still to skip; frames handed out, and handed over with
    /// the tracks' output.
    pub cap_skip: Vec<u64>,
    pub handed: u64,
    pub taken: u64,
    /// Plugin delay compensation ▸ Automatic is unticked (`Project::pdc_off`): the plugins' delays count as none, the
    /// tracks' latency settings still apply (spec: "Automatic").
    pub manual: bool,
}

impl Pdc {
    /// For an engine with `channels` channels whose tracks have `slot_on` switches as loaded.
    pub fn new(
        channels: usize,
        slot_on: impl Iterator<Item = [bool; model::MAX_MIXER_SLOTS]>,
    ) -> Pdc {
        let off_at_load: Vec<_> = slot_on.map(|s| SlotMask::from_negated_slice(&s)).collect();
        let tracks = off_at_load.len();
        Pdc {
            scratch: PlanScratch::new(tracks),
            key_spares: vec![Vec::new(); tracks],
            chan_delay: vec![0; channels],
            chan_pad: vec![Pad::default(); channels],
            out_pads: (0..channels).map(|_| Vec::new()).collect(),
            leaving: vec![0; tracks],
            slot_late: vec![[0; model::MAX_MIXER_SLOTS]; tracks],
            slot_switches: vec![SlotMask::EMPTY; tracks],
            cap_skip: vec![0; tracks],
            marks: VecDeque::with_capacity(2),
            off_at_load,
            first: true,
            fresh: true,
            ..Pdc::default()
        }
    }

    /// Populate static routing information when the engine is built, outside audio processing.
    pub fn prepare_tracks(&mut self, tracks: &[super::MixTrack]) {
        for (input, track) in self.scratch.tracks.iter_mut().zip(tracks) {
            input.sends.clear();
            input.sends.extend(track.routes.iter().map(|r| r.dest));
        }
    }

    /// Called when the channel's output layout changes, before the next audio tick.
    pub fn prepare_outputs(&mut self, channel: usize, count: usize) {
        if let Some(pads) = self.out_pads.get_mut(channel) {
            pads.resize_with(count, Pad::default);
        }
    }

    /// Queue a delayed automation value without allocating on the audio thread. If the prepared
    /// queue is full, replace the latest value for the same target or discard the oldest entry.
    pub fn queue_value(&mut self, at: u64, target: Target, value: i64) {
        if self.waiting.len() == self.waiting.capacity() {
            self.waiting_dropped = self.waiting_dropped.saturating_add(1);
            if self.waiting.is_empty() {
                return;
            }
            let old = self
                .waiting
                .iter()
                .rposition(|&(_, t, _)| t == target)
                .unwrap_or(0);
            self.waiting.remove(old);
        }
        self.waiting.push((at, target, value));
    }

    /// The whole ticks (of `tick` samples) a value for `target` waits for late audio (spec: "Automation waits for
    /// late audio"): a track's settings wait for its `leaving`, a slot's for the audio reaching it. A slot off at load
    /// never waits, nor does anything for a negative lateness.
    pub fn wait(&self, target: Target, tick: i64) -> u64 {
        let late = match target {
            Target::MixerVolume(t)
            | Target::MixerPan(t)
            | Target::MixerSeparation(t)
            | Target::MixerEq(t, ..)
            | Target::MixerSend(t, _) => self.leaving.get(usize::from(t)).copied().unwrap_or(0),
            Target::SlotOn(t, s) | Target::SlotMix(t, s) | Target::SlotParam(t, s, _) => {
                let (t, s) = (usize::from(t), usize::from(s));
                if self.off_at_load.get(t).is_some_and(|o| o.get(s)) {
                    return 0;
                }
                self.slot_late
                    .get(t)
                    .and_then(|l| l.get(s))
                    .copied()
                    .unwrap_or(0)
            }
            _ => 0,
        };
        if late <= 0 {
            0
        } else {
            (late / tick.max(1)) as u64
        }
    }

    /// A seek: compensation starts afresh, with empty pads (the engine empties the tracks' own) and the head skipped
    /// again; nothing waits any more.
    pub fn restart(&mut self) {
        for p in &mut self.chan_pad {
            p.clear();
        }
        for p in self.out_pads.iter_mut().flatten() {
            p.clear();
        }
        self.waiting.clear();
        self.marks.clear();
        (self.first, self.fresh, self.due, self.follows) = (true, true, false, false);
        (self.lag, self.head, self.flush, self.stream) = (0, 0, None, 0);
    }

    /// Takes over from `old`, an engine that played until now: the head it skipped, where its stream was heard, its
    /// channels' pads (by rack position) and delays. Its waiting values are dropped: the new engine hands its values on
    /// again. The delays are read again on the first tick.
    pub fn take_over(&mut self, old: &mut Pdc) {
        for (new, o) in self.chan_pad.iter_mut().zip(&mut old.chan_pad) {
            if new.len() == o.len() {
                std::mem::swap(new, o);
            }
        }
        for (new, old) in self.out_pads.iter_mut().zip(&mut old.out_pads) {
            for (new, old) in new.iter_mut().zip(old) {
                if new.len() == old.len() {
                    std::mem::swap(new, old);
                }
            }
        }
        for (new, &o) in self.chan_delay.iter_mut().zip(&old.chan_delay) {
            *new = o;
        }
        (self.lag, self.head, self.flush, self.stream, self.drain) =
            (old.lag, old.head, old.flush, old.stream, old.drain);
        std::mem::swap(&mut self.marks, &mut old.marks);
        (self.handed, self.taken) = (old.handed, old.taken);
        (self.first, self.fresh) = (true, false);
    }
}

impl Engine {
    /// The tick length the automation waits count in: `Round(samples per tick)`.
    pub(super) fn tick_len(&self) -> i64 {
        self.clock.samples_per_tick().round_ties_even().max(1.0) as i64
    }

    /// The whole ticks a value for `target` waits for late audio.
    pub(super) fn wait_ticks(&self, target: Target) -> u64 {
        self.pdc.wait(target, self.tick_len())
    }

    /// The switches that can contribute latency on track `t`.
    fn slot_switches(&self, t: usize) -> SlotMask {
        let m = &self.tracks[t];
        if m.slots_enabled
            && if t == 0 {
                self.master_fx
            } else {
                self.insert_fx
            }
        {
            SlotMask::from_slice(&m.slot_on)
        } else {
            SlotMask::EMPTY
        }
    }

    /// Prepare delay lines on the control thread after constructing or changing the graph.
    /// The first audio tick still delivers its own automation before applying the definitive plan.
    pub(super) fn prepare_pdc(&mut self) {
        let _pdc = crate::play_trace::Span::new(crate::play_trace::Work::Pdc);
        crate::rt::assert_control_thread("Engine::prepare_pdc");
        let state = (
            self.pdc.first,
            self.pdc.fresh,
            self.pdc.due,
            self.pdc.switched,
            self.pdc.lag,
            self.pdc.head,
        );
        let skips = self.pdc.cap_skip.clone();
        let until = self.busy_until;
        prepare_pad_worker();
        self.each_pad(|pad| pad.set_realtime(false));
        self.read_delays();
        self.plan_delays();
        self.each_pad(|pad| pad.set_realtime(true));
        // A target can contribute once per tick while its previous values wait for delayed audio.
        // Reserve against the fastest supported clock, with a memory bound for extreme projects.
        let late = self
            .pdc
            .leaving
            .iter()
            .copied()
            .chain(self.pdc.slot_late.iter().flatten().copied())
            .max()
            .unwrap_or(0);
        let bpm = self.tempo.max(522.0) * f64::from(self.steps) / 4.0 * (1.0 + super::NUDGE);
        let tick = crate::clock::Clock::new(self.rate, self.ppq, bpm)
            .nominal()
            .max(1);
        let wait = (late.max(0) as usize).div_ceil(tick);
        let mark_capacity = (self.pdc.lag.max(late.max(0) as u64) as usize)
            .div_ceil(tick)
            .saturating_add(3)
            .min(1_000_000);
        if mark_capacity > self.pdc.marks.capacity() {
            let _ = self
                .pdc
                .marks
                .try_reserve_exact(mark_capacity.saturating_sub(self.pdc.marks.len()));
        }
        let mut same_tick = 0usize;
        let mut max_controls = 0usize;
        let mut last_tick = None;
        for control in &self.controls {
            if last_tick != Some(control.tick) {
                last_tick = Some(control.tick);
                same_tick = 0;
            }
            same_tick += 1;
            max_controls = max_controls.max(same_tick);
        }
        let per_tick = self
            .autos
            .iter()
            .map(|a| a.targets.len())
            .sum::<usize>()
            .saturating_add(max_controls);
        let capacity = wait
            .saturating_add(2)
            .saturating_mul(per_tick)
            .clamp(64, 1_000_000);
        if capacity > self.pdc.waiting.capacity() {
            let _ = self
                .pdc
                .waiting
                .try_reserve_exact(capacity.saturating_sub(self.pdc.waiting.len()));
        }
        for (t, track) in self.tracks.iter().enumerate() {
            let can_be_key = track.routes.iter().any(|r| {
                self.tracks.get(r.dest).is_some_and(|dest| {
                    dest.effects.iter().any(|fx| match &fx.fx {
                        Fx::Own(effect) => effect.can_use_sidechain(),
                        Fx::Hosted(_) => fx.ports.iter().any(|&port| port != 0),
                    })
                })
            });
            if can_be_key {
                let buf = self.key_out[t]
                    .as_mut()
                    .unwrap_or(&mut self.pdc.key_spares[t]);
                buf.reserve(self.max_frames.saturating_mul(2).saturating_sub(buf.len()));
            }
        }
        (
            self.pdc.first,
            self.pdc.fresh,
            self.pdc.due,
            self.pdc.switched,
            self.pdc.lag,
            self.pdc.head,
        ) = state;
        self.pdc.cap_skip.copy_from_slice(&skips);
        self.busy_until = until;
        // PDC resolves the mixer sidechain inputs. Build their graph now, while
        // changing the project, so the next audio tick does not grow its buffers.
        self.multicore.prepare_graph(&self.order, &self.tracks);
    }

    /// Visit every line that can be resized when the delay plan changes.
    fn each_pad(&mut self, mut visit: impl FnMut(&mut Pad)) {
        for track in &mut self.tracks {
            visit(&mut track.pad);
            visit(&mut track.direct_pad);
            for route in &mut track.routes {
                visit(&mut route.pad);
            }
            for fx in &mut track.effects {
                visit(&mut fx.dry_pad);
                visit(&mut fx.key_pad);
                visit(&mut fx.main_pad);
            }
        }
        for pad in self
            .pdc
            .chan_pad
            .iter_mut()
            .chain(self.pdc.out_pads.iter_mut().flatten())
        {
            visit(pad);
        }
    }

    /// At the start of a tick, before its values arrive: when a delay or a slot switch changed, the pads are worked out
    /// again (spec: "When the delays change during a song").
    pub(super) fn check_delays(&mut self) {
        if std::mem::take(&mut self.pdc.switched)
            && (0..self.tracks.len()).any(|t| {
                self.pdc
                    .slot_switches
                    .get(t)
                    .is_some_and(|&on| on != self.slot_switches(t))
            })
        {
            self.pdc.due = true;
        }
        if self.pdc.due && !self.pdc.first {
            self.plan_delays();
        }
    }

    /// The first tick of the engine or of a seek, after its automation: its slot values reach the slots, then the pads
    /// are worked out with the delays as they are now (spec: "Haze").
    pub(super) fn first_plan(&mut self) {
        for t in 0..self.tracks.len() {
            self.params.deliver_slots(t, &self.tracks[t].effects);
        }
        self.pdc.delivered = true;
        self.read_delays();
        self.plan_delays();
        use crate::play_trace::{metric, Metric};
        metric(Metric::PdcHead, self.pdc.head);
        metric(Metric::PdcLag, self.pdc.lag);
        metric(Metric::PdcManual, u64::from(self.pdc.manual));
    }

    /// Reads every plugin's delay now, holding it (a busy one keeps the delay last read).
    fn read_delays(&mut self) {
        let (until, wait, export) = (&mut self.busy_until, self.busy_wait, self.exporting);
        for (c, ch) in self.channels.iter().enumerate() {
            let Some(inst) = ch.instrument.0.as_ref().filter(|i| !i.is_poisoned()) else {
                continue;
            };
            if let (Some(i), Some(d)) = (
                lock_busy(inst, until, wait, export),
                self.pdc.chan_delay.get_mut(c),
            ) {
                *d = if self.buffered_render && !self.exporting {
                    i.reported_delay_buffered()
                } else {
                    i.reported_delay()
                };
            }
        }
        for fx in self.tracks.iter_mut().flat_map(|t| t.effects.iter_mut()) {
            fx.delay = match &fx.fx {
                Fx::Own(e) => e.latency() as u32,
                Fx::Hosted(h) => match h.is_poisoned() {
                    true => 0,
                    false => lock_busy(h, until, wait, export).map_or(fx.delay, |h| {
                        if self.buffered_render && !self.exporting {
                            h.reported_delay_fx_buffered()
                        } else {
                            h.reported_delay_fx()
                        }
                    }),
                },
            };
        }
    }

    /// Works out how late each place is and sets every pad to match (spec: "How late each place is", "Pads"); a pad
    /// whose length changes starts empty. On a pass's first tick also the head of the stream to skip.
    pub(super) fn plan_delays(&mut self) {
        let n = self.tracks.len();
        let mut ready = true;
        // An offline render can size a newly requested line immediately and must retain exact alignment.
        if self.exporting {
            self.each_pad(|pad| pad.realtime = false);
        }
        let PlanScratch {
            tracks: ins,
            late: l,
            from,
            total_from,
            total,
            runs,
            switches,
            keyed,
        } = &mut self.pdc.scratch;
        for (t, input) in ins.iter_mut().enumerate() {
            let m = &self.tracks[t];
            let slots_run = m.slots_enabled
                && if t == 0 {
                    self.master_fx
                } else {
                    self.insert_fx
                };
            runs[t] = slots_run && !self.pdc.manual;
            switches[t] = if slots_run {
                SlotMask::from_slice(&m.slot_on)
            } else {
                SlotMask::EMPTY
            };
            input.out = m.latency.0;
            input.inp = m.latency.1;
            input.chan = 0;
            input.slots = if runs[t] {
                m.effects
                    .iter()
                    .filter(|f| f.on)
                    .map(|f| u64::from(f.delay))
                    .sum()
            } else {
                0
            };
        }
        // Engine voices report none; a plugin channel counts also while it is switched off.
        for (c, ch) in self.channels.iter().enumerate() {
            if ch.instrument.0.is_some() && !self.pdc.manual {
                let d = self.pdc.chan_delay.get(c).copied().unwrap_or(0);
                ins[ch.insert].chan = ins[ch.insert].chan.max(d);
                for k in 0..ch.outputs.len() {
                    if let Some(t) = ch.output_track(k, n) {
                        ins[t].chan = ins[t].chan.max(d);
                    }
                }
            }
        }
        lateness_into(ins, &self.order, self.rate, l, from, total_from, total);
        for (t, m) in self.tracks.iter_mut().enumerate() {
            // What the engine plays into the track itself (sampler voices, the metronome) reports no delay.
            ready &= m.pad.set_len(l.channel_pad(t, 0));
            for r in &mut m.routes {
                ready &= r.pad.set_len(l.send_pad(t, r.dest));
            }
            // Delay audio output: a direct device output waits to be as late as the master's (spec: flp/layouts.md
            // flag 0x4000, "delay the output by the total mixer latency").
            ready &= m
                .direct_pad
                .set_len(if t != 0 && m.output >= 0 && m.delay_output {
                    l.direct_pad(t)
                } else {
                    0
                });
            // The slots a take passes through, for Adjust position of recorded audio (`RecordTap::late`).
            m.rec_late = if m.rec.is_some_and(|a| a.point.after_slots()) {
                u32::try_from(ins[t].slots).unwrap_or(u32::MAX)
            } else {
                0
            };
            // A slot's dry part waits for its effect.
            for fx in &mut m.effects {
                fx.pdc_compensated = !self.pdc.manual;
                ready &= fx.dry_pad.set_len(fx.delay as usize);
            }
            let mut late = l.arriving[t];
            let mut fx_idx = 0usize;
            for (k, slot_late) in self.pdc.slot_late[t].iter_mut().enumerate() {
                *slot_late = late;
                while let Some(f) = m.effects.get(fx_idx).filter(|f| f.slot <= k) {
                    if runs[t] && f.on {
                        late += i64::from(f.delay);
                    }
                    fx_idx += 1;
                }
            }
        }
        // Sidechain inputs: the track each slot listens to, its output delayed to be as late as the audio at the slot
        // (spec: audio/sidechain.md "Sidechain input").
        keyed.fill(false);
        for t in 0..n {
            for i in 0..self.tracks[t].effects.len() {
                let fx = &self.tracks[t].effects[i];
                // A hosted plugin's port past the last input is no input (spec: audio/sidechain.md "Hosted plugins'
                // input buses").
                let hosted = matches!(fx.fx, super::Fx::Hosted(_));
                let pick = |k: usize| match k {
                    0 => None,
                    k if hosted => super::input_at(&self.tracks, t, k),
                    k => super::input(&self.tracks, t, k),
                };
                let (src, main) = (
                    pick(fx.key_input()),
                    pick(if hosted { fx.ports[0] } else { 0 }),
                );
                let late = |s: Option<usize>| {
                    s.map_or(0, |s| {
                        (self.pdc.slot_late[t][fx.slot] - l.leaving[s]).max(0) as usize
                    })
                };
                let (len, main_len) = (late(src), late(main));
                let fx = &mut self.tracks[t].effects[i];
                fx.key = src;
                ready &= fx.key_pad.set_len(len);
                fx.main = main;
                ready &= fx.main_pad.set_len(main_len);
                for s in [src, main].into_iter().flatten() {
                    keyed[s] = true;
                }
            }
        }
        self.key_out.resize_with(n, || None);
        for ((out, spare), keyed) in self
            .key_out
            .iter_mut()
            .zip(&mut self.pdc.key_spares)
            .zip(keyed.iter().copied())
        {
            if keyed && out.is_none() {
                *out = Some(std::mem::take(spare));
            } else if !keyed && let Some(buf) = out.take() {
                *spare = buf;
            }
        }
        for (c, ch) in self.channels.iter().enumerate() {
            let delay = if self.pdc.manual {
                0
            } else {
                self.pdc.chan_delay.get(c).copied().unwrap_or(0)
            };
            let len = if ch.instrument.0.is_some() {
                l.channel_pad(ch.insert, delay)
            } else {
                0
            };
            if let Some(p) = self.pdc.chan_pad.get_mut(c) {
                ready &= p.set_len(len);
            }
            let pads = &mut self.pdc.out_pads[c];
            debug_assert_eq!(
                pads.len(),
                ch.outputs.len(),
                "output pads must be prepared with the channel layout"
            );
            for (k, p) in pads.iter_mut().enumerate() {
                let len = match ch.instrument.0.is_some() {
                    true => ch.output_track(k, n).map_or(0, |t| l.channel_pad(t, delay)),
                    false => 0,
                };
                ready &= p.set_len(len);
            }
        }
        self.pdc.reach = (0..n)
            .map(|t| l.leaving[t].max(l.arriving[t]) + l.extra[t])
            .max()
            .unwrap_or(0)
            .max(0) as u64;
        if self.pdc.fresh {
            // The head of the stream: the export starts this many samples in; so does live playback. Each track's output
            // for Split mixer tracks skips its own lateness, so it lines up with the song (a Haze choice).
            (self.pdc.lag, self.pdc.head) = (l.start, if self.pdc.follows { 0 } else { l.start });
            for (skip, &v) in self.pdc.cap_skip.iter_mut().zip(&l.leaving) {
                *skip = (v.max(0) as u64).min(l.start);
            }
        }
        self.pdc.leaving.copy_from_slice(&l.leaving);
        self.pdc.slot_switches.copy_from_slice(switches);
        (self.pdc.due, self.pdc.first, self.pdc.fresh) = (!ready, false, false);
        if self.exporting {
            self.each_pad(|pad| pad.realtime = true);
        }
    }

    /// Hands the tick just rendered into `self.out` out: the head of the stream is skipped, after the song's end only
    /// what is left of the skipped frames follows (`flushing`), and the position handed out with it is where the song
    /// was when what is heard first was made: `lag` frames earlier in the stream (spec: "Haze").
    pub(super) fn hand_out(&mut self, tick: u64, frame: u64, held: bool, flushing: bool) {
        let w = self.width();
        let n = (self.out.len() / w) as u64;
        let at = self.pdc.stream;
        self.pdc.stream += n;
        let skip = self.pdc.head.min(n);
        self.pdc.head -= skip;
        if skip > 0 {
            self.out.drain(..w * skip as usize);
        }
        // Once they are out, an engine kept going (live notes still held) plays on as it renders.
        if let (true, Some(f)) = (flushing, self.pdc.flush.as_mut().filter(|f| **f > 0)) {
            let keep = (*f).min(n - skip);
            self.out.truncate(w * keep as usize);
            *f -= keep;
        }
        self.pdc.handed += (self.out.len() / w) as u64;
        // A live engine plays on while a sound is still on its way through the pads.
        if !self.voices.is_empty() || self.inst_tail > 0 || self.tap_clicks.sounding() {
            self.pdc.drain = self.pdc.reach;
        } else {
            self.pdc.drain = self.pdc.drain.saturating_sub(n);
        }
        self.out_pos = 0;
        if self.pdc.lag == 0 {
            (self.out_tick, self.out_frame, self.out_held, self.out_len) =
                (tick as f64, frame, held, n);
            return;
        }
        let marks = &mut self.pdc.marks;
        if marks.len() == marks.capacity() {
            marks.pop_front();
        }
        if marks.capacity() == 0 {
            (self.out_tick, self.out_frame, self.out_held, self.out_len) =
                (tick as f64, frame, held, n);
            return;
        }
        marks.push_back(Mark {
            at,
            len: n,
            tick,
            frame,
            held,
        });
        let heard = (at + skip).saturating_sub(self.pdc.lag);
        while marks.len() > 1 && marks[1].at <= heard {
            marks.pop_front();
        }
        let m = marks[0];
        let into = heard.saturating_sub(m.at).min(m.len);
        self.out_len = m.len.max(1);
        (self.out_tick, self.out_frame, self.out_held) = if m.held {
            (m.tick as f64, m.frame, true)
        } else {
            (
                m.tick as f64 + into as f64 / self.out_len as f64,
                m.frame + into,
                false,
            )
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn realtime_pad_grows_on_the_worker_and_recovers_after_switching_lengths() {
        prepare_pad_worker();
        assert!(
            PAD_WORKER.get().is_some_and(Option::is_some),
            "delay worker must start"
        );
        let mut pad = Pad::default();
        assert!(pad.set_len(3));
        pad.set_realtime(true);
        let larger = pad.line.capacity() + 1;
        assert!(
            !pad.set_len(larger),
            "the audio thread cannot allocate a larger line"
        );
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while !pad.set_len(larger) {
            assert!(
                std::time::Instant::now() < deadline,
                "delay worker did not finish"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(pad.len(), larger);
        let mut impulse = [1.0, 0.5];
        pad.run(&mut impulse);
        assert_eq!(impulse, [0.0, 0.0]);
        assert!(pad.set_len(2));
        assert!(
            pad.set_len(larger),
            "the larger allocation is retained across shrink"
        );
        assert!(pad.set_len(0));
    }

    #[test]
    fn delayed_automation_queue_is_bounded_and_keeps_the_latest_value() {
        let mut pdc = Pdc::default();
        pdc.waiting.reserve_exact(2);
        let capacity = pdc.waiting.capacity();
        let a = Target::MixerVolume(1);
        let b = Target::MixerPan(2);
        for i in 0..capacity {
            pdc.queue_value(i as u64, a, i as i64);
        }
        pdc.queue_value(100, a, 99);
        assert_eq!(pdc.waiting.len(), capacity);
        assert_eq!(pdc.waiting.last(), Some(&(100, a, 99)));
        pdc.queue_value(101, b, 100);
        assert_eq!(pdc.waiting.len(), capacity);
        assert_eq!(pdc.waiting.last(), Some(&(101, b, 100)));
        assert_eq!(pdc.waiting_dropped, 2);
    }

    #[test]
    fn milliseconds_take_the_single_nearest_to_a_thousandth() {
        // 220.5 exactly would round to 220.
        assert_eq!(smp(5.0, 44100), 221);
        assert_eq!(smp(-5.0, 44100), -221);
        assert_eq!(smp(ms(176, 44100), 44100), 176);
        assert_eq!(smp(ms(88, 48000), 48000), 88);
    }

    #[test]
    fn a_pad_delays_by_its_length_and_starts_empty_when_it_changes() {
        let mut p = Pad::default();
        let mut buf: Vec<f32> = (1..=8).map(|v| v as f32).collect();
        p.run(&mut buf);
        assert_eq!(
            buf,
            (1..=8).map(|v| v as f32).collect::<Vec<_>>(),
            "length 0 is none"
        );
        p.set_len(3);
        let mut a = vec![1.0, -1.0, 2.0, -2.0];
        p.run(&mut a);
        let mut b = vec![3.0, -3.0, 4.0, -4.0, 5.0, -5.0];
        p.run(&mut b);
        assert_eq!((a, b), (vec![0.0; 4], vec![0.0, 0.0, 1.0, -1.0, 2.0, -2.0]));
        p.set_len(3);
        let mut c = vec![0.0; 2];
        p.run(&mut c);
        assert_eq!(c, vec![3.0, -3.0], "the same length keeps what it holds");
        p.set_len(1);
        let mut d = vec![9.0, 9.0, 0.0, 0.0];
        p.run(&mut d);
        assert_eq!(d, vec![0.0, 0.0, 9.0, 9.0], "a new length starts empty");
    }

    /// The spec's settings table ("Checked against FL"): impulses from a channel on insert 1 through it into the
    /// master, whose FLEX channel reports 176 samples at 44100 Hz; optionally a second insert 2 that insert 1 also
    /// sends to and that sends to the master. Returns the export start and the delay on the path through insert 1 into
    /// the master, and on the path through insert 2.
    fn impulses(out: [f32; 3], inp: [f32; 3], second: bool) -> (u64, i64, i64) {
        let mut t = vec![TrackIn::default(); 3];
        t[0].chan = 176;
        t[1].sends = if second { vec![0, 2] } else { vec![0] };
        if second {
            t[2].sends = vec![0];
        }
        for k in 0..3 {
            (t[k].out, t[k].inp) = (out[k], inp[k]);
        }
        let l = lateness(&t, &[2, 1, 0], 44100);
        // Processing order puts every source before its destinations: 1 sends to 2, so 1 is first.
        let l2 = lateness(&t, &[1, 2, 0], 44100);
        assert_eq!(l, l2, "only sources before destinations matter");
        let chan = l.channel_pad(1, 0) as i64;
        let direct = chan + l.send_pad(1, 0) as i64;
        let through = chan + l.send_pad(1, 2) as i64 + l.send_pad(2, 0) as i64;
        (l.start, direct, through)
    }

    #[test]
    fn latency_settings_move_the_paths_and_the_export_start_as_in_fl() {
        let z = [0.0; 3];
        // Without settings: the path waits for the FLEX channel, and the export starts that late.
        let (s, p, _) = impulses(z, z, false);
        assert_eq!((s, p), (176, 176));
        // (setting, export start, path delay); the impulses move by the path delay minus the export start.
        for (out, inp, start, path) in [
            ([0.0, 5.0, 0.0], z, 221, 0),
            ([0.0, -5.0, 0.0], z, 176, 397),
            (z, [0.0, 5.0, 0.0], 221, 221),
            (z, [0.0, -5.0, 0.0], 176, 442),
            ([5.0, 0.0, 0.0], z, 397, 176),
            ([-5.0, 0.0, 0.0], z, 0, 176),
        ] {
            let (s, p, _) = impulses(out, inp, false);
            assert_eq!((s, p), (start, path), "out {out:?} in {inp:?}");
        }
        // The second insert: the direct path does not move, the path through the second insert moves by -221 / +221.
        let (s, direct, through) = impulses([0.0, 0.0, 5.0], z, true);
        assert_eq!((direct - s as i64, through - s as i64), (0, -221));
        let (s, direct, through) = impulses([0.0, 0.0, -5.0], z, true);
        assert_eq!((direct - s as i64, through - s as i64), (0, 221));
        // A negative input latency on the second insert, which no channel plays into: 221 on both paths, both +45.
        assert_eq!(impulses(z, [0.0, 0.0, -5.0], true), (176, 221, 221));
    }

    #[test]
    fn slots_that_run_and_channels_add_up_through_sends() {
        // Insert 1 with a limiter (88) and insert 2 with none, both into the master; insert 3 with two delayed slots
        // sends into insert 1.
        let mut t = vec![TrackIn::default(); 4];
        t[1] = TrackIn {
            sends: vec![0],
            slots: 88,
            ..TrackIn::default()
        };
        t[2] = TrackIn {
            sends: vec![0],
            ..TrackIn::default()
        };
        t[3] = TrackIn {
            sends: vec![1],
            slots: 300,
            chan: 40,
            ..TrackIn::default()
        };
        let l = lateness(&t, &[3, 2, 1, 0], 44100);
        assert_eq!(l.arriving, vec![428, 340, 0, 40]);
        assert_eq!(l.leaving, vec![428, 428, 0, 340]);
        assert_eq!(
            (l.send_pad(3, 1), l.send_pad(1, 0), l.send_pad(2, 0)),
            (0, 0, 428)
        );
        assert_eq!(
            (
                l.channel_pad(3, 40),
                l.channel_pad(3, 0),
                l.channel_pad(1, 0)
            ),
            (0, 40, 340)
        );
        assert_eq!(l.start, 428);
    }

    // The engine with delay compensation: 125 BPM at 96 PPQ and 48 kHz, so a tick is exactly 240 frames.

    use std::sync::{Arc, Mutex};

    use model::{
        AutoPoint, Automation, Channel, ChannelKind, Clip, ClipSource, MixerTrack, Note, Pattern,
        Project,
    };

    use crate::{Engine, PlayMode, SampleLibrary};

    const TICK: usize = 240;

    /// A sawtooth while its note is held, from the note's very frame; with `drone` it sounds from the start and never
    /// stops (and says so).
    #[derive(Default)]
    struct Gate {
        on: Option<u32>,
        off: Option<u32>,
        held: bool,
        n: u32,
        drone: bool,
    }

    impl crate::Instrument for Gate {
        fn note_on(&mut self, offset: u32, _key: u8, _velocity: f32) {
            self.on = Some(offset);
        }
        fn note_off(&mut self, offset: u32, _key: u8) {
            self.off = Some(offset);
        }
        fn process(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
            for i in 0..l.len() {
                if self.on == Some(i as u32) {
                    (self.held, self.on) = (true, None);
                }
                if self.off == Some(i as u32) {
                    (self.held, self.off) = (false, None);
                }
                let v = if self.held || self.drone {
                    0.25 + (self.n % 97) as f32 / 400.0
                } else {
                    0.0
                };
                self.n += 1;
                (l[i], r[i]) = (v, -v);
            }
        }
        fn active(&self) -> bool {
            self.drone
        }
    }

    /// An effect that delays by its frames and reports them, as one with look-ahead does; the delay it reports can be
    /// changed from outside.
    struct Late {
        line: std::collections::VecDeque<[f32; 2]>,
        reports: Arc<std::sync::atomic::AtomicU32>,
    }

    impl Late {
        fn new(frames: usize) -> Late {
            Late {
                line: vec![[0.0; 2]; frames].into(),
                reports: Arc::new((frames as u32).into()),
            }
        }
    }

    impl crate::HostedEffect for Late {
        fn process_fx(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
            for i in 0..l.len() {
                self.line.push_back([l[i], r[i]]);
                [l[i], r[i]] = self.line.pop_front().unwrap();
            }
        }
        fn reported_delay_fx(&self) -> u32 {
            self.reports.load(std::sync::atomic::Ordering::Relaxed)
        }
    }

    fn gate_channel(index: u16, insert: u16) -> Channel {
        Channel {
            id: model::Id::NONE,
            index,
            kind: ChannelKind::Plugin,
            name: None,
            plugin: None,
            plugin_state: None,
            color: None,
            enabled: true,
            volume: 0.78125,
            pan: 0.0,
            pitch_cents: 0,
            mixer_track: insert,
            sample_path: None,
            layer_children: vec![],
            envelopes: Default::default(),
            rack: Default::default(),
            misc: Default::default(),
            sound: Default::default(),
            lemon_icon: None,
        }
    }

    /// One bar: a plugin channel on each of `inserts`, each holding a note over the first two beats, and `tracks`
    /// mixer tracks routed to the master.
    fn project(inserts: &[u16], tracks: u16) -> Project {
        let notes = (0..inserts.len())
            .map(|c| Note {
                length: 192,
                ..Note::step(c as u16, 0)
            })
            .collect();
        Project {
            ppq: 96,
            tempo: Some(125.0),
            channels: inserts
                .iter()
                .enumerate()
                .map(|(c, &t)| gate_channel(c as u16, t))
                .collect(),
            patterns: vec![Pattern {
                number: 1,
                notes,
                ..Pattern::default()
            }],
            mixer: (0..tracks).map(MixerTrack::new).collect(),
            ..Project::default()
        }
    }

    /// The engine for `p` with a `Gate` on every plugin channel (droning with `drone`) and the effects `fx` (track,
    /// slot, effect) in the mixer.
    fn engine(p: &Project, fx: Vec<(usize, usize, Late)>, drone: bool) -> Engine {
        let mode = if p.arrangements.is_empty() {
            PlayMode::Pattern(1)
        } else {
            PlayMode::Song
        };
        let mut e = Engine::new(p, &mut SampleLibrary::new(None), 48000, mode);
        for c in p.channels.iter().filter(|c| c.kind == ChannelKind::Plugin) {
            e.set_instrument(
                usize::from(c.index),
                Arc::new(Mutex::new(Gate {
                    drone,
                    ..Gate::default()
                })),
            );
        }
        for (t, s, f) in fx {
            e.set_effect(t, s, Arc::new(Mutex::new(f)));
        }
        e
    }

    fn export(p: &Project, fx: Vec<(usize, usize, Late)>) -> Vec<f32> {
        engine(p, fx, false).render_all(0)
    }

    /// The first frame that is not silent.
    fn onset(s: &[f32]) -> usize {
        s.iter().position(|&v| v != 0.0).unwrap_or(s.len()) / 2
    }

    #[test]
    fn an_export_shows_no_delay_where_one_insert_is_late() {
        // Channels on inserts 1 and 2, both into the master; insert 1 holds an effect 100 frames late.
        let p = project(&[1, 2], 3);
        let reference = export(&p, vec![(1, 0, Late::new(0))]);
        assert_eq!(onset(&reference), 0);
        let late = export(&p, vec![(1, 0, Late::new(100))]);
        assert_eq!(late.len(), reference.len(), "the file keeps its length");
        assert!(late == reference, "every sample in place");
        // Two late slots on one insert add up; a slot switched off at load counts nothing.
        let late = export(&p, vec![(1, 0, Late::new(60)), (1, 3, Late::new(40))]);
        assert!(late == reference);
        let mut off = p.clone();
        off.mixer[1].slot_on[0] = false;
        let late = export(&off, vec![(1, 0, Late::new(100))]);
        assert!(late == export(&off, vec![(1, 0, Late::new(0))]));
    }

    /// spec: "Automatic": with Plugin delay compensation ▸ Automatic unticked a late slot is heard late (its track is
    /// not waited for and the export starts at 0), while a track's own latency setting still counts.
    #[test]
    fn automatic_off_leaves_the_plugins_delays_alone() {
        let mut p = project(&[1, 2], 3);
        p.pdc_off = true;
        let reference = export(&p, vec![(1, 0, Late::new(0))]);
        let late = export(&p, vec![(1, 0, Late::new(100))]);
        assert_eq!(late.len(), reference.len());
        assert!(late != reference, "insert 1 is heard late");
        let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
        e.next_tick();
        assert_eq!(
            (e.pdc.lag, e.tracks[2].routes[0].pad.len()),
            (0, 0),
            "nothing waits for it"
        );
        p.mixer[1].latency_out = 5.0;
        let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
        e.next_tick();
        assert_eq!(
            (e.pdc.lag, e.tracks[2].routes[0].pad.len()),
            (240, 240),
            "the latency setting still counts"
        );
    }

    #[test]
    fn a_slot_mixed_below_full_keeps_its_dry_part_in_line() {
        let mut p = project(&[1], 2);
        p.mixer[1].slot_mix[0] = 0.5;
        let reference = export(&p, vec![(1, 0, Late::new(0))]);
        let late = export(&p, vec![(1, 0, Late::new(100))]);
        assert!(late == reference, "the dry part waits for the effect");
    }

    #[test]
    fn a_send_waits_for_the_path_through_a_late_track() {
        // Insert 1 into the master and into insert 2, which is late and goes into the master.
        let mut p = project(&[1], 3);
        p.mixer[1].routes = vec![0, 2];
        let reference = export(&p, vec![(2, 0, Late::new(0))]);
        let late = export(&p, vec![(2, 0, Late::new(130))]);
        assert!(late == reference, "both paths meet in the master");
        let mut e = engine(&p, vec![(2, 0, Late::new(130))], false);
        e.next_tick();
        let pads = |e: &Engine| {
            e.tracks[1]
                .routes
                .iter()
                .map(|r| (r.dest, r.pad.len()))
                .collect::<Vec<_>>()
        };
        assert_eq!(pads(&e), vec![(0, 130), (2, 0)]);
        assert_eq!((e.tracks[2].routes[0].pad.len(), e.pdc.lag), (0, 130));
    }

    #[test]
    fn latency_settings_are_compensated_like_a_slots_delay() {
        // An output latency of 5 ms on insert 1 (240 frames at 48 kHz) delays insert 2 and starts the export as late.
        let with_out = |p: &mut Project| p.mixer[1].latency_out = 5.0;
        let mut p = project(&[1, 2], 3);
        with_out(&mut p);
        let mut e = engine(&p, vec![], false);
        e.next_tick();
        assert_eq!(
            (
                e.pdc.lag,
                e.tracks[1].routes[0].pad.len(),
                e.tracks[2].routes[0].pad.len()
            ),
            (240, 0, 240)
        );
        // So a channel on insert 2 is on time in the file, ...
        let reference = export(&project(&[2], 3), vec![]);
        let mut p = project(&[2], 3);
        with_out(&mut p);
        let set = export(&p, vec![]);
        assert!(set == reference);
        // ... and one on insert 1, which the setting does not delay, is early by it.
        let reference = export(&project(&[1], 3), vec![]);
        let mut p = project(&[1], 3);
        with_out(&mut p);
        let set = export(&p, vec![]);
        assert_eq!(set.len(), reference.len());
        assert!(set[..set.len() - 2 * TICK] == reference[2 * TICK..]);
    }

    #[test]
    fn automation_waits_the_whole_ticks_its_track_is_late() {
        use model::target;
        // A volume ramp on insert 1, whose effect is two ticks late: the export equals the one without the delay.
        let mut p = project(&[1], 2);
        p.channels.push(Channel {
            kind: ChannelKind::Automation,
            pan: -1.0,
            volume: 1.0,
            ..gate_channel(1, 0)
        });
        let points = vec![AutoPoint::new(0.0, 0.8), AutoPoint::new(4.0, 0.1)];
        p.automations.push(Automation {
            channel: 1,
            targets: vec![target::mixer(1, target::MIXER_VOLUME)],
            points,
            header: vec![0; 21],
            tail: vec![],
            lfo: Default::default(),
        });
        p.arrangements = vec![model::Arrangement {
            clips: vec![
                Clip::new(0, 384, 0, ClipSource::Pattern(1)),
                Clip::new(0, 384, 1, ClipSource::Channel(1)),
            ],
            tracks: (1..=2).map(model::PlaylistTrack::new).collect(),
            ..Default::default()
        }];
        let reference = export(&p, vec![(1, 0, Late::new(0))]);
        let late = export(&p, vec![(1, 0, Late::new(2 * TICK))]);
        assert_eq!(late.len(), reference.len());
        assert!(late == reference, "the ramp meets the audio it was for");
        // 1.5 ticks late: the values wait one tick, so the ramp is half a tick early in the file.
        let late = export(&p, vec![(1, 0, Late::new(TICK + TICK / 2))]);
        assert!(late != reference);
        let mut e = engine(&p, vec![(1, 0, Late::new(TICK + TICK / 2))], false);
        e.next_tick();
        assert_eq!(e.wait_ticks(model::target::Target::MixerVolume(1)), 1);
        assert_eq!(
            e.wait_ticks(model::target::Target::SlotMix(1, 0)),
            0,
            "nothing reaches the slot late"
        );
    }

    #[test]
    fn a_delay_of_a_tick_or_more_ends_the_song_on_its_first_tick_after_the_end() {
        // An instrument that never stops: the tail test sees none of the tick and calls it quiet.
        let p = project(&[1], 2);
        let mut s = Vec::new();
        assert!(engine(&p, vec![(1, 0, Late::new(TICK))], true).render_ticks(1000, &mut s));
        assert_eq!(s.len(), 2 * 385 * TICK, "the bar and one tick");
        // Less than a tick: the rest of the tick is tested, and the drone goes on (to the tail's limit).
        assert!(!engine(&p, vec![(1, 0, Late::new(TICK - 1))], true).render_ticks(1000, &mut s));
    }

    #[test]
    fn uncompensated_slot_latency_is_drained_after_the_song() {
        let mut p = project(&[1], 2);
        p.pdc_off = true;
        p.patterns[0].notes[0].length = 384;
        let late = export(&p, vec![(1, 0, Late::new(3 * TICK))]);
        let end = 384 * TICK;
        assert!(late.len() >= 2 * (end + 2 * TICK));
        assert!(
            late[2 * end..2 * (end + 2 * TICK)]
                .iter()
                .any(|sample| sample.abs() > 0.01)
        );
    }

    #[test]
    fn live_playback_skips_the_same_head_and_the_playhead_follows_what_is_heard() {
        let p = project(&[1, 2], 3);
        let export = export(&p, vec![(1, 0, Late::new(100))]);
        let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
        let mut heard = Vec::new();
        let mut blocks = Vec::new();
        while let Some((s, tick, frame, held, len)) = e.next_tick() {
            heard.extend_from_slice(s);
            blocks.push((s.len() / 2, tick, frame, held, len));
        }
        assert!(heard == export, "playback hears the export");
        // The first block lacks the head; each one after starts where the song was when its first frame was made.
        assert_eq!(blocks[0], (TICK - 100, 0.0, 0, false, TICK as u64));
        assert_eq!(
            blocks[1],
            (
                TICK,
                (TICK - 100) as f64 / TICK as f64,
                (TICK - 100) as u64,
                false,
                TICK as u64
            )
        );
        assert_eq!(blocks[5].1, 4.0 + (TICK - 100) as f64 / TICK as f64);
        // A seek starts again: empty pads and the head skipped again.
        let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
        for _ in 0..10 {
            e.next_tick();
        }
        e.seek_tick(96);
        let (n, tick) = e.next_tick().map(|(s, t, ..)| (s.len() / 2, t)).unwrap();
        assert_eq!((n, tick), (TICK - 100, 96.0));
    }

    /// A playback that follows a Stop's tails on the stream (`Engine::carry_on`) skips no head: those frames are the
    /// tails going on. Its song comes in that much later, and the playhead follows what is heard as ever.
    #[test]
    fn a_playback_that_follows_tails_skips_no_head_and_the_playhead_follows_what_is_heard() {
        let p = project(&[1, 2], 3);
        let mut old = engine(&p, vec![(1, 0, Late::new(100))], false);
        old.next_tick();
        let mut e = engine(&p, vec![(1, 0, Late::new(100))], false);
        e.carry_on(&mut old);
        let mut blocks = Vec::new();
        for _ in 0..3 {
            let (s, tick, frame, held, len) = e.next_tick().unwrap();
            blocks.push((s.len() / 2, tick, frame, held, len));
        }
        assert_eq!(
            blocks[0],
            (TICK, 0.0, 0, false, TICK as u64),
            "every frame of the first tick"
        );
        assert_eq!(
            blocks[1],
            (
                TICK,
                (TICK - 100) as f64 / TICK as f64,
                (TICK - 100) as u64,
                false,
                TICK as u64
            )
        );
        // A seek skips the head again, as any playback's.
        e.seek_tick(96);
        assert_eq!(
            e.next_tick().map(|(s, t, ..)| (s.len() / 2, t)),
            Some((TICK - 100, 96.0))
        );
    }

    /// Delay audio output: a track's direct device output waits to be as late as the master's output (here the master's
    /// own 100-frame effect); off, or with no direct output, it does not wait. A recording tapped after the slots learns
    /// their delay.
    #[test]
    fn a_direct_output_waits_for_the_master_with_delay_audio_output() {
        let direct = |delay_output: bool, out: i32| {
            let mut p = project(&[1, 2], 3);
            p.mixer[1].audio_out = out;
            p.mixer[1].delay_output = delay_output;
            let mut e = engine(
                &p,
                vec![(0, 0, Late::new(100)), (1, 0, Late::new(30))],
                false,
            );
            e.next_tick();
            e.tracks[1].direct_pad.len()
        };
        assert_eq!(
            direct(true, 1),
            100,
            "the master leaves 30 + 100 late, the track 30"
        );
        assert_eq!(direct(false, 1), 0, "heard at once");
        assert_eq!(direct(true, -1), 0, "no direct output");
        let mut p = project(&[1, 2], 3);
        (p.mixer[1].armed, p.mixer[1].rec_source) = (true, 2);
        (p.mixer[2].armed, p.mixer[2].rec_source) = (true, 1);
        let mut e = engine(
            &p,
            vec![(1, 0, Late::new(30)), (2, 0, Late::new(40))],
            false,
        );
        e.next_tick();
        assert_eq!(
            (e.tracks[1].rec_late, e.tracks[2].rec_late),
            (30, 0),
            "post FX takes pass the slot; with mixer does not"
        );
    }

    #[test]
    fn a_delay_that_changes_moves_the_pads_from_the_next_tick() {
        let p = project(&[1, 2], 3);
        let late = Late::new(100);
        let reports = late.reports.clone();
        let mut e = engine(&p, vec![(1, 0, late)], false);
        e.next_tick();
        assert_eq!((e.tracks[2].routes[0].pad.len(), e.pdc.lag), (100, 100));
        reports.store(150, std::sync::atomic::Ordering::Relaxed);
        e.next_tick();
        assert!(e.pdc.due, "read after the slot processed");
        e.next_tick();
        assert_eq!(
            (e.tracks[2].routes[0].pad.len(), e.pdc.lag),
            (150, 100),
            "no new head mid-song"
        );
        // An insert whose only slot goes off: worked out again with the next tick.
        e.tracks[1].set_slot_on(0, false);
        e.pdc.switched = true;
        e.next_tick();
        assert_eq!(e.tracks[2].routes[0].pad.len(), 0);
    }

    #[test]
    fn bypassing_one_of_several_slots_replans_insert_and_master_latency() {
        for track in [0, 1] {
            let p = project(&[1, 2], 3);
            let mut e = engine(
                &p,
                vec![(track, 0, Late::new(60)), (track, 1, Late::new(40))],
                false,
            );
            e.next_tick();
            assert_eq!(e.pdc.leaving[track], 100, "track {track}: both slots");
            e.apply_edit(crate::LiveEdit::SlotOn(track, 0, false));
            e.next_tick();
            assert_eq!(e.pdc.leaving[track], 40, "track {track}: one slot remains");
            e.apply_edit(crate::LiveEdit::MixerSlots(track, false));
            e.next_tick();
            assert_eq!(e.pdc.leaving[track], 0, "track {track}: slots disabled");
            e.apply_edit(crate::LiveEdit::MixerSlots(track, true));
            e.next_tick();
            assert_eq!(e.pdc.leaving[track], 40, "track {track}: slots restored");
        }
    }
}
