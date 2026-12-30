// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Process supervision, restart-loop protection, and cross-platform orphan cleanup.

use std::collections::VecDeque;
use std::path::Path;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use super::shm::SharedMemory;

/// Configurable supervision deadlines and restart protection policy.
#[derive(Debug, Clone)]
pub struct IsolationConfig {
    pub startup_timeout: Duration,
    pub control_timeout: Duration,
    pub audio_timeout: Duration,
    pub heartbeat_timeout: Duration,
    pub scan_timeout: Duration,
    pub max_restarts_in_window: usize,
    pub restart_window: Duration,
}

impl Default for IsolationConfig {
    fn default() -> Self {
        Self {
            startup_timeout: Duration::from_secs(60),
            control_timeout: Duration::from_secs(30),
            audio_timeout: Duration::from_secs(5),
            heartbeat_timeout: Duration::from_secs(5),
            scan_timeout: Duration::from_secs(15),
            max_restarts_in_window: 3,
            restart_window: Duration::from_secs(30),
        }
    }
}

/// Sliding-window circuit breaker that prevents infinite crash/restart loops.
#[derive(Debug)]
pub struct RestartTracker {
    history: VecDeque<Instant>,
    max_restarts: usize,
    window: Duration,
    total_restarts: u32,
}

impl RestartTracker {
    pub fn new(max_restarts: usize, window: Duration) -> Self {
        Self {
            history: VecDeque::new(),
            max_restarts: max_restarts.max(1),
            window,
            total_restarts: 0,
        }
    }

    fn prune(&mut self, now: Instant) {
        while let Some(&front) = self.history.front() {
            if now.saturating_duration_since(front) >= self.window {
                self.history.pop_front();
            } else {
                break;
            }
        }
    }

    /// Returns `Ok(())` if a restart is allowed and records it, or `Err(retry_after_secs)` if blocked.
    pub fn try_record_restart(&mut self) -> Result<(), u64> {
        let now = Instant::now();
        self.prune(now);
        if self.history.len() >= self.max_restarts {
            let oldest = self.history.front().copied().unwrap_or(now);
            let remaining = self
                .window
                .saturating_sub(now.saturating_duration_since(oldest));
            return Err(remaining.as_secs().max(1));
        }
        self.history.push_back(now);
        self.total_restarts = self.total_restarts.saturating_add(1);
        Ok(())
    }

    /// Returns `Some(retry_after_secs)` if restarts are currently blocked.
    pub fn blocked_for_secs(&mut self) -> Option<u64> {
        let now = Instant::now();
        self.prune(now);
        if self.history.len() >= self.max_restarts {
            let oldest = self.history.front().copied().unwrap_or(now);
            let remaining = self
                .window
                .saturating_sub(now.saturating_duration_since(oldest));
            Some(remaining.as_secs().max(1))
        } else {
            None
        }
    }

    pub fn total_restarts(&self) -> u32 {
        self.total_restarts
    }
}

