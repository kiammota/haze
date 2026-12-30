// Copyright (C) 2026 Haze contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Opt-in Play timing. Set HAZE_PLAY_TRACE=1 before starting the application.
//! Marks use a shared monotonic clock. Audio callbacks never format, allocate or lock.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::atomic::{AtomicU32, AtomicUsize};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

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
    RenderedSignal,
    QueueReady,
    Callback,
    FirstSample,
    Signal,
    DevicePlayback,
    Loopback,
    Playhead,
}

const MARKS: [&str; 22] = [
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
    "first signal rendered",
    "queue ready",
    "callback",
    "first sample in callback",
    "sample above -66 dBFS",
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
    IsolatedWait,
    Preroll,
    Queue,
    LockWait,
    PluginActivation,
}

const WORK: [&str; 15] = [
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
    "isolated worker wait",
    "PDC preroll",
    "queue write",
    "plugin lock wait",
    "plugin activation",
];

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TIMES: [AtomicU64; MARKS.len()] = [const { AtomicU64::new(0) }; MARKS.len()];
static DURATIONS: [AtomicU64; WORK.len()] = [const { AtomicU64::new(0) }; WORK.len()];
static CLOCK: OnceLock<Instant> = OnceLock::new();
static SIGNAL_FRAME: AtomicU64 = AtomicU64::new(0);
const OUTPUT_FRAMES: usize = 1024;
static OUTPUT: [AtomicU32; OUTPUT_FRAMES] = [const { AtomicU32::new(0) }; OUTPUT_FRAMES];
static OUTPUT_COUNT: AtomicUsize = AtomicUsize::new(0);
static METRICS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
const METRIC_NAMES: [&str; 4] = [
    "PDC head frames",
    "PDC lag frames",
    "PDC manual",
    "isolated pipeline frames",
];

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Metric {
    PdcHead,
    PdcLag,
    PdcManual,
    IsolatedPipeline,
}

/// Record the first observed value in a Play trace, including zero.
pub fn metric(metric: Metric, value: u64) {
    if active() {
        let _ = METRICS[metric as usize].compare_exchange(
            0,
            value.saturating_add(1),
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
    }
}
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
    at.saturating_duration_since(clock())
        .as_nanos()
        .min(u128::from(u64::MAX - 1)) as u64
        + 1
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
    SIGNAL_FRAME.store(0, Ordering::Relaxed);
    OUTPUT_COUNT.store(0, Ordering::Release);
    for value in &METRICS {
        value.store(0, Ordering::Relaxed);
    }
    let now = Instant::now();
    let input = INPUT
        .with(|input| input.take())
        .filter(|t| now.duration_since(*t).as_secs() < 2)
        .unwrap_or(now);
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

/// Return a recorded timestamp for diagnostics outside the audio callback.
pub fn timestamp(point: Mark) -> Option<Instant> {
    let value = TIMES[point as usize].load(Ordering::Relaxed);
    (value != 0).then(|| clock() + Duration::from_nanos(value - 1))
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// Capture the first output frames for correlation with a device loopback.
/// Called only by the reporting stream's device callback while tracing.
pub fn capture_output(output: &[f32], width: usize) {
    if !active() || width == 0 {
        return;
    }
    let mut count = OUTPUT_COUNT.load(Ordering::Relaxed);
    if count == OUTPUT_FRAMES {
        return;
    }
    for frame in output.chunks_exact(width) {
        if count == 0 && frame[0].abs() <= 0.0005 {
            continue;
        }
        OUTPUT[count].store(frame[0].to_bits(), Ordering::Relaxed);
        count += 1;
        if count == OUTPUT_FRAMES {
            break;
        }
    }
    OUTPUT_COUNT.store(count, Ordering::Release);
}

/// Read outside the callback after the capture has completed.
pub fn captured_output() -> Vec<f32> {
    let count = OUTPUT_COUNT.load(Ordering::Acquire);
    OUTPUT[..count]
        .iter()
        .map(|sample| f32::from_bits(sample.load(Ordering::Relaxed)))
        .collect()
}

/// Position of the first rendered signal, in frames from the new stream's start.
pub fn rendered_signal(frame: u64) {
    if active()
        && SIGNAL_FRAME
            .compare_exchange(
                0,
                frame.saturating_add(1),
                Ordering::Relaxed,
                Ordering::Relaxed,
            )
            .is_ok()
    {
        mark(Mark::RenderedSignal);
    }
}

pub fn mark_at(point: Mark, at: Instant) {
    if ACTIVE.load(Ordering::Acquire) {
        let _ = TIMES[point as usize].compare_exchange(
            0,
            stamp(at),
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
    }
}

/// Inclusive elapsed time. Parallel work can sum to more than wall time.
pub struct Span(Option<(Work, Instant)>);

impl Span {
    pub fn new(work: Work) -> Self {
        let measuring = ACTIVE.load(Ordering::Acquire)
            && TIMES[Mark::FirstSample as usize].load(Ordering::Relaxed) == 0;
        Self(measuring.then(|| (work, Instant::now())))
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some((work, start)) = self.0 {
            DURATIONS[work as usize]
                .fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
        }
    }
}

/// Reports outside the audio thread. Unobserved stages are omitted.
pub fn report() {
    if !ACTIVE.swap(false, Ordering::AcqRel) {
        return;
    }
    let start = TIMES[Mark::Input as usize].load(Ordering::Relaxed);
    let signal_frame = SIGNAL_FRAME.load(Ordering::Relaxed);
    if signal_frame != 0 {
        eprintln!(
            "[play trace] first rendered signal frame: {}",
            signal_frame - 1
        );
    }
    for (name, value) in METRIC_NAMES.iter().zip(&METRICS) {
        let value = value.load(Ordering::Relaxed);
        if value != 0 {
            eprintln!("[play trace] {name}: {}", value - 1);
        }
    }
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
        eprintln!(
            "[play trace] {name}: {:.3} ms",
            time.saturating_sub(start) as f64 / 1_000_000.0
        );
    }
    for (name, time) in WORK.iter().zip(&DURATIONS) {
        let ns = time.load(Ordering::Relaxed);
        if ns != 0 {
            eprintln!(
                "[play trace] {name} work: {:.3} ms",
                ns as f64 / 1_000_000.0
            );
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
