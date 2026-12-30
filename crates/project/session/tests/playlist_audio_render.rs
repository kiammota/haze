// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Audio rendering checks for fractional clip positions.

use model::{Clip, ClipSource};
use session::settings_file::SettingsStore;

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
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &samples)
        .unwrap();

    for rate in [44_100, 48_000, 96_000] {
        let base = render_clip(&path, rate, 8.0, 40.0);
        let shifted = render_clip(&path, rate, 8.5, 40.5);
        let audible_frames = |audio: &[f32]| {
            let audible = |frame: &[f32]| frame.iter().any(|s| s.abs() > 0.01);
            let frames = audio.as_chunks::<2>().0;
            let first = frames
                .iter()
                .position(|frame| audible(frame))
                .expect("audible clip start");
            let last = frames
                .iter()
                .rposition(|frame| audible(frame))
                .expect("audible clip end");
            (first as i64, last as i64)
        };
        let (a, b) = audible_frames(&base);
        let (c, d) = audible_frames(&shifted);
        // At 120 BPM and 96 PPQ a half tick is rate / 384 frames.
        let expected = (f64::from(rate) / 384.0).round() as i64;
        assert!(
            (c - a - expected).abs() <= 3,
            "{rate} Hz start: {a} -> {c}, expected {expected}"
        );
        assert!(
            (d - b - expected).abs() <= 3,
            "{rate} Hz end: {b} -> {d}, expected {expected}"
        );
    }
}
