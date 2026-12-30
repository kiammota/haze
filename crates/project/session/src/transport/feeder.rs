// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::Engine;
use engine::play_trace::{self as trace, Mark, Span, Work};

use super::queue::Queue;
use super::slot_lock::SlotLock;
use super::{reset_some, sound_lately, Ctl, Instruments, PAUSED, PLAYING, Shared, Slot, SILENT};

/// What a stream keeps queued beyond the block its device is about to take (spec: audio/devices.md "Render-ahead"):
/// one block more, since some drivers ask for two blocks back to back, but at least `MARGIN_MIN` seconds (the feeder
/// has to wake and render a tick between two blocks) and at most `MARGIN_MAX`. Together with the block and part of a
/// tick it is what a live edit or note waits for.
const MARGIN_MIN: f64 = 0.003;
pub(super) const MARGIN_MAX: f64 = 0.006;
/// Renders whichever engine is in a stream's slot into its queue, ahead of the device (on its own thread; tests call
/// `fill` directly).
pub(super) struct Feeder {
    pub(super) slot: Arc<SlotLock<Slot>>,
    queue: Arc<Queue>,
    shared: Arc<Shared>,
    ctl: Arc<Ctl>,
    /// The hosted plugins, reset when an engine handed in asks for it (`Slot::reset`).
    hosts: Instruments,
    /// Publish the mixer meters and the load (the stream that plays, not the previews').
    pub(super) meters: bool,
    rate: u32,
    /// Time spent rendering and frames rendered since the load was last published.
    busy: Duration,
    rendered: u64,
    /// The engine's voices after the last fill (registered in `Shared::engine_voices`).
    pub(super) voices: Arc<AtomicU32>,
    /// The engine rendered (`Slot::epoch`), where in the queue it started, and whether it comes in from silence.
    epoch: u64,
    epoch_at: u64,
    trace_from: u64,
    fade_in: bool,
}

/// Frames a stream keeps queued beyond a device block of `block` frames (see `MARGIN_MIN`).
pub(super) fn margin(block: u64, rate: u32) -> u64 {
    let frames = |seconds: f64| (f64::from(rate) * seconds) as u64;
    block.clamp(frames(MARGIN_MIN), frames(MARGIN_MAX))
}

impl Feeder {
    pub(super) fn new(
        slot: Arc<SlotLock<Slot>>,
        queue: Arc<Queue>,
        shared: Arc<Shared>,
        ctl: Arc<Ctl>,
        rate: u32,
        hosts: Instruments,
    ) -> Feeder {
        let voices = Arc::new(AtomicU32::new(0));
        if let Ok(mut v) = shared.engine_voices.lock() {
            v.retain(|w| w.strong_count() > 0);
            v.push(Arc::downgrade(&voices));
        }
        Feeder {
            slot,
            queue,
            shared,
            ctl,
            hosts,
            meters: true,
            rate,
            busy: Duration::ZERO,
            rendered: 0,
            voices,
            epoch: 0,
            epoch_at: 0,
            trace_from: 0,
            fade_in: false,
        }
    }

    /// Renders whole ticks until the queue holds one device block (`block` frames before the device has asked) and
    /// the margin beyond it, or the engine has played out. It stops at the first tick that gets there, so the device
    /// finds the block, the margin and less than a tick more queued. An engine just handed in starts after the resets
    /// it asked for, and only its own ticks count: the callback goes on to them once it has faded out the ones before.
    pub(super) fn fill(&mut self, block: usize) {
        let slot = self.slot.clone();
        let Ok(mut slot) = slot.lock_feeder() else {
            return;
        };
        let t0 = Instant::now();
        let begun = slot.epoch != self.epoch;
        if begun {
            let bits = std::mem::take(&mut slot.reset);
            if bits != 0 {
                let _reset = Span::new(Work::Reset);
                reset_some(&self.hosts, bits);
            }
            if self.ctl.report.load(Ordering::Relaxed) {
                trace::mark(Mark::ResetDone);
            }
            (self.epoch, self.epoch_at, self.fade_in) = (
                slot.epoch,
                self.queue.written.load(Ordering::Relaxed),
                slot.fade_in,
            );
        }
        match slot.engine.as_mut() {
            Some(e) => self.render(e, block, t0, begun),
            None => {
                self.queue.ended.store(true, Ordering::Release);
                self.voices.store(0, Ordering::Relaxed);
            }
        }
        if begun {
            self.queue.begin(self.epoch, self.epoch_at, self.fade_in);
            self.ctl.want.store(self.epoch, Ordering::Release);
            if self.ctl.report.load(Ordering::Relaxed) {
                trace::mark(Mark::QueueReady);
            }
            #[cfg(test)]
            self.shared.feed_ready.fetch_add(1, Ordering::Release);
        }
    }

