// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Bounded, sample-addressed handoff from the audio callback to the VST 2 bridge worker.
//! The callback never waits for the worker. Late or dropped blocks produce silence.

use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::abi::{MidiEvent, TimeInfo};

/// Fixed live latency in frames, included in the host's PDC report.
pub const LATENCY: u32 = 2048;
pub const CHUNK: usize = 256;
const AUDIO_CAP: usize = 8192;
const SLOTS: usize = 4096;
const COMMANDS: usize = 8192;
const MAX_PARAMS: usize = 2048;
const MAX_MIDI: usize = 512;
const FREE: u8 = 0;
const READY: u8 = 1;
const DONE: u8 = 2;

#[derive(Clone, Copy)]
pub enum Command {
    Param(u32, f32),
    Midi(MidiEvent),
}

#[derive(Clone, Copy, Default)]
struct Meta {
    start: u64,
    epoch: u64,
    command_start: u64,
    commands: usize,
    frames: usize,
    time: TimeInfo,
}

struct Slot {
    state: AtomicU8,
    meta: UnsafeCell<Meta>,
}

/// Counters also let non-audio control calls wait for outstanding bridge work.
#[derive(Default)]
pub struct Progress {
    published: AtomicU64,
    completed: AtomicU64,
    epoch: AtomicU64,
    acknowledged: AtomicU64,
    failed: AtomicBool,
}

impl Progress {
    /// Called only on a control thread, with the instance locked against new submissions.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if self.completed.load(Ordering::Acquire) == self.published.load(Ordering::Acquire)
                && self.acknowledged.load(Ordering::Acquire) == self.epoch.load(Ordering::Acquire)
            {
                return !self.failed.load(Ordering::Acquire);
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
}

struct Shared {
    slots: Box<[Slot]>,
    commands: Box<[UnsafeCell<MaybeUninit<Command>>]>,
    audio: Box<[UnsafeCell<f32>]>,
    ins: usize,
    outs: usize,
    command_read: AtomicU64,
    stop: AtomicBool,
    force_end: AtomicBool,
    progress: Arc<Progress>,
}

// SAFETY: the producer owns FREE slots and publishes immutable metadata with
// READY. The worker owns their audio output until it publishes DONE. The
// producer releases a slot only after DONE and playback. Audio ring space and
// command ring space are reserved before writing and cannot overlap live data.
unsafe impl Sync for Shared {}

impl Shared {
    fn sample_ptr(&self, channel: usize, frame: u64) -> *mut f32 {
        let index = channel * AUDIO_CAP + (frame as usize & (AUDIO_CAP - 1));
        // SAFETY: UnsafeCell is transparent and the index is within the ring.
        unsafe { self.audio.as_ptr().cast::<f32>().cast_mut().add(index) }
    }

    /// Copy a planar channel across the ring's wrap point.
    unsafe fn write_audio(&self, channel: usize, frame: u64, src: *const f32, n: usize) {
        let at = frame as usize & (AUDIO_CAP - 1);
        let first = n.min(AUDIO_CAP - at);
        unsafe {
            std::ptr::copy_nonoverlapping(src, self.sample_ptr(channel, frame), first);
            if first < n {
                std::ptr::copy_nonoverlapping(
                    src.add(first),
                    self.sample_ptr(channel, frame + first as u64),
                    n - first,
                );
            }
        }
    }

    unsafe fn read_audio(&self, channel: usize, frame: u64, dst: *mut f32, n: usize) {
        let at = frame as usize & (AUDIO_CAP - 1);
        let first = n.min(AUDIO_CAP - at);
        unsafe {
            std::ptr::copy_nonoverlapping(self.sample_ptr(channel, frame), dst, first);
            if first < n {
                std::ptr::copy_nonoverlapping(
                    self.sample_ptr(channel, frame + first as u64),
                    dst.add(first),
                    n - first,
                );
            }
        }
    }
}

/// Work performed on the IPC thread. All slices are planar, with `frames` samples per channel.
pub enum Work<'a> {
    Reset {
        force_end: bool,
    },
    Process {
        frames: usize,
        time: TimeInfo,
        commands: &'a [Command],
        input: &'a [f32],
        output: &'a mut [f32],
    },
}

