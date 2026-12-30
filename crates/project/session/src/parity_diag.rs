// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Stage-by-stage signal flow diagnostics comparing real-time playback against offline export.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use engine::{PlayMode, SignalProbe, SignalStats, StageSnapshot};

/// Complete pipeline probe covering Engine DSP stages, OS audio device output, encoder input, and decoded export files.
#[derive(Default)]
pub struct SessionSignalProbe {
    pub engine: Arc<SignalProbe>,
    // Keep the device output for analysis off the audio callback. True-peak
    // filtering both the original and clamped samples on that thread can
    // itself cause a dropout while measuring playback.
    device_samples: Mutex<Vec<f32>>,
    pub encoder_input: Mutex<SignalStats>,
    pub decoded_export: Mutex<BTreeMap<String, SignalStats>>,
    max_frames: AtomicU64,
}

impl SessionSignalProbe {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_max_frames(&self, limit: Option<u64>) {
        self.max_frames.store(limit.unwrap_or(0), Ordering::Relaxed);
        self.engine.set_max_frames(limit);
        if let Some(frames) = limit
            .and_then(|n| usize::try_from(n).ok())
            .and_then(|n| n.checked_mul(2))
            && let Ok(mut samples) = self.device_samples.lock()
        {
            let additional = frames.saturating_sub(samples.len());
            let _ = samples.try_reserve(additional);
        }
    }

    pub fn clear(&self) {
        self.engine.clear();
        if let Ok(mut samples) = self.device_samples.lock() {
            samples.clear();
        }
        if let Ok(mut g) = self.encoder_input.lock() {
            *g = SignalStats::default();
        }
        if let Ok(mut g) = self.decoded_export.lock() {
            g.clear();
        }
    }

    pub fn record_device_block(&self, interleaved: &[f32], width: usize) {
        if width == 0 || !self.engine.has_delivered() {
            return;
        }
        let Ok(mut samples) = self.device_samples.lock() else {
            return;
        };
        let available = interleaved.len() / width;
        let limit = self.max_frames.load(Ordering::Relaxed);
        let frames = if limit == 0 {
            available
        } else {
            available.min(limit.saturating_sub((samples.len() / 2) as u64) as usize)
        };
        if width == 2 {
            samples.extend_from_slice(&interleaved[..frames * 2]);
        } else {
            for frame in interleaved.chunks_exact(width).take(frames) {
                samples.push(frame[0]);
                samples.push(if width > 1 { frame[1] } else { frame[0] });
            }
        }
    }

    pub fn record_encoder_input(&self, audio: &[f32], channels: usize) {
        if let Ok(mut g) = self.encoder_input.lock() {
            g.push_wide(audio, channels.max(1));
        }
    }

    pub fn record_decoded_stats(&self, label: String, stats: SignalStats) {
        if let Ok(mut g) = self.decoded_export.lock() {
            g.insert(label, stats);
        }
    }