/// RAII guard guaranteeing a child worker process is killed and reaped on drop.
pub struct ChildGuard(pub Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Ensures the worker terminates cleanly if its parent Haze process dies unexpectedly.
pub struct ParentWatch {
    stopped: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl ParentWatch {
    pub fn spawn(parent_id: u32, audio: Arc<SharedMemory>) -> Result<ParentWatch, String> {
        #[cfg(target_os = "linux")]
        unsafe {
            // Ask the kernel to send SIGTERM if our parent dies.
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
        }
        let stopped = Arc::new(AtomicBool::new(false));
        let monitor_stopped = stopped.clone();
        let thread = std::thread::Builder::new()
            .name("haze-plugin-parent-watch".into())
            .spawn(move || {
                loop {
                    if monitor_stopped.load(Ordering::Acquire) {
                        return;
                    }
                    if !parent_is_running(parent_id) {
                        audio.header().shutdown.store(1, Ordering::Release);
                        let deadline = Instant::now() + Duration::from_secs(2);
                        while !monitor_stopped.load(Ordering::Acquire) {
                            let remaining = deadline.saturating_duration_since(Instant::now());
                            if remaining.is_zero() {
                                let _ = remove_shared_audio_file(&audio.path);
                                std::process::exit(0);
                            }
                            std::thread::park_timeout(remaining);
                        }
                        return;
                    }
                    std::thread::park_timeout(Duration::from_millis(250));
                }
            })
            .map_err(|error| format!("cannot start plugin parent monitor: {error}"))?;
        Ok(ParentWatch {
            stopped,
            thread: Some(thread),
        })
    }
}

impl Drop for ParentWatch {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

#[cfg(windows)]
fn parent_is_running(parent_id: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32First, Process32Next, PROCESSENTRY32, TH32CS_SNAPPROCESS,
    };

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return false;
    }
    let mut entry = PROCESSENTRY32 {
        dwSize: std::mem::size_of::<PROCESSENTRY32>() as u32,
        ..Default::default()
    };
    let mut running = false;
    if unsafe { Process32First(snapshot, &mut entry) } != 0 {
        loop {
            if entry.th32ProcessID == parent_id {
                running = true;
                break;
            }
            if unsafe { Process32Next(snapshot, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe { CloseHandle(snapshot) };
    running
}

#[cfg(unix)]
fn parent_is_running(parent_id: u32) -> bool {
    if parent_id <= 1 {
        return false;
    }
    let ppid = unsafe { libc::getppid() };
    if ppid != parent_id as libc::pid_t {
        return false;
    }
    unsafe { libc::kill(parent_id as libc::pid_t, 0) == 0 }
}

fn remove_shared_audio_file(path: &Path) -> Result<(), std::io::Error> {
    std::fs::remove_file(path)
}

/// Current process resident set size in KiB for memory telemetry (best-effort, 0 if unavailable).
pub fn current_rss_kb() -> u64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(statm) = std::fs::read_to_string("/proc/self/statm")
            && let Some(pages_str) = statm.split_whitespace().nth(1)
            && let Ok(pages) = pages_str.parse::<u64>()
        {
            let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
            return pages.saturating_mul(page_size) / 1024;
        }
    }
    0
}

/// Monotonic milliseconds since process epoch, used for lock-free audio/control deadlines.
pub fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// System-wide monotonic microseconds shared across host and worker processes on the same machine.
pub fn monotonic_us() -> u64 {
    #[cfg(unix)]
    {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) } == 0 {
            return (ts.tv_sec as u64)
                .saturating_mul(1_000_000)
                .saturating_add((ts.tv_nsec as u64) / 1_000);
        }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Performance::{
            QueryPerformanceCounter, QueryPerformanceFrequency,
        };
        let mut freq: i64 = 0;
        let mut now: i64 = 0;
        if unsafe {
            QueryPerformanceFrequency(&mut freq) != 0 && QueryPerformanceCounter(&mut now) != 0
        } && freq > 0
        {
            return ((now as u128).saturating_mul(1_000_000) / (freq as u128)) as u64;
        }
    }
    now_ms().saturating_mul(1_000)
}

static AUDIO_THREAD_PROMOTER: RwLock<Option<fn()>> = RwLock::new(None);
#[cfg(target_os = "linux")]
type BridgeThreadPromoter = fn(u32, u32) -> Result<(), String>;
#[cfg(target_os = "linux")]
static BRIDGE_THREAD_PROMOTER: RwLock<Option<BridgeThreadPromoter>> = RwLock::new(None);

/// Registers the control-thread RTKit hook for yabridge's Wine audio threads.
#[cfg(target_os = "linux")]
pub fn set_bridge_thread_promoter(promoter: fn(u32, u32) -> Result<(), String>) {
    if let Ok(mut slot) = BRIDGE_THREAD_PROMOTER.write() {
        *slot = Some(promoter);
    }
}

/// Finds audio threads in yabridge hosts directly owned by this worker.
/// Grouped hosts owned by another process are deliberately left alone.
#[cfg(target_os = "linux")]
fn bridge_audio_threads() -> Vec<(u32, u32)> {
    let mut result = Vec::new();
    let Ok(tasks) = std::fs::read_dir("/proc/self/task") else {
        return result;
    };
    for task in tasks.flatten() {
        let Ok(children) = std::fs::read_to_string(task.path().join("children")) else {
            continue;
        };
        for pid in children
            .split_whitespace()
            .filter_map(|s| s.parse::<u32>().ok())
        {
            let process = std::path::PathBuf::from(format!("/proc/{pid}"));
            let Ok(command) = std::fs::read(process.join("cmdline")) else {
                continue;
            };
            let executable = command.split(|&c| c == 0).next().unwrap_or_default();
            let Ok(executable) = std::str::from_utf8(executable) else {
                continue;
            };
            let name = std::path::Path::new(executable);
            if !name
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("yabridge-host.exe"))
            {
                continue;
            }
            let Ok(threads) = std::fs::read_dir(process.join("task")) else {
                continue;
            };
            for thread in threads.flatten() {
                let Some(tid) = thread
                    .file_name()
                    .to_str()
                    .and_then(|s| s.parse::<u32>().ok())
                else {
                    continue;
                };
                let Ok(name) = std::fs::read_to_string(thread.path().join("comm")) else {
                    continue;
                };
                if name
                    .trim()
                    .strip_prefix("audio-")
                    .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
                {
                    result.push((pid, tid));
                }
            }
        }
    }
    result.sort_unstable();
    result.dedup();
    result
}

