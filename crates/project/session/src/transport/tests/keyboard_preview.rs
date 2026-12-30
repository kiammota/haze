// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[test]
fn physical_keyboard_sampler_is_silent_after_transport_commands() {
    let _sim = Sim::new();
    let rate = 48000;
    let path = std::env::temp_dir().join(format!(
        "haze-keyboard-transport-{}.wav",
        std::process::id()
    ));
    let samples: Vec<f32> = (0..rate * 8)
        .flat_map(|i| {
            let x = 0.3 * (std::f32::consts::TAU * 220.0 * i as f32 / rate as f32).sin();
            [x, x]
        })
        .collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), rate, &samples)
        .unwrap();
    let settings = crate::settings_file::SettingsStore::memory();
    let mut project = crate::projects::default_project(&settings);
    project.channels[0].sample_path = Some(path.to_string_lossy().into_owned());
    project.patterns[0].notes.clear();
    project.patterns[0].length = Some(384 * 32);
    project.arrangements = vec![model::Arrangement {
        clips: vec![model::Clip::new(
            0,
            384 * 32,
            0,
            model::ClipSource::Pattern(1),
        )],
        ..Default::default()
    }];
    for mode in [PlayMode::Song, PlayMode::Pattern(1)] {
        let mut plugins = crate::plugins::Plugins::builtins();
        let index = plugins.index_of(crate::plugins::HAZE_SAMPLER).unwrap();
        let state = crate::plugins::sampler_state(&settings, &project.channels[0]);
        plugins.create_with(0, index, Some(&state)).unwrap();
        let t = Transport::new(None);
        t.set_instruments(vec![(
            0,
            plugins.hosted[&0].plugin.clone() as SharedInstrument,
        )]);
        t.update(&project);
        let silent_output = || {
            // Allow the device's queued blocks and the sampler's short closing fade to drain.
            sleep(250);
            crate::device::sim::capture_audio(true);
            sleep(100);
            let heard = crate::device::sim::take_audio();
            crate::device::sim::capture_audio(false);
            assert!(!heard.is_empty(), "the device produced output blocks");
            assert!(
                heard.iter().all(|v| v.abs() < 0.0001),
                "a preview leaked into playback"
            );
        };
        // A one-shot remains audible after the physical key is released.
        t.note_on(0, 60, 100);
        wait_for(|| t.peaks().0 > 0.01);
        t.note_off(0, 60);
        t.play(&project, mode, 0.0);
        wait_for(|| t.seconds() > 0.05);
        silent_output();
        t.note_on(0, 60, 100);
        wait_for(|| t.peaks().0 > 0.01);
        t.pause();
        sleep(50);
        t.resume();
        silent_output();
        t.note_on(0, 60, 100);
        wait_for(|| t.peaks().0 > 0.01);
        t.stop();
        t.play(&project, mode, 0.0);
        wait_for(|| t.seconds() > 0.05);
        silent_output();
        drop(t);
        drop(plugins);
    }
    let _ = std::fs::remove_file(path);
}

#[test]
fn haze_sampler_keyboard_audio_ends_on_transport_and_at_preview_limit() {
    let rate = 48000;
    let path = std::env::temp_dir().join(format!("haze-keyboard-audio-{}.wav", std::process::id()));
    let samples: Vec<f32> = (0..rate * 24)
        .flat_map(|i| {
            let x = 0.3 * (std::f32::consts::TAU * 220.0 * i as f32 / rate as f32).sin();
            [x, x]
        })
        .collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), rate, &samples)
        .unwrap();
    let settings = crate::settings_file::SettingsStore::memory();
    let mut project = crate::projects::default_project(&settings);
    project.channels[0].sample_path = Some(path.to_string_lossy().into_owned());
    let mut plugins = crate::plugins::Plugins::builtins();
    let index = plugins.index_of(crate::plugins::HAZE_SAMPLER).unwrap();
    let state = crate::plugins::sampler_state(&settings, &project.channels[0]);
    plugins.create_with(0, index, Some(&state)).unwrap();
    let mut e = Engine::new(
        &project,
        &mut SampleLibrary::default(),
        rate,
        PlayMode::Pattern(1),
    );
    e.set_looping(true);
    e.set_instrument(0, plugins.hosted[&0].plugin.clone() as SharedInstrument);
    let peak = |e: &mut Engine, frames: usize| {
        let mut out = vec![0.0; frames * 2];
        e.process(&mut out);
        out.into_iter().map(f32::abs).fold(0.0f32, f32::max)
    };
    // A released one-shot is still sounding inside Haze Sampler.
    e.note_on(0, 60, 100);
    assert!(peak(&mut e, 4096) > 0.01, "keyboard produces audio");
    e.note_off(0, 60);
    assert!(
        peak(&mut e, 4096) > 0.01,
        "one-shot continues after key release"
    );
    e.pause();
    e.resume();
    peak(&mut e, 2048); // Drain the already-rendered tick and the sampler's closing fade.
    assert!(
        peak(&mut e, 4096) < 0.0001,
        "no preview survives Pause/Play"
    );
    e.note_on(0, 60, 100);
    assert!(peak(&mut e, 4096) > 0.01);
    e.note_off(0, 60);
    peak(&mut e, rate as usize * 10);
    assert!(
        peak(&mut e, 4096) < 0.0001,
        "released preview ends within ten seconds"
    );
    e.note_on(0, 60, 100);
    assert!(peak(&mut e, 4096) > 0.01);
    peak(&mut e, rate as usize * 11);
    assert!(
        peak(&mut e, 4096) > 0.01,
        "a held preview can exceed ten seconds"
    );
    e.cancel_live_notes();
    peak(&mut e, 2048);
    assert!(peak(&mut e, 4096) < 0.0001, "Stop chokes a held preview");
    drop(e);
    // A project note and a preview can share a key. Choking the preview must
    // leave the project's voice audible.
    project.patterns[0].notes = vec![model::Note {
        length: 384,
        key: 60,
        ..model::Note::step(0, 0)
    }];
    let mut e = Engine::new(
        &project,
        &mut SampleLibrary::default(),
        rate,
        PlayMode::Pattern(1),
    );
    e.set_looping(true);
    e.set_instrument(0, plugins.hosted[&0].plugin.clone() as SharedInstrument);
    assert!(peak(&mut e, 4096) > 0.01, "scheduled note sounds");
    e.note_on(0, 60, 100);
    peak(&mut e, 4096);
    e.cancel_live_notes();
    peak(&mut e, 2048);
    assert!(peak(&mut e, 4096) > 0.01, "the scheduled voice survives");
    e.note_on(0, 60, 100);
    e.cancel_live_notes();
    assert!(
        peak(&mut e, 4096) > 0.01,
        "cancelling a pending preview leaves the song audible"
    );
    drop(e);
    drop(plugins);
    let _ = std::fs::remove_file(path);
}
