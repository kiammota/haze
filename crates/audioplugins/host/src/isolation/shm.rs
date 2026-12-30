// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Format-neutral shared-memory audio, event, and transport ring for isolated plugin workers.
//!
//! All real-time audio traffic crosses a bounded, fixed-size memory-mapped ring of slots.
//! The audio callback never allocates, never serializes variable-length payloads, and never
//! blocks waiting for the worker process in live playback mode.

use std::cell::UnsafeCell;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use engine::{ChannelLevels, NoteLevels, TransportInfo};
use memmap2::{MmapMut, MmapOptions};

pub const MAGIC: [u8; 8] = *b"HZAUDP01";
pub const VERSION: u32 = 5;
pub const MAX_FRAMES: usize = 1024;
pub const MAX_EVENTS: usize = 256;
pub const INPUT_CHANNELS: usize = 4;
pub const OUTPUT_CHANNELS: usize = 16;
pub const SLOT_COUNT: usize = 64;
/// Initial nominal block estimate used only before `prepare()` or the first audio callback.
pub const DEFAULT_NOMINAL_BLOCK: u32 = 128;

pub const EMPTY: u32 = 0;
pub const READY: u32 = 1;
pub const PROCESSING: u32 = 2;
pub const DONE: u32 = 3;
pub const WRITING: u32 = 4;

static NEXT_MAP: AtomicU64 = AtomicU64::new(1);

#[repr(C)]
pub struct SharedHeader {
    pub magic: [u8; 8],
    pub version: u32,
    pub shutdown: AtomicU32,
    /// Control operations that require a drained ring temporarily stop submissions.
    pub control_paused: AtomicU32,
    /// Worker main-thread operation, zero when the message loop is idle.
    pub main_activity: AtomicU32,
    pub main_activity_us: AtomicU64,
    pub main_thread_id: AtomicU32,
    pub audio_thread_id: AtomicU32,
    /// Monotonic work sequence incremented by the host when a slot becomes READY or on shutdown.
    /// Used directly as a cross-process futex word on Linux.
    pub work_seq: AtomicU32,
    /// Set to 1 while the worker audio thread is parked waiting for work; 0 otherwise.
    pub worker_waiting: AtomicU32,
    pub dropped_blocks: AtomicU32,
    pub underruns: AtomicU32,
    pub dropped_events: AtomicU32,
    pub processed_blocks: AtomicU64,
    pub process_time_us_total: AtomicU64,
    pub max_process_time_us: AtomicU64,
    pub wakeup_us_total: AtomicU64,
    pub max_wakeup_us: AtomicU64,
    pub turnaround_us_total: AtomicU64,
    pub max_turnaround_us: AtomicU64,
    pub active_voices: AtomicU32,
    pub slots: [AudioSlot; SLOT_COUNT],
}

#[repr(C, align(64))]
pub struct AudioSlot {
    pub state: AtomicU32,
    pub submitted_ms: AtomicU64,
    pub submitted_us: AtomicU64,
    pub data: UnsafeCell<SlotData>,
}

#[repr(C)]
pub struct SlotData {
    pub sequence: u64,
    pub frame: u64,
    pub frames: u32,
    pub rate: u32,
    pub effect: u32,
    /// Offline blocks may wait briefly for control operations without losing events.
    pub offline: u32,
    pub event_count: u32,
    pub extra_outputs: u32,
    pub transport_valid: u32,
    /// Set by the worker only after successful processing of this block.
    pub output_valid: u32,
    pub transport: WireTransport,
    pub events: [WireEvent; MAX_EVENTS],
    pub input: [[f32; MAX_FRAMES]; INPUT_CHANNELS],
    pub output: [[f32; MAX_FRAMES]; OUTPUT_CHANNELS],
}

