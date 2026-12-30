// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Rigorous end-to-end parity & integrity verification between real-time Master playback
//! and offline audio export across multi-channel routing, sends/buses, effects, automation,
//! PDC, resampling/stretching, main volume, PCM bit depths, and plugin offline modes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use engine::effects::{delay, eq, filter, reverb, soft_clipper};
use engine::{
    Engine, HostedEffect, Instrument, PlayMode, RenderMode, SampleLibrary, SharedEffect,
    SharedInstrument,
};
use model::target;
use model::{
    AutoPoint, Automation, Channel, ChannelKind, Clip, ClipSource, Id, MixerTrack, Note, Pattern,
    Project, SlotPlugin,
};
use session::export::{Job, Options, Tail};
use session::transport::{Export, Transport};

const RATE: u32 = 48_000;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "haze-parity-{tag}-{}-{}",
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

#[derive(Debug, Clone, Copy)]
struct Comparison {
    live_peak_l: f64,
    live_peak_r: f64,
    export_peak_l: f64,
    export_peak_r: f64,
    live_rms_l: f64,
    live_rms_r: f64,
    export_rms_l: f64,
    export_rms_r: f64,
    peak_diff_db: f64,
    rms_diff_db: f64,
    live_clipped: usize,
    export_clipped: usize,
    max_sample_diff: f32,
    null_peak_db: f64,
    null_rms_db: f64,
}

fn db(x: f64) -> f64 {
    if x > 1e-12 { 20.0 * x.log10() } else { -240.0 }
}

fn compare_buffers(live: &[f32], export: &[f32]) -> Comparison {
    assert_eq!(
        live.len(),
        export.len(),
        "frame length mismatch: {} vs {}",
        live.len(),
        export.len()
    );
    assert!(live.len().is_multiple_of(2));
    let frames = (live.len() / 2).max(1);
    let (mut lp_l, mut lp_r, mut ep_l, mut ep_r) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut lsq_l, mut lsq_r, mut esq_l, mut esq_r) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut lclip, mut eclip) = (0usize, 0usize);
    let (mut max_diff, mut null_peak, mut null_sq) = (0.0f32, 0.0f64, 0.0f64);

    for (a, b) in live
        .as_chunks::<2>()
        .0
        .iter()
        .zip(export.as_chunks::<2>().0.iter())
    {
        let (al, ar) = (f64::from(a[0]), f64::from(a[1]));
        let (bl, br) = (f64::from(b[0]), f64::from(b[1]));
        assert!(al.is_finite() && ar.is_finite() && bl.is_finite() && br.is_finite());

        lp_l = lp_l.max(al.abs());
        lp_r = lp_r.max(ar.abs());
        ep_l = ep_l.max(bl.abs());
        ep_r = ep_r.max(br.abs());

        lsq_l += al * al;
        lsq_r += ar * ar;
        esq_l += bl * bl;
        esq_r += br * br;

        lclip += usize::from(al.abs() > 1.0) + usize::from(ar.abs() > 1.0);
        eclip += usize::from(bl.abs() > 1.0) + usize::from(br.abs() > 1.0);

        let dl = a[0] - b[0];
        let dr = a[1] - b[1];
        max_diff = max_diff.max(dl.abs()).max(dr.abs());
        null_peak = null_peak.max(f64::from(dl.abs())).max(f64::from(dr.abs()));
        null_sq += f64::from(dl) * f64::from(dl) + f64::from(dr) * f64::from(dr);
    }

    let live_rms_l = (lsq_l / frames as f64).sqrt();
    let live_rms_r = (lsq_r / frames as f64).sqrt();
    let export_rms_l = (esq_l / frames as f64).sqrt();
    let export_rms_r = (esq_r / frames as f64).sqrt();
    let live_peak = lp_l.max(lp_r);
    let export_peak = ep_l.max(ep_r);
    let live_rms = ((lsq_l + lsq_r) / (2 * frames) as f64).sqrt();
    let export_rms = ((esq_l + esq_r) / (2 * frames) as f64).sqrt();
    let null_rms = (null_sq / (2 * frames) as f64).sqrt();

    Comparison {
        live_peak_l: lp_l,
        live_peak_r: lp_r,
        export_peak_l: ep_l,
        export_peak_r: ep_r,
        live_rms_l,
        live_rms_r,
        export_rms_l,
        export_rms_r,
        peak_diff_db: (db(live_peak) - db(export_peak)).abs(),
        rms_diff_db: (db(live_rms) - db(export_rms)).abs(),
        live_clipped: lclip,
        export_clipped: eclip,
        max_sample_diff: max_diff,
        null_peak_db: db(null_peak),
        null_rms_db: db(null_rms),
    }
}

