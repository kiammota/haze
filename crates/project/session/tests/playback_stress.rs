// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Ten minutes of real playback and live edits through the private PulseAudio server.
//! Short runs are smoke tests and cannot satisfy the ten-minute target.
//! Run via `python3 -m eng.scripts.validation.linux_playback_stress`.
#![cfg(all(target_os = "linux", feature = "device", feature = "test-util"))]

use std::f64::consts::TAU;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use engine::PlayMode;
use model::{MixerTrack, Note, Pattern, Project};
use serde_json::json;
use session::audio_cfg::{self, AudioCfg};
use session::transport::Transport;

const RATE: u32 = 48_000;
const TARGET_SECONDS: u64 = 600;
const EDIT_INTERVAL: Duration = Duration::from_millis(250);
const TRACKS: u16 = 12;
const ALSA_CONFIG: &str = "pcm.!default { type null }\n";

/// Refuse to open *any* stream unless the entire endpoint is the private null server.
fn private_endpoint() -> (PathBuf, String, cpal::Device, AudioCfg) {
    let socket = PathBuf::from(
        std::env::var_os("HAZE_VIRTUAL_AUDIO_SOCKET").expect("run the validation wrapper"),
    );
    assert!(socket.is_absolute(), "private socket must be absolute");
    let root = socket.parent().expect("socket directory");
    let meta = std::fs::symlink_metadata(&socket).expect("private socket metadata");
    let dir = std::fs::symlink_metadata(root).expect("private directory metadata");
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    assert!(
        meta.file_type().is_socket() && meta.uid() == uid,
        "expected a private Unix socket"
    );
    assert!(
        dir.is_dir() && dir.uid() == uid && dir.mode() & 0o077 == 0,
        "expected a private directory"
    );
    assert_eq!(
        std::env::var("PULSE_SERVER").as_deref(),
        Ok(&format!("unix:{}", socket.display())[..])
    );
    // If PulseAudio fails, Haze can fall back to ALSA. Its only PCM must be null.
    assert_eq!(
        std::env::var_os("ALSA_CONFIG_PATH").as_deref(),
        Some(root.join("alsa.conf").as_os_str())
    );
    assert_eq!(
        std::fs::read_to_string(root.join("alsa.conf")).expect("private ALSA configuration"),
        ALSA_CONFIG
    );
    assert!(
        session::device::sim::config().is_none(),
        "simulated output is not a real playback test"
    );
    let sink = std::env::var("HAZE_VIRTUAL_AUDIO_SINK").expect("private sink name");
    let suffix = sink.strip_prefix("haze_probe_").expect("private sink name");
    assert!(
        suffix.len() == 16 && suffix.bytes().all(|c| c.is_ascii_hexdigit()),
        "invalid private sink name"
    );
    let monitor_name = format!("{sink}.monitor");
    let host = cpal::host_from_id(cpal::HostId::PulseAudio).expect("private PulseAudio server");
    let devices: Vec<_> = host.devices().expect("enumerate private server").collect();
    assert_eq!(
        devices.len(),
        2,
        "private server must expose only the null sink and monitor"
    );
    let mut output = None;
    let mut input = None;
    for device in devices {
        let id = device.id().expect("device ID");
        if id.id() == sink && device.supports_output() && output.is_none() {
            output = Some(device);
        } else if id.id() == monitor_name && device.supports_input() && input.is_none() {
            input = Some(device);
        } else {
            panic!("unexpected device {id}; refusing to open streams");
        }
    }
    let output = output.expect("private null sink");
    let input = input.expect("private null sink monitor");
    let cfg = AudioCfg {
        device: Some(audio_cfg::device_name(&output)),
        rate: Some(RATE),
        ..AudioCfg::default()
    };
    let resolved = audio_cfg::output(&cfg).expect("resolve Haze output");
    assert_eq!(
        resolved.host,
        cpal::HostId::PulseAudio.name(),
        "Haze selected another host"
    );
    assert_eq!(
        resolved.device.id().expect("resolved device ID").id(),
        sink,
        "Haze selected another sink"
    );
    assert_eq!(
        resolved.config.sample_rate, RATE,
        "private sink must run at 48 kHz"
    );
    (root.to_owned(), sink, input, cfg)
}