/// Wire event kinds transferred with sample-accurate offsets inside each audio slot.
pub mod event_kind {
    pub const NOTE_ON: u32 = 1;
    pub const NOTE_OFF: u32 = 2;
    pub const NOTE_ON_FROM: u32 = 3;
    pub const NOTE_START: u32 = 4;
    pub const CHOKE: u32 = 5;
    pub const VOICE_START: u32 = 6;
    pub const VOICE_GAIN: u32 = 7;
    pub const VOICE_CHOKE: u32 = 8;
    pub const TUNE: u32 = 9;
    pub const SET_BEND_RANGE: u32 = 10;
    pub const PARAM: u32 = 11;
    pub const CHANNEL_LEVELS: u32 = 12;
    pub const MIDI: u32 = 13;
    pub const RESET: u32 = 14;
    pub const VOICE_OFF: u32 = 15;
    pub const VOICE_TUNE: u32 = 16;
    pub const MIXER_MIDI_FX: u32 = 17;
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct WireEvent {
    pub kind: u32,
    pub offset: u32,
    pub a: u32,
    pub b: u32,
    pub flags: u32,
    pub bytes: [u8; 4],
    pub values: [f64; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct WireTransport {
    pub flags: u32,
    pub frame: u64,
    pub tempo: f64,
    pub beats: f64,
    pub bar_start: f64,
    pub bar: i32,
    pub numerator: u16,
    pub denominator: u16,
    pub loop_start: f64,
    pub loop_end: f64,
}

// SAFETY: atomic slot states enforce single-owner access to each SlotData:
// host writes during WRITING (EMPTY -> WRITING -> READY), worker reads/writes during
// PROCESSING (READY -> PROCESSING -> DONE), and host reads DONE before returning to EMPTY.
unsafe impl Sync for AudioSlot {}
// SAFETY: fields are either atomics or guarded by the atomic slot-state protocol.
unsafe impl Sync for SharedHeader {}

pub struct SharedMemory {
    map: Option<MmapMut>,
    file: Option<File>,
    pub path: PathBuf,
    unlink_on_drop: bool,
    #[cfg(windows)]
    wake_event: *mut std::ffi::c_void,
}

// SAFETY: `map` is only accessed through the atomic slot-state protocol; path/file are immutable after setup.
unsafe impl Send for SharedMemory {}
// SAFETY: see `Send`.
unsafe impl Sync for SharedMemory {}

impl SharedMemory {
    pub fn create(prefix: &str) -> Result<SharedMemory, String> {
        let (path, file) = create_map_file(prefix)?;
        let len = std::mem::size_of::<SharedHeader>();
        file.set_len(len as u64).map_err(|e| e.to_string())?;
        let mut map =
            unsafe { MmapOptions::new().len(len).map_mut(&file) }.map_err(|e| e.to_string())?;
        map.fill(0);
        let header = map.as_mut_ptr().cast::<SharedHeader>();
        unsafe {
            std::ptr::addr_of_mut!((*header).magic).write(MAGIC);
            std::ptr::addr_of_mut!((*header).version).write(VERSION);
            std::ptr::addr_of_mut!((*header).shutdown).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).control_paused).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).main_activity).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).main_activity_us).write(AtomicU64::new(0));
            std::ptr::addr_of_mut!((*header).main_thread_id).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).audio_thread_id).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).work_seq).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).worker_waiting).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).dropped_blocks).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).underruns).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).dropped_events).write(AtomicU32::new(0));
            std::ptr::addr_of_mut!((*header).processed_blocks).write(AtomicU64::new(0));
            std::ptr::addr_of_mut!((*header).process_time_us_total).write(AtomicU64::new(0));
            std::ptr::addr_of_mut!((*header).max_process_time_us).write(AtomicU64::new(0));
            std::ptr::addr_of_mut!((*header).wakeup_us_total).write(AtomicU64::new(0));
            std::ptr::addr_of_mut!((*header).max_wakeup_us).write(AtomicU64::new(0));
            std::ptr::addr_of_mut!((*header).turnaround_us_total).write(AtomicU64::new(0));
            std::ptr::addr_of_mut!((*header).max_turnaround_us).write(AtomicU64::new(0));
            std::ptr::addr_of_mut!((*header).active_voices).write(AtomicU32::new(0));
            for slot in 0..SLOT_COUNT {
                std::ptr::addr_of_mut!((*header).slots[slot].state).write(AtomicU32::new(EMPTY));
                std::ptr::addr_of_mut!((*header).slots[slot].submitted_ms).write(AtomicU64::new(0));
                std::ptr::addr_of_mut!((*header).slots[slot].submitted_us).write(AtomicU64::new(0));
            }
        }
        #[cfg(windows)]
        let wake_event = {
            let event = create_wake_event(&path);
            if event.is_null() {
                let error = std::io::Error::last_os_error();
                drop(map);
                drop(file);
                let _ = std::fs::remove_file(&path);
                return Err(format!("cannot create plugin worker wake event: {error}"));
            }
            event
        };
        Ok(SharedMemory {
            map: Some(map),
            file: Some(file),
            path,
            unlink_on_drop: true,
            #[cfg(windows)]
            wake_event,
        })
    }

    pub fn open(path: &Path) -> Result<SharedMemory, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        let len = std::mem::size_of::<SharedHeader>();
        if file.metadata().map_err(|e| e.to_string())?.len() < len as u64 {
            return Err("shared audio mapping is truncated".into());
        }
        let map =
            unsafe { MmapOptions::new().len(len).map_mut(&file) }.map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let wake_event = {
            let event = open_wake_event(path);
            if event.is_null() {
                return Err(format!(
                    "cannot open plugin worker wake event: {}",
                    std::io::Error::last_os_error()
                ));
            }
            event
        };
        let shared = SharedMemory {
            map: Some(map),
            file: Some(file),
            path: path.to_path_buf(),
            unlink_on_drop: false,
            #[cfg(windows)]
            wake_event,
        };
        let header = shared.header();
        if header.magic != MAGIC || header.version != VERSION {
            return Err("unsupported shared audio protocol".into());
        }
        Ok(shared)
    }

    pub fn header(&self) -> &SharedHeader {
        unsafe {
            &*self
                .map
                .as_ref()
                .expect("mapped audio")
                .as_ptr()
                .cast::<SharedHeader>()
        }
    }

    /// # Safety
    /// Caller must hold logical ownership of `slot` under the atomic state protocol.
    pub unsafe fn data(&self, slot: usize) -> &SlotData {
        unsafe { &*self.header().slots[slot].data.get() }
    }

    pub fn data_ptr(&self, slot: usize) -> *mut SlotData {
        self.header().slots[slot].data.get()
    }

    /// Non-blocking host-side notification that a slot is READY (or shutdown was requested).
    /// Safe for the real-time audio thread: never allocates and only issues a fast OS wake
    /// when the worker thread has parked itself (`worker_waiting != 0`).
    #[inline]
    pub fn signal_work(&self) {
        let header = self.header();
        header.work_seq.fetch_add(1, Ordering::SeqCst);
        #[cfg(any(target_os = "linux", windows))]
        if header.worker_waiting.load(Ordering::SeqCst) == 0 {
            return;
        }
        #[cfg(target_os = "linux")]
        unsafe {
            // Shared (non-private) FUTEX_WAKE across host and worker processes.
            libc::syscall(
                libc::SYS_futex,
                &header.work_seq as *const AtomicU32,
                libc::FUTEX_WAKE,
                1i32,
                std::ptr::null::<libc::timespec>(),
                std::ptr::null::<u32>(),
                0i32,
            );
        }
        #[cfg(windows)]
        if !self.wake_event.is_null() {
            unsafe {
                windows_sys::Win32::System::Threading::SetEvent(self.wake_event);
            }
        }
    }

    /// Worker-side OS park until `work_seq != expected_seq` or `timeout_ms` elapses.
    pub fn wait_work(&self, expected_seq: u32, timeout_ms: u32) {
        #[cfg(target_os = "linux")]
        {
            let header = self.header();
            let ts = libc::timespec {
                tv_sec: (timeout_ms / 1000) as libc::time_t,
                tv_nsec: ((timeout_ms % 1000) as libc::c_long) * 1_000_000,
            };
            unsafe {
                // Shared (non-private) FUTEX_WAIT across processes.
                libc::syscall(
                    libc::SYS_futex,
                    &header.work_seq as *const AtomicU32,
                    libc::FUTEX_WAIT,
                    expected_seq,
                    &ts as *const libc::timespec,
                    std::ptr::null::<u32>(),
                    0i32,
                );
            }
        }
        #[cfg(windows)]
        {
            let _ = expected_seq;
            if !self.wake_event.is_null() {
                unsafe {
                    windows_sys::Win32::System::Threading::WaitForSingleObject(
                        self.wake_event,
                        timeout_ms,
                    );
                }
            }
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = expected_seq;
            // macOS and other Unix targets poll because they lack the shared
            // futex or Windows event used by the other implementations.
            let sleep_us = if timeout_ms <= 2 { 50 } else { 250 };
            std::thread::sleep(std::time::Duration::from_micros(sleep_us));
        }
    }
}

