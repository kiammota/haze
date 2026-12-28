// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

fn solo_routing_app() -> App {
    let mut a = app();
    track_ids(&mut a.state);
    for m in &mut a.state.session.project.project_mut_for_test().mixer {
        m.routes.clear();
        m.send_levels.clear();
        m.enabled = true;
    }
    for (src, dests) in
        [(1, vec![2]), (2, vec![3]), (3, vec![0]), (4, vec![2]), (5, vec![1]), (6, vec![3]), (7, vec![0]), (8, vec![5])]
    {
        track_mut(&mut a.state.session, src).unwrap().routes = dests;
    }
    track_mut(&mut a.state.session, 7).unwrap().enabled = false;
    a
}

fn solo_enabled(a: &App) -> Vec<u16> {
    a.state.session.project.mixer.iter().filter(|m| m.enabled).map(|m| m.index).collect()
}

#[test]
fn solo_follows_sources_and_destinations_without_sibling_sources() {
    let mut a = solo_routing_app();
    let before = solo_enabled(&a);
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, true);
    assert_eq!(solo_enabled(&a), [0, 1, 2, 3, 5, 8], "chained buses and sources, excluding siblings");
    routing::solo_set_with_routing(&mut a.state, &[2], false, true, true);
    assert_eq!(solo_enabled(&a), [0, 1, 2, 3, 4, 5, 8], "bus solo includes all of its sources");
    routing::solo_set_with_routing(&mut a.state, &[1, 6], false, true, true);
    assert_eq!(solo_enabled(&a), [0, 1, 2, 3, 5, 6, 8], "multiple solo roots");
    routing::solo_set_with_routing(&mut a.state, &[1, 6], false, true, true);
    assert_eq!(solo_enabled(&a), before, "original mute restored");
}

#[test]
fn solo_without_routing_retains_legacy_and_alt_behavior() {
    let mut a = solo_routing_app();
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, false);
    assert_eq!(solo_enabled(&a), [0, 1, 2, 3]);
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, false);
    routing::solo_set_with_routing(&mut a.state, &[1], true, true, false);
    assert_eq!(solo_enabled(&a), [0, 1, 2, 3, 5, 8]);
}

#[test]
fn routing_solo_restores_locked_tracks_and_legacy_respects_the_lock() {
    let mut a = solo_routing_app();
    track_mut(&mut a.state.session, 4).unwrap().mute_lock = true;
    track_mut(&mut a.state.session, 7).unwrap().mute_lock = true;
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, true);
    assert!(!track(&a.state.session, 4).unwrap().enabled);
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, true);
    assert!(track(&a.state.session, 4).unwrap().enabled);
    assert!(!track(&a.state.session, 7).unwrap().enabled);
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, false);
    assert!(track(&a.state.session, 4).unwrap().enabled);
    assert!(!track(&a.state.session, 7).unwrap().enabled);
}

#[test]
fn changing_routing_preference_updates_an_active_solo() {
    let mut a = solo_routing_app();
    track_mut(&mut a.state.session, 4).unwrap().mute_lock = true;
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, true);
    assert_eq!(solo_enabled(&a), [0, 1, 2, 3, 5, 8]);
    routing::refresh_solo_with_routing(&mut a.state, false);
    assert_eq!(solo_enabled(&a), [0, 1, 2, 3, 4]);
    routing::refresh_solo_with_routing(&mut a.state, true);
    assert_eq!(solo_enabled(&a), [0, 1, 2, 3, 5, 8]);
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, true);
    assert!(track(&a.state.session, 4).unwrap().enabled);
    assert!(!track(&a.state.session, 7).unwrap().enabled);
}

#[test]
fn routing_solo_restores_the_snapshot_after_a_manual_mute() {
    let mut a = solo_routing_app();
    let before = solo_enabled(&a);
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, true);
    track_mut(&mut a.state.session, 1).unwrap().enabled = false;
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, true);
    assert_eq!(solo_enabled(&a), before);
}

#[test]
fn solo_follows_route_edits_and_their_undo_redo() {
    let mut a = solo_routing_app();
    // Exercise the normal command path and its topology notifications.
    solo_set(&mut a.state, &[1], false, true);
    assert_eq!(solo_enabled(&a), [0, 1, 2, 3, 5, 8]);
    let id = |a: &App, n| track(&a.state.session, n).unwrap().id.0;
    let from = id(&a, 1);
    let commands = vec![
        Command::SetSend { from, to: id(&a, 2), level: None },
        Command::SetSend { from, to: id(&a, 7), level: Some(0.8) },
    ];
    crate::control_ui::command(&mut a.state, "Mixer routing", None, commands).unwrap();
    assert_eq!(solo_enabled(&a), [0, 1, 5, 7, 8]);
    assert!(crate::history_ui::undo(&mut a.state).is_some());
    assert_eq!(solo_enabled(&a), [0, 1, 2, 3, 5, 8]);
    assert!(crate::history_ui::redo(&mut a.state).is_some());
    assert_eq!(solo_enabled(&a), [0, 1, 5, 7, 8]);
    solo_set(&mut a.state, &[1], false, true);
    assert!(!track(&a.state.session, 7).unwrap().enabled);
}

#[test]
fn solo_reaches_the_master_without_the_other_bus_input() {
    struct Inputs;
    impl engine::DeviceInput for Inputs {
        fn channels(&self) -> usize {
            2
        }
        fn read(&mut self, out: &mut [f32]) {
            for frame in out.as_chunks_mut::<2>().0 {
                frame.copy_from_slice(&[0.2, 0.5]);
            }
        }
    }
    let render = |project: &model::Project| {
        let mut samples = engine::SampleLibrary::new(None);
        let mut engine = engine::Engine::new(project, &mut samples, 48000, engine::PlayMode::Pattern(1));
        engine.set_looping(true);
        engine.set_device(1, Some(Box::new(Inputs)));
        let mut output = vec![0.0; 8192];
        engine.process(&mut output);
        output[4096..].iter().map(|v| v.abs()).fold(0.0, f32::max)
    };
    let mut a = solo_routing_app();
    for (n, input) in [(1, 1), (4, 2)] {
        let m = track_mut(&mut a.state.session, n).unwrap();
        m.audio_in = input;
        m.monitor = model::MONITOR_ON;
    }
    let both = render(&a.state.session.project);
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, true);
    let solo = render(&a.state.session.project);
    assert!(solo > 0.01 && both > solo * 2.0, "both {both}, solo {solo}");
    routing::solo_set_with_routing(&mut a.state, &[1], false, true, true);
    assert!((render(&a.state.session.project) - both).abs() < 1e-5);
}
