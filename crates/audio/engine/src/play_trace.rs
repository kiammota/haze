// Copyright (C) 2026 Haze contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Opt-in Play timing. Set HAZE_PLAY_TRACE=1 before starting the application.
//! Marks use a shared monotonic clock. Audio callbacks never format, allocate or lock.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Mark {
    Input,
    UiPlay,
    ControlsReady,
    ProjectReady,
    Send,
    Sent,
    Received,
    DeviceReady,
    Prefetch,
    GraphReady,
    Handoff,
    ResetDone,
    RenderStart,
    RenderDone,
    QueueReady,
    Callback,
    FirstSample,
    DevicePlayback,
    Loopback,
    Playhead,
}

const MARKS: [&str; 20] = [
    "input",
    "ui play",
    "controls ready",
    "project ready",
    "send",
    "sent",
    "audio received",
    "device ready",
    "prefetch scheduled",
    "graph ready",
    "handoff",
    "reset done",
    "render start",
    "render done",
    "queue ready",
    "callback",
    "first sample in callback",
    "estimated device playback",
    "WASAPI loopback",
    "playhead read",
];

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Work {
    Controls,
    Project,
    Send,
    Build,
    SampleIo,
    Pdc,
    Reset,
    Render,
    HostedPlugin,
    IsolatedPlugin,
}

const WORK: [&str; 10] = [
    "controls",
    "project expansion",
    "send and copies",
    "graph build",
    "sample I/O",
    "PDC preparation",
    "plugin reset",
    "render",
    "hosted plugin",
    "isolated plugin",
];

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TIMES: [AtomicU64; MARKS.len()] = [const { AtomicU64::new(0) }; MARKS.len()];
static DURATIONS: [AtomicU64; WORK.len()] = [const { AtomicU64::new(0) }; WORK.len()];
static CLOCK: OnceLock<Instant> = OnceLock::new();
static ENABLED: OnceLock<bool> = OnceLock::new();
thread_local! {
    static INPUT: Cell<Option<Instant>> = const { Cell::new(None) };
}

fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var_os("HAZE_PLAY_TRACE").is_some())
}

fn clock() -> Instant {
    *CLOCK.get_or_init(Instant::now)
}

fn stamp(at: Instant) -> u64 {
    at.saturating_duration_since(clock()).as_nanos().min(u128::from(u64::MAX - 1)) as u64 + 1
}

/// Called at the window event boundary for a key or pointer press.
pub fn input_event() {
    if enabled() {
        let _ = clock();
        INPUT.with(|input| input.set(Some(Instant::now())));
    }
}

/// Starts a new trace at Play. Synthetic callers can use this without a window event.
pub fn begin() {
    if !enabled() {
        return;
    }
    ACTIVE.store(false, Ordering::Release);
    for t in &TIMES {
        t.store(0, Ordering::Relaxed);
    }
    for t in &DURATIONS {
        t.store(0, Ordering::Relaxed);
    }
    let now = Instant::now();
    let input = INPUT.with(|input| input.take()).filter(|t| now.duration_since(*t).as_secs() < 2).unwrap_or(now);
    TIMES[Mark::Input as usize].store(stamp(input), Ordering::Relaxed);
    TIMES[Mark::UiPlay as usize].store(stamp(now), Ordering::Relaxed);
    ACTIVE.store(true, Ordering::Release);
}

pub fn mark(point: Mark) {
    if ACTIVE.load(Ordering::Acquire) && TIMES[point as usize].load(Ordering::Relaxed) == 0 {
        mark_at(point, Instant::now());
    }
}

pub fn has(point: Mark) -> bool {
    ACTIVE.load(Ordering::Acquire) && TIMES[point as usize].load(Ordering::Relaxed) != 0
}

pub fn mark_at(point: Mark, at: Instant) {
    if ACTIVE.load(Ordering::Acquire) {
        let _ = TIMES[point as usize].compare_exchange(0, stamp(at), Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// Inclusive elapsed time. Parallel work can sum to more than wall time.
pub struct Span(Option<(Work, Instant)>);

impl Span {
    pub fn new(work: Work) -> Self {
        let measuring =
            ACTIVE.load(Ordering::Acquire) && TIMES[Mark::FirstSample as usize].load(Ordering::Relaxed) == 0;
        Self(measuring.then(|| (work, Instant::now())))
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some((work, start)) = self.0 {
            DURATIONS[work as usize].fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
    }
}

/// Reports outside the audio thread. Unobserved stages are omitted.
pub fn report() {
    if !ACTIVE.swap(false, Ordering::AcqRel) {
        return;
    }
    let start = TIMES[Mark::Input as usize].load(Ordering::Relaxed);
    let mut points: Vec<_> = MARKS
        .iter()
        .zip(&TIMES)
        .filter_map(|(name, time)| {
            let time = time.load(Ordering::Relaxed);
            (time != 0).then_some((time, *name))
        })
        .collect();
    points.sort_unstable_by_key(|p| p.0);
    for (time, name) in points {
        eprintln!("[play trace] {name}: {:.3} ms", time.saturating_sub(start) as f64 / 1_000_000.0);
    }
    for (name, time) in WORK.iter().zip(&DURATIONS) {
        let ns = time.load(Ordering::Relaxed);
        if ns != 0 {
            eprintln!("[play trace] {name} work: {:.3} ms", ns as f64 / 1_000_000.0);
        }
    }
}

/// Called by the UI timer, including for silent projects.
pub fn report_if_due() {
    if ACTIVE.load(Ordering::Acquire) {
        let start = TIMES[Mark::Input as usize].load(Ordering::Relaxed);
        if stamp(Instant::now()).saturating_sub(start) > 1_000_000_000 {
            report();
        }
    }
}
