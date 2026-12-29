// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Unified, format-neutral out-of-process hosting and fault isolation for external audio plugins.
//!
//! ## Architecture
//! All external plugin formats (CLAP, VST2, VST3) share this single isolation engine:
//! - **Real-time audio path** ([`shm`]): bounded, lock-free shared-memory ring of fixed-size
//!   slots transferring stereo/sidechain/multi-out audio, transport, and sample-accurate MIDI /
//!   automation / note events without heap allocations or waiting for the worker in live mode.
//! - **Control path** ([`protocol`], [`param_bridge`]): framed binary stdin/stdout channel for
//!   activation, state snapshots, asynchronous parameter edits, context menus, SysEx, note
//!   capture, and native editor lifecycle.
//! - **Supervision & recovery** ([`supervisor`], [`fallback`]): detects crashes, unexpected exits,
//!   deadlocks, and audio/control timeouts; applies click-free fallback transitions (smooth
//!   crossfade to bypass for effects, fade to silence for instruments); preserves the last valid
//!   state; supports individual instance recovery without restarting Haze, protected against
//!   infinite restart loops.
//! - **Isolated discovery** ([`scanner`]): runs plugin scanning inside a disposable,
//!   timeout-bounded worker process so corrupt binaries cannot crash Haze during scanning.
//! - **Format adapters** ([`FormatAdapter`]): thin per-format shims supply only library scanning,
//!   instantiation, and optional format-specific editor proxies.
//!
//! ## Fault Isolation vs. Security Sandboxing
//! This subsystem provides **process-level fault isolation** (memory corruption, crashes,
//! deadlocks, and hangs are contained to a single worker process, and shared-memory files are
//! created with private `0o600` permissions on Unix). It is **not** a privilege, filesystem, or
//! network security sandbox (no seccomp/AppContainer/Seatbelt confinement), because third-party
//! audio plugins routinely access sample libraries, preset folders, license services, and GPU
//! drivers. Do not treat process isolation as a security boundary against malicious code.

pub mod editor;
pub mod fallback;
pub mod param_bridge;
pub mod protocol;
pub mod scanner;
pub mod shm;
pub mod supervisor;
mod diagnostics;

use std::collections::HashMap;
use std::ffi::c_void;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use engine::{parallel::AudioScope, ChannelLevels, HostedEffect, Instrument, NoteLevels, TransportInfo};

use crate::{
    Attention, Descriptor, Format, Library as HostLibrary, Menu, Meter, NoteOut, ParamEvent, ParamInfo,
    Plugin as HostPlugin, PluginHealth, SharedPlugin,
};

pub use editor::{cross_process_editor_supported, EditorUpdate, GenericWorkerEditor, WorkerEditor};
pub use fallback::FallbackSmoother;
pub use scanner::{scan_library, SCAN_ARG};
pub use supervisor::{set_audio_thread_promoter, IsolationConfig, RestartTracker};
#[cfg(target_os = "linux")]
pub use supervisor::set_bridge_thread_promoter;

use param_bridge::{ParamBridge, ParamResult};
use protocol::*;
use shm::{
    apply_event, event_kind, make_event, make_note_event, SharedMemory, WireEvent, WireTransport,
    DEFAULT_NOMINAL_BLOCK, DONE, EMPTY, MAX_EVENTS, MAX_FRAMES, OUTPUT_CHANNELS, PROCESSING, READY, SLOT_COUNT,
    WRITING,
};
use supervisor::{current_rss_kb, monotonic_us, now_ms, promote_audio_thread, ChildGuard, ParentWatch};

/// Worker CLI flag for unified isolated plugin hosting.
pub const WORKER_ARG: &str = "--haze-plugin-worker";
/// Legacy CLAP-only worker CLI flag, kept as a backwards-compatible alias.
pub const LEGACY_CLAP_WORKER_ARG: &str = "--haze-clap-worker";

/// Default stopped status code reported when an isolated plugin worker stops.
pub const STOPPED_CODE: u32 = 0x4843_0001;

const STATUS_STARTING: u8 = 0;
const STATUS_RUNNING: u8 = 1;
const STATUS_CRASHED: u8 = 2;
const STATUS_UNRESPONSIVE: u8 = 3;

static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);
static IN_WORKER_PROCESS: AtomicBool = AtomicBool::new(false);
static WORKER_EXE_OVERRIDE: RwLock<Option<PathBuf>> = RwLock::new(None);

/// A freshly instantiated plugin inside a worker process, paired with its optional editor controller.
pub struct WorkerInstance {
    pub plugin: SharedPlugin,
    pub editor: Option<Box<dyn WorkerEditor>>,
}

/// Format-specific adapter plugged into [`WorkerRegistry`] (one per external format: CLAP, VST2, VST3).
pub trait FormatAdapter: Send + Sync {
    fn format(&self) -> Format;
    fn scan(&self, path: &Path) -> Result<Vec<Descriptor>, String>;
    fn instantiate(&self, path: &Path, id: &str) -> Result<WorkerInstance, String>;
}

/// Registry of format adapters used by the worker executable entrypoint.
#[derive(Default)]
pub struct WorkerRegistry {
    adapters: HashMap<Format, Arc<dyn FormatAdapter>>,
}

impl WorkerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, adapter: Arc<dyn FormatAdapter>) -> &mut Self {
        self.adapters.insert(adapter.format(), adapter);
        self
    }

    pub fn get(&self, format: Format) -> Option<&Arc<dyn FormatAdapter>> {
        self.adapters.get(&format)
    }
}

/// Returns `true` if this process was launched as an isolated plugin worker or scanner.
pub fn is_worker() -> bool {
    matches!(
        std::env::args_os().nth(1).and_then(|a| a.into_string().ok()).as_deref(),
        Some(WORKER_ARG | SCAN_ARG | LEGACY_CLAP_WORKER_ARG | diagnostics::ARG)
    )
}

/// Returns `true` when executing inside a worker process (prevents nested isolation).
pub fn in_worker() -> bool {
    IN_WORKER_PROCESS.load(Ordering::Acquire) || is_worker()
}

/// Whether external plugin isolation is enabled by default (set `HAZE_PLUGIN_ISOLATION=0` to disable).
pub fn isolation_enabled() -> bool {
    !matches!(std::env::var("HAZE_PLUGIN_ISOLATION"),
        Ok(v) if v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off"))
}

/// Whether a format crate's `load()` should isolate an external plugin by default.
pub fn should_isolate_external() -> bool {
    isolation_enabled() && !in_worker()
}

/// Overrides the worker executable path (useful for integration tests or dedicated helper binaries).
pub fn set_worker_executable_override(path: Option<PathBuf>) {
    if let Ok(mut guard) = WORKER_EXE_OVERRIDE.write() {
        *guard = path;
    }
}

pub(crate) fn worker_executable() -> Result<PathBuf, String> {
    if let Ok(guard) = WORKER_EXE_OVERRIDE.read()
        && let Some(path) = guard.as_ref()
    {
        return Ok(path.clone());
    }
    let current = std::env::current_exe().map_err(|e| format!("cannot locate Haze plugin worker executable: {e}"))?;
    let env_worker = std::env::var_os("HAZE_PLUGIN_WORKER").filter(|v| !v.is_empty()).map(PathBuf::from);
    let cargo_bin = std::env::var_os("CARGO_BIN_EXE_haze").filter(|v| !v.is_empty()).map(PathBuf::from);
    let target_dir = std::env::var_os("CARGO_TARGET_DIR").filter(|v| !v.is_empty()).map(PathBuf::from);
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).map(Path::to_path_buf);
    resolve_worker_executable(
        env_worker.as_deref(),
        &current,
        cargo_bin.as_deref(),
        target_dir.as_deref(),
        workspace_root.as_deref(),
    )
}

#[cfg(windows)]
const WORKER_BIN_NAME: &str = "haze.exe";
#[cfg(not(windows))]
const WORKER_BIN_NAME: &str = "haze";

fn has_cargo_hash_suffix(stem: &str) -> bool {
    let Some((_, suffix)) = stem.rsplit_once('-') else { return false };
    suffix.len() == 16 && suffix.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_test_runner_executable(path: &Path) -> bool {
    let in_deps = path.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "deps");
    let in_build_out = path.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "out")
        && path.ancestors().any(|a| a.file_name().is_some_and(|n| n == "build"));
    let hashed_test = path.file_stem().and_then(|s| s.to_str()).is_some_and(has_cargo_hash_suffix);
    in_deps || in_build_out || hashed_test
}

fn resolve_worker_executable(
    env_worker: Option<&Path>,
    current_exe: &Path,
    cargo_bin_exe: Option<&Path>,
    cargo_target_dir: Option<&Path>,
    workspace_root: Option<&Path>,
) -> Result<PathBuf, String> {
    if let Some(path) = env_worker {
        if path.is_file() {
            return Ok(path.to_path_buf());
        }
        return Err(format!("HAZE_PLUGIN_WORKER does not point to an executable file: {}", path.display()));
    }
    if !is_test_runner_executable(current_exe) {
        return Ok(current_exe.to_path_buf());
    }

    if let Some(path) = cargo_bin_exe
        && path.is_file()
    {
        return Ok(path.to_path_buf());
    }

    let mut candidates = Vec::new();
    for ancestor in current_exe.ancestors().skip(1) {
        candidates.push(ancestor.join(WORKER_BIN_NAME));
        candidates.push(ancestor.join("debug").join(WORKER_BIN_NAME));
        candidates.push(ancestor.join("release").join(WORKER_BIN_NAME));
        if ancestor.file_name().is_some_and(|n| n == "target" || n == "target-dev") {
            break;
        }
    }

    if let Some(target_dir) = cargo_target_dir {
        let base = if target_dir.is_absolute() {
            target_dir.to_path_buf()
        } else if let Some(root) = workspace_root {
            root.join(target_dir)
        } else {
            target_dir.to_path_buf()
        };
        candidates.push(base.join("debug").join(WORKER_BIN_NAME));
        candidates.push(base.join("release").join(WORKER_BIN_NAME));
    }

    if let Some(root) = workspace_root {
        for dir in ["target", "target-dev"] {
            candidates.push(root.join(dir).join("debug").join(WORKER_BIN_NAME));
            candidates.push(root.join(dir).join("release").join(WORKER_BIN_NAME));
        }
    }

    if let Some(found) = candidates.into_iter().find(|p| p.is_file()) {
        return Ok(found);
    }

    Err(format!(
        "cannot locate Haze plugin worker executable ('{WORKER_BIN_NAME}') from test runner {}; build 'haze' or set HAZE_PLUGIN_WORKER",
        current_exe.display()
    ))
}

/// Dedicated IPC output channel for isolated worker processes.
///
/// Keeps a private, non-inheritable copy of the control pipe and redirects
/// standard output to standard error before loading plugins.
enum WorkerIpcOut {
    #[cfg(any(unix, windows))]
    File(std::fs::File),
}

impl WorkerIpcOut {
    fn acquire() -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            use std::os::fd::FromRawFd;
            // SAFETY: the duplicate is owned by the returned File on success.
            unsafe {
                let saved = libc::dup(libc::STDOUT_FILENO);
                if saved < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                let saved = std::fs::File::from_raw_fd(saved);
                use std::os::fd::AsRawFd;
                if libc::fcntl(saved.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) < 0
                    || libc::dup2(libc::STDERR_FILENO, libc::STDOUT_FILENO) < 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                // Plugin-launched children must not keep the command pipe alive.
                let _ = libc::fcntl(libc::STDIN_FILENO, libc::F_SETFD, libc::FD_CLOEXEC);
                return Ok(Self::File(saved));
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::FromRawHandle;
            use windows_sys::Win32::Foundation::{
                DuplicateHandle, SetHandleInformation, DUPLICATE_SAME_ACCESS, HANDLE_FLAG_INHERIT,
            };
            use windows_sys::Win32::System::Console::{
                GetStdHandle, SetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
            };
            use windows_sys::Win32::System::Threading::GetCurrentProcess;
            // SAFETY: the non-inheritable duplicate becomes the File's sole owner.
            unsafe {
                let process = GetCurrentProcess();
                let stdout = GetStdHandle(STD_OUTPUT_HANDLE);
                let mut saved = std::ptr::null_mut();
                if DuplicateHandle(process, stdout, process, &mut saved, 0, 0, DUPLICATE_SAME_ACCESS) == 0 {
                    return Err(std::io::Error::last_os_error());
                }
                let saved = std::fs::File::from_raw_handle(saved);
                let stderr = GetStdHandle(STD_ERROR_HANDLE);
                if SetStdHandle(STD_OUTPUT_HANDLE, stderr) == 0 {
                    return Err(std::io::Error::last_os_error());
                }
                let _ = SetHandleInformation(stdout, HANDLE_FLAG_INHERIT, 0);
                let _ = SetHandleInformation(GetStdHandle(STD_INPUT_HANDLE), HANDLE_FLAG_INHERIT, 0);
                return Ok(Self::File(saved));
            }
        }
        #[cfg(not(any(unix, windows)))]
        compile_error!("Plugin workers require Unix or Windows");
    }
}

impl Write for WorkerIpcOut {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            #[cfg(any(unix, windows))]
            Self::File(f) => f.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            #[cfg(any(unix, windows))]
            Self::File(f) => f.flush(),
        }
    }
}

/// Runs the worker or scanner entrypoint using the registered format adapters.
///
/// Call this at the top of Haze's `main()` (and headless render/play binaries) when [`is_worker`]
/// returns `true`.
pub fn worker_main(registry: &WorkerRegistry) -> i32 {
    IN_WORKER_PROCESS.store(true, Ordering::Release);
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(diagnostics::ARG)) {
        return diagnostics::run();
    }
    let mut ipc_out = match WorkerIpcOut::acquire() {
        Ok(out) => out,
        Err(error) => {
            eprintln!("Cannot protect plugin worker control channel: {error}");
            return 2;
        }
    };
    let mode = std::env::args_os().nth(1).and_then(|a| a.into_string().ok());
    let result = match mode.as_deref() {
        Some(SCAN_ARG) => run_scan_worker(registry, &mut ipc_out),
        Some(WORKER_ARG) => run_plugin_worker(registry, false, &mut ipc_out),
        Some(LEGACY_CLAP_WORKER_ARG) => run_plugin_worker(registry, true, &mut ipc_out),
        _ => Err("unknown plugin worker mode".into()),
    };
    match result {
        Ok(()) => 0,
        Err(error) => {
            hazelog::error!("plugin worker failed: {error}");
            let _ = write_frame(&mut ipc_out, MSG_ERROR, error.as_bytes());
            2
        }
    }
}

/// Computes the sustainable live pipeline delay (in frames) for `block_frames` at `sample_rate`.
///
/// Never imposes an arbitrary 512-frame floor: small buffers get proportionally low latency while
/// respecting OS scheduling jitter across Linux, Windows, and macOS.
/// Scheduling threshold used to choose the initial pipeline depth.
const ONE_BLOCK_MIN_PERIOD_US: u64 = 4_500;
const MAX_PIPELINE_DELAY: usize = MAX_FRAMES * (SLOT_COUNT / 2);

