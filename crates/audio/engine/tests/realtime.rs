// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Regression tests for allocations on the audio rendering thread.
//!
//! The engine and all fixtures are constructed before measurement. The allocator
//! counts only calls made by the thread inside a measured section. Other test
//! threads and background workers do not affect the result. The main cases use
//! the single-threaded path. A separate case checks the rendering thread with
//! the worker pool enabled.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use engine::effects::{delay, reverb, soft_clipper};
use engine::{Engine, Instrument, PlayMode, SampleLibrary};
use engine::instrument::HostedEffect;
use model::{
    Arrangement, AutoPoint, Automation, Channel, ChannelKind, Clip, ClipSource, Id, MixerTrack,
    Note, Pattern, Project, SlotPlugin,
};

#[derive(Clone, Copy, Debug, Default)]
struct Counts {
    allocations: usize,
    reallocations: usize,
    deallocations: usize,
    bytes: usize,
}

thread_local! {
    static COUNTS: Cell<Option<Counts>> = const { Cell::new(None) };
}

fn record(update: impl FnOnce(&mut Counts)) {
    let _ = COUNTS.try_with(|cell| {
        if let Some(mut counts) = cell.get() {
            update(&mut counts);
            cell.set(Some(counts));
        }
    });
}

struct TrackingAllocator;

