// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Headless, reproducible project I/O and transport benchmark.
//!
//! Run with `cargo test --release -p session --test large_project_benchmark -- --ignored --nocapture --test-threads=1`.
//! The fixture and measurements require no audio device or GUI. See the environment variables in
//! `large_project_io` for workload controls. Each output line beginning with HAZE_LARGE_BENCH is JSON.

use std::cell::Cell;
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use model::{AutoPoint, Automation, ChannelKind, Clip, ClipSource, Note, Project, target};
use serde_json::{Value, json};
use session::project_io::{self, SaveStage};
use session::session::Session;
use session::settings_file::SettingsStore;
use session::transport::Transport;

#[derive(Clone, Copy)]
struct Workload {
    channels: usize,
    assets: usize,
    clips: usize,
    notes: usize,
    automations: usize,
    frames: usize,
    updates: usize,
}

impl Workload {
    fn from_env() -> Self {
        fn number(key: &str, default: usize, max: usize) -> usize {
            let value = std::env::var(key).map_or(default, |value| {
                value
                    .parse::<usize>()
                    .unwrap_or_else(|_| panic!("{key} must be an integer"))
            });
            assert!(
                (1..=max).contains(&value),
                "{key} must be between 1 and {max}"
            );
            value
        }
        let channels = number("HAZE_BENCH_CHANNELS", 64, 4000);
        let automations = number("HAZE_BENCH_AUTOMATIONS", 16, 1000);
        Self {
            channels,
            assets: number("HAZE_BENCH_ASSETS", 16.min(channels), channels),
            clips: number("HAZE_BENCH_CLIPS", 10_000, 500_000),
            notes: number("HAZE_BENCH_NOTES", 64_000, 1_000_000),
            automations,
            frames: number("HAZE_BENCH_FRAMES", 24_000, 48_000 * 60),
            updates: number("HAZE_BENCH_UPDATES", 20, 1000),
        }
    }

