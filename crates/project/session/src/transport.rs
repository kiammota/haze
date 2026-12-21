// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Playback: an audio thread that owns the output stream and the engines.
//!
//! One state machine, `State` (stopped / playing / paused), published in `Shared`:
//! - **Play** starts the pattern or the playlist from a start tick (a pattern loops inside the engine, the
//!   playlist plays out and stops by itself). A jump of the position while playing is a new Play there (a new
//!   engine). Before the first block, the hosted instruments are reset, the hosted effects too with "Reset plugins
//!   on transport"; with "Play truncated notes on transport" the notes under way at the start tick sound from there
//!   (`Starts`; spec: ui/settings-choices.md "Transport: Play truncated notes and Reset plugins").
//! - **Pause** holds the engine where it is (`Engine::pause`: the sampler channels fade out over a few milliseconds,
//!   the hosted instruments are let go of their notes, and they and the effects ring on); **Resume** fades back in
//!   from that exact place.
//! - **Stop** holds the engine as Pause does and rewinds to the start; the hosted plugins' tails ring out
//!   (`Ringing`), and every hosted plugin is reset once they are quiet (`Instrument::reset`: nothing frozen comes back
//!   later). It also ends live notes and previews.
//!
//! The UI sets the state at once (so a double click behaves), then sends the matching command; commands are
//! applied in order on the audio thread. `generation` counts play / stop requests: a song that finishes after a
//! newer request must not stop it.
//!
//! Everything plays on one stream (`Stream`), which lasts as long as the output device is open: its feeder thread
//! renders whole ticks of whichever engine it has (the playback, the live engine, a stopped playback ringing out)
//! into a lock-free queue, and the device callback only copies from it (spec: audio/implementing.md "Playing live"),
//! so a busy engine (an edit being swapped in, a heavy tick) never costs a silent block. The queue keeps one device
//! block and a margin queued (one block more, but 3 to 6 ms: `margin`); a block it could not fill counts as an
//! underrun (`Transport::underruns`). Play, Stop and live notes hand the feeder another engine (`Stream::swap`): what
//! the one before left queued fades out, and no stream, thread or device is opened for them. The hosted plugins are
//! only ever processed by that feeder, one engine at a time; the resets an engine asks for are made before its first
//! tick.
//!
//! The stream plays through the output device (`device::OutputDevice`, which also mixes the previews' stream: an
//! ASIO driver serves one stream per program). It opens with the audio settings (`audio_cfg`: device, rate, buffer
//! length) when a sound first needs it and stays open, silent when nothing plays (spec: audio/devices.md §2.3), until
//! Auto close; `reopen` moves the running playback onto the device opened with new settings at the position heard.
//!
//! `update` swaps in an edited snapshot at the current position (decoded samples stay cached in the library).
//! `preview` plays one note once on the previews' stream, whose engines host no plugins: previews of plugin channels
//! play as timed live notes.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::device::{DeviceInfo, OutputDevice};
mod export;
mod feeder;
mod preparation;
mod queue;
mod renderer;
mod residency;

use engine::{Engine, PlayMode, SampleLibrary, SharedEffect, SharedInstrument};
use model::Project;
use feeder::{FeedThread, Feeder, MARGIN_MAX};
pub use feeder::raise_priority;
use queue::{Queue, QUEUE_SAMPLES, QUEUE_TICKS};
use renderer::{MasterBusTap, Renderer};

type ExportResult = Result<(f64, Vec<PathBuf>), String>;
/// Clock, sample rate and completed waveform bins.
pub type WaveformBatch = (u64, u32, Vec<(u64, Vec<[f32; 2]>)>);

/// Transport state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Stopped,
    Playing,
    Paused,
}

const STOPPED: u8 = 0;
const PLAYING: u8 = 1;
const PAUSED: u8 = 2;

/// Below this peak (-60 dBFS) a block is silence: a dropout there is not heard (`Transport::heard_dropouts`).
const SILENT: f32 = 0.001;
/// A device underrun this soon after a block that was not silent is heard.
const HEARD_WITHIN: Duration = Duration::from_millis(250);

/// Sound reached the device within `HEARD_WITHIN` (`Shared::sound_at`).
fn sound_lately(shared: &Shared) -> bool {
    let at = shared.sound_at.load(Ordering::Relaxed);
    at != 0 && now_ms().saturating_sub(at) <= HEARD_WITHIN.as_millis() as u64
}

/// Milliseconds since the first call, for `Shared::sound_at`.
fn now_ms() -> u64 {
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}
/// How long a stopped stream stays alive to finish its fade before it is dropped.
const CLOSE_AFTER: Duration = Duration::from_millis(40);
/// A stopped playback rings out its effects' tails (spec: audio/transport.md "Stop") until its output has stayed below
/// -96 dB (the engine's quiet, as an export's tail) for `RING_QUIET`, at most `RING_MAX` (an export's longest tail).
const RING_QUIET: Duration = Duration::from_secs(3);
const RING_MAX: Duration = Duration::from_secs(30);
const RING_QUIET_LEVEL: f32 = 1.584_893_1e-5;
/// State the UI reads every frame.
#[derive(Default)]
pub struct Shared {
    #[cfg(any(test, feature = "test-util"))]
    signal_check: AtomicBool,
    #[cfg(any(test, feature = "test-util"))]
    signal_blocks: AtomicU64,
    #[cfg(any(test, feature = "test-util"))]
    silent_blocks: AtomicU64,
    /// Stops the audio command loop without processing stale queued edits on exit.
    shutdown: AtomicBool,
    #[cfg(test)]
    prepared_ready: AtomicU64,
    #[cfg(test)]
    prepared_hits: AtomicU64,
    #[cfg(test)]
    feed_ready: AtomicU64,
    wave_enabled: AtomicBool,
    wave_clock: AtomicU64,
    wave_bins: Mutex<WaveQueue>,
    /// Audio-clip peaks accumulated by the playback feeder for Playlist indicators.
    playlist_peaks: Mutex<Vec<f32>>,
    /// Peak delivered by the preview stream since the browser last read it (f32 bits).
    preview_peak: AtomicU32,
    state: AtomicU8,
    /// Counts play and stop requests (see the module docs).
    generation: AtomicU64,
    /// The running playback is the playlist (else one pattern).
    song: AtomicBool,
    /// The pattern the running pattern playback plays (`switch_pattern` changes it); meaningful while not `song`.
    pattern: AtomicU16,
    /// The song's loop points, start << 32 | end in ticks (0 = the whole song): the playlist's time selection.
    loop_range: AtomicU64,
    /// A quantized song jump for the playing song: unit << 32 | target in ticks (0 = none; `jump_on`).
    jump: AtomicU64,
    /// Paused by a Marker pause: its tick + 1 (0 = not); after Resume, the same for the app to take as the playback's
    /// start (spec: audio/transport.md "Time markers in SONG mode").
    marker_hold: AtomicU64,
    marker_resumed: AtomicU64,
    /// Playback position in frames of the output stream.
    position: AtomicU64,
    /// Playback position in ticks (f64 bits): what every playhead and the time display show. A pattern wraps.
    tick: AtomicU64,
    /// The tempo the playback plays at (f64 bits; 0 = none yet): tempo automation moves it.
    tempo: AtomicU64,
    sample_rate: AtomicU32,
    /// An export is running, its progress in 1/1000 of the song, and its outcome once done.
    exporting: AtomicBool,
    export_permille: AtomicU32,
    /// Abort (`Transport::abort_export`): the running export stops at its next block.
    export_abort: AtomicBool,
    export_result: Mutex<Option<ExportResult>>,
    /// Peak of the last Master Bus block, f32 bits, per side.
    peak_l: AtomicU32,
    peak_r: AtomicU32,
    /// RMS of the last Master Bus block, f32 bits, per side.
    rms_l: AtomicU32,
    rms_r: AtomicU32,
    /// Monotonic counter of Master Bus blocks published by `MasterBusTap` (0 until first block).
    master_block: AtomicU64,
    /// Max Master Bus peak (f32 bits) since the last `take_track_peaks` call (includes audition/preview).
    mixer_master_l: AtomicU32,
    mixer_master_r: AtomicU32,
    error: Mutex<Option<String>>,
    /// Notes playing now, as (channel index, key); written by the audio callback.
    sounding: Mutex<Vec<(u16, u16)>>,
    /// The last samples that left the stream that plays, for the toolbar monitor and meter.
    tap: Mutex<Tap>,
    /// The playback's last block: how the position moves through it while the device plays it (`Transport::tick`).
    pace: Mutex<Option<Pace>>,
    /// Peaks per mixer track (L, R) since the mixer meters last read them (`TrackPeaks`).
    tracks: Mutex<TrackPeaks>,
    /// Device blocks the queue could not fill since the program started.
    underruns: AtomicU64,
    /// Those of them that cut into sound: the block before the gap, or the one rendered with it, was not silent
    /// (`SILENT`). The rest happened over silence and were not heard.
    heard: AtomicU64,
    /// Those of them where a hosted plugin missed its tick.
    plugin_late: AtomicU64,
    /// Those of them where the queue was empty (the feeder was late), and the device's own.
    feeder_late: AtomicU64,
    device_late: AtomicU64,
    /// Nanoseconds the feeder of the stream that plays spent rendering since the program started.
    render_ns: AtomicU64,
    /// Longest single playback tick, including time the feeder was descheduled.
    render_max_ns: AtomicU64,
    /// When a stream last handed the device a block that was not silent (`now_ms`; 0: never).
    sound_at: AtomicU64,
    /// How far the stream that plays renders ahead of the device.
    ahead: AheadStats,
    /// Time spent rendering per second of audio (f32 bits), over the last quarter second of playback.
    load: AtomicU32,
    /// Frames the device asked for in its last block.
    block: AtomicU32,
    /// The output device the stream that plays opened.
    opened: Mutex<Option<DeviceInfo>>,
    /// The last playback's use of the workers: the next one, after a jump, starts from it (`Engine::set_load_gate`).
    gate: Mutex<Option<engine::LoadGate>>,
    /// An instrument's editor is open (`Transport::listen`).
    listening: AtomicBool,
    /// Each running stream's engine voices (its feeder writes them after every fill; a stream that closed drops its
    /// counter). Spec: audio/voices.md §5.
    engine_voices: Mutex<Vec<Weak<AtomicU32>>>,
    /// Disk recording into mixer tracks: where the playback's armed tracks hand their takes (`Transport::record_tracks`).
    record: Mutex<Option<Arc<dyn engine::RecordTap>>>,
    /// Tests: how many times this transport's device opened (`Transport::device_opens`).
    #[cfg(any(test, feature = "test-util"))]
    device_opens: Arc<AtomicU64>,
}

#[derive(Default)]
struct WaveQueue {
    pending: std::collections::VecDeque<(u64, Vec<[f32; 2]>)>,
    spare: Vec<Vec<[f32; 2]>>,
}

/// The frames queued when the device asked for a block, since they were last taken (`AheadStats::take`): what the
/// engine rendered ahead of the device, so what an edit or a note played by hand waits for before the device has it.
pub struct Ahead {
    pub min: u64,
    pub max: u64,
    pub mean: f64,
    pub blocks: u64,
    /// The longest time between two blocks, µs: a driver that stalled (and then catches up) shows here.
    pub gap: u64,
}

/// `Ahead`, gathered by the device's callback.
struct AheadStats {
    min: AtomicU64,
    max: AtomicU64,
    sum: AtomicU64,
    blocks: AtomicU64,
    gap: AtomicU64,
}

impl Default for AheadStats {
    fn default() -> Self {
        AheadStats {
            min: AtomicU64::new(u64::MAX),
            max: AtomicU64::new(0),
            sum: AtomicU64::new(0),
            blocks: AtomicU64::new(0),
            gap: AtomicU64::new(0),
        }
    }
}

impl AheadStats {
    /// One block: the frames queued when the device asked, and the time since the block before (`None`: the first).
    fn record(&self, frames: u64, gap: Option<Duration>) {
        self.min.fetch_min(frames, Ordering::Relaxed);
        self.max.fetch_max(frames, Ordering::Relaxed);
        self.sum.fetch_add(frames, Ordering::Relaxed);
        self.blocks.fetch_add(1, Ordering::Relaxed);
        if let Some(g) = gap {
            self.gap.fetch_max(g.as_micros() as u64, Ordering::Relaxed);
        }
    }

    /// What was gathered since the last call (`None`: no block), and starts again.
    fn take(&self) -> Option<Ahead> {
        let blocks = self.blocks.swap(0, Ordering::Relaxed);
        let sum = self.sum.swap(0, Ordering::Relaxed);
        let (min, max) = (self.min.swap(u64::MAX, Ordering::Relaxed), self.max.swap(0, Ordering::Relaxed));
        let gap = self.gap.swap(0, Ordering::Relaxed);
        (blocks > 0).then(|| Ahead { min, max, mean: sum as f64 / blocks as f64, blocks, gap })
    }
}

/// Ring of the newest output frames (L, R), and when the device took the last block of them.
///
/// A device takes its blocks at once and plays them over their length: a sound server's are often a tenth of a second
/// or more. What is heard is not the end of the newest block but `heard` frames in, the time since it was taken at
/// the rate (spec: Linux shared mode, issue #160): the monitor shows and the meter reads up to there, so they move
/// as the sound does rather than in steps of a block.
struct Tap {
    l: Vec<f32>,
    r: Vec<f32>,
    /// Frames written since the start.
    total: u64,
    /// The last block: the device block it was for (`device::blocks`), its first frame, its length, when the device
    /// took it and the rate it plays at.
    block: u64,
    start: u64,
    frames: u64,
    at: Option<Instant>,
    rate: u32,
    /// The frame the meter has read to (`Transport::take_peaks`).
    metered: u64,
}

/// Set while Record is armed and Loop record is off: playback runs on past its end (`ui/recording.md` §4). Every playback engine
/// reads it (`Engine::set_run_on`); `App::record_tick` keeps it up to date. One per test thread under tests.
pub fn run_on_flag() -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    use std::sync::{atomic::AtomicBool, Arc};
    #[cfg(any(test, feature = "test-util"))]
    {
        thread_local!(static TEST: Arc<AtomicBool> = Arc::new(AtomicBool::new(false)));
        TEST.with(Arc::clone)
    }
    #[cfg(not(any(test, feature = "test-util")))]
    {
        static FLAG: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
        FLAG.get_or_init(|| Arc::new(AtomicBool::new(false))).clone()
    }
}

/// The nudge being held: -1, 0 or +1 (`ui/tempo-tapper.md` §6). Every playback engine reads it (`Engine::set_nudge`); a press on a
/// nudge button sets it and any release of the mouse button clears it. One per test thread under tests.
pub fn nudge_flag() -> std::sync::Arc<std::sync::atomic::AtomicI8> {
    use std::sync::{atomic::AtomicI8, Arc};
    #[cfg(any(test, feature = "test-util"))]
    {
        thread_local!(static TEST: Arc<AtomicI8> = Arc::new(AtomicI8::new(0)));
        TEST.with(Arc::clone)
    }
    #[cfg(not(any(test, feature = "test-util")))]
    {
        static FLAG: std::sync::OnceLock<Arc<AtomicI8>> = std::sync::OnceLock::new();
        FLAG.get_or_init(|| Arc::new(AtomicI8::new(0))).clone()
    }
}

static MASTER_WAKER: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Registers a non-blocking callback invoked from the Master Bus tap when new audio telemetry is published.
pub fn set_master_waker(wake: fn()) {
    let _ = MASTER_WAKER.set(wake);
}

/// Half speed (the tempo display's menu, `ui/tempo-menu.md`): while it is set, every playback engine runs at half the
/// tempo (`Engine::set_half_speed`). It lasts until switched off or the program ends; projects do not keep it. One per
/// test thread under tests.
pub fn half_flag() -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    use std::sync::{atomic::AtomicBool, Arc};
    #[cfg(any(test, feature = "test-util"))]
    {
        thread_local!(static TEST: Arc<AtomicBool> = Arc::new(AtomicBool::new(false)));
        TEST.with(Arc::clone)
    }
    #[cfg(not(any(test, feature = "test-util")))]
    {
        static FLAG: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
        FLAG.get_or_init(|| Arc::new(AtomicBool::new(false))).clone()
    }
}

/// Largest analyzer FFT the output monitor asks of the tap (`Transport::tap` hands back at most this many samples).
pub const MAX_FFT: usize = 1 << 14;

/// Frames the tap holds: the largest analyzer FFT behind the newest block (two of the longest buffer length).
const TAP_FRAMES: usize = MAX_FFT + 2 * 8192;

impl Default for Tap {
    fn default() -> Self {
        Tap {
            l: vec![0.0; TAP_FRAMES],
            r: vec![0.0; TAP_FRAMES],
            total: 0,
            block: 0,
            start: 0,
            frames: 0,
            at: None,
            rate: 0,
            metered: 0,
        }
    }
}

impl Tap {
    /// One stream's block (interleaved, `w` channels: its first pair is taken) for device block `block`, taken `at`.
    /// The streams of one device block (playback and live notes) are summed, as the device hears them; a new device
    /// block comes after the last.
    fn push(&mut self, stereo: &[f32], w: usize, block: u64, at: Instant, rate: u32) {
        let n = (stereo.len() / w) as u64;
        let same = block != 0 && block == self.block && n == self.frames;
        if !same {
            (self.block, self.start, self.frames, self.at, self.rate) = (block, self.total, n, Some(at), rate);
            self.total += n;
        }
        for (i, f) in stereo.chunks_exact(w).enumerate() {
            let k = (self.start as usize + i) % TAP_FRAMES;
            if same {
                self.l[k] += f[0];
                self.r[k] += f[1];
            } else {
                (self.l[k], self.r[k]) = (f[0], f[1]);
            }
        }
    }

    /// The frames heard by `now`: into the last block as far as the time since the device took it (all of it once
    /// that is past).
    fn heard(&self, now: Instant) -> u64 {
        let Some(at) = self.at.filter(|_| self.rate > 0) else { return self.total };
        let into = (now.saturating_duration_since(at).as_secs_f64() * f64::from(self.rate)) as u64;
        self.start + into.min(self.frames)
    }
}

/// The mixer meters' feed. The playback renders ahead of the device a block at a time: its peaks are kept per tick
/// with the frame of the stream's output the tick starts at (counted from the stream's start: a looping pattern's
/// engine frames start again) and read once the device has played to there (`Pace::played`), so the meters move as the
/// sound is heard rather than a block at a time (issue #160). Other streams' peaks (live notes) are read at once.
#[derive(Default)]
struct TrackPeaks {
    now: Vec<[f32; 2]>,
    ticks: std::collections::VecDeque<(u64, Vec<[f32; 2]>)>,
    /// Emptied vectors to use again, so rendering does not allocate once it runs.
    spare: Vec<Vec<[f32; 2]>>,
}

/// Ticks of peaks `TrackPeaks` keeps waiting (some seconds of the fastest ticks); older ones are read at once.
const PEAK_TICKS: usize = 4096;

impl TrackPeaks {
    /// The peaks the playback's tick at output frame `frame` left in `e`.
    fn tick(&mut self, frame: u64, e: &mut Engine) {
        let mut v = self.spare.pop().unwrap_or_default();
        v.clear();
        e.take_track_peaks(&mut v);
        self.ticks.push_back((frame, v));
        while self.ticks.len() > PEAK_TICKS {
            self.release();
        }
    }

    /// Moves the oldest waiting tick's peaks to `now`.
    fn release(&mut self) {
        let Some((_, v)) = self.ticks.pop_front() else { return };
        merge(&mut self.now, &v);
        self.spare.push(v);
    }

    /// The peaks heard up to output frame `heard` (`None`: all of them, nothing is playing) since the last call.
    fn take(&mut self, heard: Option<u64>) -> Vec<[f32; 2]> {
        while self.ticks.front().is_some_and(|(f, _)| heard.is_none_or(|h| *f <= h)) {
            self.release();
        }
        let out = self.now.clone();
        self.now.iter_mut().for_each(|p| *p = [0.0; 2]);
        out
    }
}

/// `into` takes the larger of its peaks and those of `from`, growing to as many tracks.
fn merge(into: &mut Vec<[f32; 2]>, from: &[[f32; 2]]) {
    if into.len() < from.len() {
        into.resize(from.len(), [0.0; 2]);
    }
    for (o, p) in into.iter_mut().zip(from) {
        (o[0], o[1]) = (o[0].max(p[0]), o[1].max(p[1]));
    }
}

/// The playback's last block (the device's): its position at the start and at the end (engine frame, tick), the
/// stream's output frames played before and after it, its length, when the device took it and the rate it plays at.
#[derive(Clone, Copy, Debug)]
struct Pace {
    from: (u64, f64),
    to: (u64, f64),
    read: (u64, u64),
    frames: u64,
    at: Instant,
    rate: u32,
}

/// How far back `Transport::tick_at` reaches: a message older than this is placed this far back.
const MAX_BACK: Duration = Duration::from_millis(500);

impl Pace {
    /// How far through the block the device is by `now`, 0..1.
    fn share(&self, now: Instant) -> f64 {
        let length = self.frames as f64 / f64::from(self.rate);
        if self.rate == 0 || length <= 0.0 {
            1.0
        } else {
            (now.saturating_duration_since(self.at).as_secs_f64() / length).min(1.0)
        }
    }

    /// The position heard by `now`, moving from the block's start to its end. A pattern that wrapped in the block is
    /// at the end at once (the wrap lies somewhere inside).
    fn at(&self, now: Instant) -> (u64, f64) {
        let s = self.share(now);
        let frame = self.from.0 + ((self.to.0.saturating_sub(self.from.0)) as f64 * s) as u64;
        let tick = if self.to.1 >= self.from.1 { self.from.1 + (self.to.1 - self.from.1) * s } else { self.to.1 };
        (frame, tick)
    }

    /// The stream's output frames played by `now`.
    fn played(&self, now: Instant) -> u64 {
        self.read.0 + (self.read.1.saturating_sub(self.read.0) as f64 * self.share(now)) as u64
    }
}

impl Shared {
    /// Back to the start: position, meters and lit keys.
    fn rewind(&self, tick: f64) {
        self.position.store(0, Ordering::Relaxed);
        self.tick.store(tick.to_bits(), Ordering::Relaxed);
        self.tempo.store(0, Ordering::Relaxed);
        self.peak_l.store(0, Ordering::Relaxed);
        self.peak_r.store(0, Ordering::Relaxed);
        if let Ok(mut p) = self.pace.lock() {
            *p = None;
        }
        if let Ok(mut v) = self.sounding.lock() {
            v.clear();
        }
    }
}

/// What another thread can see of the playback (`Transport::watch`).
#[derive(Clone)]
pub struct Watch(Arc<Shared>);

impl Watch {
    pub fn state(&self) -> State {
        match self.0.state.load(Ordering::Acquire) {
            PLAYING => State::Playing,
            PAUSED => State::Paused,
            _ => State::Stopped,
        }
    }

    /// Counts play and stop requests: a new value while playing is a new start (a jump of the position).
    pub fn generation(&self) -> u64 {
        self.0.generation.load(Ordering::Acquire)
    }

    /// The position in ticks (`Transport::tick`).
    pub fn tick(&self) -> f64 {
        f64::from_bits(self.0.tick.load(Ordering::Relaxed))
    }

    /// The tempo playback plays at, `None` before its first tick (`Transport::tempo`).
    pub fn tempo(&self) -> Option<f64> {
        let t = f64::from_bits(self.0.tempo.load(Ordering::Relaxed));
        (self.state() != State::Stopped && t > 0.0).then_some(t)
    }
}

enum Cmd {
    /// Project, mode, start tick (the piano roll's play-start marker in pattern mode), request generation, and the
    /// transport settings as they were asked for.
    Play(Box<Project>, PlayMode, f64, u64, Starts),
    Pause,
    Resume,
    /// The newest edited project is in `Transport::latest` (older ones are skipped).
    Update,
    /// Levels changed, and nothing else (`Transport::update`), tagged with the `Update` revision diffed against.
    LiveEdits(u64, Vec<engine::LiveEdit>),
    Preview(Box<Project>),
    /// Play a project's playlist once on the preview stream (clip preview).
    PreviewSong(Box<Project>),
    /// Like `Preview`, faded out after the given time if still sounding (browser sample preview).
    PreviewFor(Box<Project>, Option<Duration>),
    /// End the sounding preview (the browser's waveform panel's stop button).
    StopPreview,
    /// The hosted instruments changed (in `Transport::instruments`): rebuild the engines.
    Instruments,
    /// Live note (typing keyboard): channel (rack position), key, velocity; `NoteOff` releases.
    /// A live note: channel, key, velocity, MIDI channel (`Engine::note_on_midi`).
    NoteOn(usize, u16, u8, u8),
    NoteOff(usize, u16),
    NoteOnTagged(usize, u16, u8, u8, u64),
    NoteOffTagged(usize, u16, u64),
    /// A controller message for a channel (rack position): message, pitch bend range in cents (`Engine::midi`).
    Midi(usize, [u8; 3], f64),
    /// A tap on the Tempo tapper: a click, accented or not, at the metronome's volume (dB), like a live note.
    TapClick(bool, i8),
    /// An instrument's editor opened or the last one closed (`Transport::listen`).
    Listen(bool),
    /// Stop; true: the hosted effects' tails ring out (`Transport::stop`), false: they are silenced too.
    Stop(bool),
    /// The session closed a project. Drop its playback snapshot and prepared samples on this thread.
    LeaveProject(u64),
    /// Render with the hosted plugins and write the files (FILE > Export): project, mode, sample rate, the export.
    Export(Box<Project>, PlayMode, u32, Box<crate::export::Job>),
    /// The audio settings changed: move the playback to a new stream, close the live and preview streams.
    Reopen,
    /// Auto close (`Transport::close_device`): every stream closes; the playback keeps its place for `Open`.
    Close,
    /// The output may be used again (`Transport::open_device`).
    Open,
    /// Opens the ASIO driver's own settings window (`Transport::asio_panel`).
    AsioPanel,
    /// The FL Studio factory content folder changed (`Transport::set_factory`).
    Factory(Option<PathBuf>),
    /// Disk recording started or ended (`Transport::record_tracks`): the playback's engine takes it at once.
    Record,
    /// The current pattern changed: a pattern playback plays this one from now on (`Transport::switch_pattern`).
    Pattern(u16),
    /// Tests: the open device fails as if it went away.
    #[cfg(test)]
    FailDevice,
    /// Tests can wait until the audio thread has applied preceding commands.
    #[cfg(test)]
    Barrier(Sender<()>),
}

/// Where an export is (`Transport::export_status`).
#[derive(Debug, Clone, PartialEq)]
pub enum Export {
    Idle,
    /// Rendering: 0..1 of the song.
    Running(f32),
    /// Finished: the length written in seconds and the files, or what went wrong.
    Done(Result<(f64, Vec<PathBuf>), String>),
}

/// The Audio > Mixer transport settings a start of playback goes by (Play, and a jump of the position while playing,
/// which the app makes a new Play), read from the program settings on the UI thread when the start is asked for, so a
/// change counts from the next start (spec: ui/settings-choices.md "Transport: Play truncated notes and Reset
/// plugins").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Starts {
    /// "Play truncated notes on transport": the notes under way at the start tick sound from there, afresh, for what
    /// is left of them (`Engine::set_truncated_on_transport`).
    pub truncated: bool,
    /// "Reset plugins on transport": the start resets the hosted effects too (their delay lines and tails), not only
    /// the instruments.
    pub reset: bool,
    /// Bars of a recording count-in before the position moves (spec: ui/recording.md §3); 0: none.
    pub count_in: u32,
}

impl Starts {
    pub fn from_prefs(st: &crate::settings_file::SettingsStore) -> Starts {
        use crate::prefs::{PLAY_TRUNCATED_ON_TRANSPORT, RESET_PLUGINS_ON_TRANSPORT};
        Starts {
            truncated: st.check(&PLAY_TRUNCATED_ON_TRANSPORT),
            reset: st.check(&RESET_PLUGINS_ON_TRANSPORT),
            count_in: 0,
        }
    }
}

/// Hosted instruments by rack row, and hosted mixer effects by (track, slot).
#[derive(Default)]
struct Hosts {
    inst: Vec<(usize, SharedInstrument)>,
    fx: Vec<(usize, usize, SharedEffect)>,
}

fn same_instruments(a: &[(usize, SharedInstrument)], b: &[(usize, SharedInstrument)]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|((ra, a), (rb, b))| ra == rb && Arc::ptr_eq(a, b))
}

type Instruments = Arc<Mutex<Hosts>>;

/// Set by a render without a window (`crate::render`): the audio thread never opens an output device by itself.
static HEADLESS: AtomicBool = AtomicBool::new(false);