impl Drop for SharedMemory {
    fn drop(&mut self) {
        #[cfg(windows)]
        if !self.wake_event.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.wake_event);
            }
            self.wake_event = std::ptr::null_mut();
        }
        drop(self.map.take());
        drop(self.file.take());
        if self.unlink_on_drop {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
fn wake_event_name(path: &Path) -> Vec<u16> {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("haze");
    let mut name: Vec<u16> = format!(r"Local\haze-wake-{stem}").encode_utf16().collect();
    name.push(0);
    name
}

#[cfg(windows)]
fn create_wake_event(path: &Path) -> *mut std::ffi::c_void {
    let name = wake_event_name(path);
    unsafe {
        windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 0, 0, name.as_ptr())
    }
}

#[cfg(windows)]
fn open_wake_event(path: &Path) -> *mut std::ffi::c_void {
    let name = wake_event_name(path);
    // EVENT_MODIFY_STATE (0x0002) | SYNCHRONIZE (0x0010_0000)
    unsafe { windows_sys::Win32::System::Threading::OpenEventW(0x0010_0002, 0, name.as_ptr()) }
}

fn create_map_file(prefix: &str) -> Result<(PathBuf, File), String> {
    for _ in 0..16 {
        let id = NEXT_MAP.fetch_add(1, Ordering::Relaxed);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "haze-{prefix}-{}-{nonce}-{id}.map",
            std::process::id()
        ));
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

