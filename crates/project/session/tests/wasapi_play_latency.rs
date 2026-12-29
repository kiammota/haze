// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Opt-in measurement of Play through the Windows shared output and WASAPI loopback.
//! Run with `cargo test -p session --test wasapi_play_latency --features test-util -- --ignored --nocapture`.
#![cfg(all(windows, feature = "device", feature = "test-util"))]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use engine::PlayMode;
use engine::play_trace::{self as trace, Mark, Span, Work};
use session::transport::Transport;

#[test]
#[ignore = "plays an audible tone on the default Windows output and records its loopback"]
fn measure_real_output_after_idle() {
    let host = cpal::default_host();
    let output = host.default_output_device().expect("default output device");
    let config = output.default_output_config().expect("output config");
    assert_eq!(config.sample_format(), cpal::SampleFormat::F32, "loopback test requires f32");
    let clock = Instant::now();
    let armed = Arc::new(AtomicBool::new(false));
    let first = Arc::new(AtomicU64::new(u64::MAX));
    let stream = output
        .build_input_stream(
            config.into(),
            {
                let armed = armed.clone();
                let first = first.clone();
                move |data: &[f32], _| {
                    if armed.load(Ordering::Acquire) && data.iter().any(|s| s.abs() > 0.025) {
                        first.fetch_min(clock.elapsed().as_micros() as u64, Ordering::Release);
                        trace::mark(Mark::Loopback);
                    }
                }
            },
            |e| eprintln!("loopback: {e}"),
            None,
        )
        .expect("WASAPI loopback");
    stream.play().expect("start loopback");
    let path = std::env::temp_dir().join(format!("haze-loopback-{}.wav", std::process::id()));
    let samples: Vec<f32> = (0..96_000)
        .flat_map(|i| {
            let v = 0.2 * (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin();
            [v, v]
        })
        .collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &samples).unwrap();
    let mut project = session::projects::test_project();
    let ch = project.channels[0].index;
    project.channels[0].sample_path = Some(path.to_string_lossy().into_owned());
    let count = std::env::var("HAZE_LATENCY_NOTES").ok().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    project.patterns[0].notes =
        (0..count).map(|i| model::Note { length: 24, ..model::Note::step(ch, 192 + i * 48) }).collect();
    project.patterns[0].notes.push(model::Note { length: 192, ..model::Note::step(ch, 96) });
    let mut session =
        session::session::Session::new(project, Transport::new(None), session::settings_file::SettingsStore::memory());
    session.sync_live();
    let deadline = Instant::now() + Duration::from_secs(8);
    while session.transport.opened().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(session.transport.opened().is_some(), "device did not open: {:?}", session.transport.take_error());
    eprintln!("output: {:?}", session.transport.opened());
    let idle_ms = std::env::var("HAZE_LATENCY_IDLE_MS").ok().and_then(|s| s.parse().ok()).unwrap_or(2000);
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(idle_ms));
        first.store(u64::MAX, Ordering::Release);
        let start = clock.elapsed().as_micros() as u64;
        trace::begin();
        armed.store(true, Ordering::Release);
        // Match the pattern Play path in the UI, including its project expansion.
        let controls = Span::new(Work::Controls);
        session::init::apply(&mut session);
        drop(controls);
        trace::mark(Mark::ControlsReady);
        let project = Span::new(Work::Project);
        let playback = session::edit::rack::play_project_in(&session);
        drop(project);
        trace::mark(Mark::ProjectReady);
        session.transport.set_loop(None);
        session.transport.play_counted(&playback, PlayMode::Pattern(1), 96.0, 0);
        let until = Instant::now() + Duration::from_secs(3);
        while first.load(Ordering::Acquire) == u64::MAX && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        armed.store(false, Ordering::Release);
        let at = first.load(Ordering::Acquire);
        assert_ne!(at, u64::MAX, "no output detected in loopback");
        eprintln!("Play to WASAPI loopback: {:.2} ms", at.saturating_sub(start) as f64 / 1000.0);
        trace::report();
        session.transport.stop();
    }
    drop(session);
    drop(stream);
    let _ = std::fs::remove_file(path);
}
