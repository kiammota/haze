// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

//! End-to-end checks for fractional audio clip positions. No audio device or UI is opened.

use model::{Clip, ClipSource};
use session::project_io::{self, OpenedProject};
use session::session::Session;
use session::settings_file::SettingsStore;
use session::transport::Transport;

fn new_session() -> Session {
    let settings = SettingsStore::memory();
    let project = session::projects::default_project(&settings);
    Session::new(project, Transport::new(None), settings)
}

fn reopen(path: &std::path::Path) -> Session {
    let mut session = new_session();
    let OpenedProject { file, project, metadata, .. } = project_io::read_with_metadata(path).unwrap();
    project_io::open_in_with_metadata(&mut session, file.clone(), project, path.to_path_buf(), metadata);
    session::lemon_state::apply_session(&mut session, &file);
    session
}

fn ranges(session: &Session) -> Vec<(u16, ClipSource, (f64, f64))> {
    let mut clips: Vec<_> = session.project.arrangements[0]
        .clips
        .iter()
        .map(|clip| (clip.track, clip.source, clip.precise_range()))
        .collect();
    clips.sort_by_key(|clip| clip.0);
    clips
}

#[test]
fn fractional_audio_clips_survive_save_reopen_and_resave() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Fractional positions.hz");
    let settings = SettingsStore::memory();
    let mut project = session::projects::default_project(&settings);
    let mut arrangement = flp::project::default_arrangement();
    // Equal integer ticks on different tracks exercise the file's clip ordering and IDs.
    let mut first = Clip::new(0, 96, 0, ClipSource::Channel(0));
    first.set_precise_range(12.125, 108.625);
    let mut second = Clip::new(0, 96, 1, ClipSource::Channel(0));
    second.set_precise_range(12.875, 109.25);
    let pattern = Clip::new(384, 192, 2, ClipSource::Pattern(1));
    arrangement.clips = vec![second, pattern, first];
    project.arrangements = vec![arrangement];
    let mut session = Session::new(project, Transport::new(None), settings);

    let expected = ranges(&session);
    let (result, message) = project_io::save(&mut session, &path);
    assert!(result.is_ok(), "{message}: {result:?}");
    drop(session);

    let mut reopened = reopen(&path);
    assert_eq!(ranges(&reopened), expected);
    let (result, message) = project_io::save(&mut reopened, &path);
    assert!(result.is_ok(), "{message}: {result:?}");
    drop(reopened);
    assert_eq!(ranges(&reopen(&path)), expected);
}

#[test]
fn precision_is_preserved_when_project_timebase_changes() {
    let mut clip = Clip::new(0, 1, 0, ClipSource::Channel(0));
    clip.set_precise_range(12.125, 108.625);
    clip.rescale(96, 192);
    assert_eq!(clip.precise_range(), (24.25, 217.25));
    clip.rescale(192, 96);
    assert_eq!(clip.precise_range(), (12.125, 108.625));
}

fn render_clip(path: &std::path::Path, rate: u32, start: f64, end: f64) -> Vec<f32> {
    use engine::{Engine, PlayMode, SampleLibrary};
    use model::ChannelKind;

    let settings = SettingsStore::memory();
    let mut project = session::projects::default_project(&settings);
    project.tempo = Some(120.0);
    project.channels[0].kind = ChannelKind::AudioClip;
    project.channels[0].sample_path = Some(path.to_string_lossy().into_owned());
    let mut clip = Clip::new(0, 1, 0, ClipSource::Channel(0));
    clip.set_precise_range(start, end);
    let mut arrangement = flp::project::default_arrangement();
    arrangement.clips.push(clip);
    project.arrangements = vec![arrangement];
    let mut library = SampleLibrary::default();
    let mut engine = Engine::new(&project, &mut library, rate, PlayMode::Song);
    let mut samples = vec![0.0; rate as usize];
    engine.process(&mut samples);
    samples
}

