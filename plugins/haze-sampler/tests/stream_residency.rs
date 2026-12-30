// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Opt-in disk-residency benchmark using real, generated stereo PCM WAV files.
//!
//! Build first with `cargo test --release -p haze-sampler --no-default-features
//! --test stream_residency --no-run </dev/null`, then run on a local filesystem with:
//! `timeout 180s cargo test --release -p haze-sampler --no-default-features \
//!   --test stream_residency -- --ignored --nocapture --test-threads=1 </dev/null`
//!
//! Set LEMON_STREAM_DIR to an existing directory to choose the filesystem.
//! LEMON_STREAM_FILES (1..=128) and LEMON_STREAM_VOICES (1..=4) change the load.
//! The generated files will normally be in the OS page cache. This measures
//! sampler residency and streaming, not cold physical-disk throughput. RSS
//! includes allocator and other process memory and need not fall immediately
//! when buffers are freed. Ring and held-frame counters provide separate
//! application-level evidence. No hardware audio device is opened.

use std::fs::{self, OpenOptions};
use std::hint::black_box;
use std::io::{BufWriter, Write};
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dsp::resample::Quality;
use haze_sampler::stream::{self, Disk, Feed, Layout, Played};

const RATE: u32 = 48_000;
const FRAMES: usize = stream::RING * 8;
const READ_FRAMES: usize = 4096;
const DEFAULT_FILES: usize = 64;
const DEFAULT_VOICES: usize = 2;
const MAX_RUNTIME: Duration = Duration::from_secs(150);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let parent = std::env::var_os("LEMON_STREAM_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let path = parent.join(format!("lemon-stream-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).expect("create benchmark directory");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!(
                "stream benchmark cleanup failed for {}: {error}",
                self.0.display()
            );
        }
    }
}

fn setting(name: &str, default: usize, max: usize) -> usize {
    match std::env::var(name) {
        Ok(value) => {
            let n: usize = value
                .parse()
                .unwrap_or_else(|_| panic!("{name} must be an integer"));
            assert!((1..=max).contains(&n), "{name} must be in 1..={max}");
            n
        }
        Err(std::env::VarError::NotPresent) => default,
        Err(error) => panic!("{name}: {error}"),
    }
}

fn check_deadline(deadline: Instant) {
    assert!(
        Instant::now() < deadline,
        "stream benchmark exceeded its runtime limit"
    );
}

fn sample(file: usize, frame: usize) -> (i16, i16) {
    let phase = (frame.wrapping_mul(17).wrapping_add(file * 31) & 255) as i32;
    (
        ((phase - 128) * 173) as i16,
        ((((phase * 3 + file as i32 * 7) & 255) - 128) * 137) as i16,
    )
}

fn write_wav(path: &Path, file_index: usize, deadline: Instant) {
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .expect("create WAV");
    let mut out = BufWriter::new(file);
    let data_bytes = u32::try_from(FRAMES * 4).expect("WAV size");
    out.write_all(b"RIFF").unwrap();
    out.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
    out.write_all(b"WAVEfmt ").unwrap();
    out.write_all(&16u32.to_le_bytes()).unwrap();
    out.write_all(&1u16.to_le_bytes()).unwrap(); // integer PCM
    out.write_all(&2u16.to_le_bytes()).unwrap();
    out.write_all(&RATE.to_le_bytes()).unwrap();
    out.write_all(&(RATE * 4).to_le_bytes()).unwrap();
    out.write_all(&4u16.to_le_bytes()).unwrap();
    out.write_all(&16u16.to_le_bytes()).unwrap();
    out.write_all(b"data").unwrap();
    out.write_all(&data_bytes.to_le_bytes()).unwrap();
    let mut block = Vec::with_capacity(4096 * 4);
    for start in (0..FRAMES).step_by(4096) {
        check_deadline(deadline);
        block.clear();
        for frame in start..(start + 4096).min(FRAMES) {
            let (l, r) = sample(file_index, frame);
            block.extend_from_slice(&l.to_le_bytes());
            block.extend_from_slice(&r.to_le_bytes());
        }
        out.write_all(&block).unwrap();
    }
    out.flush().unwrap();
}

#[cfg(target_os = "linux")]
fn rss_bytes() -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    let kb = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?;
    kb.parse::<u64>().ok()?.checked_mul(1024)
}

