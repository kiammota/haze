// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Out-of-process hosting for third-party CLAP plugins. Control calls run on the helper's main thread; audio is sent
//! through bounded shared-memory slots and is never awaited by Haze's audio callback.

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use engine::{parallel::AudioScope, ChannelLevels, HostedEffect, Instrument, NoteLevels, TransportInfo};
use host::{Descriptor, Library as HostLibrary, ParamInfo, Plugin as HostPlugin, SharedPlugin};
use memmap2::{MmapMut, MmapOptions};

mod param_bridge;
use param_bridge::{ParamBridge, ParamResult};
use crate::native_editor::{EditorUpdate, GuiProxy};

const MAGIC: [u8; 8] = *b"HZCLAP01";
const VERSION: u32 = 2;
const CONTROL_MAGIC: [u8; 4] = *b"HZCP";
const CONTROL_VERSION: u16 = 3;
const MAX_CONTROL_BYTES: usize = 64 * 1024 * 1024;
const MAX_FRAMES: usize = 1024;
const MAX_EVENTS: usize = 256;
const INPUT_CHANNELS: usize = 4;
const OUTPUT_CHANNELS: usize = 16;
const SLOT_COUNT: usize = 8;
const BASE_PIPELINE_DELAY: u32 = 512;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(60);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(30);
const AUDIO_TIMEOUT: Duration = Duration::from_secs(5);
pub const STOPPED_CODE: u32 = 0x4843_0001;
const EMPTY: u32 = 0;
const READY: u32 = 1;
const PROCESSING: u32 = 2;
const DONE: u32 = 3;
const WRITING: u32 = 4;

const CMD_ACTIVATE: u16 = 1;
const CMD_LOAD_STATE: u16 = 2;
const CMD_SAVE_STATE: u16 = 3;
const CMD_SET_PARAM: u16 = 4;
const CMD_SHUTDOWN: u16 = 5;
const CMD_FLUSH_PARAMS: u16 = 6;
const CMD_RENDER_MODE: u16 = 7;
const CMD_EDITOR_OPEN: u16 = 8;
const CMD_EDITOR_CLOSE: u16 = 9;
const MSG_READY: u16 = 101;
const MSG_STATE: u16 = 103;
const MSG_ERROR: u16 = 104;
const MSG_HEARTBEAT: u16 = 105;
const MSG_COMPLETE: u16 = 106;
const MSG_REQUEST_FAILED: u16 = 107;
const MSG_PARAM_RESULT: u16 = 108;
const MSG_PARAM_EVENTS: u16 = 109;
const MSG_EDITOR_CAPABILITY: u16 = 110;
const MSG_EDITOR_OPENED: u16 = 111;
const MSG_EDITOR_CLOSED: u16 = 112;
const MSG_EDITOR_RESIZED: u16 = 113;
const MSG_EDITOR_FAILED: u16 = 114;

static NEXT_MAP: AtomicU64 = AtomicU64::new(1);
static NEXT_INSTANCE: AtomicU64 = AtomicU64::new(1);

/// A library whose instances are created in a helper process.
pub struct IsolatedLibrary {
    path: PathBuf,
    plugins: Vec<Descriptor>,
}

impl IsolatedLibrary {
    pub fn new(path: PathBuf, plugins: Vec<Descriptor>) -> IsolatedLibrary {
        IsolatedLibrary { path, plugins }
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
        let desc = self.plugins.iter().find(|p| p.id == id).cloned().ok_or_else(|| format!("no CLAP plugin {id}"))?;
        let control = ProcessControl::spawn(&self.path, id, &desc).map_err(|error| {
            hazelog::event!(
                hazelog::Level::Error,
                "plugin.process",
                None,
                None,
                "failed to start CLAP helper uid={}: {error}",
                desc.uid()
            );
            error
        })?;
        let plugin = IsolatedPlugin::new(desc, control);
        Ok(Arc::new(Mutex::new(plugin)))
    }
}

#[repr(C)]
struct SharedHeader {
    magic: [u8; 8],
    version: u32,
    shutdown: AtomicU32,
    dropped_blocks: AtomicU32,
    underruns: AtomicU32,
    dropped_events: AtomicU32,
    slots: [AudioSlot; SLOT_COUNT],
}

#[repr(C, align(64))]
struct AudioSlot {
    state: AtomicU32,
    submitted_ms: AtomicU64,
    data: UnsafeCell<SlotData>,
}

#[repr(C)]
struct SlotData {
    sequence: u64,
    frame: u64,
    frames: u32,
    rate: u32,
    effect: u32,
    event_count: u32,
    extra_outputs: u32,
    transport_valid: u32,
    transport: WireTransport,
    events: [WireEvent; MAX_EVENTS],
    input: [[f32; MAX_FRAMES]; INPUT_CHANNELS],
    output: [[f32; MAX_FRAMES]; OUTPUT_CHANNELS],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WireEvent {
    kind: u32,
    offset: u32,
    a: u32,
    b: u32,
    flags: u32,
    bytes: [u8; 4],
    values: [f64; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WireTransport {
    flags: u32,
    frame: u64,
    tempo: f64,
    beats: f64,
    bar_start: f64,
    bar: i32,
    numerator: u16,
    denominator: u16,
    loop_start: f64,
    loop_end: f64,
}

// SAFETY: the atomic slot state grants exclusive ownership of SlotData: the host writes EMPTY slots, the helper reads
// READY slots and writes PROCESSING slots, and the host reads DONE slots before returning them to EMPTY.
unsafe impl Sync for AudioSlot {}
// SAFETY: fields are either atomics or are accessed only while the slot state grants exclusive ownership as above.
unsafe impl Sync for SharedHeader {}

struct SharedMemory {
    map: Option<MmapMut>,
    file: Option<File>,
    path: PathBuf,
}

// SAFETY: `map` is only accessed through the shared slot-state protocol; the file and path are immutable after setup.
unsafe impl Send for SharedMemory {}
// SAFETY: see `Send`; all concurrent payload access follows the process-shared atomic state protocol.
unsafe impl Sync for SharedMemory {}

impl SharedMemory {
    fn create() -> Result<SharedMemory, String> {
        let (path, file) = create_map_file()?;
        file.set_len(std::mem::size_of::<SharedHeader>() as u64).map_err(|e| e.to_string())?;
        let mut map = unsafe { MmapOptions::new().len(std::mem::size_of::<SharedHeader>()).map_mut(&file) }
            .map_err(|e| e.to_string())?;
        map.fill(0);
        let header = map.as_mut_ptr().cast::<SharedHeader>();
        unsafe {
            std::ptr::addr_of_mut!((*header).magic).write(MAGIC);
            std::ptr::addr_of_mut!((*header).version).write(VERSION);
            std::ptr::addr_of_mut!((*header).shutdown).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).dropped_blocks).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).underruns).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).dropped_events).write(AtomicU32::new(0));
            for slot in 0..SLOT_COUNT {
                std::ptr::addr_of_mut!((*header).slots[slot].state).write(AtomicU32::new(EMPTY));
                std::ptr::addr_of_mut!((*header).slots[slot].submitted_ms).write(AtomicU64::new(0));
            }
        }
        Ok(SharedMemory { map: Some(map), file: Some(file), path })
    }

    fn open(path: &Path) -> Result<SharedMemory, String> {
        let file = OpenOptions::new().read(true).write(true).open(path).map_err(|e| e.to_string())?;
        let len = std::mem::size_of::<SharedHeader>();
        if file.metadata().map_err(|e| e.to_string())?.len() < len as u64 {
            return Err("shared audio mapping is truncated".into());
        }
        let map = unsafe { MmapOptions::new().len(len).map_mut(&file) }.map_err(|e| e.to_string())?;
        let shared = SharedMemory { map: Some(map), file: Some(file), path: path.to_path_buf() };
        let header = shared.header();
        if header.magic != MAGIC || header.version != VERSION {
            return Err("unsupported shared audio protocol".into());
        }
        Ok(shared)
    }

    fn header(&self) -> &SharedHeader {
        unsafe { &*self.map.as_ref().expect("mapped audio").as_ptr().cast::<SharedHeader>() }
    }

    unsafe fn data(&self, slot: usize) -> &SlotData {
        unsafe { &*self.header().slots[slot].data.get() }
    }

    fn data_ptr(&self, slot: usize) -> *mut SlotData {
        self.header().slots[slot].data.get()
    }
}