    fn render(&mut self, e: &mut Engine, block: usize, t0: Instant, stage: bool) {
        e.set_buffered_render(true);
        if stage {
            self.trace_from = self.epoch_at;
        }
        let block = block.max(self.queue.block.load(Ordering::Relaxed)) as u64;
        let w = self.queue.w as u64;
        let want = w * (block + margin(block, self.rate));
        // While the callback still plays the engine before, what that left queued does not count.
        let from = if self.queue.playing.load(Ordering::Acquire) == self.epoch {
            0
        } else {
            self.epoch_at
        };
        let queued = |q: &Queue| {
            q.written
                .load(Ordering::Acquire)
                .saturating_sub(q.read.load(Ordering::Acquire).max(from))
        };
        // Song playback loops over the loop points as they are now.
        if self.ctl.report.load(Ordering::Relaxed) {
            let r = self.shared.loop_range.load(Ordering::Relaxed);
            e.set_loop_range((r != 0).then_some((r >> 32, r & 0xffff_ffff)));
            match self.shared.jump.swap(0, Ordering::Relaxed) {
                0 => {}
                j => e.jump_on(j >> 32, j & 0xffff_ffff),
            }
        }
        let mut frames = 0u64;
        let mut peak = 0.0f32;
        // At most the queue's worth per call: rendering slower than the device plays (an overloaded engine), the queue
        // never fills, and the loop would hold the slot for good, so that Stop and closing the app waited on it
        // forever (issue #507). Returning lets them in; the next wake renders on.
        while queued(&self.queue) < want && frames * w < want && self.queue.has_room() {
            e.set_wave_capture(self.meters && self.shared.wave_enabled.load(Ordering::Acquire));
            let wave_start = e.wave_frame();
            let tick_start = Instant::now();
            if stage && self.ctl.report.load(Ordering::Relaxed) {
                trace::mark(Mark::RenderStart);
            }
            let render = Span::new(Work::Render);
            let tick = e.next_tick();
            drop(render);
            if stage && self.ctl.report.load(Ordering::Relaxed) {
                trace::mark(Mark::RenderDone);
            }
            if self.meters {
                self.shared
                    .render_max_ns
                    .fetch_max(tick_start.elapsed().as_nanos() as u64, Ordering::Relaxed);
            }
            match tick {
                None => {
                    self.queue.ended.store(true, Ordering::Release);
                    break;
                }
                Some((s, tick, frame, held, tick_frames)) => {
                    frames += s.len() as u64 / w;
                    peak = s.iter().fold(peak, |m, x| m.max(x.abs()));
                    let at = self.queue.written.load(Ordering::Relaxed) / w;
                    if self.ctl.report.load(Ordering::Relaxed)
                        && trace::active()
                        && !trace::has(Mark::RenderedSignal)
                        && let Some(frame) = s
                            .chunks_exact(w as usize)
                            .position(|f| f.iter().any(|v| v.abs() > 0.0005))
                    {
                        trace::rendered_signal(
                            at.saturating_sub(self.trace_from / w) + frame as u64,
                        );
                    }
                    let _queue = Span::new(Work::Queue);
                    if stage {
                        self.queue.push_staged(s, tick, frame, held, tick_frames);
                    } else {
                        self.queue.push(s, tick, frame, held, tick_frames);
                    }
                    drop(_queue);
                    if let (Some(start), Some(end)) = (wave_start, e.wave_frame()) {
                        let width = e.wave_bin_frames();
                        let first = start / width;
                        let last = end / width;
                        if last > first {
                            self.shared.wave_clock.store(
                                at + (last * width).saturating_sub(start),
                                Ordering::Release,
                            );
                            for index in
                                first.max(last.saturating_sub(Engine::WAVE_BINS as u64))..last
                            {
                                let end = at + ((index + 1) * width).saturating_sub(start);
                                self.shared
                                    .wave_bins
                                    .publish(end, |peaks| e.wave_bin_into(index, peaks));
                            }
                        }
                    }
                    // The playback's meters wait for the device to play this tick.
                    if self.meters && self.ctl.report.load(Ordering::Relaxed) {
                        if let Ok(mut peaks) = self.shared.channel_peaks.try_lock() {
                            peaks.tick(at, e.channel_peaks());
                        }
                        if let Ok(mut peaks) = self.shared.playlist_peaks.try_lock() {
                            peaks.tick(at, e.playlist_peaks());
                        }
                        // Meter readers must never delay rendering.
                        if let Ok(mut t) = self.shared.tracks.try_lock() {
                            t.tick(at, e);
                        }
                    }
                    self.queue.ended.store(e.finished(), Ordering::Release);
                }
            }
            // The song came to a Marker pause: the transport is paused there, as by the Play button (spec:
            // audio/transport.md "Time markers in SONG mode").
            if let Some(t) = e.take_marker_pause()
                && self.ctl.report.load(Ordering::Relaxed)
                && self
                    .shared
                    .state
                    .compare_exchange(PLAYING, PAUSED, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                self.ctl.held.store(true, Ordering::Relaxed);
                self.shared.marker_hold.store(t + 1, Ordering::Release);
                if let Ok(mut v) = self.shared.sounding.try_lock() {
                    v.clear();
                }
            }
        }
        self.voices.store(e.voice_count() as u32, Ordering::Relaxed);
        // A hosted plugin that missed a tick (busy elsewhere) is heard as a gap: a dropout like an empty block.
        let missed = e.take_missed();
        if missed > 0 {
            self.shared.underruns.fetch_add(missed, Ordering::Relaxed);
            self.shared.plugin_late.fetch_add(missed, Ordering::Relaxed);
            if peak > SILENT || sound_lately(&self.shared) {
                self.shared.heard.fetch_add(missed, Ordering::Relaxed);
            }
        }
        if frames > 0 && self.meters {
            let spent = t0.elapsed();
            self.shared
                .render_ns
                .fetch_add(spent.as_nanos() as u64, Ordering::Relaxed);
            self.busy += spent;
            self.rendered += frames;
            if self.rendered >= u64::from(self.rate / 4) {
                let load = self.busy.as_secs_f64() * f64::from(self.rate) / self.rendered as f64;
                self.shared
                    .load
                    .store((load as f32).to_bits(), Ordering::Relaxed);
                (self.busy, self.rendered) = (Duration::ZERO, 0);
            }
            if let Ok(mut t) = self.shared.tracks.try_lock() {
                e.take_track_peaks(&mut t.now);
            }
        }
        // So does the tempo shown.
        if frames > 0 && self.ctl.report.load(Ordering::Relaxed) {
            self.shared
                .tempo
                .store(e.tempo().to_bits(), Ordering::Relaxed);
        }
        // Lit keys run ahead of what is heard by the queue's length (a few milliseconds).
        if frames > 0
            && self.ctl.report.load(Ordering::Relaxed)
            && let Ok(mut v) = self.shared.sounding.try_lock()
        {
            v.clear();
            if !e.paused() {
                v.extend(e.sounding().map(|(c, k)| (c as u16, k)));
            }
        }
    }
}