    pub fn snapshot(&self) -> ParitySnapshot {
        let mut device_pre_clamp = SignalStats::default();
        let mut device_post_clamp = SignalStats::default();
        let samples = self
            .device_samples
            .lock()
            .map_or_else(|_| Vec::new(), |samples| samples.clone());
        device_pre_clamp.push_interleaved(&samples);
        for block in samples.chunks(1024) {
            let mut clamped = [0.0; 1024];
            for (out, &sample) in clamped.iter_mut().zip(block) {
                *out = sample.clamp(-1.0, 1.0);
            }
            device_post_clamp.push_interleaved(&clamped[..block.len()]);
        }
        ParitySnapshot {
            stages: self.engine.snapshot(),
            device_pre_clamp,
            device_post_clamp,
            encoder_input: self
                .encoder_input
                .lock()
                .map_or_else(|_| SignalStats::default(), |g| g.clone()),
            decoded_export: self
                .decoded_export
                .lock()
                .map_or_else(|_| BTreeMap::new(), |g| g.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_capture_preserves_frames_and_measures_clipping_afterward() {
        let probe = SessionSignalProbe::new();
        probe.set_max_frames(Some(3));
        probe.engine.record_engine_delivered(&[0.0, 0.0], 2);
        probe.record_device_block(&[2.0, -2.0, 9.0, 0.25, -0.5, 9.0], 3);
        probe.record_device_block(&[0.75, 1.5], 1);

        let snapshot = probe.snapshot();
        let mut expected = SignalStats::default();
        expected.push_interleaved(&[2.0, -2.0, 0.25, -0.5, 0.75, 0.75]);
        let mut clamped = SignalStats::default();
        clamped.push_interleaved(&[1.0, -1.0, 0.25, -0.5, 0.75, 0.75]);
        assert_eq!(snapshot.device_pre_clamp.frames, 3);
        assert_eq!(snapshot.device_pre_clamp.clipped, 2);
        assert_eq!(
            snapshot.device_pre_clamp.delta_db(&expected),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(snapshot.device_post_clamp.clipped, 0);
        assert_eq!(
            snapshot.device_post_clamp.delta_db(&clamped),
            (0.0, 0.0, 0.0)
        );

        probe.clear();
        assert_eq!(probe.snapshot().device_pre_clamp.frames, 0);
    }
}

/// Snapshot of all instrumented stages for one render/playback run.
#[derive(Debug, Clone, Default)]
pub struct ParitySnapshot {
    pub stages: StageSnapshot,
    pub device_pre_clamp: SignalStats,
    pub device_post_clamp: SignalStats,
    pub encoder_input: SignalStats,
    pub decoded_export: BTreeMap<String, SignalStats>,
}

/// Decodes an exported audio file (WAV/FLAC/MP3/OGG) back into sample stats using the engine's Symphonia decoder.
pub fn decode_audio_stats(path: &Path) -> Result<(u32, SignalStats), String> {
    let sample =
        engine::sample::load(path).map_err(|e| format!("decode {}: {e}", path.display()))?;
    let mut stats = SignalStats::default();
    let mut interleaved = Vec::with_capacity(sample.left.len() * 2);
    for (&l, &r) in sample.left.iter().zip(&sample.right) {
        interleaved.push(l);
        interleaved.push(r);
    }
    stats.push_interleaved(&interleaved);
    Ok((sample.rate, stats))
}

/// Result of a live-vs-export parity diagnostic run.
#[derive(Debug, Clone)]
pub struct ParityReport {
    pub live: ParitySnapshot,
    pub export: ParitySnapshot,
    pub exported_files: Vec<PathBuf>,
    pub text: String,
}

fn fmt_row(out: &mut String, label: &str, live: &SignalStats, exp: &SignalStats) {
    let (dp, dr, dtp) = live.delta_db(exp);
    let _ = writeln!(
        out,
        "{label:<28} | L: pk={:>6.2} dB rms={:>6.2} dB tp={:>6.2} dB clip={:<5} | E: pk={:>6.2} dB rms={:>6.2} dB tp={:>6.2} dB clip={:<5} | d(pk/rms/tp)={:>+6.2}/{:>+6.2}/{:>+6.2} dB",
        live.peak_db(),
        live.rms_db(),
        live.true_peak_db(),
        live.clipped,
        exp.peak_db(),
        exp.rms_db(),
        exp.true_peak_db(),
        exp.clipped,
        dp,
        dr,
        dtp,
    );
}

/// Formats a stage-by-stage comparison table between live playback and offline export snapshots.
pub fn format_comparison_report(
    title: &str,
    live: &ParitySnapshot,
    exp: &ParitySnapshot,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "=== Parity Diagnostic Report: {title} ===");
    fmt_row(
        &mut out,
        "generators_total",
        &live.stages.generators_total,
        &exp.stages.generators_total,
    );

    let mut chs: Vec<usize> = live
        .stages
        .instruments_by_channel
        .keys()
        .chain(exp.stages.instruments_by_channel.keys())
        .copied()
        .collect();
    chs.sort_unstable();
    chs.dedup();
    for c in chs {
        let l = live
            .stages
            .instruments_by_channel
            .get(&c)
            .cloned()
            .unwrap_or_default();
        let e = exp
            .stages
            .instruments_by_channel
            .get(&c)
            .cloned()
            .unwrap_or_default();
        if l.peak_max() > 0.0 || e.peak_max() > 0.0 {
            fmt_row(&mut out, &format!("inst[{c}]"), &l, &e);
        }
    }

    let mut gen_tracks: Vec<usize> = live
        .stages
        .generators_by_track
        .keys()
        .chain(exp.stages.generators_by_track.keys())
        .copied()
        .collect();
    gen_tracks.sort_unstable();
    gen_tracks.dedup();
    for t in gen_tracks {
        let l = live
            .stages
            .generators_by_track
            .get(&t)
            .cloned()
            .unwrap_or_default();
        let e = exp
            .stages
            .generators_by_track
            .get(&t)
            .cloned()
            .unwrap_or_default();
        if l.peak_max() > 0.0 || e.peak_max() > 0.0 {
            fmt_row(&mut out, &format!("gen_to_track[{t}]"), &l, &e);
        }
    }

    let mut slots: Vec<(usize, usize)> = live
        .stages
        .effects_in
        .keys()
        .chain(exp.stages.effects_in.keys())
        .chain(live.stages.effects_out.keys())
        .chain(exp.stages.effects_out.keys())
        .copied()
        .collect();
    slots.sort_unstable();
    slots.dedup();
    for (t, s) in slots {
        let li = live
            .stages
            .effects_in
            .get(&(t, s))
            .cloned()
            .unwrap_or_default();
        let ei = exp
            .stages
            .effects_in
            .get(&(t, s))
            .cloned()
            .unwrap_or_default();
        let lo = live
            .stages
            .effects_out
            .get(&(t, s))
            .cloned()
            .unwrap_or_default();
        let eo = exp
            .stages
            .effects_out
            .get(&(t, s))
            .cloned()
            .unwrap_or_default();
        if li.peak_max() > 0.0 || ei.peak_max() > 0.0 || lo.peak_max() > 0.0 || eo.peak_max() > 0.0
        {
            fmt_row(&mut out, &format!("fx_in[{t}:{s}]"), &li, &ei);
            fmt_row(&mut out, &format!("fx_out[{t}:{s}]"), &lo, &eo);
        }
    }

    let mut buses: Vec<usize> = live
        .stages
        .buses_in
        .keys()
        .chain(exp.stages.buses_in.keys())
        .chain(live.stages.buses_out.keys())
        .chain(exp.stages.buses_out.keys())
        .copied()
        .collect();
    buses.sort_unstable();
    buses.dedup();
    for b in buses {
        let li = live.stages.buses_in.get(&b).cloned().unwrap_or_default();
        let ei = exp.stages.buses_in.get(&b).cloned().unwrap_or_default();
        let lo = live.stages.buses_out.get(&b).cloned().unwrap_or_default();
        let eo = exp.stages.buses_out.get(&b).cloned().unwrap_or_default();
        if li.peak_max() > 0.0 || ei.peak_max() > 0.0 || lo.peak_max() > 0.0 || eo.peak_max() > 0.0
        {
            fmt_row(&mut out, &format!("bus_in[{b}]"), &li, &ei);
            fmt_row(&mut out, &format!("bus_out[{b}]"), &lo, &eo);
        }
    }

    let mut tracks: Vec<usize> = live
        .stages
        .tracks_out
        .keys()
        .chain(exp.stages.tracks_out.keys())
        .copied()
        .collect();
    tracks.sort_unstable();
    tracks.dedup();
    for t in tracks {
        let l = live.stages.tracks_out.get(&t).cloned().unwrap_or_default();
        let e = exp.stages.tracks_out.get(&t).cloned().unwrap_or_default();
        if l.peak_max() > 0.0 || e.peak_max() > 0.0 {
            fmt_row(&mut out, &format!("track_out[{t}]"), &l, &e);
        }
    }

    fmt_row(
        &mut out,
        "master_pre_gain",
        &live.stages.master_pre_gain,
        &exp.stages.master_pre_gain,
    );
    fmt_row(
        &mut out,
        "master_post_gain",
        &live.stages.master_post_gain,
        &exp.stages.master_post_gain,
    );
    fmt_row(
        &mut out,
        "engine_delivered",
        &live.stages.engine_delivered,
        &exp.stages.engine_delivered,
    );
    fmt_row(
        &mut out,
        "device_pre_clamp",
        &live.device_pre_clamp,
        &exp.stages.master_post_gain,
    );
    fmt_row(
        &mut out,
        "device_post_clamp",
        &live.device_post_clamp,
        &exp.stages.master_post_gain,
    );
    fmt_row(
        &mut out,
        "encoder_input",
        &live.device_pre_clamp,
        &exp.encoder_input,
    );
    for (name, dec) in &exp.decoded_export {
        fmt_row(
            &mut out,
            &format!("decoded[{name}]"),
            &live.device_pre_clamp,
            dec,
        );
    }
    out
}

/// Opens `project_path` in a headless Session, captures a live playback pass through the simulated OS device
/// and an offline export pass through `Transport::export` + file encoding/decoding, returning a stage comparison.
pub fn diagnose_project_file(
    project_path: &Path,
    rate: u32,
    span_ticks: Option<(u64, u64)>,
    options: crate::export::Options,
    hosted_scan: bool,
) -> Result<ParityReport, String> {
    diagnose_project_file_in_mode(project_path, rate, span_ticks, options, hosted_scan, true)
}

/// Same as [`diagnose_project_file`], selecting Song mode (`song = true`) or current Pattern mode (`song = false`).
pub fn diagnose_project_file_in_mode(
    project_path: &Path,
    rate: u32,
    span_ticks: Option<(u64, u64)>,
    options: crate::export::Options,
    hosted_scan: bool,
    song: bool,
) -> Result<ParityReport, String> {
    static SIM_LOCK: Mutex<()> = Mutex::new(());
    let _guard = SIM_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::device::sim::set(Some(crate::device::sim::Config { block: 512, rate }));
    let result = diagnose_project_inner(project_path, rate, span_ticks, options, hosted_scan, song);
    crate::device::sim::set(None);
    result
}

fn diagnose_project_inner(
    project_path: &Path,
    rate: u32,
    span_ticks: Option<(u64, u64)>,
    options: crate::export::Options,
    hosted_scan: bool,
    song: bool,
) -> Result<ParityReport, String> {
    let settings = crate::settings_file::SettingsStore::memory();
    let factory = crate::factory_folder::dir(&settings);
    let mut ses = crate::session::Session::new(
        model::Project::default(),
        crate::transport::Transport::new(factory),
        settings,
    );
    // The simulated device pulls the same queue and mixer as live playback,
    // but renders ahead inline so OS scheduling cannot insert silent gaps
    // into a signal-parity measurement.
    ses.transport.use_inline_simulation();
    ses.plugins = if hosted_scan {
        #[cfg(any(test, feature = "test-util"))]
        {
            crate::plugins::Plugins::scan()
        }
        #[cfg(not(any(test, feature = "test-util")))]
        {
            crate::project_io::last_scan()
        }
    } else {
        crate::plugins::Plugins::builtins()
    };
    ses.plugins.set_rate(rate);

    crate::project_io::open_headless(&mut ses, project_path)?;
    let t0 = Instant::now();
    while ses.loading.is_some() && t0.elapsed() < Duration::from_secs(120) {
        crate::project_io::host_tick(&mut ses);
        std::thread::sleep(Duration::from_millis(2));
    }
    for _ in 0..80 {
        crate::project_io::host_tick(&mut ses);
        std::thread::sleep(Duration::from_millis(2));
    }

    let live_probe = Arc::new(SessionSignalProbe::new());
    let export_probe = Arc::new(SessionSignalProbe::new());
    ses.transport.set_live_probe(Some(live_probe.clone()));
    ses.transport.set_export_probe(Some(export_probe.clone()));

    ses.set_song_mode(song);
    if crate::init::apply(&mut ses) {
        ses.dirty = true;
    }
    if song {
        crate::perform::starting(&mut ses);
    }
    let project = crate::edit::rack::play_project_in(&ses);
    let pat = project.current_pattern.unwrap_or(1).max(1);
    let mode = if song {
        PlayMode::Song
    } else {
        PlayMode::Pattern(pat)
    };
    let ppq = project.ppq.max(4);
    let tempo = project.tick_tempo(ses.tempo());
    let (start_tick, end_tick) = span_ticks.unwrap_or_else(|| {
        let end = if song {
            project
                .arrangement()
                .and_then(|a| a.clips.iter().map(|c| c.end()).max())
                .unwrap_or(0)
        } else {
            project
                .pattern(pat)
                .map(|p| {
                    p.length.unwrap_or_else(|| {
                        p.notes
                            .iter()
                            .map(|n| n.position + n.length.max(24))
                            .max()
                            .unwrap_or(0)
                    })
                })
                .unwrap_or(0)
        };
        let max_ticks = u64::from(ppq) * 16; // up to 4 bars by default for responsive live capture
        (0, u64::from(end).min(max_ticks).max(u64::from(ppq) * 4))
    });

    // Real export path over the same span through Transport::export + export::write.
    let dir = tempfile::tempdir().map_err(|e| format!("tempdir: {e}"))?;
    let mut job = crate::export::Job {
        options,
        folder: dir.path().to_path_buf(),
        name: "diag".into(),
        span: Some((start_tick, end_tick)),
        markers: Vec::new(),
        loop_frames: None,
        tempo: (tempo, (end_tick - start_tick) as f64 / f64::from(ppq)),
        track_names: project
            .mixer
            .iter()
            .map(|m| m.name.clone().unwrap_or_default())
            .collect(),
        tracks: Vec::new(),
        stems: Vec::new(),
    };
    job.options.tail = crate::export::Tail::Cut;

    crate::lemon_midi_out::set_offline(true);
    haze_sampler::stream::export_started();
    ses.transport.export(&project, mode, rate, job);
    let exp_deadline = Instant::now() + Duration::from_secs(60);
    let (_secs, files) = loop {
        match ses.transport.export_status() {
            crate::transport::Export::Done(r) => {
                crate::lemon_midi_out::set_offline(false);
                haze_sampler::stream::export_finished();
                break r?;
            }
            crate::transport::Export::Running(_) => {
                if Instant::now() >= exp_deadline {
                    crate::lemon_midi_out::set_offline(false);
                    haze_sampler::stream::export_finished();
                    return Err("diagnostic export timed out".into());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            crate::transport::Export::Idle => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    for path in &files {
        if let Ok((_, stats)) = decode_audio_stats(path) {
            let label = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            export_probe.record_decoded_stats(label, stats);
        }
    }
    let export_snap = export_probe.snapshot();
    let target_frames = export_snap.stages.master_post_gain.frames;
    if target_frames > 0 {
        live_probe.set_max_frames(Some(target_frames));
    }

    // Live playback over [start_tick, end_tick] via Transport::play_counted -> Sim output device.
    ses.transport.set_loop(None);
    ses.transport
        .play_counted(&project, mode, start_tick as f64, 0);
    let expected_secs =
        engine::laws::tick_to_frame((end_tick - start_tick) as f64, ppq, tempo, rate) as f64
            / f64::from(rate);
    let deadline = Instant::now() + Duration::from_secs_f64((expected_secs * 3.0 + 3.0).max(5.0));
    while Instant::now() < deadline {
        if ses.transport.tick() >= end_tick as f64
            && live_probe.engine.snapshot().engine_delivered.frames >= target_frames
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(20));
    ses.transport.stop();
    let wait_stop = Instant::now() + Duration::from_secs(3);
    while ses.transport.playing() && Instant::now() < wait_stop {
        std::thread::sleep(Duration::from_millis(5));
    }
    let live_snap = live_probe.snapshot();
    ses.transport.set_live_probe(None);
    ses.transport.set_export_probe(None);
    let title = project_path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut text = format_comparison_report(&title, &live_snap, &export_snap);
    let master_out = project.mixer.first().map_or(0, |m| m.audio_out);
    let overlapping_direct: Vec<u16> = project
        .mixer
        .iter()
        .skip(1)
        .filter(|m| {
            m.enabled && m.audio_out >= 0 && m.audio_out == master_out && m.routes.contains(&0)
        })
        .map(|m| m.index)
        .collect();
    if !overlapping_direct.is_empty() {
        let _ = writeln!(
            text,
            "note: insert track(s) {overlapping_direct:?} also send direct hardware output to pair {master_out} alongside Master routing (heard in live device output, omitted from stereo Master export)"
        );
    }
    Ok(ParityReport {
        live: live_snap,
        export: export_snap,
        exported_files: files,
        text,
    })
}