/// No output device opens unless playback asks for one: for renders without a window (`crate::render`). Call before
/// the first `Transport::new`.
pub fn headless() {
    HEADLESS.store(true, Ordering::Release);
}

/// What `Transport::update` last sent: the project (with its live edits) and the monotonic revision of the full
/// `Cmd::Update` it was based on.
#[derive(Default)]
struct Sent {
    rev: u64,
    project: Option<Project>,
}

/// Keep the audio graph in its original track order when the UI moves tracks.
/// All references in the incoming project are translated to that order.
fn audio_track_order<'a>(project: &'a Project, previous: &Project) -> Option<(Cow<'a, Project>, Vec<usize>)> {
    if project.mixer.len() != previous.mixer.len() {
        return None;
    }
    let mut positions = HashMap::with_capacity(previous.mixer.len());
    for (index, track) in previous.mixer.iter().enumerate() {
        if track.id.is_none() || positions.insert(track.id.0, index).is_some() {
            return None;
        }
    }
    let mut seen = vec![false; previous.mixer.len()];
    let mut map = Vec::with_capacity(project.mixer.len());
    for track in &project.mixer {
        if track.id.is_none() {
            return None;
        }
        let index = *positions.get(&track.id.0)?;
        if std::mem::replace(&mut seen[index], true) {
            return None;
        }
        map.push(index);
    }
    if map.iter().copied().eq(0..map.len()) {
        // The common case needs no copy of the notes, clips, or plugin state.
        return Some((Cow::Borrowed(project), map));
    }
    let mut p = project.clone();
    let translate = |t: u16| map.get(usize::from(t)).copied().map(|n| n as u16);
    for track in &mut p.mixer {
        track.index = translate(track.index)?;
        for dest in &mut track.routes {
            *dest = translate(*dest)?;
        }
        for (dest, _) in &mut track.send_levels {
            *dest = translate(*dest)?;
        }
    }
    p.mixer.sort_by_key(|m| m.index);
    for channel in &mut p.channels {
        channel.mixer_track = translate(channel.mixer_track)?;
    }
    p.remap_link_mixers(translate);
    p.follow_mixer_places(&translate, &|t, k| Some((translate(t)?, k)));
    Some((Cow::Owned(p), map))
}

/// Queues `project` for the audio thread: in-band `Cmd::LiveEdits` tagged with the current full-update revision when
/// only live-editable levels changed, else a coalesced full `Cmd::Update` in `latest` at the next revision.
fn enqueue_update(sent: &Mutex<Sent>, latest: &Mutex<Option<(u64, Project)>>, tx: &Sender<Cmd>, project: &Project) {
    if let Ok(mut sent) = sent.lock() {
        if let Some(edits) = sent.project.as_mut().and_then(|s| engine::live_edits(s, project)) {
            let _ = tx.send(Cmd::LiveEdits(sent.rev, edits));
            return;
        }
        sent.rev += 1;
        sent.project = Some(project.clone());
        // Edits can come faster than engines are built: keep only the newest, tagged with its revision so earlier
        // in-band `Cmd::LiveEdits` cannot overwrite it after `latest` jumps ahead.
        if let Ok(mut slot) = latest.lock() {
            *slot = Some((sent.rev, project.clone()));
        }
        let _ = tx.send(Cmd::Update);
        return;
    }
    if let Ok(mut slot) = latest.lock() {
        let rev = slot.as_ref().map_or(1, |(r, _)| r + 1);
        *slot = Some((rev, project.clone()));
    }
    let _ = tx.send(Cmd::Update);
}

pub struct Transport {
    tx: Sender<Cmd>,
    latest: Arc<Mutex<Option<(u64, Project)>>>,
    /// The project `update` last sent, with its edits; `None` once a playback starts from a project of its own.
    sent: Mutex<Sent>,
    track_order: Mutex<Vec<usize>>,
    /// How many times `update` was called (tests: an idle tick hands playback nothing).
    updates: std::sync::atomic::AtomicU64,
    instruments: Instruments,
    shared: Arc<Shared>,
    /// The audio thread: joined when the transport goes (see `Drop`).
    thread: Option<std::thread::JoinHandle<()>>,
    /// The session's settings (`Session::new` gives it them): a start reads "Play truncated notes on transport" and
    /// "Reset plugins on transport" there (`Starts::from_prefs`).
    settings: crate::settings_file::SettingsStore,
}

impl Transport {
    /// Toggle mixer waveform capture. No samples are retained while it is off.
    pub fn set_waveforms(&self, enabled: bool) {
        self.shared.wave_enabled.store(enabled, Ordering::Release);
        self.shared.wave_clock.store(0, Ordering::Release);
        if let Ok(mut bins) = self.shared.wave_bins.lock() {
            *bins = WaveQueue::default();
        }
    }

    /// Completed 10 ms post-fader bins up to the device's heard frame, plus its clock and sample rate.
    pub fn take_waveforms(&self) -> WaveformBatch {
        let rate = self.shared.sample_rate.load(Ordering::Relaxed).max(1);
        let heard = self.paced().map(|p| p.played(Instant::now()));
        let Ok(mut bins) = self.shared.wave_bins.lock() else { return (0, rate, Vec::new()) };
        let cursor = heard.unwrap_or_else(|| self.shared.wave_clock.load(Ordering::Acquire));
        let mut ready = Vec::new();
        while bins.pending.front().is_some_and(|b| b.0 <= cursor) {
            ready.push(bins.pending.pop_front().unwrap());
        }
        (cursor, rate, ready)
    }

    /// Return the UI's consumed buffers to the feeder for reuse.
    pub fn recycle_waveforms(&self, bins: Vec<(u64, Vec<[f32; 2]>)>) {
        if let Ok(mut queue) = self.shared.wave_bins.lock() {
            queue.spare.extend(bins.into_iter().map(|(_, v)| v));
            queue.spare.truncate(512);
        }
    }
    /// Read and clear Playlist voice peaks without waiting for the feeder.
    pub fn take_playlist_peaks(&self) -> Vec<f32> {
        let Ok(mut peaks) = self.shared.playlist_peaks.try_lock() else { return Vec::new() };
        let out = peaks.clone();
        peaks.fill(0.0);
        out
    }
    /// Peak actually sent by the preview stream since the previous read.
    pub fn take_preview_peak(&self) -> f32 {
        f32::from_bits(self.shared.preview_peak.swap(0, Ordering::Relaxed))
    }
    pub fn new(factory: Option<PathBuf>) -> Transport {
        let (tx, rx) = mpsc::channel();
        let latest = Arc::new(Mutex::new(None));
        let instruments: Instruments = Arc::new(Mutex::new(Hosts::default()));
        let shared = Arc::new(Shared { sounding: Mutex::new(Vec::with_capacity(256)), ..Shared::default() });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("haze-audio".into())
            .spawn({
                let latest = latest.clone();
                let inst = instruments.clone();
                move || {
                    crate::device::init_thread();
                    audio_thread(rx, s, latest, inst, host_library(factory))
                }
            })
            .expect("spawn audio thread");
        Transport {
            tx,
            latest,
            sent: Mutex::default(),
            track_order: Mutex::default(),
            updates: Default::default(),
            instruments,
            shared,
            thread: Some(thread),
            settings: Default::default(),
        }
    }

    /// Hosted generator plugins by rack row; playing engines pick them up at once.
    pub fn set_instruments(&self, list: Vec<(usize, SharedInstrument)>) {
        if let Ok(mut slot) = self.instruments.lock() {
            // UI synchronization can present the same instances on every tick. Rebuilding the
            // playing graph for an unchanged list interrupts sustained notes.
            if same_instruments(&slot.inst, &list) {
                return;
            }
            slot.inst = list;
        }
        let _ = self.tx.send(Cmd::Instruments);
    }

    /// Hosted effect plugins in mixer slots (track, slot); playing engines pick them up at once.
    pub fn set_effects(&self, list: Vec<(usize, usize, SharedEffect)>) {
        if let Ok(mut slot) = self.instruments.lock() {
            let order = self.track_order.lock().ok();
            let mapped: Vec<_> = list
                .into_iter()
                .map(|(t, k, fx)| (order.as_ref().and_then(|m| m.get(t)).copied().unwrap_or(t), k, fx))
                .collect();
            let same = slot.fx.len() == mapped.len()
                && mapped
                    .iter()
                    .all(|(t, k, fx)| slot.fx.iter().any(|(ot, ok, old)| t == ot && k == ok && Arc::ptr_eq(fx, old)));
            if same {
                return;
            }
            slot.fx = mapped;
        }
        let _ = self.tx.send(Cmd::Instruments);
    }

    /// Peak per mixer track (L, R) heard since the last call (the mixer meters' feed); resets them.
    pub fn take_track_peaks(&self) -> Vec<[f32; 2]> {
        let heard = self.paced().map(|p| p.played(Instant::now()));
        let mut out = self.shared.tracks.lock().map(|mut t| t.take(heard)).unwrap_or_default();
        let ml = f32::from_bits(self.shared.mixer_master_l.swap(0, Ordering::Relaxed));
        let mr = f32::from_bits(self.shared.mixer_master_r.swap(0, Ordering::Relaxed));
        if ml > 0.0 || mr > 0.0 {
            if out.is_empty() {
                out.push([ml, mr]);
            } else {
                out[0][0] = out[0][0].max(ml);
                out[0][1] = out[0][1].max(mr);
            }
        }
        if let Ok(order) = self.track_order.lock()
            && order.len() == out.len()
        {
            return order.iter().map(|&i| out[i]).collect();
        }
        out
    }

    /// The sample rate streams open at (the audio settings' device and rate; what hosted plugins are activated at):
    /// the open device's, which the audio thread publishes (`device::rate`).
    pub fn device_rate() -> Option<u32> {
        crate::device::rate()
    }

    /// The audio settings changed (`audio_cfg`): playing or paused playback goes on from the position heard on a
    /// stream with the new settings; live notes and previews open one when next needed.
    pub fn reopen(&self) {
        let _ = self.tx.send(Cmd::Reopen);
    }

    /// Lets go of the output device (Audio ▸ Auto close, `crate::auto_close`): playback, previews and live notes close
    /// their streams after their fade. A playback (pause it first) keeps its place; until `open_device` nothing opens
    /// a stream (previews and live notes go unheard), except a new `play`.
    pub fn close_device(&self) {
        let _ = self.tx.send(Cmd::Close);
    }

    /// The output device may be used again: a playback held by `close_device` goes on from its place on a new stream,
    /// playing if the transport plays by then (`resume`), else paused.
    pub fn open_device(&self) {
        let _ = self.tx.send(Cmd::Open);
    }

    /// Opens the ASIO driver's own settings window (Settings ▸ Audio ▸ Show ASIO panel), opening the driver first if
    /// it is closed: on the audio thread, which drives the driver. What went wrong comes back as an error.
    pub fn asio_panel(&self) {
        let _ = self.tx.send(Cmd::AsioPanel);
    }

    /// The FL Studio install folder that sample paths' placeholders point into is now `dir` (`crate::factory_folder`):
    /// the playing engines take their factory samples from there.
    pub fn set_factory(&self, dir: Option<PathBuf>) {
        let _ = self.tx.send(Cmd::Factory(dir));
    }

    /// Renders `project` offline at `rate`, with the hosted instruments and effects, and writes the files of `job`, on
    /// the audio thread: playback, previews and live notes stop at once and nothing else processes the plugins
    /// meanwhile. Follow it with `export_status`.
    pub fn export(&self, project: &Project, mode: PlayMode, rate: u32, job: crate::export::Job) {
        self.forget_sent();
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        self.shared.state.store(STOPPED, Ordering::Release);
        self.shared.export_permille.store(0, Ordering::Relaxed);
        self.shared.export_abort.store(false, Ordering::Relaxed);
        self.shared.exporting.store(true, Ordering::Release);
        let _ = self.tx.send(Cmd::Export(Box::new(project.clone()), mode, rate, Box::new(job)));
    }

    /// Abort: the running export stops at its next block and writes what it rendered so far, under the names it was
    /// to have, as FL keeps an aborted render's file; it ends in `Export::Done(Err)` starting with
    /// `crate::export::ABORTED` (spec: audio/export.md §1d).
    pub fn abort_export(&self) {
        if self.shared.exporting.load(Ordering::Acquire) {
            self.shared.export_abort.store(true, Ordering::Release);
        }
    }

    /// The running export's progress, or its outcome once (then `Idle` again).
    pub fn export_status(&self) -> Export {
        if let Some(r) = self.shared.export_result.lock().ok().and_then(|mut r| r.take()) {
            return Export::Done(r);
        }
        if self.shared.exporting.load(Ordering::Acquire) {
            return Export::Running(self.shared.export_permille.load(Ordering::Relaxed) as f32 / 1000.0);
        }
        Export::Idle
    }

    /// Start (or restart) playback from `start_tick`; replaces whatever is playing or paused. The transport settings
    /// (`Starts`) are read now.
    pub fn play(&self, project: &Project, mode: PlayMode, start_tick: f64) {
        self.play_counted(project, mode, start_tick, 0);
        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::Transport);
        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::Playlist);
    }

    /// The settings a start reads (in memory until the session gives its own).
    pub fn settings(&self) -> &crate::settings_file::SettingsStore {
        &self.settings
    }

    pub fn set_settings(&mut self, st: crate::settings_file::SettingsStore) {
        self.settings = st;
    }

    /// `play`, after a recording count-in of `bars` bars (spec: ui/recording.md §3): the position holds at
    /// `start_tick` while the metronome counts in.
    pub fn play_counted(&self, project: &Project, mode: PlayMode, start_tick: f64, bars: u32) {
        self.forget_sent();
        // A queued edit may still be waiting for the audio thread. Let it finish
        // before Play so its prepared graph can be used for this project.
        let generation = self.shared.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.shared.marker_hold.store(0, Ordering::Relaxed);
        self.shared.jump.store(0, Ordering::Relaxed);
        self.shared.song.store(matches!(mode, PlayMode::Song), Ordering::Relaxed);
        self.shared.pattern.store(if let PlayMode::Pattern(n) = mode { n } else { 0 }, Ordering::Relaxed);
        self.shared.rewind(start_tick);
        self.shared.state.store(PLAYING, Ordering::Release);
        let starts = Starts { count_in: bars, ..Starts::from_prefs(&self.settings) };
        let _ = self.tx.send(Cmd::Play(Box::new(project.clone()), mode, start_tick, generation, starts));
    }

    /// The pattern a pattern playback plays, while it plays or is paused (`None`: stopped, or the song plays).
    pub fn pattern(&self) -> Option<u16> {
        let n = self.shared.pattern.load(Ordering::Relaxed);
        (self.playing() && !self.song() && n > 0).then_some(n)
    }

    /// The current pattern changed while a pattern plays (or is paused): it plays pattern `n` from now on, without a
    /// restart (spec: audio/transport.md "Switching patterns while playing"). The position goes on where it is, or,
    /// past the new pattern's end, at the same place in its bar in the new pattern's first bar.
    pub fn switch_pattern(&self, n: u16) {
        if self.pattern().is_some_and(|p| p != n) && n > 0 {
            self.shared.pattern.store(n, Ordering::Relaxed);
            let _ = self.tx.send(Cmd::Pattern(n));
        }
    }

    /// The song's loop points (the playlist's time selection; `None` = the whole song). Song playback follows them
    /// from the next tick it renders, also while playing.
    pub fn set_loop(&self, range: Option<(u32, u32)>) {
        let packed = range.filter(|&(a, b)| b > a).map_or(0, |(a, b)| u64::from(a) << 32 | u64::from(b));
        self.shared.loop_range.store(packed, Ordering::Relaxed);
    }

    /// The loop points last set (`set_loop`).
    pub fn loop_range(&self) -> Option<(u32, u32)> {
        let r = self.shared.loop_range.load(Ordering::Relaxed);
        (r != 0).then_some(((r >> 32) as u32, r as u32))
    }

    /// The playing song jumps to tick `to` when it reaches the next multiple of `unit` ticks (the playlist's Quantize
    /// song jumps); a later call replaces one still waiting.
    pub fn jump_on(&self, unit: u32, to: u32) {
        self.shared.jump.store(u64::from(unit.max(1)) << 32 | u64::from(to), Ordering::Relaxed);
    }

    /// Replace the playing project, continuing from the current position.
    /// Disk recording into mixer tracks (spec: audio/track-io.md §2.5): the playback's armed tracks hand their takes to
    /// `tap` from now on (and any playback started later), or no longer (`None`).
    pub fn record_tracks(&self, tap: Option<Arc<dyn engine::RecordTap>>) {
        if let Ok(mut slot) = self.shared.record.lock() {
            *slot = tap;
        }
        let _ = self.tx.send(Cmd::Record);
    }

    /// Roughly how much later than the song it went with a device input reaches the engine, in frames at the device's
    /// rate, for a tick of `tick` frames: the device's two latencies (an ASIO driver's; 0 for others), the time the
    /// engine reads behind the newest input (two blocks, the longest margin and a tick), and the render-ahead (a block
    /// and the margin) (spec: audio/track-io.md §2.2, §2.5).
    pub fn input_delay(&self, tick: u64) -> u64 {
        let info = self.opened();
        let rate = info.as_ref().map_or(48000, |d| d.rate);
        let block = u64::from(self.block().max(64));
        let margin = (f64::from(rate) * MARGIN_MAX) as u64;
        let device = info
            .filter(|d| d.host == crate::device::ASIO)
            .map_or(0, |d| u64::from(d.latency.unwrap_or(0)) + u64::from(d.input_latency.unwrap_or(0)));
        device + 2 * block + margin + tick + block + margin
    }

    /// What plays next may not be what `update` last sent: its next project goes whole.
    fn forget_sent(&self) -> u64 {
        self.restore_display_order();
        self.sent.lock().map_or(0, |mut sent| {
            sent.project = None;
            sent.rev
        })
    }

    /// When a new graph starts in display order, move hosted slot addresses back with it.
    fn restore_display_order(&self) {
        if let (Ok(mut hosts), Ok(mut order)) = (self.instruments.lock(), self.track_order.lock()) {
            for (track, _, _) in &mut hosts.fx {
                if let Some(display) = order.iter().position(|&physical| physical == *track) {
                    *track = display;
                }
            }
            order.clear();
        }
    }

    /// Tests: how many times playback was started or stopped (the equivalence harness).
    #[cfg(any(test, feature = "test-util"))]
    pub fn generation_for_tests(&self) -> u64 {
        self.shared.generation.load(Ordering::Acquire)
    }

    /// Tests: the project the engine was last given whole, with the live edits since (the equivalence harness).
    #[cfg(any(test, feature = "test-util"))]
    pub fn sent_for_tests(&self) -> Option<Project> {
        self.sent.lock().ok().and_then(|s| s.project.clone())
    }

    /// Tests: how many times the engine was handed the project (`update`).
    #[cfg(any(test, feature = "test-util"))]
    pub fn updates_for_tests(&self) -> u64 {
        self.updates.load(Ordering::Relaxed)
    }

    /// Whether playback holds `project` as it is (what `update` last sent, with its edits).
    pub fn holds(&self, project: &Project) -> bool {
        self.sent.lock().is_ok_and(|s| {
            s.project
                .as_ref()
                .is_some_and(|old| audio_track_order(project, old).is_some_and(|(p, _)| p.as_ref() == old))
        })
    }

    pub fn update(&self, project: &Project) {
        self.updates.fetch_add(1, Ordering::Relaxed);
        // Levels alone reach the playing engines in place: a new engine at every move of a knob takes milliseconds of
        // building each time (up to some 70 in a large project). What was last sent says what changed.
        let ordered =
            self.sent.lock().ok().and_then(|s| s.project.as_ref().and_then(|old| audio_track_order(project, old)));
        if let Some((p, map)) = ordered {
            if let Ok(mut order) = self.track_order.lock() {
                *order = map;
            }
            // A pure reorder changes no audio settings and needs no engine update.
            if self.sent.lock().is_ok_and(|s| s.project.as_ref().is_some_and(|old| old == p.as_ref())) {
                return;
            }
            enqueue_update(&self.sent, &self.latest, &self.tx, p.as_ref());
        } else {
            self.restore_display_order();
            enqueue_update(&self.sent, &self.latest, &self.tx, project);
        }
    }

    /// Play pattern 1 of `project` once (a one-note preview project), on the previews' stream.
    pub fn preview(&self, project: Project) {
        let _ = self.tx.send(Cmd::Preview(Box::new(project)));
    }

    /// Play pattern 1 of `project` once on the preview stream and cut it off after `limit` (spec: ui/browser.md §7,
    /// sample preview). A new preview replaces the one sounding.
    pub fn preview_for(&self, project: Project, limit: Option<Duration>) {
        let _ = self.tx.send(Cmd::PreviewFor(Box::new(project), limit));
        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::Browser);
    }

    /// End the preview sounding on the preview stream, if any (spec: ui/browser.md §7b, the stop button).
    pub fn stop_preview(&self) {
        let _ = self.tx.send(Cmd::StopPreview);
        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::Browser);
    }

    /// Play the playlist of `project` once on the preview stream (spec: ui/playlist.md §10, clip Preview).
    pub fn preview_song(&self, project: Project) {
        let _ = self.tx.send(Cmd::PreviewSong(Box::new(project)));
    }

    /// Start a live note: into the playback while playing, else into the live engine (which stays, so only the first
    /// note pays for building it). The live engine uses the project from the last `play` / `update`.
    pub fn note_on(&self, channel: usize, key: u16, velocity: u8) {
        self.note_on_midi(channel, key, velocity, 0);
    }

    /// `note_on` on MIDI channel `midi` (0..15) for a hosted instrument (MIDI channel through, spec:
    /// ui/channel-rack.md §18).
    pub fn note_on_midi(&self, channel: usize, key: u16, velocity: u8, midi: u8) {
        let _ = self.tx.send(Cmd::NoteOn(channel, key, velocity, midi));
    }

    pub fn note_off(&self, channel: usize, key: u16) {
        let _ = self.tx.send(Cmd::NoteOff(channel, key));
    }

    /// Start a live voice with an input-specific token.
    pub fn note_on_tagged(&self, channel: usize, key: u16, velocity: u8, midi: u8, token: u64) {
        let _ = self.tx.send(Cmd::NoteOnTagged(channel, key, velocity, midi, token));
    }

    /// Release only the live voice identified by `token`.
    pub fn note_off_tagged(&self, channel: usize, key: u16, token: u64) {
        let _ = self.tx.send(Cmd::NoteOffTagged(channel, key, token));
    }

    /// A controller message (not a note) for the channel at rack position `channel`, where a live note would go: a
    /// hosted instrument gets it as it is, another channel bends by pitch bend over ±`bend_cents` (spec:
    /// ui/midi-settings.md §4).
    pub fn midi(&self, channel: usize, bytes: [u8; 3], bend_cents: f64) {
        let _ = self.tx.send(Cmd::Midi(channel, bytes, bend_cents));
    }

    /// A tap on the Tempo tapper (spec: ui/tempo-tapper.md §8): the metronome's Tick, accented or not, where a live
    /// note would play (into the playback while playing, else into the live engine), at the metronome's volume.
    pub fn tap_click(&self, accent: bool) {
        let _ = self.tx.send(Cmd::TapClick(accent, crate::metronome::volume()));
    }

    /// An instrument's editor is open (or the last one closed). Its own keyboard plays notes the host never sees, which
    /// only sound if the plugin is processed: while nothing plays (stopped or paused) the live engine plays and keeps
    /// processing the hosted instruments. It uses the project from the last `play` / `update`.
    pub fn listen(&self, on: bool) {
        if self.shared.listening.swap(on, Ordering::AcqRel) != on {
            let _ = self.tx.send(Cmd::Listen(on));
        }
    }

    /// Hold playback where it is (Playing -> Paused); `resume` continues from the same place.
    pub fn pause(&self) {
        if self.shared.state.compare_exchange(PLAYING, PAUSED, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            if let Ok(mut v) = self.shared.sounding.lock() {
                v.clear();
            }
            let _ = self.tx.send(Cmd::Pause);
            crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::Transport);
        }
    }

    pub fn resume(&self) {
        if self.shared.state.compare_exchange(PAUSED, PLAYING, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            // Resumed from a Marker pause: the playback now counts as started there.
            let held = self.shared.marker_hold.swap(0, Ordering::AcqRel);
            if held != 0 {
                self.shared.marker_resumed.store(held, Ordering::Release);
            }
            let _ = self.tx.send(Cmd::Resume);
        }
    }

    /// The Marker pause playback was resumed from since the last call, once (spec: audio/transport.md "Time markers in
    /// SONG mode"): Stop then returns there.
    pub fn take_marker_resumed(&self) -> Option<u32> {
        let t = self.shared.marker_resumed.swap(0, Ordering::AcqRel);
        (t != 0).then(|| (t - 1).min(u64::from(u32::MAX)) as u32)
    }

    /// Stop everything: playback rewinds, hosted instruments are let go of their notes, live notes and previews end; the
    /// hosted plugins' tails (releases, reverb, delay) ring out, as in FL (spec: audio/transport.md "Stop"). Also works
    /// when already stopped: it silences notes still ringing from the typing keyboard or a preview, and tails still
    /// ringing.
    pub fn stop(&self) {
        self.stop_with(true);
        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::Transport);
    }

    /// `stop`, the effects' tails silenced too (TOOLS > Stop sound; a project opened or made new).
    pub fn silence(&self) {
        self.stop_with(false);
    }

    /// Restores the transport to an empty project without dropping its resources on the UI or callback thread.
    pub fn leave_project(&self) {
        let revision = self.reset_transport();
        let _ = self.tx.send(Cmd::LeaveProject(revision));
    }

    fn stop_with(&self, ring: bool) -> u64 {
        let revision = self.reset_transport();
        let _ = self.tx.send(Cmd::Stop(ring));
        revision
    }

    fn reset_transport(&self) -> u64 {
        let revision = self.forget_sent();
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        self.shared.marker_hold.store(0, Ordering::Relaxed);
        self.shared.jump.store(0, Ordering::Relaxed);
        self.shared.marker_resumed.store(0, Ordering::Relaxed);
        self.shared.state.store(STOPPED, Ordering::Release);
        self.shared.rewind(0.0);
        revision
    }

    /// A view of the playback's state, position and tempo for another thread (the MIDI master clock, `crate::midi_out`).
    pub fn watch(&self) -> Watch {
        Watch(self.shared.clone())
    }

    pub fn state(&self) -> State {
        match self.shared.state.load(Ordering::Acquire) {
            PLAYING => State::Playing,
            PAUSED => State::Paused,
            _ => State::Stopped,
        }
    }

    /// Playing or paused: there is a running song position (stopped = rewound).
    pub fn playing(&self) -> bool {
        self.state() != State::Stopped
    }

    pub fn paused(&self) -> bool {
        self.state() == State::Paused
    }

    /// The running playback is the playlist (false: one pattern). Meaningful while `playing`.
    pub fn song(&self) -> bool {
        self.shared.song.load(Ordering::Relaxed)
    }

    /// Playback position in ticks of the running mode (a looping pattern wraps at its end): while playing, as far
    /// into the device's last block as it has played by now (`Pace`).
    pub fn tick(&self) -> f64 {
        self.paced()
            .map_or_else(|| f64::from_bits(self.shared.tick.load(Ordering::Relaxed)), |p| p.at(Instant::now()).1)
    }

    /// The position heard at `then`, a moment just past (a MIDI note's arrival): the position now, less the time since
    /// at the tempo playing (`ppq` ticks a beat), at most `MAX_BACK` and never before 0. While stopped, the position.
    pub fn tick_at(&self, then: Instant, ppq: u16) -> f64 {
        let now = self.tick();
        let Some(tempo) = self.tempo() else { return now };
        let back = Instant::now().saturating_duration_since(then).min(MAX_BACK).as_secs_f64();
        (now - back * tempo / 60.0 * f64::from(ppq.max(1))).max(0.0)
    }

    pub fn seconds(&self) -> f64 {
        let rate = self.shared.sample_rate.load(Ordering::Relaxed).max(1);
        let frame =
            self.paced().map_or_else(|| self.shared.position.load(Ordering::Relaxed), |p| p.at(Instant::now()).0);
        frame as f64 / f64::from(rate)
    }

    /// The playback's last block, while it plays.
    fn paced(&self) -> Option<Pace> {
        if self.shared.state.load(Ordering::Acquire) != PLAYING {
            return None;
        }
        *self.shared.pace.lock().ok()?
    }

    /// Fills `out` with the output heard last (mono, oldest first, at most `MAX_FFT`) and returns the count
    /// of frames heard; an unchanged count means nothing was played since the last call (`Tap::heard`).
    pub fn tap(&self, out: &mut [f32]) -> u64 {
        let Ok(t) = self.shared.tap.lock() else { return 0 };
        let heard = t.total;
        let n = out.len().min(MAX_FFT).min(heard as usize);
        let skip = out.len() - n;
        out[..skip].fill(0.0);
        let first = heard as usize - n;
        for (i, o) in out[skip..].iter_mut().enumerate() {
            let k = (first + i) % TAP_FRAMES;
            *o = (t.l[k] + t.r[k]) * 0.5;
        }
        heard
    }

    /// The output stream's sample rate (0 until the first stream opened).
    pub fn sample_rate(&self) -> u32 {
        self.shared.sample_rate.load(Ordering::Relaxed)
    }

    /// Output peaks (L, R) of the latest Master Bus block (lock-free, no smoothing or interpolation).
    pub fn take_peaks(&self) -> (f32, f32) {
        if self.shared.master_block.load(Ordering::Acquire) > 0 {
            return (
                f32::from_bits(self.shared.peak_l.load(Ordering::Relaxed)),
                f32::from_bits(self.shared.peak_r.load(Ordering::Relaxed)),
            );
        }
        let Ok(mut t) = self.shared.tap.lock() else { return (0.0, 0.0) };
        let heard = t.heard(Instant::now());
        let from = t.metered.max(heard.saturating_sub(TAP_FRAMES as u64));
        t.metered = heard;
        (from..heard).fold((0.0f32, 0.0f32), |(l, r), f| {
            let k = f as usize % TAP_FRAMES;
            (l.max(t.l[k].abs()), r.max(t.r[k].abs()))
        })
    }

    /// Peaks of the last Master Bus block (L, R).
    pub fn peaks(&self) -> (f32, f32) {
        (
            f32::from_bits(self.shared.peak_l.load(Ordering::Relaxed)),
            f32::from_bits(self.shared.peak_r.load(Ordering::Relaxed)),
        )
    }

    /// RMS levels of the last Master Bus block (L, R), lock-free.
    pub fn rms_peaks(&self) -> (f32, f32) {
        (
            f32::from_bits(self.shared.rms_l.load(Ordering::Relaxed)),
            f32::from_bits(self.shared.rms_r.load(Ordering::Relaxed)),
        )
    }

    /// True when the latest Master Bus block has non-silent audio (lock-free).
    pub fn has_master_signal(&self) -> bool {
        f32::from_bits(self.shared.peak_l.load(Ordering::Relaxed)) > 1e-7
            || f32::from_bits(self.shared.peak_r.load(Ordering::Relaxed)) > 1e-7
    }

    /// The tempo the running playback plays at, tempo automation included; `None` while stopped or before its first
    /// tick.
    pub fn tempo(&self) -> Option<f64> {
        let t = f64::from_bits(self.shared.tempo.load(Ordering::Relaxed));
        (self.playing() && t > 0.0).then_some(t)
    }

    /// Notes playing now (pattern or song playback, not previews), as (channel index, key).
    pub fn sounding(&self) -> Vec<(u16, u16)> {
        self.shared.sounding.lock().map(|v| v.clone()).unwrap_or_default()
    }

    pub fn take_error(&self) -> Option<String> {
        self.shared.error.lock().ok()?.take()
    }

    /// The engine's own voices sounding on every stream (playback, previews, live notes), as of their last fill.
    /// Hosted instruments count theirs (spec: audio/voices.md §5).
    pub fn engine_voices(&self) -> usize {
        let Ok(v) = self.shared.engine_voices.lock() else { return 0 };
        v.iter().filter_map(Weak::upgrade).map(|n| n.load(Ordering::Relaxed) as usize).sum()
    }

    /// Device blocks that could not be filled in time since the program started.
    pub fn queue_bytes_per_stream() -> usize {
        QUEUE_SAMPLES * size_of::<AtomicU32>() + QUEUE_TICKS * size_of::<[AtomicU64; 6]>()
    }

    pub fn underruns(&self) -> u64 {
        self.shared.underruns.load(Ordering::Relaxed)
    }

    /// The dropouts heard since the program started: those that cut into sound (`Shared::heard`). Each one turns the
    /// CPU panel's count of `underruns` red for a moment.
    pub fn heard_dropouts(&self) -> u64 {
        self.shared.heard.load(Ordering::Relaxed)
    }

    /// A hosted plugin has missed its tick since the program started: the count has its mark.
    pub fn plugin_late(&self) -> bool {
        self.shared.plugin_late.load(Ordering::Relaxed) > 0
    }

    /// The dropouts by kind since the program started (the playback checks read them: `crate::checks`).
    pub fn drops(&self) -> Drops {
        let s = &self.shared;
        let n = |a: &AtomicU64| a.load(Ordering::Relaxed);
        Drops { feeder: n(&s.feeder_late), plugin: n(&s.plugin_late), device: n(&s.device_late), heard: n(&s.heard) }
    }

    /// Readers of the dropout counters and the render time, for a simulated device to sample with every block
    /// (`crate::device::sim`): feeder, plugin, device, heard, render ns.
    pub fn probes(&self) -> Vec<crate::device::sim::Probe> {
        let s = &self.shared;
        let p = |name: &str, f: fn(&Shared) -> &AtomicU64| {
            let s = s.clone();
            crate::device::sim::Probe::new(name, move || f(&s).load(Ordering::Relaxed))
        };
        vec![
            p("feeder", |s| &s.feeder_late),
            p("plugin", |s| &s.plugin_late),
            p("device", |s| &s.device_late),
            p("heard", |s| &s.heard),
            p("render", |s| &s.render_ns),
        ]
    }

    /// Time the engine spends rendering per second of audio, 0..1 (more than 1: it cannot keep up), over the last
    /// quarter second of playback or live notes.
    pub fn load(&self) -> f32 {
        f32::from_bits(self.shared.load.load(Ordering::Relaxed))
    }

    /// Longest rendered playback tick in nanoseconds since the transport started.
    pub fn render_max_ns(&self) -> u64 {
        self.shared.render_max_ns.load(Ordering::Relaxed)
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn take_render_max_ns(&self) -> u64 {
        self.shared.render_max_ns.swap(0, Ordering::Relaxed)
    }

    /// Check the output of this transport without capturing other devices in the process.
    #[cfg(any(test, feature = "test-util"))]
    pub fn start_signal_check(&self) {
        self.shared.signal_blocks.store(0, Ordering::Relaxed);
        self.shared.silent_blocks.store(0, Ordering::Relaxed);
        self.shared.signal_check.store(true, Ordering::Release);
    }

    #[cfg(any(test, feature = "test-util"))]
    pub fn finish_signal_check(&self) -> (u64, u64) {
        self.shared.signal_check.store(false, Ordering::Release);
        (self.shared.signal_blocks.load(Ordering::Acquire), self.shared.silent_blocks.load(Ordering::Acquire))
    }

    /// Frames in the device's last block (0 before any stream ran).
    pub fn block(&self) -> u32 {
        self.shared.block.load(Ordering::Relaxed)
    }

    /// How far playback and live notes rendered ahead of the device since the last call (`None`: nothing played).
    #[cfg(any(test, feature = "test-util"))]
    pub fn take_ahead(&self) -> Option<Ahead> {
        self.shared.ahead.take()
    }

    /// The output device the stream that plays last opened.
    pub fn opened(&self) -> Option<DeviceInfo> {
        self.shared.opened.lock().ok()?.clone()
    }

    /// The open device fails as if it was unplugged (it opens again, see `audio_thread`).
    #[cfg(test)]
    fn fail_device(&self) {
        let _ = self.tx.send(Cmd::FailDevice);
    }

    /// Shows as playing without starting anything: what the UI sees between Play and the first sound (tests have no
    /// device, so a real Play stops again).
    #[cfg(any(test, feature = "test-util"))]
    pub fn pretend_playing(&self) {
        self.shared.state.store(PLAYING, Ordering::Release);
    }

    /// Shows as playing at `tick` of the pattern (`song` false) or the playlist, without starting anything.
    #[cfg(any(test, feature = "test-util"))]
    pub fn pretend_at(&self, tick: f64, song: bool) {
        if let Ok(mut p) = self.shared.pace.lock() {
            *p = None;
        }
        self.shared.state.store(PLAYING, Ordering::Release);
        self.shared.song.store(song, Ordering::Relaxed);
        self.shared.tick.store(tick.to_bits(), Ordering::Relaxed);
    }

    /// Streams open now (each feeder holds its voice counter in `Shared::engine_voices`).
    #[cfg(test)]
    fn streams(&self) -> usize {
        self.shared.engine_voices.lock().map_or(0, |v| v.iter().filter(|w| w.strong_count() > 0).count())
    }

    /// Times this transport's device opened (`device::opens` counts every transport's, and tests run at once).
    #[cfg(test)]
    fn device_opens(&self) -> u64 {
        self.shared.device_opens.load(Ordering::Acquire)
    }
}

