// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Reproducible, headless arrangement benchmark.
//!
//! Run with `cargo bench --locked -p engine --bench arrangement`. The default
//! runs 30 seconds of audio in each of the serial and two-worker modes.
//! Set HAZE_BENCH_PROFILE to small, large (default), or stress, and
//! HAZE_BENCH_SECONDS=600 for a ten-minute simulated playback. The optional
//! HAZE_BENCH_WORKERS, HAZE_BENCH_RATE and HAZE_BENCH_BLOCK select the pool,
//! sample rate and block size in frames. HAZE_BENCH_EDITS=0 disables
//! the periodic fader and structural edits. HAZE_BENCH_REALTIME=1 paces playback
//! against the wall clock and reports missed deadlines. Times include engine processing
//! only, with edit and build costs reported separately.
//! HAZE_BENCH_SAMPLES, HAZE_BENCH_SYNTH, HAZE_BENCH_FX and
//! HAZE_BENCH_AUTOMATION accept 0 to isolate components. HAZE_BENCH_PITCH
//! accepts varying (default), unity or octave for the sampler notes.
//!
//! The allocation counters cover the entire process while a block renders,
//! including pool workers. Device/driver scheduling is deliberately excluded.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs;
use std::hint::black_box;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use engine::effects::{delay, reverb, soft_clipper};
use engine::instrument::SharedInstrument;
use engine::parallel::Pool;
use engine::{Engine, HostedEffect, Instrument, PlayMode, SampleLibrary, SharedEffect};
use model::{
    AutoPoint, Automation, Channel, ChannelKind, Clip, ClipSource, Id, MixerTrack, Note, Pattern,
    Project, SlotPlugin,
};

struct TrackingAllocator;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCS: AtomicU64 = AtomicU64::new(0);
static REALLOCS: AtomicU64 = AtomicU64::new(0);
static DEALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

// SAFETY: All allocations are passed unchanged to the system allocator. The
// counters use only atomics and do not allocate.
unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
            BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            REALLOCS.fetch_add(1, Ordering::Relaxed);
            BYTES.fetch_add(size as u64, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNTING.load(Ordering::Relaxed) {
            DEALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) };
    }
}

#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

struct Samples(PathBuf);

impl Samples {
    fn new(rate: u32) -> io::Result<Self> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "haze-arrangement-bench-{}-{now}",
            std::process::id()
        ));
        fs::create_dir(&dir)?;
        let samples = Self(dir);
        for i in 0..8 {
            write_sample(&samples.path(i), rate, i)?;
        }
        Ok(samples)
    }

    fn path(&self, i: usize) -> PathBuf {
        self.0.join(format!("sample-{i}.wav"))
    }
}

impl Drop for Samples {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// A distinct, deterministic 120 ms stereo PCM sample for each sampler channel.
fn write_sample(path: &Path, rate: u32, index: usize) -> io::Result<()> {
    let frames = (rate as f64 * 0.12) as usize;
    let size = (frames * 4) as u32;
    let mut file = BufWriter::new(fs::File::create(path)?);
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + size).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16_u32.to_le_bytes())?;
    file.write_all(&1_u16.to_le_bytes())?;
    file.write_all(&2_u16.to_le_bytes())?;
    file.write_all(&rate.to_le_bytes())?;
    file.write_all(&(rate * 4).to_le_bytes())?;
    file.write_all(&4_u16.to_le_bytes())?;
    file.write_all(&16_u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&size.to_le_bytes())?;
    for frame in 0..frames {
        let t = frame as f64 / f64::from(rate);
        let env = (1.0 - t / 0.12).max(0.0);
        for detune in [1.0, 1.003] {
            let phase = std::f64::consts::TAU * (110.0 + index as f64 * 23.0) * detune * t;
            let value = ((phase.sin() + 0.2 * (phase * 2.0).sin()) * env * 12_000.0) as i16;
            file.write_all(&value.to_le_bytes())?;
        }
    }
    file.flush()
}

