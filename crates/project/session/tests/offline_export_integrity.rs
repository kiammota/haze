// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! End-to-end offline renders. No audio device, window or external plugin is opened.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use engine::effects::{delay, reverb};
use engine::{HostedEffect, Instrument, PlayMode, SharedEffect, SharedInstrument};
use model::{ChannelKind, Id, MixerTrack, Note, Pattern, Project, SlotPlugin};
use session::export::{self, Job, Options, Tail};
use session::transport::{Export, Transport};

const RATE: u32 = 48_000;
const END_TICK: u64 = 24;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "haze-offline-export-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create test directory: {error}"),
            }
        }
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn project(hosted: bool, parallel: bool) -> Project {
    let count = if parallel { 2 } else { 1 };
    let channels = (0..count)
        .map(|i| {
            let mut channel = session::projects::sampler_channel(i, "Source", i + 1);
            if hosted {
                channel.kind = ChannelKind::Plugin;
            }
            channel
        })
        .collect();
    Project {
        ppq: 96,
        tempo: Some(120.0),
        channels,
        mixer: (0..=count).map(MixerTrack::new).collect(),
        patterns: vec![Pattern {
            number: 1,
            notes: (0..count)
                .map(|i| Note {
                    length: END_TICK as u32,
                    key: 60,
                    ..Note::step(i, 0)
                })
                .collect(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn job(path: &Path, tail: Tail) -> Job {
    Job {
        options: Options {
            tail,
            markers: false,
            loops: false,
            ..Default::default()
        },
        folder: path.parent().unwrap().to_path_buf(),
        name: path.file_stem().unwrap().to_str().unwrap().to_owned(),
        span: Some((0, END_TICK)),
        markers: Vec::new(),
        loop_frames: None,
        tempo: (0.0, 0.0),
        track_names: Vec::new(),
        tracks: Vec::new(),
        stems: Vec::new(),
    }
}

fn render_job(project: &Project, transport: &Transport, job: Job) -> Vec<PathBuf> {
    let targets = job.targets();
    transport.export(project, PlayMode::Pattern(1), RATE, job);
    let start = Instant::now();
    loop {
        match transport.export_status() {
            Export::Done(result) => {
                let (_, files) = result.expect("offline export");
                assert_eq!(files, targets);
                return files;
            }
            _ if start.elapsed() > Duration::from_secs(30) => {
                transport.abort_export();
                panic!("offline export timed out");
            }
            _ => std::thread::sleep(Duration::from_millis(2)),
        }
    }
}

fn render(project: &Project, transport: &Transport, path: &Path, tail: Tail) -> Vec<f32> {
    render_job(project, transport, job(path, tail));
    read_float_wav(path)
}

fn read_float_wav(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let mut offset = 12;
    let mut format = None;
    let mut data = None;
    while offset + 8 <= bytes.len() {
        let name = &bytes[offset..offset + 4];
        let len = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let start = offset + 8;
        let end = start.checked_add(len).unwrap();
        assert!(end <= bytes.len());
        match name {
            b"fmt " => format = Some(&bytes[start..end]),
            b"data" => data = Some(&bytes[start..end]),
            _ => {}
        }
        offset = end + len % 2;
    }
    let format = format.unwrap();
    assert_eq!(u16::from_le_bytes(format[0..2].try_into().unwrap()), 3);
    assert_eq!(u16::from_le_bytes(format[2..4].try_into().unwrap()), 2);
    assert_eq!(u32::from_le_bytes(format[4..8].try_into().unwrap()), RATE);
    assert_eq!(u16::from_le_bytes(format[14..16].try_into().unwrap()), 32);
    let data = data.unwrap();
    assert!(data.len().is_multiple_of(8));
    data.as_chunks::<4>()
        .0
        .iter()
        .map(|sample| f32::from_le_bytes(*sample))
        .collect()
}

/// A deterministic hosted generator which emits sound only in offline mode.
struct OfflineTone {
    offline: bool,
    seen: Arc<AtomicBool>,
    held: bool,
    on: Option<u32>,
    off: Option<u32>,
}

impl OfflineTone {
    fn new(seen: Arc<AtomicBool>) -> Self {
        Self {
            offline: false,
            seen,
            held: false,
            on: None,
            off: None,
        }
    }
}

impl Instrument for OfflineTone {
    fn set_render_offline(&mut self, offline: bool) {
        self.offline = offline;
        if offline {
            self.seen.store(true, Ordering::Release);
        }
    }

    fn note_on(&mut self, offset: u32, _key: u8, _velocity: f32) {
        self.on = Some(offset);
    }

    fn note_off(&mut self, offset: u32, _key: u8) {
        self.off = Some(offset);
    }

    fn process(&mut self, _rate: u32, left: &mut [f32], right: &mut [f32]) {
        for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
            if self.on == Some(i as u32) {
                self.held = true;
            }
            if self.off == Some(i as u32) {
                self.held = false;
            }
            let sample = if self.offline && self.held { 0.15 } else { 0.0 };
            (*l, *r) = (sample, sample * 0.75);
        }
        self.on = None;
        self.off = None;
    }
}

/// A lookahead effect with a real delay line and an accurately reported latency.
struct Lookahead {
    line: VecDeque<[f32; 2]>,
    frames: usize,
    offline: bool,
    seen: Arc<AtomicBool>,
}

impl Lookahead {
    fn new(frames: usize, seen: Arc<AtomicBool>) -> Self {
        Self {
            line: vec![[0.0; 2]; frames].into(),
            frames,
            offline: false,
            seen,
        }
    }
}

impl HostedEffect for Lookahead {
    fn set_render_offline_fx(&mut self, offline: bool) {
        self.offline = offline;
        if offline {
            self.seen.store(true, Ordering::Release);
        }
    }

    fn process_fx(&mut self, _rate: u32, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right) {
            let input = if self.offline {
                [*l * 0.5, *r * 0.5]
            } else {
                [0.0; 2]
            };
            self.line.push_back(input);
            [*l, *r] = self.line.pop_front().unwrap();
        }
    }

    fn reported_delay_fx(&self) -> u32 {
        self.frames as u32
    }

    fn reset_fx(&mut self) {
        self.line = vec![[0.0; 2]; self.frames].into();
    }
}

fn render_hosted(path: &Path, latency: usize) -> Vec<f32> {
    let project = project(true, true);
    let instrument_seen = Arc::new(AtomicBool::new(false));
    let effect_seen = Arc::new(AtomicBool::new(false));
    let transport = Transport::new(None);
    let instruments = (0..2)
        .map(|i| {
            (
                i,
                Arc::new(Mutex::new(OfflineTone::new(instrument_seen.clone()))) as SharedInstrument,
            )
        })
        .collect();
    transport.set_instruments(instruments);
    let effect = Arc::new(Mutex::new(Lookahead::new(latency, effect_seen.clone()))) as SharedEffect;
    transport.set_effects(vec![(1, 0, effect)]);
    let audio = render(&project, &transport, path, Tail::Cut);
    assert!(
        instrument_seen.load(Ordering::Acquire),
        "generator rendered in offline mode"
    );
    assert!(
        effect_seen.load(Ordering::Acquire),
        "effect rendered in offline mode"
    );
    audio
}

#[test]
fn hosted_offline_processing_and_pdc_align_parallel_paths() {
    let dir = TestDirectory::new();
    let reference = render_hosted(&dir.0.join("reference.wav"), 0);
    let delayed = render_hosted(&dir.0.join("delayed.wav"), 401);
    assert_eq!(reference.len(), delayed.len());
    assert!(
        reference.iter().any(|sample| sample.abs() > 0.02),
        "the hosted generator must be audible"
    );
    let max_error = reference
        .iter()
        .zip(&delayed)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        max_error < 1e-5,
        "latency-compensated export differs from zero-latency reference by {max_error}"
    );
}

fn native_effect_project(name: &str, state: Vec<u8>) -> Project {
    let mut project = project(false, false);
    project.mixer[1].slots[0] = Some(SlotPlugin {
        id: Id::NONE,
        name: name.into(),
        state,
    });
    project
}

fn peak(audio: &[f32]) -> f32 {
    audio.iter().map(|sample| sample.abs()).fold(0.0, f32::max)
}

fn verify_tail(name: &str, state: Vec<u8>) {
    let dir = TestDirectory::new();
    let project = native_effect_project(name, state);
    let ring = render(
        &project,
        &Transport::new(None),
        &dir.0.join("ring.wav"),
        Tail::Ring,
    );
    let cut = render(
        &project,
        &Transport::new(None),
        &dir.0.join("cut.wav"),
        Tail::Cut,
    );
    let wrap = render(
        &project,
        &Transport::new(None),
        &dir.0.join("wrap.wav"),
        Tail::Wrap,
    );
    let dry = render(
        &self::project(false, false),
        &Transport::new(None),
        &dir.0.join("dry.wav"),
        Tail::Cut,
    );
    // 24 ticks at 96 PPQ and 120 BPM is exactly 1/8 second.
    let song_frames = RATE as usize / 8;
    assert_eq!(cut.len(), song_frames * 2, "{name} cut length");
    assert!(
        ring.len() > cut.len(),
        "{name} must ring beyond the selection"
    );
    assert!(
        peak(&ring[cut.len()..]) > 1e-4,
        "{name} must produce a non-silent tail"
    );
    assert!(peak(&cut) > 1e-4, "{name} must process audible input");
    let difference = cut
        .iter()
        .zip(dry)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(difference > 1e-4, "{name} must change the dry signal");
    let expected_wrap = export::tail(ring, song_frames, Tail::Wrap);
    assert_eq!(wrap.len(), expected_wrap.len());
    let error = wrap
        .iter()
        .zip(expected_wrap)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(error < 1e-5, "{name} wrapped tail differs by {error}");
}

#[test]
fn native_reverb_and_delay_render_and_preserve_tails() {
    verify_tail("Fruity Reeverb 2", reverb::Settings::default().to_state());
    let mut settings = delay::Settings::default();
    settings.v[delay::TYPE] = delay::TRUE_STEREO;
    settings.v[delay::TIME] = 55;
    settings.v[delay::FEEDBACK] = 2500;
    settings.v[delay::FILTER] = delay::FILTER_OFF;
    verify_tail("Fruity Delay 3", settings.to_state());
}

#[test]
fn long_delay_echo_survives_a_silent_gap_after_the_song() {
    let dir = TestDirectory::new();
    let mut settings = delay::Settings::default();
    settings.v[delay::TYPE] = delay::TRUE_STEREO;
    settings.v[delay::SYNC] = 1;
    settings.v[delay::TIME] = 192; // One beat, 0.5 seconds at 120 BPM.
    settings.v[delay::OFFSET] = 0;
    settings.v[delay::FEEDBACK] = 0;
    settings.v[delay::FILTER] = delay::FILTER_OFF;
    settings.v[delay::DRY] = 0;
    settings.v[delay::WET] = 6000;
    let project = native_effect_project("Fruity Delay 3", settings.to_state());
    let audio = render(
        &project,
        &Transport::new(None),
        &dir.0.join("long-echo.wav"),
        Tail::Ring,
    );
    let wrapped = render(
        &project,
        &Transport::new(None),
        &dir.0.join("wrapped-echo.wav"),
        Tail::Wrap,
    );
    let echo_start = RATE as usize / 2 * 2;
    let echo_end = echo_start + RATE as usize / 8 * 2;
    assert!(
        audio.len() >= echo_end,
        "the file must include the delayed note"
    );
    assert!(
        peak(&audio[echo_start..echo_end]) > 1e-4,
        "the delayed note must survive the silent gap"
    );
    assert_eq!(wrapped.len(), RATE as usize / 8 * 2);
    let expected = export::tail(audio, RATE as usize / 8, Tail::Wrap);
    let error = wrapped
        .iter()
        .zip(expected)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(error < 1e-5, "the long echo must wrap into the beginning");
}

#[test]
fn render_to_wave_file_captures_requested_tracks_without_split() {
    let dir = TestDirectory::new();
    let mut project = project(false, true);
    project.channels[1].enabled = false;
    let mut request = job(&dir.0.join("stems.wav"), Tail::Cut);
    request.tracks = vec![1, 2];
    request.stems = vec!["active".into(), "silent".into()];
    assert!(!request.options.split);
    let files = render_job(&project, &Transport::new(None), request);
    assert_eq!(files.len(), 2);
    let active = read_float_wav(&files[0]);
    let silent = read_float_wav(&files[1]);
    assert_eq!(active.len(), RATE as usize / 8 * 2);
    assert_eq!(active.len(), silent.len());
    assert!(
        peak(&active) > 1e-4,
        "requested track must contain its audio"
    );
    assert!(peak(&silent) < 1e-6, "a muted track must remain silent");
}

#[cfg(feature = "stock-trio")]
#[test]
fn shipped_synth_and_mixer_effect_produce_audible_offline_audio() {
    let dir = TestDirectory::new();
    let mut plugins = session::plugins::Plugins::builtins();
    plugins.set_rate(RATE);
    let index = plugins
        .index_of(session::osc3::LEMON_TRIO)
        .expect("built-in Lemon Trio");
    plugins.create(0, index).expect("start built-in synth");
    let mut project = project(true, false);
    project.channels[0].plugin = Some(session::osc3::FILE_NAME.into());
    let transport = Transport::new(None);
    transport.set_instruments(plugins.instruments());
    let dry = render(&project, &transport, &dir.0.join("dry.wav"), Tail::Cut);
    project.mixer[1].slots[0] = Some(SlotPlugin {
        id: Id::NONE,
        name: "Fruity Reeverb 2".into(),
        state: reverb::Settings::default().to_state(),
    });
    let wet = render(&project, &transport, &dir.0.join("wet.wav"), Tail::Cut);
    assert!(peak(&dry) > 1e-4, "the real synth must render notes");
    let difference = dry
        .iter()
        .zip(&wet)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        difference > 1e-4,
        "the real reverb must change the synth output"
    );
}