/// Dropouts by kind (`Transport::drops`): device blocks the queue could not fill (the feeder was late), ticks a hosted
/// plugin missed (busy elsewhere), the device's own underruns; and of all of them, those heard over sound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drops {
    pub feeder: u64,
    pub plugin: u64,
    pub device: u64,
    pub heard: u64,
}

/// The audio thread ends with the transport: its streams, feeder threads and engines are gone, and it has let go of
/// the hosted plugins, before the app destroys them. Left running at exit, it still held the plugins of a playing or
/// paused stream; those were then destroyed as the process ended, after their plugin files had shut down, and the
/// app crashed on close.
impl Drop for Transport {
    fn drop(&mut self) {
        // Wake the audio thread and discard queued work when the transport is gone.
        self.shared.shutdown.store(true, Ordering::Release);
        drop(std::mem::replace(&mut self.tx, mpsc::channel().0));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The sample library for engines whose sampler channels Lemon Sampler instances play. They stretch for themselves
/// (spec: audio/time-stretch.md), and of a sample one of them plays the engine keeps only the length and rate Lemon
/// Sampler reads from the file's headers, for the files it can play from disk (spec: plugins/lemon-sampler.md "Keep on
/// disk (Haze)"); other files are decoded, a copy shared with the instance playing it. The note rules learn from
/// Lemon Sampler which files it loops, so a looping voice gets its note's end.
pub fn host_library(factory: Option<PathBuf>) -> SampleLibrary {
    let mut library = SampleLibrary::new(factory);
    library.resample_stretches = true;
    library.length_reader = Some(lemon_sampler::stream::length);
    library.loop_reader = Some(lemon_sampler::file_loops);
    library
}

/// An engine for `project` with the hosted plugins attached (`plugins`; a preview plays its channels itself), all from
/// one look at the list. The instruments come with the engine (`Engine::with_instruments`), so it keeps no decoded copy
/// of the samples they play from their files.
fn engine(
    project: &Project,
    library: &mut SampleLibrary,
    rate: u32,
    mode: PlayMode,
    inst: &Instruments,
    plugins: bool,
) -> Engine {
    let (list, fx) = inst.lock().ok().filter(|_| plugins).map(|l| (l.inst.clone(), l.fx.clone())).unwrap_or_default();
    if plugins && std::env::var_os("OS_DEBUG").is_some() {
        eprintln!("[transport] attach {} instrument(s), {} effect(s)", list.len(), fx.len());
    }
    // The engine hands its instruments one tick per call: Lemon Sampler's voices step on those calls.
    lemon_sampler::set_host_ticks(project.ppq);
    let mut e = Engine::with_instruments(project, library, rate, mode, &list);
    crate::effect_ports::attach_effects(&mut e, project, fx);
    crate::effect_ports::attach_outputs(&mut e, project);
    e
}

/// Where the bar holding `tick` starts on pattern `number`'s own grid (its time signatures, `Project::pattern_bars`).
fn bar_start(project: &Project, number: u16, tick: u64) -> u64 {
    let regions = project.pattern_bars(number);
    let i = regions.iter().rposition(|r| u64::from(r.0) <= tick).unwrap_or(0);
    let (start, bar) = (u64::from(regions[i].0), u64::from(regions[i].1.max(1)));
    start + tick.saturating_sub(start) / bar * bar
}

/// What a reset of the hosted plugins covers (`reset_some`, `Slot::reset`): the instruments (voices, tails, queued
/// notes), the effects (tails, delay lines).
const RESET_INST: u8 = 1;
const RESET_FX: u8 = 2;

/// Silences every hosted instrument and effect. Only called while no engine processes them.
fn reset_instruments(inst: &Instruments) {
    reset_hosts(inst, true);
}

/// Resets every hosted instrument, and every hosted effect when `effects`. Only called while no engine processes them.
///
/// A start of playback (Play, a jump while playing) calls it with "Reset plugins on transport" (spec:
/// ui/settings-choices.md "Transport: Play truncated notes and Reset plugins"): on, every hosted plugin is reset before
/// the first block at the new place; off, the effects are left alone, so a delay's tail rings on through the start. The
/// instruments are reset either way at a jump: the new engine does not know the notes the old one held at them (a
/// Haze choice; what FL does to an instrument's voices at a jump is not measured). A Play while a Stop's tails
/// ring leaves them alone too: the Stop let go of their notes, and their releases ring on into the new playback, as in
/// FL (spec: audio/transport.md "Tails after Pause and Stop").
fn reset_hosts(inst: &Instruments, effects: bool) {
    reset_some(inst, RESET_INST | if effects { RESET_FX } else { 0 });
}

/// Resets the hosted plugins `bits` names (`RESET_INST`, `RESET_FX`).
fn reset_some(inst: &Instruments, bits: u8) {
    let (list, fx): (Vec<SharedInstrument>, Vec<SharedEffect>) = inst
        .lock()
        .map(|l| {
            let list = l.inst.iter().filter(|_| bits & RESET_INST != 0).map(|(_, i)| i.clone()).collect();
            (list, l.fx.iter().filter(|_| bits & RESET_FX != 0).map(|(_, _, f)| f.clone()).collect())
        })
        .unwrap_or_default();
    for i in list {
        if let Ok(mut i) = i.lock() {
            i.reset();
        }
    }
    for f in fx {
        if let Ok(mut f) = f.lock() {
            f.reset_fx();
        }
    }
}

/// A playback: the request it answers, the project playing (edits replace it), its mode, and "Play truncated notes on
/// transport" as it started with (a move to new audio settings keeps it).
struct Play {
    generation: u64,
    project: Project,
    mode: PlayMode,
    truncated: bool,
}

/// What the stream's engine is.
enum Role {
    /// None, or one that has played out.
    Idle,
    /// The playback, playing or paused in the engine (`Ctl::held`).
    Song(Play),
    /// The stopped playback ringing out its effects' tails: its channels held as at Pause, its mixer running on.
    Ringing(Play, Ringing),
    /// Live notes while nothing plays (an engine with no schedule, `live_project`), and the instruments while an
    /// editor is open.
    Live,
}

/// Unstarted playback graphs. Hosted plugins remain owned by the existing host and are processed only
/// after a graph is handed to the stream.
struct Prepared {
    project: Project,
    graphs: Vec<(PlayMode, Engine)>,
}

/// The audio thread's state. The output device's stream (`main`) lasts while the device is open; whatever plays is its
/// engine, handed in or changed in place, so the hosted plugins are only ever processed by its feeder: one engine at a
/// time, the next one after the resets it asked for (`Stream::swap`).
struct Audio {
    shared: Arc<Shared>,
    latest: Arc<Mutex<Option<(u64, Project)>>>,
    /// Revision of the most recent full `Cmd::Update` applied here; earlier `Cmd::LiveEdits` are stale and ignored.
    applied_rev: u64,
    inst: Instruments,
    library: SampleLibrary,
    prefetch: residency::Prefetch,
    /// The stream that plays: playback, live notes, tails, the instruments while an editor is open.
    main: Option<Stream>,
    /// One-shot previews play on a stream of their own (their engines host no plugins), so they also sound while
    /// playing or paused; when a time-limited one (browser samples) is faded out.
    pre: Option<Stream>,
    preview_until: Option<Instant>,
    role: Role,
    /// A paused playback while the live engine has the instruments (live notes, an open editor; it lets go of the notes
    /// it held at them, `Engine::release_instruments`), or one paused when it moved to a new stream.
    parked: Option<(Engine, Play)>,
    live_project: Option<Project>,
    prepared: Option<Prepared>,
    /// Resets owed to the hosted plugins: done with the next engine handed in (`Stream::swap`), or here once nothing
    /// processes them (a stopped playback's instruments once its channels have faded while its tails ring).
    pend: u8,
    /// The instruments may hold something since they were last reset: a start of playback resets them.
    dirty: bool,
    /// An editor is open: the live engine plays while nothing plays (`Transport::listen`). One that would not start is
    /// tried again on the next change of state, not every loop.
    listen: bool,
    listen_retry: bool,
    /// Auto close (`Transport::close_device`): no stream opens while `closed`; the playback waits in `held` (project,
    /// mode, generation, where); the streams fade out until `closing`, then they and the device go.
    closed: bool,
    closing: Option<Instant>,
    held: Option<(Project, PlayMode, u64, At)>,
    /// When a Stop's rewind is made again, once the callback can no longer publish a position from before it.
    rewind_at: Option<Instant>,
    /// The device failed while in use; the playback waits in `held` until it opens again.
    lost: Option<Lost>,
    /// An ASIO driver chosen opens at once (at the start, with new settings), not with the first note: it stays open,
    /// and loading it takes a while. When it does not open it is tried again (`ASIO_TRIES`): when, and the tries so far.
    open_asio: Option<(Instant, usize)>,
    /// Every stream above plays through it (dropped after them).
    device: OutputDevice,
}

fn audio_thread(
    rx: Receiver<Cmd>,
    shared: Arc<Shared>,
    latest: Arc<Mutex<Option<(u64, Project)>>>,
    inst: Instruments,
    library: SampleLibrary,
) {
    #[cfg(any(test, feature = "test-util"))]
    let mut device = OutputDevice::counted(shared.device_opens.clone());
    #[cfg(not(any(test, feature = "test-util")))]
    let mut device = OutputDevice::default();
    device.set_master_tap(Some(Arc::new(MasterBusTap(shared.clone()))));
    let mut a = Audio {
        shared,
        latest,
        applied_rev: 0,
        inst,
        library,
        prefetch: residency::Prefetch::default(),
        main: None,
        pre: None,
        preview_until: None,
        role: Role::Idle,
        parked: None,
        live_project: None,
        prepared: None,
        pend: 0,
        dirty: true,
        listen: false,
        listen_retry: false,
        closed: false,
        closing: None,
        held: None,
        rewind_at: None,
        lost: None,
        open_asio: (!HEADLESS.load(Ordering::Acquire)).then(|| (Instant::now(), 0)),
        device,
    };
    // OS_DEBUG: how far playback renders ahead of the device, every 2 s.
    let debug = std::env::var_os("OS_DEBUG").is_some();
    let mut logged = Instant::now();
    loop {
        if a.shared.shutdown.load(Ordering::Acquire) {
            return;
        }
        crate::device::pump();
        let deadline = if debug || a.device.is_open() {
            // An open device may owe driver messages, source retirement, input or error notifications.
            Some(Instant::now() + Duration::from_millis(10))
        } else {
            [
                a.open_asio.filter(|_| !a.closed && a.lost.is_none()).map(|(at, _)| at),
                a.lost.as_ref().filter(|_| !a.closed).map(|device| device.next),
                a.closing.map(|at| at + CLOSE_AFTER),
                a.preview_until,
                a.rewind_at,
            ]
            .into_iter()
            .flatten()
            .min()
        };
        let command = match deadline {
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        if a.shared.shutdown.load(Ordering::Acquire) {
            return;
        }
        match command {
            Ok(cmd) => a.command(cmd),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        a.after();
        if debug && logged.elapsed() >= Duration::from_secs(2) {
            logged = Instant::now();
            a.log();
        }
    }
}

impl Audio {
    /// Prepare an idle stream, including during live preview. A queued Play may already have published PLAYING before
    /// its preceding project update is handled, so build the requested mode before returning to that command.
    fn prepare_playback(&mut self) {
        if self.closed
            || self.lost.is_some()
            || self.closing.is_some()
            || HEADLESS.load(Ordering::Acquire)
            || !matches!(self.role, Role::Idle | Role::Live)
        {
            return;
        }
        let Some(project) = self.live_project.clone() else { return };
        if self.prepared.as_ref().is_none_or(|p| p.project != project) {
            self.prepared = None;
        }
        let Ok((rate, pairs)) = self.stream().map(|s| (s.rate, s.pairs)) else { return };
        let pattern = PlayMode::Pattern(project.current_pattern.unwrap_or(1));
        let modes = if self.shared.song.load(Ordering::Acquire) {
            [PlayMode::Song, pattern]
        } else {
            [pattern, PlayMode::Song]
        };
        let mut prepared =
            self.prepared.take().unwrap_or_else(|| Prepared { project: project.clone(), graphs: Vec::new() });
        for (i, mode) in modes.into_iter().enumerate() {
            // Play may arrive while the first graph is being built. Hand it
            // the prepared graph without waiting for the other mode.
            if i > 0 && self.shared.state.load(Ordering::Acquire) != STOPPED {
                break;
            }
            if !prepared.graphs.iter().any(|(m, _)| *m == mode) {
                let graph = self.build(&project, mode, Kind::Song, At::default(), rate, pairs);
                prepared.graphs.push((mode, graph));
            }
        }
        self.prepared = Some(prepared);
        #[cfg(test)]
        self.shared.prepared_ready.fetch_add(1, Ordering::Release);
    }

    fn report(&self, e: String) {
        if let Ok(mut slot) = self.shared.error.lock() {
            *slot = Some(e);
        }
    }

    /// The stream that plays, opened (with the device) if it is not, or not on the device open now.
    fn stream(&mut self) -> Result<&Stream, String> {
        if self
            .main
            .as_ref()
            .is_some_and(|s| s.settings != crate::audio_cfg::AudioCfg::current() || self.device.failure().is_some())
        {
            self.main = None;
            self.prepared = None;
            self.role = Role::Idle;
        }
        if self.main.is_none() {
            self.main = Some(Stream::open(&mut self.device, &self.shared, &self.inst, false)?);
        }
        Ok(self.main.as_ref().expect("opened"))
    }

    /// The previews' stream, opened if it is not.
    fn preview_stream(&mut self) -> Result<&Stream, String> {
        if self.pre.as_ref().is_some_and(|s| s.settings != crate::audio_cfg::AudioCfg::current()) {
            self.pre = None;
        }
        if self.pre.is_none() {
            self.pre = Some(Stream::open(&mut self.device, &self.shared, &self.inst, true)?);
        }
        Ok(self.pre.as_ref().expect("opened"))
    }

    /// An engine for the stream `s` plays on: the playback of `project` from `at`, live notes, or a preview.
    fn build(&mut self, project: &Project, mode: PlayMode, kind: Kind, at: At, rate: u32, pairs: usize) -> Engine {
        let song = kind == Kind::Song;
        let mut e = engine(project, &mut self.library, rate, mode, &self.inst, kind != Kind::Preview);
        // The device's output pairs, and its inputs for the mixer tracks that hear them (a preview hears none; spec:
        // audio/track-io.md §2.2).
        let input = (kind != Kind::Preview).then(|| crate::device::input_reader((f64::from(rate) * MARGIN_MAX) as u64));
        e.set_device(pairs, input.map(|i| Box::new(i) as Box<dyn engine::DeviceInput>));
        // Playback loops: a pattern on its bar line, the song at its end (back to the start).
        e.set_looping(song);
        if kind == Kind::Live {
            e.clear_schedule();
            e.set_awake(self.listen);
        }
        // Playback clicks with the metronome switch; live notes and previews never do (spec: ui/metronome.md §4).
        if song {
            e.set_metronome(crate::metronome::switch());
        }
        // Seek before anything is rendered, so the first block is already the start position.
        if at.tick > 0.0 {
            e.set_truncated_on_transport(at.truncated);
            e.seek_tick(at.tick as u64);
            if song {
                let tempo = project.tick_tempo(project.tempo.unwrap_or(140.0));
                self.shared
                    .position
                    .store(engine::laws::tick_to_frame(at.tick, project.ppq.max(1), tempo, rate), Ordering::Relaxed);
            }
        }
        if song && at.count_in > 0 {
            e.set_count_in(at.count_in);
        }
        if song {
            e.set_run_on(run_on_flag());
            e.set_nudge(nudge_flag());
            e.set_half_speed(half_flag());
            e.set_record_tap(self.shared.record.lock().ok().and_then(|t| t.clone()));
            if let Some(gate) = self.shared.gate.lock().ok().and_then(|g| *g) {
                e.set_load_gate(gate);
            }
        }
        e
    }

    /// Hands `e` (or nothing) to the stream that plays, with the resets owed; the engine it played goes (freed here).
    fn hand(&mut self, e: Option<Engine>, fade_in: bool, reset: u8, report: bool) {
        let reset = reset | std::mem::take(&mut self.pend);
        if let Some(s) = &self.main {
            drop(s.swap(e, fade_in, reset, report));
        } else if reset != 0 {
            reset_some(&self.inst, reset);
        }
        if reset & RESET_INST != 0 {
            self.dirty = false;
        }
    }

    /// Remembers how the playback uses the workers for the one that follows.
    fn keep_gate(&self) {
        let gate = match (&self.role, &self.parked) {
            (Role::Song(_), _) => self.main.as_ref().and_then(|s| s.with(|e| e.load_gate())),
            (_, Some((e, _))) => Some(e.load_gate()),
            _ => None,
        };
        if let (Some(g), Ok(mut slot)) = (gate, self.shared.gate.lock()) {
            *slot = Some(g);
        }
    }

    /// The playback plays now (not paused in the engine).
    fn playing(&self) -> bool {
        matches!(self.role, Role::Song(_)) && self.main.as_ref().is_some_and(|s| !s.ctl.held.load(Ordering::Relaxed))
    }

    /// The live engine plays on the stream, built from `project`, when nothing holds it (`holds`): before any playback,
    /// and once a stopped one's tails are over. A playback parked lets go of what it held at the instruments. False with
    /// no project to build it from or no device.
    fn go_live(&mut self, project: Option<&Project>) -> bool {
        if matches!(self.role, Role::Live) {
            return true;
        }
        let Some(project) = project else { return false };
        let (rate, pairs) = match self.stream() {
            Ok(s) => (s.rate, s.pairs),
            Err(e) => {
                self.report(e);
                return false;
            }
        };
        let e = self.build(project, PlayMode::Pattern(1), Kind::Live, At::default(), rate, pairs);
        if let Some((p, _)) = self.parked.as_mut() {
            p.release_instruments();
        }
        self.hand(Some(e), false, 0, false);
        self.role = Role::Live;
        self.dirty = true;
        true
    }

    /// A playback paused, or stopped and ringing out its tails, holds the stream: it plays what is played live and the
    /// instruments an open editor plays (`Engine::render_held`), so no other engine takes its plugins over. They have
    /// been played since they were last reset.
    fn holds(&mut self) -> bool {
        let holds = self.main.is_some() && matches!(self.role, Role::Song(_) | Role::Ringing(..));
        self.dirty |= holds;
        holds
    }

    /// The engine a live note goes to plays now: the playback while it plays or holds the stream, else the live engine.
    fn live_target(&mut self, tap: bool) -> bool {
        if self.playing() || self.holds() {
            return true;
        }
        // A click needs no channel: it also starts the live engine before any project was sent.
        let project = self.live_project.clone().or(tap.then(Project::default));
        self.go_live(project.as_ref())
    }

    /// The playback and a paused one parked (each rebuilt for an edited project, the instruments or the factory
    /// folder): a new engine takes over at the playing position (`Engine::continue_from`), built outside the lock.
    fn rebuild(&mut self) {
        self.rebuild_from(None);
    }

    /// `rebuild`; `from`: the pattern the playback played until now, when it switches to the one its mode now names
    /// (`Engine::pattern_switched`, on the grid of `from`).
    fn rebuild_from(&mut self, from: Option<u16>) {
        let Audio { role, parked, main, library, inst, live_project, .. } = self;
        let Some(s) = main.as_ref() else { return };
        let spec = match role {
            Role::Song(p) | Role::Ringing(p, _) => Some((&p.project, p.mode, false)),
            Role::Live => live_project.as_ref().map(|p| (p, PlayMode::Pattern(1), true)),
            Role::Idle => None,
        };
        let switched = |e: &mut Engine, project: &Project| {
            if let Some(from) = from {
                e.pattern_switched(|tick| bar_start(project, from, tick));
            }
        };
        if let Some((project, mode, live)) = spec {
            let mut e = engine(project, library, s.rate, mode, inst, true);
            if live {
                e.clear_schedule();
            }
            let old = s.slot.lock().ok().and_then(|mut slot| {
                let old = slot.engine.as_mut()?;
                e.continue_from(old);
                if !live {
                    switched(&mut e, project);
                }
                Some(std::mem::replace(old, e))
            });
            drop(old); // freed after the feeder has the new engine
            s.feed.wake();
        }
        if let Some((old, p)) = parked.as_mut() {
            let mut e = engine(&p.project, library, s.rate, p.mode, inst, true);
            e.continue_from(old);
            switched(&mut e, &p.project);
            *old = e;
        }
    }

    /// The current pattern changed while a pattern plays or is paused (`Transport::switch_pattern`): the playback goes
    /// on with pattern `n` from where it is (spec: audio/transport.md "Switching patterns while playing").
    fn switch_pattern(&mut self, n: u16) {
        let playing = match &mut self.role {
            Role::Song(p) => Some(p),
            _ => None,
        };
        let mut from = None;
        for p in [playing, self.parked.as_mut().map(|(_, p)| p)].into_iter().flatten() {
            if let PlayMode::Pattern(old) = p.mode
                && old != n
            {
                from = Some(old);
                p.mode = PlayMode::Pattern(n);
            }
        }
        if from.is_some() {
            self.rebuild_from(from);
        }
    }

    /// Starts playback `project` at `at` on the stream (paused: parked there until Resume).
    /// `carry`: the engine on the stream rings out tails that go on into this playback (`Engine::carry_on`).
    fn start(&mut self, project: Project, mode: PlayMode, generation: u64, at: At, carry: bool) -> Result<(), String> {
        let (rate, pairs) = self.stream().map(|s| (s.rate, s.pairs))?;
        let ready = if !at.paused && at.count_in == 0 {
            self.prepared.as_mut().filter(|p| p.project == project).and_then(|p| {
                let i = p.graphs.iter().position(|(m, _)| *m == mode)?;
                Some(p.graphs.swap_remove(i).1)
            })
        } else {
            None
        };
        #[cfg(test)]
        if ready.is_some() {
            self.shared.prepared_hits.fetch_add(1, Ordering::Release);
        }
        let was_ready = ready.is_some();
        let mut e = ready.unwrap_or_else(|| self.build(&project, mode, Kind::Song, at, rate, pairs));
        // A prepared graph can be positioned before it is handed to the feeder. Rebuilding it for
        // every nonzero start makes Play depend on the size of the entire project.
        if was_ready && at.tick > 0.0 {
            e.set_truncated_on_transport(at.truncated);
            e.seek_tick(at.tick as u64);
            let tempo = project.tick_tempo(project.tempo.unwrap_or(140.0));
            self.shared
                .position
                .store(engine::laws::tick_to_frame(at.tick, project.ppq.max(1), tempo, rate), Ordering::Relaxed);
        }
        // Preferences and recording state may have changed since the graph was prepared.
        e.set_run_on(run_on_flag());
        e.set_nudge(nudge_flag());
        e.set_half_speed(half_flag());
        e.set_record_tap(self.shared.record.lock().ok().and_then(|t| t.clone()));
        if let Some(gate) = self.shared.gate.lock().ok().and_then(|g| *g) {
            e.set_load_gate(gate);
        }
        let p = Play { generation, project, mode, truncated: at.truncated };
        if at.paused {
            self.parked = Some((e, p));
        } else if carry {
            let s = self.main.as_ref().expect("opened");
            s.ctl.held.store(false, Ordering::Relaxed);
            s.with(|old| e.carry_on(old));
            // Started in the middle of the song, its channels come in from silence; the tails go on as they were.
            if at.tick > 0.0 {
                e.fade_in_channels();
            }
            drop(s.follow(e, std::mem::take(&mut self.pend), true));
            self.role = Role::Song(p);
        } else {
            self.main.as_ref().expect("opened").ctl.held.store(false, Ordering::Relaxed);
            // Started in the middle of the song, it comes in from silence.
            self.hand(Some(e), at.tick > 0.0, 0, true);
            self.role = Role::Song(p);
        }
        self.dirty = true;
        Ok(())
    }

    /// The playback, playing or paused, and where it is heard: what a new stream starts again from.
    fn take_playback(&mut self) -> Option<(Play, At)> {
        let tick = f64::from_bits(self.shared.tick.load(Ordering::Relaxed));
        let at = |p: &Play, paused: bool| At { tick, paused, truncated: p.truncated, count_in: 0 };
        let held = self.main.as_ref().is_some_and(|s| s.ctl.held.load(Ordering::Relaxed));
        let song = match std::mem::replace(&mut self.role, Role::Idle) {
            Role::Song(p) => Some((at(&p, held), p)),
            _ => None,
        };
        let parked = self.parked.take().map(|(_, p)| (at(&p, true), p));
        song.or(parked).map(|(a, p)| (p, a))
    }

    fn command(&mut self, cmd: Cmd) {
        match cmd {
            // The output is closed by Auto close: previews and live notes find no stream and open none.
            // So is a device that failed, until it opens again.
            Cmd::Preview(_)
            | Cmd::PreviewFor(..)
            | Cmd::PreviewSong(_)
            | Cmd::NoteOn(..)
            | Cmd::NoteOnTagged(..)
            | Cmd::Midi(..)
            | Cmd::TapClick(..)
                if self.closed || self.lost.is_some() => {}
            Cmd::LiveEdits(rev, edits) => {
                if rev < self.applied_rev {
                    return;
                }
                if let Some(s) = &self.main {
                    s.with(|e| edits.iter().for_each(|&x| e.apply_edit(x)));
                }
                if let Some((e, _)) = self.parked.as_mut() {
                    edits.iter().for_each(|&x| e.apply_edit(x));
                }
                if let Some(p) = self.prepared.as_mut() {
                    for (_, e) in &mut p.graphs {
                        edits.iter().for_each(|&x| e.apply_edit(x));
                    }
                    edits.iter().for_each(|x| x.apply_to(&mut p.project));
                }
                let role = match &mut self.role {
                    Role::Song(p) | Role::Ringing(p, _) => Some(&mut p.project),
                    _ => None,
                };
                for p in [
                    role,
                    self.parked.as_mut().map(|p| &mut p.1.project),
                    self.held.as_mut().map(|h| &mut h.0),
                    self.live_project.as_mut(),
                ]
                .into_iter()
                .flatten()
                {
                    edits.iter().for_each(|x| x.apply_to(p));
                }
            }
            Cmd::Update => {
                if let Some((rev, project)) = self.latest.lock().ok().and_then(|mut l| l.take()) {
                    self.prepared = None;
                    self.applied_rev = rev;
                    if let Role::Song(p) | Role::Ringing(p, _) = &mut self.role {
                        p.project = project.clone();
                    }
                    if let Some((_, p)) = self.parked.as_mut() {
                        p.project = project.clone();
                    }
                    if let Some(h) = self.held.as_mut() {
                        h.0 = project.clone();
                    }
                    self.live_project = Some(project);
                    self.rebuild();
                    self.prepare_playback();
                }
            }
            Cmd::Pattern(n) => self.switch_pattern(n),
            Cmd::Record => {
                let tap = self.shared.record.lock().ok().and_then(|t| t.clone());
                if let (Role::Song(_), Some(s)) = (&self.role, &self.main) {
                    s.with(|e| e.set_record_tap(tap.clone()));
                }
                if let Some((e, _)) = self.parked.as_mut() {
                    e.set_record_tap(tap);
                }
            }
            Cmd::Instruments => {
                self.prepared = None;
                self.rebuild();
                self.prepare_playback();
            }
            Cmd::Listen(on) => {
                self.listen = on;
                self.listen_retry = true;
                if let (Role::Live, Some(s)) = (&self.role, &self.main) {
                    s.with(|e| e.set_awake(on));
                }
            }
            cmd @ (Cmd::NoteOn(..) | Cmd::NoteOnTagged(..) | Cmd::Midi(..) | Cmd::TapClick(..)) => {
                if self.live_target(matches!(cmd, Cmd::TapClick(..)))
                    && let Some(s) = &self.main
                {
                    s.with(|e| match cmd {
                        Cmd::NoteOn(ch, key, vel, midi) => e.note_on_midi(ch, key, vel, midi),
                        Cmd::NoteOnTagged(ch, key, vel, midi, token) => e.note_on_tagged(ch, key, vel, midi, token),
                        Cmd::Midi(ch, bytes, bend) => e.midi(ch, bytes, bend),
                        Cmd::TapClick(accent, db) => e.tap_click(accent, db),
                        _ => {}
                    });
                }
            }
            Cmd::NoteOff(ch, key) => {
                if let Some(s) = &self.main {
                    s.with(|e| e.note_off(ch, key));
                }
                if let Some((e, _)) = self.parked.as_mut() {
                    e.note_off(ch, key);
                }
            }
            Cmd::NoteOffTagged(ch, key, token) => {
                if let Some(s) = &self.main {
                    s.with(|e| e.note_off_tagged(ch, key, token));
                }
                if let Some((e, _)) = self.parked.as_mut() {
                    e.note_off_tagged(ch, key, token);
                }
            }
            Cmd::PreviewFor(project, limit) => self.preview(&project, PlayMode::Pattern(1), limit),
            Cmd::StopPreview => {
                self.preview_until = None;
                if let Some(s) = &self.pre {
                    drop(s.swap(None, false, 0, false));
                }
            }
            Cmd::PreviewSong(project) => self.preview_clip(*project),
            Cmd::Preview(project) => {
                // A plugin channel's preview plays as a timed live note on the engine that hosts the instrument.
                let note = project.patterns.first().and_then(|p| p.notes.first()).copied();
                let row = note.and_then(|n| project.channels.iter().position(|c| c.index == n.channel));
                let hosted = row.is_some_and(|r| self.inst.lock().is_ok_and(|l| l.inst.iter().any(|(i, _)| *i == r)));
                match (hosted, note, row) {
                    (true, Some(n), Some(r)) => {
                        let ready = self.playing() || self.holds() || {
                            let p = self.live_project.clone().unwrap_or_else(|| (*project).clone());
                            self.go_live(Some(&p))
                        };
                        if let (true, Some(s)) = (ready, &self.main) {
                            let tempo = project.tick_tempo(project.tempo.unwrap_or(140.0));
                            let frames = engine::laws::tick_to_frame(
                                f64::from(n.length.max(1)),
                                project.ppq.max(1),
                                tempo,
                                s.rate,
                            );
                            s.with(|e| e.note_for(r, n.key, n.velocity, frames));
                        }
                    }
                    _ => self.preview(&project, PlayMode::Pattern(1), None),
                }
            }
            Cmd::Play(project, mode, start, generation, starts) => self.play(*project, mode, start, generation, starts),
            Cmd::Reopen => self.reopen(),
            Cmd::Pause => {
                // The engine holds its channels where they are and lets the mixer's effects ring out.
                if let (Role::Song(_), Some(s)) = (&self.role, &self.main) {
                    s.ctl.held.store(true, Ordering::Relaxed);
                    s.with(|e| e.pause());
                }
                self.listen_retry = true;
            }
            Cmd::Resume => self.resume(),
            Cmd::Stop(ring) => {
                self.stop(ring);
                self.prepare_playback();
            }
            Cmd::LeaveProject(revision) => {
                // Stop the old graph without preparing it again. The next update
                // prepares the replacement project.
                self.stop(false);
                // A queued Update may already have taken a newer project from the coalescing slot.
                if self.applied_rev <= revision {
                    self.live_project = None;
                    self.prepared = None;
                }
                self.library.clear_project();
                self.prefetch.reset();
            }
            Cmd::Factory(dir) => {
                self.prepared = None;
                self.library.set_factory_dir(dir);
                self.rebuild();
                self.prepare_playback();
            }
            Cmd::AsioPanel if self.closed => self.report("the output is let go of (Auto close)".into()),
            Cmd::AsioPanel => {
                if let Err(e) = self.device.asio_panel() {
                    self.report(e);
                }
            }
            Cmd::Close => self.close(),
            Cmd::Open => {
                self.open();
                self.prepare_playback();
            }
            #[cfg(test)]
            Cmd::FailDevice => self.device.fail("test"),
            #[cfg(test)]
            Cmd::Barrier(done) => {
                let _ = done.send(());
            }
            Cmd::Export(project, mode, rate, job) => self.export(&project, mode, rate, &job),
        }
    }

    /// One note (or a clip, a sample) once on the previews' stream, replacing the one sounding, faded out after
    /// `limit` if still sounding.
    fn preview(&mut self, project: &Project, mode: PlayMode, limit: Option<Duration>) {
        self.preview_until = limit.map(|d| Instant::now() + d);
        let (rate, pairs) = match self.preview_stream() {
            Ok(s) => (s.rate, s.pairs),
            Err(e) => return self.report(e),
        };
        let e = self.build(project, mode, Kind::Preview, At::default(), rate, pairs);
        if let Some(s) = &self.pre {
            drop(s.swap(Some(e), false, 0, false));
        }
    }

    /// A clip's Preview (spec: ui/playlist.md §10). The previews' stream hosts no plugins, so a pattern's notes on hosted
    /// instruments play as timed live notes on the engine that hosts them, and the rest on the previews' stream.
    fn preview_clip(&mut self, mut project: Project) {
        let hosted: Vec<usize> = self.inst.lock().map(|l| l.inst.iter().map(|(i, _)| *i).collect()).unwrap_or_default();
        let is_pattern = project
            .arrangement()
            .is_some_and(|a| a.clips.iter().all(|c| matches!(c.source, model::ClipSource::Pattern(_))));
        let notes: Vec<_> = if is_pattern {
            engine::scheduled_notes(&project, PlayMode::Song).into_iter().filter(|n| hosted.contains(&n.2)).collect()
        } else {
            Vec::new()
        };
        if !notes.is_empty() {
            let ready = self.playing() || self.holds() || {
                let p = self.live_project.clone().unwrap_or_else(|| project.clone());
                self.go_live(Some(&p))
            };
            if let (true, Some(s)) = (ready, &self.main) {
                let tempo = project.tick_tempo(project.tempo.unwrap_or(140.0));
                let frames = |ticks: u64| engine::laws::tick_to_frame(ticks as f64, project.ppq.max(1), tempo, s.rate);
                let timed: Vec<_> =
                    notes.iter().map(|&(at, len, ch, key, vel)| (frames(at), frames(len), ch, key, vel)).collect();
                s.with(|e| e.notes_for(&timed));
            }
            let rows: Vec<u16> = hosted.iter().filter_map(|&r| project.channels.get(r).map(|c| c.index)).collect();
            for p in &mut project.patterns {
                p.notes.retain(|n| !rows.contains(&n.channel));
            }
        }
        self.preview(&project, PlayMode::Song, None);
    }

    fn play(&mut self, project: Project, mode: PlayMode, start: f64, generation: u64, starts: Starts) {
        // A newer request (stop, another play) already superseded this one.
        if generation != self.shared.generation.load(Ordering::Acquire) {
            return;
        }
        // A Play asked for while Auto close holds the output opens it (and drops the playback it held); so does one
        // while the device that failed is being tried again.
        self.closed = false;
        self.closing = None;
        self.held = None;
        self.lost = None;
        // Starting either playback mode supersedes live previews, including held keys.
        if let Some(s) = &self.main {
            s.with(|e| e.cancel_live_notes());
        }
        if let Some(s) = &self.pre {
            drop(s.swap(None, false, 0, false));
            self.preview_until = None;
        }
        // The engine before fades out from what it has queued while the new one starts: the playback, the live
        // engine. Tails ringing after Stop go on into the new one unbroken (with "Reset plugins on transport" off their
        // hosted plugins ring on through the start, `reset_hosts`). Typed notes go into the playing engine.
        self.keep_gate();
        self.parked = None;
        let ringing = matches!(std::mem::replace(&mut self.role, Role::Idle), Role::Ringing(..));
        self.listen_retry = true;
        self.live_project = Some(project.clone());
        self.prefetch.reset();
        if mode == PlayMode::Song {
            self.prefetch.schedule(&project, start, self.library.factory_dir.as_ref());
        }
        let at = At { tick: start, paused: false, truncated: starts.truncated, count_in: starts.count_in };
        // The instruments are reset unless nothing has played them since they were, or they ring out what the Stop
        // before let go of (`reset_hosts`).
        let inst = self.dirty && !ringing;
        self.pend |= if inst { RESET_INST } else { 0 } | if starts.reset { RESET_INST | RESET_FX } else { 0 };
        let carry = ringing && self.pend & (RESET_INST | RESET_FX) == 0;
        if let Err(e) = self.start(project, mode, generation, at, carry) {
            self.report(e);
            let _ = self.shared.state.compare_exchange(PLAYING, STOPPED, Ordering::AcqRel, Ordering::Acquire);
            self.shared.rewind(0.0);
        }
    }

    fn resume(&mut self) {
        // A playback parked while the live engine played: it takes the stream again, coming in from silence (the
        // live engine fades out; the playback delivers its own note offs).
        if let Some((mut e, p)) = self.parked.take() {
            if let Some(s) = &self.main {
                s.with(|e| e.cancel_live_notes());
            }
            e.resume();
            match self.stream() {
                Ok(s) => s.ctl.held.store(false, Ordering::Relaxed),
                Err(err) => {
                    self.report(err);
                    self.parked = Some((e, p));
                    return;
                }
            }
            self.hand(Some(e), true, 0, true);
            self.role = Role::Song(p);
            self.dirty = true;
            return;
        }
        if let (Role::Song(_), Some(s)) = (&self.role, &self.main) {
            s.with(|e| e.resume());
            s.ctl.held.store(false, Ordering::Relaxed);
        } else if let Some(s) = &self.main {
            s.with(|e| e.cancel_live_notes());
        }
    }

    /// Stop: the playback's channels fade out. Its hosted plugins ring out their tails (an instrument's release and
    /// its own effects, the mixer's reverb and delay) as in FL: its channels are held as at Pause (`Engine::pause`:
    /// the instruments are let go of their notes and go on being processed) while its mixer runs on, until the tails
    /// are quiet (`Ringing`), and the plugins are reset then, so no frozen tail comes back with the next engine.
    /// Without `ring` (Stop sound), with no effects or instruments to ring, or at a Stop while tails ring, they are
    /// reset at once.
    /// Previews and live notes end.
    fn stop(&mut self, ring: bool) {
        if let Some((e, _)) = self.parked.as_mut() {
            e.cancel_live_notes();
        }
        self.keep_gate();
        if let Some(p) = &self.pre {
            drop(p.swap(None, false, 0, false));
        }
        self.preview_until = None;
        self.held = None;
        // Paused with the live engine processing its plugins: its effects rang there.
        let parked = self.parked.take().is_some();
        let hosted = self.inst.lock().is_ok_and(|l| !l.fx.is_empty() || !l.inst.is_empty());
        let builtin_hold = if ring && !parked {
            self.main.as_ref().and_then(|s| s.with(|e| e.builtin_tail_hold())).flatten()
        } else {
            None
        };
        match std::mem::replace(&mut self.role, Role::Idle) {
            Role::Song(p) if ring && (hosted || builtin_hold.is_some()) && !parked && self.main.is_some() => {
                let s = self.main.as_ref().expect("checked");
                s.ctl.report.store(false, Ordering::Relaxed);
                s.ctl.held.store(true, Ordering::Relaxed);
                s.with(|e| e.pause());
                let mut ringing = Ringing::new(Instant::now());
                if let Some(hold) = builtin_hold {
                    // A long delay can be silent for longer than the normal quiet interval before its next echo.
                    ringing.quiet_for = RING_QUIET.max(hold.saturating_add(CLOSE_AFTER));
                }
                self.role = Role::Ringing(p, ringing);
            }
            _ => {
                if let Some(s) = &self.main {
                    s.with(|e| e.cancel_live_notes());
                }
                self.hand(None, false, RESET_INST | RESET_FX, false);
                self.library.cool();
            }
        }
        if let Ok(mut sounding) = self.shared.sounding.lock() {
            sounding.clear();
        }
        self.rewind_at = Some(Instant::now() + CLOSE_AFTER);
        self.listen_retry = true;
    }

    fn reopen(&mut self) {
        self.prepared = None;
        self.listen_retry = true;
        self.open_asio = Some((Instant::now(), 0));
        self.preview_until = None;
        let ringing = matches!(self.role, Role::Ringing(..));
        let playback = self.take_playback();
        // The next stream opens the device with the new settings; a device that failed is tried with them at once.
        // Until one opens, the page says so rather than show the device let go of.
        self.main = None;
        self.pre = None;
        self.closing = None;
        self.device.close();
        if let Ok(mut o) = self.shared.opened.lock() {
            *o = None;
        }
        if let Some(l) = self.lost.as_mut() {
            (l.next, l.tries) = (Instant::now(), 0);
        }
        // Tails ringing after Stop go with their stream; their effects start again from silence. The playback goes on
        // from the position heard on a stream with the new settings; the new engine does not know the notes the old
        // one held at the instruments.
        if ringing || playback.is_some() {
            reset_instruments(&self.inst);
            (self.pend, self.dirty) = (0, false);
        }
        if let Some((p, at)) = playback {
            let generation = p.generation;
            if let Err(e) = self.start(p.project, p.mode, generation, at, false) {
                self.report(e);
                if generation == self.shared.generation.load(Ordering::Acquire) {
                    self.shared.state.store(STOPPED, Ordering::Release);
                    self.shared.rewind(0.0);
                }
            }
        }
    }

    fn close(&mut self) {
        self.prepared = None;
        self.closed = true;
        // The playback (paused by the app) is held where it was heard; every stream fades out and closes, then the
        // instruments are reset as after Stop (without the rewind: the transport is paused), the effects too if tails
        // rang.
        let ringing = matches!(self.role, Role::Ringing(..));
        let live = matches!(self.role, Role::Live);
        if let Some((p, mut at)) = self.take_playback() {
            at.paused = true;
            self.held = Some((p.project, p.mode, p.generation, at));
            self.pend |= RESET_INST;
        }
        self.role = Role::Idle;
        if ringing {
            self.pend |= RESET_INST | RESET_FX;
        }
        if live {
            self.pend |= RESET_INST;
        }
        for s in [&self.main, &self.pre].into_iter().flatten() {
            drop(s.swap(None, false, 0, false));
        }
        self.preview_until = None;
        self.closing = Some(Instant::now());
    }

    fn open(&mut self) {
        self.closed = false;
        self.closing = None;
        self.lost = None;
        self.listen_retry = true;
        self.open_asio = Some((Instant::now(), 0));
        // The held playback goes on at its place, unless a Stop or another Play came since; playing if the transport
        // was resumed meanwhile, else paused (`resume` follows).
        if let Some((project, mode, generation, mut at)) =
            self.held.take().filter(|h| h.2 == self.shared.generation.load(Ordering::Acquire))
        {
            at.paused = self.shared.state.load(Ordering::Acquire) != PLAYING;
            if let Err(e) = self.start(project, mode, generation, at, false) {
                self.report(e);
                self.shared.state.store(STOPPED, Ordering::Release);
                self.shared.rewind(0.0);
            }
        }
        if self.pend != 0 {
            self.hand(None, false, 0, false);
        }
    }

    /// Renders and writes the files of `job` here, with the hosted plugins: every engine that could process them goes
    /// at once, and they start from silence (the streams stay, silent).
    fn export(&mut self, project: &Project, mode: PlayMode, rate: u32, job: &crate::export::Job) {
        for s in [&self.main, &self.pre].into_iter().flatten() {
            drop(s.quiet());
        }
        self.role = Role::Idle;
        self.parked = None;
        self.held = None;
        self.preview_until = None;
        reset_instruments(&self.inst);
        self.pend = 0;
        self.shared.rewind(0.0);
        let result = export::export(project, mode, rate, job, &mut self.library, &self.inst, &self.shared);
        reset_instruments(&self.inst);
        self.dirty = false;
        if let Ok(mut slot) = self.shared.export_result.lock() {
            *slot = Some(result);
        }
        self.shared.exporting.store(false, Ordering::Release);
        self.listen_retry = true;
    }

    /// What every loop does after its command: timed fades, tails, resets, the device's state, the live engine.
    fn after(&mut self) {
        if self.preview_until.is_some_and(|t| Instant::now() >= t) {
            self.preview_until = None;
            if let Some(s) = &self.pre {
                drop(s.swap(None, false, 0, false));
            }
        }
        // Auto close: the streams have faded out; they go, with the device, and the instruments are silenced.
        if self.closing.is_some_and(|t| t.elapsed() >= CLOSE_AFTER) {
            self.closing = None;
            self.main = None;
            self.pre = None;
            self.device.close();
            reset_some(&self.inst, std::mem::take(&mut self.pend));
        }
        // The block the callback was playing as Stop came may have published its position after the UI's rewind.
        if self.rewind_at.is_some_and(|t| Instant::now() >= t) {
            self.rewind_at = None;
            if !matches!(self.role, Role::Song(_)) && self.shared.state.load(Ordering::Acquire) == STOPPED {
                self.shared.rewind(0.0);
            }
        }
        if let Role::Song(playback) = &self.role
            && playback.mode == PlayMode::Song
            && self.playing()
        {
            let tick = f64::from_bits(self.shared.tick.load(Ordering::Relaxed));
            self.prefetch.schedule(&playback.project, tick, self.library.factory_dir.as_ref());
        }
        self.ring();
        let xruns = self.device.take_xruns();
        self.shared.underruns.fetch_add(xruns, Ordering::Relaxed);
        self.shared.device_late.fetch_add(xruns, Ordering::Relaxed);
        if xruns > 0 && sound_lately(&self.shared) {
            self.shared.heard.fetch_add(xruns, Ordering::Relaxed);
        }
        self.lose();
        if !self.closed {
            self.find();
        }
        // An ASIO driver that did not open, and what plays instead.
        if let Some(note) = self.device.take_note() {
            self.report(note);
        }
        // The device frees the streams it let go of. It stays open while the app runs (spec: audio/devices.md §2.3,
        // silent when nothing plays), unless Auto close lets go of it: then also one that would stay open.
        self.device.collect();
        if self.closed && self.main.is_none() && self.pre.is_none() {
            self.device.close();
        }
        // The system's input device, with the output, while a track has an input chosen.
        if let Some(e) = self.device.sync_inputs() {
            self.report(e);
        }
        if let Some((_, tries)) =
            self.open_asio.filter(|&(at, _)| !self.closed && self.lost.is_none() && Instant::now() >= at)
        {
            self.open_asio = None;
            if crate::audio_cfg::AudioCfg::current().asio_driver().is_some() {
                self.device.wait = tries < ASIO_TRIES;
                let opened = self.device.open().map(|o| o.info.clone());
                self.device.wait = false;
                match opened {
                    Ok(info) => publish(&self.shared, &info),
                    Err(_) if tries < ASIO_TRIES => self.open_asio = Some((Instant::now() + ASIO_AGAIN, tries + 1)),
                    Err(e) => self.report(e),
                }
            }
        }
        // While an editor is open and nothing holds the stream, the live engine processes the instruments (a paused
        // playback, or tails ringing after Stop, process them themselves).
        let still = matches!(self.role, Role::Idle);
        if self.listen && self.listen_retry && !self.closed && self.closing.is_none() && self.lost.is_none() && still {
            self.listen_retry = false;
            let p = self.live_project.clone();
            if p.is_some() && !self.go_live(p.as_ref()) {
                eprintln!("lemonstudio: no live engine for the open plugin editor");
            }
        }
        // A pattern loops inside the engine; a song played out (it never does while it loops) stops.
        let over = match (&self.role, &self.main) {
            (Role::Song(p), Some(s)) => s.played_out().then_some(p.generation),
            _ => None,
        };
        if let Some(generation) = over {
            self.hand(None, false, 0, false);
            self.library.cool();
            self.role = Role::Idle;
            if generation == self.shared.generation.load(Ordering::Acquire) {
                self.shared.state.store(STOPPED, Ordering::Release);
                self.shared.rewind(0.0);
            }
            self.listen_retry = true;
            self.prepare_playback();
        }
    }

    /// Tails ringing after Stop: the sampler voices the playback held go once its channels have faded out (they never
    /// sound again); the hosted plugins are reset when the tails are over, as the engine goes.
    fn ring(&mut self) {
        let Role::Ringing(_, r) = &mut self.role else { return };
        let Some(s) = &self.main else { return };
        // A key held down (a typed note, an editor's) keeps them going: they are not over until it is let go of.
        if s.with(|e| e.live_notes_held()).unwrap_or(false) {
            (r.since, r.quiet) = (Instant::now(), None);
        }
        let since = r.since;
        let rung = r.over(f32::from_bits(s.ctl.level.swap(0, Ordering::Relaxed)), Instant::now());
        if rung {
            self.role = Role::Idle;
            self.hand(None, false, RESET_INST | RESET_FX, false);
            self.library.cool();
            self.dirty = false;
            // An open editor's instruments go on with the live engine.
            self.listen_retry = true;
            if self.shared.state.load(Ordering::Acquire) == STOPPED {
                self.shared.rewind(0.0);
            }
            self.prepare_playback();
            return;
        }
        if !r.forgot
            && since.elapsed() >= CLOSE_AFTER
            && s.with(|e| e.held().then(|| e.forget_voices()).is_some()).unwrap_or(false)
        {
            r.forgot = true;
            if self.shared.state.load(Ordering::Acquire) == STOPPED {
                self.shared.rewind(0.0);
            }
        }
    }

    /// A device that failed (it went away, a driver asked to be reset): the playback is held where it was heard and
    /// the streams go; it goes on when the device opens again (spec: audio/devices.md).
    fn lose(&mut self) {
        if self.lost.is_some() {
            return;
        }
        let Some((name, why)) = self.device.failure() else { return };
        if let Some((p, at)) = self.take_playback() {
            self.held = Some((p.project, p.mode, p.generation, at));
        }
        self.role = Role::Idle;
        self.main = None;
        self.pre = None;
        self.preview_until = None;
        self.closing = None;
        self.device.close();
        // As after Reopen: the new engines do not know the notes the old ones held at the instruments.
        reset_instruments(&self.inst);
        (self.pend, self.dirty) = (0, false);
        let now = Instant::now();
        self.lost = Some(Lost { since: now, next: now, tries: 0, name, why, told: false });
    }

    /// Tries to open a device that failed again (or the system's default one), and the held playback goes on there.
    fn find(&mut self) {
        let Some(l) = self.lost.as_mut() else { return };
        let now = Instant::now();
        let mut over = self.held.is_none() && !self.listen;
        // Not back soon: the transport shows it paused, so the playback does not jump back in much later.
        if now.duration_since(l.since) >= LOST_PAUSES
            && self.shared.state.compare_exchange(PLAYING, PAUSED, Ordering::AcqRel, Ordering::Acquire).is_ok()
            && let Ok(mut v) = self.shared.sounding.lock()
        {
            v.clear();
        }
        if !over && now >= l.next {
            // The device chosen (an ASIO driver, a Windows device another program took) is tried again before the
            // system's default device (or shared mode) plays instead.
            self.device.wait = l.tries < ASIO_TRIES;
            let opened = self.device.open().map(|o| (o.info.name.clone(), o.info.instead.is_some()));
            self.device.wait = false;
            let l = self.lost.as_mut().expect("lost");
            match opened {
                Ok((name, instead)) => {
                    // Another device (the system's default, `audio_cfg::output`): say so (in place of an ASIO driver,
                    // its note says it).
                    let (old, why) = (l.name.clone(), l.why.clone());
                    if name != old && !instead {
                        self.report(format!("{old} stopped ({why}); playing on {name}"));
                    }
                    if let Some((project, mode, generation, mut at)) =
                        self.held.take().filter(|h| h.2 == self.shared.generation.load(Ordering::Acquire))
                    {
                        at.paused = self.shared.state.load(Ordering::Acquire) != PLAYING;
                        if let Err(e) = self.start(project, mode, generation, at, false) {
                            self.report(e);
                            self.shared.state.store(STOPPED, Ordering::Release);
                            self.shared.rewind(0.0);
                        }
                    }
                    self.listen_retry = true;
                    over = true;
                }
                Err(e) => {
                    // Told once the device chosen gives way to another (`OutputDevice::wait`) and that fails too; at
                    // once when there is none to give way to.
                    let cfg = crate::audio_cfg::AudioCfg::current();
                    let waits = cfg.asio_driver().is_some() || cfg.exclusive() || cfg.device.is_some();
                    if !(l.told || waits && l.tries < ASIO_TRIES) {
                        l.told = true;
                        let msg = format!("{} stopped ({}), and no output device opens: {e}", l.name, l.why);
                        l.tries += 1;
                        l.next = now + RETRY[l.tries.min(RETRY.len() - 1)];
                        self.report(msg);
                    } else {
                        l.tries += 1;
                        l.next = now + RETRY[l.tries.min(RETRY.len() - 1)];
                    }
                }
            }
        }
        if over {
            self.lost = None;
        }
    }

    /// OS_DEBUG: how far playback renders ahead of the device.
    fn log(&self) {
        let shared = &self.shared;
        if let Some(a) = shared.ahead.take() {
            let rate = f64::from(shared.sample_rate.load(Ordering::Relaxed).max(1));
            let latency = shared
                .opened
                .lock()
                .ok()
                .and_then(|o| o.as_ref().and_then(|i| i.latency))
                .map_or(String::new(), |l| format!("; the device adds {l}"));
            eprintln!(
                "[transport] ahead of the device: {}..{} frames, {:.0} on average ({:.1} ms), {} blocks of {} (at most {:.1} ms apart){latency}; {} dropouts",
                a.min,
                a.max,
                a.mean,
                a.mean * 1000.0 / rate,
                a.blocks,
                shared.block.load(Ordering::Relaxed),
                a.gap as f64 / 1000.0,
                shared.underruns.load(Ordering::Relaxed)
            );
        }
    }
}

/// The device opened: the UI shows it (`Transport::opened`, `sample_rate`).
fn publish(shared: &Shared, info: &DeviceInfo) {
    shared.sample_rate.store(info.rate, Ordering::Relaxed);
    if let Ok(mut o) = shared.opened.lock() {
        *o = Some(info.clone());
    }
}

/// A device that failed while in use (`audio_thread`): when, the next try at opening it again (or the system's default
/// device, `audio_cfg::output`) and how many failed, its name and what it said, and whether no device opening was told.
struct Lost {
    since: Instant,
    next: Instant,
    tries: usize,
    name: String,
    why: String,
    told: bool,
}

/// Waits between tries at opening a device that failed: at once, three times half a second apart (an ASIO driver
/// then gives way to the system's default device, `ASIO_TRIES`), then longer, then every 5 s (spec: audio/devices.md,
/// "Driver reset, lost device, fallback").
const RETRY: [Duration; 7] = [
    Duration::ZERO,
    Duration::from_millis(500),
    Duration::from_millis(500),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
];
/// An ASIO driver that does not open is tried again this many times, `ASIO_AGAIN` apart, before the system's default
/// device plays instead (as is a device chosen that failed while in use, at `RETRY`'s times).
const ASIO_TRIES: usize = 3;
const ASIO_AGAIN: Duration = Duration::from_millis(500);
/// A playback held this long for a device that failed shows as paused.
const LOST_PAUSES: Duration = Duration::from_secs(2);

/// Where a new stream starts: the tick to seek to before anything is rendered, whether it starts paused, and whether
/// the notes under way there sound ("Play truncated notes on transport", `Starts`).
#[derive(Clone, Copy, Default)]
struct At {
    tick: f64,
    paused: bool,
    truncated: bool,
    /// Bars of a recording count-in (`Starts::count_in`).
    count_in: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Playback (pattern or song): reports position, peaks and sounding notes; patterns loop.
    Song,
    /// A one-shot note preview that leaves the song position and play state alone.
    Preview,
    /// Live notes only (no schedule); never finishes.
    Live,
}

/// Controls shared with a stream's feeder and callback.
#[derive(Default)]
struct Ctl {
    /// Paused in the engine (`Engine::pause`, a Marker pause): the stream runs on, ringing out the effects.
    held: AtomicBool,
    /// Publish position, meters and sounding notes (while the playback is the stream's engine and not stopped).
    report: AtomicBool,
    /// The largest output peak since the audio thread last took it (f32 bits): how a stopped playback's tails ring.
    level: AtomicU32,
    /// The engine handed in last (`Slot::epoch`): the callback fades out what it plays and goes on with it.
    want: AtomicU64,
    /// The latest requested slot epoch, including one not yet rendered by the feeder.
    requested: AtomicU64,
    /// An engine handed in that carries on from the one before (`Stream::follow`): the callback plays that one's
    /// queue to its end, unfaded, and this one's from the next frame.
    follow: AtomicU64,
    /// The engine the callback played to its end, + 1 (0: none): everything it rendered has been heard.
    done: AtomicU64,
}

/// A stopped playback ringing out its effects' tails: its channels held as at Pause, its mixer running on.
struct Ringing {
    since: Instant,
    /// Since when its output has been quiet.
    quiet: Option<Instant>,
    /// Silence must exceed the longest possible gap between built-in echoes.
    quiet_for: Duration,
    /// The sampler voices it held have gone (`Engine::forget_voices`).
    forgot: bool,
}

impl Ringing {
    fn new(since: Instant) -> Ringing {
        Ringing { since, quiet: None, quiet_for: RING_QUIET, forgot: false }
    }

    /// Its output's peak since the last call, at `now`: true once the tails are over (quiet for `quiet_for`, or
    /// rung for `RING_MAX`).
    fn over(&mut self, level: f32, now: Instant) -> bool {
        if level >= RING_QUIET_LEVEL {
            self.quiet = None;
        } else {
            self.quiet.get_or_insert(now);
        }
        self.quiet.is_some_and(|q| now - q >= self.quiet_for) || now - self.since >= RING_MAX
    }
}

/// Takes a stream off the device when it goes: the device's callback stops playing it at its next block.
struct Detach(Arc<AtomicBool>);

impl Drop for Detach {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// The engine a stream's feeder renders, and what the audio thread hands it with the next one.
struct Slot {
    engine: Option<Engine>,
    /// Counts the engines handed in (`Stream::swap`, `Ctl::want`).
    epoch: u64,
    /// The engine handed in last comes in from silence (a playback started in the middle, or resumed after the live
    /// engine played).
    fade_in: bool,
    /// Resets of the hosted plugins (`RESET_INST`, `RESET_FX`) the feeder makes before that engine's first tick.
    reset: u8,
}

/// A stream on the output device, open as long as the device is: its feeder thread renders whichever engine is in the
/// slot into the queue its callback plays from (spec: audio/implementing.md "Playing live"). Play, Stop, Pause, live
/// notes and editors hand it another engine or change the one it renders; none of them opens a stream, a thread or the
/// device (each new thread asked for real-time priority, which rtkit refuses after some 25 in 20 s), and the hosted
/// plugins are only ever processed by this one feeder.
struct Stream {
    _detach: Detach,
    /// Renders ahead of the stream; stopped after the stream leaves the device (fields drop in order).
    feed: FeedThread,
    /// Reprepares hosted plugins outside the feeder and without holding its engine lock.
    preparation: preparation::Worker,
    slot: Arc<Mutex<Slot>>,
    ctl: Arc<Ctl>,
    rate: u32,
    pairs: usize,
    /// Settings this stream actually opened with. Other streams may open independently.
    settings: crate::audio_cfg::AudioCfg,
}

impl Stream {
    /// Starts a stream on the output device (opened with the audio settings if it is closed), playing nothing yet.
    /// All streams converge into the unified Master Bus tap on `Mix::block`; `preview` omits main-transport stats.
    fn open(
        device: &mut OutputDevice,
        shared: &Arc<Shared>,
        inst: &Instruments,
        preview: bool,
    ) -> Result<Stream, String> {
        let settings = crate::audio_cfg::AudioCfg::current();
        let info = device.open()?.info.clone();
        let rate = info.rate;
        let queue = Arc::new(Queue::new(2 * info.pairs()));
        // Nothing to play until an engine is handed in: the device's first blocks are silence, not dropouts.
        queue.ended.store(true, Ordering::Relaxed);
        let ctl = Arc::new(Ctl::default());
        let slot = Arc::new(Mutex::new(Slot { engine: None, epoch: 0, fade_in: false, reset: 0 }));
        let preparation = preparation::Worker::new()?;
        let mut feeder = Feeder::new(slot.clone(), queue.clone(), shared.clone(), ctl.clone(), rate, inst.clone());
        feeder.meters = !preview;
        let feed = FeedThread::spawn(feeder);
        let mut r = Renderer::new(queue, ctl.clone(), shared.clone(), rate);
        r.stats = !preview;
        r.preview = preview;
        r.tap = false;
        r.wake = feed.thread();
        r.gain = 0.0;
        let detach = Detach(r.detach.clone());
        device.add(Box::new(r))?;
        publish(shared, &info);
        Ok(Stream { _detach: detach, feed, preparation, slot, ctl, rate, pairs: info.pairs(), settings })
    }

    /// Hands the feeder `engine` (`None`: nothing, the stream goes silent) and returns the one it rendered. The callback
    /// fades out what that one left queued, then plays the new one (from silence with `fade_in`); the feeder resets the
    /// hosted plugins `reset` names before its first tick. `report`: it is the playback, which publishes its position.
    fn swap(&self, engine: Option<Engine>, fade_in: bool, reset: u8, report: bool) -> Option<Engine> {
        let preparation = engine.as_ref().map(Engine::plugin_preparation);
        let old = self.slot.lock().ok().map(|mut s| {
            s.epoch += 1;
            self.ctl.requested.store(s.epoch, Ordering::Release);
            (s.fade_in, s.reset) = (fade_in, s.reset | reset);
            self.ctl.report.store(report, Ordering::Relaxed);
            std::mem::replace(&mut s.engine, engine)
        });
        if old.is_some() {
            self.preparation.set(preparation);
        }
        self.feed.wake();
        old.flatten()
    }

    /// `swap` to `engine`, which carries on with the hosted plugins where the one before left them (a Play while a
    /// Stop's tails ring, `Engine::carry_on`): the callback plays what that one queued to its end, unfaded, and this
    /// one's first frame right after it. The plugins' output goes on unbroken; a fade and the gap after it would cut a
    /// ringing tail and bring it back at once, a click.
    fn follow(&self, engine: Engine, reset: u8, report: bool) -> Option<Engine> {
        let preparation = engine.plugin_preparation();
        let old = self.slot.lock().ok().map(|mut s| {
            s.epoch += 1;
            self.ctl.requested.store(s.epoch, Ordering::Release);
            (s.fade_in, s.reset) = (false, s.reset | reset);
            self.ctl.report.store(report, Ordering::Relaxed);
            self.ctl.follow.store(s.epoch, Ordering::Release);
            s.engine.replace(engine)
        });
        if old.is_some() {
            self.preparation.set(Some(preparation));
        }
        self.feed.wake();
        old.flatten()
    }

    /// `swap` to nothing, at once: once it returns, the feeder processes no hosted plugin and resets none (an export).
    fn quiet(&self) -> Option<Engine> {
        let old = self.slot.lock().ok().map(|mut s| {
            s.epoch += 1;
            self.ctl.requested.store(s.epoch, Ordering::Release);
            s.reset = 0;
            self.ctl.report.store(false, Ordering::Relaxed);
            s.engine.take()
        });
        if old.is_some() {
            self.preparation.set(None);
        }
        self.feed.wake();
        old.flatten()
    }

    /// `f` on the engine the feeder renders (none: `None`); the feeder renders again at once.
    fn with<R>(&self, f: impl FnOnce(&mut Engine) -> R) -> Option<R> {
        let r = self.slot.lock().ok().and_then(|mut s| s.engine.as_mut().map(f));
        self.feed.wake();
        r
    }

    /// The engine handed in last has played out, and the callback has played everything it rendered.
    fn played_out(&self) -> bool {
        // Polling completion must not wait for the feeder's rendering lock.
        let epoch = self.ctl.requested.load(Ordering::Acquire);
        self.ctl.done.load(Ordering::Acquire) == epoch + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::feeder::margin;

    #[test]
    fn repeating_the_same_instrument_list_does_not_rebuild_the_graph() {
        struct Silent;
        impl engine::Instrument for Silent {
            fn note_on(&mut self, _: u32, _: u8, _: f32) {}
            fn note_off(&mut self, _: u32, _: u8) {}
            fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
        }
        let mut transport = Transport::new(None);
        let (tx, rx) = mpsc::channel();
        drop(std::mem::replace(&mut transport.tx, tx));
        let first: SharedInstrument = Arc::new(Mutex::new(Silent));
        let second: SharedInstrument = Arc::new(Mutex::new(Silent));
        transport.set_instruments(vec![(0, first.clone())]);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Instruments)));
        for _ in 0..100 {
            transport.set_instruments(vec![(0, first.clone())]);
        }
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        transport.set_instruments(vec![(1, first.clone())]);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Instruments)));
        transport.set_instruments(vec![(1, second)]);
        assert!(matches!(rx.try_recv(), Ok(Cmd::Instruments)));
        transport.set_instruments(Vec::new());
        assert!(matches!(rx.try_recv(), Ok(Cmd::Instruments)));
    }