fn channel(index: u16, kind: ChannelKind, samples: &Samples) -> Channel {
    Channel {
        id: Id::NONE,
        index,
        kind,
        name: None,
        plugin: (kind == ChannelKind::Plugin).then(|| "Benchmark synthesizer".into()),
        plugin_state: None,
        color: None,
        enabled: true,
        volume: 0.65,
        pan: (f64::from(index % 3) - 1.0) * 0.15,
        pitch_cents: 0,
        mixer_track: 1 + index % 4,
        sample_path: (kind == ChannelKind::Sampler).then(|| {
            samples
                .path(usize::from(index))
                .to_string_lossy()
                .into_owned()
        }),
        layer_children: Vec::new(),
        envelopes: Default::default(),
        rack: Default::default(),
        misc: Default::default(),
        sound: Default::default(),
        lemon_icon: None,
    }
}

#[derive(Clone, Copy)]
struct Size {
    clips: usize,
    notes: usize,
    autos: usize,
}

fn project(config: &Config, samples: &Samples) -> Project {
    let size = config.size;
    let mut channels = Vec::new();
    for i in 0..8 {
        channels.push(channel(i, ChannelKind::Sampler, samples));
    }
    for i in 8..10 {
        channels.push(channel(i, ChannelKind::Plugin, samples));
    }
    for i in 0..if config.automation { size.autos } else { 0 } {
        channels.push(channel((10 + i) as u16, ChannelKind::Automation, samples));
    }
    let mut mixer: Vec<_> = (0..5).map(MixerTrack::new).collect();
    for track in &mut mixer[1..] {
        track.slots[0] = Some(SlotPlugin {
            id: Id::NONE,
            name: "Fruity Soft Clipper".into(),
            state: soft_clipper::Settings::default().to_state(),
        });
    }
    mixer[1].slots[1] = Some(SlotPlugin {
        id: Id::NONE,
        name: "Fruity Delay 3".into(),
        state: delay::Settings::default().to_state(),
    });
    mixer[0].slots[0] = Some(SlotPlugin {
        id: Id::NONE,
        name: "Fruity Reeverb 2".into(),
        state: reverb::Settings::default().to_state(),
    });
    // Track 2, slot 1 hosts a fixed-latency effect attached after construction.
    mixer[2].slots[1] = Some(SlotPlugin {
        id: Id::NONE,
        name: "Benchmark delay".into(),
        state: Vec::new(),
    });

    let mut notes = Vec::new();
    for i in 0..size.notes {
        let position = (i / 4) as u32;
        let channel = (i % 10) as u16;
        if (channel < 8 && !config.samples) || (channel >= 8 && !config.synth) {
            continue;
        }
        let key = if channel < 8 {
            match config.pitch {
                Pitch::Unity => 60,
                Pitch::Octave => 48,
                Pitch::Varying => 48 + (i % 24) as u16,
            }
        } else {
            48 + (i % 24) as u16
        };
        notes.push(Note {
            key,
            length: 6,
            velocity: 75 + (i % 25) as u8,
            ..Note::step(channel, position)
        });
    }
    let length = size.notes.div_ceil(4).max(8) as u32;
    let mut clips = Vec::with_capacity(size.clips + size.autos);
    for i in 0..size.clips {
        clips.push(Clip::new(
            i as u32 * length,
            length,
            0,
            ClipSource::Pattern(1),
        ));
    }
    let end = size.clips as u32 * length;
    let autos = if config.automation { size.autos } else { 0 };
    let mut automations = Vec::with_capacity(autos);
    for i in 0..autos {
        let ch = (10 + i) as u16;
        let mut a = Automation {
            channel: ch,
            targets: vec![
                model::target::channel_param(8 + (i % 2) as u16, (i / 2) as u16),
                model::target::mixer(1 + (i % 4) as u16, model::target::MIXER_VOLUME),
            ],
            points: vec![
                AutoPoint::new(0.0, 0.2 + (i % 5) as f64 * 0.1),
                AutoPoint::new(f64::from(end) / 96.0, 0.8),
            ],
            header: vec![0; 21],
            tail: Vec::new(),
            lfo: Default::default(),
        };
        // Stagger short clips among long overlapping curves.
        let start = if i % 4 == 0 {
            (i as u32 * 96) % end.max(1)
        } else {
            0
        };
        let len = if start == 0 {
            end
        } else {
            (end - start).min(768)
        };
        a.points[1].beat = f64::from(len) / 96.0;
        automations.push(a);
        clips.push(Clip::new(start, len, 1 + i as u16, ClipSource::Channel(ch)));
    }
    Project {
        ppq: 96,
        tempo: Some(120.0),
        channels,
        mixer,
        patterns: vec![Pattern {
            number: 1,
            notes,
            length: Some(length),
            ..Default::default()
        }],
        arrangements: vec![model::Arrangement {
            number: 1,
            clips,
            ..Default::default()
        }],
        automations,
        ..Default::default()
    }
}