    fn describe(self) -> Value {
        json!({
            "audio_channels": self.channels, "unique_assets": self.assets, "clips": self.clips,
            "notes": self.notes, "automations": self.automations, "frames_per_asset": self.frames,
            "transport_updates_per_kind": self.updates
        })
    }
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn make_assets(dir: &Path, config: Workload) -> Vec<PathBuf> {
    (0..config.assets)
        .map(|asset| {
            let path = dir.join(format!("Sample {asset:04}.wav"));
            let samples: Vec<f32> = (0..config.frames)
                .flat_map(|frame| {
                    let phase = std::f64::consts::TAU * (110.0 + asset as f64 * 3.0) * frame as f64
                        / 48_000.0;
                    let sample = (phase.sin() * 0.2) as f32;
                    [sample, sample * 0.9]
                })
                .collect();
            let mut file = BufWriter::new(fs::File::create(&path).expect("create fixture WAV"));
            engine::wav::write_f32_stereo(&mut file, 48_000, &samples).expect("write fixture WAV");
            file.flush().expect("flush fixture WAV");
            path
        })
        .collect()
}

fn make_project(settings: &SettingsStore, assets: &[PathBuf], config: Workload) -> Project {
    let mut project = session::projects::empty_project(settings);
    let mut sampler = session::projects::sampler_channel(0, "Pattern sampler", 1);
    sampler.sample_path = Some(assets[0].to_string_lossy().into_owned());
    project.channels.push(sampler);

    for n in 0..config.channels {
        let index = (n + 1) as u16;
        let mut channel = session::projects::sampler_channel(index, &format!("Audio {n:04}"), 1);
        channel.kind = ChannelKind::AudioClip;
        channel.sample_path = Some(assets[n % assets.len()].to_string_lossy().into_owned());
        project.channels.push(channel);
    }

    let mut pattern = model::Pattern {
        number: 1,
        ..Default::default()
    };
    pattern.notes = (0..config.notes)
        .map(|n| {
            let mut note = Note::step(0, ((n / 4) * 24) as u32);
            note.key = 60 + (n % 12) as u16;
            note.length = 24;
            note.velocity = 80 + (n % 32) as u8;
            note
        })
        .collect();
    project.patterns = vec![pattern];

    for n in 0..config.automations {
        let index = (1 + config.channels + n) as u16;
        let mut channel =
            session::projects::sampler_channel(index, &format!("Automation {n:04}"), 1);
        channel.kind = ChannelKind::Automation;
        channel.pan = -1.0;
        channel.volume = 1.0;
        project.channels.push(channel);
        project.automations.push(Automation {
            channel: index,
            targets: vec![target::channel(
                (n % config.channels + 1) as u16,
                target::CHANNEL_VOLUME,
            )],
            points: (0..128)
                .map(|p| AutoPoint::new(p as f64 / 4.0, 0.3 + (p % 8) as f64 * 0.05))
                .collect(),
            header: vec![0; 21],
            tail: Vec::new(),
            lfo: Default::default(),
        });
    }

    let mut arrangement = flp::project::default_arrangement();
    arrangement.clips = (0..config.clips)
        .map(|n| {
            let source = if n % 50 == 0 {
                ClipSource::Channel((1 + config.channels + (n / 50) % config.automations) as u16)
            } else if n % 10 == 0 {
                ClipSource::Pattern(1)
            } else {
                ClipSource::Channel((1 + n % config.channels) as u16)
            };
            Clip::new((n * 24) as u32, 24, (n % 16) as u16, source)
        })
        .collect();
    project.arrangements = vec![arrangement];
    // The UI assigns stable IDs after creating or opening a project. Use the same
    // path so transport updates exercise the normal mixer ordering logic.
    session::control::ids::settle(&mut session::control::ids::Ids::default(), &mut project);
    project
}

fn new_session(project: Project, settings: SettingsStore, host_plugins: bool) -> Session {
    let mut session = Session::new(project, Transport::new(None), settings);
    if host_plugins {
        session.plugins = session::plugins::Plugins::builtins();
        session.plugins.set_rate(48_000);
    }
    session
}

#[derive(Clone, Copy, Default)]
struct Memory {
    resident: Option<u64>,
    process_peak_resident: Option<u64>,
    private: Option<u64>,
}

impl Memory {
    fn merge_max(&mut self, sample: Self) {
        fn maximum(a: &mut Option<u64>, b: Option<u64>) {
            if let Some(b) = b {
                *a = Some(a.map_or(b, |a| a.max(b)));
            }
        }
        maximum(&mut self.resident, sample.resident);
        maximum(
            &mut self.process_peak_resident,
            sample.process_peak_resident,
        );
        maximum(&mut self.private, sample.private);
    }

    fn describe(self) -> Value {
        json!({
            "sampled_peak_resident_bytes": self.resident,
            "process_peak_resident_bytes": self.process_peak_resident,
            "sampled_peak_private_bytes": self.private
        })
    }
}

#[cfg(target_os = "linux")]
fn memory() -> Memory {
    fn kb(text: &str, key: &str) -> Option<u64> {
        text.lines().find_map(|line| {
            line.strip_prefix(key)?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()?
                .checked_mul(1024)
        })
    }
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let smaps = fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let private = kb(&smaps, "Private_Clean:")
        .zip(kb(&smaps, "Private_Dirty:"))
        .map(|(clean, dirty)| clean.saturating_add(dirty));
    Memory {
        resident: kb(&status, "VmRSS:"),
        process_peak_resident: kb(&status, "VmHWM:"),
        private,
    }
}

#[cfg(windows)]
fn memory() -> Memory {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the extended structure starts with the base counters and advertises its full size.
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut counters).cast(), counters.cb)
            == 0
        {
            return Memory::default();
        }
        Memory {
            resident: Some(counters.WorkingSetSize as u64),
            process_peak_resident: Some(counters.PeakWorkingSetSize as u64),
            private: Some(counters.PrivateUsage as u64),
        }
    }
}

