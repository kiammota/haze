// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Opt-in measurement of Play through the Windows shared output and WASAPI loopback.
//! Run with `cargo test -p session --test wasapi_play_latency --features test-util -- --ignored --nocapture`.
#![cfg(all(windows, feature = "device", feature = "test-util"))]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use engine::PlayMode;
use engine::play_trace::{self as trace, Mark, Span, Work};
use session::transport::Transport;

/// Separates a plugin's own attack from host pipeline delay without using the system mix.
#[test]
#[ignore = "requires HAZE_LATENCY_PLUGIN and HAZE_LATENCY_WORKER"]
fn profile_isolated_instrument_onset() {
    use engine::{Instrument, RenderMode};
    use host::Plugin;
    let path = std::env::var_os("HAZE_LATENCY_PLUGIN")
        .expect("set HAZE_LATENCY_PLUGIN to a VST3 instrument");
    let worker = std::env::var_os("HAZE_LATENCY_WORKER")
        .expect("set HAZE_LATENCY_WORKER to isolation_smoke.exe");
    host::isolation::set_worker_executable_override(Some(worker.into()));
    let library = host::isolation::IsolatedLibrary::scan_and_open(
        host::Format::Vst3,
        std::path::Path::new(&path),
    )
    .expect("open VST3");
    let descriptor = library
        .plugins()
        .iter()
        .find(|p| p.is_instrument())
        .expect("instrument");
    let mut offline_onset = None;
    for (mode, buffered) in [
        (
            RenderMode::Offline {
                high_quality: false,
            },
            false,
        ),
        (RenderMode::Live, false),
        (RenderMode::Live, true),
    ] {
        let mut plugin = library
            .create_isolated(&descriptor.id)
            .expect("create isolated instrument");
        assert!(plugin.activate(48_000));
        plugin.set_render_mode(mode);
        plugin.note_on(0, 60, 100.0 / 128.0);
        let mut onset = None;
        let mut peak = 0.0f32;
        let start = Instant::now();
        for block in 0..150 {
            let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
            if buffered {
                plugin.process_buffered(48_000, &mut left, &mut right);
            } else {
                plugin.process(48_000, &mut left, &mut right);
            }
            for (i, (&l, &r)) in left.iter().zip(&right).enumerate() {
                let value = l.abs().max(r.abs());
                peak = peak.max(value);
                if value > 0.0005 && onset.is_none() {
                    onset = Some(block * 256 + i);
                }
            }
            if mode == RenderMode::Live && !buffered {
                let deadline =
                    start + Duration::from_secs_f64((block + 1) as f64 * 256.0 / 48_000.0);
                std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            }
        }
        let delay = if buffered {
            plugin.reported_delay_buffered()
        } else {
            plugin.reported_delay()
        };
        eprintln!(
            "{mode:?}, buffered={buffered}: onset frames {onset:?}, peak {peak}, reported delay {delay} frames"
        );
        assert!(onset.is_some(), "plugin produced no signal");
        if mode != RenderMode::Live {
            offline_onset = onset;
        } else if buffered {
            assert!(
                onset.unwrap() <= offline_onset.unwrap() + 64,
                "buffered rendering added an avoidable pipeline delay"
            );
        }
    }
}