/// Estimates a base pipeline depth in frames. Short callback periods receive two
/// blocks of headroom. Actual scheduling and plugin execution can still miss deadlines.
pub fn compute_pipeline_delay(block_frames: usize, sample_rate: u32) -> u32 {
    let block = (block_frames.clamp(16, MAX_FRAMES) as u32).next_power_of_two().min(MAX_FRAMES as u32);
    let rate = sample_rate.max(8_000) as u64;
    let block_period_us = (u64::from(block) * 1_000_000) / rate;
    let blocks = if block_period_us >= ONE_BLOCK_MIN_PERIOD_US { 1 } else { 2 };
    block.saturating_mul(blocks)
}

/// Live out-of-process pipeline delay for Haze's tick-driven engine.
///
/// Haze splits each hardware audio callback (typically 512–1024 frames) into multiple
/// back-to-back PPQ ticks (~180–250 frames each) executed microseconds apart. A single-tick
/// delay causes the second tick in the same hardware callback to demand the first tick's output
/// before the worker process has finished processing it, causing underruns. Buffering
/// gives the worker time to finish a preceding hardware callback. Haze's PDC
/// compensates the reported delay.
fn live_pipeline_delay(block_frames: usize, sample_rate: u32) -> u32 {
    let base = compute_pipeline_delay(block_frames, sample_rate);
    // A direct callback cannot wait for the worker; retain its scheduling headroom.
    let min_ms_frames = ((u64::from(sample_rate.max(8_000)) * 32) / 1_000) as u32;
    let two_blocks = block_frames.saturating_mul(2).min(u32::MAX as usize) as u32;
    let max_safe = MAX_PIPELINE_DELAY as u32;
    base.max(two_blocks).max(min_ms_frames).min(max_safe)
}

/// Completed worker blocks must be released promptly even when the live delay
/// spans more blocks than the shared slot count. Tags distinguish wrapped frames.
struct OutputHistory {
    samples: Vec<[f32; OUTPUT_CHANNELS]>,
    frames: Vec<u64>,
}

impl OutputHistory {
    fn new() -> Self {
        let capacity = MAX_PIPELINE_DELAY + MAX_FRAMES;
        Self { samples: vec![[0.0; OUTPUT_CHANNELS]; capacity], frames: vec![u64::MAX; capacity] }
    }

    fn clear(&mut self) {
        self.frames.fill(u64::MAX);
    }

    fn index(&self, frame: u64) -> usize {
        (frame % self.frames.len() as u64) as usize
    }

    fn store(&mut self, frame: u64, data: &shm::SlotData, source: usize) {
        let index = self.index(frame);
        let buses = (data.extra_outputs as usize).min((OUTPUT_CHANNELS - 2) / 2);
        let channels = 2 + 2 * buses;
        self.samples[index].fill(0.0);
        for channel in 0..channels {
            self.samples[index][channel] = data.output[channel][source];
        }
        self.frames[index] = frame;
    }

    fn read(
        &self,
        target: u64,
        left: &mut [f32],
        right: &mut [f32],
        extra: &mut [f32],
        (stride, offset): (usize, usize),
        buses: usize,
    ) -> bool {
        let count = left.len().min(right.len());
        if (0..count).any(|i| self.frames[self.index(target + i as u64)] != target + i as u64) {
            return false;
        }
        for i in 0..count {
            let sample = &self.samples[self.index(target + i as u64)];
            left[i] = sample[0];
            right[i] = sample[1];
            for bus in 0..buses.min((OUTPUT_CHANNELS - 2) / 2) {
                for side in 0..2 {
                    let dest = (2 * bus + side) * stride + offset + i;
                    if let Some(value) = extra.get_mut(dest) {
                        *value = sample[2 + 2 * bus + side];
                    }
                }
            }
        }
        true
    }
}

/// Snapshot of real-time and resource telemetry for an isolated plugin instance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TelemetrySnapshot {
    pub plugin_latency_frames: u32,
    pub pipeline_delay_frames: u32,
    pub total_latency_frames: u32,
    pub processed_blocks: u64,
    pub avg_process_us: u64,
    pub max_process_us: u64,
    pub avg_wakeup_us: u64,
    pub max_wakeup_us: u64,
    pub avg_turnaround_us: u64,
    pub max_turnaround_us: u64,
    pub underruns: u32,
    pub dropped_blocks: u32,
    pub dropped_events: u32,
    pub worker_rss_kb: u64,
    pub restart_count: u32,
}

/// A format-neutral library whose plugin instances run in isolated child processes.
pub struct IsolatedLibrary {
    format: Format,
    path: PathBuf,
    plugins: Vec<Descriptor>,
    config: IsolationConfig,
}

impl IsolatedLibrary {
    pub fn new(format: Format, path: PathBuf, plugins: Vec<Descriptor>) -> Self {
        Self { format, path, plugins, config: IsolationConfig::default() }
    }

    pub fn with_config(format: Format, path: PathBuf, plugins: Vec<Descriptor>, config: IsolationConfig) -> Self {
        Self { format, path, plugins, config }
    }

    /// Scans `path` out-of-process using [`scan_library`] and returns an [`IsolatedLibrary`].
    pub fn scan_and_open(format: Format, path: &Path) -> Result<Arc<Self>, String> {
        Self::scan_and_open_with_config(format, path, IsolationConfig::default())
    }

    pub fn scan_and_open_with_config(
        format: Format,
        path: &Path,
        config: IsolationConfig,
    ) -> Result<Arc<Self>, String> {
        let plugins = scan_library(format, path, config.scan_timeout)?;
        Ok(Arc::new(Self { format, path: path.to_path_buf(), plugins, config }))
    }

    pub fn format(&self) -> Format {
        self.format
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn plugins(&self) -> &[Descriptor] {
        &self.plugins
    }

    /// Creates a concrete [`IsolatedPlugin`] directly (useful for inspection and testing).
    pub fn create_isolated(&self, id: &str) -> Result<IsolatedPlugin, String> {
        let desc = self
            .plugins
            .iter()
            .find(|p| p.id.eq_ignore_ascii_case(id))
            .cloned()
            .ok_or_else(|| format!("no {} plugin {id}", self.format.as_str()))?;
        let attention = Arc::new(Attention::default());
        let control = ProcessControl::spawn(self.format, &self.path, &desc, &self.config, attention.clone()).map_err(
            |error| {
                hazelog::event!(
                    hazelog::Level::Error,
                    "plugin.process",
                    None,
                    None,
                    "failed to start {} worker uid={}: {error}",
                    self.format.as_str(),
                    desc.uid()
                );
                error
            },
        )?;
        Ok(IsolatedPlugin::new(self.format, self.path.clone(), desc, control, self.config.clone(), attention))
    }
}

impl HostLibrary for IsolatedLibrary {
    fn path(&self) -> &Path {
        &self.path
    }

    fn plugins(&self) -> &[Descriptor] {
        &self.plugins
    }

    fn create(self: Arc<Self>, id: &str) -> Result<SharedPlugin, String> {
        let plugin = self.create_isolated(id)?;
        Ok(Arc::new(Mutex::new(plugin)))
    }
}

enum ControlCommand {
    Activate(u32),
    LoadState(Vec<u8>),
    SaveState(Vec<(u32, f64)>),
    FlushParams(Vec<(u32, f64)>),
    RenderMode(engine::RenderMode),
    SetParam { request: u64, id: u32, value: f64, pending: Vec<(u32, f64)> },
    ParamText { id: u32, value: f64 },
    SysEx(Vec<u8>),
    MenuDone { id: u64, pick: Option<usize> },
    CaptureNotes(bool),
    OpenEditor { parent: usize, scale: f32 },
    CloseEditor,
    Shutdown,
}

#[derive(Clone, Default)]
struct RemoteState {
    params: Vec<ParamInfo>,
    values: Vec<(u32, f64)>,
    extra_names: Vec<String>,
    help_url: Option<String>,
    puts_out_notes: bool,
    state: Vec<u8>,
    error: Option<String>,
    automation_requests: Vec<u32>,
    notes_out: Vec<NoteOut>,
    menu: Option<Menu>,
}

#[derive(Default)]
struct RemoteEditor {
    supported: bool,
    status: EditorStatus,
    size: Option<(u32, u32)>,
    error: Option<String>,
    pending_opens: usize,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum EditorStatus {
    #[default]
    Closed,
    Opening,
    Open,
    Closing,
    Failed,
}

enum ControlReply {
    Saved(Vec<u8>),
    ParamText(Option<String>),
    Complete,
    Failed,
}

struct ProcessState {
    format: Format,
    audio: Arc<SharedMemory>,
    remote: Mutex<RemoteState>,
    parameters: Mutex<ParamBridge>,
    editor: Mutex<RemoteEditor>,
    attention: Arc<Attention>,
    status: AtomicU8,
    stopped: AtomicBool,
    exit_code: AtomicU32,
    pending_since_ms: AtomicU64,
    last_response_ms: AtomicU64,
    worker_rss_kb: AtomicU64,
    worker_pid: AtomicU32,
    request_lock: Mutex<()>,
    reply: Mutex<Option<ControlReply>>,
    reply_ready: Condvar,
    latency: AtomicU32,
    tail: AtomicU32,
    instance_id: u64,
    started: Instant,
    config: IsolationConfig,
    stderr_tail: Mutex<String>,
}

impl ProcessState {
    fn fail(&self, status_kind: u8, code: u32, message: impl Into<String>) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        let message = message.into();
        self.status.store(status_kind, Ordering::Release);
        self.exit_code.store(code, Ordering::Release);
        if let Ok(mut remote) = self.remote.lock() {
            remote.error = Some(message.clone());
        }
        if let Ok(mut editor) = self.editor.lock() {
            if matches!(editor.status, EditorStatus::Opening | EditorStatus::Open | EditorStatus::Closing) {
                editor.status = EditorStatus::Failed;
                editor.size = None;
            }
            editor.error = Some(message.clone());
        }
        self.reply_ready.notify_all();
        self.attention.raise();
        hazelog::event!(
            hazelog::Level::Error,
            "plugin.process",
            Some(self.instance_id),
            None,
            "{} worker stopped: {message}",
            self.format.as_str()
        );
    }
}

struct ProcessControl {
    tx: Option<SyncSender<ControlCommand>>,
    state: Arc<ProcessState>,
    monitor: Option<JoinHandle<()>>,
    writer: Option<JoinHandle<()>>,
    reader: Option<JoinHandle<()>>,
}

impl ProcessControl {
    fn spawn(
        format: Format,
        path: &Path,
        desc: &Descriptor,
        config: &IsolationConfig,
        attention: Arc<Attention>,
    ) -> Result<ProcessControl, String> {
        let audio = Arc::new(SharedMemory::create(format.as_str())?);
        let exe = worker_executable()?;
        let instance_id = NEXT_INSTANCE.fetch_add(1, Ordering::Relaxed);
        let mut child = Command::new(exe)
            .arg(WORKER_ARG)
            .arg(format.as_str())
            .arg(&audio.path)
            .arg(path)
            .arg(&desc.id)
            .arg(instance_id.to_string())
            .arg(std::process::id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start {} worker for {}: {e}", format.as_str(), desc.name))?;

        let child_pid = child.id();
        let stdin = match child.stdin.take() {
            Some(stdin) => stdin,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("plugin worker stdin was not available".into());
            }
        };
        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("plugin worker stdout was not available".into());
            }
        };
        let stderr = child.stderr.take();

        let state = Arc::new(ProcessState {
            format,
            audio,
            remote: Mutex::new(RemoteState::default()),
            parameters: Mutex::new(ParamBridge::default()),
            editor: Mutex::new(RemoteEditor::default()),
            attention,
            status: AtomicU8::new(STATUS_STARTING),
            stopped: AtomicBool::new(false),
            exit_code: AtomicU32::new(STOPPED_CODE),
            pending_since_ms: AtomicU64::new(0),
            last_response_ms: AtomicU64::new(now_ms()),
            worker_rss_kb: AtomicU64::new(0),
            worker_pid: AtomicU32::new(child_pid),
            request_lock: Mutex::new(()),
            reply: Mutex::new(None),
            reply_ready: Condvar::new(),
            latency: AtomicU32::new(0),
            tail: AtomicU32::new(0),
            instance_id,
            started: Instant::now(),
            config: config.clone(),
            stderr_tail: Mutex::new(String::new()),
        });

        if let Some(stderr) = stderr {
            let stderr_state = state.clone();
            let _ = std::thread::Builder::new().name(format!("haze-{}-stderr", format.as_str())).spawn(move || {
                use std::io::BufRead;
                const MAX_STDERR_BYTES: usize = 2048;
                let reader = std::io::BufReader::new(stderr);
                for line in reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    hazelog::event!(
                        hazelog::Level::Warn,
                        "plugin.worker.stderr",
                        Some(stderr_state.instance_id),
                        None,
                        "{trimmed}"
                    );
                    if let Ok(mut buf) = stderr_state.stderr_tail.lock() {
                        if !buf.is_empty() {
                            buf.push('\n');
                        }
                        buf.push_str(trimmed);
                        if buf.len() > MAX_STDERR_BYTES {
                            let cut = buf.len() - MAX_STDERR_BYTES;
                            let cut = buf.ceil_char_boundary(cut);
                            buf.drain(..cut);
                        }
                    }
                }
            });
        }

        hazelog::event!(
            hazelog::Level::Info,
            "plugin.process",
            Some(state.instance_id),
            None,
            "starting {} worker uid={} pid={child_pid}",
            format.as_str(),
            desc.uid()
        );

        let (tx, rx) = mpsc::sync_channel(64);
        let writer_state = state.clone();
        let writer = match std::thread::Builder::new()
            .name(format!("haze-{}-ctrl-w", format.as_str()))
            .spawn(move || control_writer(stdin, rx, writer_state))
        {
            Ok(w) => w,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.to_string());
            }
        };
        let reader_state = state.clone();
        let reader = match std::thread::Builder::new()
            .name(format!("haze-{}-ctrl-r", format.as_str()))
            .spawn(move || control_reader(stdout, reader_state))
        {
            Ok(r) => r,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                drop(tx);
                let _ = writer.join();
                return Err(error.to_string());
            }
        };
        let monitor_state = state.clone();
        let child = ChildGuard(child);
        let monitor = match std::thread::Builder::new()
            .name(format!("haze-{}-sup", format.as_str()))
            .spawn(move || supervise(child, monitor_state))
        {
            Ok(m) => m,
            Err(error) => {
                state.audio.header().shutdown.store(1, Ordering::Release);
                state.audio.signal_work();
                drop(tx);
                let _ = writer.join();
                let _ = reader.join();
                return Err(error.to_string());
            }
        };

        // Wait briefly for initial metadata or early startup failure.
        let deadline = Instant::now() + config.startup_timeout;
        while state.status.load(Ordering::Acquire) == STATUS_STARTING
            && !state.stopped.load(Ordering::Acquire)
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(2));
        }
        if state.status.load(Ordering::Acquire) == STATUS_STARTING && !state.stopped.load(Ordering::Acquire) {
            state.fail(
                STATUS_UNRESPONSIVE,
                STOPPED_CODE,
                "plugin worker did not initialize before the startup deadline",
            );
        }
        if state.stopped.load(Ordering::Acquire) {
            let reason = state
                .remote
                .lock()
                .ok()
                .and_then(|r| r.error.clone())
                .unwrap_or_else(|| format!("{} worker stopped during startup", format.as_str()));
            let control = ProcessControl {
                tx: Some(tx),
                state,
                monitor: Some(monitor),
                writer: Some(writer),
                reader: Some(reader),
            };
            drop(control);
            return Err(reason);
        }

        Ok(ProcessControl { tx: Some(tx), state, monitor: Some(monitor), writer: Some(writer), reader: Some(reader) })
    }

    fn send(&self, command: ControlCommand) -> bool {
        if self.state.stopped.load(Ordering::Acquire) {
            return false;
        }
        match self.tx.as_ref().map(|tx| tx.try_send(command)) {
            Some(Ok(())) => true,
            None | Some(Err(TrySendError::Full(_) | TrySendError::Disconnected(_))) => false,
        }
    }

    fn request(&self, command: ControlCommand) -> Option<ControlReply> {
        let _serial = self.state.request_lock.lock().ok()?;
        let mut reply = self.state.reply.lock().ok()?;
        *reply = None;
        if !self.send(command) {
            return None;
        }
        let (mut reply, timeout) = self
            .state
            .reply_ready
            .wait_timeout_while(reply, self.state.config.control_timeout, |reply| {
                reply.is_none() && !self.state.stopped.load(Ordering::Acquire)
            })
            .ok()?;
        if timeout.timed_out() && reply.is_none() {
            self.state.fail(
                STATUS_UNRESPONSIVE,
                STOPPED_CODE,
                format!("{} control request exceeded its deadline", self.state.format.as_str()),
            );
        }
        reply.take()
    }
}