fn project(sample: &Path) -> Project {
    let channels = (0..TRACKS)
        .map(|i| {
            let mut channel = session::projects::sampler_channel(i, &format!("Stress {i}"), i + 1);
            channel.sample_path = Some(sample.to_string_lossy().into_owned());
            channel.volume = 0.22;
            channel.pan = (f64::from(i) / f64::from(TRACKS - 1) - 0.5) * 0.7;
            channel
        })
        .collect();
    let mut notes: Vec<_> = (0..TRACKS)
        .flat_map(|track| {
            (0..64u32).map(move |step| {
                let position = step * 24 + u32::from(track) * 2;
                Note {
                    length: 18,
                    key: 55 + ((u32::from(track) * 7 + step * 3) % 24) as u16,
                    velocity: 70 + ((step + u32::from(track)) % 25) as u8,
                    ..Note::step(track, position)
                }
            })
        })
        .collect();
    notes.sort_by_key(|n| n.position);
    Project {
        ppq: 96,
        tempo: Some(120.0),
        channels,
        mixer: (0..=TRACKS).map(MixerTrack::new).collect(),
        patterns: vec![Pattern {
            number: 1,
            length: Some(1536),
            notes,
            ..Pattern::default()
        }],
        ..Project::default()
    }
}

#[derive(Default)]
struct Monitor {
    frames: AtomicU64,
    audible: AtomicU64,
    non_finite: AtomicU64,
    peak: AtomicU32,
}

#[derive(Clone, Copy)]
struct Resources {
    cpu_seconds: f64,
    peak_rss_kib: u64,
    threads: u64,
}

fn resources() -> Resources {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage initializes the provided buffer on success.
    assert_eq!(
        unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) },
        0,
        "getrusage"
    );
    let usage = unsafe { usage.assume_init() };
    let seconds = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1_000_000.0;
    let status = std::fs::read_to_string("/proc/self/status").expect("process status");
    let threads = status
        .lines()
        .find_map(|line| line.strip_prefix("Threads:")?.trim().parse().ok());
    Resources {
        cpu_seconds: seconds(usage.ru_utime) + seconds(usage.ru_stime),
        peak_rss_kib: usage.ru_maxrss as u64,
        threads: threads.expect("process thread count"),
    }
}