#[test]
#[ignore = "plays an audible tone on the default Windows output and records its loopback"]
fn measure_real_output_after_idle() {
    let host = cpal::default_host();
    let output = host.default_output_device().expect("default output device");
    let config = output.default_output_config().expect("output config");
    assert_eq!(
        config.sample_format(),
        cpal::SampleFormat::F32,
        "loopback test requires f32"
    );
    let rate = config.sample_rate();
    assert_eq!(
        rate, 48_000,
        "loopback correlation currently requires 48 kHz"
    );
    let channels = usize::from(config.channels());
    let clock = Instant::now();
    let armed = Arc::new(AtomicBool::new(false));
    let captured = Arc::new(Mutex::new(Vec::<(u64, Vec<f32>)>::new()));
    let stream = output
        .build_input_stream(
            config.into(),
            {
                let armed = armed.clone();
                let captured = captured.clone();
                move |data: &[f32], _| {
                    if armed.load(Ordering::Acquire)
                        && let Ok(mut blocks) = captured.lock()
                    {
                        blocks.push((
                            clock.elapsed().as_micros() as u64,
                            data.chunks_exact(channels).map(|frame| frame[0]).collect(),
                        ));
                    }
                }
            },
            |e| eprintln!("loopback: {e}"),
            None,
        )
        .expect("WASAPI loopback");
    stream.play().expect("start loopback");
    let path = std::env::temp_dir().join(format!("haze-loopback-{}.wav", std::process::id()));
    // A deterministic, band-limited noise burst identifies the beginning of the
    // test signal in the system mix. A periodic tone can match at many offsets.
    let mut noise_state = 0x6d2b_79f5u32;
    let (mut noise_low, mut noise_smooth) = (0.0f32, 0.0f32);
    let samples: Vec<f32> = (0..96_000)
        .flat_map(|i| {
            let t = i as f32 / 48_000.0;
            noise_state ^= noise_state << 13;
            noise_state ^= noise_state >> 17;
            noise_state ^= noise_state << 5;
            let noise = noise_state as f32 / u32::MAX as f32 * 2.0 - 1.0;
            noise_low += 0.35 * (noise - noise_low);
            noise_smooth += 0.35 * (noise_low - noise_smooth);
            let v = if i < 4_800 {
                0.4 * noise_smooth
            } else {
                0.2 * (std::f32::consts::TAU * 440.0 * t).sin()
            };
            [v, v]
        })
        .collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &samples)
        .unwrap();
    let mut project = session::projects::test_project();
    let ch = project.channels[0].index;
    project.channels[0].sample_path = Some(path.to_string_lossy().into_owned());
    let isolated = std::env::var_os("HAZE_LATENCY_PLUGIN").map(|path| {
        use host::Plugin;
        let worker = std::env::var_os("HAZE_LATENCY_WORKER")
            .expect("set HAZE_LATENCY_WORKER to isolation_smoke.exe");
        host::isolation::set_worker_executable_override(Some(worker.into()));
        let library = host::isolation::IsolatedLibrary::scan_and_open(
            host::Format::Vst3,
            std::path::Path::new(&path),
        )
        .expect("open VST3");
        let descriptor = library
            .plugins()
            .iter()
            .find(|p| p.is_instrument())
            .expect("instrument");
        let mut plugin = library
            .create_isolated(&descriptor.id)
            .expect("create isolated instrument");
        assert!(plugin.activate(48_000));
        project.channels[0].kind = model::ChannelKind::Plugin;
        project.channels[0].sample_path = None;
        Arc::new(Mutex::new(plugin)) as engine::SharedInstrument
    });
    let count = std::env::var("HAZE_LATENCY_NOTES")
        .ok()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let empty = std::env::var_os("HAZE_LATENCY_EMPTY").is_some();
    project.patterns[0].notes = (0..count)
        .map(|i| model::Note {
            length: 24,
            ..model::Note::step(ch, 192 + i * 48)
        })
        .collect();
    if empty {
        project.patterns[0].notes.clear();
    } else {
        // A changing pitch makes the loopback reference identifiable even for
        // sustained synthesizers whose waveforms repeat every few milliseconds.
        if isolated.is_some() {
            for (tick, key) in [(96, 60), (108, 67), (120, 72), (132, 64)] {
                project.patterns[0].notes.push(model::Note {
                    length: 8,
                    key,
                    ..model::Note::step(ch, tick)
                });
            }
        } else {
            project.patterns[0].notes.push(model::Note {
                length: 192,
                ..model::Note::step(ch, 96)
            });
        }
    }
    let mut session = session::session::Session::new(
        project,
        Transport::new(None),
        session::settings_file::SettingsStore::memory(),
    );
    if let Some(plugin) = isolated {
        session.transport.set_instruments(vec![(0, plugin)]);
    }
    session.sync_live();
    let deadline = Instant::now() + Duration::from_secs(8);
    while session.transport.opened().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        session.transport.opened().is_some(),
        "device did not open: {:?}",
        session.transport.take_error()
    );
    eprintln!("output: {:?}", session.transport.opened());
    let idle_ms = std::env::var("HAZE_LATENCY_IDLE_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(2000);
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(idle_ms));
        captured.lock().unwrap().clear();
        let start = clock.elapsed().as_micros() as u64;
        trace::begin();
        assert!(
            trace::active(),
            "set HAZE_PLAY_TRACE=1 for loopback correlation"
        );
        armed.store(true, Ordering::Release);
        // Match the pattern Play path in the UI, including its project expansion.
        let controls = Span::new(Work::Controls);
        session::init::apply(&mut session);
        drop(controls);
        trace::mark(Mark::ControlsReady);
        let project = Span::new(Work::Project);
        let playback = session::edit::rack::playback_snapshot(&mut session);
        drop(project);
        trace::mark(Mark::ProjectReady);
        session.transport.set_loop(None);
        session
            .transport
            .play_shared_counted(playback, PlayMode::Pattern(1), 96.0, 0);
        if empty {
            std::thread::sleep(Duration::from_millis(100));
            eprintln!("Empty pattern: silence expected");
            trace::report();
            session.transport.stop();
            continue;
        }
        std::thread::sleep(Duration::from_millis(600));
        armed.store(false, Ordering::Release);
        let blocks = captured.lock().unwrap();
        let (at, score) = correlate_loopback(&trace::captured_output(), &blocks, rate)
            .expect("no device reference or loopback samples");
        let candidate = clock + Duration::from_micros(at);
        let callback = trace::timestamp(Mark::FirstSample);
        let playback = trace::timestamp(Mark::DevicePlayback);
        // Loopback can contain unrelated system audio or dropped blocks.
        let plausible = callback.is_some_and(|t| candidate >= t)
            && playback.is_some_and(|t| candidate <= t + Duration::from_millis(50));
        if score < 0.8 || at < start || !plausible {
            eprintln!(
                "WASAPI loopback inconclusive (correlation {score:.3}); system audio, clock estimates or dropped blocks may interfere"
            );
        } else {
            trace::mark_at(Mark::Loopback, candidate);
            eprintln!(
                "WASAPI loopback candidate: {:.2} ms, correlation {score:.3}",
                (at - start) as f64 / 1000.0
            );
        }
        trace::report();
        drop(blocks);
        session.transport.stop();
    }
    drop(session);
    drop(stream);
    let _ = std::fs::remove_file(path);
}

