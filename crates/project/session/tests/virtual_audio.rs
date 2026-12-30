// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Opt-in PulseAudio monitor round trip. The validation script owns the private server.
#![cfg(all(target_os = "linux", feature = "device"))]

use std::f64::consts::TAU;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

const RATE: u32 = 48_000;
const PERIOD: usize = 48;
const WINDOW: usize = 960;

// Analyze in the callback without locks or allocations. The projection is phase independent.
struct ToneDetector {
    sin: [f64; PERIOD],
    cos: [f64; PERIOD],
    frames: usize,
    consecutive: usize,
    energy: [f64; 2],
    re: [f64; 2],
    im: [f64; 2],
}

impl ToneDetector {
    fn new() -> Self {
        Self {
            sin: std::array::from_fn(|i| (TAU * i as f64 / PERIOD as f64).sin()),
            cos: std::array::from_fn(|i| (TAU * i as f64 / PERIOD as f64).cos()),
            frames: 0,
            consecutive: 0,
            energy: [0.0; 2],
            re: [0.0; 2],
            im: [0.0; 2],
        }
    }

    fn observe(&mut self, samples: &[f32]) -> bool {
        for frame in samples.as_chunks::<2>().0 {
            let phase = self.frames % PERIOD;
            for (channel, &sample) in frame.iter().enumerate() {
                let x = f64::from(sample);
                self.energy[channel] += x * x;
                self.re[channel] += x * self.cos[phase];
                self.im[channel] += x * self.sin[phase];
            }
            self.frames += 1;
            if self.frames == WINDOW {
                let good = (0..2).all(|channel| {
                    let tone = self.re[channel].powi(2) + self.im[channel].powi(2);
                    let amplitude = 2.0 * tone.sqrt() / WINDOW as f64;
                    let purity = 2.0 * tone / (WINDOW as f64 * self.energy[channel]).max(1e-20);
                    (0.08..=0.30).contains(&amplitude) && purity >= 0.9
                });
                self.consecutive = if good { self.consecutive + 1 } else { 0 };
                self.frames = 0;
                self.energy = [0.0; 2];
                self.re = [0.0; 2];
                self.im = [0.0; 2];
                if self.consecutive >= 3 {
                    return true;
                }
            }
        }
        false
    }
}