#[derive(Clone, Copy)]
struct Event {
    offset: u32,
    order: usize,
    kind: u8,
    index: u32,
    value: f32,
}

impl Event {
    const EMPTY: Self = Self {
        offset: 0,
        order: 0,
        kind: 0,
        index: 0,
        value: 0.0,
    };
}

/// A bounded hosted generator with sample-offset note and parameter events.
/// Its cost is intentionally independent of any installed third-party plugin.
struct Synth {
    events: [Event; 4096],
    count: usize,
    levels: [f32; 128],
    phases: [f32; 128],
    increments: [f32; 128],
    frequencies: [f32; 128],
    sine: [f32; 2048],
    active: [u8; 128],
    active_index: [u8; 128],
    active_count: usize,
    params: [f32; 128],
}

impl Synth {
    fn new() -> Self {
        Self {
            events: [Event::EMPTY; 4096],
            count: 0,
            levels: [0.0; 128],
            phases: [0.0; 128],
            increments: [0.0; 128],
            frequencies: std::array::from_fn(|k| 440.0 * 2.0_f32.powf((k as f32 - 69.0) / 12.0)),
            sine: std::array::from_fn(|i| (std::f32::consts::TAU * i as f32 / 2048.0).sin()),
            active: [0; 128],
            active_index: [u8::MAX; 128],
            active_count: 0,
            params: [0.5; 128],
        }
    }

    fn event(&mut self, offset: u32, kind: u8, index: u32, value: f32) {
        assert!(
            self.count < self.events.len(),
            "benchmark event capacity exceeded"
        );
        self.events[self.count] = Event {
            offset,
            order: self.count,
            kind,
            index,
            value,
        };
        self.count += 1;
    }

    fn apply(&mut self, event: Event, rate: u32) {
        let k = event.index as usize;
        if k >= 128 {
            return;
        }
        match event.kind {
            0 => {
                if self.active_index[k] == u8::MAX {
                    self.active[self.active_count] = k as u8;
                    self.active_index[k] = self.active_count as u8;
                    self.active_count += 1;
                }
                self.levels[k] = event.value;
                self.phases[k] = 0.0;
                self.increments[k] = self.frequencies[k] * 2048.0 / rate as f32;
            }
            1 => {
                let at = self.active_index[k];
                if at != u8::MAX {
                    self.active_count -= 1;
                    let last = self.active[self.active_count];
                    self.active[at as usize] = last;
                    self.active_index[last as usize] = at;
                    self.active_index[k] = u8::MAX;
                }
                self.levels[k] = 0.0;
            }
            _ => self.params[k] = event.value,
        }
    }
}

impl Instrument for Synth {
    fn note_on(&mut self, offset: u32, key: u8, velocity: f32) {
        self.event(offset, 0, u32::from(key), velocity);
    }

    fn note_off(&mut self, offset: u32, key: u8) {
        self.event(offset, 1, u32::from(key), 0.0);
    }

    fn param(&mut self, offset: u32, index: u32, value: f64) {
        self.event(offset, 2, index, value as f32);
    }

    fn param_range(&self, index: usize) -> Option<(f64, f64)> {
        (index < 128).then_some((0.0, 1.0))
    }