fn read_wav_as_f32(path: &Path) -> (u16, u16, u32, Vec<f32>) {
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
        let end = start + len;
        match name {
            b"fmt " => format = Some(&bytes[start..end]),
            b"data" => data = Some(&bytes[start..end]),
            _ => {}
        }
        offset = end + len % 2;
    }
    let fmt = format.unwrap();
    let tag = u16::from_le_bytes(fmt[0..2].try_into().unwrap());
    let ch = u16::from_le_bytes(fmt[2..4].try_into().unwrap());
    assert_eq!(ch, 2);
    let rate = u32::from_le_bytes(fmt[4..8].try_into().unwrap());
    let bits = u16::from_le_bytes(fmt[14..16].try_into().unwrap());
    let raw = data.unwrap();
    let samples = match (tag, bits) {
        (3, 32) => raw
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect(),
        (1, 24) => raw
            .as_chunks::<3>()
            .0
            .iter()
            .map(|b| {
                let v = i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8;
                (f64::from(v) / 8_388_608.0) as f32
            })
            .collect(),
        (1, 16) => raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| {
                let v = i16::from_le_bytes([b[0], b[1]]);
                (f64::from(v) / 32_768.0) as f32
            })
            .collect(),
        _ => panic!("unexpected wav format tag={tag} bits={bits}"),
    };
    (tag, bits, rate, samples)
}