#[test]
#[ignore = "requires the private PulseAudio server started by linux_playback_stress"]
fn playback_during_live_edits() {
    let seconds = match std::env::var("HAZE_PLAYBACK_STRESS_SECONDS") {
        Ok(value) => value
            .parse::<u64>()
            .expect("playback duration in whole seconds"),
        Err(std::env::VarError::NotPresent) => TARGET_SECONDS,
        Err(error) => panic!("invalid playback duration: {error}"),
    };
    assert!(
        (1..=TARGET_SECONDS).contains(&seconds),
        "playback duration must be 1..=600 seconds"
    );
    let duration = Duration::from_secs(seconds);
    // Native audio operations and stream destruction may block. Keep a hard bound on them.
    let (done, watchdog) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        if let Err(mpsc::RecvTimeoutError::Timeout) =
            watchdog.recv_timeout(duration + Duration::from_secs(120))
        {
            eprintln!("PLAYBACK_STRESS=FAIL reason=watchdog_timeout");
            std::process::exit(1);
        }
    });

    let (root, _sink, input, cfg) = private_endpoint();
    // This isolated test uses the same scheduling requests as the application.
    // The ordinary test suite keeps promotions disabled.
    session::rt::enable_in_tests();
    // test-util suppresses writes to the user's audio settings.
    let expected_name = cfg.device.clone().expect("private sink name");
    cfg.apply();
    let scratch = tempfile::Builder::new()
        .prefix("playback-")
        .tempdir_in(root)
        .expect("private scratch directory");
    let sample = scratch.path().join("stress.wav");
    let audio: Vec<_> = (0..RATE * 2)
        .flat_map(|i| {
            let t = f64::from(i) / f64::from(RATE);
            [
                (0.10 * (TAU * 110.0 * t).sin()) as f32,
                (0.10 * (TAU * 165.0 * t).sin()) as f32,
            ]
        })
        .collect();
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&sample).expect("create sample"),
        RATE,
        &audio,
    )
    .expect("write sample");
    drop(audio);
    let mut project = project(&sample);
    let transport = Transport::new(None);
    let monitor = Arc::new(Monitor::default());
    let (errors, received) = mpsc::sync_channel::<String>(4);
    let stream = input
        .build_input_stream(
            cpal::StreamConfig {
                channels: 2,
                sample_rate: RATE,
                buffer_size: cpal::BufferSize::Default,
            },
            {
                let monitor = monitor.clone();
                move |data: &[f32], _| {
                    let mut audible = 0;
                    let mut invalid = 0;
                    let mut peak = 0.0f32;
                    for frame in data.as_chunks::<2>().0 {
                        let mut signal = false;
                        for &sample in frame {
                            if sample.is_finite() {
                                peak = peak.max(sample.abs());
                                signal |= sample.abs() > 1e-4;
                            } else {
                                invalid += 1;
                            }
                        }
                        audible += u64::from(signal);
                    }
                    monitor
                        .frames
                        .fetch_add((data.len() / 2) as u64, Ordering::Relaxed);
                    monitor.audible.fetch_add(audible, Ordering::Relaxed);
                    monitor.non_finite.fetch_add(invalid, Ordering::Relaxed);
                    monitor.peak.fetch_max(peak.to_bits(), Ordering::Relaxed);
                }
            },
            move |error| {
                let _ = errors.try_send(error.to_string());
            },
            Some(Duration::from_secs(5)),
        )
        .expect("open private monitor");
    transport.play(&project, PlayMode::Pattern(1), 0.0);
    let opening = Instant::now();
    while transport.opened().is_none() && opening.elapsed() < Duration::from_secs(15) {
        if let Some(error) = transport.take_error() {
            panic!("playback failed to open: {error}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let info = transport.opened().expect("Haze did not open its output");
    assert_eq!(
        info.host,
        cpal::HostId::PulseAudio.name(),
        "unexpected output host"
    );
    assert_eq!(info.name, expected_name, "unexpected output device");
    assert_eq!(info.rate, RATE, "unexpected output rate");
    stream.play().expect("start private monitor");
    let warmup = Instant::now();
    while monitor.audible.load(Ordering::Relaxed) == 0 && warmup.elapsed() < Duration::from_secs(15)
    {
        if let Ok(error) = received.try_recv() {
            panic!("private monitor failed: {error}");
        }
        if let Some(error) = transport.take_error() {
            panic!("playback failed: {error}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        monitor.audible.load(Ordering::Relaxed) > 0,
        "no playback reached the private monitor"
    );

    let start = Instant::now();
    let startup_callback = session::device::take_callback_timing();
    let startup_render_max = transport.take_render_max_ns();
    let startup_slot = transport.take_slot_timing();
    let initial = resources();
    let mut max_threads = initial.threads;
    let mut peak_rss = initial.peak_rss_kib;
    let (underruns, heard, guard) = (
        transport.underruns(),
        transport.heard_dropouts(),
        session::device::guard_trips(),
    );
    let initial_drops = transport.drops();
    let frames = monitor.frames.load(Ordering::Relaxed);
    let mut last_audible = monitor.audible.load(Ordering::Relaxed);
    let mut last_signal = start;
    let mut next_edit = start;
    let mut next_sample = start;
    let mut next_log = start + Duration::from_secs(30);
    let mut edits = 0u64;
    let mut note_edits = 0u64;
    let mut failure = None;
    let mut first_dropout = None;
    while start.elapsed() < duration {
        let now = Instant::now();
        if first_dropout.is_none() && transport.underruns() > underruns {
            let drops = transport.drops();
            let callback = session::device::callback_timing();
            let slot = transport.slot_timing();
            first_dropout = Some(json!({
                "seconds": start.elapsed().as_secs_f64(), "feeder": drops.feeder,
                "plugin": drops.plugin, "device": drops.device, "render_load": transport.load(),
                "render_max_ns": transport.render_max_ns(),
                "feeder_slot_wait_max_ns": slot.feeder_wait_ns,
                "feeder_slot_hold_max_ns": slot.feeder_hold_ns,
                "control_slot_hold_max_ns": slot.control_hold_ns,
                "priority_inheritance": slot.priority_inheritance,
                "callback_max_work_ns": callback.max_work_ns, "callback_max_gap_ns": callback.max_gap_ns,
            }));
            eprintln!(
                "playback stress first dropout: {}",
                first_dropout.as_ref().unwrap()
            );
        }
        if let Ok(error) = received.try_recv() {
            failure = Some(format!("private monitor: {error}"));
            break;
        }
        if let Some(error) = transport.take_error() {
            failure = Some(format!("transport: {error}"));
            break;
        }
        if !transport.playing()
            || transport.opened().is_none_or(|d| {
                d.host != cpal::HostId::PulseAudio.name() || d.name != expected_name
            })
        {
            failure = Some("playback stopped or output changed".to_owned());
            break;
        }
        if monitor.non_finite.load(Ordering::Relaxed) != 0 {
            failure = Some("non-finite monitor samples".to_owned());
            break;
        }
        if now >= next_edit {
            // Mixer faders use the live-edit path. Note edits also exercise graph rebuilding.
            let track = (edits as usize % usize::from(TRACKS)) + 1;
            project.mixer[track].volume = Some(if (edits / u64::from(TRACKS)).is_multiple_of(2) {
                0.68
            } else {
                0.78
            });
            if edits.is_multiple_of(8) {
                project.patterns[0].notes[0].key =
                    if note_edits.is_multiple_of(2) { 67 } else { 60 };
                note_edits += 1;
            }
            transport.update(&project);
            edits += 1;
            next_edit = now + EDIT_INTERVAL;
        }
        if now >= next_sample {
            let r = resources();
            max_threads = max_threads.max(r.threads);
            peak_rss = peak_rss.max(r.peak_rss_kib);
            let audible = monitor.audible.load(Ordering::Relaxed);
            if audible > last_audible {
                last_audible = audible;
                last_signal = now;
            } else if now.duration_since(last_signal) > Duration::from_secs(5) {
                failure = Some("private monitor was silent for over five seconds".to_owned());
                break;
            }
            next_sample = now + Duration::from_secs(1);
        }
        if now >= next_log {
            eprintln!(
                "playback stress: {}s, {edits} edits, {} underruns, {} heard dropouts",
                start.elapsed().as_secs(),
                transport.underruns().saturating_sub(underruns),
                transport.heard_dropouts().saturating_sub(heard)
            );
            next_log = now + Duration::from_secs(30);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let elapsed = start.elapsed().as_secs_f64();
    let final_resources = resources();
    peak_rss = peak_rss.max(final_resources.peak_rss_kib);
    max_threads = max_threads.max(final_resources.threads);
    let measured_underruns = transport.underruns().saturating_sub(underruns);
    let measured_heard = transport.heard_dropouts().saturating_sub(heard);
    let drops = transport.drops();
    let guard_trips = session::device::guard_trips().saturating_sub(guard);
    let monitor_frames = monitor
        .frames
        .load(Ordering::Relaxed)
        .saturating_sub(frames);
    if failure.is_none()
        && (measured_underruns != 0
            || measured_heard != 0
            || guard_trips != 0
            || monitor.non_finite.load(Ordering::Relaxed) != 0)
    {
        failure = Some(
            "underruns, heard dropouts, listening guard trips, or non-finite samples".to_owned(),
        );
    }
    let expected_frames = u64::from(RATE) * seconds;
    // Allow one second (or 1% on long runs) for monitor block latency, with a 90% minimum.
    let minimum_frames = expected_frames
        .saturating_sub((expected_frames / 100).max(u64::from(RATE)))
        .max(expected_frames * 9 / 10);
    let minimum_edits = seconds * 3;
    if failure.is_none()
        && (elapsed < duration.as_secs_f64()
            || monitor_frames < minimum_frames
            || edits < minimum_edits
            || note_edits < minimum_edits.div_ceil(8))
    {
        failure = Some("insufficient real playback or monitor frames".to_owned());
    }
    let cpu_seconds = (final_resources.cpu_seconds - initial.cpu_seconds).max(0.0);
    let callback = session::device::take_callback_timing();
    let slot = transport.take_slot_timing();
    let (feeder_realtime, callback_realtime) = session::rt::roles();
    // Keep the report flat for the validation wrapper while limiting each JSON macro's size.
    let mut report = serde_json::Map::new();
    for section in [
        json!({
            "outcome": if failure.is_none() { "PASS" } else { "FAIL" }, "reason": failure,
            "mode": if seconds == TARGET_SECONDS { "full" } else { "smoke" }, "requested_seconds": seconds,
            "ten_minute_target_met": seconds == TARGET_SECONDS && failure.is_none(),
            "seconds": elapsed, "sample_rate": info.rate, "device_block_frames": transport.block(),
            "tracks": TRACKS, "notes": project.patterns[0].notes.len(), "edits": edits, "note_edits": note_edits,
        }),
        json!({
            "underruns": measured_underruns, "heard_dropouts": measured_heard, "guard_trips": guard_trips,
            "feeder_dropouts": drops.feeder.saturating_sub(initial_drops.feeder),
            "plugin_dropouts": drops.plugin.saturating_sub(initial_drops.plugin),
            "device_dropouts": drops.device.saturating_sub(initial_drops.device), "render_load": transport.load(),
            "underruns_total": transport.underruns(), "heard_dropouts_total": transport.heard_dropouts(),
            "monitor_frames": monitor_frames, "monitor_peak": f32::from_bits(monitor.peak.load(Ordering::Relaxed)),
            "non_finite_samples": monitor.non_finite.load(Ordering::Relaxed),
        }),
        json!({
            "first_dropout": first_dropout, "callback_count": callback.callbacks,
            "callback_max_work_ns": callback.max_work_ns, "callback_max_gap_ns": callback.max_gap_ns,
            "feeder_realtime": feeder_realtime, "callback_realtime": callback_realtime,
            "render_max_tick_ns": transport.take_render_max_ns(),
            "feeder_slot_wait_max_ns": slot.feeder_wait_ns, "feeder_slot_hold_max_ns": slot.feeder_hold_ns,
            "control_slot_hold_max_ns": slot.control_hold_ns, "priority_inheritance": slot.priority_inheritance,
            "startup_control_slot_hold_max_ns": startup_slot.control_hold_ns,
            "startup_callback_max_gap_ns": startup_callback.max_gap_ns, "startup_render_max_tick_ns": startup_render_max,
        }),
        json!({
            "process_cpu_seconds": cpu_seconds, "process_cpu_percent_one_core": 100.0 * cpu_seconds / elapsed,
            "process_peak_rss_kib_lifetime": peak_rss, "process_max_observed_threads": max_threads,
        }),
    ] {
        let serde_json::Value::Object(fields) = section else {
            unreachable!("report section must be an object")
        };
        report.extend(fields);
    }
    let report = serde_json::Value::Object(report);
    println!("\nPLAYBACK_STRESS_REPORT={report}");
    transport.stop();
    drop(transport);
    drop(stream);
    drop(scratch);
    let _ = done.send(());
    assert!(failure.is_none(), "playback stress failed: {failure:?}");
}