#[test]
fn fractional_clip_edges_affect_the_actual_audio_at_multiple_rates() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Tone.wav");
    let samples: Vec<f32> = (0..48_000)
        .flat_map(|n| {
            let x = (std::f64::consts::TAU * 317.0 * f64::from(n) / 48_000.0).sin() as f32 * 0.2;
            [x, x]
        })
        .collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &samples).unwrap();

    for rate in [44_100, 48_000, 96_000] {
        let base = render_clip(&path, rate, 8.0, 40.0);
        let shifted = render_clip(&path, rate, 8.5, 40.5);
        let audible_frames = |audio: &[f32]| {
            let audible = |frame: &[f32]| frame.iter().any(|s| s.abs() > 0.01);
            let frames = audio.as_chunks::<2>().0;
            let first = frames.iter().position(|frame| audible(frame)).expect("audible clip start");
            let last = frames.iter().rposition(|frame| audible(frame)).expect("audible clip end");
            (first as i64, last as i64)
        };
        let (a, b) = audible_frames(&base);
        let (c, d) = audible_frames(&shifted);
        // At 120 BPM and 96 PPQ a half tick is rate / 384 frames.
        let expected = (f64::from(rate) / 384.0).round() as i64;
        assert!((c - a - expected).abs() <= 3, "{rate} Hz start: {a} -> {c}, expected {expected}");
        assert!((d - b - expected).abs() <= 3, "{rate} Hz end: {b} -> {d}, expected {expected}");
    }
}

/// A deterministic visual fixture also exercises saving and reopening real audio clips.
/// Set HAZE_PLAYLIST_VISUAL_DIR to retain the project and WAVs for `haze --screenshot`.
#[test]
fn visual_fixture_roundtrips_audio_sources() {
    use model::ChannelKind;
    use std::path::PathBuf;

    let temporary = tempfile::tempdir().unwrap();
    let directory =
        std::env::var_os("HAZE_PLAYLIST_VISUAL_DIR").map(PathBuf::from).unwrap_or_else(|| temporary.path().to_owned());
    std::fs::create_dir_all(&directory).unwrap();
    let rate = 48_000;
    let mut paths = Vec::new();
    for (name, seconds, sound) in [("Kick", 0.65, 0), ("Snare", 0.45, 1), ("Recording", 4.0, 2)] {
        let path = directory.join(format!("{name}.wav"));
        let mut noise = 0x1234_5678_u32;
        let samples: Vec<f32> = (0..(f64::from(rate) * seconds) as usize)
            .flat_map(|i| {
                let t = i as f64 / f64::from(rate);
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let n = (f64::from(noise) / f64::from(u32::MAX) - 0.5) * 2.0;
                let x = match sound {
                    0 => {
                        (std::f64::consts::TAU * (48.0 * t + 4.0 * (1.0 - (-35.0 * t).exp()))).sin() * (-8.0 * t).exp()
                    }
                    1 => (n * 0.75 + (std::f64::consts::TAU * 185.0 * t).sin() * 0.25) * (-11.0 * t).exp(),
                    _ => {
                        (std::f64::consts::TAU * (110.0 * t + 8.0 * (3.0 * t).sin())).sin()
                            * (0.3 + 0.7 * (2.5 * t).sin().abs())
                    }
                } * 0.6;
                [x as f32, (x * 0.9) as f32]
            })
            .collect();
        engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), rate, &samples).unwrap();
        paths.push(path);
    }
    let settings = SettingsStore::memory();
    let mut project = session::projects::default_project(&settings);
    for (row, path) in paths.iter().enumerate() {
        if row == project.channels.len() {
            project.channels.push(session::projects::sampler_channel(row as u16, "Audio clip", row as u16 + 1));
        }
        let channel = &mut project.channels[row];
        channel.kind = ChannelKind::AudioClip;
        channel.name = path.file_stem().map(|name| name.to_string_lossy().into_owned());
        channel.sample_path = Some(path.to_string_lossy().into_owned());
    }
    project.tempo = Some(120.0);
    let mut arrangement = flp::project::default_arrangement();
    arrangement.clips = vec![
        Clip::new(0, 125, 0, ClipSource::Channel(0)),
        Clip::new(192, 125, 0, ClipSource::Channel(0)),
        Clip::new(96, 86, 1, ClipSource::Channel(1)),
        Clip::new(288, 86, 1, ClipSource::Channel(1)),
        Clip::new(0, 768, 2, ClipSource::Channel(2)),
    ];
    project.arrangements = vec![arrangement];
    let mut session = Session::new(project, Transport::new(None), settings);
    let path = directory.join("Playlist visual fixture.hz");
    let (result, message) = project_io::save(&mut session, &path);
    assert!(result.is_ok(), "{message}: {result:?}");
    let reopened = reopen(&path);
    assert_eq!(reopened.project.arrangements[0].clips.len(), 5);
    assert!(reopened.project.channels.iter().take(3).all(|channel| channel.sample_path.is_some()));
}