/// A stream's feeder thread: woken by the device callback after each block; stopped and joined when dropped.
pub(super) struct FeedThread {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl FeedThread {
    pub(super) fn spawn(mut feeder: Feeder) -> FeedThread {
        let stop = Arc::new(AtomicBool::new(false));
        let handle = std::thread::Builder::new()
            .name("lemonstudio-feeder".into())
            .spawn({
                let stop = stop.clone();
                move || {
                    raise_feeder_priority();
                    while !stop.load(Ordering::Acquire) {
                        feeder.fill(0);
                        if feeder.queue.ended.load(Ordering::Acquire) && feeder.queue.queued() == 0
                        {
                            std::thread::park();
                        } else {
                            // The device callback unparks the feeder after a block. Waiting indefinitely avoids
                            // an idle 5 ms polling loop while preserving the existing safety margin.
                            std::thread::park();
                        }
                    }
                }
            })
            .expect("spawn feeder thread");
        FeedThread {
            stop,
            handle: Some(handle),
        }
    }

    pub(super) fn thread(&self) -> Option<std::thread::Thread> {
        self.handle.as_ref().map(|h| h.thread().clone())
    }

    /// Renders now (a live note arrived).
    pub(super) fn wake(&self) {
        if let Some(h) = &self.handle {
            h.thread().unpark();
        }
    }
}

impl Drop for FeedThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            h.thread().unpark();
            let _ = h.join();
        }
    }
}

/// The feeder renders for the device: it runs above the UI.
#[cfg(windows)]
pub fn raise_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
    };
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
}

/// macOS: the user-interactive class keeps the feeder on the performance cores.
#[cfg(target_os = "macos")]
pub fn raise_priority() {
    // SAFETY: changes the calling thread's own QoS class.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE, 0);
    }
}

/// Linux: real-time priority, by itself or through rtkit (`crate::rt`); at normal priority when neither allows it. The
/// mixing threads (`crate::mix_threads`) take it too.
#[cfg(target_os = "linux")]
pub fn raise_priority() {
    if let Err(e) = crate::rt::promote(crate::rt::tid()) {
        crate::dropout_log::write(&format!("mixing thread: normal priority ({e})"));
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn raise_priority() {}

/// The feeder's priority; on Linux it is also named the feeder for the dropout log (`crate::rt::Role`).
#[cfg(target_os = "linux")]
fn raise_feeder_priority() {
    let tid = crate::rt::tid();
    crate::rt::set_role(crate::rt::Role::Feeder, tid);
    match crate::rt::promote(tid) {
        Ok(()) => crate::dropout_log::write("feeder: real-time priority"),
        Err(e) => {
            eprintln!("Audio: the feeder runs at normal priority ({e})");
            crate::dropout_log::write(&format!("feeder: normal priority ({e})"));
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn raise_feeder_priority() {
    raise_priority();
}