impl Drop for ProcessControl {
    fn drop(&mut self) {
        self.state.audio.header().shutdown.store(1, Ordering::Release);
        self.state.audio.signal_work();
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(ControlCommand::Shutdown);
        }
        if let Some(monitor) = self.monitor.take() {
            let _ = monitor.join();
        }
        self.tx.take();
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

/// Format-neutral isolated plugin instance implementing [`HostPlugin`], [`Instrument`], and [`HostedEffect`].
pub struct IsolatedPlugin {
    format: Format,
    library_path: PathBuf,
    desc: Descriptor,
    process: ProcessControl,
    config: IsolationConfig,
    restarts: Mutex<RestartTracker>,
    last_sample_rate: Option<u32>,
    last_valid_state: Mutex<Option<Vec<u8>>>,
    capture_notes_on: bool,
    events: Vec<WireEvent>,
    events_overflowed: bool,
    reset_after_drop: bool,
    output_history: OutputHistory,
    transport: Option<TransportInfo>,
    frame_cursor: u64,
    sequence: u64,
    nominal_block: usize,
    pipeline_delay: u32,
    pipeline_latched: bool,
    render_mode: engine::RenderMode,
    wrapped: bool,
    sounding: bool,
    flushed_params: AtomicUsize,
    extra_outputs: usize,
    smoother: FallbackSmoother,
    reset_smooth_at: Option<u64>,
    dry_scratch_l: [f32; MAX_FRAMES],
    dry_scratch_r: [f32; MAX_FRAMES],
    meter: Arc<Meter>,
    attention: Arc<Attention>,
}

impl IsolatedPlugin {
    fn new(
        format: Format,
        library_path: PathBuf,
        desc: Descriptor,
        process: ProcessControl,
        config: IsolationConfig,
        attention: Arc<Attention>,
    ) -> Self {
        let restarts = Mutex::new(RestartTracker::new(config.max_restarts_in_window, config.restart_window));
        let extra_outputs =
            process.state.remote.lock().ok().map_or(0, |r| r.extra_names.len().min((OUTPUT_CHANNELS / 2) - 1));
        Self {
            format,
            library_path,
            desc,
            process,
            config,
            restarts,
            last_sample_rate: None,
            last_valid_state: Mutex::new(None),
            capture_notes_on: false,
            events: Vec::with_capacity(MAX_EVENTS),
            events_overflowed: false,
            reset_after_drop: false,
            output_history: OutputHistory::new(),
            transport: None,
            frame_cursor: 0,
            sequence: 0,
            nominal_block: DEFAULT_NOMINAL_BLOCK as usize,
            pipeline_delay: live_pipeline_delay(DEFAULT_NOMINAL_BLOCK as usize, 48_000),
            pipeline_latched: false,
            render_mode: engine::RenderMode::Live,
            wrapped: false,
            sounding: false,
            flushed_params: AtomicUsize::new(0),
            extra_outputs,
            smoother: FallbackSmoother::default(),
            reset_smooth_at: None,
            dry_scratch_l: [0.0; MAX_FRAMES],
            dry_scratch_r: [0.0; MAX_FRAMES],
            meter: Arc::new(Meter::default()),
            attention,
        }
    }

    /// OS PID of the active worker process (for diagnostics and fault-injection tests).
    pub fn worker_pid(&self) -> u32 {
        self.process.state.worker_pid.load(Ordering::Acquire)
    }

    /// Real-time and resource telemetry for this isolated instance.
    pub fn telemetry(&self) -> TelemetrySnapshot {
        let header = self.process.state.audio.header();
        let processed = header.processed_blocks.load(Ordering::Relaxed);
        let total_us = header.process_time_us_total.load(Ordering::Relaxed);
        let plugin_latency = self.latency();
        let pipeline =
            if matches!(self.render_mode, engine::RenderMode::Offline { .. }) { 0 } else { self.pipeline_delay };
        let wakeup_total = header.wakeup_us_total.load(Ordering::Relaxed);
        let turnaround_total = header.turnaround_us_total.load(Ordering::Relaxed);
        TelemetrySnapshot {
            plugin_latency_frames: plugin_latency,
            pipeline_delay_frames: pipeline,
            total_latency_frames: pipeline.saturating_add(plugin_latency),
            processed_blocks: processed,
            avg_process_us: total_us.checked_div(processed).unwrap_or(0),
            max_process_us: header.max_process_time_us.load(Ordering::Relaxed),
            avg_wakeup_us: wakeup_total.checked_div(processed).unwrap_or(0),
            max_wakeup_us: header.max_wakeup_us.load(Ordering::Relaxed),
            avg_turnaround_us: turnaround_total.checked_div(processed).unwrap_or(0),
            max_turnaround_us: header.max_turnaround_us.load(Ordering::Relaxed),
            underruns: header.underruns.load(Ordering::Relaxed),
            dropped_blocks: header.dropped_blocks.load(Ordering::Relaxed),
            dropped_events: header.dropped_events.load(Ordering::Relaxed),
            worker_rss_kb: self.process.state.worker_rss_kb.load(Ordering::Relaxed),
            restart_count: self.restarts.lock().map_or(0, |r| r.total_restarts()),
        }
    }

