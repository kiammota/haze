// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use super::{engine, Instruments, Shared};
use engine::{PlayMode, SampleLibrary};
use model::Project;

/// An export renders at most this long past the song's end (instruments that never report silence).
const EXPORT_TAIL_MAX_SECS: u64 = 30;

/// Renders a whole song (or one pass of a pattern, or a span of either) with the hosted plugins and writes the files of
/// `job`; returns the written length in seconds and the files. Runs on the audio thread with no stream open.
// spec: audio/export.md
pub(super) fn export(
    project: &Project,
    mode: PlayMode,
    rate: u32,
    job: &crate::export::Job,
    library: &mut SampleLibrary,
    inst: &Instruments,
    shared: &Shared,
) -> Result<(f64, Vec<PathBuf>), String> {
    let o = &job.options;
    let probe = shared.export_probe.lock().ok().and_then(|p| p.clone());
    let mut e = engine(project, library, rate, mode, inst, true);
    if let Some(p) = &probe {
        e.set_signal_probe(Some(p.engine.clone()));
    }
    e.set_export_high_quality(o.hq);
    e.set_interpolation(o.points);
    e.set_effects(o.insert_fx, o.master_fx);
    match job.span {
        Some((a, b)) => e.set_span(a, b),
        // A whole song follows its start and skip markers (spec: audio/song-structure.md "Time markers").
        None if mode == PlayMode::Song => e.follow_markers(),
        None => {}
    }
    e.set_track_capture(o.split || !job.tracks.is_empty());
    let len = e.frames_left().max(1);
    // Cut needs nothing past the song's end.
    let cap = if o.tail == crate::export::Tail::Cut {
        len
    } else {
        len + u64::from(rate) * EXPORT_TAIL_MAX_SECS
    };
    let mut audio: Vec<f32> = Vec::with_capacity(2 * (len as usize + rate as usize));
    let mut aborted = false;
    loop {
        let done = e.render_ticks(32, &mut audio);
        let frames = audio.len() as u64 / 2;
        shared
            .export_permille
            .store((frames * 1000 / len).min(999) as u32, Ordering::Relaxed);
        if done || frames >= cap {
            break;
        }
        if shared.export_abort.swap(false, Ordering::AcqRel) {
            aborted = true;
            break;
        }
    }
    let tracks = e.take_track_audio();
    drop(e);
    if aborted {
        // What was rendered, cut there (spec: audio/export.md §1d).
        let frames = audio.len() as u64 / 2;
        let files = crate::export::write_with_probe(
            job,
            rate,
            audio,
            tracks,
            frames.max(1),
            probe.as_deref(),
        )?;
        let secs = frames as f64 / f64::from(rate);
        let names: Vec<String> = files
            .iter()
            .filter_map(|f| f.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .collect();
        let of = len as f64 / f64::from(rate);
        return Err(format!(
            "{}: {secs:.1} s of {of:.1} s kept in {}",
            crate::export::ABORTED,
            names.join(", ")
        ));
    }
    // The file's length: the song, plus the tail when it rings out.
    let frames = if o.tail == crate::export::Tail::Ring {
        audio.len() as u64 / 2
    } else {
        len
    };
    let files = crate::export::write_with_probe(job, rate, audio, tracks, len, probe.as_deref())?;
    Ok((frames as f64 / f64::from(rate), files))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use engine::{Instrument, PlayMode, SharedInstrument};
    use model::{ChannelKind, MixerTrack, Note, Pattern, Project};

    use crate::export::{Job, Tail};
    use crate::transport::{Export, Transport};

    struct QualityProbe {
        offline: bool,
        processed_modes: Arc<Mutex<Vec<bool>>>,
    }

    impl Instrument for QualityProbe {
        fn set_render_offline(&mut self, offline: bool) {
            self.offline = offline;
        }

        fn note_on(&mut self, _offset: u32, _key: u8, _velocity: f32) {}

        fn note_off(&mut self, _offset: u32, _key: u8) {}

        fn process(&mut self, _rate: u32, left: &mut [f32], right: &mut [f32]) {
            self.processed_modes.lock().unwrap().push(self.offline);
            left.fill(0.1);
            right.fill(0.1);
        }
    }

    fn processed_modes(high_quality: bool) -> Vec<bool> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let directory = loop {
            let path = std::env::temp_dir().join(format!(
                "haze-export-quality-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match std::fs::create_dir(&path) {
                Ok(()) => break path,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create test directory: {error}"),
            }
        };
        let mut channel = crate::projects::sampler_channel(0, "Source", 1);
        channel.kind = ChannelKind::Plugin;
        let project = Project {
            ppq: 96,
            tempo: Some(120.0),
            channels: vec![channel],
            mixer: (0..=1).map(MixerTrack::new).collect(),
            patterns: vec![Pattern {
                number: 1,
                notes: vec![Note {
                    length: 24,
                    ..Note::step(0, 0)
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let modes = Arc::new(Mutex::new(Vec::new()));
        let instrument = Arc::new(Mutex::new(QualityProbe {
            offline: false,
            processed_modes: Arc::clone(&modes),
        })) as SharedInstrument;
        let transport = Transport::new(None);
        transport.set_instruments(vec![(0, instrument)]);
        let mut job = Job::wav(&directory.join("quality.wav"));
        job.options.hq = high_quality;
        job.options.tail = Tail::Cut;
        job.span = Some((0, 24));
        transport.export(&project, PlayMode::Pattern(1), 48_000, job);
        let start = Instant::now();
        loop {
            match transport.export_status() {
                Export::Done(result) => {
                    result.expect("export succeeds");
                    break;
                }
                _ if start.elapsed() > Duration::from_secs(30) => {
                    transport.abort_export();
                    panic!("export timed out");
                }
                _ => std::thread::sleep(Duration::from_millis(2)),
            }
        }
        drop(transport);
        std::fs::remove_dir_all(directory).unwrap();
        Arc::try_unwrap(modes).unwrap().into_inner().unwrap()
    }

    #[test]
    fn export_respects_plugin_quality_switch() {
        let live_quality = processed_modes(false);
        let high_quality = processed_modes(true);
        assert!(!live_quality.is_empty() && live_quality.iter().all(|&mode| !mode));
        assert!(!high_quality.is_empty() && high_quality.iter().all(|&mode| mode));
    }
}