impl Drop for SharedMemory {
    fn drop(&mut self) {
        drop(self.map.take());
        drop(self.file.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

fn create_map_file() -> Result<(PathBuf, File), String> {
    for _ in 0..16 {
        let id = NEXT_MAP.fetch_add(1, Ordering::Relaxed);
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let path = std::env::temp_dir().join(format!("haze-clap-{}-{nonce}-{id}.map", std::process::id()));
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("cannot create shared audio mapping: {e}")),
        }
    }
    Err("could not allocate a unique shared audio mapping".into())
}

enum ControlCommand {
    Activate(u32),
    LoadState(Vec<u8>),
    SaveState(Vec<(u32, f64)>),
    FlushParams(Vec<(u32, f64)>),
    RenderMode(engine::RenderMode),
    SetParam { request: u64, id: u32, value: f64, pending: Vec<(u32, f64)> },
    OpenEditor { parent: usize, scale: f32 },
    CloseEditor,
    Shutdown,
}

#[derive(Clone)]
struct RemoteState {
    params: Vec<ParamInfo>,
    values: Vec<(u32, f64)>,
    extra_names: Vec<String>,
    state: Vec<u8>,
    error: Option<String>,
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

struct ProcessState {
    audio: Arc<SharedMemory>,
    remote: Mutex<RemoteState>,
    parameters: Mutex<ParamBridge>,
    editor: Mutex<RemoteEditor>,
    status: AtomicU8,
    stopped: AtomicBool,
    pending_since_ms: AtomicU64,
    last_response_ms: AtomicU64,
    /// Serialize synchronous control requests and deliver their replies from the reader thread.
    request_lock: Mutex<()>,
    reply: Mutex<Option<ControlReply>>,
    reply_ready: Condvar,
    latency: AtomicU32,
    tail: AtomicU32,
    instance_id: u64,
    started: Instant,
}

enum ControlReply {
    Saved(Vec<u8>),
    Complete,
    Failed,
}

impl ProcessState {
    fn fail(&self, message: impl Into<String>) {
        if self.stopped.swap(true, Ordering::AcqRel) {
            return;
        }
        let message = message.into();
        if let Ok(mut remote) = self.remote.lock() {
            remote.error = Some(message.clone());
        }
        self.reply_ready.notify_all();
        hazelog::event!(
            hazelog::Level::Error,
            "plugin.process",
            Some(self.instance_id),
            None,
            "CLAP helper stopped: {message}"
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
    fn spawn(path: &Path, id: &str, desc: &Descriptor) -> Result<ProcessControl, String> {
        let audio = Arc::new(SharedMemory::create()?);
        let exe = std::env::current_exe().map_err(|e| format!("cannot locate Haze helper executable: {e}"))?;
        let instance_id = NEXT_INSTANCE.fetch_add(1, Ordering::Relaxed);
        let mut child = Command::new(exe)
            .arg("--haze-clap-worker")
            .arg(&audio.path)
            .arg(path)
            .arg(id)
            .arg(instance_id.to_string())
            .arg(std::process::id().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start CLAP helper for {}: {e}", desc.name))?;
        let stdin = match child.stdin.take() {
            Some(stdin) => stdin,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("CLAP helper stdin was not available".into());
            }
        };
        let stdout = match child.stdout.take() {
            Some(stdout) => stdout,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("CLAP helper stdout was not available".into());
            }
        };
        let state = Arc::new(ProcessState {
            audio,
            remote: Mutex::new(RemoteState {
                params: Vec::new(),
                values: Vec::new(),
                extra_names: Vec::new(),
                state: Vec::new(),
                error: None,
            }),
            parameters: Mutex::new(ParamBridge::default()),
            editor: Mutex::new(RemoteEditor::default()),
            status: AtomicU8::new(0),
            stopped: AtomicBool::new(false),
            pending_since_ms: AtomicU64::new(0),
            last_response_ms: AtomicU64::new(now_ms()),
            request_lock: Mutex::new(()),
            reply: Mutex::new(None),
            reply_ready: Condvar::new(),
            latency: AtomicU32::new(0),
            tail: AtomicU32::new(0),
            instance_id,
            started: Instant::now(),
        });
        hazelog::event!(
            hazelog::Level::Info,
            "plugin.process",
            Some(state.instance_id),
            None,
            "starting CLAP helper uid={}",
            desc.uid()
        );
        let (tx, rx) = mpsc::sync_channel(64);
        let writer_state = state.clone();
        let writer = match std::thread::Builder::new()
            .name("haze-clap-control-write".into())
            .spawn(move || control_writer(stdin, rx, writer_state))
        {
            Ok(writer) => writer,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.to_string());
            }
        };
        let reader_state = state.clone();
        let reader = match std::thread::Builder::new()
            .name("haze-clap-control-read".into())
            .spawn(move || control_reader(stdout, reader_state))
        {
            Ok(reader) => reader,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                drop(tx);
                let _ = writer.join();
                return Err(error.to_string());
            }
        };
        let monitor_state = state.clone();
        let monitor = match std::thread::Builder::new()
            .name("haze-clap-supervisor".into())
            .spawn(move || supervise(ChildGuard(child), monitor_state))
        {
            Ok(monitor) => monitor,
            Err(error) => {
                state.audio.header().shutdown.store(1, Ordering::Release);
                drop(tx);
                let _ = writer.join();
                let _ = reader.join();
                return Err(error.to_string());
            }
        };
        Ok(ProcessControl { tx: Some(tx), state, monitor: Some(monitor), writer: Some(writer), reader: Some(reader) })
    }

    fn send(&self, command: ControlCommand) -> bool {
        if self.state.stopped.load(Ordering::Acquire) {
            return false;
        }
        match self.tx.as_ref().map(|tx| tx.try_send(command)) {
            None => false,
            Some(Ok(())) => true,
            Some(Err(TrySendError::Full(_))) => false,
            Some(Err(TrySendError::Disconnected(_))) => false,
        }
    }

    /// Waits only on the control thread. A timeout stops the helper so a late reply cannot
    /// be mistaken for a later request.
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
            .wait_timeout_while(reply, CONTROL_TIMEOUT, |reply| {
                reply.is_none() && !self.state.stopped.load(Ordering::Acquire)
            })
            .ok()?;
        if timeout.timed_out() && reply.is_none() {
            self.state.fail("CLAP state request exceeded its deadline");
        }
        reply.take()
    }
}

impl Drop for ProcessControl {
    fn drop(&mut self) {
        hazelog::event!(
            hazelog::Level::Info,
            "plugin.process",
            Some(self.state.instance_id),
            None,
            "stopping CLAP helper"
        );
        self.state.audio.header().shutdown.store(1, Ordering::Release);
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
        hazelog::event!(
            hazelog::Level::Info,
            "plugin.process",
            Some(self.state.instance_id),
            None,
            "CLAP helper stopped"
        );
    }
}

struct IsolatedPlugin {
    desc: Descriptor,
    process: ProcessControl,
    events: Vec<WireEvent>,
    transport: Option<TransportInfo>,
    frame_cursor: u64,
    sequence: u64,
    pipeline_delay: u32,
    render_mode: engine::RenderMode,
    /// Prefix of queued events whose parameter changes were already applied for a snapshot.
    flushed_params: AtomicUsize,
    extra_outputs: usize,
}

impl IsolatedPlugin {
    fn new(desc: Descriptor, process: ProcessControl) -> IsolatedPlugin {
        IsolatedPlugin {
            desc,
            process,
            events: Vec::with_capacity(MAX_EVENTS),
            transport: None,
            frame_cursor: 0,
            sequence: 0,
            pipeline_delay: BASE_PIPELINE_DELAY,
            render_mode: engine::RenderMode::Live,
            flushed_params: AtomicUsize::new(0),
            extra_outputs: 0,
        }
    }

    fn queue(&mut self, event: WireEvent) {
        if self.events.len() < MAX_EVENTS {
            self.events.push(event);
        } else {
            self.process.state.audio.header().dropped_events.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn pending_params(&self) -> Vec<(u32, f64)> {
        let skip = self.flushed_params.load(Ordering::Acquire);
        self.events.iter().skip(skip).filter(|e| e.kind == 11).map(|e| (e.a, e.values[0])).collect()
    }

    fn clear_completed_slots(&self) {
        // Called only after a synchronous control operation has drained the helper.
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
    ) {
        let frames = left.len().min(right.len());
        if !effect {
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            extra.fill(0.0);
        }
        if frames == 0 {
            self.events.clear();
            self.flushed_params.store(0, Ordering::Release);
            return;
        }
        if matches!(self.render_mode, engine::RenderMode::Offline { .. }) {
            // Offline rendering may wait for each helper block and returns its output immediately.
            // The live callback below never waits.
            for base in (0..frames).step_by(MAX_FRAMES) {
                let end = (base + MAX_FRAMES).min(frames);
                let start = self.frame_cursor + base as u64;
                if !self.submit_audio((start, base), rate, &left[base..end], &right[base..end], sidechain, effect) {
                    break;
                }
                if let Err(error) = wait_audio_idle(&self.process.state.audio) {
                    self.process.state.fail(error);
                    break;
                }
                self.collect_output(
                    start,
                    end - base,
                    &mut left[base..end],
                    &mut right[base..end],
                    extra,
                    (frames, base),
                );
            }
            self.frame_cursor = self.frame_cursor.saturating_add(frames as u64);
            self.events.clear();
            self.flushed_params.store(0, Ordering::Release);
            return;
        }
        self.pipeline_delay = self.pipeline_delay.max((frames.next_power_of_two() as u32).saturating_mul(2));
        let frame_start = self.frame_cursor;
        self.submit_audio((frame_start, 0), rate, &left[..frames], &right[..frames], sidechain, effect);
        let target = frame_start.checked_sub(u64::from(self.pipeline_delay));
        if let Some(target) = target {
            self.collect_output(target, frames, left, right, extra, (frames, 0));
        } else {
            self.process.state.audio.header().underruns.fetch_add(1, Ordering::Relaxed);
        }
        self.frame_cursor = self.frame_cursor.saturating_add(frames as u64);
        self.events.clear();
        self.flushed_params.store(0, Ordering::Release);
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
            let slot_index = seq as usize % SLOT_COUNT;
            let slot = &header.slots[slot_index];
            if slot.state.compare_exchange(EMPTY, WRITING, Ordering::Acquire, Ordering::Relaxed).is_err() {
                header.dropped_blocks.fetch_add(1, Ordering::Relaxed);
                submitted = false;
                continue;
            }
            // SAFETY: the successful EMPTY → WRITING transition grants this producer exclusive access.
            let data = unsafe { &mut *self.process.state.audio.data_ptr(slot_index) };
            data.sequence = seq;
            data.frame = frame_start + base as u64;
            slot.submitted_ms.store(now_ms(), Ordering::Relaxed);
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
                    !(*i < flushed && e.kind == 11)
                        && (e.offset as usize) >= offset + base
                        && (e.offset as usize) < offset + base + frames
                })
                .map(|(_, e)| e);
            data.event_count = 0;
            for (to, event) in events.enumerate() {
                if to >= MAX_EVENTS {
                    break;
                }
                data.events[to] = WireEvent { offset: event.offset - (offset + base) as u32, ..*event };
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
        }
        submitted
    }

