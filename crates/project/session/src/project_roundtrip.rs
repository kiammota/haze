// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Semantic coverage for importing an FLP, editing it and reopening the saved HZ.

use crate::{
    haze_state, project_io, projects, session::Session, settings_file::SettingsStore,
    transport::Transport,
};

#[test]
fn flp_to_hz_preserves_sampler_notes_and_clip_edits() {
    let dir = std::env::temp_dir().join(format!("haze-flp-hz-roundtrip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = SettingsStore::memory();
    let mut original = projects::default_project(&settings);
    original.tempo = Some(143.0);
    let channel = &mut original.channels[0];
    channel.kind = model::ChannelKind::AudioClip;
    channel.pitch_cents = 300;
    channel.volume = 0.625;
    channel.pan = -0.25;
    channel.mixer_track = 2;
    channel.sound.stretch = [
        (768.0f32).to_bits(),
        (-700i32) as u32,
        (-10000i32) as u32,
        0,
    ];
    channel.envelopes[model::Envelope::VOLUME].enabled = true;
    channel.envelopes[model::Envelope::VOLUME].attack = 512;
    let mut note = model::Note::step(0, 24);
    note.length = 96;
    note.key = 67;
    note.velocity = 83;
    note.pan = 39;
    note.set_slide(true);
    original.patterns[0].notes.push(note);
    original.mixer[1].volume = Some(0.625);
    original.mixer[1].pan = Some(-0.25);
    original.mixer[1].routes = vec![0, 2];
    let mut clip = model::Clip::new(0, 384, 0, model::ClipSource::Channel(0));
    clip.set_gain(2.0);
    original.arrangements.push(model::Arrangement {
        clips: vec![clip],
        ..Default::default()
    });

    let mut file = flp::project::create(&original).unwrap();
    flp::project::apply(&original, &mut file).unwrap();
    let bytes = file.to_bytes().unwrap();
    let file = flp::FlpFile::parse(&bytes).unwrap();
    let imported = flp::project::load(&file).unwrap();
    assert_eq!(imported.channels[0].pitch_cents, 300);
    assert_eq!(imported.channels[0].volume, 0.625);
    assert_eq!(imported.channels[0].pan, -0.25);
    assert_eq!(imported.channels[0].mixer_track, 2);
    assert_eq!(imported.mixer[1].volume, Some(0.625));
    assert_eq!(imported.mixer[1].pan, Some(-0.25));
    assert_eq!(imported.mixer[1].routes, vec![0, 2]);
    assert_eq!(
        imported.channels[0].sound.stretch,
        original.channels[0].sound.stretch
    );
    assert_eq!(
        imported.channels[0].envelopes[model::Envelope::VOLUME].attack,
        512
    );
    assert!(imported.patterns[0].notes[0].slide());

    let mut session = Session::new(imported.clone(), Transport::new(None), settings);
    project_io::open_in(&mut session, file.clone(), imported, dir.join("source.flp"));
    haze_state::apply_session(&mut session, &file);
    {
        let project = session.project.project_mut_for_test();
        let clip = &mut project.arrangements[0].clips[0];
        clip.set_pitch_cents(-723);
        clip.set_clip_pan(0.42);
        clip.set_reversed(true);
    }
    let target = dir.join("edited.hz");
    let (result, message) = project_io::save(&mut session, &target);
    assert!(result.is_ok(), "{message}");
    let (file, project, _) = project_io::read(&target).unwrap();
    let settings = SettingsStore::memory();
    let mut reopened = Session::new(project.clone(), Transport::new(None), settings);
    project_io::open_in(&mut reopened, file.clone(), project, target);
    haze_state::apply_session(&mut reopened, &file);
    let project = &reopened.project;
    assert_eq!(project.tempo, Some(143.0));
    assert_eq!(project.channels[0].pitch_cents, 300);
    assert_eq!(project.channels[0].volume, 0.625);
    assert_eq!(project.channels[0].pan, -0.25);
    assert_eq!(project.channels[0].mixer_track, 2);
    assert_eq!(project.mixer[1].volume, Some(0.625));
    assert_eq!(project.mixer[1].pan, Some(-0.25));
    assert_eq!(project.mixer[1].routes, vec![0, 2]);
    assert_eq!(
        project.channels[0].sound.stretch,
        original.channels[0].sound.stretch
    );
    assert_eq!(
        project.channels[0].envelopes[model::Envelope::VOLUME].attack,
        512
    );
    let restored_note = project.patterns[0].notes[0];
    assert_eq!(
        (restored_note.key, restored_note.velocity, restored_note.pan),
        (67, 83, 39)
    );
    assert!(restored_note.slide());
    let clip = project.arrangements[0].clips[0];
    assert_eq!(clip.pitch_cents(), -723);
    assert_eq!(clip.clip_pan(), 0.42);
    assert!(clip.reversed());
    assert_eq!(clip.gain(), 2.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unavailable_plugin_state_and_unknown_wrapper_records_survive_saves() {
    use flp::wrapper::{self, Records};

    let dir = std::env::temp_dir().join(format!(
        "haze-missing-plugin-roundtrip-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = SettingsStore::memory();
    let mut project = projects::default_project(&settings);
    let row = projects::add_plugin_channel(&mut project, wrapper::WRAPPER);
    let reference = model::PluginRef {
        format: "vst3".into(),
        id: "00112233445566778899AABBCCDDEEFF".into(),
        name: "Unavailable Test Instrument".into(),
        vendor: "Test Vendor".into(),
        path: "/missing/instrument.vst3".into(),
        state: vec![0, 255, 13, 42, 0, 128],
    };
    let mut records = Records::parse(&wrapper::encode(None, &reference)).unwrap();
    records.set(901, vec![17, 0, 200, 1]);
    let original = records.to_bytes();
    project.channels[row].plugin = Some(wrapper::WRAPPER.into());
    project.channels[row].plugin_state = Some(original.clone());

    let mut session = Session::new(project, Transport::new(None), settings);
    let first = dir.join("first.hz");
    let (result, message) = project_io::save(&mut session, &first);
    assert!(result.is_ok(), "{message}");
    let (file, project, _) = project_io::read(&first).unwrap();
    let mut reopened = Session::new(
        project.clone(),
        Transport::new(None),
        SettingsStore::memory(),
    );
    project_io::open_in(&mut reopened, file, project, first);
    let second = dir.join("second.hz");
    let (result, message) = project_io::save(&mut reopened, &second);
    assert!(result.is_ok(), "{message}");
    let (_, project, _) = project_io::read(&second).unwrap();
    let restored = project.channels[row].plugin_state.as_deref().unwrap();
    assert_eq!(restored, original);
    assert_eq!(wrapper::decode(restored), Some(reference));
    assert_eq!(
        Records::parse(restored).unwrap().get(901),
        Some([17, 0, 200, 1].as_slice())
    );
    let _ = std::fs::remove_dir_all(dir);
}