    #[cfg(feature = "stock-hazeum")]
    #[test]
    fn opening_a_live_target_during_hazeum_sustain_keeps_the_playing_graph() {
        let _sim = Sim::new();
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::test_project();
        let row = crate::projects::add_plugin_channel(&mut project, crate::plugins::HAZEUM);
        let channel = project.channels[row].index;
        project.patterns[0].length = Some(96 * 32);
        project.patterns[0].notes =
            vec![model::Note { length: 96 * 32, key: 60, velocity: 100, ..model::Note::step(channel, 0) }];
        let mut plugins = crate::plugins::Plugins::builtins();
        let index = plugins.index_of(crate::plugins::HAZEUM).unwrap();
        plugins.create(row, index).unwrap();
        // A session-only build omits the editor feature. Model the presence of
        // the inline editor here without creating a window.
        plugins.hosted.get_mut(&row).unwrap().inline.get_or_insert_with(|| {
            Arc::new(crate::plugins::inline_editor::EditorFactory(Arc::new(|| {
                panic!("the headless test must not open an editor")
            })))
        });
        let mut session = crate::session::Session::new(project, Transport::new(None), settings);
        session.plugins = plugins;
        session.plugins.editors_open.insert(row);
        crate::params::params_in(&mut session);
        session.transport.set_instruments(session.plugins.instruments());
        let play = crate::edit::rack::play_project_in(&session);
        session.transport.play(&play, PlayMode::Pattern(1), 0.0);
        wait_for(|| session.transport.peaks().0 > 0.01);
        assert!(session.transport.peaks().0 > 0.01, "Hazeum is sounding");
        let drops_before = session.transport.drops().plugin;
        session.transport.start_signal_check();
        for _ in 0..200 {
            // Opening a channel editor asks for live notes, and host sync can repeat on every tick.
            session.sync_live();
            session.transport.set_instruments(session.plugins.instruments());
            session.transport.listen(true);
            crate::params::params_in(&mut session);
            let hosted = session.plugins.hosted.get_mut(&row).unwrap();
            crate::plugins::Plugins::tick_row(hosted, row, true, |_| None, |_| {});
            std::thread::sleep(Duration::from_millis(2));
        }
        commands_applied(&session.transport);
        let (blocks, silent) = session.transport.finish_signal_check();
        assert_eq!(session.transport.updates_for_tests(), 0, "the running graph was not resubmitted");
        assert!(blocks >= 8, "observed {blocks} sustained blocks");
        assert_eq!(silent, 0, "the note remains audible");
        assert_eq!(session.transport.drops().plugin, drops_before, "no plugin tick was skipped");
        session.transport.stop();
    }