// SAFETY: Every operation delegates to System with the original pointer and layout.
// The thread-local counters never allocate and do not alter the allocation.
unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(|c| {
            c.allocations += 1;
            c.bytes += layout.size();
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(|c| {
            c.allocations += 1;
            c.bytes += layout.size();
        });
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record(|c| {
            c.reallocations += 1;
            c.bytes += new_size;
        });
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record(|c| c.deallocations += 1);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

struct StopCounting;

impl Drop for StopCounting {
    fn drop(&mut self) {
        COUNTS.with(|c| c.set(None));
    }
}

fn measure<T>(f: impl FnOnce() -> T) -> (T, Counts) {
    COUNTS.with(|c| {
        assert!(c.get().is_none(), "nested allocation measurement");
        c.set(Some(Counts::default()));
    });
    let guard = StopCounting;
    let result = f();
    let counts = COUNTS.with(|c| c.get().unwrap());
    drop(guard);
    (result, counts)
}

fn assert_realtime(phases: &[(&str, Counts)]) {
    let bad = phases
        .iter()
        .filter(|(_, c)| c.allocations + c.reallocations + c.deallocations != 0)
        .count();
    assert_eq!(bad, 0, "heap activity on the rendering thread: {phases:#?}");
}

fn channel(index: u16) -> Channel {
    Channel {
        id: Id::NONE,
        index,
        kind: if index < 10 {
            ChannelKind::Sampler
        } else {
            ChannelKind::Plugin
        },
        name: None,
        plugin: (index >= 10).then(|| "Realtime test instrument".into()),
        plugin_state: None,
        color: None,
        enabled: true,
        volume: 0.78125,
        pan: (f64::from(index % 3) - 1.0) * 0.2,
        pitch_cents: 0,
        mixer_track: 1 + index % 4,
        sample_path: None,
        layer_children: Vec::new(),
        envelopes: Default::default(),
        rack: Default::default(),
        misc: Default::default(),
        sound: Default::default(),
        lemon_icon: None,
    }
}

fn slot(name: &str, state: Vec<u8>) -> Option<SlotPlugin> {
    Some(SlotPlugin {
        id: Id::NONE,
        name: name.into(),
        state,
    })
}

fn project() -> Project {
    let mut mixer: Vec<_> = (0..5).map(MixerTrack::new).collect();
    let clipper = soft_clipper::Settings::default().to_state();
    let delay = delay::Settings::default().to_state();
    let reverb = reverb::Settings::default().to_state();
    for track in &mut mixer[1..] {
        track.slots[0] = slot("Fruity Soft Clipper", clipper.clone());
    }
    mixer[1].slots[1] = slot("Fruity Delay 3", delay);
    mixer[0].slots[0] = slot("Fruity Reeverb 2", reverb);

    let mut notes = Vec::new();
    for step in 0..64 {
        for ch in 0..12 {
            notes.push(Note {
                position: step * 12 + u32::from(ch % 4) * 2,
                length: 9,
                key: 48 + (ch * 3 + step as u16) % 24,
                velocity: 80 + (ch % 32) as u8,
                ..Note::step(ch, 0)
            });
        }
    }
    notes.sort_by_key(|n| n.position);
    Project {
        ppq: 96,
        tempo: Some(130.0),
        channels: (0..12).map(channel).collect(),
        mixer,
        patterns: vec![Pattern {
            number: 1,
            notes,
            ..Default::default()
        }],
        arrangements: vec![Arrangement {
            number: 1,
            clips: vec![Clip::new(0, 768, 0, ClipSource::Pattern(1))],
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// A bounded, allocation-free hosted instrument for exercising the engine's MIDI
/// path. Events are applied at their offsets within the next rendered block.
struct TestInstrument {
    held: [bool; 128],
    active: usize,
    events: [(u32, u8, bool); 256],
    n: usize,
    phase: f32,
}

impl TestInstrument {
    fn new() -> Self {
        Self {
            held: [false; 128],
            active: 0,
            events: [(0, 0, false); 256],
            n: 0,
            phase: 0.0,
        }
    }

    fn event(&mut self, offset: u32, key: u8, on: bool) {
        assert!(
            self.n < self.events.len(),
            "test instrument event capacity exceeded"
        );
        self.events[self.n] = (offset, key, on);
        self.n += 1;
    }
}

impl Instrument for TestInstrument {
    fn note_on(&mut self, offset: u32, key: u8, _velocity: f32) {
        self.event(offset, key, true);
    }

    fn note_off(&mut self, offset: u32, key: u8) {
        self.event(offset, key, false);
    }

    fn process(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        // Events are emitted in timestamp order by the engine.
        let mut next = 0;
        for (frame, (l, r)) in left.iter_mut().zip(right).enumerate() {
            while next < self.n && self.events[next].0 as usize <= frame {
                let (_, key, on) = self.events[next];
                let held = &mut self.held[usize::from(key)];
                if *held != on {
                    self.active = if on { self.active + 1 } else { self.active - 1 };
                    *held = on;
                }
                next += 1;
            }
            let value = if self.active != 0 {
                self.phase.sin() * 0.04
            } else {
                0.0
            };
            self.phase =
                (self.phase + 440.0 * std::f32::consts::TAU / rate as f32) % std::f32::consts::TAU;
            *l = value;
            *r = value;
        }
        self.n = 0;
    }

    fn extra_outputs(&self) -> usize {
        1
    }

    fn process_extra(&mut self, rate: u32, left: &mut [f32], right: &mut [f32], extra: &mut [f32]) {
        self.process(rate, left, right);
        let n = left.len();
        if extra.len() >= 2 * n {
            for (to, from) in extra[..n].iter_mut().zip(left) {
                *to = *from * 0.5;
            }
            for (to, from) in extra[n..2 * n].iter_mut().zip(right) {
                *to = *from * 0.5;
            }
        }
    }

    fn active(&self) -> bool {
        self.active != 0 || self.n != 0
    }
}

fn make_engine(p: &Project) -> Engine {
    let mut library = SampleLibrary::default();
    let mut engine = Engine::new(p, &mut library, 48_000, PlayMode::Song);
    engine.set_threads(None);
    for ch in 10..12 {
        engine.set_instrument(ch, Arc::new(Mutex::new(TestInstrument::new())));
    }
    assert_eq!(
        engine.report.effects_active, 6,
        "fixture must load all effects"
    );
    engine.set_looping(true);
    engine
}

fn render(engine: &mut Engine, output: &mut [f32], blocks: usize) -> f32 {
    let mut peak = 0.0_f32;
    for _ in 0..blocks {
        engine.process(output);
        for &sample in output.iter() {
            peak = peak.max(sample.abs());
        }
    }
    black_box(peak)
}

#[test]
fn allocator_probe_counts_only_the_measured_section() {
    let (_, counts) = measure(|| {
        let data = black_box(vec![1_u8; 64]);
        black_box(&data);
        drop(data);
    });
    assert!(
        counts.allocations > 0 && counts.deallocations > 0 && counts.bytes >= 64,
        "{counts:?}"
    );
}

#[test]
fn scheduled_song_and_transport_are_allocation_free() {
    let project = project();
    let mut engine = make_engine(&project);
    let mut out = [0.0_f32; 512];

    let (first_peak, first) = measure(|| render(&mut engine, &mut out, 1));
    // More than one pass covers overlapping notes, effect tails and a loop.
    let position = engine.position();
    let (peak, playing) = measure(|| render(&mut engine, &mut out, 800));
    assert!(
        engine.position() < position + 800 * 256,
        "the song must loop"
    );
    let (_, pause) = measure(|| engine.pause());
    let (_, fading) = measure(|| render(&mut engine, &mut out, 16));
    assert!(engine.held(), "pause must reach the held state");
    let (_, held) = measure(|| render(&mut engine, &mut out, 16));
    let (_, resume) = measure(|| engine.resume());
    let (resumed_peak, resumed) = measure(|| render(&mut engine, &mut out, 64));
    assert!(
        first_peak > 0.0 && peak > 0.0 && resumed_peak > 0.0,
        "fixture must produce audio"
    );
    assert_realtime(&[
        ("first callback", first),
        ("playing across notes and loop", playing),
        ("pause", pause),
        ("pause fade", fading),
        ("held with effect tails", held),
        ("resume", resume),
        ("resumed playback", resumed),
    ]);
}

#[test]
fn live_midi_events_and_rendering_are_allocation_free() {
    let project = project();
    let mut engine = make_engine(&project);
    engine.clear_schedule();
    engine.set_awake(true);
    let mut out = [0.0_f32; 512];
    let (_, initial) = measure(|| {
        engine.note_on_midi(10, 60, 100, 1);
        engine.note_on_midi(11, 67, 100, 2);
        engine.midi(10, [0xb1, 1, 64], 0.0);
        engine.note_on(0, 55, 100);
    });
    let (peak, playing) = measure(|| render(&mut engine, &mut out, 32));
    let (_, release) = measure(|| {
        engine.note_off(10, 60);
        engine.note_off(11, 67);
        engine.note_off(0, 55);
    });
    let (_, tail) = measure(|| render(&mut engine, &mut out, 32));
    assert!(peak > 0.0, "live notes must produce audio");
    assert_realtime(&[
        ("live note on", initial),
        ("live rendering", playing),
        ("live note off", release),
        ("live tail", tail),
    ]);
}

#[test]
fn parallel_graph_does_not_allocate_on_the_rendering_thread() {
    let project = project();
    let mut engine = make_engine(&project);
    engine.set_threads(Some(engine::parallel::Pool::new(2, None)));
    let mut out = [0.0_f32; 512];
    let (first_peak, first) = measure(|| render(&mut engine, &mut out, 1));
    let (peak, playing) = measure(|| render(&mut engine, &mut out, 96));
    assert!(
        first_peak > 0.0 && peak > 0.0,
        "parallel fixture must produce audio"
    );
    assert_realtime(&[
        ("first parallel callback", first),
        ("parallel rendering", playing),
    ]);
}

#[test]
fn automation_and_tempo_changes_are_allocation_free() {
    let mut project = project();
    for (index, targets, points) in [
        (
            12,
            vec![model::target::TEMPO],
            vec![AutoPoint::new(0.0, 0.25), AutoPoint::new(8.0, 0.35)],
        ),
        (
            13,
            vec![
                model::target::channel(0, model::target::CHANNEL_VOLUME),
                model::target::mixer(1, model::target::MIXER_VOLUME),
            ],
            vec![AutoPoint::new(0.0, 0.8), AutoPoint::new(8.0, 0.3)],
        ),
    ] {
        let mut automation_channel = channel(index);
        automation_channel.kind = ChannelKind::Automation;
        automation_channel.pan = -1.0;
        automation_channel.volume = 1.0;
        project.channels.push(automation_channel);
        project.automations.push(Automation {
            channel: index,
            targets,
            points,
            header: vec![0; 21],
            tail: Vec::new(),
            lfo: Default::default(),
        });
        project.arrangements[0]
            .clips
            .push(Clip::new(0, 768, index, ClipSource::Channel(index)));
    }
    let mut engine = make_engine(&project);
    let mut out = [0.0_f32; 512];
    let (first_peak, first) = measure(|| render(&mut engine, &mut out, 1));
    let first_tempo = engine.tempo();
    let (peak, automated) = measure(|| render(&mut engine, &mut out, 256));
    assert!(
        first_peak > 0.0 && peak > 0.0,
        "automated project must produce audio"
    );
    assert!(
        engine.tempo() > first_tempo,
        "tempo automation must change the clock"
    );
    assert_realtime(&[
        ("first automated callback", first),
        ("automated playback", automated),
    ]);
}

struct ParameterProbe(Arc<AtomicUsize>);

impl Instrument for ParameterProbe {
    fn note_on(&mut self, _offset: u32, _key: u8, _velocity: f32) {}

    fn note_off(&mut self, _offset: u32, _key: u8) {}

    fn process(&mut self, _rate: u32, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
    }

    fn param(&mut self, _offset: u32, index: u32, _value: f64) {
        if index == 79 {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[test]
fn dense_plugin_automation_is_allocation_free() {
    let mut project = project();
    let mut channel = channel(12);
    channel.kind = ChannelKind::Automation;
    channel.pan = -1.0;
    channel.volume = 1.0;
    project.channels.push(channel);
    project.automations.push(Automation {
        channel: 12,
        targets: (0..80)
            .map(|index| model::target::channel_param(10, index))
            .collect(),
        points: vec![AutoPoint::new(0.0, 0.1), AutoPoint::new(8.0, 0.9)],
        header: vec![0; 21],
        tail: Vec::new(),
        lfo: Default::default(),
    });
    project.arrangements[0]
        .clips
        .push(Clip::new(0, 768, 12, ClipSource::Channel(12)));
    let mut engine = make_engine(&project);
    let seen = Arc::new(AtomicUsize::new(0));
    engine.set_instrument(10, Arc::new(Mutex::new(ParameterProbe(seen.clone()))));
    let mut out = [0.0_f32; 512];
    let (_, first) = measure(|| render(&mut engine, &mut out, 1));
    let (_, automated) = measure(|| render(&mut engine, &mut out, 96));
    assert!(
        seen.load(Ordering::Relaxed) > 16,
        "dense parameter automation must reach the instrument"
    );
    assert_realtime(&[
        ("first dense automation callback", first),
        ("dense plugin automation", automated),
    ]);
}

struct KeyedEffect(Arc<AtomicBool>);

impl HostedEffect for KeyedEffect {
    fn process_fx(&mut self, _rate: u32, _left: &mut [f32], _right: &mut [f32]) {}

    fn process_fx_keyed(
        &mut self,
        _rate: u32,
        left: &mut [f32],
        right: &mut [f32],
        key: (&[f32], &[f32]),
    ) {
        if key.0.iter().any(|&sample| sample.abs() > 0.0001) {
            self.0.store(true, Ordering::Relaxed);
        }
        for (out, input) in left.iter_mut().zip(key.0) {
            *out += *input * 0.1;
        }
        for (out, input) in right.iter_mut().zip(key.1) {
            *out += *input * 0.1;
        }
    }
}

#[test]
fn extra_outputs_and_sidechain_are_allocation_free() {
    let mut project = project();
    // Track 2 feeds track 1 at zero level, making it a sidechain-only route.
    project.mixer[2].routes = vec![1];
    project.mixer[2].send_levels = vec![(1, 0.0)];
    for parallel in [false, true] {
        let mut engine = make_engine(&project);
        if parallel {
            engine.set_threads(Some(engine::parallel::Pool::new(2, None)));
        }
        let saw_key = Arc::new(AtomicBool::new(false));
        engine.set_effect(1, 2, Arc::new(Mutex::new(KeyedEffect(saw_key.clone()))));
        let mut out = [0.0_f32; 512];
        let (first_peak, first) = measure(|| render(&mut engine, &mut out, 1));
        // Change routing after the graph has already rendered. The next
        // callback must use the new graph and output buffers without growing.
        engine.set_effect_ports(1, 2, 0, 1);
        engine.set_channel_outputs(10, vec![2]);
        saw_key.store(false, Ordering::Relaxed);
        let (peak, playing) = measure(|| render(&mut engine, &mut out, 128));
        assert!(
            first_peak > 0.0 && peak > 0.0,
            "routed project must produce audio"
        );
        assert!(
            saw_key.load(Ordering::Relaxed),
            "extra output must reach the sidechain"
        );
        assert_realtime(&[
            ("first callback", first),
            ("sidechain and extra output playback", playing),
        ]);
    }
}

/// A hosted effect with a changing, bounded delay and a preallocated delay line.
struct DelayedEffect {
    delay: Arc<AtomicU32>,
    line: [[f32; 2]; 1025],
    write: usize,
}

impl HostedEffect for DelayedEffect {
    fn required_delay_fx(&self) -> u32 {
        1024
    }

    fn reported_delay_fx(&self) -> u32 {
        self.delay.load(Ordering::Relaxed)
    }

    fn reset_fx(&mut self) {
        self.line.fill([0.0; 2]);
        self.write = 0;
    }

    fn process_fx(&mut self, _rate: u32, left: &mut [f32], right: &mut [f32]) {
        let delay = self.reported_delay_fx() as usize;
        for (l, r) in left.iter_mut().zip(right) {
            self.line[self.write] = [*l, *r];
            let read = (self.write + self.line.len() - delay) % self.line.len();
            [*l, *r] = self.line[read];
            self.write = (self.write + 1) % self.line.len();
        }
    }
}

#[test]
fn delay_compensation_after_seek_and_latency_change_is_allocation_free() {
    let project = project();
    let mut engine = make_engine(&project);
    let delay = Arc::new(AtomicU32::new(96));
    engine.set_effect(
        1,
        2,
        Arc::new(Mutex::new(DelayedEffect {
            delay: delay.clone(),
            line: [[0.0; 2]; 1025],
            write: 0,
        })),
    );
    let mut out = [0.0_f32; 512];
    let (first_peak, first) = measure(|| render(&mut engine, &mut out, 1));
    let (peak, playing) = measure(|| render(&mut engine, &mut out, 32));
    delay.store(384, Ordering::Relaxed);
    let (_, changed) = measure(|| render(&mut engine, &mut out, 32));
    // Seeking is a transport operation. Measure the first callback after it.
    engine.seek_tick(96);
    let (_, sought) = measure(|| render(&mut engine, &mut out, 32));
    assert!(
        first_peak > 0.0 && peak > 0.0,
        "latency fixture must produce audio"
    );
    assert_realtime(&[
        ("first delayed callback", first),
        ("delayed playback", playing),
        ("changed latency", changed),
        ("after seek", sought),
    ]);
}

#[test]
fn live_seek_and_diagnostics_are_allocation_free() {
    let project = project();
    let mut engine = make_engine(&project);
    let mut out = [0.0_f32; 512];
    let (peak, playing) = measure(|| render(&mut engine, &mut out, 32));
    let (_, seeking) = measure(|| {
        engine.seek_tick(96);
        render(&mut engine, &mut out, 32)
    });
    let (snap, reading) = measure(|| engine.diagnostics());
    assert!(peak > 0.0, "fixture must produce audio");
    assert!(
        snap.ticks > 0,
        "live rendering must record diagnostic ticks"
    );
    assert_realtime(&[
        ("live playback with diagnostics", playing),
        ("live seek and resume", seeking),
        ("reading diagnostics snapshot", reading),
    ]);
}

#[test]
fn rt_primitives_and_saturation_are_allocation_free() {
    let mut scratch = engine::FixedCopyVec::<u64>::with_capacity(4);
    let ring = engine::RetireRing::<Vec<f32>>::new(2);
    let a = vec![1.0_f32; 64];
    let b = vec![2.0_f32; 64];
    let c = vec![3.0_f32; 64];

    let ((overflow_item, pushed_overflow), rt_ops) = measure(|| {
        for i in 0..4 {
            assert_eq!(scratch.try_push(i), Ok(()));
        }
        let pushed_overflow = scratch.try_push(99);
        assert!(ring.try_retire(a).is_ok());
        assert!(ring.try_retire(b).is_ok());
        // Saturated ring must return `c` back to the caller without dropping it on the RT path.
        let overflow_item = ring.try_retire(c);
        (overflow_item, pushed_overflow)
    });

    assert_eq!(pushed_overflow, Err(99));
    assert_eq!(scratch.overflows(), 1);
    assert!(overflow_item.is_err());
    assert_eq!(ring.overflows(), 1);
    assert_realtime(&[("fixed scratch and retire ring saturation", rt_ops)]);

    // Cleanup happens off the measured audio path.
    drop(overflow_item);
    assert_eq!(ring.drain_on_control(), 2);
}