pub struct Pipeline {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    commands: Vec<Command>,
    params: usize,
    midi: usize,
    overflow: bool,
    dropping: bool,
    command_write: u64,
    write: u64,
    play: u64,
    frame: u64,
    pending_until: u64,
}

impl Pipeline {
    pub fn new(
        ins: usize,
        outs: usize,
        progress: Arc<Progress>,
        mut execute: impl for<'a> FnMut(Work<'a>) -> bool + Send + 'static,
    ) -> std::io::Result<Self> {
        assert!(ins <= 64 && outs <= 64);
        let shared = Arc::new(Shared {
            slots: (0..SLOTS)
                .map(|_| Slot {
                    state: AtomicU8::new(FREE),
                    meta: UnsafeCell::new(Meta::default()),
                })
                .collect(),
            commands: (0..COMMANDS)
                .map(|_| UnsafeCell::new(MaybeUninit::uninit()))
                .collect(),
            audio: (0..(ins + outs) * AUDIO_CAP)
                .map(|_| UnsafeCell::new(0.0))
                .collect(),
            ins,
            outs,
            command_read: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            force_end: AtomicBool::new(false),
            progress: progress.clone(),
        });
        let s = shared.clone();
        let start = progress.published.load(Ordering::Acquire);
        let worker = thread::Builder::new()
            .name("vst2-live-ipc".into())
            .spawn(move || {
                let mut read = start;
                let mut seen = s.progress.acknowledged.load(Ordering::Acquire);
                let mut commands = Vec::with_capacity(MAX_PARAMS + MAX_MIDI);
                let mut input = vec![0.0; s.ins * CHUNK];
                let mut output = vec![0.0; s.outs * CHUNK];
                loop {
                    let epoch = s.progress.epoch.load(Ordering::Acquire);
                    if epoch != seen {
                        let force_end = s.force_end.swap(false, Ordering::AcqRel);
                        if !execute(Work::Reset { force_end }) {
                            s.progress.failed.store(true, Ordering::Release);
                        }
                        seen = epoch;
                        s.progress.acknowledged.store(seen, Ordering::Release);
                    }
                    if s.stop.load(Ordering::Acquire) {
                        let _ = execute(Work::Reset { force_end: false });
                        break;
                    }
                    if read == s.progress.published.load(Ordering::Acquire) {
                        thread::sleep(Duration::from_micros(500));
                        continue;
                    }
                    let slot = &s.slots[read as usize % SLOTS];
                    if slot.state.load(Ordering::Acquire) != READY {
                        thread::sleep(Duration::from_micros(500));
                        continue;
                    }
                    // SAFETY: READY publishes metadata; the producer cannot reuse it until DONE.
                    let m = unsafe { *slot.meta.get() };
                    if m.epoch > seen {
                        // A reset arrived between the epoch check and this slot.
                        continue;
                    }
                    commands.clear();
                    for i in 0..m.commands {
                        let at = (m.command_start as usize + i) % COMMANDS;
                        // SAFETY: the producer initialized this reserved command before publishing READY.
                        commands.push(unsafe { (*s.commands[at].get()).assume_init_read() });
                    }
                    s.command_read
                        .store(m.command_start + m.commands as u64, Ordering::Release);
                    if m.epoch == seen && !s.progress.failed.load(Ordering::Acquire) {
                        for c in 0..s.ins {
                            // SAFETY: the slot reserves these samples until DONE.
                            unsafe {
                                s.read_audio(
                                    c,
                                    m.start,
                                    input.as_mut_ptr().add(c * m.frames),
                                    m.frames,
                                )
                            };
                        }
                        let out = &mut output[..s.outs * m.frames];
                        out.fill(0.0);
                        if execute(Work::Process {
                            frames: m.frames,
                            time: m.time,
                            commands: &commands,
                            input: &input[..s.ins * m.frames],
                            output: out,
                        }) {
                            for c in 0..s.outs {
                                // SAFETY: the worker exclusively owns output samples until DONE.
                                unsafe {
                                    s.write_audio(
                                        s.ins + c,
                                        m.start,
                                        out.as_ptr().add(c * m.frames),
                                        m.frames,
                                    )
                                };
                            }
                        } else {
                            s.progress.failed.store(true, Ordering::Release);
                        }
                    }
                    slot.state.store(DONE, Ordering::Release);
                    read += 1;
                    s.progress.completed.store(read, Ordering::Release);
                }
            })?;
        Ok(Self {
            shared,
            worker: Some(worker),
            commands: Vec::with_capacity(MAX_PARAMS + MAX_MIDI),
            params: 0,
            midi: 0,
            overflow: false,
            dropping: false,
            command_write: 0,
            write: start,
            play: start,
            frame: 0,
            pending_until: 0,
        })
    }

    pub fn param(&mut self, index: u32, value: f32) {
        if self.params == MAX_PARAMS {
            self.overflow = true;
        } else {
            self.params += 1;
            self.commands.push(Command::Param(index, value));
        }
    }

    pub fn midi(&mut self, event: MidiEvent) {
        if self.midi == MAX_MIDI {
            self.overflow = true;
        } else {
            self.midi += 1;
            self.commands.push(Command::Midi(event));
        }
    }

    /// Discards queued audio and requests an all-notes-off / end on the worker.
    pub fn reset(&mut self) {
        self.shared.progress.epoch.fetch_add(1, Ordering::AcqRel);
        self.pending_until = self.frame;
        self.clear_commands();
    }

    /// Ends a session started by synchronous offline processing on the worker.
    pub fn reset_after_offline(&mut self) {
        self.shared.force_end.store(true, Ordering::Release);
        self.reset();
    }

    pub fn pending(&self) -> bool {
        self.frame < self.pending_until
    }

    /// Waits on a control thread after submissions have stopped.
    pub fn quiesce(&self) -> bool {
        self.shared.progress.wait_idle(Duration::from_secs(7))
    }

    fn clear_commands(&mut self) {
        self.commands.clear();
        self.params = 0;
        self.midi = 0;
        self.overflow = false;
    }

    fn reap(&mut self, target: u64) {
        while self.play < self.write {
            let slot = &self.shared.slots[self.play as usize % SLOTS];
            if slot.state.load(Ordering::Acquire) != DONE {
                break;
            }
            // SAFETY: DONE publishes immutable metadata, and only this producer frees the slot.
            let m = unsafe { *slot.meta.get() };
            if m.epoch == self.shared.progress.epoch.load(Ordering::Acquire)
                && m.start + m.frames as u64 > target
            {
                break;
            }
            slot.state.store(FREE, Ordering::Release);
            self.play += 1;
        }
    }

    /// Submit and play a piece. Pointers must address `frames` valid, non-overlapping samples.
    pub unsafe fn process(
        &mut self,
        inputs: &[*const f32],
        outputs: &[*mut f32],
        frames: usize,
        time: TimeInfo,
    ) {
        debug_assert!(
            frames <= CHUNK && inputs.len() == self.shared.ins && outputs.len() == self.shared.outs
        );
        if frames == 0
            || frames > CHUNK
            || inputs.len() != self.shared.ins
            || outputs.len() != self.shared.outs
        {
            self.clear_commands();
            return;
        }
        for &out in outputs {
            if !out.is_null() {
                // SAFETY: caller supplies writable output buffers of `frames` samples.
                unsafe { std::ptr::write_bytes(out, 0, frames) };
            }
        }
        let delay = u64::from(LATENCY);
        let mut offset = delay.saturating_sub(self.frame).min(frames as u64) as usize;
        self.reap(self.frame.saturating_sub(delay));
        while offset < frames && self.play < self.write {
            let slot = &self.shared.slots[self.play as usize % SLOTS];
            let state = slot.state.load(Ordering::Acquire);
            // SAFETY: published slots have immutable metadata until this producer frees them.
            let m = unsafe { *slot.meta.get() };
            let target = self.frame + offset as u64 - delay;
            if m.start + m.frames as u64 <= target {
                if state != DONE {
                    break;
                }
                slot.state.store(FREE, Ordering::Release);
                self.play += 1;
                continue;
            }
            if m.start > target {
                offset += ((m.start - target) as usize).min(frames - offset);
                continue;
            }
            let n = ((m.start + m.frames as u64 - target) as usize).min(frames - offset);
            if state == DONE && m.epoch == self.shared.progress.epoch.load(Ordering::Acquire) {
                for (c, &out) in outputs.iter().enumerate() {
                    if !out.is_null() {
                        // SAFETY: DONE publishes output, and the slot remains reserved during this copy.
                        unsafe {
                            self.shared
                                .read_audio(self.shared.ins + c, target, out.add(offset), n)
                        };
                    }
                }
            }
            offset += n;
        }
        let epoch = self.shared.progress.epoch.load(Ordering::Acquire);
        let space = if self.play == self.write {
            true
        } else {
            // SAFETY: the oldest published slot has not yet been released by this producer.
            let oldest = unsafe { *self.shared.slots[self.play as usize % SLOTS].meta.get() };
            self.frame + frames as u64 - oldest.start <= AUDIO_CAP as u64
        };
        let slot = &self.shared.slots[self.write as usize % SLOTS];
        let can_submit = !self.overflow
            && !self.shared.progress.failed.load(Ordering::Acquire)
            && self.write - self.play < SLOTS as u64
            && space
            && self.command_write - self.shared.command_read.load(Ordering::Acquire)
                + self.commands.len() as u64
                <= COMMANDS as u64
            && slot.state.load(Ordering::Acquire) == FREE;
        if can_submit {
            let has_input = inputs.iter().any(|&src| {
                if src.is_null() {
                    return false;
                }
                // SAFETY: input buffers hold `frames` readable samples.
                unsafe { std::slice::from_raw_parts(src, frames) }
                    .iter()
                    .any(|&x| x != 0.0)
            });
            if !self.commands.is_empty() || has_input {
                self.pending_until = self.frame + frames as u64 + delay;
            }
            for (i, &command) in self.commands.iter().enumerate() {
                let at = (self.command_write as usize + i) % COMMANDS;
                // SAFETY: capacity was reserved and the consumer has released these command entries.
                unsafe { (*self.shared.commands[at].get()).write(command) };
            }
            for (c, &src) in inputs.iter().enumerate() {
                if src.is_null() {
                    // SAFETY: this newly reserved ring range is not in use by the worker.
                    let zeros = [0.0f32; CHUNK];
                    unsafe {
                        self.shared
                            .write_audio(c, self.frame, zeros.as_ptr(), frames)
                    };
                } else {
                    // SAFETY: caller supplies readable input buffers and this ring range is reserved.
                    unsafe { self.shared.write_audio(c, self.frame, src, frames) };
                }
            }
            // SAFETY: this slot is FREE and owned by the producer.
            unsafe {
                *slot.meta.get() = Meta {
                    start: self.frame,
                    epoch,
                    command_start: self.command_write,
                    commands: self.commands.len(),
                    frames,
                    time,
                };
            }
            self.command_write += self.commands.len() as u64;
            slot.state.store(READY, Ordering::Release);
            self.write += 1;
            self.shared
                .progress
                .published
                .store(self.write, Ordering::Release);
            self.dropping = false;
        } else if !self.dropping {
            self.reset();
            self.dropping = true;
        }
        self.frame += frames as u64;
        self.clear_commands();
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        self.reset();
        if !self.quiesce() {
            self.shared.progress.failed.store(true, Ordering::Release);
        }
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn submit(p: &mut Pipeline, input: &[f32], output: &mut [f32]) {
        let inp = [input.as_ptr()];
        let out = [output.as_mut_ptr()];
        // SAFETY: both slices cover the requested number of frames.
        let time = TimeInfo {
            sample_pos: 1234.0,
            ..TimeInfo::default()
        };
        unsafe { p.process(&inp, &out, input.len(), time) };
    }

    #[test]
    fn variable_blocks_preserve_audio_timing_and_commands() {
        let progress = Arc::new(Progress::default());
        let mut gain = 1.0;
        let mut p = Pipeline::new(1, 1, progress, move |work| {
            match work {
                Work::Reset { .. } => gain = 1.0,
                Work::Process {
                    frames,
                    time,
                    commands,
                    input,
                    output,
                } => {
                    assert_eq!(input.len(), frames);
                    assert_eq!(time.sample_pos, 1234.0);
                    for command in commands {
                        match *command {
                            Command::Param(0, v) => gain = v,
                            Command::Midi(event) => {
                                assert_eq!(event.data, [0x90, 60, 100, 0]);
                                gain += 1.0;
                            }
                            Command::Param(..) => {}
                        }
                    }
                    for (o, &i) in output.iter_mut().zip(input) {
                        *o = i * gain;
                    }
                }
            }
            true
        })
        .unwrap();
        p.param(0, 2.0);
        p.midi(MidiEvent::new(0, [0x90, 60, 100]));
        let mut first = [0.0; 17];
        submit(&mut p, &[0.5; 17], &mut first);
        assert!(p.pending());
        assert!(p.quiesce());
        assert_eq!(first, [0.0; 17]);
        let mut sent = 17usize;
        while sent < LATENCY as usize {
            let n = (LATENCY as usize - sent).min(97);
            let input = vec![0.25; n];
            let mut output = vec![1.0; n];
            submit(&mut p, &input, &mut output);
            assert!(p.quiesce());
            assert!(output.iter().all(|&x| x == 0.0));
            sent += n;
        }
        let mut output = [0.0; 32];
        submit(&mut p, &[0.0; 32], &mut output);
        assert_eq!(&output[..17], &[1.5; 17]);
        assert_eq!(&output[17..], &[0.75; 15]);
    }

    #[test]
    fn reset_discards_old_audio_and_restarts_the_worker() {
        let progress = Arc::new(Progress::default());
        let forced = Arc::new(AtomicBool::new(false));
        let observed = forced.clone();
        let mut p = Pipeline::new(1, 1, progress, move |work| {
            match work {
                Work::Process { input, output, .. } => output.copy_from_slice(input),
                Work::Reset { force_end } => {
                    if force_end {
                        observed.store(true, Ordering::Release);
                    }
                }
            }
            true
        })
        .unwrap();
        let mut out = [0.0; CHUNK];
        submit(&mut p, &[1.0; CHUNK], &mut out);
        assert!(p.quiesce());
        p.reset();
        assert!(!p.pending());
        assert!(p.quiesce());
        p.reset_after_offline();
        assert!(p.quiesce());
        assert!(forced.load(Ordering::Acquire));
        for _ in 0..LATENCY as usize / CHUNK {
            submit(&mut p, &[2.0; CHUNK], &mut out);
            assert!(p.quiesce());
            assert!(out.iter().all(|&v| v == 0.0));
        }
        submit(&mut p, &[0.0; CHUNK], &mut out);
        assert_eq!(out, [2.0; CHUNK]);
    }

    #[test]
    fn stalled_worker_never_blocks_the_producer_and_recovers_after_reset() {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let mut first = true;
        let progress = Arc::new(Progress::default());
        let mut p = Pipeline::new(1, 1, progress, move |work| {
            if matches!(work, Work::Process { .. }) && first {
                first = false;
                entered_tx.send(()).unwrap();
                release_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            if let Work::Process { input, output, .. } = work {
                output.copy_from_slice(input);
            }
            true
        })
        .unwrap();
        let mut out = [0.0; CHUNK];
        submit(&mut p, &[1.0; CHUNK], &mut out);
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        for _ in 0..AUDIO_CAP / CHUNK + 4 {
            submit(&mut p, &[1.0; CHUNK], &mut out);
            assert!(out.iter().all(|&v| v == 0.0));
        }
        release_tx.send(()).unwrap();
        assert!(p.quiesce());
        submit(&mut p, &[1.0; CHUNK], &mut out);
        assert!(p.quiesce());
    }
}