    #[test]
    fn unchanged_track_order_borrows_the_project_and_rejects_ambiguous_ids() {
        let mut project = Project { mixer: (0..3).map(model::MixerTrack::new).collect(), ..Project::default() };
        for (i, track) in project.mixer.iter_mut().enumerate() {
            track.id = model::Id(i as u32 + 1);
        }
        let previous = project.clone();
        let (ordered, indices) = audio_track_order(&project, &previous).unwrap();
        assert!(matches!(ordered, Cow::Borrowed(p) if std::ptr::eq(p, &project)));
        assert_eq!(indices, [0, 1, 2]);

        project.mixer[2].id = project.mixer[1].id;
        assert!(audio_track_order(&project, &previous).is_none());
        assert!(audio_track_order(&project, &project).is_none());
        project.mixer[2].id = model::Id::NONE;
        assert!(audio_track_order(&project, &previous).is_none());
    }

    #[test]
    fn shutdown_discards_queued_commands() {
        let (tx, rx) = mpsc::channel();
        let (barrier, acknowledged) = mpsc::channel();
        tx.send(Cmd::Barrier(barrier)).unwrap();
        let shared = Arc::new(Shared::default());
        shared.shutdown.store(true, Ordering::Release);
        audio_thread(rx, shared, Arc::default(), Arc::default(), host_library(None));
        assert!(matches!(acknowledged.try_recv(), Err(mpsc::TryRecvError::Disconnected)));
    }

    #[test]
    fn moving_tracks_during_playback_keeps_the_audio_graph() {
        struct Constant;
        impl engine::Instrument for Constant {
            fn note_on(&mut self, _: u32, _: u8, _: f32) {}
            fn note_off(&mut self, _: u32, _: u8) {}
            fn process(&mut self, _: u32, l: &mut [f32], r: &mut [f32]) {
                l.fill(0.2);
                r.fill(0.2);
            }
            fn active(&self) -> bool {
                true
            }
        }
        let (_, mut original) = looping_engine();
        original.mixer = (0..3).map(model::MixerTrack::new).collect();
        for (i, m) in original.mixer.iter_mut().enumerate() {
            m.id = model::Id(i as u32 + 1);
        }
        for c in &mut original.channels {
            c.mixer_track = 0;
        }
        original.channels[0].mixer_track = 1;
        original.mixer[1].routes = vec![0, 2];
        original.mixer[1].send_levels = vec![(0, 0.8), (2, 0.4)];
        original.mixer[2].routes = vec![0];
        let mut moved = original.clone();
        moved.mixer.swap(1, 2);
        let swap = |t| match t {
            1 => 2,
            2 => 1,
            _ => t,
        };
        for (i, m) in moved.mixer.iter_mut().enumerate() {
            m.index = i as u16;
            for r in &mut m.routes {
                *r = swap(*r);
            }
            for (r, _) in &mut m.send_levels {
                *r = swap(*r);
            }
        }
        for c in &mut moved.channels {
            c.mixer_track = swap(c.mixer_track);
        }
        moved.remap_link_mixers(|t| Some(swap(t)));
        moved.follow_mixer_places(&|t| Some(swap(t)), &|t, k| Some((swap(t), k)));
        let (normalized, order) = audio_track_order(&moved, &original).unwrap();
        assert_eq!(order, vec![0, 2, 1]);
        assert_eq!(normalized.as_ref(), &original);

        // Render across the move with the same running engine and compare against uninterrupted playback.
        original.channels[0].kind = model::ChannelKind::Plugin;
        let mut lib = SampleLibrary::default();
        let mut playing = Engine::new(&original, &mut lib, 48000, PlayMode::Pattern(1));
        let mut reference = Engine::new(&original, &mut lib, 48000, PlayMode::Pattern(1));
        playing.set_instrument(0, Arc::new(Mutex::new(Constant)));
        reference.set_instrument(0, Arc::new(Mutex::new(Constant)));
        let (mut actual, mut expected) = (Vec::new(), Vec::new());
        playing.render_ticks(24, &mut actual);
        reference.render_ticks(24, &mut expected);
        assert_eq!(actual, expected);
        let (restored, _) = audio_track_order(&moved, &normalized).unwrap();
        assert_eq!(restored.as_ref(), normalized.as_ref());
        actual.clear();
        expected.clear();
        playing.render_ticks(48, &mut actual);
        reference.render_ticks(48, &mut expected);
        assert!(actual.iter().any(|v| v.abs() > 0.01));
        assert_eq!(actual, expected, "no discontinuity across the move");

        moved.channels[0].kind = original.channels[0].kind;
        let transport = Transport::new(None);
        transport.play(&original, PlayMode::Pattern(1), 0.0);
        transport.update(&original);
        let rev = transport.sent.lock().unwrap().rev;
        transport.update(&moved);
        assert_eq!(transport.sent.lock().unwrap().rev, rev, "no engine rebuild");
        transport.update(&original);
        assert_eq!(transport.sent.lock().unwrap().rev, rev, "moving back also keeps the graph");
        transport.stop();
    }