#[test]
#[ignore = "requires the private server started by eng.scripts.validation.linux_audio"]
fn virtual_null_sink_round_trip() {
    // Some native stream operations can block inside the backend. Fail boundedly even then.
    let (finished, watchdog) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        if let Err(mpsc::RecvTimeoutError::Timeout) = watchdog.recv_timeout(Duration::from_secs(30))
        {
            eprintln!("VIRTUAL_AUDIO_ROUND_TRIP=FAIL reason=stream_timeout");
            std::process::exit(1);
        }
    });
    // Reject missing, inherited, or non-private endpoints before creating any stream.
    let socket = PathBuf::from(
        std::env::var_os("HAZE_VIRTUAL_AUDIO_SOCKET").expect("run the validation script"),
    );
    assert!(socket.is_absolute(), "the private socket must be absolute");
    let socket_meta = std::fs::symlink_metadata(&socket).expect("private socket metadata");
    let directory = std::fs::symlink_metadata(socket.parent().expect("socket directory"))
        .expect("private directory");
    let uid = unsafe { libc::geteuid() };
    assert!(
        socket_meta.file_type().is_socket() && socket_meta.uid() == uid,
        "expected a private Unix socket"
    );
    assert!(
        directory.is_dir() && directory.uid() == uid && directory.mode() & 0o077 == 0,
        "expected a private directory"
    );
    assert_eq!(
        std::env::var("PULSE_SERVER").as_deref(),
        Ok(&format!("unix:{}", socket.display())[..])
    );
    let sink = std::env::var("HAZE_VIRTUAL_AUDIO_SINK").expect("private sink name");
    let suffix = sink.strip_prefix("haze_probe_").expect("private sink name");
    assert!(
        suffix.len() == 16 && suffix.bytes().all(|c| c.is_ascii_hexdigit()),
        "invalid private sink name"
    );
    let monitor = format!("{sink}.monitor");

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
        } else if id.id() == monitor && device.supports_input() && input.is_none() {
            input = Some(device);
        } else {
            panic!("unexpected device {id}; refusing to open streams");
        }
    }
    let output = output.expect("private null sink");
    let input = input.expect("private null sink monitor");
    let config = cpal::StreamConfig {
        channels: 2,
        sample_rate: RATE,
        buffer_size: cpal::BufferSize::Default,
    };
    let heard = Arc::new(AtomicBool::new(false));
    let input_frames = Arc::new(AtomicU64::new(0));
    let output_frames = Arc::new(AtomicU64::new(0));
    let peak = Arc::new(AtomicU32::new(0));
    let (errors, received) = mpsc::sync_channel::<String>(4);
    let input_stream = input
        .build_input_stream(
            config,
            {
                let heard = heard.clone();
                let input_frames = input_frames.clone();
                let peak = peak.clone();
                let mut detector = ToneDetector::new();
                move |data: &[f32], _| {
                    input_frames.fetch_add((data.len() / 2) as u64, Ordering::Relaxed);
                    let max = data.iter().fold(0.0f32, |p, x| p.max(x.abs()));
                    peak.fetch_max(max.to_bits(), Ordering::Relaxed);
                    if !heard.load(Ordering::Relaxed) && detector.observe(data) {
                        heard.store(true, Ordering::Release);
                    }
                }
            },
            {
                let errors = errors.clone();
                move |error| {
                    let _ = errors.try_send(error.to_string());
                }
            },
            Some(Duration::from_secs(5)),
        )
        .expect("open private monitor");
    let output_stream = output
        .build_output_stream(
            config,
            {
                let mut phase = 0;
                let output_frames = output_frames.clone();
                let tone: [f32; PERIOD] =
                    std::array::from_fn(|i| (0.2 * (TAU * i as f64 / PERIOD as f64).sin()) as f32);
                move |data: &mut [f32], _| {
                    output_frames.fetch_add((data.len() / 2) as u64, Ordering::Relaxed);
                    for frame in data.as_chunks_mut::<2>().0 {
                        frame.fill(tone[phase]);
                        phase = (phase + 1) % PERIOD;
                    }
                }
            },
            move |error| {
                let _ = errors.try_send(error.to_string());
            },
            Some(Duration::from_secs(5)),
        )
        .expect("open private null sink");
    eprintln!("virtual audio: private streams opened");
    // A monitor starts only after its sink is running. CPAL waits for that start in play().
    output_stream.play().expect("start private null sink");
    eprintln!("virtual audio: null sink started");
    input_stream.play().expect("start private monitor");
    eprintln!("virtual audio: monitor started");
    let deadline = Instant::now() + Duration::from_secs(12);
    let heard = loop {
        if let Ok(error) = received.try_recv() {
            panic!("virtual stream failed: {error}");
        }
        if heard.load(Ordering::Acquire) {
            break true;
        }
        if Instant::now() >= deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    if !heard {
        eprintln!(
            "VIRTUAL_AUDIO_ROUND_TRIP=FAIL input_frames={} output_frames={} input_peak={}",
            input_frames.load(Ordering::Relaxed),
            output_frames.load(Ordering::Relaxed),
            f32::from_bits(peak.load(Ordering::Relaxed))
        );
        // A broken native backend can also block while dropping its streams.
        std::process::exit(1);
    }
    drop(output_stream);
    drop(input_stream);
    assert!(
        heard,
        "the private monitor did not capture the expected stereo tone"
    );
    println!("VIRTUAL_AUDIO_ROUND_TRIP=PASS rate={RATE} channels=2 frequency=1000");
    drop(finished);
}
