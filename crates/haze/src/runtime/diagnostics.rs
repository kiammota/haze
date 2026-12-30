// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Low-overhead runtime diagnostics: startup stage timings, frame & wake telemetry,
//! subsystem memory breakdown, and on-demand OS resident memory sampling.
//!
//! When neither `OS_FRAMES` nor `HAZE_DIAG` is enabled, diagnostic logging performs zero
//! I/O and zero heap allocations on hot paths.

use std::io::Write;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::gfx::{MemoryBreakdown, MetricsSnapshot};
use super::config::{ENV_FRAMES_LOG, SLOW_TICK_MS};
use super::threads::ThreadStats;

/// Fixed-capacity startup stage profiler (zero heap allocations).
const MAX_STARTUP_STAGES: usize = 16;

#[derive(Debug, Clone)]
pub(crate) struct StartupTimings {
    origin: Instant,
    last_mark: Instant,
    count: usize,
    stages: [(&'static str, Duration); MAX_STARTUP_STAGES],
    first_frame_recorded: bool,
}

impl StartupTimings {
    pub(crate) fn start() -> Self {
        let now = Instant::now();
        Self {
            origin: now,
            last_mark: now,
            count: 0,
            stages: [("", Duration::ZERO); MAX_STARTUP_STAGES],
            first_frame_recorded: false,
        }
    }

    /// Marks the completion of a named startup stage, recording its incremental duration.
    pub(crate) fn mark(&mut self, name: &'static str) {
        let now = Instant::now();
        let delta = now.saturating_duration_since(self.last_mark);
        self.last_mark = now;
        if self.count < MAX_STARTUP_STAGES {
            self.stages[self.count] = (name, delta);
            self.count += 1;
        }
    }

    /// Marks the first presented frame once and returns `true` if this was the first frame.
    pub(crate) fn mark_first_frame(&mut self) -> bool {
        if self.first_frame_recorded {
            return false;
        }
        self.first_frame_recorded = true;
        self.mark("first_frame");
        true
    }

    pub(crate) fn total_elapsed(&self) -> Duration {
        self.origin.elapsed()
    }

    pub(crate) fn stages(&self) -> &[(&'static str, Duration)] {
        &self.stages[..self.count]
    }

    /// Formats a compact single-line summary of startup stages and total time.
    pub(crate) fn format_summary(&self) -> String {
        let mut out = format!(
            "startup total={:.1}ms",
            self.total_elapsed().as_secs_f64() * 1000.0
        );
        for &(name, dur) in self.stages() {
            use std::fmt::Write as _;
            let _ = write!(out, " {name}={:.1}ms", dur.as_secs_f64() * 1000.0);
        }
        out
    }
}

/// Event-loop counters grouped into a copyable struct so 1-second deltas require no
/// duplicated `last_*` fields.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct EventCounters {
    pub steps: u64,
    pub window_events: u64,
    pub device_events: u64,
    pub user_events: u64,
    pub redraw_events: u64,
    pub cursor_events: u64,
    pub mouse_events: u64,
    pub keyboard_events: u64,
    pub device_motion_events: u64,
    pub other_window_events: u64,
    pub resume_time_reached: u64,
    pub wait_cancelled_with_deadline: u64,
    pub wait_cancelled_without_deadline: u64,
    pub poll_causes: u64,
    pub init_causes: u64,
}

impl EventCounters {
    pub(crate) fn delta(&self, prev: &Self) -> Self {
        Self {
            steps: self.steps.saturating_sub(prev.steps),
            window_events: self.window_events.saturating_sub(prev.window_events),
            device_events: self.device_events.saturating_sub(prev.device_events),
            user_events: self.user_events.saturating_sub(prev.user_events),
            redraw_events: self.redraw_events.saturating_sub(prev.redraw_events),
            cursor_events: self.cursor_events.saturating_sub(prev.cursor_events),
            mouse_events: self.mouse_events.saturating_sub(prev.mouse_events),
            keyboard_events: self.keyboard_events.saturating_sub(prev.keyboard_events),
            device_motion_events: self
                .device_motion_events
                .saturating_sub(prev.device_motion_events),
            other_window_events: self
                .other_window_events
                .saturating_sub(prev.other_window_events),
            resume_time_reached: self
                .resume_time_reached
                .saturating_sub(prev.resume_time_reached),
            wait_cancelled_with_deadline: self
                .wait_cancelled_with_deadline
                .saturating_sub(prev.wait_cancelled_with_deadline),
            wait_cancelled_without_deadline: self
                .wait_cancelled_without_deadline
                .saturating_sub(prev.wait_cancelled_without_deadline),
            poll_causes: self.poll_causes.saturating_sub(prev.poll_causes),
            init_causes: self.init_causes.saturating_sub(prev.init_causes),
        }
    }
}

/// Frame and wake timing log enabled by `OS_FRAMES=<file>`.
pub(crate) struct FrameLog {
    out: std::io::BufWriter<std::fs::File>,
    start: Instant,
    /// The first input event since the last frame.
    pub input: Option<Instant>,
    pub counters: EventCounters,
    last_counters: EventCounters,
    last_report: Instant,
}

impl FrameLog {
    pub(crate) fn open() -> Option<Self> {
        let path = std::env::var_os(ENV_FRAMES_LOG)?;
        let file = std::fs::File::create(path).ok()?;
        let start = Instant::now();
        let mut log = Self {
            out: std::io::BufWriter::new(file),
            start,
            input: None,
            counters: EventCounters::default(),
            last_counters: EventCounters::default(),
            last_report: start,
        };
        let unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        log.line(format_args!("start {unix:.3}"));
        Some(log)
    }

    pub(crate) fn line(&mut self, text: std::fmt::Arguments) {
        let _ = writeln!(
            self.out,
            "{:9.1} {text}",
            self.start.elapsed().as_secs_f64() * 1000.0
        );
        // Flushed immediately so diagnostics survive abrupt termination.
        let _ = self.out.flush();
    }

    pub(crate) fn record_startup(
        &mut self,
        timings: &StartupTimings,
        mem: MemoryBreakdown,
        threads: ThreadStats,
    ) {
        let rss_kib = process_rss_bytes().map_or(0, |b| b / 1024);
        self.line(format_args!(
            "{} rss_kib={} tracked_kib={} gpu_kib={} threads_active={} threads_spawned={}",
            timings.format_summary(),
            rss_kib,
            mem.total_cpu_bytes() / 1024,
            mem.gpu_texture_bytes / 1024,
            threads.active,
            threads.spawned
        ));
    }

    pub(crate) fn record_frame(
        &mut self,
        snap: MetricsSnapshot,
        (cw, ch): (u32, u32),
        damage_is_none: bool,
        damage_is_full: bool,
        blit_count: usize,
        painted: Instant,
    ) {
        let wait = self
            .input
            .take()
            .map_or(-1.0, |i| painted.duration_since(i).as_secs_f64() * 1000.0);
        if damage_is_none {
            self.line(format_args!(
                "frame none total {:.2} paint {:.2} present {:.2} gpu {:?} input {wait:.1} hz {:.1} fps {:.1} miss {} count {} surface {}",
                snap.frame_ms, snap.paint_ms, snap.present_ms, snap.gpu_ms, snap.refresh_hz, snap.fps,
                snap.missed_frames, snap.rendered_frames, snap.surface_bytes
            ));
        } else if damage_is_full {
            let full_pixels = u64::from(cw) * u64::from(ch);
            self.line(format_args!(
                "frame full {full_pixels} total {:.2} paint {:.2} present {:.2} gpu {:?} input {wait:.1} hz {:.1} fps {:.1} miss {} count {} surface {}",
                snap.frame_ms, snap.paint_ms, snap.present_ms, snap.gpu_ms, snap.refresh_hz, snap.fps,
                snap.missed_frames, snap.rendered_frames, snap.surface_bytes
            ));
        } else if blit_count > 0 {
            self.line(format_args!(
                "frame rects{} {} blit{blit_count} total {:.2} paint {:.2} present {:.2} gpu {:?} input {wait:.1} hz {:.1} fps {:.1} miss {} count {} surface {}",
                snap.damage_rects, snap.damage_pixels, snap.frame_ms, snap.paint_ms, snap.present_ms, snap.gpu_ms,
                snap.refresh_hz, snap.fps, snap.missed_frames, snap.rendered_frames, snap.surface_bytes
            ));
        } else {
            self.line(format_args!(
                "frame rects{} {} total {:.2} paint {:.2} present {:.2} gpu {:?} input {wait:.1} hz {:.1} fps {:.1} miss {} count {} surface {}",
                snap.damage_rects, snap.damage_pixels, snap.frame_ms, snap.paint_ms, snap.present_ms, snap.gpu_ms,
                snap.refresh_hz, snap.fps, snap.missed_frames, snap.rendered_frames, snap.surface_bytes
            ));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_step(
        &mut self,
        now: Instant,
        held: bool,
        needs_schedule: bool,
        animating: bool,
        has_damage: bool,
        monitor_dirty: bool,
        pending_scheduler: bool,
        idle_diag: (bool, bool, bool, bool, bool, bool),
        mem: MemoryBreakdown,
        threads: ThreadStats,
        pending_paste_len: usize,
    ) {
        self.counters.steps += 1;
        let elapsed = now.saturating_duration_since(self.last_report);
        if elapsed >= Duration::from_secs(1) {
            let (
                transport_playing,
                master_signal,
                meter_or_monitor,
                loading,
                external_pending,
                ui_pending_or_damage,
            ) = idle_diag;
            let d = self.counters.delta(&self.last_counters);
            let associated = d
                .window_events
                .saturating_add(d.device_events)
                .saturating_add(d.user_events);
            let unattributed = d.steps.saturating_sub(associated);
            let rss_kib = process_rss_bytes().map_or(0, |b| b / 1024);
            self.line(format_args!(
                "steps {} over {:.3} s schedule={} animating={} damage={} monitor={} pending_scheduler={} transport={} signal={} meters={} loading={} external={} ui_pending={} sources(window={} device={} user={} unattributed={} types(redraw={} cursor={} mouse={} keyboard={} device_motion={} other_window={}) causes(resume={} wait_deadline={} wait_no_deadline={} poll={} init={})) mem(rss_kib={} cpu_kib={} gpu_kib={} peak_kib={} trims={}) threads(active={} spawned={}) paste_q={}",
                d.steps,
                elapsed.as_secs_f64(),
                needs_schedule,
                animating,
                has_damage,
                monitor_dirty,
                pending_scheduler,
                transport_playing,
                master_signal,
                meter_or_monitor,
                loading,
                external_pending,
                ui_pending_or_damage,
                d.window_events,
                d.device_events,
                d.user_events,
                unattributed,
                d.redraw_events,
                d.cursor_events,
                d.mouse_events,
                d.keyboard_events,
                d.device_motion_events,
                d.other_window_events,
                d.resume_time_reached,
                d.wait_cancelled_with_deadline,
                d.wait_cancelled_without_deadline,
                d.poll_causes,
                d.init_causes,
                rss_kib,
                mem.total_cpu_bytes() / 1024,
                mem.gpu_texture_bytes / 1024,
                mem.peak_tracked_bytes / 1024,
                mem.trim_count,
                threads.active,
                threads.spawned,
                pending_paste_len
            ));
            self.last_counters = self.counters;
            self.last_report = now;
        }
        let took = now.elapsed().as_secs_f64() * 1000.0;
        if took > SLOW_TICK_MS {
            self.line(format_args!("tick {took:.2}"));
        }
        if held {
            self.line(format_args!("held"));
        }
    }
}

/// On-demand OS process resident memory (RSS / Working Set) in bytes.
///
/// - Linux: reads `/proc/self/statm` (current RSS in pages × page size).
/// - Windows: queries `K32GetProcessMemoryInfo` (`WorkingSetSize`).
/// - macOS: queries `getrusage(RUSAGE_SELF)` (`ru_maxrss`, peak RSS in bytes).
///
/// Never called on hot paths; invoked only on 1-second diagnostic intervals or startup/shutdown
/// when diagnostics are explicitly enabled.
pub(crate) fn process_rss_bytes() -> Option<usize> {
    #[cfg(target_os = "linux")]
    {
        let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
        let rss_pages: usize = statm.split_whitespace().nth(1)?.parse().ok()?;
        // SAFETY: `sysconf(_SC_PAGESIZE)` is thread-safe and has no preconditions.
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if page_size <= 0 {
            return None;
        }
        rss_pages.checked_mul(page_size as usize)
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: `GetCurrentProcess` returns a valid pseudo-handle; `pmc` is properly sized.
        unsafe {
            let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != 0 {
                Some(pmc.WorkingSetSize)
            } else {
                None
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        // SAFETY: `getrusage` fills the zeroed `rusage` struct for the current process.
        unsafe {
            let mut usage: libc::rusage = std::mem::zeroed();
            if libc::getrusage(libc::RUSAGE_SELF, &mut usage) == 0 && usage.ru_maxrss > 0 {
                // On macOS/Darwin, `ru_maxrss` is reported in bytes.
                Some(usage.ru_maxrss as usize)
            } else {
                None
            }
        }
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_timings_records_stages_and_first_frame_once() {
        let mut t = StartupTimings::start();
        t.mark("app_init");
        t.mark("window");
        assert!(t.mark_first_frame());
        assert!(!t.mark_first_frame(), "second call must be ignored");
        assert_eq!(t.stages().len(), 3);
        assert_eq!(t.stages()[0].0, "app_init");
        assert_eq!(t.stages()[2].0, "first_frame");
        let summary = t.format_summary();
        assert!(summary.contains("app_init="));
        assert!(summary.contains("first_frame="));
    }

    #[test]
    fn event_counters_delta_computes_differences_safely() {
        let prev = EventCounters {
            steps: 10,
            window_events: 4,
            ..EventCounters::default()
        };
        let curr = EventCounters {
            steps: 25,
            window_events: 11,
            user_events: 3,
            ..EventCounters::default()
        };
        let d = curr.delta(&prev);
        assert_eq!(d.steps, 15);
        assert_eq!(d.window_events, 7);
        assert_eq!(d.user_events, 3);
    }

    #[test]
    fn process_rss_returns_nonzero_on_supported_platforms() {
        #[cfg(any(target_os = "linux", windows, target_os = "macos"))]
        assert!(process_rss_bytes().is_some_and(|b| b > 0));
    }
}