    fn looping_engine() -> (Engine, Project) {
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: (0..8).map(|i| model::Note { length: 24, key: 60, ..model::Note::step(ch, i * 48) }).collect(),
            ..Default::default()
        }];
        project.tempo = Some(130.0);
        let mut library = SampleLibrary::default();
        let mut e = Engine::new(&project, &mut library, 48000, PlayMode::Pattern(1));
        e.set_looping(true);
        (e, project)
    }

    /// A stream's callback with its queue filled in the callback (no feeder thread).
    fn renderer(e: Engine) -> (Renderer, Arc<Ctl>, Arc<Shared>) {
        renderer_with(Some(e), Instruments::default())
    }

    fn renderer_with(e: Option<Engine>, hosts: Instruments) -> (Renderer, Arc<Ctl>, Arc<Shared>) {
        let ctl = Arc::new(Ctl { report: AtomicBool::new(true), ..Ctl::default() });
        let shared = Arc::new(Shared::default());
        let queue = Arc::new(Queue::new(2));
        let slot = Arc::new(Mutex::new(Slot { engine: e, epoch: 0, fade_in: false, reset: 0 }));
        let mut r = Renderer::new(queue.clone(), ctl.clone(), shared.clone(), 48000);
        r.inline = Some(Feeder::new(slot, queue, shared.clone(), ctl.clone(), 48000, hosts));
        (r, ctl, shared)
    }

    /// `Stream::swap` on a test renderer's slot.
    fn hand(r: &Renderer, e: Option<Engine>, fade_in: bool, reset: u8) {
        let slot = r.inline.as_ref().unwrap().slot.clone();
        let mut s = slot.lock().unwrap();
        s.epoch += 1;
        (s.fade_in, s.reset, s.engine) = (fade_in, s.reset | reset, e);
        r.ctl.want.store(s.epoch, Ordering::Release);
    }

    /// `Stream::follow` on a test renderer's slot.
    fn hand_on(r: &Renderer, e: Engine) {
        let slot = r.inline.as_ref().unwrap().slot.clone();
        let mut s = slot.lock().unwrap();
        s.epoch += 1;
        (s.fade_in, s.engine) = (false, Some(e));
        r.ctl.follow.store(s.epoch, Ordering::Release);
        r.ctl.want.store(s.epoch, Ordering::Release);
    }

    /// The engine in a test renderer's slot.
    fn with_engine<R>(r: &Renderer, f: impl FnOnce(&mut Engine) -> R) -> R {
        f(r.inline.as_ref().unwrap().slot.lock().unwrap().engine.as_mut().unwrap())
    }

    /// Device tests: waits up to 3 s for `ready`, as a device opening for the first time may take a while. Wait on
    /// something only a running device does (the position, peaks, the tap): a stream's first block is rendered before
    /// its device opens, so voices and sounding notes show up early.
    fn wait_for(mut ready: impl FnMut() -> bool) {
        let start = Instant::now();
        while !ready() && start.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Wait for commands already sent to the audio thread, independent of device scheduling.
    fn commands_applied(t: &Transport) {
        let (tx, rx) = mpsc::channel();
        t.tx.send(Cmd::Barrier(tx)).expect("audio thread is running");
        rx.recv_timeout(Duration::from_secs(10)).expect("audio thread applied commands");
    }

    /// Wait for a condition on the simulated device without assuming its callback follows wall time exactly.
    fn wait_for_device(mut ready: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        ready()
    }

    /// Tests that play on the simulated device (`device::sim`) take turns: there is one for the program.
    static SIM: Mutex<()> = Mutex::new(());

    /// The simulated device while it lives.
    struct Sim {
        _guard: std::sync::MutexGuard<'static, ()>,
    }

    impl Sim {
        fn new() -> Sim {
            let g = SIM.lock().unwrap_or_else(|e| e.into_inner());
            crate::device::sim::set(Some(crate::device::sim::Config { block: 256, rate: 48000 }));
            Sim { _guard: g }
        }
    }

    impl Drop for Sim {
        fn drop(&mut self) {
            crate::device::sim::set(None);
        }
    }

    fn sleep(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    /// Software output timing on the simulated device. Hardware latency requires a loopback measurement.
    #[test]
    #[ignore]
    fn profile_play_after_idle() {
        let _sim = Sim::new();
        let (_, mut project) = looping_engine();
        let path = std::env::temp_dir().join(format!("haze-play-profile-{}.wav", std::process::id()));
        engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48000, &vec![0.4; 96000]).unwrap();
        project.channels[0].sample_path = Some(path.to_string_lossy().into_owned());
        let t = Transport::new(None);
        t.update(&project);
        let mut times = Vec::new();
        for _ in 0..8 {
            sleep(750);
            let start = Instant::now();
            t.play(&project, PlayMode::Pattern(1), 0.0);
            while (t.seconds() <= 0.0 || t.peaks().0 <= 0.0) && start.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(t.seconds() > 0.0 && t.peaks().0 > 0.0, "no output: {:?}", t.take_error());
            times.push(start.elapsed().as_secs_f64() * 1000.0);
            t.stop();
            sleep(100);
        }
        times.sort_by(f64::total_cmp);
        println!("simulated output, 256 frames at 48 kHz, Play-to-signal ms: {times:?}; underruns {}", t.underruns());
        drop(t);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn idle_play_uses_prepared_graph_and_keeps_the_device_open() {
        let _sim = Sim::new();
        let (_, mut project) = looping_engine();
        let t = Transport::new(None);
        t.update(&project);
        wait_for(|| t.shared.prepared_ready.load(Ordering::Acquire) > 0);
        assert!(t.shared.prepared_ready.load(Ordering::Acquire) > 0);
        let opens = t.device_opens();
        project.channels[0].volume = 0.5;
        t.update(&project);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.shared.prepared_hits.load(Ordering::Acquire) > 0);
        assert_eq!(t.shared.prepared_hits.load(Ordering::Acquire), 1);
        assert_eq!(t.device_opens(), opens);
        t.stop();
    }

    #[test]
    fn cold_play_during_project_load_uses_prepared_graph_and_subsequent_play_reuses_it() {
        let _sim = Sim::new();
        let (_, project) = looping_engine();
        let t = Transport::new(None);
        let mut latest = t.latest.lock().unwrap();
        *latest = Some((1, project.clone()));
        t.tx.send(Cmd::Update).unwrap();

        // Keep the audio thread behind the project update until Play has marked
        // the transport active, reproducing an immediate first Play on open.
        t.play(&project, PlayMode::Pattern(1), 0.0);
        drop(latest);

        wait_for(|| t.shared.prepared_hits.load(Ordering::Acquire) > 0);
        assert_eq!(t.shared.prepared_hits.load(Ordering::Acquire), 1);
        wait_for(|| t.shared.feed_ready.load(Ordering::Acquire) > 0);
        wait_for(|| t.has_master_signal());
        assert!(t.has_master_signal(), "cold playback reached the output");

        let feed_ready = t.shared.feed_ready.load(Ordering::Acquire);
        t.stop();
        let prepared = t.shared.prepared_ready.load(Ordering::Acquire);
        wait_for(|| {
            t.shared.prepared_ready.load(Ordering::Acquire) > prepared
                && t.shared.feed_ready.load(Ordering::Acquire) > feed_ready
        });
        let feed_ready = t.shared.feed_ready.load(Ordering::Acquire);
        let block = t.shared.master_block.load(Ordering::Acquire);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.shared.prepared_hits.load(Ordering::Acquire) > 1);
        wait_for(|| t.shared.feed_ready.load(Ordering::Acquire) > feed_ready);
        wait_for(|| t.shared.master_block.load(Ordering::Acquire) > block && t.has_master_signal());
        assert_eq!(t.shared.prepared_hits.load(Ordering::Acquire), 2);
        assert!(t.has_master_signal(), "subsequent playback reached the output");
        t.stop();
    }

    #[test]
    fn new_empty_projects_run_in_both_modes_after_replacement() {
        let _sim = Sim::new();
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let mut session = crate::session::Session::new(project.clone(), Transport::new(None), settings);
        session.sync_live();
        for mode in [PlayMode::Pattern(1), PlayMode::Song] {
            // Exercise the same leave, replace and sync sequence as File > New.
            crate::project_io::leave_in(&mut session);
            session.project = crate::locked::Locked::new(project.clone());
            session.sync_live();
            let p = crate::edit::rack::play_project_in(&session);
            session.transport.play(&p, mode, 0.0);
            wait_for(|| session.transport.seconds() > 0.05);
            assert_eq!(session.transport.state(), State::Playing);
            assert!(session.transport.seconds() > 0.05, "empty {mode:?} must advance");
            assert!(session.transport.take_error().is_none());
            session.transport.stop();
        }
    }

    #[test]
    fn editing_after_a_live_preview_prepares_the_sample_for_playback() {
        let _sim = Sim::new();
        let (_, mut project) = looping_engine();
        let path = std::env::temp_dir().join(format!("haze-preview-edit-{}.wav", std::process::id()));
        engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48000, &vec![0.25; 96000]).unwrap();
        project.channels[0].sample_path = Some(path.to_string_lossy().into_owned());
        let t = Transport::new(None);
        t.update(&project);
        wait_for(|| t.shared.prepared_ready.load(Ordering::Acquire) > 0);
        t.note_on(0, 67, 100);
        wait_for(|| t.engine_voices() > 0);
        assert!(t.engine_voices() > 0, "the sample preview started");
        let prepared = t.shared.prepared_ready.load(Ordering::Acquire);
        project.patterns[0].notes[0].key = 62;
        t.update(&project);
        wait_for(|| t.shared.prepared_ready.load(Ordering::Acquire) > prepared);
        assert!(t.shared.prepared_ready.load(Ordering::Acquire) > prepared);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.shared.prepared_hits.load(Ordering::Acquire) > 0);
        assert_eq!(t.shared.prepared_hits.load(Ordering::Acquire), 1);
        wait_for(|| t.sounding().contains(&(0, 62)));
        assert!(t.sounding().contains(&(0, 62)), "the edited note played");
        drop(t);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn starting_away_from_zero_reuses_the_prepared_graph() {
        let _sim = Sim::new();
        let (_, project) = looping_engine();
        let t = Transport::new(None);
        t.update(&project);
        wait_for(|| t.shared.prepared_ready.load(Ordering::Acquire) > 0);
        let opens = t.device_opens();
        t.play(&project, PlayMode::Pattern(1), 96.0);
        wait_for(|| t.shared.prepared_hits.load(Ordering::Acquire) > 0);
        assert_eq!(t.device_opens(), opens);
        t.stop();
    }

    mod keyboard_preview;

    /// Patterns 2 (3 bars) and 4 (5 bars) of the test project, a note on each beat; a bar is 384 ticks.
    fn switch_project() -> Project {
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        let pattern = |number, bars: u32| model::Pattern {
            number,
            length: Some(bars * 384),
            notes: (0..bars * 4)
                .map(|i| model::Note { length: 24, key: 60, ..model::Note::step(ch, i * 96) })
                .collect(),
            ..Default::default()
        };
        project.patterns = vec![pattern(2, 3), pattern(4, 5)];
        project.tempo = Some(130.0);
        project
    }

    /// Pattern `from`'s engine played from `at` for a few ticks, then pattern `to`'s taking over as a switch does:
    /// the tick the new one plays next.
    fn switched_tick(project: &Project, from: u16, to: u16, at: u64) -> f64 {
        let mut library = SampleLibrary::default();
        let mut old = Engine::new(project, &mut library, 48000, PlayMode::Pattern(from));
        old.set_looping(true);
        old.seek_tick(at);
        for _ in 0..4 {
            old.next_tick();
        }
        let played = old.tick_position();
        let mut e = Engine::new(project, &mut library, 48000, PlayMode::Pattern(to));
        e.set_looping(true);
        e.continue_from(&mut old);
        e.pattern_switched(|tick| bar_start(project, from, tick));
        let (_, tick, ..) = e.next_tick().unwrap();
        assert!(tick >= 0.0 && played >= at as f64, "{played}");
        tick
    }

    /// Switching patterns while playing (spec: audio/transport.md "Switching patterns while playing"): within the new
    /// pattern's length playback goes on where it was; past it, at the same place in the bar, in the first bar.
    #[test]
    fn a_pattern_switch_keeps_the_place_in_the_bar() {
        let project = switch_project();
        // Bar 2 beat 2 of pattern 4 (5 bars) into pattern 2 (3 bars): goes on in bar 2.
        let t = switched_tick(&project, 4, 2, 384 + 96);
        assert!((384.0 + 96.0..384.0 + 96.0 + 8.0).contains(&t), "within the length: {t}");
        // Bar 5 beat 3 of pattern 4 into pattern 2: bar 1 beat 3 (not 5 bars modulo 3 = bar 2).
        let t = switched_tick(&project, 4, 2, 4 * 384 + 192);
        assert!((192.0..192.0 + 8.0).contains(&t), "past the end: {t}");
        // Bar 3 of pattern 2 into pattern 4: still bar 3.
        let t = switched_tick(&project, 2, 4, 2 * 384 + 300);
        assert!((2.0 * 384.0 + 300.0..2.0 * 384.0 + 308.0).contains(&t), "longer pattern: {t}");
    }

    /// The bar a tick is in follows the playing pattern's own time signatures.
    #[test]
    fn a_pattern_switch_counts_bars_on_the_old_patterns_grid() {
        let mut project = switch_project();
        // Pattern 4 in 3/4 from its start: bars of 288 ticks.
        let marker = model::TimeMarker {
            id: model::Id::NONE,
            position: 0,
            kind: model::TimeMarker::SIGNATURE,
            name: String::new(),
            numerator: 3,
            denominator: 4,
            scale: 0,
            root: 0,
            flag: 0,
            scale_index: -1,
        };
        project.patterns[1].markers.push(marker);
        assert_eq!(bar_start(&project, 4, 4 * 288 + 50), 4 * 288);
        assert_eq!(bar_start(&project, 2, 4 * 288 + 50), 3 * 384);
        let t = switched_tick(&project, 4, 2, 5 * 288 + 100);
        assert!((100.0..108.0).contains(&t), "{t}");
    }

    /// `switch_pattern` while a pattern plays: playback goes on (no restart) with the new pattern.
    #[test]
    fn the_transport_switches_patterns_while_playing() {
        let _sim = Sim::new();
        let project = switch_project();
        let t = Transport::new(None);
        t.update(&project);
        assert_eq!(t.pattern(), None, "stopped");
        t.play(&project, PlayMode::Pattern(4), 0.0);
        wait_for(|| t.tick() > 400.0);
        assert_eq!(t.pattern(), Some(4));
        let before = t.tick();
        t.switch_pattern(2);
        assert_eq!(t.pattern(), Some(2));
        sleep(100);
        let after = t.tick();
        assert!(t.playing(), "goes on");
        // Pattern 2 is 3 bars (1152 ticks): within them playback goes on where it was, past them at the same place in
        // the first bar. What played since the switch is then a short way on from there (a slow machine may lag, or
        // catch up in a burst), where a restart would be a whole loop less the place it left.
        let kept = if before < 1152.0 { before } else { before % 384.0 };
        let since = (after - kept).rem_euclid(1152.0);
        assert!(since < 400.0 || !(100.0..=752.0).contains(&kept), "goes on from {kept} (was {before}), now {after}");
        t.stop();
        sleep(50);
        assert_eq!(t.pattern(), None);
    }

    /// Play, Stop, a live note, an editor opened, Pause and Resume with it open, a preview, Stop again: all on one
    /// stream that stays on the device, which opens once (on the simulated device: no sound card needed).
    #[test]
    fn the_transport_keeps_one_stream_on_one_device() {
        let _sim = Sim::new();
        let (_, project) = looping_engine();
        let t = Transport::new(None);
        t.update(&project);
        let opens = t.device_opens();
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.2);
        assert!(t.playing() && t.seconds() > 0.2, "playing: {}", t.seconds());
        assert!(t.sounding().len() <= 8);
        t.stop();
        sleep(100);
        assert!(!t.playing() && t.tick() == 0.0 && t.seconds() == 0.0, "stopped and rewound");
        t.note_on(0, 60, 100);
        sleep(100);
        t.note_off(0, 60);
        t.listen(true);
        sleep(50);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.2);
        assert!(t.playing() && t.seconds() > 0.2, "playing again: {}", t.seconds());
        t.pause();
        // The device first plays out what was queued before the pause; then the position holds (a slow machine can
        // take more than a few blocks to get there).
        let mut held = t.tick();
        wait_for(|| {
            sleep(100);
            std::mem::replace(&mut held, t.tick()) == held
        });
        sleep(200);
        assert!(t.paused() && t.tick() == held, "paused at {held}: {}", t.tick());
        t.resume();
        sleep(300);
        assert!(t.playing() && !t.paused() && t.tick() != held, "resumed from {held}");
        t.preview(project.clone());
        sleep(50);
        t.stop();
        t.listen(false);
        sleep(100);
        assert_eq!(t.take_error(), None);
        assert_eq!(t.device_opens(), opens + 1, "the device opened once and stayed open");
        assert_eq!(t.streams(), 2, "the stream that plays and the previews'");
    }

    /// Stopped with nothing ringing, the device stays open and silent (spec: audio/devices.md §2.3), and the next
    /// Play starts on it at once.
    #[test]
    fn the_device_stays_open_when_nothing_plays() {
        let _sim = Sim::new();
        let (_, project) = looping_engine();
        let t = Transport::new(None);
        let opens = t.device_opens();
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.1);
        t.stop();
        sleep(300);
        assert_eq!((t.streams(), t.engine_voices()), (1, 0), "open, nothing sounding");
        assert_eq!(t.peaks(), (0.0, 0.0));
        let t0 = Instant::now();
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.0);
        // Loose on purpose: shared CI runners (macOS above all) took up to 239 ms here. The device count below is
        // what proves the stream was reused; this only catches a Play that waits on something.
        assert!(t0.elapsed() < Duration::from_millis(1000), "plays at once: {:?}", t0.elapsed());
        t.stop();
        sleep(50);
        assert_eq!(t.device_opens(), opens + 1);
    }

    /// The queue hands out exactly what the engine renders, tick after tick, whatever the device's block size; the
    /// published position is that of the sample being heard.
    #[test]
    fn queued_ticks_play_the_engine_sample_for_sample() {
        let (mut want_engine, _) = looping_engine();
        let mut want = vec![0.0f32; 2 * 48000];
        want_engine.process(&mut want);
        let (e, _) = looping_engine();
        let (mut r, _, shared) = renderer(e);
        let mut got = Vec::new();
        let mut at = 0u64;
        for n in [480usize, 441, 1024, 7, 2048, 333].iter().cycle() {
            if got.len() >= want.len() {
                break;
            }
            let mut block = vec![0.0f32; 2 * n];
            r.render(&mut block);
            got.extend_from_slice(&block);
            at += *n as u64;
            assert_eq!(shared.position.load(Ordering::Relaxed), at, "position of the next sample heard");
        }
        assert_eq!(&got[..want.len()], &want[..], "same samples as the engine");
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
        // The queue keeps the largest block, the margin and less than a tick, not more.
        let queued = r.queue.queued() / 2;
        assert!(queued < 2048 + margin(2048, 48000) + 300, "{queued} frames queued");
    }

    /// One more block, but 3 to 6 ms (spec: audio/devices.md "Render-ahead").
    #[test]
    fn the_margin_is_a_block_from_3_to_6_ms() {
        assert_eq!([64, 128, 256, 512, 2048].map(|b| margin(b, 44100)), [132, 132, 256, 264, 264]);
        assert_eq!([64, 128, 256, 512].map(|b| margin(b, 96000)), [288, 288, 288, 512]);
    }

    /// When the device asks for a block, the queue holds that block and the margin, and less than one tick more
    /// (ticks are whole): never less (no dropout while the feeder keeps up), never a few ticks more (live edits and
    /// notes wait for it).
    #[test]
    fn the_device_finds_a_block_and_the_margin_queued() {
        // 130 BPM at PPQ 96 and 48 kHz: ticks of 230 or 231 frames.
        let tick = 231;
        for n in [64usize, 128, 256, 1024] {
            let (e, _) = looping_engine();
            let (mut r, _, shared) = renderer(e);
            r.tap = true;
            r.stats = true;
            let mut block = vec![0.0f32; 2 * n];
            for _ in 0..(48000 / n) {
                r.render(&mut block);
            }
            let a = shared.ahead.take().expect("blocks recorded");
            let least = n as u64 + margin(n as u64, 48000);
            assert!(
                a.min >= least && a.max < least + tick,
                "blocks of {n}: {}..{} frames, want {least}..{}",
                a.min,
                a.max,
                least + tick
            );
            assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
        }
    }

    #[test]
    fn locked_ui_meters_do_not_block_the_feeder() {
        let (engine, _) = looping_engine();
        let (mut renderer, _, shared) = renderer(engine);
        let mut feeder = renderer.inline.take().unwrap();
        let tracks = shared.tracks.lock().unwrap();
        let sounding = shared.sounding.lock().unwrap();
        let peaks = shared.playlist_peaks.lock().unwrap();
        let (done, received) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            feeder.fill(256);
            done.send(()).unwrap();
        });
        let result = received.recv_timeout(Duration::from_secs(2));
        drop((tracks, sounding, peaks));
        worker.join().unwrap();
        assert!(result.is_ok(), "UI telemetry blocked the audio feeder");
    }

    /// Playback publishes the tempo it plays at, so the toolbar follows a tempo automation clip (spec: audio/timing.md
    /// "Tempo that changes").
    #[test]
    fn playback_publishes_the_automated_tempo() {
        use model::{AutoPoint, Automation, Channel, ChannelKind, Clip, ClipSource, target};
        let mut project = crate::projects::test_project();
        project.tempo = Some(130.0);
        let index = project.channels.iter().map(|c| c.index + 1).max().unwrap_or(0);
        project.channels.push(Channel {
            index,
            kind: ChannelKind::Automation,
            pan: -1.0,
            volume: 1.0,
            ..project.channels[0].clone()
        });
        // 0.25: (10000 + Round(0.25 * 512000)) / 1000 = 138 BPM.
        project.automations.push(Automation {
            channel: index,
            targets: vec![target::TEMPO],
            points: vec![AutoPoint::new(0.0, 0.25), AutoPoint::new(16.0, 0.25)],
            header: vec![0; 21],
            tail: vec![],
            lfo: Default::default(),
        });
        project.arrangements = vec![model::Arrangement {
            clips: vec![Clip::new(0, 384 * 4, 0, ClipSource::Channel(index))],
            ..Default::default()
        }];
        let e = Engine::new(&project, &mut SampleLibrary::default(), 48000, PlayMode::Song);
        let (mut r, _, shared) = renderer(e);
        r.render(&mut vec![0.0f32; 2 * 4800]);
        assert_eq!(f64::from_bits(shared.tempo.load(Ordering::Relaxed)), 138.0);
        shared.rewind(0.0);
        assert_eq!(shared.tempo.load(Ordering::Relaxed), 0, "none once rewound");
    }

    /// Streams that publish no position (live notes, previews) still free the tick records they have played: a live
    /// stream used to stop taking ticks after `QUEUE_TICKS` of them (about 18 s), every block after that a dropout.
    #[test]
    fn streams_without_a_position_play_on_past_the_tick_records() {
        let (e, _) = looping_engine();
        let (mut r, ctl, shared) = renderer(e);
        ctl.report.store(false, Ordering::Relaxed);
        let mut block = vec![0.0f32; 2 * 512];
        let mut blocks = 0;
        while r.queue.ticks_written.load(Ordering::Relaxed) < 2 * QUEUE_TICKS as u64 {
            r.render(&mut block);
            blocks += 1;
            assert!(
                blocks < 100_000,
                "the queue stopped taking ticks at {}",
                r.queue.ticks_written.load(Ordering::Relaxed)
            );
        }
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
    }

    /// A feeder that cannot keep up shows as underruns, never as a stall of the callback.
    #[test]
    fn an_empty_queue_counts_an_underrun() {
        let (e, _) = looping_engine();
        let (mut r, _, shared) = renderer(e);
        r.inline = None;
        let mut block = vec![1.0f32; 2 * 256];
        r.render(&mut block);
        assert!(block.iter().all(|v| *v == 0.0));
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 1);
    }

    /// Issue #507: an engine that renders slower than the device plays never fills the queue; one fill still returns
    /// after the queue's worth, letting go of the slot (Stop and closing the app wait on it), instead of rendering on
    /// for as long as the device drains the queue.
    #[test]
    fn an_overloaded_fill_returns() {
        // Stands in for the device: every block the instrument renders, all that is queued is played at once.
        struct Drain(Arc<Queue>, Arc<AtomicU64>);
        impl engine::Instrument for Drain {
            fn note_on(&mut self, _offset: u32, _key: u8, _velocity: f32) {}
            fn note_off(&mut self, _offset: u32, _key: u8) {}
            fn process(&mut self, _rate: u32, _l: &mut [f32], _r: &mut [f32]) {
                // A bound, so the test ends without the fix as well.
                if self.1.fetch_add(1, Ordering::Relaxed) < 20_000 {
                    self.0.read.store(self.0.written.load(Ordering::Acquire), Ordering::Release);
                }
            }
        }
        let (mut e, _) = looping_engine();
        let ctl = Arc::new(Ctl { report: AtomicBool::new(true), ..Ctl::default() });
        let shared = Arc::new(Shared::default());
        let queue = Arc::new(Queue::new(2));
        let calls = Arc::new(AtomicU64::new(0));
        e.set_instrument(0, Arc::new(std::sync::Mutex::new(Drain(queue.clone(), calls.clone()))));
        let slot = Arc::new(Mutex::new(Slot { engine: Some(e), epoch: 0, fade_in: false, reset: 0 }));
        let mut f = Feeder::new(slot, queue.clone(), shared, ctl, 48000, Instruments::default());
        f.fill(256);
        let want = 256 + margin(256, 48000);
        let frames = queue.written.load(Ordering::Relaxed) / 2;
        assert!(
            frames < want + 4096,
            "one fill rendered {frames} frames for {want} wanted ({} blocks)",
            calls.load(Ordering::Relaxed)
        );
    }

    /// A block the queue could not fill counts as a dropout every time; as one heard only when sound was playing: the
    /// block before it, or what it did get, not silent.
    #[test]
    fn only_gaps_in_sound_are_heard() {
        let ctl = Arc::new(Ctl { report: AtomicBool::new(true), ..Ctl::default() });
        let shared = Arc::new(Shared::default());
        let queue = Arc::new(Queue::new(2));
        let mut r = Renderer::new(queue.clone(), ctl, shared.clone(), 48000);
        let mut block = vec![0.0f32; 2 * 256];
        // Over silence: counted, not heard.
        queue.push(&vec![0.0; 2 * 100], 0.0, 0, false, 100);
        r.render_block(&mut block);
        assert_eq!((shared.underruns.load(Ordering::Relaxed), shared.heard.load(Ordering::Relaxed)), (1, 0));
        // Cutting into sound: heard.
        queue.push(&vec![0.5; 2 * 100], 0.0, 0, false, 100);
        r.render_block(&mut block);
        assert_eq!((shared.underruns.load(Ordering::Relaxed), shared.heard.load(Ordering::Relaxed)), (2, 1));
        // Right after sound, even an empty block is heard; after a silent one, not.
        r.render_block(&mut block);
        assert_eq!(shared.heard.load(Ordering::Relaxed), 2);
        r.render_block(&mut block);
        assert_eq!((shared.underruns.load(Ordering::Relaxed), shared.heard.load(Ordering::Relaxed)), (4, 2));
    }

    #[test]
    fn a_new_engine_tick_is_not_visible_until_its_epoch_is_ready() {
        let queue = Queue::new(2);
        queue.push_staged(&[0.25, -0.25], 0.0, 0, false, 1);
        let mut out = [0.0; 2];
        assert_eq!(queue.pop(&mut out, None), 0);
        assert_eq!(queue.heard(), None);

        queue.begin(1, 0, false);
        assert_eq!(queue.start_of(1), Some(0));
        assert_eq!(queue.pop(&mut out, None), 2);
        assert_eq!(out, [0.25, -0.25]);
    }

    /// Dropping the transport waits for the audio thread: once it is gone, nothing but the app holds a hosted effect,
    /// even one the thread was processing (here in an export) as the transport went. At exit the app then destroys
    /// every instance itself, while the plugin files are still loaded.
    #[test]
    fn dropping_the_transport_lets_go_of_hosted_plugins() {
        struct Slow(Arc<AtomicBool>);
        impl engine::HostedEffect for Slow {
            fn process_fx(&mut self, _rate: u32, _left: &mut [f32], _right: &mut [f32]) {
                if !self.0.swap(true, Ordering::AcqRel) {
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
        let (_, project) = looping_engine();
        let entered = Arc::new(AtomicBool::new(false));
        let fx: SharedEffect = Arc::new(Mutex::new(Slow(entered.clone())));
        let t = Transport::new(None);
        t.set_effects(vec![(0, 0, fx.clone())]);
        let path = std::env::temp_dir().join(format!("haze-drop-test-{}.wav", std::process::id()));
        t.export(&project, PlayMode::Pattern(1), 48000, crate::export::Job::wav(&path));
        let t0 = Instant::now();
        while !entered.load(Ordering::Acquire) {
            assert!(t0.elapsed() < Duration::from_secs(10), "the export processes the effect");
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(t);
        assert_eq!(Arc::strong_count(&fx), 1, "the audio thread let go of the effect");
        let _ = std::fs::remove_file(path);
    }

    /// An export renders one pass of the pattern (not a loop) on the audio thread, with progress, into a WAV file.
    #[test]
    fn export_writes_a_wav_file() {
        let (_, project) = looping_engine();
        let t = Transport::new(None);
        let path = std::env::temp_dir().join(format!("haze-export-test-{}.wav", std::process::id()));
        t.export(&project, PlayMode::Pattern(1), 48000, crate::export::Job::wav(&path));
        assert!(matches!(t.export_status(), Export::Running(_) | Export::Done(_)), "running at once");
        let t0 = Instant::now();
        let secs = loop {
            match t.export_status() {
                Export::Done(r) => break r.expect("export").0,
                _ if t0.elapsed() > Duration::from_secs(30) => panic!("export did not finish"),
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        assert_eq!(t.export_status(), Export::Idle, "the result is handed out once");
        assert_eq!(t.state(), State::Stopped);
        // One bar at 130 BPM is about 1.85 s; the sampler's ring-out adds a little, a loop would never end.
        assert!(secs > 1.8 && secs < 8.0, "length {secs}");
        let bytes = std::fs::read(&path).expect("file written");
        let _ = std::fs::remove_file(&path);
        assert_eq!(&bytes[..4], b"RIFF");
        let frames = (bytes.len() - 44) / 8;
        assert!((frames as f64 / 48000.0 - secs).abs() < 0.01, "file holds {frames} frames");
        let samples = bytes[44..].as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b).abs());
        assert!(samples.fold(0.0f32, f32::max) > 0.01, "the notes are heard");
    }

    /// Abort stops a running export at its next block; the file keeps what was rendered, under its own name, as a
    /// valid WAV (spec: audio/export.md §1d).
    #[test]
    fn an_aborted_export_keeps_what_it_rendered() {
        struct Slow(Arc<AtomicBool>);
        impl engine::HostedEffect for Slow {
            fn process_fx(&mut self, _rate: u32, _left: &mut [f32], _right: &mut [f32]) {
                self.0.store(true, Ordering::Release);
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let (_, project) = looping_engine();
        let entered = Arc::new(AtomicBool::new(false));
        let t = Transport::new(None);
        t.set_effects(vec![(0, 0, Arc::new(Mutex::new(Slow(entered.clone()))) as SharedEffect)]);
        let path = std::env::temp_dir().join(format!("haze-abort-test-{}.wav", std::process::id()));
        t.export(&project, PlayMode::Pattern(1), 48000, crate::export::Job::wav(&path));
        let t0 = Instant::now();
        while !entered.load(Ordering::Acquire) {
            assert!(t0.elapsed() < Duration::from_secs(10), "the export runs");
            std::thread::sleep(Duration::from_millis(1));
        }
        t.abort_export();
        let r = loop {
            match t.export_status() {
                Export::Done(r) => break r,
                _ if t0.elapsed() > Duration::from_secs(30) => panic!("export did not end"),
                _ => std::thread::sleep(Duration::from_millis(2)),
            }
        };
        let e = r.expect_err("aborted");
        assert!(
            e.starts_with(crate::export::ABORTED) && e.contains(&*path.file_name().unwrap().to_string_lossy()),
            "{e}"
        );
        let bytes = std::fs::read(&path).expect("the part rendered is kept");
        let _ = std::fs::remove_file(&path);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize, bytes.len() - 8);
        let secs = (bytes.len() - 44) as f64 / 8.0 / 48000.0;
        assert!(secs < 1.8, "cut short: {secs} s");
        assert_eq!(t.state(), State::Stopped);
    }

    /// Playback started in the middle of the song comes in from silence over the fade, then at full level.
    #[test]
    fn a_stream_that_starts_from_silence_fades_in() {
        let (e, _) = looping_engine();
        let (mut full, _, _) = renderer(e);
        let (e, _) = looping_engine();
        let (mut r, _, _) = renderer(e);
        r.gain = 0.0;
        let (mut a, mut b) = (vec![0.0f32; 512 * 2], vec![0.0f32; 512 * 2]);
        full.render(&mut a);
        r.render(&mut b);
        assert!(b[0].abs() <= a[0].abs() * r.step * 2.0 + 1e-6, "from silence: {} against {}", b[0], a[0]);
        full.render(&mut a);
        r.render(&mut b);
        assert_eq!(r.gain, 1.0, "over within two blocks");
        assert_eq!(a, b, "then as it plays");
    }

    /// Another engine handed to the stream (a Play, live notes after Stop): what the one before left queued fades out,
    /// then the new one plays from its first sample, as it would on a stream of its own; the time between is no
    /// dropout.
    #[test]
    fn a_new_engine_follows_the_fade_of_the_one_before() {
        let (e, _) = looping_engine();
        let (mut r, _, shared) = renderer(e);
        let (fresh, _) = looping_engine();
        let (mut alone, _, _) = renderer(fresh);
        let mut block = vec![0.0f32; 512 * 2];
        for _ in 0..20 {
            r.render(&mut block);
        }
        assert!(block.iter().any(|v| v.abs() > 0.0), "audible");
        let (next, _) = looping_engine();
        hand(&r, Some(next), false, 0);
        let mut got = Vec::new();
        for _ in 0..12 {
            r.render(&mut block);
            got.extend_from_slice(&block);
        }
        let mut want = Vec::new();
        for _ in 0..12 {
            alone.render(&mut block);
            want.extend_from_slice(&block);
        }
        // The fade (6 ms) is over within the first block of 512 frames; the new engine starts on a block's start.
        let n = 512 * 2;
        let at = (1..3)
            .find(|&b| got[b * n..] == want[..got.len() - b * n])
            .expect("the new engine plays as it would alone");
        assert!(got[..n].iter().zip(&want[..n]).any(|(a, b)| a != b), "what was queued before is faded out first");
        assert!(got[n * (at - 1)..n * at].iter().rev().take(64).all(|v| v.abs() < 0.05), "faded out: {at}");
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0, "no dropout");
        // One that asks to come in from silence fades in.
        let (next, _) = looping_engine();
        hand(&r, Some(next), true, 0);
        for _ in 0..3 {
            r.render(&mut block);
        }
        assert_eq!(r.gain, 1.0, "faded in");
    }

    /// An engine that carries on from the one before (a Play while a Stop's tails ring): everything the
    /// one before queued plays as it was, unfaded, and the new one's first frame comes right after its last, with no
    /// silence between (a fade and a gap there cut a ringing tail and bring it back: a click).
    #[test]
    fn an_engine_carried_on_plays_right_after_the_one_before() {
        let (e, _) = looping_engine();
        let (mut r, _, shared) = renderer(e);
        let (twin, _) = looping_engine();
        let (mut before, _, _) = renderer(twin);
        let (fresh, _) = looping_engine();
        let (mut alone, _, _) = renderer(fresh);
        let mut block = vec![0.0f32; 512 * 2];
        for _ in 0..20 {
            r.render(&mut block);
            before.render(&mut block);
        }
        let (next, _) = looping_engine();
        hand_on(&r, next);
        let (mut got, mut old, mut want) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..12 {
            r.render(&mut block);
            got.extend_from_slice(&block);
            before.render(&mut block);
            old.extend_from_slice(&block);
            alone.render(&mut block);
            want.extend_from_slice(&block);
        }
        // Where the new engine starts: the frames before are the old one's as it would have played them.
        let at = (2..got.len() / 2)
            .step_by(2)
            .find(|&k| got[..k] == old[..k] && got[k..] == want[..got.len() - k])
            .expect("the old engine's frames, then the new one's");
        assert!(old[..at].iter().any(|v| v.abs() > 0.0), "what was queued plays out");
        assert_eq!(r.gain, 1.0, "never faded");
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0, "no dropout");
    }

    /// A stream that has just opened (silent, nothing played yet) starts its first engine at a device block longer
    /// than the margin: the feeder renders that block ahead, which the engine's start waits for.
    #[test]
    fn a_new_stream_starts_its_first_engine() {
        let (mut r, _, shared) = renderer_with(None, Instruments::default());
        r.gain = 0.0;
        let mut block = vec![0.0f32; 2048 * 2];
        r.render(&mut block);
        let (e, _) = looping_engine();
        hand(&r, Some(e), false, 0);
        r.render(&mut block);
        assert!(block.iter().any(|v| v.abs() > 0.0), "playing");
        assert!(shared.position.load(Ordering::Relaxed) > 0, "the position moves");
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
    }

    /// Nothing handed in (stopped, the tails rung out): silence, no dropout, nothing for the monitor tap, no voices.
    #[test]
    fn a_stream_with_nothing_to_play_is_silent() {
        let (e, _) = looping_engine();
        let (mut r, _, shared) = renderer(e);
        r.tap = true;
        let mut block = vec![0.0f32; 256 * 2];
        for _ in 0..10 {
            r.render(&mut block);
        }
        hand(&r, None, false, 0);
        for _ in 0..4 {
            r.render(&mut block);
        }
        let tapped = shared.tap.lock().unwrap().total;
        for _ in 0..20 {
            r.render(&mut block);
            assert!(block.iter().all(|v| *v == 0.0), "silent");
        }
        assert_eq!(shared.tap.lock().unwrap().total, tapped, "the monitor shows what played last");
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
        assert_eq!(r.inline.as_ref().unwrap().voices.load(Ordering::Relaxed), 0);
        assert!(r.ctl.done.load(Ordering::Relaxed) > 0, "played out");
    }

    /// The resets an engine asks for are made before its first tick, by the feeder that processes the plugins: never
    /// while another thread does.
    #[test]
    fn the_feeder_resets_the_plugins_before_the_next_engine() {
        let (synth, fx) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let hosts: Instruments = Arc::new(Mutex::new(Hosts {
            inst: vec![(0, Arc::new(Mutex::new(Counted(synth.clone()))) as SharedInstrument)],
            fx: vec![(1, 0, Arc::new(Mutex::new(Counted(fx.clone()))) as SharedEffect)],
        }));
        let counts = || (synth.load(Ordering::Relaxed), fx.load(Ordering::Relaxed));
        let (e, _) = looping_engine();
        let (mut r, _, _) = renderer_with(Some(e), hosts);
        let mut block = vec![0.0f32; 256 * 2];
        r.render(&mut block);
        let (next, _) = looping_engine();
        hand(&r, Some(next), false, RESET_INST);
        assert_eq!(counts(), (0, 0), "not before the feeder takes it");
        r.render(&mut block);
        assert_eq!(counts(), (1, 0), "the instruments (a Play)");
        hand(&r, None, false, RESET_INST | RESET_FX);
        hand(&r, None, false, 0);
        r.render(&mut block);
        assert_eq!(counts(), (2, 1), "both (a Stop), once, also when another engine followed at once");
    }

    /// Pause in the engine (the stream runs on, ringing out the effects): once the channels are held, the published
    /// position stays exactly where they are held, block after block; resume goes on from there.
    #[test]
    fn a_paused_engine_holds_the_published_position() {
        let (e, _) = looping_engine();
        let (mut r, _, shared) = renderer(e);
        let at = |s: &Shared| (s.position.load(Ordering::Relaxed), f64::from_bits(s.tick.load(Ordering::Relaxed)));
        let mut block = vec![0.0f32; 512 * 2];
        for _ in 0..20 {
            r.render(&mut block);
        }
        with_engine(&r, |e| e.pause());
        // What was queued before the pause and the fade play out first (under 2000 frames).
        for _ in 0..8 {
            r.render(&mut block);
        }
        let held = at(&shared);
        for _ in 0..10 {
            r.render(&mut block);
            assert_eq!(at(&shared), held, "position held");
        }
        // Once the held ticks already queued have played, it goes on from there (no jump).
        with_engine(&r, |e| e.resume());
        for _ in 0..4 {
            r.render(&mut block);
        }
        let (frame, tick) = at(&shared);
        assert!(
            frame > held.0 && frame < held.0 + 4 * 512 && tick > held.1,
            "continues from {held:?}, got {frame}, {tick}"
        );
    }

    /// The tick published to the UI follows the engine (a looping pattern wraps with it).
    #[test]
    fn tick_wraps_with_the_loop() {
        let (e, _) = looping_engine();
        let (mut r, _, shared) = renderer(e);
        let mut block = vec![0.0f32; 4096 * 2];
        let mut last = -1.0f64;
        let mut wrapped = false;
        // One bar at 130 bpm is about 1.85 s = 88_800 frames at 48 kHz.
        for _ in 0..40 {
            r.render(&mut block);
            let t = f64::from_bits(shared.tick.load(Ordering::Relaxed));
            assert!((0.0..384.0 + 1.0).contains(&t), "tick {t} stays inside the one-bar pattern");
            wrapped |= t < last;
            last = t;
        }
        assert!(wrapped, "the tick wrapped at the loop point");
    }

    /// Runs on the simulated audio device.
    #[test]
    fn deleted_notes_stop_playing() {
        let _sim = Sim::new();
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        let pat = model::Pattern {
            number: 1,
            notes: (0..8).map(|i| model::Note { length: 24, key: 60, ..model::Note::step(ch, i * 48) }).collect(),
            ..Default::default()
        };
        project.patterns = vec![pat];
        project.tempo = Some(130.0);
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        assert!(wait_for_device(|| t.seconds() > 0.0 && t.has_master_signal()), "playing");
        project.patterns[0].notes.clear();
        t.update(&project);
        commands_applied(&t);
        // The sampler's 1.5 s fallback tone can ring after its note is deleted. Count this transport's
        // device frames, since the simulated device's global capture also receives other transports.
        let start = t.paced().expect("the device has played a block").read.1;
        let rate = u64::from(t.sample_rate());
        let tail_end = start + rate * 16 / 10;
        let played = |frame| t.paced().is_some_and(|p| p.read.1 >= frame);
        assert!(wait_for_device(|| played(tail_end)), "the device played through the tail");
        // The master peak accumulators retain every block, including when this test thread is delayed.
        let peak = || {
            f32::from_bits(t.shared.mixer_master_l.swap(0, Ordering::AcqRel))
                .max(f32::from_bits(t.shared.mixer_master_r.swap(0, Ordering::AcqRel)))
        };
        peak();
        assert!(wait_for_device(|| played(tail_end + rate * 2)), "the device played a full pattern loop");
        assert!(t.sounding().is_empty(), "deleted notes still sounding: {:?}", t.sounding());
        let after_tail = peak();
        assert!(after_tail <= 1e-5, "deleted notes produced audio after the release: peak {after_tail}");
    }

    /// A mixer fader edit silences a ringing note within a few blocks on the simulated device.
    #[test]
    fn fader_edit_is_heard_at_once() {
        let _sim = Sim::new();
        let mut project = crate::projects::test_project();
        let ch = project.channels[4].index;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: vec![model::Note { length: 384, key: 60, ..model::Note::step(ch, 0) }],
            ..Default::default()
        }];
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.peaks().0 > 0.01);
        assert!(t.peaks().0 > 0.01, "pluck rings: {:?}", t.peaks());
        let track = project.channels[4].mixer_track;
        project.mixer.iter_mut().find(|m| m.index == track).unwrap().volume = Some(0.0);
        t.update(&project);
        commands_applied(&t);
        // The device may run fewer callbacks than wall time suggests on a busy runner. Measure queued audio in
        // device frames after the edit reaches the audio thread, then require sustained silence within 100 ms.
        crate::device::sim::record(Vec::new());
        let at = t.seconds();
        let advanced = wait_for_device(|| t.seconds() >= at + 0.15);
        let recording = crate::device::sim::take();
        assert!(advanced, "the simulated device continued after the fader edit");
        let silent_from = recording.blocks.iter().rposition(|block| block.peak > 0.0).map_or(0, |i| i + 1);
        assert!(
            silent_from <= (48_000 * 100 / 1_000usize).div_ceil(256),
            "fader at zero was not silent within 100 ms of device output: {silent_from} blocks"
        );
        assert!(recording.blocks.len() >= silent_from + 4, "silence persisted for at least four device blocks");
    }

    /// Live notes: into the live engine while stopped, into the playback while playing; note off
    /// releases them (needs an audio device).
    #[test]
    fn live_notes_play_and_release() {
        let _sim = Sim::new();
        let mut project = crate::projects::test_project();
        project.patterns = vec![model::Pattern { number: 1, ..Default::default() }];
        let t = Transport::new(None);
        t.update(&project);
        t.note_on(4, 60, 100);
        // The live engine feeds the monitor tap once it plays.
        let mut b = vec![0.0f32; 64];
        assert!(wait_for_device(|| t.tap(&mut b) > 0), "live engine plays");
        t.note_off(4, 60);
        commands_applied(&t);
        assert_eq!(t.take_error(), None, "live engine started");
        assert!(t.tap(&mut b) > 0, "live engine plays");
        t.play(&project, PlayMode::Pattern(1), 0.0);
        assert!(wait_for_device(|| t.seconds() > 0.0), "playback started");
        t.note_on(4, 67, 100);
        commands_applied(&t);
        assert!(
            wait_for_device(|| t.sounding().contains(&(4, 67)) && t.peaks().0 > 0.01),
            "held and heard while playing: {:?}, {:?}",
            t.sounding(),
            t.peaks()
        );
        crate::device::sim::capture_audio(true);
        t.note_off(4, 67);
        commands_applied(&t);
        let _ = crate::device::sim::take_audio();
        let mut audio = Vec::new();
        let collected = wait_for_device(|| {
            audio.extend(crate::device::sim::take_audio());
            audio.len() >= 48_000 * 2 / 5
        });
        crate::device::sim::capture_audio(false);
        assert!(collected, "the simulated device continued after note off");
        assert!(audio[48_000 * 2 / 10..].iter().all(|v| v.abs() <= 1e-5), "released audio stayed silent");
        assert!(
            wait_for_device(|| t.sounding().is_empty() && t.peaks() == (0.0, 0.0)),
            "released: {:?}, {:?}",
            t.sounding(),
            t.peaks()
        );
    }

    /// Linux: while a project plays, the feeder and the device callback run at real-time priority (`crate::rt`; needs an
    /// audio device and rtkit or an rtprio limit): `hidden-tests cargo test -p session --lib
    /// transport::tests::audio_threads_run_realtime -- --ignored --exact --nocapture`.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn audio_threads_run_realtime() {
        crate::rt::enable_in_tests();
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: vec![model::Note { length: 24, key: 60, ..model::Note::step(ch, 0) }],
            ..Default::default()
        }];
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() >= 0.5);
        std::thread::sleep(Duration::from_millis(300));
        let threads: Vec<(i32, String, bool)> = std::fs::read_dir("/proc/self/task")
            .unwrap()
            .flatten()
            .filter_map(|e| {
                let tid: i32 = e.file_name().to_str()?.parse().ok()?;
                let name = std::fs::read_to_string(e.path().join("comm")).ok()?.trim().to_string();
                Some((tid, name, crate::rt::is_realtime(tid)))
            })
            .collect();
        t.stop();
        let rt: Vec<&str> = threads.iter().filter(|t| t.2).map(|t| t.1.as_str()).collect();
        let (promoted, demoted) = crate::rt::counts();
        println!("real-time threads now: {rt:?}; promoted {promoted}, demoted by the safety cap {demoted}");
        // A device that paces playback keeps both real-time; one that does not (the null device) lets them spin, and the
        // safety cap puts them back to normal priority instead of the kernel killing the program.
        assert!(promoted >= 2, "the feeder and the device callback were promoted: {threads:?}");
        assert!(rt.len() + demoted >= 2, "each is real-time still, or was demoted: {rt:?}");
    }

    /// Pause holds the position silently; resume continues from it; Stop rewinds.
    #[test]
    fn pause_holds_position() {
        let _sim = Sim::new();
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: vec![model::Note { length: 24, key: 60, ..model::Note::step(ch, 0) }],
            ..Default::default()
        }];
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() >= 0.2);
        assert!(t.seconds() >= 0.2, "playing: {}", t.seconds());
        t.pause();
        commands_applied(&t);
        // Pause fades the engine, then its held ticks must reach the device's queue. The UI state changes
        // immediately, so waiting on `paused()` alone cannot establish that the position has settled.
        let held_at_device = || t.shared.pace.lock().is_ok_and(|p| p.is_some_and(|p| p.from == p.to));
        assert!(wait_for_device(held_at_device), "the device reached a held tick");
        let at = t.seconds();
        let tick = t.tick();
        let block = t.shared.master_block.load(Ordering::Acquire);
        assert!(
            wait_for_device(|| t.shared.master_block.load(Ordering::Acquire) >= block.saturating_add(20)),
            "the device continued processing held ticks"
        );
        assert!(t.paused() && (t.seconds() - at).abs() < 1e-9 && (t.tick() - tick).abs() < 1e-9, "position held");
        assert_eq!(t.peaks(), (0.0, 0.0), "silent");
        t.resume();
        assert!(wait_for_device(|| t.seconds() > at + 0.1), "the device resumed from the held position");
        assert!(!t.paused() && t.playing() && t.seconds() > at + 0.1, "resumed from {at}: {}", t.seconds());
        t.pause();
        t.stop();
        std::thread::sleep(Duration::from_millis(150));
        assert!(!t.playing() && t.seconds() == 0.0 && t.tick() == 0.0 && t.peaks() == (0.0, 0.0), "stopped = rewound");
    }

    /// The tap sums the streams of one device block and appends the next; what is heard moves through the last block
    /// with the time since the device took it.
    #[test]
    fn the_tap_is_heard_through_the_block() {
        let mut t = Tap::default();
        let t0 = Instant::now();
        t.push(&[0.5; 2 * 4800], 2, 1, t0, 48000);
        assert_eq!((t.total, t.heard(t0)), (4800, 0), "taken, not heard yet");
        assert_eq!(t.heard(t0 + Duration::from_millis(50)), 2400, "half way through 100 ms");
        assert_eq!(t.heard(t0 + Duration::from_secs(1)), 4800, "not past its end");
        // Live notes in the same device block: summed, not after it.
        t.push(&[0.25; 2 * 4800], 2, 1, t0, 48000);
        assert_eq!((t.total, t.l[10], t.r[4799]), (4800, 0.75, 0.75));
        t.push(&[0.0; 2 * 4800], 2, 2, t0 + Duration::from_millis(100), 48000);
        assert_eq!((t.total, t.start, t.heard(t0 + Duration::from_millis(125))), (9600, 4800, 6000));
        // Without a rate (no stream opened yet), everything written is heard.
        let mut u = Tap::default();
        u.push(&[0.0; 8], 2, 0, t0, 0);
        assert_eq!(u.heard(t0), 4);
    }

    /// The playback's position moves through the device's block over its length; a pattern that wrapped is at the end.
    #[test]
    fn the_position_moves_through_the_block() {
        let t0 = Instant::now();
        let p = Pace { from: (1000, 10.0), to: (5800, 14.0), read: (0, 4800), frames: 4800, at: t0, rate: 48000 };
        assert_eq!(p.at(t0), (1000, 10.0));
        assert_eq!(p.at(t0 + Duration::from_millis(25)), (2200, 11.0));
        assert_eq!(p.played(t0 + Duration::from_millis(25)), 1200);
        assert_eq!(p.at(t0 + Duration::from_millis(500)), (5800, 14.0), "held at the end until the next block");
        let wrapped = Pace { to: (5800, 1.0), ..p };
        assert_eq!(wrapped.at(t0 + Duration::from_millis(10)).1, 1.0);
    }

    /// The playback's track peaks are read once the position gets to their tick; with nothing playing, all at once.
    #[test]
    fn track_peaks_wait_to_be_heard() {
        let mut t = TrackPeaks::default();
        t.ticks.push_back((0, vec![[0.5, 0.25]]));
        t.ticks.push_back((1000, vec![[0.75, 0.0], [0.1, 0.1]]));
        assert_eq!(t.take(Some(500)), vec![[0.5, 0.25]], "only the tick heard");
        assert_eq!(t.take(Some(900)), vec![[0.0, 0.0]], "nothing new heard");
        assert_eq!(t.take(Some(1000)), vec![[0.75, 0.0], [0.1, 0.1]]);
        t.ticks.push_back((2000, vec![[0.3, 0.3]]));
        merge(&mut t.now, &[[0.0, 0.9]]);
        assert_eq!(t.take(None), vec![[0.3, 0.9], [0.0, 0.0]], "stopped: everything, live notes' too");
        assert_eq!(t.spare.len(), 3, "their vectors are used again");
    }

    /// Linux shared mode on a sound server that takes long blocks (a tenth of a second and more at a 4096-frame
    /// buffer): the position and the meter move every UI frame, not once a block (issue #160). Needs a sound server.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn long_blocks_play_smoothly() {
        let _restore = DefaultAudio;
        crate::audio_cfg::AudioCfg { buffer: Some(4096), ..Default::default() }.apply();
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: (0..16).map(|i| model::Note { length: 12, key: 60, ..model::Note::step(ch, i * 24) }).collect(),
            ..Default::default()
        }];
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.3);
        let o = t.opened().expect("opened");
        println!("{} at {} Hz, blocks of {}", o.host, o.rate, t.block());
        // Two seconds of 60 Hz UI frames.
        let (mut ticks, mut meters, mut master) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..120 {
            std::thread::sleep(Duration::from_millis(16));
            ticks.push(t.tick());
            meters.push(t.take_peaks().0);
            master.push(t.take_track_peaks().first().map_or(0.0, |p| p[0]));
        }
        t.stop();
        let steps: Vec<f64> = ticks.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > -100.0).collect();
        let still = steps.iter().filter(|d| **d == 0.0).count();
        let silent = meters.iter().filter(|m| **m == 0.0).count();
        let master_silent = master.iter().filter(|m| **m == 0.0).count();
        println!(
            "frames the position stood still: {still} of {}; meter readings at 0: {silent} of {}; master track's: {master_silent}",
            steps.len(),
            meters.len()
        );
        assert!(t.block() > 2048, "the server took long blocks: {}", t.block());
        assert!(still <= steps.len() / 10, "the position moves every frame: {ticks:?}");
        assert!(silent <= meters.len() / 10, "the meter reads every frame: {meters:?}");
        assert!(master_silent <= master.len() / 10, "the mixer's meters read every frame: {master:?}");
    }

    /// A device that fails while in use (unplugged, an ASIO driver asking to be reset) opens again: the playback goes on
    /// from where it was heard, saying nothing when it is the same device; paused stays paused (needs an audio device).
    #[test]
    #[ignore]
    fn a_failed_device_opens_again_and_playback_goes_on() {
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: (0..8).map(|i| model::Note { length: 24, key: 60, ..model::Note::step(ch, i * 48) }).collect(),
            ..Default::default()
        }];
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        // A device opening for the first time may take a while.
        let start = Instant::now();
        while t.seconds() < 0.2 && start.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let before = t.seconds();
        assert!(before >= 0.2, "playing: {before}");
        t.fail_device();
        std::thread::sleep(Duration::from_millis(400));
        assert!(t.playing() && !t.paused(), "still playing");
        assert!(t.seconds() > before + 0.2, "goes on from {before}: {}", t.seconds());
        assert_eq!(t.take_error(), None, "the same device opened again: nothing to say");
        assert_eq!(t.streams(), 1, "the playback only");
        // Paused, it fails and comes back paused, at the same place.
        t.pause();
        std::thread::sleep(Duration::from_millis(150));
        let at = t.tick();
        t.fail_device();
        std::thread::sleep(Duration::from_millis(300));
        assert!(t.paused(), "paused stays paused");
        assert!((t.tick() - at).abs() < 1.0, "held at {at}: {}", t.tick());
        t.resume();
        std::thread::sleep(Duration::from_millis(300));
        assert!(t.tick() > at || t.tick() < at - 1.0, "resumed from {at}: {}", t.tick());
        t.stop();
    }

    /// An ASIO driver plays the playback at its own buffer length, and stays open once nothing plays (needs a driver:
    /// `LEMON_TEST_ASIO` names it, else FL Studio ASIO or the first one installed).
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn an_asio_driver_plays() {
        use crate::audio_cfg::{AudioCfg, Set};
        let drivers = crate::device::asio_drivers();
        let pick = std::env::var("LEMON_TEST_ASIO")
            .ok()
            .or_else(|| drivers.iter().find(|d| d.as_str() == "FL Studio ASIO").or(drivers.first()).cloned());
        let Some(name) = pick else { return };
        let _restore = DefaultAudio;
        AudioCfg::default().with(Set::Asio(name.clone())).apply();
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: (0..8).map(|i| model::Note { length: 24, key: 60, ..model::Note::step(ch, i * 48) }).collect(),
            ..Default::default()
        }];
        let t = Transport::new(None);
        // It opens before anything plays.
        let start = Instant::now();
        while t.opened().is_none() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            t.opened().is_some_and(|o| o.host == crate::device::ASIO),
            "opened at once: {:?} {:?}",
            t.opened(),
            t.take_error()
        );
        t.play(&project, PlayMode::Pattern(1), 0.0);
        let start = Instant::now();
        while t.seconds() < 0.3 && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let error = t.take_error();
        let o = t.opened().expect("opened");
        assert_eq!(error, None);
        assert!(t.seconds() >= 0.3, "playing: {}", t.seconds());
        assert_eq!((o.host, o.name.as_str()), (crate::device::ASIO, name.as_str()));
        assert!(o.fixed.is_some_and(|b| b > 0) && o.rate > 0, "{o:?}");
        assert_eq!(t.block(), o.fixed.unwrap(), "blocks of the driver's buffer length");
        // The driver asks to be reset (a buffer length changed in its panel): it opens anew and the playback goes on.
        let (opens, before) = (t.device_opens(), t.seconds());
        t.fail_device();
        let reset = Instant::now();
        while t.seconds() < before + 0.2 && reset.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(t.device_opens() > opens, "opened anew");
        assert!(t.playing() && t.seconds() > before + 0.2, "goes on from {before}: {}", t.seconds());
        assert_eq!(t.take_error(), None, "the same driver: nothing to say");
        // Another buffer length it takes, chosen on the Audio page: it opens at that length, and then at its own again.
        let o = t.opened().expect("opened");
        eprintln!("{name}: {} Hz, {:?} frames; takes {:?} Hz and {:?} frames", o.rate, o.fixed, o.rates, o.sizes);
        assert!(
            o.rates.contains(&o.rate) || !crate::audio_cfg::RATES.contains(&o.rate),
            "its rate is among those it takes: {o:?}"
        );
        for b in [o.sizes.iter().copied().find(|&b| Some(b) != o.fixed), None] {
            if o.sizes.is_empty() {
                break;
            }
            AudioCfg::current().with(Set::Buffer(b)).apply();
            t.reopen();
            let (want, start) = (b.or(o.fixed), Instant::now());
            while t.opened().and_then(|o| o.fixed) != want && start.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(t.opened().and_then(|o| o.fixed), want, "at {b:?}");
        }
        // Its panel opens on the audio thread (a window shows: only when asked for, and kept that many seconds).
        if let Ok(s) = std::env::var("LEMON_TEST_ASIO_PANEL") {
            t.asio_panel();
            std::thread::sleep(Duration::from_millis(1500));
            assert_eq!(t.take_error(), None, "the panel opened");
            eprintln!("{name}'s panel is open");
            std::thread::sleep(Duration::from_secs_f64(s.parse().unwrap_or(0.0)));
        }
        t.stop();
    }

    /// Puts the default audio settings back when dropped (a test that chose others ends, or fails).
    #[cfg(any(target_os = "linux", windows))]
    struct DefaultAudio;

    #[cfg(any(target_os = "linux", windows))]
    impl Drop for DefaultAudio {
        fn drop(&mut self) {
            crate::audio_cfg::AudioCfg::default().apply();
        }
    }

    /// An ASIO driver that does not open gives way to the system's default device, saying so (needs an audio device).
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn a_missing_asio_driver_plays_on_the_default_device() {
        use crate::audio_cfg::{AudioCfg, Set};
        let _restore = DefaultAudio;
        AudioCfg::default().with(Set::Asio("No Such ASIO Driver".into())).apply();
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: vec![model::Note { length: 96, key: 60, ..model::Note::step(ch, 0) }],
            ..Default::default()
        }];
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        let start = Instant::now();
        let mut error = None;
        while error.is_none() && start.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
            error = t.take_error();
        }
        let o = t.opened();
        t.stop();
        let error = error.expect("says so");
        assert!(error.starts_with("Couldn't open No Such ASIO Driver: not installed; using "), "{error}");
        let o = o.expect("opened");
        assert!(o.host != crate::device::ASIO, "a Windows device");
        assert_eq!(o.instead.as_ref(), Some(&error), "the status says so too");
    }

    /// Play from a position: what is heard starts there (nothing from the start is queued before the seek). New audio
    /// settings move the playback to a new stream at the position heard; paused stays paused (needs an audio device).
    #[test]
    #[ignore]
    fn playback_starts_at_its_position_and_moves_to_new_settings() {
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        let bar = u32::from(project.ppq) * 4;
        let notes = (0..16).map(|b| model::Note { length: 24, key: 60, ..model::Note::step(ch, b * bar) }).collect();
        project.patterns = vec![model::Pattern { number: 1, notes, ..Default::default() }];
        let start = f64::from(4 * bar);
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), start);
        // Every position published until it has played on a little (the device may take a while to open).
        let t0 = Instant::now();
        let mut seen = vec![t.tick()];
        while seen.last().is_some_and(|&k| k <= start + 10.0) && t0.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(1));
            seen.push(t.tick());
        }
        assert!(seen.iter().all(|&k| k >= start), "heard before the start: {:?}", seen.iter().find(|&&k| k < start));
        assert!(seen.last().is_some_and(|&k| k > start + 10.0), "playing on");
        // A longer buffer: playback goes on from where it was, on a stream with that buffer.
        crate::audio_cfg::AudioCfg { buffer: Some(2048), ..Default::default() }.apply();
        let before = t.tick();
        t.reopen();
        std::thread::sleep(Duration::from_millis(300));
        assert!(t.playing() && !t.paused());
        assert!(t.tick() > before, "went on from {before}: {}", t.tick());
        assert_eq!(t.opened().map(|o| o.fixed), Some(Some(2048)));
        // Paused: the new stream holds the same position, silent.
        t.pause();
        std::thread::sleep(Duration::from_millis(100));
        let held = t.tick();
        crate::audio_cfg::AudioCfg::default().apply();
        t.reopen();
        std::thread::sleep(Duration::from_millis(300));
        assert!(t.paused() && (t.tick() - held).abs() < 1.0, "held at {held}: {}", t.tick());
        assert_eq!(t.peaks(), (0.0, 0.0), "silent");
        assert_eq!(t.opened().map(|o| o.fixed), Some(None));
        t.resume();
        std::thread::sleep(Duration::from_millis(200));
        assert!(t.tick() > held, "resumed");
        t.stop();
    }

    // spec: ui/settings-choices.md "Input / output: Auto close; CPU and Mixer: Smart disable, Align tick lengths,
    // Resampling quality (2026-10-16)"
    /// Auto close: closing the device holds a paused playback at its place with no stream open, and live notes open
    /// none; opening it again goes on from there on a new stream (needs an audio device; the pattern is silent).
    #[test]
    #[ignore]
    fn closing_the_device_holds_the_playback() {
        let mut project = crate::projects::test_project();
        project.patterns = vec![model::Pattern { number: 1, ..Default::default() }];
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.0);
        assert_eq!((t.take_error(), t.streams()), (None, 1), "playing");
        t.pause();
        t.close_device();
        std::thread::sleep(Duration::from_millis(200));
        let held = t.tick();
        assert!(t.paused() && held > 0.0, "paused at {held}");
        assert_eq!(t.streams(), 0, "no stream open");
        t.note_on(0, 60, 100);
        t.preview(project.clone());
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(t.streams(), 0, "a live note or a preview opens none");
        t.note_off(0, 60);
        assert!((t.tick() - held).abs() < 1e-9, "held");
        t.open_device();
        t.resume();
        std::thread::sleep(Duration::from_millis(300));
        assert!(t.playing() && !t.paused() && t.tick() > held, "went on from {held}: {}", t.tick());
        assert_eq!(t.streams(), 1);
        // Closed while stopped, a Play opens the output again.
        t.stop();
        t.close_device();
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(t.streams(), 0);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(t.streams(), 1);
        t.stop();
    }

    /// The monitor tap carries what is played and goes quiet (count stops) when stopped.
    #[test]
    fn tap_follows_playback() {
        let _sim = Sim::new();
        let mut project = crate::projects::test_project();
        let ch = project.channels[4].index;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: vec![model::Note { length: 96, key: 60, ..model::Note::step(ch, 0) }],
            ..Default::default()
        }];
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        let mut b = vec![0.0f32; 2048];
        wait_for(|| t.tap(&mut b) > 0 && b.iter().any(|v| v.abs() > 0.01));
        let n1 = t.tap(&mut b);
        assert!(n1 > 0 && b.iter().any(|v| v.abs() > 0.01), "tap has audio");
        assert!(t.sample_rate() > 0);
        t.stop();
        std::thread::sleep(Duration::from_millis(150));
        let n2 = t.tap(&mut b);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(t.tap(&mut b), n2, "no more samples after stop");
    }

    /// A hosted instrument with a release (and no effect behind it): Stop lets the note go and the release ring out, as
    /// in FL (spec: audio/transport.md "Tails after Pause and Stop"); a Play while it rings carries it on; it is reset
    /// once quiet, and nothing comes back with the next Play (on the simulated device).
    #[test]
    fn stop_lets_an_instruments_release_ring() {
        let _sim = Sim::new();
        use crate::prefs::RESET_PLUGINS_ON_TRANSPORT;
        use engine::Instrument;
        struct Releaser {
            level: f32,
            on: bool,
            calls: Arc<AtomicU32>,
            resets: Arc<AtomicU32>,
        }
        impl Instrument for Releaser {
            fn note_on(&mut self, _o: u32, _k: u8, _v: f32) {
                (self.level, self.on) = (0.3, true);
            }
            fn note_off(&mut self, _o: u32, _k: u8) {
                self.on = false;
            }
            fn process(&mut self, _r: u32, l: &mut [f32], r: &mut [f32]) {
                self.calls.fetch_add(1, Ordering::Relaxed);
                // Once let go of, it falls by half every 50 ms or so.
                if !self.on {
                    self.level *= 0.5f32.powf(l.len() as f32 / 2400.0);
                }
                l.fill(self.level);
                r.fill(self.level);
            }
            fn active(&self) -> bool {
                self.level > 1e-6
            }
            fn reset(&mut self) {
                (self.level, self.on) = (0.0, false);
                self.resets.fetch_add(1, Ordering::Relaxed);
            }
        }
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        project.channels[0].kind = model::ChannelKind::Plugin;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: vec![model::Note { length: 96 * 8, key: 60, ..model::Note::step(ch, 0) }],
            ..Default::default()
        }];
        let (calls, resets) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let inst =
            Arc::new(Mutex::new(Releaser { level: 0.0, on: false, calls: calls.clone(), resets: resets.clone() }));
        let t = Transport::new(None);
        t.settings().set_check(&RESET_PLUGINS_ON_TRANSPORT, false);
        t.set_instruments(vec![(0, inst.clone() as SharedInstrument)]);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.peaks().0 > 0.05);
        assert!(inst.lock().unwrap().on, "the note is held");
        let before = resets.load(Ordering::Relaxed);
        t.stop();
        std::thread::sleep(Duration::from_millis(40));
        let (c0, ringing) = (calls.load(Ordering::Relaxed), inst.lock().unwrap().level);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!inst.lock().unwrap().on, "Stop let the note go");
        assert!(calls.load(Ordering::Relaxed) > c0, "still processed after Stop");
        assert!(ringing > 0.0 && inst.lock().unwrap().level < ringing, "the release falls: {ringing}");
        assert_eq!(resets.load(Ordering::Relaxed), before, "not reset while it rings");
        assert_eq!((t.state(), t.tick()), (State::Stopped, 0.0), "rewound");
        // Play while it rings: not reset (the setting is off), the pattern's note starts it again.
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.0);
        assert_eq!(resets.load(Ordering::Relaxed), before, "Play while it rings");
        t.stop();
        let t0 = Instant::now();
        while resets.load(Ordering::Relaxed) == before && t0.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(resets.load(Ordering::Relaxed), before + 1, "reset once rung out");
        assert!(!inst.lock().unwrap().active(), "no tail left to come back");
    }

    /// With an editor open, the stopped playback keeps the stream while its tails ring (no live engine takes its
    /// plugins over): the release goes on unbroken, with no fade and no silent gap. A key typed then plays on it, and
    /// held, it keeps the plugins from being reset as quiet; let go of, they are, once quiet (on the simulated device).
    #[test]
    fn the_stopped_playback_keeps_the_stream_while_its_tails_ring() {
        let _sim = Sim::new();
        use crate::prefs::RESET_PLUGINS_ON_TRANSPORT;
        use engine::Instrument;
        /// A release that falls by half every 50 ms or so; any key but the song's makes no sound (a slow attack).
        struct Releaser {
            level: f32,
            on: bool,
            keys: Arc<AtomicU32>,
            resets: Arc<AtomicU32>,
        }
        impl Instrument for Releaser {
            fn note_on(&mut self, _o: u32, key: u8, _v: f32) {
                self.keys.fetch_add(1, Ordering::Relaxed);
                if key == 60 {
                    (self.level, self.on) = (0.3, true);
                }
            }
            fn note_off(&mut self, _o: u32, _k: u8) {
                self.on = false;
            }
            fn process(&mut self, _r: u32, l: &mut [f32], r: &mut [f32]) {
                for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                    if !self.on {
                        self.level *= 0.5f32.powf(1.0 / 2400.0);
                        if self.level < 1e-7 {
                            self.level = 0.0;
                        }
                    }
                    (*a, *b) = (self.level, self.level);
                }
            }
            fn active(&self) -> bool {
                self.level > 0.0
            }
            fn reset(&mut self) {
                (self.level, self.on) = (0.0, false);
                self.resets.fetch_add(1, Ordering::Relaxed);
            }
        }
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        project.channels[0].kind = model::ChannelKind::Plugin;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: vec![model::Note { length: 96 * 8, key: 60, ..model::Note::step(ch, 0) }],
            ..Default::default()
        }];
        let (keys, resets) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let inst = Arc::new(Mutex::new(Releaser { level: 0.0, on: false, keys: keys.clone(), resets: resets.clone() }));
        let t = Transport::new(None);
        t.settings().set_check(&RESET_PLUGINS_ON_TRANSPORT, false);
        t.set_instruments(vec![(0, inst.clone() as SharedInstrument)]);
        // An editor is open: the live engine would take the instruments over whenever nothing holds the stream.
        t.listen(true);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.peaks().0 > 0.05);
        let before = resets.load(Ordering::Relaxed);
        crate::device::sim::capture_audio(true);
        t.stop();
        std::thread::sleep(Duration::from_millis(400));
        let heard = crate::device::sim::take_audio();
        crate::device::sim::capture_audio(false);
        // From the release's start: every frame sounds, and none jumps (it only falls, a little at a time).
        let left: Vec<f32> = heard.as_chunks::<2>().0.iter().map(|f| f[0]).collect();
        let from = left.iter().position(|&v| v > 0.0 && v < 0.29).expect("the release");
        let rest = &left[from..left.len() - 256];
        assert!(rest.iter().all(|&v| v > 0.0), "no silent frame while it rings");
        let jump = rest.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(jump < 1e-3, "no fade or gap: a jump of {jump}");
        // A key typed now plays on the stopped playback; held, the plugins are not reset, however long it is quiet.
        let k0 = keys.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(3000));
        t.note_on(0, 64, 100);
        wait_for(|| keys.load(Ordering::Relaxed) > k0);
        std::thread::sleep(RING_QUIET + Duration::from_millis(1500));
        assert_eq!(resets.load(Ordering::Relaxed), before, "not reset while a key is held");
        t.note_off(0, 64);
        let t0 = Instant::now();
        while resets.load(Ordering::Relaxed) == before && t0.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(resets.load(Ordering::Relaxed), before + 1, "reset once let go of and quiet");
        t.listen(false);
    }

    /// The CPU panel's voices while a pattern plays and after Stop (spec: audio/voices.md §4-§5): the engine's own
    /// voices (a sampler channel without a hosted instrument) and a hosted Lemon Trio's are counted; Stop leaves none.
    #[test]
    fn stop_ends_every_voice() {
        let _sim = Sim::new();
        let mut project = crate::projects::test_project();
        let (synth, own) = (project.channels[0].index, project.channels[1].index);
        project.channels[0].kind = model::ChannelKind::Plugin;
        let note = |ch: u16, key: u16| model::Note { length: 384, key, ..model::Note::step(ch, 0) };
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: vec![note(synth, 48), note(synth, 55), note(own, 60)],
            ..Default::default()
        }];
        let mut pl = crate::plugins::Plugins::default();
        pl.available = crate::plugins::builtin();
        let osc = pl.index_of(crate::osc3::LEMON_TRIO).unwrap();
        pl.create_with(0, osc, None).unwrap();
        let t = Transport::new(None);
        t.set_instruments(vec![(0, pl.hosted[&0].plugin.clone() as SharedInstrument)]);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.0 && pl.voices() == 2 && t.engine_voices() > 0);
        assert!(t.seconds() > 0.0, "playing");
        assert_eq!(pl.voices(), 2, "the synth's chord");
        assert!(t.engine_voices() >= 1, "the engine's own voice");
        t.stop();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!((t.engine_voices(), pl.voices()), (0, 0), "Stop ends every voice");
    }

    /// A hosted plugin (instrument or effect) that counts its resets.
    struct Counted(Arc<AtomicU32>);

    impl engine::HostedEffect for Counted {
        fn process_fx(&mut self, _rate: u32, _l: &mut [f32], _r: &mut [f32]) {}
        fn reset_fx(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    impl engine::Instrument for Counted {
        fn note_on(&mut self, _o: u32, _k: u8, _v: f32) {}
        fn note_off(&mut self, _o: u32, _k: u8) {}
        fn process(&mut self, _r: u32, _l: &mut [f32], _rr: &mut [f32]) {}
        fn reset(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// A start of playback (Play, a jump while playing) resets the hosted instruments, and the hosted effects only
    /// with "Reset plugins on transport" (spec: ui/settings-choices.md "Transport: Play truncated notes and Reset
    /// plugins"); Stop sound, and the end of the tails a Stop let ring, reset both.
    #[test]
    fn a_start_resets_hosted_effects_only_with_the_setting() {
        let (synth, fx) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let hosts: Instruments = Arc::new(Mutex::new(Hosts {
            inst: vec![(0, Arc::new(Mutex::new(Counted(synth.clone()))) as SharedInstrument)],
            fx: vec![(1, 0, Arc::new(Mutex::new(Counted(fx.clone()))) as SharedEffect)],
        }));
        let counts = || (synth.load(Ordering::Relaxed), fx.load(Ordering::Relaxed));
        reset_hosts(&hosts, false);
        assert_eq!(counts(), (1, 0), "off: the effect rings on");
        reset_hosts(&hosts, true);
        assert_eq!(counts(), (2, 1), "on: every hosted plugin");
        reset_instruments(&hosts);
        assert_eq!(counts(), (3, 2), "Stop");
    }

    /// The tails a Stop lets ring are over once the output has been quiet (below -96 dB) for `RING_QUIET`, a peak
    /// starting the wait again, or after `RING_MAX` whatever they do (spec: audio/transport.md "Stop").
    #[test]
    fn stopped_tails_ring_until_quiet() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut r = Ringing::new(t0);
        assert!(!r.over(0.2, at(10)), "a reverb's tail");
        assert!(!r.over(1e-6, at(20)), "quiet from here");
        assert!(!r.over(1e-6, at(20 + 2900)));
        assert!(!r.over(0.01, at(2950)), "an echo: the wait starts again");
        assert!(!r.over(0.0, at(3000)));
        assert!(!r.over(0.0, at(5900)));
        assert!(r.over(0.0, at(6000)), "quiet for {RING_QUIET:?}");
        let mut r = Ringing::new(t0);
        assert!(!r.over(0.5, at(29_990)));
        assert!(r.over(0.5, at(30_000)), "an endless feedback stops after {RING_MAX:?}");
    }

    #[test]
    fn stopping_a_builtin_reverb_rings_without_hosted_plugins() {
        let _sim = Sim::new();
        let (_, mut project) = looping_engine();
        project.mixer[0].slots[0] = Some(model::SlotPlugin {
            id: model::Id::NONE,
            name: "Fruity Reeverb 2".into(),
            state: engine::effects::reverb::Settings::default().to_state(),
        });
        let t = Transport::new(None);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        assert!(wait_for_device(|| t.seconds() >= 0.25 && t.has_master_signal()), "the reverb was fed");
        crate::device::sim::capture_audio(true);
        t.stop();
        commands_applied(&t);
        // Discard any samples captured before Stop was applied. Count the device's output frames instead of
        // sleeping for 200 ms, since a busy CI runner may schedule fewer callbacks during that interval.
        let _ = crate::device::sim::take_audio();
        let mut audio = Vec::new();
        let collected = wait_for_device(|| {
            audio.extend(crate::device::sim::take_audio());
            audio.len() >= 48_000 * 2 / 5
        });
        crate::device::sim::capture_audio(false);
        assert!(collected, "the simulated device continued after Stop");
        // Skip the queued playback and channel fade. The reverb should still sound on its own.
        let after_fade = audio.get(48_000 * 2 / 10..).expect("simulated output continued");
        assert!(after_fade.iter().any(|v| v.abs() > 1e-5), "built-in reverb rings after Stop");
    }

    #[test]
    fn long_builtin_echoes_extend_the_quiet_interval() {
        let t0 = Instant::now();
        let mut ringing = Ringing::new(t0);
        ringing.quiet_for = Duration::from_secs(8);
        assert!(!ringing.over(0.0, t0));
        assert!(!ringing.over(0.0, t0 + Duration::from_secs(7)));
        assert!(!ringing.over(0.2, t0 + Duration::from_secs(8)), "an echo restarts the wait");
        assert!(!ringing.over(0.0, t0 + Duration::from_secs(9)));
        assert!(ringing.over(0.0, t0 + Duration::from_secs(17)));
    }

    /// The same through the audio thread (needs an audio device: `cargo test -p session -- --ignored a_jump_resets`):
    /// Play and a jump while playing (a Stop and a Play, as the playlist ruler and the song position slider make it,
    /// or a Play while playing, as the piano roll's marker does) reset a hosted effect with "Reset plugins on
    /// transport" on, not with it off; pause and resume never do; Stop does either way.
    #[test]
    #[ignore]
    fn a_jump_resets_hosted_effects_only_with_the_setting() {
        use crate::prefs::RESET_PLUGINS_ON_TRANSPORT;
        let (_, project) = looping_engine();
        for on in [false, true] {
            let fx = Arc::new(AtomicU32::new(0));
            let t = Transport::new(None);
            t.settings().set_check(&RESET_PLUGINS_ON_TRANSPORT, on);
            t.set_effects(vec![(0, 0, Arc::new(Mutex::new(Counted(fx.clone()))) as SharedEffect)]);
            let resets = |n: u32| if on { n } else { 0 };
            t.play(&project, PlayMode::Pattern(1), 0.0);
            wait_for(|| t.seconds() > 0.0);
            assert!(t.playing() && t.take_error().is_none(), "playing");
            assert_eq!(fx.load(Ordering::Relaxed), resets(1), "Play, setting {on}");
            t.stop();
            t.play(&project, PlayMode::Pattern(1), 192.0);
            std::thread::sleep(Duration::from_millis(300));
            assert!(t.playing() && t.tick() >= 192.0, "jumped: {}", t.tick());
            assert_eq!(fx.load(Ordering::Relaxed), resets(2), "a jump, setting {on}");
            t.play(&project, PlayMode::Pattern(1), 96.0);
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(fx.load(Ordering::Relaxed), resets(3), "a Play while playing, setting {on}");
            t.pause();
            std::thread::sleep(Duration::from_millis(100));
            t.resume();
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(fx.load(Ordering::Relaxed), resets(3), "pause and resume, setting {on}");
            t.stop();
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(fx.load(Ordering::Relaxed), resets(3), "Stop lets the tail ring, setting {on}");
            // The effect is silent: it is reset once it has been quiet for `RING_QUIET`.
            let t0 = Instant::now();
            while fx.load(Ordering::Relaxed) == resets(3) && t0.elapsed() < RING_QUIET + Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(fx.load(Ordering::Relaxed), resets(3) + 1, "reset once quiet, setting {on}");
            assert!(t0.elapsed() + Duration::from_millis(250) >= RING_QUIET, "not before");
            // Stop sound, and a second Stop while tails ring, reset at once.
            t.play(&project, PlayMode::Pattern(1), 0.0);
            wait_for(|| t.seconds() > 0.0);
            t.silence();
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(fx.load(Ordering::Relaxed), resets(4) + 2, "Stop sound, setting {on}");
            t.play(&project, PlayMode::Pattern(1), 0.0);
            wait_for(|| t.seconds() > 0.0);
            t.stop();
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(fx.load(Ordering::Relaxed), resets(5) + 2, "ringing, setting {on}");
            t.stop();
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(fx.load(Ordering::Relaxed), resets(5) + 3, "a second Stop, setting {on}");
        }
    }

    /// A delay-like effect whose tail rings on after its input: Stop lets it ring (it is processed, its output heard
    /// on the monitor), Play with "Reset plugins on transport" off carries it on, and it is reset once quiet (needs an
    /// audio device: `cargo test -p session -- --ignored stop_lets`).
    #[test]
    #[ignore]
    fn stop_lets_effect_tails_ring() {
        use crate::prefs::RESET_PLUGINS_ON_TRANSPORT;
        struct Tail {
            level: f32,
            calls: Arc<AtomicU32>,
            resets: Arc<AtomicU32>,
        }
        impl engine::HostedEffect for Tail {
            fn process_fx(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
                self.calls.fetch_add(1, Ordering::Relaxed);
                let input = l.iter().chain(r.iter()).fold(0.0f32, |m, s| m.max(s.abs()));
                // Rings at 0.25 while fed, then falls by half every 50 ms or so.
                self.level = if input > 1e-3 { 0.25 } else { self.level * 0.5f32.powf(l.len() as f32 / 2400.0) };
                l.fill(self.level);
                r.fill(self.level);
            }
            fn reset_fx(&mut self) {
                self.level = 0.0;
                self.resets.fetch_add(1, Ordering::Relaxed);
            }
        }
        let (_, project) = looping_engine();
        let (calls, resets) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let fx = Arc::new(Mutex::new(Tail { level: 0.0, calls: calls.clone(), resets: resets.clone() }));
        let t = Transport::new(None);
        t.settings().set_check(&RESET_PLUGINS_ON_TRANSPORT, false);
        t.set_effects(vec![(0, 0, fx.clone() as SharedEffect)]);
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.3 && fx.lock().unwrap().level > 0.2);
        assert!(fx.lock().unwrap().level > 0.2, "fed");
        t.stop();
        std::thread::sleep(Duration::from_millis(40));
        let (c0, ringing) = (calls.load(Ordering::Relaxed), fx.lock().unwrap().level);
        std::thread::sleep(Duration::from_millis(100));
        assert!(calls.load(Ordering::Relaxed) > c0, "still processed after Stop");
        assert!(ringing > 0.0 && fx.lock().unwrap().level < ringing, "the tail falls: {ringing}");
        assert_eq!(resets.load(Ordering::Relaxed), 0, "not reset while it rings");
        assert_eq!((t.state(), t.tick()), (State::Stopped, 0.0), "rewound");
        // Play while it rings: the tail carries on (the setting is off), fed again by the pattern.
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.0);
        assert_eq!(resets.load(Ordering::Relaxed), 0, "Play with the setting off");
        t.stop();
        let t0 = Instant::now();
        while resets.load(Ordering::Relaxed) == 0 && t0.elapsed() < Duration::from_secs(8) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(resets.load(Ordering::Relaxed), 1, "reset once rung out");
        std::thread::sleep(Duration::from_millis(100));
        let c1 = calls.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(calls.load(Ordering::Relaxed), c1, "no longer processed");
        assert_eq!(t.streams(), 1, "the stream stays, silent");
    }

    /// A coalesced full `Cmd::Update` (P3) jumps ahead of an earlier `Cmd::LiveEdits` (e2) in `latest`: the stale
    /// live edits from before P3 must be ignored rather than clobbering P3, while later live edits (e4) still apply.
    #[test]
    fn coalesced_update_is_not_clobbered_by_stale_live_edits() {
        let (tx, rx) = mpsc::channel();
        let sent = Mutex::default();
        let latest = Arc::new(Mutex::new(None));
        let mut audio = Audio {
            shared: Arc::new(Shared::default()),
            latest: latest.clone(),
            applied_rev: 0,
            inst: Arc::new(Mutex::new(Hosts::default())),
            library: SampleLibrary::default(),
            prefetch: residency::Prefetch::default(),
            main: None,
            pre: None,
            preview_until: None,
            role: Role::Idle,
            parked: None,
            live_project: None,
            prepared: None,
            pend: 0,
            dirty: false,
            listen: false,
            listen_retry: false,
            closed: false,
            closing: None,
            held: None,
            rewind_at: None,
            lost: None,
            open_asio: None,
            device: OutputDevice::default(),
        };

        let mut p1 = crate::projects::test_project();
        p1.channels[0].volume = 0.5;
        let mut p2 = p1.clone();
        p2.channels[0].volume = 0.2; // live-editable level change -> Cmd::LiveEdits(rev=1, e2)
        let mut p3 = p1.clone();
        p3.tempo = Some(160.0); // structural change -> full Cmd::Update(rev=2) overwriting `latest`
        p3.channels[0].volume = 0.9;

        // Queue all three before the audio thread drains any commands (exact interleaving that raced).
        enqueue_update(&sent, &latest, &tx, &p1);
        enqueue_update(&sent, &latest, &tx, &p2);
        enqueue_update(&sent, &latest, &tx, &p3);

        while let Ok(cmd) = rx.try_recv() {
            audio.command(cmd);
        }
        let got = audio.live_project.as_ref().expect("P3 loaded");
        assert_eq!(got.tempo, Some(160.0));
        assert_eq!(got.channels[0].volume, 0.9, "P3 must not be clobbered by stale LiveEdits from P2");

        // Subsequent live edits based on P3 (rev=2) still apply normally.
        let mut p4 = p3.clone();
        p4.channels[0].volume = 0.75;
        enqueue_update(&sent, &latest, &tx, &p4);
        while let Ok(cmd) = rx.try_recv() {
            audio.command(cmd);
        }
        assert_eq!(audio.live_project.as_ref().unwrap().channels[0].volume, 0.75);
    }

    /// File Browser / clip audition (`preview_for`) routes through the unified Master Bus so toolbar meters,
    /// scope/analyzer tap, and Mixer Master track peaks respond without starting main transport.
    #[test]
    fn preview_feeds_master_monitor_without_moving_transport() {
        let _sim = Sim::new();
        let mut project = crate::projects::test_project();
        let ch = project.channels[0].index;
        project.patterns = vec![model::Pattern {
            number: 1,
            notes: (0..4).map(|i| model::Note { length: 24, key: 60, ..model::Note::step(ch, i * 24) }).collect(),
            ..Default::default()
        }];
        let t = Transport::new(None);
        t.preview_for(project, Some(Duration::from_millis(250)));
        let mut buf = [0.0f32; 512];
        // Peaks describe only the latest device block. The tap retains older audible blocks.
        let mut monitored = false;
        let mut preview_peak = 0.0f32;
        wait_for(|| {
            let (pl, pr) = t.take_peaks();
            preview_peak = preview_peak.max(t.take_preview_peak());
            monitored = (pl > 0.0 || pr > 0.0) && t.tap(&mut buf) > 0 && buf.iter().any(|v| v.abs() > 1e-4);
            monitored && preview_peak > 0.0
        });
        assert!(monitored, "Master monitor peaks must reflect preview audio");
        assert!(preview_peak > 0.0, "browser activity must use the delivered preview signal");
        let track_peaks = t.take_track_peaks();
        assert!(
            track_peaks.first().is_some_and(|p| p[0] > 0.0 || p[1] > 0.0),
            "Mixer Master track must reflect preview audio"
        );
        assert!(!t.playing(), "audition must not start main transport");
        assert_eq!(t.tick(), 0.0, "audition must not move main playhead");
    }

    #[test]
    fn master_telemetry_publishes_lock_free_without_delay() {
        use crate::device::MasterTap;
        let t = Transport::new(None);
        let tap = MasterBusTap(t.shared.clone());
        tap.on_block(&[0.5, -0.25, 0.5, -0.25], 2, 1, Instant::now());
        assert!(t.has_master_signal());
        let (pl, pr) = t.take_peaks();
        let (rl, rr) = t.rms_peaks();
        assert!((pl - 0.5).abs() < 1e-6 && (pr - 0.25).abs() < 1e-6);
        assert!((rl - 0.5).abs() < 1e-6 && (rr - 0.25).abs() < 1e-6);
        tap.on_block(&[0.0, 0.0, 0.0, 0.0], 2, 2, Instant::now());
        assert!(!t.has_master_signal());
        assert_eq!(t.take_peaks(), (0.0, 0.0));
        assert_eq!(t.rms_peaks(), (0.0, 0.0));
    }
}