    fn collect_output(
        &self,
        target: u64,
        frames: usize,
        left: &mut [f32],
        right: &mut [f32],
        extra: &mut [f32],
        extra_layout: (usize, usize),
    ) {
        let (extra_stride, extra_offset) = extra_layout;
        let header = self.process.state.audio.header();
        let end = target.saturating_add(frames as u64);
        let mut copied_any = false;
        for (index, slot) in header.slots.iter().enumerate() {
            if slot.state.load(Ordering::Acquire) != DONE {
                continue;
            }
            let data = unsafe { self.process.state.audio.data(index) };
            let block_start = data.frame;
            let block_end = block_start.saturating_add(u64::from(data.frames));
            if block_end <= target {
                slot.state.store(EMPTY, Ordering::Release);
                continue;
            }
            let from = block_start.max(target);
            let to = block_end.min(end);
            if from < to {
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
                copied_any = true;
            }
            if block_end <= end {
                slot.state.store(EMPTY, Ordering::Release);
            }
        }
        if !copied_any {
            header.underruns.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn remote(&self) -> Option<RemoteState> {
        self.process.state.remote.lock().ok().map(|remote| RemoteState {
            params: remote.params.clone(),
            values: remote.values.clone(),
            extra_names: remote.extra_names.clone(),
            state: Vec::new(),
            error: remote.error.clone(),
        })
    }

    fn parameter(&self, id: u32) -> Option<ParamInfo> {
        self.remote()?.params.into_iter().find(|p| p.id == id)
    }
}

impl HostPlugin for IsolatedPlugin {
    fn desc(&self) -> &Descriptor {
        &self.desc
    }

    fn activate(&mut self, rate: u32) -> bool {
        if !matches!(self.process.request(ControlCommand::Activate(rate)), Some(ControlReply::Complete)) {
            return false;
        }
        self.frame_cursor = 0;
        self.sequence = 0;
        self.pipeline_delay = BASE_PIPELINE_DELAY;
        self.clear_completed_slots();
        true
    }

    fn idle(&mut self) {
        if let Ok(remote) = self.process.state.remote.lock() {
            self.extra_outputs = remote.extra_names.len().min((OUTPUT_CHANNELS / 2) - 1);
        }
    }

    fn has_editor(&self) -> bool {
        self.process.state.editor.lock().is_ok_and(|editor| editor.supported)
    }

    fn editor_unavailable_reason(&self) -> Option<String> {
        let editor = self.process.state.editor.lock().ok()?;
        editor.error.clone().or_else(|| {
            (!editor.supported).then(|| {
                if cfg!(target_os = "macos") {
                    "Isolated CLAP editors cannot embed a Cocoa view across processes".into()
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
        if parent.is_null() || !scale.is_finite() || scale <= 0.0 {
            return Err("Invalid CLAP editor parent or scale".into());
        }
        let mut editor = self.process.state.editor.lock().map_err(|_| "CLAP editor is busy")?;
        if !editor.supported {
            return Err("The isolated CLAP editor is unavailable".into());
        }
        if !self.process.send(ControlCommand::OpenEditor { parent: parent as usize, scale }) {
            return Err("Could not request the isolated CLAP editor".into());
        }
        editor.status = EditorStatus::Opening;
        editor.pending_opens += 1;
        editor.error = None;
        editor.size = None;
        // Do not wait for the plugin's GUI creation with the host instance locked.
        // The real size is delivered asynchronously and polled by the editor frame.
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
            editor.error = Some("Could not close the isolated CLAP editor".into());
            self.process.state.fail("CLAP editor close request failed");
        }
    }

    fn save_state(&self) -> Option<Vec<u8>> {
        let params = self.pending_params();
        match self.process.request(ControlCommand::SaveState(params))? {
            ControlReply::Saved(state) => {
                self.flushed_params.store(self.events.len(), Ordering::Release);
                Some(state)
            }
            ControlReply::Failed => {
                self.flushed_params.store(self.events.len(), Ordering::Release);
                None
            }
            ControlReply::Complete => None,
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
            self.pipeline_delay = BASE_PIPELINE_DELAY;
            // The helper drained all submitted audio before acknowledging the mode change.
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
        self.remote().map_or(0, |r| r.params.len())
    }

    fn param_info(&self, index: usize) -> Option<ParamInfo> {
        self.remote()?.params.get(index).cloned()
    }

    fn param_value(&self, id: u32) -> Option<f64> {
        self.remote()?.values.into_iter().find(|(param, _)| *param == id).map(|(_, value)| value)
    }

    fn set_param(&mut self, id: u32, value: f64) -> bool {
        if !value.is_finite() || !self.parameter(id).is_some_and(|param| !param.read_only) {
            return false;
        }
        let value = value.clamp(0.0, 1.0);
        let pending = self.pending_params();
        let Ok(mut parameters) = self.process.state.parameters.lock() else { return false };
        let Ok(mut remote) = self.process.state.remote.lock() else { return false };
        let request = parameters.next_request();
        if !self.process.send(ControlCommand::SetParam { request, id, value, pending }) {
            return false;
        }
        parameters.submitted(id, request);
        if let Some((_, current)) = remote.values.iter_mut().find(|(param, _)| *param == id) {
            *current = value;
        }
        // The command carries the queued automation preceding this edit.
        self.flushed_params.store(self.events.len(), Ordering::Release);
        true
    }

    fn take_param_events(&mut self) -> Vec<host::ParamEvent> {
        self.process.state.parameters.lock().map_or_else(|_| Vec::new(), |mut parameters| parameters.take_events())
    }

    fn stopped(&self) -> Option<u32> {
        self.process.state.stopped.load(Ordering::Acquire).then_some(STOPPED_CODE)
    }

    fn extra_output_names(&self) -> Vec<String> {
        self.remote().map_or_else(Vec::new, |r| r.extra_names)
    }

    fn use_wrapper_levels(&mut self) -> bool {
        true
    }
}

impl Instrument for IsolatedPlugin {
    fn note_on(&mut self, offset: u32, key: u8, velocity: f32) {
        self.queue(event(1, offset, u32::from(key), 0, [f64::from(velocity), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
    }

    fn note_off(&mut self, offset: u32, key: u8) {
        self.queue(event(2, offset, u32::from(key), 0, [0.0; 8]));
    }

    fn note_on_from(&mut self, offset: u32, key: u8, velocity: f32, start: f32) {
        self.queue(event(
            3,
            offset,
            u32::from(key),
            0,
            [f64::from(velocity), f64::from(start), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ));
    }

    fn note_start(&mut self, offset: u32, key: u8, velocity: f32, start: f32, levels: NoteLevels) {
        self.queue(note_event(4, offset, key, velocity, (start, 0.0), levels, 0));
    }

    fn choke(&mut self, offset: u32, key: u8) {
        self.queue(event(5, offset, u32::from(key), 0, [0.0; 8]));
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
        self.queue(note_event(6, offset, key, velocity, (start, end), levels, voice));
    }

    fn voice_gain(&mut self, offset: u32, voice: u32, gain: f32) {
        self.queue(event(7, offset, voice, 0, [f64::from(gain), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
    }

    fn voice_choke(&mut self, offset: u32, key: u8, voice: u32) {
        self.queue(event(8, offset, u32::from(key), voice, [0.0; 8]));
    }
    fn voice_off(&mut self, offset: u32, key: u8, voice: u32) {
        self.queue(event(15, offset, u32::from(key), voice, [0.0; 8]));
    }
    fn voice_tune(&mut self, offset: u32, key: u8, semitones: f32, voice: u32) {
        self.queue(event(16, offset, u32::from(key), voice, [f64::from(semitones), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
    }

    fn tune(&mut self, offset: u32, key: u8, semitones: f32) {
        self.queue(event(9, offset, u32::from(key), 0, [f64::from(semitones), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
    }

    fn set_bend_range(&mut self, semitones: u32) {
        self.queue(event(10, 0, semitones, 0, [0.0; 8]));
    }

    fn process(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        self.render(rate, left, right, &mut [], None, false);
    }

    fn process_extra(&mut self, rate: u32, left: &mut [f32], right: &mut [f32], extra: &mut [f32]) {
        self.render(rate, left, right, extra, None, false);
    }

    fn active(&self) -> bool {
        true
    }

    fn param(&mut self, offset: u32, index: u32, value: f64) {
        self.queue(event(11, offset, index, 0, [value, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]));
    }

    fn channel_levels(&mut self, levels: ChannelLevels) -> bool {
        self.queue(event(
            12,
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
        let mut e = event(13, offset, 0, 0, [0.0; 8]);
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
}

impl HostedEffect for IsolatedPlugin {
    fn tail_gap_fx(&self) -> (u64, bool) {
        engine::instrument::hosted_tail_gap(self.tail())
    }

    fn process_fx(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        self.render(rate, left, right, &mut [], None, true);
    }

    fn process_fx_keyed(&mut self, rate: u32, left: &mut [f32], right: &mut [f32], key: (&[f32], &[f32])) {
        self.render(rate, left, right, &mut [], Some(key), true);
    }

    fn reset_fx(&mut self) {
        self.queue(event(14, 0, 0, 0, [0.0; 8]));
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
}

fn event(kind: u32, offset: u32, a: u32, b: u32, values: [f64; 8]) -> WireEvent {
    WireEvent { kind, offset, a, b, values, ..WireEvent::default() }
}

fn note_event(
    kind: u32,
    offset: u32,
    key: u8,
    velocity: f32,
    range: (f32, f32),
    levels: NoteLevels,
    voice: u32,
) -> WireEvent {
    let (start, end) = range;
    let mut event = event(
        kind,
        offset,
        u32::from(key),
        voice,
        [
            f64::from(velocity),
            f64::from(start),
            f64::from(end),
            f64::from(levels.pan),
            f64::from(levels.mod_x),
            f64::from(levels.mod_y),
            0.0,
            0.0,
        ],
    );
    event.bytes[0] = levels.channel;
    event.bytes[1] = u8::from(levels.reverse);
    event
}

impl From<TransportInfo> for WireTransport {
    fn from(info: TransportInfo) -> WireTransport {
        let (flags, loop_start, loop_end) = info.looping.map_or((0, 0.0, 0.0), |(a, b)| (2, a, b));
        WireTransport {
            flags: flags | u32::from(info.playing),
            frame: info.frame,
            tempo: info.tempo,
            beats: info.beats,
            bar_start: info.bar_start,
            bar: info.bar,
            numerator: info.numerator,
            denominator: info.denominator,
            loop_start,
            loop_end,
        }
    }
}

impl From<WireTransport> for TransportInfo {
    fn from(info: WireTransport) -> TransportInfo {
        TransportInfo {
            playing: info.flags & 1 != 0,
            tempo: info.tempo,
            frame: info.frame,
            beats: info.beats,
            bar_start: info.bar_start,
            bar: info.bar,
            numerator: info.numerator,
            denominator: info.denominator,
            looping: (info.flags & 2 != 0).then_some((info.loop_start, info.loop_end)),
        }
    }
}

fn control_writer(mut stdin: impl Write, rx: Receiver<ControlCommand>, state: Arc<ProcessState>) {
    while let Ok(command) = rx.recv() {
        let expects_reply = !matches!(
            &command,
            ControlCommand::SetParam { .. } | ControlCommand::OpenEditor { .. } | ControlCommand::CloseEditor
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
            state.fail(format!("control channel write failed: {error}"));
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
                    state.fail(format!("control channel closed: {error}"));
                }
                break;
            }
        };
        state.last_response_ms.store(now_ms(), Ordering::Release);
        match kind {
            MSG_READY => {
                if let Err(error) = update_metadata(&state, &payload) {
                    state.fail(error);
                    break;
                }
                state.status.store(1, Ordering::Release);
            }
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
                        state.fail(error);
                        break;
                    }
                };
                if let Ok(mut parameters) = state.parameters.lock()
                    && parameters.complete(&result)
                {
                    if !result.accepted {
                        hazelog::event!(
                            hazelog::Level::Warn,
                            "plugin.parameter",
                            Some(state.instance_id),
                            None,
                            "CLAP rejected parameter {}",
                            result.id
                        );
                    }
                    if let Some(value) = result.value
                        && let Ok(mut remote) = state.remote.lock()
                        && let Some((_, current)) = remote.values.iter_mut().find(|(id, _)| *id == result.id)
                    {
                        let changed = *current != value;
                        *current = value;
                        if changed {
                            parameters.receive(host::ParamEvent::Value(result.id, value));
                        }
                    }
                }
            }
            MSG_PARAM_EVENTS => {
                let events = match param_bridge::decode_events(&payload) {
                    Ok(events) => events,
                    Err(error) => {
                        state.fail(error);
                        break;
                    }
                };
                if let Ok(mut parameters) = state.parameters.lock() {
                    for event in events {
                        if parameters.receive(event)
                            && let host::ParamEvent::Value(id, value) = event
                            && let Ok(mut remote) = state.remote.lock()
                            && let Some((_, current)) = remote.values.iter_mut().find(|(param, _)| *param == id)
                        {
                            *current = value;
                        }
                    }
                }
            }
            MSG_EDITOR_CAPABILITY => {
                if payload.as_slice() != [0] && payload.as_slice() != [1] {
                    state.fail("Invalid CLAP editor capability");
                    break;
                }
                if let Ok(mut editor) = state.editor.lock() {
                    editor.supported = payload[0] != 0;
                }
            }
            MSG_EDITOR_OPENED | MSG_EDITOR_RESIZED => {
                let mut input = payload.as_slice();
                let size = take_u32(&mut input).and_then(|width| take_u32(&mut input).map(|height| (width, height)));
                let Ok((width, height)) = size else {
                    state.fail("Invalid CLAP editor size");
                    break;
                };
                if width == 0 || height == 0 || !input.is_empty() {
                    state.fail("Invalid CLAP editor size");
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
            }
            MSG_EDITOR_CLOSED => {
                if let Ok(mut editor) = state.editor.lock()
                    && editor.status != EditorStatus::Opening
                {
                    editor.status = EditorStatus::Closed;
                    editor.size = None;
                }
            }
            MSG_EDITOR_FAILED => {
                if let Ok(mut editor) = state.editor.lock() {
                    editor.pending_opens = editor.pending_opens.saturating_sub(1);
                    if editor.pending_opens == 0 {
                        editor.status = EditorStatus::Failed;
                        editor.size = None;
                        editor.error = Some(String::from_utf8_lossy(&payload).into_owned());
                    }
                }
            }
            MSG_ERROR => {
                state.fail(String::from_utf8_lossy(&payload).into_owned());
                break;
            }
            MSG_HEARTBEAT => {}
            _ => {
                state.fail(format!("unsupported CLAP control response {kind}"));
                break;
            }
        }
    }
}

fn update_metadata(state: &ProcessState, bytes: &[u8]) -> Result<(), String> {
    let mut input = bytes;
    let latency = take_u32(&mut input)?;
    let tail = take_u32(&mut input)?;
    let extras = take_u32(&mut input)? as usize;
    let count = take_u32(&mut input)? as usize;
    if count > 16_384 {
        return Err("CLAP helper returned too many parameters".into());
    }
    let mut params = Vec::with_capacity(count);
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        let id = take_u32(&mut input)?;
        let min = take_f64(&mut input)?;
        let max = take_f64(&mut input)?;
        let default = take_f64(&mut input)?;
        let value = take_f64(&mut input)?;
        let steps = take_u32(&mut input)?;
        let flags = take_u32(&mut input)?;
        let name = take_string(&mut input)?;
        let unit = take_string(&mut input)?;
        let group = take_string(&mut input)?;
        params.push(ParamInfo {
            id,
            name,
            unit,
            group,
            min,
            max,
            default,
            steps,
            automatable: flags & 1 != 0,
            read_only: flags & 2 != 0,
            hidden: flags & 4 != 0,
            bypass: flags & 8 != 0,
            enumerated: flags & 16 != 0,
        });
        values.push((id, value));
    }
    let mut names = Vec::with_capacity(extras);
    for _ in 0..extras.min((OUTPUT_CHANNELS / 2) - 1) {
        names.push(take_string(&mut input)?);
    }
    if !input.is_empty() {
        return Err("CLAP helper metadata has trailing bytes".into());
    }
    state.latency.store(latency, Ordering::Release);
    state.tail.store(tail, Ordering::Release);
    if let Ok(mut remote) = state.remote.lock() {
        remote.params = params;
        remote.values = values;
        remote.extra_names = names;
    }
    Ok(())
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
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
                state.fail(format!("CLAP helper exited unexpectedly with {status}"));
                return;
            }
            Err(error) => {
                state.fail(format!("cannot monitor CLAP helper: {error}"));
                let _ = child.0.kill();
                let _ = child.0.wait();
                return;
            }
            Ok(None) => {}
        }
        if state.status.load(Ordering::Acquire) == 0 && state.started.elapsed() > STARTUP_TIMEOUT {
            state.fail("CLAP helper did not initialize before the startup deadline");
            let _ = child.0.kill();
            let _ = child.0.wait();
            return;
        }
        let pending = state.pending_since_ms.load(Ordering::Acquire);
        if pending != 0 && now_ms().saturating_sub(pending) > CONTROL_TIMEOUT.as_millis() as u64 {
            state.fail("CLAP control operation exceeded its deadline");
            let _ = child.0.kill();
            let _ = child.0.wait();
            return;
        }
        if state.status.load(Ordering::Acquire) != 0
            && pending == 0
            && now_ms().saturating_sub(state.last_response_ms.load(Ordering::Acquire))
                > AUDIO_TIMEOUT.as_millis() as u64
        {
            state.fail("CLAP helper heartbeat stopped");
            let _ = child.0.kill();
            let _ = child.0.wait();
            return;
        }
        let header = state.audio.header();
        let mut audio_stalled = false;
        for slot in &header.slots {
            if slot.state.load(Ordering::Acquire) == PROCESSING
                && now_ms().saturating_sub(slot.submitted_ms.load(Ordering::Relaxed)) > AUDIO_TIMEOUT.as_millis() as u64
            {
                audio_stalled = true;
                break;
            }
        }
        if audio_stalled {
            state.fail("CLAP audio callback exceeded its deadline");
            let _ = child.0.kill();
            let _ = child.0.wait();
            return;
        }
        if Instant::now() >= next_audio_report {
            let header = state.audio.header();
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
                    "CLAP transport counters: underruns={} dropped_blocks={} dropped_events={}",
                    current.0,
                    current.1,
                    current.2
                );
                reported = current;
            }
            next_audio_report = Instant::now() + Duration::from_secs(1);
        }
        // Health checks are coarse; control and heartbeat deadlines are seconds-scale.
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn worker_requested() -> bool {
    std::env::args_os().nth(1).is_some_and(|arg| arg == "--haze-clap-worker")
}

/// Whether this executable was started as a CLAP helper.
pub fn is_worker() -> bool {
    worker_requested()
}

/// Runs the CLAP helper mode. Called by Haze and its headless render/play executables before normal startup.
pub fn worker_main() -> i32 {
    match run_worker() {
        Ok(()) => 0,
        Err(error) => {
            hazelog::error!("CLAP helper failed: {error}");
            2
        }
    }
}

fn run_worker() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let _mode = args.next();
    let map_path = PathBuf::from(args.next().ok_or("missing shared audio mapping")?);
    let plugin_path = PathBuf::from(args.next().ok_or("missing CLAP plugin path")?);
    let id = args.next().ok_or("missing CLAP plugin id")?.into_string().map_err(|_| "plugin id is not UTF-8")?;
    let instance_id = args
        .next()
        .ok_or("missing plugin instance id")?
        .into_string()
        .map_err(|_| "plugin instance id is not UTF-8")?
        .parse::<u64>()
        .map_err(|error| error.to_string())?;
    let parent_id = args
        .next()
        .ok_or("missing parent process id")?
        .into_string()
        .map_err(|_| "plugin parent process id is not UTF-8")?
        .parse::<u32>()
        .map_err(|error| error.to_string())?;
    let audio = Arc::new(SharedMemory::open(&map_path)?);
    #[cfg(windows)]
    let parent_watch = ParentWatch::spawn(parent_id, audio.clone())?;
    #[cfg(not(windows))]
    let _ = parent_id;
    crate::set_main_thread();
    let library = crate::Library::load(&plugin_path)?;
    let (plugin, mut editor) = library.create_with_editor(&id)?;
    write_frame(&mut std::io::stdout(), MSG_EDITOR_CAPABILITY, &[u8::from(editor.is_some())])?;
    let uid = plugin.lock().map_err(|_| "CLAP plugin is busy")?.desc().uid();
    hazelog::event!(
        hazelog::Level::Info,
        "plugin.process",
        Some(instance_id),
        None,
        "CLAP helper initialized uid={uid}"
    );
    send_metadata(&plugin)?;
    let worker_plugin = plugin.clone();
    let worker_audio = audio.clone();
    let audio_worker = std::thread::Builder::new()
        .name("haze-clap-audio".into())
        .spawn(move || audio_loop(worker_plugin, worker_audio))
        .map_err(|e| e.to_string())?;

    let (tx, rx) = mpsc::sync_channel(32);
    let reader = match std::thread::Builder::new()
        .name("haze-clap-command-read".into())
        .spawn(move || control_command_reader(std::io::stdin(), tx))
    {
        Ok(reader) => reader,
        Err(error) => {
            audio.header().shutdown.store(1, Ordering::Release);
            let _ = audio_worker.join();
            return Err(error.to_string());
        }
    };
    let mut last_heartbeat = Instant::now();
    let mut last_idle = Instant::now();
    let mut last_timing = (0, 0);
    let mut stop = false;
    let mut reader_finished = false;
    let mut loop_result = Ok(());
    while !stop && audio.header().shutdown.load(Ordering::Acquire) == 0 {
        let interval = if editor.as_ref().is_some_and(GuiProxy::is_open) {
            Duration::from_millis(8)
        } else {
            Duration::from_millis(250)
        };
        match rx.recv_timeout(interval) {
            Ok((kind, payload)) => match handle_command(&plugin, &audio, &mut editor, kind, &payload, instance_id) {
                Ok(done) => {
                    stop = done;
                    reader_finished = done;
                }
                Err(error) => {
                    loop_result = Err(error);
                    break;
                }
            },
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                stop = true;
                reader_finished = true;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if let Some(gui) = editor.as_mut() {
            crate::native_editor::pump_events();
            match gui.tick() {
                Ok(Some(EditorUpdate::Resize(width, height))) => {
                    write_editor_size(MSG_EDITOR_RESIZED, width, height)?;
                }
                Ok(Some(EditorUpdate::Closed)) => {
                    write_frame(&mut std::io::stdout(), MSG_EDITOR_CLOSED, &[])?;
                }
                Ok(None) => {}
                Err(error) => {
                    write_frame(&mut std::io::stdout(), MSG_EDITOR_FAILED, error.as_bytes())?;
                }
            }
        }
        let mut timing_changed = false;
        let mut param_events = Vec::new();
        // GUI callbacks run outside the processor lock. Routine housekeeping keeps its
        // original cadence, while open editors can drain parameter events more promptly.
        let do_idle = last_idle.elapsed() >= Duration::from_millis(250);
        if (do_idle || editor.as_ref().is_some_and(GuiProxy::is_open))
            && let Ok(mut p) = plugin.try_lock()
        {
            if do_idle {
                p.idle();
                last_idle = Instant::now();
            }
            param_events = p.take_param_events();
            let timing = (p.latency(), p.tail());
            timing_changed = timing != last_timing;
            last_timing = timing;
            if let Some(code) = p.stopped() {
                loop_result = write_frame(
                    &mut std::io::stdout(),
                    MSG_ERROR,
                    format!("plugin stopped with code {code}").as_bytes(),
                );
                break;
            }
        }
        for events in param_events.chunks(param_bridge::EVENT_BATCH_SIZE) {
            write_frame(&mut std::io::stdout(), MSG_PARAM_EVENTS, &param_bridge::encode_events(events))?;
        }
        if timing_changed {
            send_metadata(&plugin)?;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        host::runloop::dispatch();
        if last_heartbeat.elapsed() >= Duration::from_millis(250) {
            let _ = write_frame(&mut std::io::stdout(), MSG_HEARTBEAT, &[]);
            last_heartbeat = Instant::now();
        }
    }
    if let Some(gui) = editor.as_mut() {
        let _ = gui.close();
    }
    drop(editor);
    audio.header().shutdown.store(1, Ordering::Release);
    let reader_result = if reader_finished {
        reader.join().map_err(|_| "CLAP command reader thread panicked".to_string())
    } else {
        drop(reader);
        Ok(())
    };
    let audio_result = audio_worker.join().map_err(|_| "CLAP audio thread panicked".to_string());
    drop(plugin);
    #[cfg(windows)]
    drop(parent_watch);
    loop_result?;
    reader_result?;
    audio_result?;
    hazelog::event!(
        hazelog::Level::Info,
        "plugin.process",
        Some(instance_id),
        None,
        "CLAP helper event loop stopped uid={uid}"
    );
    Ok(())
}

#[cfg(windows)]
struct ParentWatch {
    stopped: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(windows)]
impl ParentWatch {
    fn spawn(parent_id: u32, audio: Arc<SharedMemory>) -> Result<ParentWatch, String> {
        let stopped = Arc::new(AtomicBool::new(false));
        let monitor_stopped = stopped.clone();
        let thread = std::thread::Builder::new()
            .name("haze-clap-parent-watch".into())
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
                                if let Err(error) = remove_shared_audio_file(&audio.path) {
                                    hazelog::error!(
                                        "cannot remove orphaned CLAP shared audio mapping {}: {error}",
                                        audio.path.display()
                                    );
                                }
                                std::process::exit(0);
                            }
                            std::thread::park_timeout(remaining);
                        }
                        return;
                    }
                    std::thread::park_timeout(Duration::from_millis(250));
                }
            })
            .map_err(|error| format!("cannot start CLAP parent monitor: {error}"))?;
        Ok(ParentWatch { stopped, thread: Some(thread) })
    }
}

#[cfg(windows)]
impl Drop for ParentWatch {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            if thread.join().is_err() {
                hazelog::error!("CLAP parent monitor thread panicked");
            }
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
    let mut entry = PROCESSENTRY32 { dwSize: std::mem::size_of::<PROCESSENTRY32>() as u32, ..Default::default() };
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

#[cfg(windows)]
fn remove_shared_audio_file(path: &Path) -> Result<(), std::io::Error> {
    std::fs::remove_file(path)
}

fn control_command_reader(mut stdin: impl Read, tx: SyncSender<(u16, Vec<u8>)>) {
    while let Ok((kind, payload)) = read_frame(&mut stdin) {
        if tx.send((kind, payload)).is_err() || kind == CMD_SHUTDOWN {
            return;
        }
    }
    // EOF means the parent closed or exited. Wake the worker loop so it cannot remain orphaned merely
    // because a platform process-query API is unavailable or denied.
    let _ = tx.send((CMD_SHUTDOWN, Vec::new()));
}

/// The caller holds the host instance lock while requesting a snapshot or mode change.
/// Wait for previously submitted audio without holding the helper's plugin lock.
fn wait_audio_idle(audio: &SharedMemory) -> Result<(), String> {
    let header = audio.header();
    let deadline = Instant::now() + AUDIO_TIMEOUT;
    while header.slots.iter().any(|slot| matches!(slot.state.load(Ordering::Acquire), READY | PROCESSING | WRITING)) {
        if header.shutdown.load(Ordering::Acquire) != 0 || Instant::now() >= deadline {
            return Err("CLAP audio did not drain before the state operation".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

fn apply_pending_params(plugin: &mut dyn HostPlugin, payload: &[u8]) -> Result<(), String> {
    let mut input = payload;
    let mut count = 0;
    while !input.is_empty() {
        count += 1;
        if count > MAX_EVENTS {
            return Err("too many pending CLAP parameters".into());
        }
        let id = take_u32(&mut input)?;
        let value = take_f64(&mut input)?;
        plugin.param(0, id, value);
    }
    plugin.flush_pending();
    Ok(())
}

fn write_editor_size(kind: u16, width: u32, height: u32) -> Result<(), String> {
    let mut payload = width.to_le_bytes().to_vec();
    payload.extend_from_slice(&height.to_le_bytes());
    write_frame(&mut std::io::stdout(), kind, &payload)
}

fn handle_command(
    plugin: &SharedPlugin,
    audio: &SharedMemory,
    editor: &mut Option<GuiProxy>,
    kind: u16,
    payload: &[u8],
    instance_id: u64,
) -> Result<bool, String> {
    match kind {
        CMD_ACTIVATE => {
            wait_audio_idle(audio)?;
            let mut input = payload;
            let rate = take_u32(&mut input)?;
            let started = Instant::now();
            let ok = plugin.lock().map_err(|_| "CLAP plugin is busy")?.activate(rate);
            hazelog::event!(
                hazelog::Level::Info,
                "plugin.lifecycle",
                Some(instance_id),
                None,
                "activate success={ok} rate={rate} duration_us={}",
                started.elapsed().as_micros()
            );
            if ok {
                send_metadata(plugin)?;
            }
            write_frame(&mut std::io::stdout(), if ok { MSG_COMPLETE } else { MSG_REQUEST_FAILED }, &[])?;
        }
        CMD_LOAD_STATE => {
            wait_audio_idle(audio)?;
            let started = Instant::now();
            let ok = plugin.lock().map_err(|_| "CLAP plugin is busy")?.load_state(payload);
            hazelog::event!(
                hazelog::Level::Info,
                "plugin.state",
                Some(instance_id),
                None,
                "restore accepted={ok} bytes={} duration_us={}",
                payload.len(),
                started.elapsed().as_micros()
            );
            write_frame(&mut std::io::stdout(), if ok { MSG_COMPLETE } else { MSG_REQUEST_FAILED }, &[])?;
        }
        CMD_SAVE_STATE => {
            wait_audio_idle(audio)?;
            let started = Instant::now();
            let mut plugin = plugin.lock().map_err(|_| "CLAP plugin is busy")?;
            apply_pending_params(&mut *plugin, payload)?;
            let state = plugin.save_state();
            if let Some(state) = state {
                hazelog::event!(
                    hazelog::Level::Debug,
                    "plugin.state",
                    Some(instance_id),
                    None,
                    "saved bytes={} duration_us={}",
                    state.len(),
                    started.elapsed().as_micros()
                );
                write_frame(&mut std::io::stdout(), MSG_STATE, &state)?;
            } else {
                write_frame(&mut std::io::stdout(), MSG_REQUEST_FAILED, &[])?;
            }
        }
        CMD_FLUSH_PARAMS => {
            wait_audio_idle(audio)?;
            let mut plugin = plugin.lock().map_err(|_| "CLAP plugin is busy")?;
            apply_pending_params(&mut *plugin, payload)?;
            write_frame(&mut std::io::stdout(), MSG_COMPLETE, &[])?;
        }
        CMD_RENDER_MODE => {
            wait_audio_idle(audio)?;
            let [offline, high_quality] = payload else { return Err("invalid CLAP render mode".into()) };
            let mode = if *offline == 0 {
                engine::RenderMode::Live
            } else {
                engine::RenderMode::Offline { high_quality: *high_quality != 0 }
            };
            plugin.lock().map_err(|_| "CLAP plugin is busy")?.set_plugin_render_mode(mode);
            send_metadata(plugin)?;
            write_frame(&mut std::io::stdout(), MSG_COMPLETE, &[])?;
        }
        CMD_SET_PARAM => {
            wait_audio_idle(audio)?;
            let (request, id, value, pending) = param_bridge::decode_request(payload)?;
            let mut plugin = plugin.lock().map_err(|_| "CLAP plugin is busy")?;
            apply_pending_params(&mut *plugin, pending)?;
            let accepted = plugin.set_param(id, value);
            if accepted {
                plugin.flush_pending();
            }
            let value = plugin.param_value(id).filter(|value| value.is_finite() && (0.0..=1.0).contains(value));
            let result = ParamResult { request, id, accepted, value };
            write_frame(&mut std::io::stdout(), MSG_PARAM_RESULT, &param_bridge::encode_result(&result))?;
        }
        CMD_EDITOR_OPEN => {
            let result = (|| {
                if payload.len() != 12 {
                    return Err("Invalid CLAP editor request".to_string());
                }
                let parent = u64::from_le_bytes(payload[..8].try_into().map_err(|_| "Invalid CLAP parent")?);
                let parent = usize::try_from(parent).map_err(|_| "CLAP parent does not fit this platform")?;
                let scale = f32::from_le_bytes(payload[8..].try_into().map_err(|_| "Invalid CLAP scale")?);
                editor.as_mut().ok_or("No isolated CLAP editor")?.open(parent as *mut c_void, scale)
            })();
            match result {
                Ok((width, height)) => write_editor_size(MSG_EDITOR_OPENED, width, height)?,
                Err(error) => write_frame(&mut std::io::stdout(), MSG_EDITOR_FAILED, error.as_bytes())?,
            }
        }
        CMD_EDITOR_CLOSE => {
            let result = editor.as_mut().map_or(Ok(()), GuiProxy::close);
            match result {
                Ok(()) => write_frame(&mut std::io::stdout(), MSG_EDITOR_CLOSED, &[])?,
                Err(error) => write_frame(&mut std::io::stdout(), MSG_EDITOR_FAILED, error.as_bytes())?,
            }
        }
        CMD_SHUTDOWN => return Ok(true),
        _ => return Err(format!("unsupported CLAP control command {kind}")),
    }
    Ok(false)
}

fn send_metadata(plugin: &SharedPlugin) -> Result<(), String> {
    let p = plugin.lock().map_err(|_| "CLAP plugin is busy")?;
    let mut bytes = Vec::new();
    put_u32(&mut bytes, p.latency());
    put_u32(&mut bytes, p.tail());
    let names = p.extra_output_names();
    put_u32(&mut bytes, names.len() as u32);
    let infos: Vec<_> = (0..p.param_count()).filter_map(|index| p.param_info(index)).collect();
    put_u32(&mut bytes, infos.len() as u32);
    for info in infos {
        put_u32(&mut bytes, info.id);
        put_f64(&mut bytes, info.min);
        put_f64(&mut bytes, info.max);
        put_f64(&mut bytes, info.default);
        put_f64(&mut bytes, p.param_value(info.id).unwrap_or(info.default));
        put_u32(&mut bytes, info.steps);
        let flags = u32::from(info.automatable)
            | (u32::from(info.read_only) << 1)
            | (u32::from(info.hidden) << 2)
            | (u32::from(info.bypass) << 3)
            | (u32::from(info.enumerated) << 4);
        put_u32(&mut bytes, flags);
        put_string(&mut bytes, &info.name)?;
        put_string(&mut bytes, &info.unit)?;
        put_string(&mut bytes, &info.group)?;
    }
    for name in names {
        put_string(&mut bytes, &name)?;
    }
    write_frame(&mut std::io::stdout(), MSG_READY, &bytes)
}

fn audio_loop(plugin: SharedPlugin, audio: Arc<SharedMemory>) {
    let _audio_scope = AudioScope::enter();
    let header = audio.header();
    let mut extra = vec![0.0f32; (OUTPUT_CHANNELS - 2) * MAX_FRAMES];
    while header.shutdown.load(Ordering::Acquire) == 0 {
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
        let Some(index) = candidate else {
            std::thread::sleep(Duration::from_micros(250));
            continue;
        };
        let slot = &header.slots[index];
        if slot.state.compare_exchange(READY, PROCESSING, Ordering::Acquire, Ordering::Relaxed).is_err() {
            continue;
        }
        // SAFETY: the successful READY → PROCESSING transition grants the helper exclusive access.
        let data = unsafe { &mut *audio.data_ptr(index) };
        if let Ok(mut p) = plugin.lock() {
            if data.transport_valid != 0 {
                let info = TransportInfo::from(data.transport);
                p.transport(&info);
                p.transport_fx(&info);
            }
            for event in &data.events[..data.event_count.min(MAX_EVENTS as u32) as usize] {
                apply_event(&mut *p, *event);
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
        } else if data.effect != 0 {
            let frames = data.frames.min(MAX_FRAMES as u32) as usize;
            data.output[0][..frames].copy_from_slice(&data.input[0][..frames]);
            data.output[1][..frames].copy_from_slice(&data.input[1][..frames]);
        } else {
            let frames = data.frames.min(MAX_FRAMES as u32) as usize;
            data.output[0][..frames].fill(0.0);
            data.output[1][..frames].fill(0.0);
        }
        slot.state.store(DONE, Ordering::Release);
    }
}

fn apply_event(plugin: &mut dyn HostPlugin, event: WireEvent) {
    let offset = event.offset;
    let key = event.a.min(127) as u8;
    let velocity = event.values[0] as f32;
    let levels = NoteLevels {
        pan: event.values[3] as f32,
        mod_x: event.values[4] as f32,
        mod_y: event.values[5] as f32,
        channel: event.bytes[0],
        reverse: event.bytes[1] != 0,
    };
    match event.kind {
        1 => plugin.note_on(offset, key, velocity),
        2 => plugin.note_off(offset, key),
        3 => plugin.note_on_from(offset, key, velocity, event.values[1] as f32),
        4 => plugin.note_start(offset, key, velocity, event.values[1] as f32, levels),
        5 => plugin.choke(offset, key),
        6 => plugin.voice_start(offset, key, velocity, event.values[1] as f32, event.values[2] as f32, levels, event.b),
        7 => plugin.voice_gain(offset, event.a, velocity),
        8 => plugin.voice_choke(offset, key, event.b),
        9 => plugin.tune(offset, key, event.values[0] as f32),
        10 => plugin.set_bend_range(event.a),
        11 => plugin.param(offset, event.a, event.values[0]),
        12 => {
            let _ = plugin.channel_levels(ChannelLevels {
                volume: event.values[0] as f32,
                pan: event.values[1] as f32,
                mod_x: event.values[2] as f32,
                mod_y: event.values[3] as f32,
            });
        }
        13 => plugin.midi(offset, event.bytes[..3].try_into().unwrap_or([0; 3])),
        14 => plugin.reset(),
        15 => plugin.voice_off(offset, key, event.b),
        16 => plugin.voice_tune(offset, key, event.values[0] as f32, event.b),
        _ => {}
    }
}

fn write_frame(out: &mut impl Write, kind: u16, payload: &[u8]) -> Result<(), String> {
    if payload.len() > MAX_CONTROL_BYTES {
        return Err("CLAP control payload exceeds the protocol limit".into());
    }
    out.write_all(&CONTROL_MAGIC).map_err(|e| e.to_string())?;
    out.write_all(&CONTROL_VERSION.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&kind.to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(&(payload.len() as u32).to_le_bytes()).map_err(|e| e.to_string())?;
    out.write_all(payload).map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())
}

fn read_frame(input: &mut impl Read) -> Result<(u16, Vec<u8>), String> {
    let mut header = [0; 12];
    input.read_exact(&mut header).map_err(|e| e.to_string())?;
    if header[..4] != CONTROL_MAGIC || u16::from_le_bytes([header[4], header[5]]) != CONTROL_VERSION {
        return Err("invalid CLAP control protocol header".into());
    }
    let kind = u16::from_le_bytes([header[6], header[7]]);
    let len = u32::from_le_bytes(header[8..12].try_into().map_err(|_| "invalid control frame length")?) as usize;
    if len > MAX_CONTROL_BYTES {
        return Err("CLAP control payload exceeds the protocol limit".into());
    }
    let mut payload = vec![0; len];
    input.read_exact(&mut payload).map_err(|e| e.to_string())?;
    Ok((kind, payload))
}

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn encode_params(params: &[(u32, f64)]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(params.len() * 12);
    for &(id, value) in params {
        put_u32(&mut bytes, id);
        put_f64(&mut bytes, value);
    }
    bytes
}

fn put_f64(out: &mut Vec<u8>, value: f64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_string(out: &mut Vec<u8>, value: &str) -> Result<(), String> {
    let len = u16::try_from(value.len()).map_err(|_| "CLAP metadata string is too long")?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(value.as_bytes());
    Ok(())
}

fn take_u32(input: &mut &[u8]) -> Result<u32, String> {
    if input.len() < 4 {
        return Err("truncated CLAP control integer".into());
    }
    let (head, rest) = input.split_at(4);
    *input = rest;
    Ok(u32::from_le_bytes(head.try_into().map_err(|_| "invalid integer")?))
}

fn take_f64(input: &mut &[u8]) -> Result<f64, String> {
    if input.len() < 8 {
        return Err("truncated CLAP control value".into());
    }
    let (head, rest) = input.split_at(8);
    *input = rest;
    Ok(f64::from_le_bytes(head.try_into().map_err(|_| "invalid number")?))
}

fn take_string(input: &mut &[u8]) -> Result<String, String> {
    if input.len() < 2 {
        return Err("truncated CLAP metadata string".into());
    }
    let len = u16::from_le_bytes([input[0], input[1]]) as usize;
    *input = &input[2..];
    if input.len() < len {
        return Err("truncated CLAP metadata string".into());
    }
    let (text, rest) = input.split_at(len);
    *input = rest;
    String::from_utf8(text.to_vec()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_state(stopped: bool) -> Arc<ProcessState> {
        Arc::new(ProcessState {
            audio: Arc::new(SharedMemory::create().unwrap()),
            remote: Mutex::new(RemoteState {
                params: Vec::new(),
                values: Vec::new(),
                extra_names: Vec::new(),
                state: Vec::new(),
                error: None,
            }),
            parameters: Mutex::new(ParamBridge::default()),
            editor: Mutex::new(RemoteEditor::default()),
            status: AtomicU8::new(1),
            stopped: AtomicBool::new(stopped),
            pending_since_ms: AtomicU64::new(0),
            last_response_ms: AtomicU64::new(now_ms()),
            request_lock: Mutex::new(()),
            reply: Mutex::new(None),
            reply_ready: Condvar::new(),
            latency: AtomicU32::new(0),
            tail: AtomicU32::new(0),
            instance_id: 1,
            started: Instant::now(),
        })
    }

    fn test_plugin(process: ProcessControl) -> IsolatedPlugin {
        IsolatedPlugin::new(
            Descriptor {
                format: host::Format::Clap,
                id: "test".into(),
                name: "test".into(),
                vendor: "Haze".into(),
                version: "1".into(),
                features: Vec::new(),
                kind: host::Kind::Instrument,
                path: PathBuf::new(),
            },
            process,
        )
    }

    #[test]
    fn shared_audio_mapping_validates_protocol_and_has_bounded_slots() {
        let mapping = SharedMemory::create().unwrap();
        assert_eq!(mapping.header().magic, MAGIC);
        assert_eq!(mapping.header().version, VERSION);
        assert_eq!(mapping.header().slots.len(), SLOT_COUNT);
        assert!(mapping.header().slots.iter().all(|slot| slot.state.load(Ordering::Relaxed) == EMPTY));
        let helper_mapping = SharedMemory::open(&mapping.path).unwrap();
        mapping.header().shutdown.store(1, Ordering::Release);
        assert_eq!(helper_mapping.header().shutdown.load(Ordering::Acquire), 1);
    }

    #[test]
    fn submitted_timestamp_is_visible_while_helper_owns_payload() {
        let host = SharedMemory::create().unwrap();
        let helper = SharedMemory::open(&host.path).unwrap();
        let producer = &host.header().slots[0];
        let consumer = &helper.header().slots[0];
        assert_eq!(producer.state.compare_exchange(EMPTY, WRITING, Ordering::Acquire, Ordering::Relaxed), Ok(EMPTY));
        // SAFETY: the host owns the slot while it is WRITING.
        unsafe { (*host.data_ptr(0)).sequence = 42 };
        producer.submitted_ms.store(123, Ordering::Relaxed);
        producer.state.store(READY, Ordering::Release);
        assert_eq!(consumer.state.compare_exchange(READY, PROCESSING, Ordering::Acquire, Ordering::Relaxed), Ok(READY));
        // SAFETY: the helper owns the slot while it is PROCESSING.
        unsafe { (*helper.data_ptr(0)).sequence = 43 };
        assert_eq!(producer.submitted_ms.load(Ordering::Relaxed), 123);
        consumer.state.store(DONE, Ordering::Release);
        assert_eq!(producer.state.load(Ordering::Acquire), DONE);
        // SAFETY: the helper has published DONE and the host has not returned the slot to EMPTY.
        assert_eq!(unsafe { host.data(0).sequence }, 43);
    }

    #[cfg(windows)]
    #[test]
    fn shared_audio_mapping_can_be_removed_while_both_process_views_are_open() {
        let host = SharedMemory::create().unwrap();
        let helper = SharedMemory::open(&host.path).unwrap();
        let path = host.path.clone();

        remove_shared_audio_file(&path).unwrap();
        assert!(!path.exists());
        assert_eq!(helper.header().magic, MAGIC);

        drop(helper);
        drop(host);
    }

    #[test]
    fn closed_control_pipe_requests_worker_shutdown() {
        let (tx, rx) = mpsc::sync_channel(1);
        control_command_reader(std::io::empty(), tx);
        assert_eq!(rx.recv().unwrap(), (CMD_SHUTDOWN, Vec::new()));
    }

    #[test]
    fn stopped_helper_uses_nonblocking_instrument_and_effect_fallbacks() {
        let mut plugin = test_plugin(ProcessControl {
            tx: None,
            state: test_state(true),
            monitor: None,
            writer: None,
            reader: None,
        });
        let mut left = [1.0; 64];
        let mut right = [1.0; 64];
        plugin.render(48_000, &mut left, &mut right, &mut [], None, false);
        assert_eq!(left, [0.0; 64]);
        assert_eq!(right, [0.0; 64]);

        left.fill(0.5);
        right.fill(-0.5);
        plugin.render(48_000, &mut left, &mut right, &mut [], None, true);
        assert_eq!(left, [0.5; 64]);
        assert_eq!(right, [-0.5; 64]);
    }

    #[test]
    fn control_frames_round_trip_and_reject_wrong_versions() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, CMD_LOAD_STATE, b"state").unwrap();
        assert_eq!(read_frame(&mut bytes.as_slice()).unwrap(), (CMD_LOAD_STATE, b"state".to_vec()));
        bytes[4] = 0;
        assert!(read_frame(&mut bytes.as_slice()).is_err());
    }

    #[test]
    fn isolated_editor_opens_and_closes_without_waiting_on_the_helper() {
        let state = test_state(false);
        state.editor.lock().unwrap().supported = true;
        let (tx, rx) = mpsc::sync_channel(4);
        let mut plugin = test_plugin(ProcessControl {
            tx: Some(tx),
            state: state.clone(),
            monitor: None,
            writer: None,
            reader: None,
        });
        let parent = std::ptr::dangling_mut::<c_void>();
        assert!(plugin.open_editor(parent, 1.0).is_ok());
        assert!(plugin.editor_open());
        assert_eq!(plugin.editor_size(), None);
        assert!(matches!(rx.try_recv().unwrap(), ControlCommand::OpenEditor { .. }));

        let mut response = Vec::new();
        let mut size = 640u32.to_le_bytes().to_vec();
        size.extend_from_slice(&480u32.to_le_bytes());
        write_frame(&mut response, MSG_EDITOR_OPENED, &size).unwrap();
        state.audio.header().shutdown.store(1, Ordering::Release);
        control_reader(response.as_slice(), state.clone());
        assert_eq!(plugin.editor_size(), Some((640, 480)));

        plugin.close_editor();
        assert!(plugin.editor_open(), "the parent must survive until the helper closes");
        assert!(matches!(rx.try_recv().unwrap(), ControlCommand::CloseEditor));
        response.clear();
        write_frame(&mut response, MSG_EDITOR_CLOSED, &[]).unwrap();
        control_reader(response.as_slice(), state);
        assert!(!plugin.editor_open());
        assert_eq!(plugin.editor_size(), None);
    }

    #[test]
    fn reopening_after_a_scale_change_ignores_the_previous_close_acknowledgement() {
        let state = test_state(false);
        state.editor.lock().unwrap().supported = true;
        let (tx, _rx) = mpsc::sync_channel(4);
        let mut plugin = test_plugin(ProcessControl {
            tx: Some(tx),
            state: state.clone(),
            monitor: None,
            writer: None,
            reader: None,
        });
        let parent = std::ptr::dangling_mut::<c_void>();
        assert!(plugin.open_editor(parent, 1.0).is_ok());
        plugin.close_editor();
        assert!(plugin.open_editor(parent, 1.5).is_ok());
        let mut response = Vec::new();
        write_frame(&mut response, MSG_EDITOR_CLOSED, &[]).unwrap();
        state.audio.header().shutdown.store(1, Ordering::Release);
        control_reader(response.as_slice(), state);
        assert!(plugin.editor_open());
        assert_eq!(plugin.editor_size(), None);
    }

    #[test]
    fn isolated_editor_failure_exposes_the_reason() {
        let state = test_state(false);
        state.editor.lock().unwrap().supported = true;
        let (tx, _rx) = mpsc::sync_channel(4);
        let mut plugin = test_plugin(ProcessControl {
            tx: Some(tx),
            state: state.clone(),
            monitor: None,
            writer: None,
            reader: None,
        });
        assert!(plugin.open_editor(std::ptr::dangling_mut::<c_void>(), 1.0).is_ok());
        let mut response = Vec::new();
        write_frame(&mut response, MSG_EDITOR_FAILED, b"Parent rejected").unwrap();
        state.audio.header().shutdown.store(1, Ordering::Release);
        control_reader(response.as_slice(), state);
        assert!(!plugin.editor_open());
        assert_eq!(plugin.editor_unavailable_reason().as_deref(), Some("Parent rejected"));
    }

    #[test]
    fn parameter_edits_enqueue_without_waiting_for_the_helper() {
        let state = test_state(false);
        {
            let mut remote = state.remote.lock().unwrap();
            remote.params.push(ParamInfo {
                id: 42,
                name: "Cutoff".into(),
                unit: String::new(),
                group: String::new(),
                min: 0.0,
                max: 1.0,
                default: 0.5,
                steps: 0,
                automatable: true,
                read_only: false,
                hidden: false,
                bypass: false,
                enumerated: false,
            });
            remote.values.push((42, 0.5));
        }
        let (tx, rx) = mpsc::sync_channel(4);
        let mut plugin = test_plugin(ProcessControl { tx: Some(tx), state, monitor: None, writer: None, reader: None });
        plugin.param(12, 42, 0.25);
        assert!(plugin.set_param(42, 0.75));
        assert_eq!(plugin.param_value(42), Some(0.75));
        assert!(plugin.pending_params().is_empty());
        let ControlCommand::SetParam { id, value, pending, .. } = rx.try_recv().unwrap() else {
            panic!("expected an asynchronous parameter edit");
        };
        assert_eq!((id, value), (42, 0.75));
        assert_eq!(pending, [(42, 0.25)]);
        assert!(!plugin.set_param(42, f64::NAN));
        assert!(!plugin.set_param(99, 0.5));
    }

    #[test]
    fn snapshot_waits_for_the_reply_and_does_not_replay_flushed_parameters() {
        let state = test_state(false);
        let (tx, rx) = mpsc::sync_channel(4);
        let mut plugin = test_plugin(ProcessControl {
            tx: Some(tx),
            state: state.clone(),
            monitor: None,
            writer: None,
            reader: None,
        });
        plugin.param(12, 42, 0.75);
        plugin.note_on(0, 60, 1.0);
        let helper = std::thread::spawn(move || {
            let ControlCommand::SaveState(params) = rx.recv_timeout(Duration::from_secs(2)).unwrap() else {
                panic!("expected a snapshot");
            };
            assert_eq!(params, [(42, 0.75)]);
            *state.reply.lock().unwrap() = Some(ControlReply::Saved(vec![1, 2, 3]));
            state.reply_ready.notify_all();
        });
        assert_eq!(plugin.save_state(), Some(vec![1, 2, 3]));
        helper.join().unwrap();
        assert!(plugin.pending_params().is_empty());
        assert_eq!(plugin.events.len(), 2, "notes remain queued for the next audio block");
    }

    #[test]
    fn audio_barrier_waits_for_previously_published_slots() {
        let audio = Arc::new(SharedMemory::create().unwrap());
        audio.header().slots[0].state.store(READY, Ordering::Release);
        let helper_audio = audio.clone();
        let helper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(5));
            helper_audio.header().slots[0].state.store(DONE, Ordering::Release);
        });
        wait_audio_idle(&audio).unwrap();
        helper.join().unwrap();
        assert_eq!(audio.header().slots[0].state.load(Ordering::Acquire), DONE);
    }

    #[test]
    fn transport_round_trips_loop_and_playing_flags() {
        let original = TransportInfo {
            playing: true,
            tempo: 128.0,
            frame: 33,
            beats: 4.5,
            bar_start: 4.0,
            bar: 2,
            numerator: 7,
            denominator: 8,
            looping: Some((4.0, 8.0)),
        };
        assert_eq!(TransportInfo::from(WireTransport::from(original)), original);
    }
}