    fn queue(&mut self, event: WireEvent) {
        if self.events_overflowed {
            self.process.state.audio.header().dropped_events.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if matches!(
            event.kind,
            event_kind::NOTE_ON | event_kind::NOTE_ON_FROM | event_kind::NOTE_START | event_kind::VOICE_START
        ) {
            self.sounding = true;
        } else if event.kind == event_kind::RESET {
            self.sounding = false;
        }
        if self.events.len() < MAX_EVENTS {
            self.events.push(event);
        } else {
            // An arbitrary dropped note-off can leave a voice sounding forever.
            // Reset at the start of this block and discard the incomplete batch.
            self.process.state.audio.header().dropped_events.fetch_add(self.events.len() as u32 + 1, Ordering::Relaxed);
            self.events.clear();
            self.events.push(make_event(event_kind::RESET, 0, 0, 0, [0.0; 8]));
            self.flushed_params.store(0, Ordering::Release);
            self.events_overflowed = true;
            self.sounding = false;
        }
    }

    fn pending_params(&self) -> Vec<(u32, f64)> {
        let skip = self.flushed_params.load(Ordering::Acquire);
        self.events.iter().skip(skip).filter(|e| e.kind == event_kind::PARAM).map(|e| (e.a, e.values[0])).collect()
    }

    fn clear_completed_slots(&self) {
        for slot in &self.process.state.audio.header().slots {
            if slot.state.load(Ordering::Acquire) == DONE {
                slot.state.store(EMPTY, Ordering::Release);
            }
        }
    }

    fn render(
        &mut self,
        rate: u32,
        left: &mut [f32],
        right: &mut [f32],
        extra: &mut [f32],
        sidechain: Option<(&[f32], &[f32])>,
        effect: bool,
        buffered: bool,
    ) {
        let _isolated = engine::play_trace::Span::new(engine::play_trace::Work::IsolatedPlugin);
        let t0 = Instant::now();
        let frames = left.len().min(right.len());
        if frames == 0 {
            self.reset_after_drop |= !self.events.is_empty();
            self.events.clear();
            self.events_overflowed = false;
            self.flushed_params.store(0, Ordering::Release);
            return;
        }

        // Fast non-blocking fallback when the worker has crashed or stalled.
        if self.process.state.stopped.load(Ordering::Acquire) {
            self.sounding = false;
            if !effect {
                extra.fill(0.0);
            }
            self.smoother.apply_fallback(&mut left[..frames], &mut right[..frames], effect);
            self.meter.add(t0.elapsed());
            self.meter.set_voices(0);
            self.events.clear();
            self.events_overflowed = false;
            self.flushed_params.store(0, Ordering::Release);
            return;
        }

        if self.reset_after_drop {
            if self.events.len() == MAX_EVENTS {
                self.process.state.audio.header().dropped_events.fetch_add(self.events.len() as u32, Ordering::Relaxed);
                self.events.clear();
            }
            self.events.insert(0, make_event(event_kind::RESET, 0, 0, 0, [0.0; 8]));
            let flushed = self.flushed_params.load(Ordering::Acquire);
            if flushed != 0 {
                self.flushed_params.store(flushed + 1, Ordering::Release);
            }
            self.reset_after_drop = false;
        }

        if matches!(self.render_mode, engine::RenderMode::Offline { .. }) {
            if !effect {
                left[..frames].fill(0.0);
                right[..frames].fill(0.0);
                extra.fill(0.0);
            }
            for base in (0..frames).step_by(MAX_FRAMES) {
                let end = (base + MAX_FRAMES).min(frames);
                let start = self.frame_cursor + base as u64;
                if !self.submit_audio((start, base), rate, &left[base..end], &right[base..end], sidechain, effect) {
                    self.reset_after_drop = true;
                    self.smoother.apply_fallback(&mut left[base..end], &mut right[base..end], effect);
                    break;
                }
                if let Err(error) = wait_audio_idle(&self.process.state.audio, self.config.audio_timeout) {
                    self.process.state.fail(STATUS_UNRESPONSIVE, STOPPED_CODE, error);
                    self.smoother.apply_fallback(&mut left[base..end], &mut right[base..end], effect);
                    break;
                }
                let got = self.collect_output(
                    start,
                    end - base,
                    &mut left[base..end],
                    &mut right[base..end],
                    extra,
                    (frames, base),
                );
                if got {
                    self.smoother.apply_wet(&mut left[base..end], &mut right[base..end], None);
                } else {
                    self.smoother.apply_fallback(&mut left[base..end], &mut right[base..end], effect);
                }
            }
            self.frame_cursor = self.frame_cursor.saturating_add(frames as u64);
            self.events.clear();
            self.events_overflowed = false;
            self.flushed_params.store(0, Ordering::Release);
            self.meter.add(t0.elapsed());
            self.meter.set_voices(self.process.state.audio.header().active_voices.load(Ordering::Relaxed) as usize);
            return;
        }

        // Direct device callbacks never wait. The render-ahead feeder can use its
        // own time budget to reclaim output during a burst of preroll ticks.
        let dry_len = frames.min(MAX_FRAMES);
        if effect {
            self.dry_scratch_l[..dry_len].copy_from_slice(&left[..dry_len]);
            self.dry_scratch_r[..dry_len].copy_from_slice(&right[..dry_len]);
        } else {
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            extra.fill(0.0);
        }

        // Latch pipeline delay once per stream (either via `prepare()` or on block 0) so
        // latency never jumps mid-playback and PDC stays perfectly aligned.
        if !self.pipeline_latched {
            self.nominal_block = frames.clamp(16, MAX_FRAMES);
            self.pipeline_delay = live_pipeline_delay(self.nominal_block, rate);
            self.pipeline_latched = true;
        }
        let pipeline_delay = if buffered { 0 } else { self.pipeline_delay };
        engine::play_trace::metric(engine::play_trace::Metric::IsolatedPipeline, u64::from(pipeline_delay));
        let frame_start = self.frame_cursor;
        let preroll = u64::from(pipeline_delay).saturating_sub(frame_start).min(frames as u64) as usize;
        let target = frame_start.saturating_add(preroll as u64).checked_sub(u64::from(pipeline_delay));
        self.cache_completed_slots(target.unwrap_or(0));
        if !self.submit_audio((frame_start, 0), rate, &left[..frames], &right[..frames], sidechain, effect) {
            self.reset_after_drop = true;
        }
        // A variable block can straddle the end of preroll. Keep its first
        // delayed samples instead of discarding the entire block.
        left[..preroll].fill(0.0);
        right[..preroll].fill(0.0);
        if preroll < frames
            && let Some(target) = target
        {
            let mut got_output = self.output_history.read(
                target,
                &mut left[preroll..frames],
                &mut right[preroll..frames],
                extra,
                (frames, preroll),
                self.extra_outputs,
            );
            // The worker may have published DONE after the first slot scan,
            // including while the next block was being submitted. Reclaim
            // once more before treating this as a missed deadline.
            if !got_output {
                let wait_start = Instant::now();
                // The first call can include the plugin's lazy initialization. The
                // feeder may wait for it, but a stalled worker must never hold it indefinitely.
                let budget = if self.frame_cursor == 0 { Duration::from_millis(20) } else { Duration::from_millis(5) };
                let _wait = buffered.then(|| engine::play_trace::Span::new(engine::play_trace::Work::IsolatedWait));
                loop {
                    self.cache_completed_slots(target);
                    got_output = self.output_history.read(
                        target,
                        &mut left[preroll..frames],
                        &mut right[preroll..frames],
                        extra,
                        (frames, preroll),
                        self.extra_outputs,
                    );
                    if got_output
                        || !buffered
                        || wait_start.elapsed() >= budget
                        || self.process.state.stopped.load(Ordering::Acquire)
                    {
                        break;
                    }
                    if wait_start.elapsed() < Duration::from_micros(50) {
                        std::hint::spin_loop();
                    } else {
                        std::thread::yield_now();
                    }
                }
            }
            if got_output {
                let post_reset = self.reset_smooth_at.is_some_and(|at| target >= at);
                if post_reset {
                    self.reset_smooth_at = None;
                    self.smoother.arm_transition();
                }
                let dry = (!post_reset && effect && preroll < dry_len).then_some((
                    &self.dry_scratch_l[preroll.min(dry_len)..dry_len],
                    &self.dry_scratch_r[preroll.min(dry_len)..dry_len],
                ));
                self.smoother.apply_wet(&mut left[preroll..frames], &mut right[preroll..frames], dry);
            } else {
                // Restore clean dry input (or silence) before fallback so a partial read never
                // splices delayed wet samples next to undelayed dry samples.
                if effect {
                    left[preroll.min(dry_len)..dry_len]
                        .copy_from_slice(&self.dry_scratch_l[preroll.min(dry_len)..dry_len]);
                    right[preroll.min(dry_len)..dry_len]
                        .copy_from_slice(&self.dry_scratch_r[preroll.min(dry_len)..dry_len]);
                } else {
                    left[preroll..frames].fill(0.0);
                    right[preroll..frames].fill(0.0);
                    extra.fill(0.0);
                }
                // Real missed deadline: count underrun and transition smoothly to fallback.
                self.process.state.audio.header().underruns.fetch_add(1, Ordering::Relaxed);
                self.smoother.apply_fallback(&mut left[preroll..frames], &mut right[preroll..frames], effect);
            }
        } else {
            // Normal initial pipeline preroll (< pipeline_delay frames): output PDC-aligned silence
            // without counting an underrun or causing dry-to-wet startup comb artifacts.
            extra.fill(0.0);
        }

        self.frame_cursor = self.frame_cursor.saturating_add(frames as u64);
        self.events.clear();
        self.events_overflowed = false;
        self.flushed_params.store(0, Ordering::Release);
        self.meter.add(t0.elapsed());
        self.meter.set_voices(self.process.state.audio.header().active_voices.load(Ordering::Relaxed) as usize);
    }

    fn submit_audio(
        &mut self,
        position: (u64, usize),
        rate: u32,
        left: &[f32],
        right: &[f32],
        sidechain: Option<(&[f32], &[f32])>,
        effect: bool,
    ) -> bool {
        let (frame_start, offset) = position;
        let header = self.process.state.audio.header();
        if self.process.state.stopped.load(Ordering::Acquire) {
            return false;
        }
        let mut submitted = true;
        for base in (0..left.len()).step_by(MAX_FRAMES) {
            let frames = (left.len() - base).min(MAX_FRAMES);
            let seq = self.sequence;
            self.sequence = self.sequence.wrapping_add(1);
            let base_slot = seq as usize % SLOT_COUNT;
            let mut claimed = None;
            for probe in 0..SLOT_COUNT {
                let idx = (base_slot + probe) % SLOT_COUNT;
                if header.slots[idx]
                    .state
                    .compare_exchange(EMPTY, WRITING, Ordering::Acquire, Ordering::Relaxed)
                    .is_ok()
                {
                    claimed = Some(idx);
                    break;
                }
            }
            let Some(slot_index) = claimed else {
                header.dropped_blocks.fetch_add(1, Ordering::Relaxed);
                submitted = false;
                continue;
            };
            let slot = &header.slots[slot_index];
            // SAFETY: EMPTY -> WRITING grants exclusive producer access to this slot.
            let data = unsafe { &mut *self.process.state.audio.data_ptr(slot_index) };
            data.sequence = seq;
            data.frame = frame_start + base as u64;
            slot.submitted_ms.store(now_ms(), Ordering::Relaxed);
            slot.submitted_us.store(monotonic_us(), Ordering::Relaxed);
            data.frames = frames as u32;
            data.rate = rate;
            data.effect = u32::from(effect);
            data.extra_outputs = self.extra_outputs.min((OUTPUT_CHANNELS / 2) - 1) as u32;
            let flushed = self.flushed_params.load(Ordering::Acquire);
            let events = self
                .events
                .iter()
                .enumerate()
                .filter(|(i, e)| {
                    !(*i < flushed && e.kind == event_kind::PARAM)
                        && (e.offset as usize) >= offset + base
                        && (e.offset as usize) < offset + base + frames
                })
                .map(|(_, e)| e);
            data.event_count = 0;
            for (to, ev) in events.enumerate() {
                if to >= MAX_EVENTS {
                    break;
                }
                data.events[to] = WireEvent { offset: ev.offset - (offset + base) as u32, ..*ev };
                data.event_count += 1;
            }
            data.input[0][..frames].copy_from_slice(&left[base..base + frames]);
            data.input[1][..frames].copy_from_slice(&right[base..base + frames]);
            data.input[2][..frames].fill(0.0);
            data.input[3][..frames].fill(0.0);
            if let Some((key_l, key_r)) = sidechain
                && offset + base + frames <= key_l.len()
                && offset + base + frames <= key_r.len()
            {
                data.input[2][..frames].copy_from_slice(&key_l[offset + base..offset + base + frames]);
                data.input[3][..frames].copy_from_slice(&key_r[offset + base..offset + base + frames]);
            }
            if let Some(info) = self.transport {
                let info = info.advanced((offset + base) as u64, rate);
                data.transport = WireTransport::from(info);
                data.transport_valid = 1;
            } else {
                data.transport_valid = 0;
            }
            slot.state.store(READY, Ordering::Release);
            self.process.state.audio.signal_work();
        }
        submitted
    }

    fn cache_completed_slots(&mut self, oldest: u64) {
        let header = self.process.state.audio.header();
        for (index, slot) in header.slots.iter().enumerate() {
            if slot.state.load(Ordering::Acquire) != DONE {
                continue;
            }
            // SAFETY: DONE state grants host exclusive read access before releasing back to EMPTY.
            let data = unsafe { self.process.state.audio.data(index) };
            let block_end = data.frame.saturating_add(u64::from(data.frames.min(MAX_FRAMES as u32)));
            if data.output_valid == 0 {
                slot.state.store(EMPTY, Ordering::Release);
                continue;
            }
            if block_end > oldest.saturating_add(self.output_history.frames.len() as u64) {
                continue;
            }
            for frame in data.frame.max(oldest)..block_end {
                self.output_history.store(frame, data, (frame - data.frame) as usize);
            }
            slot.state.store(EMPTY, Ordering::Release);
        }
    }

    fn collect_output(
        &self,
        target: u64,
        frames: usize,
        left: &mut [f32],
        right: &mut [f32],
        extra: &mut [f32],
        extra_layout: (usize, usize),
    ) -> bool {
        let (extra_stride, extra_offset) = extra_layout;
        let header = self.process.state.audio.header();
        let end = target.saturating_add(frames as u64);

        // Phase 1: reclaim expired DONE slots and verify full contiguous coverage of [target, end)
        // before modifying output buffers or releasing slots covering this frame range.
        let mut covered_frames = 0usize;
        let mut matched = [false; SLOT_COUNT];
        for (index, slot) in header.slots.iter().enumerate() {
            if slot.state.load(Ordering::Acquire) != DONE {
                continue;
            }
            // SAFETY: DONE state grants host exclusive read access before releasing back to EMPTY.
            let data = unsafe { self.process.state.audio.data(index) };
            if data.output_valid == 0 {
                slot.state.store(EMPTY, Ordering::Release);
                continue;
            }
            let block_start = data.frame;
            let block_end = block_start.saturating_add(u64::from(data.frames));
            if block_end <= target {
                slot.state.store(EMPTY, Ordering::Release);
                continue;
            }
            let from = block_start.max(target);
            let to = block_end.min(end);
            if from < to {
                matched[index] = true;
                covered_frames = covered_frames.saturating_add((to - from) as usize);
            }
        }
        if covered_frames < frames {
            return false;
        }

        // Phase 2: full wet output is available — copy atomically and release consumed slots.
        for (index, slot) in header.slots.iter().enumerate() {
            if !matched[index] {
                continue;
            }
            // SAFETY: slot is still in DONE state and owned by host.
            let data = unsafe { self.process.state.audio.data(index) };
            let block_start = data.frame;
            let block_end = block_start.saturating_add(u64::from(data.frames));
            let from = block_start.max(target);
            let to = block_end.min(end);
            let source = (from - block_start) as usize;
            let dest = (from - target) as usize;
            let count = (to - from) as usize;
            left[dest..dest + count].copy_from_slice(&data.output[0][source..source + count]);
            right[dest..dest + count].copy_from_slice(&data.output[1][source..source + count]);
            for bus in 0..data.extra_outputs.min((OUTPUT_CHANNELS / 2 - 1) as u32) as usize {
                let left_start = 2 * bus * extra_stride + extra_offset + dest;
                let right_start = (2 * bus + 1) * extra_stride + extra_offset + dest;
                if left_start + count <= right_start && right_start + count <= extra.len() {
                    let (before, after) = extra.split_at_mut(right_start);
                    before[left_start..left_start + count]
                        .copy_from_slice(&data.output[2 + 2 * bus][source..source + count]);
                    after[..count].copy_from_slice(&data.output[3 + 2 * bus][source..source + count]);
                }
            }
            if block_end <= end {
                slot.state.store(EMPTY, Ordering::Release);
            }
        }
        true
    }
}

impl HostPlugin for IsolatedPlugin {
    fn desc(&self) -> &Descriptor {
        &self.desc
    }

    fn help_url(&self) -> Option<String> {
        self.process.state.remote.lock().ok()?.help_url.clone()
    }

    fn needs_editor_poll(&self) -> bool {
        false
    }

    fn activate(&mut self, rate: u32) -> bool {
        let _activation = engine::play_trace::Span::new(engine::play_trace::Work::PluginActivation);
        if !matches!(self.process.request(ControlCommand::Activate(rate)), Some(ControlReply::Complete)) {
            return false;
        }
        self.last_sample_rate = Some(rate);
        self.frame_cursor = 0;
        self.sequence = 0;
        self.sounding = false;
        self.pipeline_delay = live_pipeline_delay(self.nominal_block, rate);
        self.pipeline_latched = false;
        self.smoother.reset();
        self.reset_smooth_at = None;
        self.output_history.clear();
        self.reset_after_drop = false;
        self.clear_completed_slots();
        true
    }

    fn restart(&mut self) -> bool {
        self.recover().is_ok()
    }

    fn health(&self) -> PluginHealth {
        if !self.process.state.stopped.load(Ordering::Acquire) {
            return match self.process.state.status.load(Ordering::Acquire) {
                STATUS_STARTING => PluginHealth::Starting,
                _ => PluginHealth::Running,
            };
        }
        let reason = self
            .process
            .state
            .remote
            .lock()
            .ok()
            .and_then(|r| r.error.clone())
            .unwrap_or_else(|| format!("{} worker stopped", self.format.as_str()));
        if let Ok(mut tracker) = self.restarts.lock()
            && let Some(retry_after_secs) = tracker.blocked_for_secs()
        {
            return PluginHealth::RestartBlocked { reason, retry_after_secs };
        }
        match self.process.state.status.load(Ordering::Acquire) {
            STATUS_UNRESPONSIVE => PluginHealth::Unresponsive { reason },
            _ => PluginHealth::Crashed { code: self.process.state.exit_code.load(Ordering::Acquire), reason },
        }
    }

    fn can_recover(&self) -> bool {
        true
    }

    fn recover(&mut self) -> Result<(), String> {
        if let Err(retry_after_secs) =
            self.restarts.lock().map_err(|_| "restart tracker busy".to_string())?.try_record_restart()
        {
            return Err(format!(
                "{} restarted too many times; wait {retry_after_secs}s before retrying",
                self.desc.name
            ));
        }

        // Preserve any cached state before tearing down the old worker.
        let saved_state = self.last_valid_state.lock().ok().and_then(|s| s.clone()).or_else(|| {
            self.process.state.remote.lock().ok().and_then(|r| (!r.state.is_empty()).then(|| r.state.clone()))
        });

        // Spawn a fresh worker process (the old ProcessControl drops and cleans up its child/SHM).
        let new_control =
            ProcessControl::spawn(self.format, &self.library_path, &self.desc, &self.config, self.attention.clone())?;
        self.process = new_control;
        self.frame_cursor = 0;
        self.sequence = 0;
        self.pipeline_delay = live_pipeline_delay(self.nominal_block, self.last_sample_rate.unwrap_or(48_000));
        self.pipeline_latched = false;
        self.reset_smooth_at = None;
        self.events.clear();
        self.events_overflowed = false;
        self.reset_after_drop = false;
        self.output_history.clear();
        self.flushed_params.store(0, Ordering::Release);

        // Re-apply sample rate, render mode, note capture, and last valid state.
        if let Some(rate) = self.last_sample_rate
            && !matches!(self.process.request(ControlCommand::Activate(rate)), Some(ControlReply::Complete))
        {
            let error = format!("failed to reactivate {} after restart", self.desc.name);
            self.process.state.fail(STATUS_UNRESPONSIVE, STOPPED_CODE, &error);
            return Err(error);
        }
        if self.render_mode != engine::RenderMode::Live
            && !matches!(
                self.process.request(ControlCommand::RenderMode(self.render_mode)),
                Some(ControlReply::Complete)
            )
        {
            let error = format!("failed to restore render mode for {}", self.desc.name);
            self.process.state.fail(STATUS_UNRESPONSIVE, STOPPED_CODE, &error);
            return Err(error);
        }
        if self.capture_notes_on {
            let _ = self.process.send(ControlCommand::CaptureNotes(true));
        }
        if let Some(state) = saved_state
            && !self.load_state(&state)
        {
            let error = format!("failed to restore state for {}", self.desc.name);
            self.process.state.fail(STATUS_UNRESPONSIVE, STOPPED_CODE, &error);
            return Err(error);
        }
        self.idle();
        self.attention.raise();
        Ok(())
    }

    fn send_sysex(&mut self, message: &[u8]) -> bool {
        matches!(self.process.request(ControlCommand::SysEx(message.to_vec())), Some(ControlReply::Complete))
    }

    fn idle(&mut self) {
        if let Ok(remote) = self.process.state.remote.lock() {
            self.extra_outputs = remote.extra_names.len().min((OUTPUT_CHANNELS / 2) - 1);
        }
    }

    fn has_editor(&self) -> bool {
        !self.process.state.stopped.load(Ordering::Acquire)
            && self.process.state.editor.lock().is_ok_and(|editor| editor.supported)
    }

    fn editor_unavailable_reason(&self) -> Option<String> {
        if self.process.state.stopped.load(Ordering::Acquire) {
            return Some(match self.health() {
                PluginHealth::Unresponsive { reason } => format!("Plugin unresponsive: {reason}"),
                PluginHealth::Crashed { reason, .. } => format!("Plugin crashed: {reason}"),
                PluginHealth::RestartBlocked { reason, retry_after_secs } => {
                    format!("Recovery paused ({retry_after_secs}s): {reason}")
                }
                _ => format!("{} is unavailable", self.desc.name),
            });
        }
        let editor = self.process.state.editor.lock().ok()?;
        editor.error.clone().or_else(|| {
            (!editor.supported).then(|| {
                if cfg!(target_os = "macos") {
                    "Isolated plugin editors cannot embed a Cocoa view across processes".into()
                } else {
                    "The plugin has no editor for the native window system".into()
                }
            })
        })
    }

    fn editor_open(&self) -> bool {
        !self.process.state.stopped.load(Ordering::Acquire)
            && self.process.state.editor.lock().is_ok_and(|editor| {
                matches!(editor.status, EditorStatus::Opening | EditorStatus::Open | EditorStatus::Closing)
            })
    }