    fn process(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        self.events[..self.count].sort_unstable_by_key(|event| (event.offset, event.order));
        let mut next = 0;
        for (frame, (l, r)) in left.iter_mut().zip(right).enumerate() {
            while next < self.count && self.events[next].offset as usize <= frame {
                self.apply(self.events[next], rate);
                next += 1;
            }
            let mut value = 0.0;
            for &key in &self.active[..self.active_count] {
                let key = usize::from(key);
                let phase = self.phases[key];
                let i = phase as usize;
                let fraction = phase - i as f32;
                let sample = self.sine[i] + (self.sine[(i + 1) & 2047] - self.sine[i]) * fraction;
                value += sample * self.levels[key];
                let next_phase = phase + self.increments[key];
                self.phases[key] = if next_phase >= 2048.0 {
                    next_phase % 2048.0
                } else {
                    next_phase
                };
            }
            *l = value * (0.025 + 0.025 * self.params[0]);
            *r = *l;
        }
        assert_eq!(next, self.count, "event offset outside rendered tick");
        self.count = 0;
    }
}

/// A real fixed-delay hosted effect to exercise delay compensation.
struct Delay {
    left: [f32; 32],
    right: [f32; 32],
    at: usize,
}

impl Delay {
    fn new() -> Self {
        Self {
            left: [0.0; 32],
            right: [0.0; 32],
            at: 0,
        }
    }
}

impl HostedEffect for Delay {
    fn reported_delay_fx(&self) -> u32 {
        32
    }

    fn process_fx(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right) {
            std::mem::swap(l, &mut self.left[self.at]);
            std::mem::swap(r, &mut self.right[self.at]);
            self.at = (self.at + 1) % 32;
        }
    }
}

fn build(
    project: &Project,
    library: &mut SampleLibrary,
    config: &Config,
    pool: Option<Arc<Pool>>,
    instruments: &[(usize, SharedInstrument)],
    effect: &SharedEffect,
) -> Engine {
    let mut engine =
        Engine::with_instruments(project, library, config.rate, PlayMode::Song, instruments);
    engine.set_threads(pool);
    engine.set_effect(2, 1, Arc::clone(effect));
    engine.set_effects(config.fx, config.fx);
    engine.set_looping(true);
    assert!(
        engine.report.effects_active >= 6,
        "built-in effects were not loaded"
    );
    engine
}

struct Timings {
    values: Vec<u64>,
    total_ns: u128,
}

impl Timings {
    fn new(capacity: usize) -> Self {
        Self {
            values: Vec::with_capacity(capacity),
            total_ns: 0,
        }
    }

    fn add(&mut self, ns: u64) {
        self.values.push(ns);
        self.total_ns += u128::from(ns);
    }

    fn summary(&mut self) -> String {
        if self.values.is_empty() {
            return "count=0".into();
        }
        self.values.sort_unstable();
        let n = self.values.len();
        let percentile = |p: usize| self.values[(n.saturating_sub(1) * p).div_ceil(100)];
        format!(
            "count={n} total_ms={:.3} p50_us={:.3} p95_us={:.3} p99_us={:.3} p999_us={:.3} max_us={:.3}",
            self.total_ns as f64 / 1e6,
            percentile(50) as f64 / 1e3,
            percentile(95) as f64 / 1e3,
            percentile(99) as f64 / 1e3,
            self.values[(n.saturating_sub(1) * 999).div_ceil(1000)] as f64 / 1e3,
            self.values[n - 1] as f64 / 1e3
        )
    }
}

fn peak_rss_kib() -> u64 {
    fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|line| {
                line.strip_prefix("VmHWM:")
                    .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
            })
        })
        .unwrap_or(0)
}

#[derive(Clone, Copy, Debug)]
enum Pitch {
    Varying,
    Unity,
    Octave,
}

struct Config {
    size: Size,
    seconds: u64,
    rate: u32,
    block: usize,
    workers: usize,
    edits: bool,
    realtime: bool,
    samples: bool,
    synth: bool,
    fx: bool,
    automation: bool,
    pitch: Pitch,
}

fn env_num(name: &str, default: u64, min: u64, max: u64) -> u64 {
    match std::env::var(name) {
        Ok(value) => value
            .parse::<u64>()
            .ok()
            .filter(|v| (min..=max).contains(v))
            .unwrap_or_else(|| {
                panic!("{name} must be an integer between {min} and {max}");
            }),
        Err(_) => default,
    }
}