/// Match the device's actual first signal to the loopback, rejecting unrelated system audio.
fn correlate_loopback(
    reference: &[f32],
    blocks: &[(u64, Vec<f32>)],
    rate: u32,
) -> Option<(u64, f64)> {
    let template = reference.get(..512)?;
    let samples: Vec<f32> = blocks.iter().flat_map(|(_, b)| b.iter().copied()).collect();
    let mut scores = Vec::with_capacity(samples.len().saturating_sub(template.len()));
    for window in samples.windows(template.len()) {
        let (mut dot, mut a, mut b) = (0.0f64, 0.0f64, 0.0f64);
        for (&x, &y) in template.iter().step_by(4).zip(window.iter().step_by(4)) {
            let (x, y) = (f64::from(x), f64::from(y));
            dot += x * y;
            a += x * x;
            b += y * y;
        }
        let score = dot / (a * b).sqrt().max(1e-12);
        scores.push(score);
    }
    let best = scores.iter().copied().reduce(f64::max)?;
    // Prefer the first strong local peak. Periodic instruments can match again
    // later, and a loopback underrun can reduce the first match's score.
    let mut offset = scores
        .windows(3)
        .position(|s| s[1] >= best * 0.98 && s[1] >= s[0] && s[1] >= s[2])?
        + 1;
    let score = scores[offset];
    for (end_us, block) in blocks {
        if offset < block.len() {
            let back = (block.len() - offset) as u64 * 1_000_000 / u64::from(rate);
            return Some((end_us.saturating_sub(back), score));
        }
        offset -= block.len();
    }
    None
}