    fn open_editor(&mut self, parent: *mut c_void, scale: f32) -> Result<(u32, u32), String> {
        if self.process.state.stopped.load(Ordering::Acquire) {
            return Err(self.editor_unavailable_reason().unwrap_or_else(|| format!("{} has stopped", self.desc.name)));
        }
        if parent.is_null() || !scale.is_finite() || scale <= 0.0 {
            return Err("Invalid plugin editor parent or scale".into());
        }
        let mut editor = self.process.state.editor.lock().map_err(|_| "Plugin editor is busy")?;
        if !editor.supported {
            return Err("The isolated plugin editor is unavailable".into());
        }
        if !self.process.send(ControlCommand::OpenEditor { parent: parent as usize, scale }) {
            return Err("Could not request the isolated plugin editor".into());
        }
        editor.status = EditorStatus::Opening;
        editor.pending_opens += 1;
        editor.error = None;
        editor.size = None;
        // Non-blocking: real dimensions arrive asynchronously and are polled via editor_size().
        Ok(((560.0 * scale) as u32, (437.0 * scale) as u32))
    }

    fn editor_size(&self) -> Option<(u32, u32)> {
        let editor = self.process.state.editor.lock().ok()?;
        (editor.status == EditorStatus::Open).then_some(editor.size).flatten()
    }

    fn close_editor(&mut self) {
        let Ok(mut editor) = self.process.state.editor.lock() else { return };
        if !matches!(editor.status, EditorStatus::Opening | EditorStatus::Open) {
            return;
        }
        if self.process.send(ControlCommand::CloseEditor) {
            editor.status = EditorStatus::Closing;
        } else {
            editor.status = EditorStatus::Failed;
            editor.error = Some("Could not close the isolated plugin editor".into());
            drop(editor);
            self.process.state.fail(STATUS_UNRESPONSIVE, STOPPED_CODE, "plugin editor close request failed");
        }
    }

    fn save_state(&self) -> Option<Vec<u8>> {
        if self.process.state.stopped.load(Ordering::Acquire) {
            return self.last_valid_state.lock().ok().and_then(|s| s.clone());
        }
        let params = self.pending_params();
        match self.process.request(ControlCommand::SaveState(params)) {
            Some(ControlReply::Saved(state)) => {
                self.flushed_params.store(self.events.len(), Ordering::Release);
                if let Ok(mut cached) = self.last_valid_state.lock() {
                    *cached = Some(state.clone());
                }
                Some(state)
            }
            Some(ControlReply::Failed) => {
                self.flushed_params.store(self.events.len(), Ordering::Release);
                self.last_valid_state.lock().ok().and_then(|s| s.clone())
            }
            _ => self.last_valid_state.lock().ok().and_then(|s| s.clone()),
        }
    }

    fn flush_pending(&mut self) {
        let params = self.pending_params();
        if params.is_empty() {
            return;
        }
        if matches!(self.process.request(ControlCommand::FlushParams(params)), Some(ControlReply::Complete)) {
            self.flushed_params.store(self.events.len(), Ordering::Release);
        }
    }

    fn set_plugin_render_mode(&mut self, mode: engine::RenderMode) {
        if mode == self.render_mode {
            return;
        }
        if matches!(mode, engine::RenderMode::Offline { .. }) {
            self.flush_pending();
        }
        if matches!(self.process.request(ControlCommand::RenderMode(mode)), Some(ControlReply::Complete)) {
            self.render_mode = mode;
            self.frame_cursor = 0;
            self.sequence = 0;
            self.pipeline_delay = live_pipeline_delay(self.nominal_block, self.last_sample_rate.unwrap_or(48_000));
            self.pipeline_latched = false;
            self.output_history.clear();
            self.reset_after_drop = false;
            self.clear_completed_slots();
        }
    }

    fn set_offline(&mut self, offline: bool) {
        let mode = if offline { engine::RenderMode::Offline { high_quality: true } } else { engine::RenderMode::Live };
        self.set_plugin_render_mode(mode);
    }

    fn load_state(&mut self, data: &[u8]) -> bool {
        self.flush_pending();
        if !matches!(self.process.request(ControlCommand::LoadState(data.to_vec())), Some(ControlReply::Complete)) {
            return false;
        }
        if let Ok(mut cached) = self.last_valid_state.lock() {
            *cached = Some(data.to_vec());
        }
        if let Ok(mut remote) = self.process.state.remote.lock() {
            remote.state.clear();
            remote.state.extend_from_slice(data);
        }
        true
    }

    fn latency(&self) -> u32 {
        self.process.state.latency.load(Ordering::Acquire)
    }

    fn tail(&self) -> u32 {
        self.process.state.tail.load(Ordering::Acquire)
    }

    fn param_count(&self) -> usize {
        self.process.state.remote.lock().ok().map_or(0, |r| r.params.len())
    }

    fn param_info(&self, index: usize) -> Option<ParamInfo> {
        self.process.state.remote.lock().ok()?.params.get(index).cloned()
    }

    fn param_value(&self, id: u32) -> Option<f64> {
        self.process.state.remote.lock().ok()?.values.iter().find(|(param, _)| *param == id).map(|(_, value)| *value)
    }

    fn param_values(&self, ids: &[u32]) -> Vec<Option<f64>> {
        let Ok(remote) = self.process.state.remote.lock() else {
            return vec![None; ids.len()];
        };
        let map: HashMap<u32, f64> = remote.values.iter().copied().collect();
        ids.iter().map(|id| map.get(id).copied()).collect()
    }

    fn param_text(&self, id: u32, value: f64) -> Option<String> {
        if !value.is_finite() {
            return None;
        }
        match self.process.request(ControlCommand::ParamText { id, value: value.clamp(0.0, 1.0) })? {
            ControlReply::ParamText(text) => text,
            _ => None,
        }
    }

    fn set_param(&mut self, id: u32, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        let value = value.clamp(0.0, 1.0);
        let pending = self.pending_params();
        let Ok(mut parameters) = self.process.state.parameters.lock() else { return false };
        let Ok(mut remote) = self.process.state.remote.lock() else { return false };
        if !remote.params.iter().any(|param| param.id == id && !param.read_only) {
            return false;
        }
        let request = parameters.next_request();
        if !self.process.send(ControlCommand::SetParam { request, id, value, pending }) {
            return false;
        }
        parameters.submitted(id, request);
        if let Some((_, current)) = remote.values.iter_mut().find(|(param, _)| *param == id) {
            *current = value;
        }
        self.flushed_params.store(self.events.len(), Ordering::Release);
        true
    }

    fn take_param_events(&mut self) -> Vec<ParamEvent> {
        self.process.state.parameters.lock().map_or_else(|_| Vec::new(), |mut p| p.take_events())
    }

    fn take_automation_requests(&mut self) -> Vec<u32> {
        self.process.state.remote.lock().map_or_else(|_| Vec::new(), |mut r| std::mem::take(&mut r.automation_requests))
    }

    fn take_menu(&mut self) -> Option<Menu> {
        self.process.state.remote.lock().ok()?.menu.take()
    }

    fn menu_done(&mut self, id: u64, pick: Option<usize>) {
        let _ = self.process.send(ControlCommand::MenuDone { id, pick });
    }

    fn capture_notes(&mut self, on: bool) {
        self.capture_notes_on = on;
        let _ = self.process.send(ControlCommand::CaptureNotes(on));
    }

    fn puts_out_notes(&self) -> bool {
        self.process.state.remote.lock().ok().is_some_and(|r| r.puts_out_notes)
    }

    fn take_notes_out(&mut self) -> Vec<NoteOut> {
        self.process.state.remote.lock().map_or_else(|_| Vec::new(), |mut r| std::mem::take(&mut r.notes_out))
    }

    fn stopped(&self) -> Option<u32> {
        self.process.state.stopped.load(Ordering::Acquire).then(|| self.process.state.exit_code.load(Ordering::Acquire))
    }

    fn meter(&self) -> Option<Arc<Meter>> {
        Some(self.meter.clone())
    }

    fn attention(&self) -> Option<Arc<Attention>> {
        Some(self.attention.clone())
    }

    fn extra_output_names(&self) -> Vec<String> {
        self.process.state.remote.lock().ok().map_or_else(Vec::new, |r| r.extra_names.clone())
    }

    fn use_wrapper_levels(&mut self) -> bool {
        self.wrapped = true;
        true
    }
}

impl Instrument for IsolatedPlugin {
    fn wrapper_levels(&self) -> bool {
        self.wrapped
    }
    fn prepare(&mut self, max_frames: usize, _max_delay: usize) {
        if max_frames > 0 {
            self.nominal_block = max_frames.clamp(16, MAX_FRAMES);
            self.pipeline_delay = live_pipeline_delay(self.nominal_block, self.last_sample_rate.unwrap_or(48_000));
            self.pipeline_latched = true;
        }
    }

    fn needs_prepare(&self) -> bool {
        !self.pipeline_latched
    }

    fn set_render_mode(&mut self, mode: engine::RenderMode) {
        self.set_plugin_render_mode(mode);
    }

    fn set_render_offline(&mut self, offline: bool) {
        self.set_offline(offline);
    }