#[cfg(target_os = "macos")]
fn memory() -> Memory {
    // SAFETY: both APIs write into correctly sized local structures for this process.
    unsafe {
        let mut info: libc::proc_taskinfo = std::mem::zeroed();
        let size = std::mem::size_of_val(&info) as libc::c_int;
        let got = libc::proc_pidinfo(
            std::process::id() as libc::c_int,
            libc::PROC_PIDTASKINFO,
            0,
            (&raw mut info).cast(),
            size,
        );
        let mut usage: libc::rusage = std::mem::zeroed();
        let peak =
            (libc::getrusage(libc::RUSAGE_SELF, &mut usage) == 0).then_some(usage.ru_maxrss as u64);
        Memory {
            resident: (got == size).then_some(info.pti_resident_size),
            process_peak_resident: peak,
            private: None,
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn memory() -> Memory {
    Memory::default()
}

/// Samples process memory every 250 ms. The OS high-water mark is cumulative for the test process.
struct Monitor {
    stop: Arc<AtomicBool>,
    samples: Arc<Mutex<Memory>>,
    thread: Option<JoinHandle<()>>,
}

impl Monitor {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(Mutex::new(memory()));
        let (thread_stop, thread_samples) = (stop.clone(), samples.clone());
        let thread = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::Acquire) {
                std::thread::park_timeout(Duration::from_millis(250));
                thread_samples.lock().unwrap().merge_max(memory());
            }
        });
        Self {
            stop,
            samples,
            thread: Some(thread),
        }
    }

    fn finish(mut self) -> Memory {
        self.stop_thread();
        *self.samples.lock().unwrap()
    }

    fn stop_thread(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            thread.join().expect("memory sampler panicked");
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop_thread();
    }
}

fn latency_summary(mut values: Vec<f64>) -> Value {
    assert!(!values.is_empty());
    values.sort_by(f64::total_cmp);
    let p95 = (values.len() * 95).div_ceil(100).saturating_sub(1);
    json!({ "count": values.len(), "p50_ms": values[values.len() / 2], "p95_ms": values[p95], "max_ms": values[values.len() - 1] })
}

fn transport_updates(session: &Session, project: &Project, count: usize) -> Value {
    let mut project = project.clone();
    let started = Instant::now();
    session.transport.update(&project);
    let initial = milliseconds(started.elapsed());
    let mut levels = Vec::with_capacity(count);
    for n in 0..count {
        project.channels[0].volume = if n % 2 == 0 { 0.7 } else { 0.8 };
        let started = Instant::now();
        session.transport.update(&project);
        levels.push(milliseconds(started.elapsed()));
    }
    let mut structural = Vec::with_capacity(count);
    for n in 0..count {
        project.patterns[0].notes[0].key = if n % 2 == 0 { 61 } else { 60 };
        let started = Instant::now();
        session.transport.update(&project);
        structural.push(milliseconds(started.elapsed()));
    }
    json!({ "initial_dispatch_ms": initial, "level": latency_summary(levels), "structural": latency_summary(structural) })
}