pub fn make_event(kind: u32, offset: u32, a: u32, b: u32, values: [f64; 8]) -> WireEvent {
    WireEvent {
        kind,
        offset,
        a,
        b,
        values,
        ..WireEvent::default()
    }
}

pub fn make_note_event(
    kind: u32,
    offset: u32,
    key: u8,
    velocity: f32,
    range: (f32, f32),
    levels: NoteLevels,
    voice: u32,
) -> WireEvent {
    let (start, end) = range;
    let mut ev = make_event(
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
    ev.bytes[0] = levels.channel;
    ev.bytes[1] = u8::from(levels.reverse);
    ev
}

pub fn apply_event(plugin: &mut dyn crate::Plugin, ev: WireEvent, effect: bool) {
    let offset = ev.offset;
    let key = ev.a.min(127) as u8;
    let velocity = ev.values[0] as f32;
    let levels = NoteLevels {
        pan: ev.values[3] as f32,
        mod_x: ev.values[4] as f32,
        mod_y: ev.values[5] as f32,
        channel: ev.bytes[0],
        reverse: ev.bytes[1] != 0,
    };
    match ev.kind {
        event_kind::NOTE_ON => plugin.note_on(offset, key, velocity),
        event_kind::NOTE_OFF => plugin.note_off(offset, key),
        event_kind::NOTE_ON_FROM => plugin.note_on_from(offset, key, velocity, ev.values[1] as f32),
        event_kind::NOTE_START => {
            plugin.note_start(offset, key, velocity, ev.values[1] as f32, levels)
        }
        event_kind::CHOKE => plugin.choke(offset, key),
        event_kind::VOICE_START => plugin.voice_start(
            offset,
            key,
            velocity,
            ev.values[1] as f32,
            ev.values[2] as f32,
            levels,
            ev.b,
        ),
        event_kind::VOICE_GAIN => plugin.voice_gain(offset, ev.a, velocity),
        event_kind::VOICE_CHOKE => plugin.voice_choke(offset, key, ev.b),
        event_kind::TUNE => plugin.tune(offset, key, ev.values[0] as f32),
        event_kind::SET_BEND_RANGE => plugin.set_bend_range(ev.a),
        event_kind::PARAM => {
            if effect {
                plugin.param_fx(offset, ev.a, ev.values[0]);
            } else {
                plugin.param(offset, ev.a, ev.values[0]);
            }
        }
        event_kind::CHANNEL_LEVELS => {
            let _ = plugin.channel_levels(ChannelLevels {
                volume: ev.values[0] as f32,
                pan: ev.values[1] as f32,
                mod_x: ev.values[2] as f32,
                mod_y: ev.values[3] as f32,
            });
        }
        event_kind::MIDI => plugin.midi(offset, ev.bytes[..3].try_into().unwrap_or([0; 3])),
        event_kind::RESET => {
            if effect {
                plugin.reset_fx();
            } else {
                plugin.reset();
            }
        }
        event_kind::VOICE_OFF => plugin.voice_off(offset, key, ev.b),
        event_kind::VOICE_TUNE => plugin.voice_tune(offset, key, ev.values[0] as f32, ev.b),
        event_kind::MIXER_MIDI_FX => {
            let msg = engine::MixerMidi {
                offset,
                port: ev.a as u8,
                bytes: ev.bytes[..3].try_into().unwrap_or([0; 3]),
            };
            plugin.mixer_midi_fx(&[msg]);
        }
        _ => {}
    }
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
