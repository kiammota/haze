// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::{tests::project, Engine, PlayMode, SampleLibrary};
use crate::clock::Clock;
use model::{Arrangement, ChannelKind, Clip, ClipSource, PlaylistTrack};

/// Fractional clip boundaries must reach the audio frame, both during playback and export.
#[test]
fn fractional_audio_clips_start_and_end_within_the_tick() {
    for rate in [44_100, 48_000, 96_000] {
        let wav = std::env::temp_dir().join(format!(
            "haze-fractional-clip-{}-{rate}.wav",
            std::process::id()
        ));
        let samples = vec![0.5; rate as usize];
        crate::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), rate, &samples)
            .unwrap();

        let mut project = project(vec![], vec![]);
        project.channels[0].kind = ChannelKind::AudioClip;
        project.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
        let mut clip = Clip::new(10, 3, 0, ClipSource::Channel(0));
        clip.subticks = [32_768, 16_384];
        project.arrangements = vec![Arrangement {
            clips: vec![clip],
            tracks: vec![PlaylistTrack::new(1)],
            ..Default::default()
        }];

        let frame = |tick| Clock::frame_of_tick(rate, 96, 130.0, tick) as usize;
        let fractional_frame = |tick, fraction: f64| {
            frame(tick) + ((frame(tick + 1) - frame(tick)) as f64 * fraction).round() as usize
        };
        let start = fractional_frame(10, 0.5);
        let end = fractional_frame(13, 0.25);

        let mut library = SampleLibrary::default();
        let mut engine = Engine::new(&project, &mut library, rate, PlayMode::Song);
        let mut live = vec![0.0; (frame(16) + 128) * 2];
        for block in live.chunks_mut(256) {
            engine.process(block);
        }
        let exported = Engine::new(&project, &mut library, rate, PlayMode::Song).render_all(256);
        for (mode, output) in [("live", live.as_slice()), ("export", exported.as_slice())] {
            let non_silent = |frame: &[f32; 2]| frame.iter().any(|sample| sample.abs() > 0.01);
            let frames = output.as_chunks::<2>().0;
            let first = frames.iter().position(non_silent);
            let last = frames.iter().rposition(non_silent);
            assert_eq!(first, Some(start), "{mode}, {rate} Hz");
            assert_eq!(last, Some(end - 1), "{mode}, {rate} Hz");
        }
        let _ = std::fs::remove_file(wav);
    }
}