fn run_once(dir: &Path, assets: &[PathBuf], config: Workload, iteration: usize) -> Value {
    let settings = SettingsStore::memory();
    let project = make_project(&settings, assets, config);
    let mut source = new_session(project, settings.clone(), false);
    let monitor = Monitor::start();
    let destination = dir.join(format!("project-{iteration}.hz"));

    let started = Instant::now();
    let snapshot =
        project_io::prepare_save_snapshot(&mut source, &destination, 1, Vec::new(), &mut |_| {})
            .expect("capture save snapshot");
    let capture_ms = milliseconds(started.elapsed());
    let writer = std::thread::spawn(move || {
        let started = Instant::now();
        let stages = std::cell::RefCell::new(Vec::new());
        let result = project_io::execute_save_snapshot_with_progress(
            snapshot,
            || false,
            |stage| {
                stages
                    .borrow_mut()
                    .push((format!("{stage:?}"), milliseconds(started.elapsed())))
            },
        );
        (result, stages.into_inner(), milliseconds(started.elapsed()))
    });
    let (saved, save_stages, save_worker_ms) = writer.join().expect("save worker panicked");
    let bytes = saved.expect("save synthetic project");
    let save_total_ms = milliseconds(started.elapsed());
    let updates = transport_updates(&source, &source.project, config.updates);
    drop(source);

    let started = Instant::now();
    let path = destination.clone();
    let reader = std::thread::spawn(move || {
        let started = Instant::now();
        let mut stages = Vec::new();
        let result = project_io::read_with_metadata_cancelled(
            &path,
            None,
            |stage, progress| {
                stages.push(json!({ "stage": stage, "progress": progress, "ms": milliseconds(started.elapsed()) }))
            },
            || false,
        );
        (result, stages, milliseconds(started.elapsed()))
    });
    let (opened, open_stages, open_worker_ms) = reader.join().expect("open worker panicked");
    let opened = opened.expect("read synthetic project");
    let open_progress_regressions = open_stages
        .windows(2)
        .filter(|pair| {
            pair[1]["progress"].as_f64().unwrap_or(0.0)
                < pair[0]["progress"].as_f64().unwrap_or(0.0)
        })
        .count();
    assert_eq!(
        opened.project.patterns[0].notes.len(),
        config.notes,
        "notes lost on roundtrip"
    );
    assert_eq!(
        opened.project.arrangements[0].clips.len(),
        config.clips,
        "clips lost on roundtrip"
    );
    assert_eq!(
        opened.project.automations.len(),
        config.automations,
        "automations lost on roundtrip"
    );

    let mut restored = new_session(session::projects::empty_project(&settings), settings, true);
    project_io::open_in_with_metadata(
        &mut restored,
        opened.file,
        opened.project,
        destination.clone(),
        opened.metadata,
    );
    project_io::start_loading(&mut restored);
    let adopt_ms = milliseconds(started.elapsed()) - open_worker_ms;
    let mut tick_times = Vec::new();
    let (mut last_progress, mut progress_regressions) = (0.0f32, 0usize);
    loop {
        assert!(
            started.elapsed() < Duration::from_secs(600),
            "project loading timed out"
        );
        if let Some(loading) = restored.loading.as_ref() {
            let progress = loading.progress();
            if progress + 1e-6 < last_progress {
                progress_regressions += 1;
            }
            last_progress = progress;
        }
        let tick = Instant::now();
        let done = session::loading::tick(&mut restored, false);
        tick_times.push(milliseconds(tick.elapsed()));
        if done == Some(true) || restored.loading.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let open_total_ms = milliseconds(started.elapsed());
    assert!(
        restored.plugins.sampler_failed.is_empty(),
        "some sampler instances failed to load"
    );
    drop(restored);

    // Request cancellation at the first HZ read stage. The current HZ reader may
    // finish a substantial amount of work before it observes the request.
    let cancelled_at = Cell::new(None);
    let result = project_io::read_with_metadata_cancelled(
        &destination,
        None,
        |stage, _| {
            if stage == "Reading HZ container" && cancelled_at.get().is_none() {
                cancelled_at.set(Some(Instant::now()));
            }
        },
        || cancelled_at.get().is_some(),
    );
    let cancel_open_ms = milliseconds(
        cancelled_at
            .get()
            .expect("HZ read stage not reported")
            .elapsed(),
    );
    assert!(result.is_err(), "cancelled open unexpectedly succeeded");

    let settings = SettingsStore::memory();
    let mut source = new_session(make_project(&settings, assets, config), settings, false);
    let cancel_target = dir.join(format!("cancelled-{iteration}.hz"));
    let snapshot =
        project_io::prepare_save_snapshot(&mut source, &cancel_target, 2, Vec::new(), &mut |_| {})
            .expect("capture cancelled save");
    let cancelled_at = Cell::new(None);
    let result = project_io::execute_save_snapshot_with_progress(
        snapshot,
        || cancelled_at.get().is_some(),
        |stage| {
            if stage == SaveStage::Writing {
                cancelled_at.set(Some(Instant::now()));
            }
        },
    );
    let cancel_save_ms = milliseconds(
        cancelled_at
            .get()
            .expect("save writing stage not reported")
            .elapsed(),
    );
    assert!(
        result.is_err() && !cancel_target.exists(),
        "cancelled save installed a destination"
    );

    let memory = monitor.finish();
    json!({
        "iteration": iteration, "workload": config.describe(), "file_bytes": bytes,
        "save": { "capture_ms": capture_ms, "worker_ms": save_worker_ms, "total_ms": save_total_ms, "stages": save_stages },
        "open": { "worker_ms": open_worker_ms, "adopt_and_dispatch_ms": adopt_ms, "total_ms": open_total_ms,
                  "stages": open_stages, "read_progress_regressions": open_progress_regressions,
                  "loading_progress_regressions": progress_regressions, "loading_ticks": latency_summary(tick_times) },
        "cancel": { "open_ms": cancel_open_ms, "save_ms": cancel_save_ms },
        "transport": updates, "memory": memory.describe()
    })
}

/// Controls: HAZE_BENCH_CHANNELS, HAZE_BENCH_ASSETS, HAZE_BENCH_CLIPS,
/// HAZE_BENCH_NOTES, HAZE_BENCH_AUTOMATIONS, HAZE_BENCH_FRAMES,
/// HAZE_BENCH_UPDATES and HAZE_BENCH_REPEAT (default 3).
#[test]
#[ignore = "large synthetic project benchmark; run explicitly in release mode"]
fn large_project_io() {
    let config = Workload::from_env();
    let repeat = std::env::var("HAZE_BENCH_REPEAT")
        .map_or(3, |value| value.parse::<usize>().expect("invalid repeat"));
    assert!(
        (1..=20).contains(&repeat),
        "HAZE_BENCH_REPEAT must be between 1 and 20"
    );
    let dir = tempfile::tempdir().expect("create benchmark directory");
    let assets = make_assets(dir.path(), config);
    for iteration in 0..repeat {
        let report = run_once(dir.path(), &assets, config, iteration);
        eprintln!("HAZE_LARGE_BENCH {report}");
    }
}

#[test]
fn synthetic_project_roundtrips_and_cancellation_is_observed() {
    let config = Workload {
        channels: 2,
        assets: 2,
        clips: 12,
        notes: 16,
        automations: 1,
        frames: 1024,
        updates: 2,
    };
    let dir = tempfile::tempdir().unwrap();
    let assets = make_assets(dir.path(), config);
    let report = run_once(dir.path(), &assets, config, 0);
    assert_eq!(report["workload"]["clips"], 12);
    assert!(report["cancel"]["open_ms"].is_number());
    assert!(report["cancel"]["save_ms"].is_number());
}

#[test]
fn synthetic_project_has_stable_object_ids() {
    let config = Workload {
        channels: 2,
        assets: 2,
        clips: 12,
        notes: 16,
        automations: 1,
        frames: 1024,
        updates: 2,
    };
    let settings = SettingsStore::memory();
    let assets = [PathBuf::from("a.wav"), PathBuf::from("b.wav")];
    let project = make_project(&settings, &assets, config);
    let ids = project
        .channels
        .iter()
        .map(|c| c.id)
        .chain(project.mixer.iter().map(|m| m.id))
        .chain(project.patterns.iter().map(|p| p.id))
        .chain(project.arrangements.iter().map(|a| a.id))
        .chain(
            project
                .arrangements
                .iter()
                .flat_map(|a| a.clips.iter().map(|c| c.id)),
        );
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        assert!(
            !id.is_none() && seen.insert(id.0),
            "missing or duplicate object ID"
        );
    }
}
