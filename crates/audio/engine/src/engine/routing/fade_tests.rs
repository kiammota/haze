// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::super::{tests::project, Engine, LiveEdit, PlayMode, SampleLibrary};
use model::{MixerTrack, Note};

/// Moving a sustained sampler between a loud and a muted bus must not create a step.
/// Repeated changes are queued until the current fade completes.
#[test]
fn internal_routing_crossfades_on_serial_and_parallel_renderers() {
    let wav = std::env::temp_dir().join(format!("haze-route-fade-{}.wav", std::process::id()));
    let samples = vec![0.1; 96_000];
    let mut file = std::io::BufWriter::new(std::fs::File::create(&wav).unwrap());
    crate::wav::write_f32_stereo(&mut file, 48_000, &samples).unwrap();
    drop(file);

    let notes = [60, 64]
        .into_iter()
        .map(|key| Note {
            key,
            length: 384,
            ..Note::step(0, 0)
        })
        .collect();
    let mut project = project(notes, vec![]);
    project.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    project.mixer = (0..3).map(MixerTrack::new).collect();
    project.mixer[1].enabled = false;
    project.mixer[2].volume = Some(0.4);

    for rate in [44_100, 48_000, 96_000] {
        for parallel in [false, true] {
            let mut engine = Engine::new(
                &project,
                &mut SampleLibrary::default(),
                rate,
                PlayMode::Pattern(1),
            );
            engine.set_threads(parallel.then(|| crate::parallel::Pool::new(2, None)));
            for _ in 0..4 {
                engine.render_tick();
            }
            assert_eq!(engine.voices.len(), 2);
            let before = engine.out.last().copied().unwrap();
            assert!(before.abs() > 0.01, "the sustained voices are audible");

            engine.apply_edit(LiveEdit::ChannelTrack(0, 1));
            engine.render_tick();
            assert!(engine.channels[0].route_fade.is_some());
            engine.apply_edit(LiveEdit::ChannelTrack(0, 2));
            let mut signal = vec![before];
            signal.extend_from_slice(&engine.out);
            if parallel {
                // A separate project edit can replace the engine during a queued route change.
                let mut updated = project.clone();
                updated.channels[0].mixer_track = 2;
                let mut replacement = Engine::new(
                    &updated,
                    &mut SampleLibrary::default(),
                    rate,
                    PlayMode::Pattern(1),
                );
                replacement.set_threads(Some(crate::parallel::Pool::new(2, None)));
                replacement.continue_from(&mut engine);
                assert_eq!(replacement.channels[0].route_pending, Some(2));
                engine = replacement;
            }
            for _ in 0..5 {
                engine.render_tick();
                signal.extend_from_slice(&engine.out);
            }
            let left: Vec<f32> = signal[1..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|f| f[0])
                .collect();
            let mut previous = before;
            let mut largest_step = 0.0f32;
            for &sample in &left {
                largest_step = largest_step.max((sample - previous).abs());
                previous = sample;
            }
            assert!(
                largest_step < before.abs() * 0.02 + 0.0001,
                "parallel={parallel}, step={largest_step}, before={before}"
            );
            assert!(
                previous.abs() < before.abs() * 0.75,
                "the final route is quieter"
            );
            assert_eq!(engine.channels[0].insert, 2);
            assert!(engine.channels[0].route_fade.is_none());
            engine.apply_edit(LiveEdit::ChannelTrack(0, 0));
            let mut largest_return_step = 0.0f32;
            for _ in 0..4 {
                engine.render_tick();
                for frame in engine.out.as_chunks::<2>().0 {
                    largest_return_step = largest_return_step.max((frame[0] - previous).abs());
                    previous = frame[0];
                }
            }
            assert!(
                largest_return_step < before.abs() * 0.02 + 0.0001,
                "{rate} Hz, parallel={parallel}, return step={largest_return_step}"
            );
            assert!(
                (previous - before).abs() < before.abs() * 0.01,
                "the master is restored"
            );
        }
    }
    let _ = std::fs::remove_file(wav);
}