#[cfg(target_os = "macos")]
fn rss_bytes() -> Option<u64> {
    let output = std::process::Command::new("/bin/ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    std::str::from_utf8(&output.stdout)
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

#[cfg(windows)]
fn rss_bytes() -> Option<u64> {
    use std::ffi::c_void;

    #[repr(C)]
    struct ProcessMemoryCounters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        peak_paged_pool: usize,
        paged_pool: usize,
        peak_nonpaged_pool: usize,
        nonpaged_pool: usize,
        pagefile: usize,
        peak_pagefile: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut ProcessMemoryCounters,
            size: u32,
        ) -> i32;
    }
    // SAFETY: the counter structure contains only integer fields and the OS
    // receives its exact size and a writable pointer for the current process.
    let mut counters: ProcessMemoryCounters = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<ProcessMemoryCounters>() as u32;
    counters.size = size;
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (ok != 0).then_some(counters.working_set as u64)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn rss_bytes() -> Option<u64> {
    None
}

fn report(phase: &str, held_frames: usize, ring_reads: usize) -> stream::ResidencyStats {
    let stats = stream::residency_stats();
    let rss = rss_bytes().map_or_else(|| "unavailable".into(), |n| n.to_string());
    println!(
        "phase={phase} rss_bytes={rss} workers={} files={} hot_rings={} warm_rings={} ring_bytes={} \
         warm_budget_bytes={} held_frames={held_frames} ring_frames_read={ring_reads}",
        stats.workers,
        stats.files,
        stats.hot_rings,
        stats.warm_rings,
        stats.ring_bytes,
        stats.warm_budget_bytes
    );
    stats
}

fn wait_for(deadline: Instant, description: &str, mut condition: impl FnMut() -> bool) {
    let local_deadline = deadline.min(Instant::now() + Duration::from_secs(15));
    while !condition() {
        assert!(
            Instant::now() < local_deadline,
            "timed out waiting for {description}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

struct Entry {
    played: Played,
    voices: Vec<Feed>,
}

fn ready(played: &Played, feed: &mut Feed, pos: f64, ratio: f64, deadline: Instant) -> (f32, f32) {
    if let Some(sample) = played.read(feed, pos, ratio, Quality::Table, false) {
        return sample;
    }
    let mut sample = None;
    wait_for(deadline, "streamed frame", || {
        sample = played.read(feed, pos, ratio, Quality::Table, false);
        sample.is_some()
    });
    sample.unwrap()
}

fn check_sample(file: usize, pos: f64, ratio: f64, actual: (f32, f32)) {
    let expected = dsp::resample::read_by(FRAMES, pos, ratio, Quality::Table, |frame| {
        let (l, r) = sample(file, frame);
        (f32::from(l) / 32768.0, f32::from(r) / 32768.0)
    });
    assert!(
        (actual.0 - expected.0).abs() < 0.000_02,
        "left file={file} pos={pos}"
    );
    assert!(
        (actual.1 - expected.1).abs() < 0.000_02,
        "right file={file} pos={pos}"
    );
}

fn ring_reads(entries: &[Entry]) -> usize {
    entries
        .iter()
        .map(|entry| entry.played.disk().frames_read())
        .sum()
}

#[test]
#[ignore = "opt-in real-WAV streaming residency benchmark"]
fn stream_residency() {
    let files = setting("LEMON_STREAM_FILES", DEFAULT_FILES, 128);
    let voices = setting("LEMON_STREAM_VOICES", DEFAULT_VOICES, 4);
    let deadline = Instant::now() + MAX_RUNTIME;
    let dir = TempDir::new();
    let baseline = stream::open_files();
    assert_eq!(baseline, 0, "benchmark must run in its own test process");
    report("baseline", 0, 0);

    let generation = Instant::now();
    let mut paths = Vec::with_capacity(files);
    for i in 0..files {
        let path = dir.0.join(format!("sample-{i:03}.wav"));
        write_wav(&path, i, deadline);
        paths.push(path);
    }
    println!(
        "generated_files={files} wav_bytes={} generation_ms={}",
        files * (44 + FRAMES * 4),
        generation.elapsed().as_millis()
    );

    let opening = Instant::now();
    let mut entries = Vec::with_capacity(files);
    for path in &paths {
        check_deadline(deadline);
        let layout = Layout::of(path).expect("streamable WAV");
        assert_eq!(layout.frames, FRAMES);
        assert_eq!(layout.rate, RATE);
        assert_eq!(layout.channels, 2);
        let disk = Disk::open(path, layout).expect("open stream");
        let played = Played::new(disk, &[0], None);
        entries.push(Entry {
            played,
            voices: (0..voices).map(|_| Feed::default()).collect(),
        });
    }
    let held: usize = entries.iter().map(|entry| entry.played.held_frames()).sum();
    assert_eq!(held, files * stream::HEAD);
    assert!(
        held * 8 < files * FRAMES,
        "held frames unexpectedly cover the whole kit"
    );
    println!(
        "open_and_hold_ms={} full_pcm_f32_bytes={}",
        opening.elapsed().as_millis(),
        files * FRAMES * 2 * size_of::<f32>()
    );
    report("held", held, ring_reads(&entries));

    let hot_start = Instant::now();
    for entry in &mut entries {
        for (voice, feed) in entry.voices.iter_mut().enumerate() {
            let pos = stream::HEAD + stream::RING / 4 + voice * READ_FRAMES;
            entry.played.start_at(feed, pos as f64, false);
        }
    }
    for (file, entry) in entries.iter_mut().enumerate() {
        for (voice, feed) in entry.voices.iter_mut().enumerate() {
            let pos = stream::HEAD + stream::RING / 4 + voice * READ_FRAMES;
            check_sample(
                file,
                pos as f64,
                1.0,
                ready(&entry.played, feed, pos as f64, 1.0, deadline),
            );
        }
    }
    let hot_count = files * voices;
    wait_for(deadline, "all hot rings", || {
        stream::residency_stats().hot_rings == hot_count
    });
    let hot = report("hot", held, ring_reads(&entries));
    assert_eq!(hot.files, files);
    assert_eq!(
        hot.ring_bytes,
        hot_count * 2 * stream::RING * size_of::<f32>()
    );
    let full_pcm_bytes = files * FRAMES * 2 * size_of::<f32>();
    assert!(
        held * 2 * size_of::<f32>() + hot.ring_bytes < full_pcm_bytes,
        "resident PCM covers the whole kit"
    );
    println!("hot_start_ms={}", hot_start.elapsed().as_millis());

    // Read two segments per voice from the real rings, seeking well beyond
    // the held head and then beyond the first ring. All reads are nonblocking.
    let reading = Instant::now();
    let mut checksum = 0.0f64;
    for (file, entry) in entries.iter_mut().enumerate() {
        for (voice, feed) in entry.voices.iter_mut().enumerate() {
            // Alternate native-rate playback with fractional semitone ratios.
            let ratio = 2.0_f64.powf(voice as f64 / 12.0);
            for base in [
                stream::HEAD + stream::RING / 4,
                stream::HEAD + 3 * stream::RING,
            ] {
                let start = base + voice * READ_FRAMES;
                entry.played.start_at(feed, start as f64, false);
                for frame in 0..READ_FRAMES {
                    if frame % 256 == 0 {
                        check_deadline(deadline);
                    }
                    let pos = start as f64 + frame as f64 * ratio;
                    let value = ready(&entry.played, feed, pos, ratio, deadline);
                    if frame % 256 == 0 {
                        check_sample(file, pos, ratio, value);
                    }
                    checksum += f64::from(value.0) + f64::from(value.1);
                }
            }
        }
    }
    let checksum = black_box(checksum);
    let reads = ring_reads(&entries);
    assert!(reads > 0, "no file frames were read into rings");
    println!(
        "read_frames={} read_ms={} checksum={checksum:.6} ring_frames_read={reads}",
        files * voices * READ_FRAMES * 2,
        reading.elapsed().as_millis()
    );

    let release = Instant::now();
    for entry in &mut entries {
        for feed in &mut entry.voices {
            entry.played.release(feed);
            assert!(!feed.active());
        }
    }
    wait_for(deadline, "warm rings", || {
        let stats = stream::residency_stats();
        stats.hot_rings == 0 && stats.warm_rings > 0
    });
    let warm = report("warm", held, reads);
    assert!(warm.ring_bytes <= warm.warm_budget_bytes);
    wait_for(deadline, "cold ring reclamation", || {
        stream::residency_stats().ring_bytes == 0
    });
    let cold = report("cold", held, reads);
    assert_eq!(cold.hot_rings + cold.warm_rings, 0);
    println!("release_to_cold_ms={}", release.elapsed().as_millis());

    // A cold voice can reacquire and read without loading the whole sample.
    let restart = Instant::now();
    let entry = &mut entries[0];
    let pos = stream::HEAD + stream::RING;
    entry
        .played
        .start_at(&mut entry.voices[0], pos as f64, false);
    check_sample(
        0,
        pos as f64,
        1.0,
        ready(
            &entry.played,
            &mut entry.voices[0],
            pos as f64,
            1.0,
            deadline,
        ),
    );
    entry.played.release(&mut entry.voices[0]);
    println!("cold_restart_ms={}", restart.elapsed().as_millis());

    let alive: Vec<_> = entries
        .iter()
        .map(|entry| entry.played.disk().reader_alive())
        .collect();
    drop(entries);
    wait_for(deadline, "reader file cleanup", || {
        stream::open_files() == baseline
            && alive.iter().all(|flag| !flag.load(Ordering::Acquire))
            && stream::residency_stats().ring_bytes == 0
    });
    let closed = report("closed", 0, 0);
    assert_eq!(closed.files, baseline);
    assert_eq!(closed.ring_bytes, 0);
    drop(dir);
    println!("STREAM_RESIDENCY_BENCH=PASS");
}