    fn note_on(&mut self, offset: u32, key: u8, velocity: f32) {
        self.queue(make_event(
            event_kind::NOTE_ON,
            offset,
            u32::from(key),
            0,
            [f64::from(velocity), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ));
    }

    fn note_off(&mut self, offset: u32, key: u8) {
        self.queue(make_event(event_kind::NOTE_OFF, offset, u32::from(key), 0, [0.0; 8]));
    }

    fn note_on_from(&mut self, offset: u32, key: u8, velocity: f32, start: f32) {
        self.queue(make_event(
            event_kind::NOTE_ON_FROM,
            offset,
            u32::from(key),
            0,
            [f64::from(velocity), f64::from(start), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ));
    }

    fn note_start(&mut self, offset: u32, key: u8, velocity: f32, start: f32, levels: NoteLevels) {
        self.queue(make_note_event(event_kind::NOTE_START, offset, key, velocity, (start, 0.0), levels, 0));
    }

    fn choke(&mut self, offset: u32, key: u8) {
        self.queue(make_event(event_kind::CHOKE, offset, u32::from(key), 0, [0.0; 8]));
    }

    fn voice_start(
        &mut self,
        offset: u32,
        key: u8,
        velocity: f32,
        start: f32,
        end: f32,
        levels: NoteLevels,
        voice: u32,
    ) {
        self.queue(make_note_event(event_kind::VOICE_START, offset, key, velocity, (start, end), levels, voice));
    }

    fn voice_gain(&mut self, offset: u32, voice: u32, gain: f32) {
        self.queue(make_event(
            event_kind::VOICE_GAIN,
            offset,
            voice,
            0,
            [f64::from(gain), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ));
    }

    fn voice_choke(&mut self, offset: u32, key: u8, voice: u32) {
        self.queue(make_event(event_kind::VOICE_CHOKE, offset, u32::from(key), voice, [0.0; 8]));
    }

    fn voice_off(&mut self, offset: u32, key: u8, voice: u32) {
        self.queue(make_event(event_kind::VOICE_OFF, offset, u32::from(key), voice, [0.0; 8]));
    }

    fn voice_tune(&mut self, offset: u32, key: u8, semitones: f32, voice: u32) {
        self.queue(make_event(
            event_kind::VOICE_TUNE,
            offset,
            u32::from(key),
            voice,
            [f64::from(semitones), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ));
    }

    fn tune(&mut self, offset: u32, key: u8, semitones: f32) {
        self.queue(make_event(
            event_kind::TUNE,
            offset,
            u32::from(key),
            0,
            [f64::from(semitones), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ));
    }

    fn set_bend_range(&mut self, semitones: u32) {
        self.queue(make_event(event_kind::SET_BEND_RANGE, 0, semitones, 0, [0.0; 8]));
    }

    fn process(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        self.render(rate, left, right, &mut [], None, false, false);
    }

    fn extra_outputs(&self) -> usize {
        self.extra_outputs
    }

    fn process_extra(&mut self, rate: u32, left: &mut [f32], right: &mut [f32], extra: &mut [f32]) {
        self.render(rate, left, right, extra, None, false, false);
    }

    fn process_buffered(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        self.render(rate, left, right, &mut [], None, false, true);
    }

    fn process_extra_buffered(&mut self, rate: u32, left: &mut [f32], right: &mut [f32], extra: &mut [f32]) {
        self.render(rate, left, right, extra, None, false, true);
    }

    fn active(&self) -> bool {
        self.sounding && !self.process.state.stopped.load(Ordering::Acquire)
    }

    fn voices(&self) -> usize {
        self.process.state.audio.header().active_voices.load(Ordering::Relaxed) as usize
    }

    fn reset(&mut self) {
        self.events.clear();
        self.events_overflowed = false;
        self.sounding = false;
        self.process.state.audio.header().active_voices.store(0, Ordering::Relaxed);
        self.reset_smooth_at = Some(self.frame_cursor);
        self.queue(make_event(event_kind::RESET, 0, 0, 0, [0.0; 8]));
    }

    fn param(&mut self, offset: u32, index: u32, value: f64) {
        self.queue(make_event(event_kind::PARAM, offset, index, 0, [value, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
    }

    fn channel_levels(&mut self, levels: ChannelLevels) -> bool {
        self.queue(make_event(
            event_kind::CHANNEL_LEVELS,
            0,
            0,
            0,
            [
                f64::from(levels.volume),
                f64::from(levels.pan),
                f64::from(levels.mod_x),
                f64::from(levels.mod_y),
                0.0,
                0.0,
                0.0,
                0.0,
            ],
        ));
        false
    }

    fn transport(&mut self, info: &TransportInfo) {
        self.transport = Some(*info);
    }

    fn midi(&mut self, offset: u32, bytes: [u8; 3]) {
        let mut e = make_event(event_kind::MIDI, offset, 0, 0, [0.0; 8]);
        e.bytes[..3].copy_from_slice(&bytes);
        self.queue(e);
    }

    fn reported_delay(&self) -> u32 {
        if matches!(self.render_mode, engine::RenderMode::Offline { .. }) {
            self.latency()
        } else {
            self.pipeline_delay.saturating_add(self.latency())
        }
    }

    fn reported_delay_buffered(&self) -> u32 {
        self.latency()
    }
}

impl HostedEffect for IsolatedPlugin {
    fn prepare_fx(&mut self, max_frames: usize, max_delay: usize) {
        self.prepare(max_frames, max_delay);
    }

    fn needs_prepare_fx(&self) -> bool {
        self.needs_prepare()
    }

    fn set_render_mode_fx(&mut self, mode: engine::RenderMode) {
        self.set_plugin_render_mode(mode);
    }

    fn set_render_offline_fx(&mut self, offline: bool) {
        self.set_offline(offline);
    }

    fn tail_gap_fx(&self) -> (u64, bool) {
        engine::instrument::hosted_tail_gap(self.tail())
    }

    fn mixer_midi_fx(&mut self, events: &[engine::MixerMidi]) {
        for msg in events {
            let mut e = make_event(event_kind::MIXER_MIDI_FX, msg.offset, u32::from(msg.port), 0, [0.0; 8]);
            e.bytes[..3].copy_from_slice(&msg.bytes);
            self.queue(e);
        }
    }

    fn process_fx(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        self.render(rate, left, right, &mut [], None, true, false);
    }

    fn process_fx_keyed(&mut self, rate: u32, left: &mut [f32], right: &mut [f32], key: (&[f32], &[f32])) {
        self.render(rate, left, right, &mut [], Some(key), true, false);
    }

    fn process_fx_buffered(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        self.render(rate, left, right, &mut [], None, true, true);
    }

    fn process_fx_keyed_buffered(&mut self, rate: u32, left: &mut [f32], right: &mut [f32], key: (&[f32], &[f32])) {
        self.render(rate, left, right, &mut [], Some(key), true, true);
    }

    fn reset_fx(&mut self) {
        // Defer smoothing until the post-reset block actually emerges from the worker pipeline (`target >= frame_cursor`),
        // preserving `last_out` so a ringing reverb/delay tail fades smoothly instead of cutting abruptly to zero.
        self.reset_smooth_at = Some(self.frame_cursor);
        self.queue(make_event(event_kind::RESET, 0, 0, 0, [0.0; 8]));
    }

    fn param_fx(&mut self, offset: u32, index: u32, value: f64) {
        self.param(offset, index, value);
    }

    fn transport_fx(&mut self, info: &TransportInfo) {
        self.transport(info);
    }

    fn reported_delay_fx(&self) -> u32 {
        self.reported_delay()
    }

    fn reported_delay_fx_buffered(&self) -> u32 {
        self.latency()
    }
}

// ---------------------------------------------------------------------------
// Host-side control I/O & supervision threads
// ---------------------------------------------------------------------------

fn control_writer(mut stdin: impl Write, rx: Receiver<ControlCommand>, state: Arc<ProcessState>) {
    while let Ok(command) = rx.recv() {
        let expects_reply = !matches!(
            &command,
            ControlCommand::SetParam { .. }
                | ControlCommand::OpenEditor { .. }
                | ControlCommand::CloseEditor
                | ControlCommand::MenuDone { .. }
                | ControlCommand::CaptureNotes(_)
        );
        let (kind, payload) = match command {
            ControlCommand::Activate(rate) => (CMD_ACTIVATE, rate.to_le_bytes().to_vec()),
            ControlCommand::LoadState(data) => (CMD_LOAD_STATE, data),
            ControlCommand::SaveState(params) => (CMD_SAVE_STATE, encode_params(&params)),
            ControlCommand::FlushParams(params) => (CMD_FLUSH_PARAMS, encode_params(&params)),
            ControlCommand::RenderMode(mode) => (
                CMD_RENDER_MODE,
                vec![u8::from(!matches!(mode, engine::RenderMode::Live)), u8::from(mode.high_quality())],
            ),
            ControlCommand::SetParam { request, id, value, pending } => {
                (CMD_SET_PARAM, param_bridge::encode_request(request, id, value, &pending))
            }
            ControlCommand::ParamText { id, value } => {
                let mut p = Vec::with_capacity(12);
                put_u32(&mut p, id);
                put_f64(&mut p, value);
                (CMD_PARAM_TEXT, p)
            }
            ControlCommand::SysEx(data) => (CMD_SYSEX, data),
            ControlCommand::MenuDone { id, pick } => {
                let mut p = Vec::with_capacity(13);
                put_u64(&mut p, id);
                match pick {
                    Some(idx) => {
                        p.push(1);
                        put_u32(&mut p, idx as u32);
                    }
                    None => p.push(0),
                }
                (CMD_MENU_DONE, p)
            }
            ControlCommand::CaptureNotes(on) => (CMD_CAPTURE_NOTES, vec![u8::from(on)]),
            ControlCommand::OpenEditor { parent, scale } => {
                let mut payload = (parent as u64).to_le_bytes().to_vec();
                payload.extend_from_slice(&scale.to_le_bytes());
                (CMD_EDITOR_OPEN, payload)
            }
            ControlCommand::CloseEditor => (CMD_EDITOR_CLOSE, Vec::new()),
            ControlCommand::Shutdown => (CMD_SHUTDOWN, Vec::new()),
        };
        if expects_reply {
            state.pending_since_ms.store(now_ms(), Ordering::Release);
        }
        if let Err(error) = write_frame(&mut stdin, kind, &payload) {
            state.fail(STATUS_CRASHED, STOPPED_CODE, format!("control channel write failed: {error}"));
            break;
        }
        if kind == CMD_SHUTDOWN {
            break;
        }
    }
}

fn control_reader(mut stdout: impl Read, state: Arc<ProcessState>) {
    loop {
        let (kind, payload) = match read_frame(&mut stdout) {
            Ok(frame) => frame,
            Err(error) => {
                if state.audio.header().shutdown.load(Ordering::Acquire) == 0 {
                    state.fail(STATUS_CRASHED, STOPPED_CODE, format!("control channel closed: {error}"));
                }
                break;
            }
        };
        state.last_response_ms.store(now_ms(), Ordering::Release);
        match kind {
            MSG_READY => match decode_metadata(&payload, (OUTPUT_CHANNELS / 2) - 1) {
                Ok(meta) => {
                    state.latency.store(meta.latency, Ordering::Release);
                    state.tail.store(meta.tail, Ordering::Release);
                    if let Ok(mut remote) = state.remote.lock() {
                        remote.params = meta.params;
                        remote.values = meta.values;
                        remote.extra_names = meta.extra_names;
                        remote.help_url = meta.help_url;
                        remote.puts_out_notes = meta.puts_out_notes;
                    }
                    state.status.store(STATUS_RUNNING, Ordering::Release);
                    state.attention.raise();
                }
                Err(error) => {
                    state.fail(STATUS_CRASHED, STOPPED_CODE, error);
                    break;
                }
            },
            MSG_STATE => {
                state.pending_since_ms.store(0, Ordering::Release);
                if let Ok(mut remote) = state.remote.lock() {
                    remote.state = payload.clone();
                }
                if let Ok(mut reply) = state.reply.lock() {
                    *reply = Some(ControlReply::Saved(payload));
                    state.reply_ready.notify_all();
                }
            }
            MSG_PARAM_TEXT => {
                state.pending_since_ms.store(0, Ordering::Release);
                let text = if payload.is_empty() { None } else { Some(String::from_utf8_lossy(&payload).into_owned()) };
                if let Ok(mut reply) = state.reply.lock() {
                    *reply = Some(ControlReply::ParamText(text));
                    state.reply_ready.notify_all();
                }
            }
            MSG_COMPLETE | MSG_REQUEST_FAILED => {
                state.pending_since_ms.store(0, Ordering::Release);
                if let Ok(mut reply) = state.reply.lock() {
                    *reply = Some(if kind == MSG_COMPLETE { ControlReply::Complete } else { ControlReply::Failed });
                    state.reply_ready.notify_all();
                }
            }
            MSG_PARAM_RESULT => {
                let result = match param_bridge::decode_result(&payload) {
                    Ok(result) => result,
                    Err(error) => {
                        state.fail(STATUS_CRASHED, STOPPED_CODE, error);
                        break;
                    }
                };
                if let Ok(mut parameters) = state.parameters.lock()
                    && parameters.complete(&result)
                    && let Some(value) = result.value
                    && let Ok(mut remote) = state.remote.lock()
                    && let Some((_, current)) = remote.values.iter_mut().find(|(id, _)| *id == result.id)
                {
                    let changed = *current != value;
                    *current = value;
                    if changed {
                        parameters.receive(ParamEvent::Value(result.id, value));
                        state.attention.raise();
                    }
                }
            }
            MSG_PARAM_EVENTS => {
                let events = match param_bridge::decode_events(&payload) {
                    Ok(events) => events,
                    Err(error) => {
                        state.fail(STATUS_CRASHED, STOPPED_CODE, error);
                        break;
                    }
                };
                if let Ok(mut parameters) = state.parameters.lock() {
                    for event in events {
                        if parameters.receive(event)
                            && let ParamEvent::Value(id, value) = event
                            && let Ok(mut remote) = state.remote.lock()
                            && let Some((_, current)) = remote.values.iter_mut().find(|(param, _)| *param == id)
                        {
                            *current = value;
                        }
                    }
                    state.attention.raise();
                }
            }
            MSG_AUTOMATION_REQUESTS => {
                if let Ok(ids) = decode_u32_list(&payload)
                    && let Ok(mut remote) = state.remote.lock()
                {
                    remote.automation_requests.extend(ids);
                    state.attention.raise();
                }
            }
            MSG_MENU => {
                if let Ok(menu) = decode_menu(&payload)
                    && let Ok(mut remote) = state.remote.lock()
                {
                    remote.menu = Some(menu);
                    state.attention.raise();
                }
            }
            MSG_NOTES_OUT => {
                if let Ok(notes) = decode_notes_out(&payload)
                    && let Ok(mut remote) = state.remote.lock()
                {
                    remote.notes_out.extend(notes);
                    state.attention.raise();
                }
            }
            MSG_EDITOR_CAPABILITY => {
                if payload.as_slice() != [0] && payload.as_slice() != [1] {
                    state.fail(STATUS_CRASHED, STOPPED_CODE, "invalid plugin editor capability");
                    break;
                }
                if let Ok(mut editor) = state.editor.lock() {
                    editor.supported = payload[0] != 0;
                }
            }
            MSG_EDITOR_OPENED | MSG_EDITOR_RESIZED => {
                let mut input = payload.as_slice();
                let size = take_u32(&mut input).and_then(|w| take_u32(&mut input).map(|h| (w, h)));
                let Ok((width, height)) = size else {
                    state.fail(STATUS_CRASHED, STOPPED_CODE, "invalid plugin editor size");
                    break;
                };
                if width == 0 || height == 0 || !input.is_empty() {
                    state.fail(STATUS_CRASHED, STOPPED_CODE, "invalid plugin editor size");
                    break;
                }
                if let Ok(mut editor) = state.editor.lock() {
                    if kind == MSG_EDITOR_OPENED {
                        editor.pending_opens = editor.pending_opens.saturating_sub(1);
                    }
                    if editor.pending_opens == 0 && editor.status != EditorStatus::Closing {
                        editor.status = EditorStatus::Open;
                        editor.size = Some((width, height));
                    }
                }
                state.attention.raise();
            }
            MSG_EDITOR_CLOSED => {
                if let Ok(mut editor) = state.editor.lock()
                    && editor.status != EditorStatus::Opening
                {
                    editor.status = EditorStatus::Closed;
                    editor.size = None;
                }
                state.attention.raise();
            }
            MSG_EDITOR_FAILED => {
                let mut msg = String::from_utf8_lossy(&payload).into_owned();
                if let Ok(tail) = state.stderr_tail.lock()
                    && !tail.trim().is_empty()
                {
                    let last_line = tail.lines().last().unwrap_or("").trim();
                    if !last_line.is_empty() && !msg.contains(last_line) {
                        msg.push_str(" (worker stderr: ");
                        msg.push_str(last_line);
                        msg.push(')');
                    }
                }
                if let Ok(mut editor) = state.editor.lock() {
                    editor.pending_opens = editor.pending_opens.saturating_sub(1);
                    if editor.pending_opens == 0 {
                        editor.status = EditorStatus::Failed;
                        editor.size = None;
                        editor.error = Some(msg);
                    }
                }
                state.attention.raise();
            }
            MSG_ERROR => {
                state.fail(STATUS_CRASHED, STOPPED_CODE, String::from_utf8_lossy(&payload).into_owned());
                break;
            }
            MSG_HEARTBEAT => {
                if payload.len() >= 8
                    && let Ok(bytes) = payload[..8].try_into()
                {
                    state.worker_rss_kb.store(u64::from_le_bytes(bytes), Ordering::Relaxed);
                }
            }
            _ => {
                state.fail(STATUS_CRASHED, STOPPED_CODE, format!("unsupported plugin control response {kind}"));
                break;
            }
        }
    }
}

fn supervise(mut child: ChildGuard, state: Arc<ProcessState>) {
    let mut next_audio_report = Instant::now() + Duration::from_secs(1);
    let mut reported = (0, 0, 0);
    loop {
        if state.audio.header().shutdown.load(Ordering::Acquire) != 0 {
            let _ = child.0.kill();
            let _ = child.0.wait();
            return;
        }
        if state.stopped.load(Ordering::Acquire) {
            let _ = child.0.kill();
            let _ = child.0.wait();
            return;
        }
        match child.0.try_wait() {
            Ok(Some(status)) => {
                let code = status.code().map(|c| c as u32).unwrap_or(STOPPED_CODE);
                state.fail(
                    STATUS_CRASHED,
                    code,
                    format!("{} worker exited unexpectedly with {status}", state.format.as_str()),
                );
                return;
            }
            Err(error) => {
                state.fail(
                    STATUS_CRASHED,
                    STOPPED_CODE,
                    format!("cannot monitor {} worker: {error}", state.format.as_str()),
                );
                let _ = child.0.kill();
                let _ = child.0.wait();
                return;
            }
            Ok(None) => {}
        }
        if state.status.load(Ordering::Acquire) == STATUS_STARTING
            && state.started.elapsed() > state.config.startup_timeout
        {
            diagnostics::capture(state.worker_pid.load(Ordering::Acquire), state.instance_id, "worker watchdog deadline");
            state.fail(
                STATUS_UNRESPONSIVE,
                STOPPED_CODE,
                format!("{} worker did not initialize before the startup deadline", state.format.as_str()),
            );
            let _ = child.0.kill();
            let _ = child.0.wait();
            return;
        }
        let pending = state.pending_since_ms.load(Ordering::Acquire);
        if pending != 0 && now_ms().saturating_sub(pending) > state.config.control_timeout.as_millis() as u64 {
            diagnostics::capture(state.worker_pid.load(Ordering::Acquire), state.instance_id, "worker watchdog deadline");
            state.fail(
                STATUS_UNRESPONSIVE,
                STOPPED_CODE,
                format!("{} control operation exceeded its deadline", state.format.as_str()),
            );
            let _ = child.0.kill();
            let _ = child.0.wait();
            return;
        }
        if state.status.load(Ordering::Acquire) == STATUS_RUNNING
            && pending == 0
            && now_ms().saturating_sub(state.last_response_ms.load(Ordering::Acquire))
                > state.config.heartbeat_timeout.as_millis() as u64
        {
            diagnostics::capture(state.worker_pid.load(Ordering::Acquire), state.instance_id, "worker watchdog deadline");
            state.fail(
                STATUS_UNRESPONSIVE,
                STOPPED_CODE,
                format!("{} worker heartbeat stopped", state.format.as_str()),
            );
            let _ = child.0.kill();
            let _ = child.0.wait();
            return;
        }
        let header = state.audio.header();
        let audio_timeout_ms = state.config.audio_timeout.as_millis() as u64;
        let audio_stalled = header.slots.iter().any(|slot| {
            slot.state.load(Ordering::Acquire) == PROCESSING
                && now_ms().saturating_sub(slot.submitted_ms.load(Ordering::Relaxed)) > audio_timeout_ms
        });
        if audio_stalled {
            diagnostics::capture(state.worker_pid.load(Ordering::Acquire), state.instance_id, "worker watchdog deadline");
            state.fail(
                STATUS_UNRESPONSIVE,
                STOPPED_CODE,
                format!("{} audio callback exceeded its deadline", state.format.as_str()),
            );
            let _ = child.0.kill();
            let _ = child.0.wait();
            return;
        }
        if Instant::now() >= next_audio_report {
            let current = (
                header.underruns.load(Ordering::Relaxed),
                header.dropped_blocks.load(Ordering::Relaxed),
                header.dropped_events.load(Ordering::Relaxed),
            );
            if current != reported {
                hazelog::event!(
                    hazelog::Level::Warn,
                    "plugin.audio",
                    Some(state.instance_id),
                    None,
                    "{} transport counters: underruns={} dropped_blocks={} dropped_events={}",
                    state.format.as_str(),
                    current.0,
                    current.1,
                    current.2
                );
                reported = current;
            }
            next_audio_report = Instant::now() + Duration::from_secs(1);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ---------------------------------------------------------------------------
// Worker-side scanner and plugin host loops
// ---------------------------------------------------------------------------

fn run_scan_worker(registry: &WorkerRegistry, ipc_out: &mut WorkerIpcOut) -> Result<(), String> {
    let mut args = std::env::args_os().skip(2);
    let format_str =
        args.next().ok_or("missing plugin format for scan")?.into_string().map_err(|_| "plugin format is not UTF-8")?;
    let format = Format::parse(&format_str).ok_or_else(|| format!("unsupported plugin format {format_str}"))?;
    let plugin_path = PathBuf::from(args.next().ok_or("missing plugin path for scan")?);
    let adapter =
        registry.get(format).ok_or_else(|| format!("no worker adapter registered for format {}", format.as_str()))?;
    let descriptors = adapter.scan(&plugin_path)?;
    let payload = encode_descriptors(&descriptors)?;
    write_frame(ipc_out, MSG_SCAN_RESULT, &payload)
}

fn run_plugin_worker(registry: &WorkerRegistry, legacy_clap: bool, ipc_out: &mut WorkerIpcOut) -> Result<(), String> {
    let mut args = std::env::args_os().skip(2);
    let format = if legacy_clap {
        Format::Clap
    } else {
        let fmt_str =
            args.next().ok_or("missing plugin format")?.into_string().map_err(|_| "plugin format is not UTF-8")?;
        Format::parse(&fmt_str).ok_or_else(|| format!("unsupported plugin format {fmt_str}"))?
    };
    let map_path = PathBuf::from(args.next().ok_or("missing shared audio mapping")?);
    let plugin_path = PathBuf::from(args.next().ok_or("missing plugin path")?);
    let id = args.next().ok_or("missing plugin id")?.into_string().map_err(|_| "plugin id is not UTF-8")?;
    let instance_id = args
        .next()
        .ok_or("missing plugin instance id")?
        .into_string()
        .map_err(|_| "plugin instance id is not UTF-8")?
        .parse::<u64>()
        .map_err(|e| e.to_string())?;
    let parent_id = args
        .next()
        .ok_or("missing parent process id")?
        .into_string()
        .map_err(|_| "plugin parent process id is not UTF-8")?
        .parse::<u32>()
        .map_err(|e| e.to_string())?;

    let audio = Arc::new(SharedMemory::open(&map_path)?);
    let _parent_watch = ParentWatch::spawn(parent_id, audio.clone())?;

    let adapter =
        registry.get(format).ok_or_else(|| format!("no worker adapter registered for format {}", format.as_str()))?;
    let WorkerInstance { plugin, mut editor } = adapter.instantiate(&plugin_path, &id)?;

    write_frame(ipc_out, MSG_EDITOR_CAPABILITY, &[u8::from(editor.is_some())])?;
    let uid = plugin.lock().map_err(|_| "plugin is busy")?.desc().uid();
    hazelog::event!(
        hazelog::Level::Info,
        "plugin.process",
        Some(instance_id),
        None,
        "{} worker initialized uid={uid}",
        format.as_str()
    );
    let worker_plugin = plugin.clone();
    let worker_audio = audio.clone();
    let audio_worker = std::thread::Builder::new()
        .name(format!("haze-{}-audio", format.as_str()))
        .spawn(move || audio_loop(worker_plugin, worker_audio))
        .map_err(|e| e.to_string())?;

    send_metadata(&plugin, ipc_out)?;

    let (tx, rx) = mpsc::sync_channel(32);
    let cmd_wake = CmdWake::new();
    let reader_wake = cmd_wake.clone();
    let reader = match std::thread::Builder::new()
        .name(format!("haze-{}-cmd-r", format.as_str()))
        .spawn(move || control_command_reader(std::io::stdin(), tx, reader_wake))
    {
        Ok(r) => r,
        Err(error) => {
            audio.header().shutdown.store(1, Ordering::Release);
            audio.signal_work();
            let _ = audio_worker.join();
            return Err(error.to_string());
        }
    };

    let mut last_heartbeat = Instant::now();
    let mut last_idle = Instant::now();
    let mut last_poll = Instant::now();
    let mut last_editor_tick = Instant::now();
    let mut last_timing = (0u32, 0u32);
    #[cfg(target_os = "linux")]
    let (mut bridge_checks, mut last_bridge_check, mut bridge_attempts) =
        (0, Instant::now(), std::collections::HashMap::new());
    let mut stop = false;
    let mut reader_finished = false;
    let mut loop_result = Ok(());

    while !stop && audio.header().shutdown.load(Ordering::Acquire) == 0 {
        #[cfg(target_os = "linux")]
        if bridge_checks < 3 && (bridge_checks == 0 || last_bridge_check.elapsed() >= Duration::from_secs(10)) {
            supervisor::promote_bridge_threads(&mut bridge_attempts);
            bridge_checks += 1;
            last_bridge_check = Instant::now();
        }
        let editor_is_open = editor.as_ref().is_some_and(|e| e.is_open());
        let interval = if editor_is_open { Duration::from_millis(16) } else { Duration::from_millis(100) };
        if editor_is_open && cmd_wake.is_win32() {
            // Drain any already-queued Win32 messages before MsgWaitForMultipleObjects,
            // since QS_ALLINPUT only wakes for messages newly queued since the last PeekMessage.
            editor::pump_events();
            cmd_wake.wait_or_win32_message(interval);
            editor::pump_events();
            while !stop {
                match rx.try_recv() {
                    Ok((kind, payload)) => {
                        match handle_command(
                            &plugin,
                            &audio,
                            &mut editor,
                            ipc_out,
                            (kind, &payload),
                            instance_id,
                            Duration::from_secs(5),
                        ) {
                            Ok(done) => {
                                stop = done;
                                reader_finished = done;
                            }
                            Err(error) => {
                                loop_result = Err(error);
                                stop = true;
                                break;
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        stop = true;
                        reader_finished = true;
                        break;
                    }
                }
            }
            if loop_result.is_err() {
                break;
            }
        } else if cmd_wake.is_unix_poll() {
            // On Linux/Unix, park in a single `poll(2)` across the command wake pipe and all
            // plugin-registered X11/GUI FDs + timers (`host::runloop`). Every X11 input event,
            // JUCE MessageManager event, timer, and host IPC command wakes in 0 ms with ~0% idle CPU.
            #[cfg(all(unix, not(target_os = "macos")))]
            let woke = {
                crate::runloop::dispatch();
                crate::runloop::wait_and_dispatch(cmd_wake.read_fd(), interval)
            };
            #[cfg(not(all(unix, not(target_os = "macos"))))]
            let woke = false;
            if woke {
                cmd_wake.drain();
            }
            while !stop {
                match rx.try_recv() {
                    Ok((kind, payload)) => {
                        match handle_command(
                            &plugin,
                            &audio,
                            &mut editor,
                            ipc_out,
                            (kind, &payload),
                            instance_id,
                            Duration::from_secs(5),
                        ) {
                            Ok(done) => {
                                stop = done;
                                reader_finished = done;
                            }
                            Err(error) => {
                                loop_result = Err(error);
                                stop = true;
                                break;
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        stop = true;
                        reader_finished = true;
                        break;
                    }
                }
            }
            if loop_result.is_err() {
                break;
            }
        } else {
            match rx.recv_timeout(interval) {
                Ok((kind, payload)) => {
                    match handle_command(
                        &plugin,
                        &audio,
                        &mut editor,
                        ipc_out,
                        (kind, &payload),
                        instance_id,
                        Duration::from_secs(5),
                    ) {
                        Ok(done) => {
                            stop = done;
                            reader_finished = done;
                        }
                        Err(error) => {
                            loop_result = Err(error);
                            break;
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    stop = true;
                    reader_finished = true;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }

        if let Some(gui) = editor.as_mut() {
            editor::pump_events();
            // Never starve `gui.tick()` while audio is streaming: CLAP's `GuiProxy` is lock-free
            // and `GenericWorkerEditor::tick` uses `try_lock`, so it never blocks the audio thread.
            if last_editor_tick.elapsed() >= Duration::from_millis(16) {
                last_editor_tick = Instant::now();
                match gui.tick() {
                    Ok(Some(EditorUpdate::Resize(width, height))) => {
                        write_editor_size(ipc_out, MSG_EDITOR_RESIZED, width, height)?;
                    }
                    Ok(Some(EditorUpdate::Closed)) => {
                        write_frame(ipc_out, MSG_EDITOR_CLOSED, &[])?;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        write_frame(ipc_out, MSG_EDITOR_FAILED, error.as_bytes())?;
                    }
                }
            }
        }

        let mut timing_changed = false;
        let mut param_events = Vec::new();
        let mut automation_requests = Vec::new();
        let mut menu_out = None;
        let mut notes_out = Vec::new();
        let idle_interval = if editor_is_open { Duration::from_millis(50) } else { Duration::from_millis(200) };
        let do_idle = last_idle.elapsed() >= idle_interval;
        let do_poll = editor_is_open && last_poll.elapsed() >= Duration::from_millis(16);
        if (do_idle || do_poll)
            && let Ok(mut p) = plugin.try_lock()
        {
            last_poll = Instant::now();
            if do_idle {
                if !editor.as_ref().is_some_and(|gui| gui.is_open() && gui.handles_idle()) {
                    p.idle();
                }
                last_idle = Instant::now();
            }
            param_events = p.take_param_events();
            automation_requests = p.take_automation_requests();
            menu_out = p.take_menu();
            notes_out = p.take_notes_out();
            let timing = (p.latency(), p.tail());
            timing_changed = timing != last_timing;
            last_timing = timing;
            if let Some(code) = p.stopped() {
                loop_result = write_frame(ipc_out, MSG_ERROR, format!("plugin stopped with code {code:#x}").as_bytes());
                break;
            }
        }

        for events in param_events.chunks(param_bridge::EVENT_BATCH_SIZE) {
            write_frame(ipc_out, MSG_PARAM_EVENTS, &param_bridge::encode_events(events))?;
        }
        if !automation_requests.is_empty() {
            write_frame(ipc_out, MSG_AUTOMATION_REQUESTS, &encode_u32_list(&automation_requests))?;
        }
        if let Some(menu) = menu_out
            && let Ok(encoded) = encode_menu(&menu)
        {
            write_frame(ipc_out, MSG_MENU, &encoded)?;
        }
        if !notes_out.is_empty() {
            write_frame(ipc_out, MSG_NOTES_OUT, &encode_notes_out(&notes_out))?;
        }
        if timing_changed {
            send_metadata(&plugin, ipc_out)?;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        crate::runloop::dispatch();

        if last_heartbeat.elapsed() >= Duration::from_millis(200) {
            let rss = current_rss_kb().to_le_bytes();
            let _ = write_frame(ipc_out, MSG_HEARTBEAT, &rss);
            last_heartbeat = Instant::now();
        }
    }

    if let Some(gui) = editor.as_mut() {
        let _ = gui.close();
    }
    drop(editor);
    audio.header().shutdown.store(1, Ordering::Release);
    audio.signal_work();
    let reader_result = if reader_finished {
        reader.join().map_err(|_| "plugin command reader thread panicked".to_string())
    } else {
        drop(reader);
        Ok(())
    };
    let audio_result = audio_worker.join().map_err(|_| "plugin audio thread panicked".to_string());
    drop(plugin);
    loop_result?;
    reader_result?;
    audio_result?;
    Ok(())
}

#[derive(Clone)]
struct CmdWake {
    #[cfg(windows)]
    handle: Option<Arc<Win32Event>>,
    #[cfg(all(unix, not(target_os = "macos")))]
    pipe: Option<Arc<UnixWakePipe>>,
}

#[cfg(all(unix, not(target_os = "macos")))]
struct UnixWakePipe {
    rx: std::os::fd::OwnedFd,
    tx: std::os::fd::OwnedFd,
}

#[cfg(windows)]
struct Win32Event(*mut c_void);

#[cfg(windows)]
// SAFETY: Win32 event handles are thread-safe kernel objects.
unsafe impl Send for Win32Event {}
#[cfg(windows)]
// SAFETY: Win32 event handles are thread-safe kernel objects.
unsafe impl Sync for Win32Event {}

#[cfg(windows)]
impl Drop for Win32Event {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

impl CmdWake {
    fn new() -> Self {
        #[cfg(windows)]
        {
            let h = unsafe {
                windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 0, 0, std::ptr::null())
            };
            Self { handle: (!h.is_null()).then(|| Arc::new(Win32Event(h))) }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use std::os::fd::FromRawFd;
            let mut fds = [0i32; 2];
            // SAFETY: pipe2 writes two fresh file descriptors into `fds`.
            let pipe = if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) } == 0 {
                // SAFETY: both descriptors are newly created and owned here.
                let (rx, tx) =
                    unsafe { (std::os::fd::OwnedFd::from_raw_fd(fds[0]), std::os::fd::OwnedFd::from_raw_fd(fds[1])) };
                Some(Arc::new(UnixWakePipe { rx, tx }))
            } else {
                None
            };
            Self { pipe }
        }
        #[cfg(target_os = "macos")]
        {
            Self {}
        }
    }

    fn is_win32(&self) -> bool {
        #[cfg(windows)]
        {
            self.handle.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn is_unix_poll(&self) -> bool {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            self.pipe.is_some()
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            false
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn read_fd(&self) -> Option<i32> {
        use std::os::fd::AsRawFd;
        self.pipe.as_ref().map(|p| p.rx.as_raw_fd())
    }

    fn drain(&self) {
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(p) = &self.pipe {
            use std::os::fd::AsRawFd;
            let mut buf = [0u8; 64];
            // SAFETY: reads into a valid buffer from our own non-blocking pipe.
            while unsafe { libc::read(p.rx.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
        }
    }

    fn signal(&self) {
        #[cfg(windows)]
        if let Some(ev) = &self.handle {
            unsafe {
                windows_sys::Win32::System::Threading::SetEvent(ev.0);
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(p) = &self.pipe {
            use std::os::fd::AsRawFd;
            // SAFETY: writes 1 byte into our own non-blocking wake pipe.
            let _ = unsafe { libc::write(p.tx.as_raw_fd(), [1u8].as_ptr().cast(), 1) };
        }
    }

    /// On Windows, parks the worker GUI thread using `MsgWaitForMultipleObjects` so any Win32
    /// input/paint/sync message for the cross-process embedded editor wakes immediately (0 ms)
    /// instead of stalling the host's attached input queue for the full `recv_timeout` interval.
    fn wait_or_win32_message(&self, timeout: Duration) {
        #[cfg(windows)]
        if let Some(ev) = &self.handle {
            let ms = timeout.as_millis().min(u32::MAX as u128) as u32;
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::MsgWaitForMultipleObjects(
                    1,
                    &ev.0,
                    0,
                    ms,
                    windows_sys::Win32::UI::WindowsAndMessaging::QS_ALLINPUT,
                );
            }
        }
        #[cfg(not(windows))]
        {
            let _ = timeout;
        }
    }
}

fn control_command_reader(mut stdin: impl Read, tx: SyncSender<(u16, Vec<u8>)>, wake: CmdWake) {
    while let Ok((kind, payload)) = read_frame(&mut stdin) {
        let sent = tx.send((kind, payload)).is_ok();
        wake.signal();
        if !sent || kind == CMD_SHUTDOWN {
            return;
        }
    }
    let _ = tx.send((CMD_SHUTDOWN, Vec::new()));
    wake.signal();
}

fn wait_audio_idle(audio: &SharedMemory, timeout: Duration) -> Result<(), String> {
    let header = audio.header();
    let deadline = Instant::now() + timeout;
    while header.slots.iter().any(|slot| matches!(slot.state.load(Ordering::Acquire), READY | PROCESSING | WRITING)) {
        if header.shutdown.load(Ordering::Acquire) != 0 || Instant::now() >= deadline {
            return Err("plugin audio did not drain before the control operation".into());
        }
        std::thread::sleep(Duration::from_micros(100));
    }
    Ok(())
}

fn apply_pending_params(plugin: &mut dyn HostPlugin, payload: &[u8]) -> Result<(), String> {
    let mut input = payload;
    let mut count = 0;
    while !input.is_empty() {
        count += 1;
        if count > MAX_EVENTS {
            return Err("too many pending plugin parameters".into());
        }
        let id = take_u32(&mut input)?;
        let value = take_f64(&mut input)?;
        if plugin.desc().is_effect() {
            plugin.param_fx(0, id, value);
        } else {
            plugin.param(0, id, value);
        }
    }
    plugin.flush_pending();
    Ok(())
}

fn write_editor_size(ipc_out: &mut WorkerIpcOut, kind: u16, width: u32, height: u32) -> Result<(), String> {
    let mut payload = width.to_le_bytes().to_vec();
    payload.extend_from_slice(&height.to_le_bytes());
    write_frame(ipc_out, kind, &payload)
}

fn handle_command(
    plugin: &SharedPlugin,
    audio: &SharedMemory,
    editor: &mut Option<Box<dyn WorkerEditor>>,
    ipc_out: &mut WorkerIpcOut,
    command: (u16, &[u8]),
    instance_id: u64,
    audio_timeout: Duration,
) -> Result<bool, String> {
    let (kind, payload) = command;
    match kind {
        CMD_ACTIVATE => {
            wait_audio_idle(audio, audio_timeout)?;
            let mut input = payload;
            let rate = take_u32(&mut input)?;
            let started = Instant::now();
            let ok = plugin.lock().map_err(|_| "plugin is busy")?.activate(rate);
            hazelog::event!(
                hazelog::Level::Info,
                "plugin.lifecycle",
                Some(instance_id),
                None,
                "activate success={ok} rate={rate} duration_us={}",
                started.elapsed().as_micros()
            );
            if ok {
                send_metadata(plugin, ipc_out)?;
            }
            write_frame(ipc_out, if ok { MSG_COMPLETE } else { MSG_REQUEST_FAILED }, &[])?;
        }
        CMD_LOAD_STATE => {
            wait_audio_idle(audio, audio_timeout)?;
            let ok = plugin.lock().map_err(|_| "plugin is busy")?.load_state(payload);
            write_frame(ipc_out, if ok { MSG_COMPLETE } else { MSG_REQUEST_FAILED }, &[])?;
        }
        CMD_SAVE_STATE => {
            wait_audio_idle(audio, audio_timeout)?;
            let mut plugin = plugin.lock().map_err(|_| "plugin is busy")?;
            apply_pending_params(&mut *plugin, payload)?;
            if let Some(state) = plugin.save_state() {
                write_frame(ipc_out, MSG_STATE, &state)?;
            } else {
                write_frame(ipc_out, MSG_REQUEST_FAILED, &[])?;
            }
        }
        CMD_FLUSH_PARAMS => {
            wait_audio_idle(audio, audio_timeout)?;
            let mut plugin = plugin.lock().map_err(|_| "plugin is busy")?;
            apply_pending_params(&mut *plugin, payload)?;
            write_frame(ipc_out, MSG_COMPLETE, &[])?;
        }
        CMD_RENDER_MODE => {
            wait_audio_idle(audio, audio_timeout)?;
            let [offline, high_quality] = payload else { return Err("invalid plugin render mode".into()) };
            let mode = if *offline == 0 {
                engine::RenderMode::Live
            } else {
                engine::RenderMode::Offline { high_quality: *high_quality != 0 }
            };
            plugin.lock().map_err(|_| "plugin is busy")?.set_plugin_render_mode(mode);
            send_metadata(plugin, ipc_out)?;
            write_frame(ipc_out, MSG_COMPLETE, &[])?;
        }
        CMD_SET_PARAM => {
            let (request, id, value, pending) = param_bridge::decode_request(payload)?;
            let mut plugin = plugin.lock().map_err(|_| "plugin is busy")?;
            apply_pending_params(&mut *plugin, pending)?;
            let accepted = plugin.set_param(id, value);
            if accepted {
                plugin.flush_pending();
            }
            let value = plugin.param_value(id).filter(|v| v.is_finite() && (0.0..=1.0).contains(v));
            let result = ParamResult { request, id, accepted, value };
            write_frame(ipc_out, MSG_PARAM_RESULT, &param_bridge::encode_result(&result))?;
        }
        CMD_PARAM_TEXT => {
            let mut input = payload;
            let id = take_u32(&mut input)?;
            let value = take_f64(&mut input)?;
            // Never block the worker's real-time audio thread just to format a UI hint string.
            let text = plugin.try_lock().ok().and_then(|p| p.param_text(id, value));
            write_frame(ipc_out, MSG_PARAM_TEXT, text.as_deref().unwrap_or("").as_bytes())?;
        }
        CMD_SYSEX => {
            let ok = plugin.lock().map_err(|_| "plugin is busy")?.send_sysex(payload);
            write_frame(ipc_out, if ok { MSG_COMPLETE } else { MSG_REQUEST_FAILED }, &[])?;
        }
        CMD_MENU_DONE => {
            let mut input = payload;
            let id = take_u64(&mut input)?;
            let has_pick = take_u8(&mut input)? != 0;
            let pick = if has_pick { Some(take_u32(&mut input)? as usize) } else { None };
            if let Ok(mut p) = plugin.lock() {
                p.menu_done(id, pick);
            }
        }
        CMD_CAPTURE_NOTES => {
            let on = payload.first().copied().unwrap_or(0) != 0;
            if let Ok(mut p) = plugin.lock() {
                p.capture_notes(on);
            }
        }
        CMD_EDITOR_OPEN => {
            let result = (|| {
                if payload.len() != 12 {
                    return Err("Invalid plugin editor request".to_string());
                }
                let parent = u64::from_le_bytes(payload[..8].try_into().map_err(|_| "Invalid parent")?);
                let parent = usize::try_from(parent).map_err(|_| "Parent handle does not fit this platform")?;
                let scale = f32::from_le_bytes(payload[8..].try_into().map_err(|_| "Invalid scale")?);
                editor.as_mut().ok_or("No isolated plugin editor")?.open(parent as *mut c_void, scale)
            })();
            match result {
                Ok((width, height)) => write_editor_size(ipc_out, MSG_EDITOR_OPENED, width, height)?,
                Err(error) => write_frame(ipc_out, MSG_EDITOR_FAILED, error.as_bytes())?,
            }
        }
        CMD_EDITOR_CLOSE => {
            let result = editor.as_mut().map_or(Ok(()), |e| e.close());
            match result {
                Ok(()) => write_frame(ipc_out, MSG_EDITOR_CLOSED, &[])?,
                Err(error) => write_frame(ipc_out, MSG_EDITOR_FAILED, error.as_bytes())?,
            }
        }
        CMD_SHUTDOWN => return Ok(true),
        _ => return Err(format!("unsupported plugin control command {kind}")),
    }
    Ok(false)
}

fn send_metadata(plugin: &SharedPlugin, ipc_out: &mut WorkerIpcOut) -> Result<(), String> {
    let p = plugin.lock().map_err(|_| "plugin is busy")?;
    let latency = p.latency();
    let tail = p.tail();
    let puts_out_notes = p.puts_out_notes();
    let help_url = p.help_url();
    let names = p.extra_output_names();
    let params: Vec<(ParamInfo, f64)> = (0..p.param_count())
        .filter_map(|index| {
            let info = p.param_info(index)?;
            let val = p.param_value(info.id).unwrap_or(info.default);
            Some((info, val))
        })
        .collect();
    let bytes = encode_metadata(latency, tail, puts_out_notes, help_url.as_deref(), &params, &names)?;
    write_frame(ipc_out, MSG_READY, &bytes)
}

fn find_ready_slot(audio: &SharedMemory) -> Option<usize> {
    let header = audio.header();
    let mut candidate = None;
    let mut smallest = u64::MAX;
    for (index, slot) in header.slots.iter().enumerate() {
        if slot.state.load(Ordering::Acquire) == READY {
            let sequence = unsafe { audio.data(index).sequence };
            if sequence < smallest {
                smallest = sequence;
                candidate = Some(index);
            }
        }
    }
    candidate
}

fn audio_loop(plugin: SharedPlugin, audio: Arc<SharedMemory>) {
    let mut extra = vec![0.0f32; (OUTPUT_CHANNELS - 2) * MAX_FRAMES];
    let _audio_scope = AudioScope::enter();
    promote_audio_thread();
    let header = audio.header();
    let mut last_work = Instant::now() - Duration::from_secs(1);
    let mut reset_pending = false;

    while header.shutdown.load(Ordering::Acquire) == 0 {
        let Some(index) = find_ready_slot(&audio) else {
            let seq = header.work_seq.load(Ordering::Acquire);
            header.worker_waiting.store(1, Ordering::SeqCst);
            // Re-check after advertising worker_waiting to close the lost-wakeup window.
            if find_ready_slot(&audio).is_none() && header.shutdown.load(Ordering::Acquire) == 0 {
                let timeout_ms = if last_work.elapsed() < Duration::from_millis(100) { 2 } else { 5 };
                audio.wait_work(seq, timeout_ms);
            }
            header.worker_waiting.store(0, Ordering::Release);
            continue;
        };

        let slot = &header.slots[index];
        if slot.state.compare_exchange(READY, PROCESSING, Ordering::Acquire, Ordering::Relaxed).is_err() {
            continue;
        }
        last_work = Instant::now();
        let submitted_us = slot.submitted_us.load(Ordering::Relaxed);
        let start_us = monotonic_us();
        if submitted_us > 0 {
            let wakeup_us = start_us.saturating_sub(submitted_us);
            header.wakeup_us_total.fetch_add(wakeup_us, Ordering::Relaxed);
            header.max_wakeup_us.fetch_max(wakeup_us, Ordering::Relaxed);
        }
        let block_start = Instant::now();
        // SAFETY: READY -> PROCESSING grants worker exclusive access to this slot.
        let data = unsafe { &mut *audio.data_ptr(index) };
        data.output_valid = 0;
        let processor = match plugin.try_lock() {
            Ok(processor) => Some(processor),
            Err(std::sync::TryLockError::WouldBlock) => None,
            // The instance may be partially modified after a panic. Stop the
            // worker so the supervisor can report and recover it.
            Err(std::sync::TryLockError::Poisoned(_)) => std::process::exit(2),
        };
        if let Some(mut p) = processor {
            if reset_pending {
                if data.effect != 0 {
                    p.reset_fx();
                } else {
                    p.reset();
                }
                reset_pending = false;
            }
            if data.transport_valid != 0 {
                let info = TransportInfo::from(data.transport);
                if data.effect != 0 {
                    p.transport_fx(&info);
                } else {
                    p.transport(&info);
                }
            }
            for ev in &data.events[..data.event_count.min(MAX_EVENTS as u32) as usize] {
                apply_event(&mut *p, *ev, data.effect != 0);
            }
            let frames = data.frames.min(MAX_FRAMES as u32) as usize;
            let (input, output) = (&data.input, &mut data.output);
            let (out_left, remaining) = output.split_at_mut(1);
            let (out_right, _) = remaining.split_at_mut(1);
            let (out_left, out_right) = (&mut out_left[0][..frames], &mut out_right[0][..frames]);
            if data.effect != 0 {
                out_left.copy_from_slice(&input[0][..frames]);
                out_right.copy_from_slice(&input[1][..frames]);
                p.process_fx_keyed(data.rate, out_left, out_right, (&input[2][..frames], &input[3][..frames]));
            } else {
                out_left.fill(0.0);
                out_right.fill(0.0);
                extra[..(OUTPUT_CHANNELS - 2) * frames].fill(0.0);
                p.process_extra(data.rate, out_left, out_right, &mut extra[..(OUTPUT_CHANNELS - 2) * frames]);
                let buses = p.extra_outputs().min((OUTPUT_CHANNELS / 2) - 1);
                data.extra_outputs = buses as u32;
                for bus in 0..buses {
                    let from = 2 * bus * frames;
                    data.output[2 + 2 * bus][..frames].copy_from_slice(&extra[from..from + frames]);
                    data.output[3 + 2 * bus][..frames].copy_from_slice(&extra[from + frames..from + 2 * frames]);
                }
            }
            header.active_voices.store(p.voices().min(u32::MAX as usize) as u32, Ordering::Relaxed);
            data.output_valid = 1;
        } else {
            // Control or editor code owns the instance. Never block the audio
            // worker, and reset before the next block so a lost note-off cannot stick.
            reset_pending = true;
            header.dropped_blocks.fetch_add(1, Ordering::Relaxed);
        }
        let elapsed_us = block_start.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
        let done_us = monotonic_us();
        if submitted_us > 0 {
            let turnaround_us = done_us.saturating_sub(submitted_us);
            header.turnaround_us_total.fetch_add(turnaround_us, Ordering::Relaxed);
            header.max_turnaround_us.fetch_max(turnaround_us, Ordering::Relaxed);
        }
        header.processed_blocks.fetch_add(1, Ordering::Relaxed);
        header.process_time_us_total.fetch_add(elapsed_us, Ordering::Relaxed);
        header.max_process_time_us.fetch_max(elapsed_us, Ordering::Relaxed);
        slot.state.store(DONE, Ordering::Release);
    }
}

#[cfg(test)]
mod tests;