impl Config {
    fn from_env() -> Self {
        let size = match std::env::var("HAZE_BENCH_PROFILE")
            .as_deref()
            .unwrap_or("large")
        {
            "small" => Size {
                clips: 128,
                notes: 32,
                autos: 8,
            },
            "large" => Size {
                clips: 1000,
                notes: 32,
                autos: 64,
            },
            "stress" => Size {
                clips: 10_000,
                notes: 32,
                autos: 256,
            },
            _ => panic!("HAZE_BENCH_PROFILE must be small, large, or stress"),
        };
        let samples = env_num("HAZE_BENCH_SAMPLES", 1, 0, 1) != 0;
        let synth = env_num("HAZE_BENCH_SYNTH", 1, 0, 1) != 0;
        assert!(
            samples || synth,
            "at least one of HAZE_BENCH_SAMPLES and HAZE_BENCH_SYNTH must be enabled"
        );
        let pitch = match std::env::var("HAZE_BENCH_PITCH")
            .as_deref()
            .unwrap_or("varying")
        {
            "varying" => Pitch::Varying,
            "unity" => Pitch::Unity,
            "octave" => Pitch::Octave,
            _ => panic!("HAZE_BENCH_PITCH must be varying, unity, or octave"),
        };
        Self {
            size,
            seconds: env_num("HAZE_BENCH_SECONDS", 30, 1, 3600),
            rate: env_num("HAZE_BENCH_RATE", 48_000, 8_000, 192_000) as u32,
            block: env_num("HAZE_BENCH_BLOCK", 256, 16, 8192) as usize,
            workers: env_num("HAZE_BENCH_WORKERS", 2, 0, 32) as usize,
            edits: env_num("HAZE_BENCH_EDITS", 1, 0, 1) != 0,
            realtime: env_num("HAZE_BENCH_REALTIME", 0, 0, 1) != 0,
            samples,
            synth,
            fx: env_num("HAZE_BENCH_FX", 1, 0, 1) != 0,
            automation: env_num("HAZE_BENCH_AUTOMATION", 1, 0, 1) != 0,
            pitch,
        }
    }
}