/// Attempts promotion on the worker's control thread, with bounded attempts.
#[cfg(target_os = "linux")]
pub fn promote_bridge_threads(attempts: &mut std::collections::HashMap<(u32, u32), u8>) {
    let Some(promoter) = BRIDGE_THREAD_PROMOTER.read().ok().and_then(|p| *p) else {
        return;
    };
    for (pid, tid) in bridge_audio_threads() {
        let attempt = attempts.entry((pid, tid)).or_default();
        if *attempt >= 3 {
            continue;
        }
        *attempt += 1;
        match promoter(pid, tid) {
            Ok(()) => {
                *attempt = 3;
                hazelog::event!(
                    hazelog::Level::Info,
                    "plugin.realtime",
                    None,
                    None,
                    "yabridge audio thread {tid} promoted"
                );
            }
            Err(error) => {
                hazelog::event!(
                    hazelog::Level::Warn,
                    "plugin.realtime",
                    None,
                    None,
                    "yabridge audio thread {tid}: {error}"
                );
            }
        }
    }
}

/// Registers a platform-specific real-time thread promoter (e.g., Haze's rtkit promoter on Linux)
/// so isolated plugin audio threads run at the same real-time priority as Haze's feeder thread.
pub fn set_audio_thread_promoter(promoter: fn()) {
    if let Ok(mut slot) = AUDIO_THREAD_PROMOTER.write() {
        *slot = Some(promoter);
    }
}

/// Best-effort scheduling priority elevation for the isolated worker's audio thread.
/// Never fails hard when running unprivileged (e.g., Linux without CAP_SYS_NICE).
pub fn promote_audio_thread() {
    if let Ok(slot) = AUDIO_THREAD_PROMOTER.read()
        && let Some(promoter) = *slot
    {
        promoter();
    }
    #[cfg(target_os = "linux")]
    unsafe {
        let policy = libc::sched_getscheduler(0);
        let already_rt = policy >= 0
            && matches!(
                policy & !libc::SCHED_RESET_ON_FORK,
                libc::SCHED_FIFO | libc::SCHED_RR
            );
        if !already_rt {
            // Try direct SCHED_FIFO (when RLIMIT_RTPRIO permits), then nice -10 as fallback.
            let param = libc::sched_param { sched_priority: 20 };
            if libc::sched_setscheduler(0, libc::SCHED_FIFO | libc::SCHED_RESET_ON_FORK, &param)
                != 0
            {
                let _ = libc::setpriority(libc::PRIO_PROCESS, 0, -10);
            }
        }
    }
    #[cfg(target_os = "macos")]
    unsafe {
        const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(
                qos_class: u32,
                relative_priority: libc::c_int,
            ) -> libc::c_int;
        }
        let _ = pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        };
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
}