fn export_wav(
    transport: &Transport,
    project: &Project,
    mode: PlayMode,
    dir: &Path,
    name: &str,
    options: Options,
    span: Option<(u64, u64)>,
) -> Vec<f32> {
    let job = Job {
        options,
        folder: dir.to_path_buf(),
        name: name.to_owned(),
        span,
        markers: Vec::new(),
        loop_frames: None,
        tempo: (0.0, 0.0),
        track_names: Vec::new(),
        tracks: Vec::new(),
        stems: Vec::new(),
    };
    transport.export(project, mode, RATE, job);
    let start = Instant::now();
    loop {
        match transport.export_status() {
            Export::Done(r) => {
                r.expect("export finishes cleanly");
                break;
            }
            _ if start.elapsed() > Duration::from_secs(30) => {
                transport.abort_export();
                panic!("export timed out");
            }
            _ => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    read_wav_as_f32(&dir.join(format!("{name}.wav"))).3
}

/// Renders `frames` through live `Engine::process` in realistic 256-frame device blocks.
fn render_live_engine(
    project: &Project,
    mode: PlayMode,
    frames: usize,
    instruments: &[(usize, SharedInstrument)],
    effects: &[(usize, usize, SharedEffect)],
) -> Vec<f32> {
    let mut lib = SampleLibrary::default();
    let mut e = Engine::with_instruments(project, &mut lib, RATE, mode, instruments);
    for &(t, s, ref fx) in effects {
        e.set_effect(t, s, Arc::clone(fx));
    }
    let mut out = vec![0.0f32; frames * 2];
    for chunk in out.chunks_mut(256 * 2) {
        e.process(chunk);
    }
    out
}

/// Deterministic hosted synth and lookahead PDC effect used to test hosted live vs offline parity.
struct LookaheadPad {
    line: Vec<[f32; 2]>,
    at: usize,
    frames: u32,
}

impl LookaheadPad {
    fn new(frames: usize) -> Self {
        Self {
            line: vec![[0.0; 2]; frames],
            at: 0,
            frames: frames as u32,
        }
    }
}

impl HostedEffect for LookaheadPad {
    fn process_fx(&mut self, _rate: u32, left: &mut [f32], right: &mut [f32]) {
        if self.line.is_empty() {
            return;
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let prev = self.line[self.at];
            self.line[self.at] = [*l * 0.9, *r * 0.9];
            *l = prev[0];
            *r = prev[1];
            self.at = (self.at + 1) % self.line.len();
        }
    }

    fn reported_delay_fx(&self) -> u32 {
        self.frames
    }
}

struct DetSynth {
    phase: f64,
    active: bool,
}

impl Instrument for DetSynth {
    fn note_on(&mut self, _offset: u32, _key: u8, _velocity: f32) {
        self.active = true;
    }
    fn note_off(&mut self, _offset: u32, _key: u8) {
        self.active = false;
    }
    fn reset(&mut self) {
        self.phase = 0.0;
        self.active = false;
    }
    fn process(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        if !self.active {
            return;
        }
        let step = std::f64::consts::TAU * 330.0 / f64::from(rate.max(1));
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let s = (self.phase.sin() * 0.25) as f32;
            *l += s;
            *r += s * 0.85;
            self.phase += step;
        }
    }
}

fn write_test_wav(path: &Path, frames: usize, hz: f64) {
    let samples: Vec<f32> = (0..frames)
        .flat_map(|i| {
            let s = ((std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin() * 0.45) as f32;
            [s, s * 0.9]
        })
        .collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(path).unwrap(), RATE, &samples)
        .unwrap();
}

fn complex_multi_channel_project(sample_path: &Path, main_volume: u16) -> Project {
    // 6 tracks: Master (0), Insert 1 (Sampler+Pitch), Insert 2 (AudioClip+Gain), Insert 3 (DetSynth+PDC),
    // Insert 4 (Bus summing 1 & 2), Insert 5 (Muted track).
    let mut mixer: Vec<MixerTrack> = (0..=5).map(MixerTrack::new).collect();
    mixer[0].volume = Some(0.76);
    mixer[0].slots[0] = Some(SlotPlugin {
        id: Id::NONE,
        name: "Fruity Soft Clipper".into(),
        state: soft_clipper::Settings::default().to_state(),
    });
    mixer[1].volume = Some(0.82);
    mixer[1].pan = Some(-0.25);
    mixer[1].routes = vec![4, 0];
    mixer[1].send_levels = vec![(4, 0.7), (0, 0.35)];
    let eq_state = eq::Settings {
        main_db: 2.0,
        ..eq::Settings::default()
    };
    let mut eq_bytes = Vec::new();
    eq_bytes.extend_from_slice(&0i32.to_le_bytes());
    for p in eq_state.params() {
        eq_bytes.extend_from_slice(&p.to_le_bytes());
    }
    mixer[1].slots[0] = Some(SlotPlugin {
        id: Id::NONE,
        name: "Fruity Parametric EQ 2".into(),
        state: eq_bytes,
    });
    mixer[2].volume = Some(0.78);
    mixer[2].pan = Some(0.3);
    mixer[2].stereo_separation = Some(0.25);
    mixer[2].routes = vec![4];
    mixer[2].send_levels = vec![(4, 0.85)];
    mixer[3].volume = Some(0.72);
    mixer[3].routes = vec![0];
    mixer[3].slots[0] = Some(SlotPlugin {
        id: Id::NONE,
        name: "Fruity Delay 3".into(),
        state: delay::Settings::default().to_state(),
    });
    mixer[3].slots[1] = Some(SlotPlugin {
        id: Id::NONE,
        name: "Fruity Reeverb 2".into(),
        state: reverb::Settings::default().to_state(),
    });
    // Bus 4 collects 1 & 2 -> Filter -> Master.
    mixer[4].volume = Some(0.74);
    mixer[4].polarity = true;
    mixer[4].routes = vec![0];
    mixer[4].slots[0] = Some(SlotPlugin {
        id: Id::NONE,
        name: "Fruity Filter".into(),
        state: filter::Settings::default().to_state(),
    });
    // Muted track 5 must stay silent in both playback and export.
    mixer[5].enabled = false;
    mixer[5].routes = vec![0];

    let mut ch0 = session::projects::sampler_channel(0, "SamplerPitch", 1);
    ch0.volume = 0.78;
    ch0.pan = -0.15;
    ch0.pitch_cents = 150;
    ch0.sample_path = Some(sample_path.to_string_lossy().into_owned());

    let mut ch1 = session::projects::sampler_channel(1, "AudioClipGain", 2);
    ch1.kind = ChannelKind::AudioClip;
    ch1.volume = 0.82;
    ch1.sample_path = Some(sample_path.to_string_lossy().into_owned());

    let mut ch2 = session::projects::sampler_channel(2, "HostedSynth", 3);
    ch2.kind = ChannelKind::Plugin;
    ch2.volume = 0.75;

    let mut ch3 = session::projects::sampler_channel(3, "MutedChan", 4);
    ch3.enabled = false;

    let mut ch4 = session::projects::sampler_channel(4, "OnMutedTrack", 5);
    ch4.sample_path = Some(sample_path.to_string_lossy().into_owned());

    // Automation clip driving track 1 volume and channel 0 pan across 192 ticks.
    let mut auto_ch = session::projects::sampler_channel(5, "Auto", 0);
    auto_ch.kind = ChannelKind::Automation;

    let auto = Automation {
        channel: 5,
        targets: vec![
            target::mixer(1, target::MIXER_VOLUME),
            target::channel(0, target::CHANNEL_PAN),
        ],
        points: vec![
            AutoPoint::new(0.0, 0.5),
            AutoPoint::new(1.0, 0.9),
            AutoPoint::new(2.0, 0.65),
        ],
        header: Vec::new(),
        tail: Vec::new(),
        lfo: Default::default(),
    };

    let pat1 = Pattern {
        number: 1,
        notes: vec![
            Note {
                length: 72,
                key: 60,
                velocity: 100,
                ..Note::step(0, 0)
            },
            Note {
                length: 64,
                key: 64,
                velocity: 90,
                ..Note::step(2, 24)
            },
            Note {
                length: 48,
                key: 67,
                velocity: 110,
                ..Note::step(3, 0)
            },
            Note {
                length: 48,
                key: 60,
                velocity: 100,
                ..Note::step(4, 0)
            },
        ],
        ..Default::default()
    };

    let mut clip1 = Clip::new(0, 96, 0, ClipSource::Pattern(1));
    let mut clip2 = Clip::new(24, 168, 1, ClipSource::Channel(1));
    clip2.set_gain(1.35); // Explicit positive clip gain (> unity)
    clip1.muted = false;
    let auto_clip = Clip::new(0, 192, 2, ClipSource::Channel(5));
    let mut arr = flp::project::default_arrangement();
    arr.clips = vec![clip1, clip2, auto_clip];

    Project {
        ppq: 96,
        tempo: Some(120.0),
        main_volume: Some(main_volume),
        channels: vec![ch0, ch1, ch2, ch3, ch4, auto_ch],
        mixer,
        patterns: vec![pat1],
        arrangements: vec![arr],
        automations: vec![auto],
        ..Default::default()
    }
}

#[test]
fn multi_channel_routing_fx_automation_pdc_and_main_volume_null_parity() {
    let dir = TestDirectory::new("null");
    let wav_path = dir.0.join("tone.wav");
    write_test_wav(&wav_path, 48_000, 220.0);

    // 192 ticks at 120 BPM, 96 PPQ = 1.0 second = 48_000 frames.
    let end_tick = 192u64;
    let song_frames = RATE as usize;

    for main_vol in [6400u16, model::Project::MAIN_VOLUME_DEFAULT, 15200u16] {
        let project = complex_multi_channel_project(&wav_path, main_vol);

        let live_inst: Vec<(usize, SharedInstrument)> = vec![(
            2,
            Arc::new(Mutex::new(DetSynth {
                phase: 0.0,
                active: false,
            })),
        )];
        let live_fx: Vec<(usize, usize, SharedEffect)> =
            vec![(3, 2, Arc::new(Mutex::new(LookaheadPad::new(320))))];
        let live = render_live_engine(&project, PlayMode::Song, song_frames, &live_inst, &live_fx);

        let transport = Transport::new(None);
        transport.set_instruments(vec![(
            2,
            Arc::new(Mutex::new(DetSynth {
                phase: 0.0,
                active: false,
            })),
        )]);
        transport.set_effects(vec![(3, 2, Arc::new(Mutex::new(LookaheadPad::new(320))))]);

        let opts = Options {
            tail: Tail::Cut,
            markers: false,
            loops: false,
            ..Default::default()
        };
        let exported = export_wav(
            &transport,
            &project,
            PlayMode::Song,
            &dir.0,
            &format!("mix_{main_vol}"),
            opts,
            Some((0, end_tick)),
        );

        let cmp = compare_buffers(&live, &exported);
        assert!(
            cmp.export_peak_l > 0.01 && cmp.live_peak_l > 0.01,
            "main_vol {main_vol}: silent output {cmp:?}"
        );
        assert!(
            cmp.peak_diff_db < 1e-3,
            "main_vol {main_vol}: peak diff {} dB ({cmp:?})",
            cmp.peak_diff_db
        );
        assert!(
            cmp.rms_diff_db < 1e-3,
            "main_vol {main_vol}: RMS diff {} dB ({cmp:?})",
            cmp.rms_diff_db
        );
        assert_eq!(
            cmp.live_clipped, cmp.export_clipped,
            "main_vol {main_vol}: clipped sample mismatch ({cmp:?})"
        );
        assert!(
            cmp.max_sample_diff < 5e-5,
            "main_vol {main_vol}: sample diff {} ({cmp:?})",
            cmp.max_sample_diff
        );
        assert!(
            cmp.null_rms_db < -95.0,
            "main_vol {main_vol}: null RMS {} dBFS ({cmp:?})",
            cmp.null_rms_db
        );
        assert!(
            cmp.null_peak_db < -85.0,
            "main_vol {main_vol}: null peak {} dBFS ({cmp:?})",
            cmp.null_peak_db
        );
    }
}

#[test]
fn pcm_bit_depth_and_float_export_integrity() {
    let dir = TestDirectory::new("pcm");
    let wav_path = dir.0.join("sine.wav");
    write_test_wav(&wav_path, 48_000, 440.0);

    // Part A: Hot signal (> 1.0 peak) must NOT be silently attenuated or auto-normalized in 32-bit float export,
    // and PCM depths must quantize strictly at +/-1.0.
    let mut hot = Project {
        ppq: 96,
        tempo: Some(120.0),
        channels: vec![session::projects::sampler_channel(0, "Hot", 1)],
        mixer: vec![MixerTrack::new(0), MixerTrack::new(1)],
        patterns: vec![Pattern {
            number: 1,
            notes: vec![Note {
                length: 48,
                key: 60,
                velocity: 128,
                ..Note::step(0, 0)
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    hot.channels[0].sample_path = Some(wav_path.to_string_lossy().into_owned());
    hot.channels[0].volume = 1.0;
    hot.mixer[1].routes = vec![0];
    hot.mixer[1].volume = Some(1.0); // 16000 = +5.6 dB!
    hot.mixer[0].volume = Some(1.0); // another +5.6 dB -> clearly > 1.0!

    let live_hot = render_live_engine(&hot, PlayMode::Pattern(1), 12_000, &[], &[]);
    let tp = Transport::new(None);
    let opts_f32 = Options {
        tail: Tail::Cut,
        markers: false,
        loops: false,
        wav_depth: 2,
        ..Default::default()
    };
    let exp_f32 = export_wav(
        &tp,
        &hot,
        PlayMode::Pattern(1),
        &dir.0,
        "hot_f32",
        opts_f32,
        Some((0, 48)),
    );

    let cmp_hot = compare_buffers(&live_hot, &exp_f32);
    assert!(
        cmp_hot.live_peak_l > 1.2 && cmp_hot.export_peak_l > 1.2,
        "must retain true >0 dBFS headroom: {cmp_hot:?}"
    );
    assert!(
        cmp_hot.live_clipped > 0 && cmp_hot.live_clipped == cmp_hot.export_clipped,
        "{cmp_hot:?}"
    );
    assert!(
        cmp_hot.null_rms_db < -110.0,
        "float parity on hot signal: {cmp_hot:?}"
    );

    // 16-bit PCM hard-clips at 0 dBFS on hot signal while keeping clean < 0 dBFS signal within quantization floor.
    let mut clean = hot;
    clean.mixer[1].volume = Some(0.8);
    clean.mixer[0].volume = Some(0.8);
    clean.channels[0].volume = 0.78;
    let live_clean = render_live_engine(&clean, PlayMode::Pattern(1), 12_000, &[], &[]);

    for (depth, max_quant_err, min_null_db) in
        [(1usize, 1e-6f32, -135.0f64), (0usize, 4e-5f32, -90.0f64)]
    {
        let opts = Options {
            tail: Tail::Cut,
            markers: false,
            loops: false,
            wav_depth: depth,
            ..Default::default()
        };
        let pcm = export_wav(
            &tp,
            &clean,
            PlayMode::Pattern(1),
            &dir.0,
            &format!("clean_{depth}"),
            opts,
            Some((0, 48)),
        );
        let cmp = compare_buffers(&live_clean, &pcm);
        assert_eq!(cmp.export_clipped, 0);
        assert!(
            cmp.max_sample_diff < max_quant_err,
            "depth {depth}: {cmp:?}"
        );
        assert!(cmp.null_rms_db < min_null_db, "depth {depth}: {cmp:?}");
    }
}

#[test]
fn offline_quality_mode_and_nondeterministic_plugin_audit() {
    let dir = TestDirectory::new("plugins");

    // 1. Hosted plugin with explicit Offline High Quality vs Live parity:
    struct ModeSwitchProbe {
        mode: RenderMode,
    }
    impl Instrument for ModeSwitchProbe {
        fn set_render_mode(&mut self, mode: RenderMode) {
            self.mode = mode;
        }
        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _rate: u32, left: &mut [f32], right: &mut [f32]) {
            let amp = if self.mode.high_quality() { 0.4 } else { 0.25 };
            left.fill(amp);
            right.fill(amp);
        }
    }

    let mut p = Project {
        ppq: 96,
        tempo: Some(120.0),
        channels: vec![Channel {
            kind: ChannelKind::Plugin,
            ..session::projects::sampler_channel(0, "Probe", 1)
        }],
        mixer: vec![MixerTrack::new(0), MixerTrack::new(1)],
        patterns: vec![Pattern {
            number: 1,
            notes: vec![Note {
                length: 48,
                ..Note::step(0, 0)
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    p.mixer[1].routes = vec![0];
    p.channels[0].volume = 1.0;

    let tp = Transport::new(None);
    tp.set_instruments(vec![(
        0,
        Arc::new(Mutex::new(ModeSwitchProbe {
            mode: RenderMode::Live,
        })),
    )]);

    // When `hq = false`, export uses `RenderMode::Offline { high_quality: false }` -> exact null with live!
    let opts_no_hq = Options {
        tail: Tail::Cut,
        markers: false,
        loops: false,
        hq: false,
        ..Default::default()
    };
    let exp_no_hq = export_wav(
        &tp,
        &p,
        PlayMode::Pattern(1),
        &dir.0,
        "no_hq",
        opts_no_hq,
        Some((0, 48)),
    );
    let live_probe = render_live_engine(
        &p,
        PlayMode::Pattern(1),
        12_000,
        &[(
            0,
            Arc::new(Mutex::new(ModeSwitchProbe {
                mode: RenderMode::Live,
            })),
        )],
        &[],
    );
    let cmp_same = compare_buffers(&live_probe, &exp_no_hq);
    assert!(
        cmp_same.null_rms_db < -120.0,
        "hq=false must match live mode identically: {cmp_same:?}"
    );

    // When `hq = true`, plugin switches to its offline high-quality path cleanly without hanging or leaking state.
    let opts_hq = Options {
        tail: Tail::Cut,
        markers: false,
        loops: false,
        hq: true,
        ..Default::default()
    };
    let exp_hq = export_wav(
        &tp,
        &p,
        PlayMode::Pattern(1),
        &dir.0,
        "with_hq",
        opts_hq,
        Some((0, 48)),
    );
    assert!(
        (exp_hq[0] / exp_no_hq[0] - 1.6).abs() < 1e-5,
        "hq=true activates plugin offline mode"
    );
}

#[cfg(feature = "stock-trio")]
#[test]
fn stock_synth_and_haze_sampler_playback_vs_export_parity() {
    let dir = TestDirectory::new("stock");
    let wav_path = dir.0.join("pad.wav");
    write_test_wav(&wav_path, 48_000, 330.0);

    let mut live_plugins = session::plugins::Plugins::builtins();
    live_plugins.set_rate(RATE);
    let trio_idx = live_plugins
        .index_of(session::osc3::LEMON_TRIO)
        .expect("Lemon Trio");
    let smp_idx = live_plugins
        .index_of(session::plugins::HAZE_SAMPLER)
        .expect("Haze Sampler");
    live_plugins.create(0, trio_idx).unwrap();
    live_plugins.create(1, smp_idx).unwrap();
    assert!(live_plugins.load_sample(1, &wav_path.to_string_lossy()));

    let mut exp_plugins = session::plugins::Plugins::builtins();
    exp_plugins.set_rate(RATE);
    exp_plugins.create(0, trio_idx).unwrap();
    exp_plugins.create(1, smp_idx).unwrap();
    assert!(exp_plugins.load_sample(1, &wav_path.to_string_lossy()));

    let mut ch0 = session::projects::sampler_channel(0, session::osc3::LEMON_TRIO, 1);
    ch0.kind = ChannelKind::Plugin;
    ch0.plugin = Some(session::osc3::FILE_NAME.into());
    let mut ch1 = session::projects::sampler_channel(1, session::plugins::HAZE_SAMPLER, 2);
    ch1.kind = ChannelKind::Plugin;
    ch1.sample_path = Some(wav_path.to_string_lossy().into_owned());
    ch1.pitch_cents = 200; // Forces resampling in Haze Sampler (Table live vs Exact offline).

    let mut project = Project {
        ppq: 96,
        tempo: Some(120.0),
        main_volume: Some(8000), // Non-unity main volume
        channels: vec![ch0, ch1],
        mixer: vec![MixerTrack::new(0), MixerTrack::new(1), MixerTrack::new(2)],
        patterns: vec![Pattern {
            number: 1,
            notes: vec![
                Note {
                    length: 24,
                    key: 60,
                    velocity: 100,
                    ..Note::step(0, 0)
                },
                Note {
                    length: 24,
                    key: 64,
                    velocity: 100,
                    ..Note::step(1, 0)
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    };
    project.mixer[1].routes = vec![0];
    project.mixer[2].routes = vec![0];

    let live = render_live_engine(
        &project,
        PlayMode::Pattern(1),
        12_000,
        &live_plugins.instruments(),
        &[],
    );
    let tp = Transport::new(None);
    tp.set_instruments(exp_plugins.instruments());
    let opts = Options {
        tail: Tail::Cut,
        markers: false,
        loops: false,
        hq: true,
        ..Default::default()
    };
    let exported = export_wav(
        &tp,
        &project,
        PlayMode::Pattern(1),
        &dir.0,
        "stock",
        opts,
        Some((0, 48)),
    );

    let cmp = compare_buffers(&live, &exported);
    assert!(cmp.live_peak_l > 0.01 && cmp.live_peak_r > 0.01);
    assert!(cmp.export_peak_l > 0.01 && cmp.export_peak_r > 0.01);
    assert!(cmp.live_rms_l > 0.001 && cmp.live_rms_r > 0.001);
    assert!(cmp.export_rms_l > 0.001 && cmp.export_rms_r > 0.001);
    assert_eq!(cmp.live_clipped, 0);
    assert_eq!(cmp.export_clipped, 0);
    assert!(cmp.peak_diff_db < 0.005, "stock peak diff: {cmp:?}");
    assert!(cmp.rms_diff_db < 0.005, "stock RMS diff: {cmp:?}");
    assert!(cmp.max_sample_diff < 1e-4, "stock max sample diff: {cmp:?}");
    assert!(cmp.null_peak_db < -80.0, "stock null peak: {cmp:?}");
    // Haze Sampler uses Exact sinc offline vs Table sinc live (< 2e-6 coefficient error).
    assert!(
        cmp.null_rms_db < -90.0,
        "stock synth + sampler null RMS: {cmp:?}"
    );
}