fn run(config: &Config, initial: &Project, workers: usize) -> f64 {
    let mut project = initial.clone();
    let mut sent = project.clone();
    let mut library = SampleLibrary::default();
    let instruments: Vec<(usize, SharedInstrument)> = (8..10)
        .map(|index| {
            (
                index,
                Arc::new(Mutex::new(Synth::new())) as SharedInstrument,
            )
        })
        .collect();
    let effect: SharedEffect = Arc::new(Mutex::new(Delay::new()));
    let pool = (workers > 0).then(|| Pool::new(workers, None));
    let start = Instant::now();
    let mut engine = build(
        &project,
        &mut library,
        config,
        pool.clone(),
        &instruments,
        &effect,
    );
    let build_ms = start.elapsed().as_secs_f64() * 1000.0;

    let total_frames = config.seconds * u64::from(config.rate);
    let blocks = total_frames.div_ceil(config.block as u64) as usize;
    let mut output = vec![0.0; config.block * 2];
    let mut render = Timings::new(blocks);
    let mut live = Timings::new((config.seconds * 4 + 1) as usize);
    let mut rebuild = Timings::new((config.seconds / 5 + 1) as usize);
    let mut handoff = Timings::new((config.seconds / 5 + 1) as usize);
    let mut frames = 0_u64;
    let mut next_edit = u64::from(config.rate) / 4;
    let mut next_rebuild = u64::from(config.rate) * 5;
    let mut edit_number = 0_u64;
    let mut over_budget = 0_u64;
    let mut missed_deadlines = 0_u64;
    let mut energy = 0.0_f64;
    let wall = Instant::now();
    while frames < total_frames {
        let n = (total_frames - frames).min(config.block as u64) as usize;
        // No fixture construction or result reporting is counted as rendering.
        COUNTING.store(true, Ordering::SeqCst);
        let start = Instant::now();
        engine.process(black_box(&mut output[..2 * n]));
        let elapsed = start.elapsed();
        COUNTING.store(false, Ordering::SeqCst);
        let ns = elapsed.as_nanos() as u64;
        render.add(ns);
        if u128::from(ns) * u128::from(config.rate) > n as u128 * 1_000_000_000 {
            over_budget += 1;
        }
        for sample in &output[..2 * n] {
            energy += f64::from(*sample).powi(2);
        }
        frames += n as u64;

        if config.edits && frames >= next_edit {
            edit_number += 1;
            project.mixer[1].volume = Some(if edit_number.is_multiple_of(2) {
                0.75
            } else {
                0.79
            });
            let start = Instant::now();
            let edits = engine::live_edits(&mut sent, &project).expect("fader edit must stay live");
            for edit in edits {
                engine.apply_edit(edit);
            }
            live.add(start.elapsed().as_nanos() as u64);
            next_edit += u64::from(config.rate) / 4;
        }
        if config.edits && frames >= next_rebuild {
            // A pattern change forces a structural rebuild, as in the session.
            let note = &mut project.patterns[0].notes[0];
            note.velocity = if note.velocity == 75 { 76 } else { 75 };
            assert!(
                engine::live_edits(&mut sent, &project).is_none(),
                "note edit must rebuild"
            );
            let start = Instant::now();
            sent = project.clone();
            let mut new = build(
                &project,
                &mut library,
                config,
                pool.clone(),
                &instruments,
                &effect,
            );
            rebuild.add(start.elapsed().as_nanos() as u64);
            let start = Instant::now();
            new.continue_from(&mut engine);
            std::mem::swap(&mut engine, &mut new);
            drop(new);
            handoff.add(start.elapsed().as_nanos() as u64);
            next_rebuild += u64::from(config.rate) * 5;
        }
        if config.realtime {
            let deadline =
                wall + std::time::Duration::from_secs_f64(frames as f64 / f64::from(config.rate));
            if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
                std::thread::sleep(wait);
            } else {
                missed_deadlines += 1;
            }
        }
    }
    let wall_secs = wall.elapsed().as_secs_f64();
    assert!(
        energy.is_finite() && energy > 0.0,
        "fixture did not produce finite audio"
    );
    println!(
        "mode={} rate={} block={} audio_s={} clips={} notes_expanded={} automation_clips={} samples={} synth={} fx={} automation={} pitch={:?} edits={} realtime={} build_ms={:.3} wall_s={:.3} energy={:.9} over_block_budget={} wall_deadline_misses={} allocs={} reallocs={} deallocs={} allocated_bytes={} process_peak_rss_kib={}",
        if workers == 0 {
            "serial".into()
        } else {
            format!("pool-{workers}")
        },
        config.rate,
        config.block,
        config.seconds,
        config.size.clips,
        config.size.clips * initial.patterns[0].notes.len(),
        initial.automations.len(),
        config.samples,
        config.synth,
        config.fx,
        config.automation,
        config.pitch,
        config.edits,
        config.realtime,
        build_ms,
        wall_secs,
        black_box(energy),
        over_budget,
        missed_deadlines,
        ALLOCS.swap(0, Ordering::Relaxed),
        REALLOCS.swap(0, Ordering::Relaxed),
        DEALLOCS.swap(0, Ordering::Relaxed),
        BYTES.swap(0, Ordering::Relaxed),
        peak_rss_kib()
    );
    println!("render {}", render.summary());
    println!("live_edit {}", live.summary());
    println!("structural_build {}", rebuild.summary());
    println!("structural_handoff {}", handoff.summary());
    energy
}

fn main() -> io::Result<()> {
    let config = Config::from_env();
    let samples = Samples::new(config.rate)?;
    let project = project(&config, &samples);
    engine::parallel::configure(true, true);
    engine::parallel::configure_auto(false);
    let serial = run(&config, &project, 0);
    if config.workers > 0 {
        let parallel = run(&config, &project, config.workers);
        let relative = (serial - parallel).abs() / serial.max(parallel);
        assert!(
            relative < 0.01,
            "serial/pool energy differs by {relative:.6}"
        );
        println!("serial_pool_energy_relative_difference={relative:.9}");
    }
    Ok(())
}
