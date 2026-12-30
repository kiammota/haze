// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[test]
fn sampler_envelope_user_edits_undo_together_and_persist_manual_off() {
    let path = std::env::temp_dir().join(format!("haze-envelope-{}.flp", std::process::id()));
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.sync_samplers(None);
    app.params_tick();
    app.state
        .session
        .settings
        .set_check(&crate::prefs::UNDO_KNOB_TWEAKS, true);
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.kind.is_sampler())
        .unwrap();
    let index = |app: &App, id: &str| {
        let hash = haze_sampler::params::parameter_id(id);
        app.state.session.params.lists[&row]
            .params
            .iter()
            .position(|p| p.id == hash)
            .unwrap()
    };
    let (attack, on) = (index(&app, "envvol_att"), index(&app, "envvol_on"));
    let value = |app: &App, i| crate::params_ui::param_value(&app.state, row, i).unwrap();
    let old = value(&app, attack);
    assert!(value(&app, on) < 0.5);
    let new = if old < 0.6 { 0.75 } else { 0.25 };
    assert!(crate::params_ui::set_user_param(
        &mut app.state,
        row,
        attack,
        new
    ));
    assert!(value(&app, on) > 0.5);
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    app.host_commands();
    app.params_tick();
    assert!((value(&app, attack) - old).abs() < 1e-5 && value(&app, on) < 0.5);
    app.key(&crate::keys::Key::Character("y".into()), true, false);
    app.host_commands();
    app.params_tick();
    assert!((value(&app, attack) - new).abs() < 1e-5 && value(&app, on) > 0.5);
    assert!(crate::params_ui::set_user_param(
        &mut app.state,
        row,
        on,
        0.0
    ));
    app.save_to_for_test(path.clone());
    let saved = crate::app::read_saved_project_for_test(&path);
    assert!(!saved.channels[row].envelopes[model::Envelope::VOLUME].enabled);
    let _ = std::fs::remove_file(path);
}

#[test]
fn sampler_header_shows_controls_with_and_without_audio() {
    use std::sync::Arc;

    let path = std::env::temp_dir().join(format!("haze-sampler-header-{}.wav", std::process::id()));
    let audio: Vec<f32> = (0..38_400)
        .flat_map(|i| {
            let t = f64::from(i) / 48_000.0;
            let signal =
                ((std::f64::consts::TAU * 223.0 * t).sin() * (-3.0 * t).exp() * 0.6) as f32;
            [signal, signal * 0.8]
        })
        .collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &audio)
        .unwrap();

    let render = |sample: Option<&std::path::Path>, name: &str| {
        let mut app = App::new(None);
        let row = app
            .state
            .session
            .project
            .channels
            .iter()
            .position(|c| c.kind.is_sampler())
            .unwrap();
        let channel = &mut app.state.session.project.project_mut_for_test().channels[row];
        channel.sample_path = sample.map(|p| p.to_string_lossy().into_owned());
        channel.pan = -0.25;
        channel.volume = 0.55;
        channel.pitch_cents = 300;
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        app.sync_samplers(None);
        let state = app.state.session.plugins.hosted[&row]
            .inline
            .as_ref()
            .unwrap();
        let sampler = state.downcast_ref::<haze_sampler::HostState>().unwrap();
        let shared = Arc::clone(&sampler.shared);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while sample.is_some() && !shared.has_sample() && std::time::Instant::now() < deadline {
            app.plugin_tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(
            shared.has_sample(),
            sample.is_some(),
            "the editor has the expected sample"
        );
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, row)
            .unwrap();
        app.state.raise(Win::Hosted(row));
        let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
        frame(&mut app, &mut canvas, None);
        for action in [
            Action::ChannelEnable(row),
            Action::Knob(crate::knobs::KnobId::ChanPan(row)),
            Action::Knob(crate::knobs::KnobId::ChanVol(row)),
            Action::SamplerPitch(row),
            Action::SamplerRoute(row),
        ] {
            assert!(hit_rect(&app, &action).w > 0.0, "{action:?} is visible");
        }
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            canvas.pixmap.save_png(dir.join(name)).unwrap();
        }
        canvas
    };
    let empty = render(None, "sampler_header_empty.png");
    let loaded = render(Some(&path), "sampler_header_loaded.png");
    assert_ne!(
        empty.pixmap.data(),
        loaded.pixmap.data(),
        "the loaded editor shows its sample"
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn sampler_route_is_visible_selectable_and_persisted() {
    let path = std::env::temp_dir().join(format!("haze-sampler-route-{}.hz", std::process::id()));
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.sync_samplers(None);
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.kind.is_sampler())
        .unwrap();
    let initial = app.state.session.project.channels[row].mixer_track;
    let destination = app
        .state
        .session
        .project
        .mixer
        .iter()
        .map(|m| m.index)
        .find(|&t| t != initial)
        .unwrap();
    app.state
        .editor_host
        .open_inline(&app.state.session.plugins, row)
        .unwrap();
    app.state.raise(Win::Hosted(row));

    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);
    if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        canvas
            .pixmap
            .save_png(dir.join("sampler_route.png"))
            .unwrap();
    }
    let button = hit_rect(&app, &Action::SamplerRoute(row));
    for action in [
        Action::ChannelEnable(row),
        Action::Knob(crate::knobs::KnobId::ChanPan(row)),
        Action::Knob(crate::knobs::KnobId::ChanVol(row)),
        Action::SamplerPitch(row),
    ] {
        assert!(hit_rect(&app, &action).w > 0.0, "{action:?} is visible");
    }
    app.mouse_move(button.cx(), button.cy());
    app.mouse_down();
    app.mouse_up();
    app.mouse_down();
    app.mouse_up();
    assert_eq!(
        app.state.playlist.edit.as_ref().map(|e| e.target),
        Some(crate::playlist::EditTarget::TypeIn(
            crate::typein::Target::RackTrack(row),
            false
        )),
        "double-click opens numeric entry"
    );
    if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
        frame(&mut app, &mut canvas, None);
        canvas
            .pixmap
            .save_png(std::path::PathBuf::from(dir).join("sampler_route_edit.png"))
            .unwrap();
    }
    typed(&mut app, &destination.to_string());
    named(&mut app, crate::keys::NamedKey::Enter);
    assert_eq!(
        app.state.session.project.channels[row].mixer_track,
        destination
    );
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    assert_eq!(app.state.session.project.channels[row].mixer_track, initial);
    app.key(&crate::keys::Key::Character("y".into()), true, false);
    assert_eq!(
        app.state.session.project.channels[row].mixer_track,
        destination
    );

    app.save_to_for_test(path.clone());
    let saved = crate::app::read_saved_project_for_test(&path);
    assert_eq!(saved.channels[row].mixer_track, destination);
    let _ = std::fs::remove_file(path);
}

#[test]
fn compact_sampler_track_and_pitch_respond_to_wheel_and_master_entry() {
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.sync_samplers(None);
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.kind.is_sampler())
        .unwrap();
    app.state
        .editor_host
        .open_inline(&app.state.session.plugins, row)
        .unwrap();
    app.state.raise(Win::Hosted(row));
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);
    let track = hit_rect(&app, &Action::SamplerRoute(row));
    let pitch = hit_rect(&app, &Action::SamplerPitch(row));
    let old_pitch = app.state.session.project.channels[row].pitch_cents;
    app.mouse_move(pitch.cx(), pitch.cy());
    app.wheel(0.0, 1.0, false, false);
    assert_eq!(
        app.state.session.project.channels[row].pitch_cents,
        old_pitch + 100
    );
    frame(&mut app, &mut canvas, None);
    let old_track = app.state.session.project.channels[row].mixer_track;
    app.mouse_move(track.cx(), track.cy());
    app.wheel(0.0, 1.0, false, false);
    assert_eq!(
        app.state.session.project.channels[row].mixer_track,
        old_track + 1
    );
    app.mouse_down_right();
    assert_eq!(
        app.state.playlist.edit.as_ref().map(|e| e.target),
        Some(crate::playlist::EditTarget::TypeIn(
            crate::typein::Target::RackTrack(row),
            false
        ))
    );
    typed(&mut app, "Master");
    named(&mut app, crate::keys::NamedKey::Enter);
    assert_eq!(app.state.session.project.channels[row].mixer_track, 0);
}

#[test]
fn compact_sampler_header_interactions_and_saved_values() {
    use crate::knobs::KnobId;

    let path =
        std::env::temp_dir().join(format!("haze-sampler-controls-{}.hz", std::process::id()));
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.sync_samplers(None);
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.kind.is_sampler())
        .unwrap();
    app.state
        .editor_host
        .open_inline(&app.state.session.plugins, row)
        .unwrap();
    app.state.raise(Win::Hosted(row));
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);

    let on = hit_rect(&app, &Action::ChannelEnable(row));
    let enabled = app.state.session.project.channels[row].enabled;
    click(&mut app, &mut canvas, on);
    assert_eq!(app.state.session.project.channels[row].enabled, !enabled);
    app.mouse_move(on.cx(), on.cy());
    app.mouse_down_right();
    pick(&mut app, &mut canvas, "Enter value...");
    typed(&mut app, "On");
    named(&mut app, crate::keys::NamedKey::Enter);
    assert!(app.state.session.project.channels[row].enabled);

    for action in [
        Action::Knob(KnobId::ChanPan(row)),
        Action::Knob(KnobId::ChanVol(row)),
        Action::SamplerPitch(row),
        Action::SamplerRoute(row),
    ] {
        frame(&mut app, &mut canvas, None);
        let r = hit_rect(&app, &action);
        let value = |a: &App| {
            let c = &a.state.session.project.channels[row];
            match action {
                Action::Knob(KnobId::ChanPan(_)) => c.pan,
                Action::Knob(KnobId::ChanVol(_)) => c.volume,
                Action::SamplerPitch(_) => f64::from(c.pitch_cents),
                _ => f64::from(c.mixer_track),
            }
        };
        let before = value(&app);
        app.mouse_move(r.cx(), r.cy());
        app.wheel(0.0, 1.0, false, false);
        assert_ne!(value(&app), before, "wheel changes {action:?}");
        let before = value(&app);
        app.mouse_down();
        app.mouse_move(r.cx(), r.cy() - 40.0);
        app.mouse_up();
        assert_ne!(value(&app), before, "drag changes {action:?}");
        // Avoid interpreting the next click as a double click on the same control.
    }

    for (action, text) in [
        (Action::Knob(KnobId::ChanPan(row)), "40% left"),
        (Action::Knob(KnobId::ChanVol(row)), "-6dB"),
        (Action::SamplerPitch(row), "+125c"),
        (Action::SamplerRoute(row), "Master"),
    ] {
        frame(&mut app, &mut canvas, None);
        let r = hit_rect(&app, &action);
        app.mouse_move(r.cx(), r.cy());
        app.mouse_down_right();
        if matches!(action, Action::Knob(_)) {
            pick(&mut app, &mut canvas, "Enter value...");
        }
        assert!(
            matches!(
                app.state.playlist.edit.as_ref().map(|e| e.target),
                Some(crate::playlist::EditTarget::TypeIn(..))
            ),
            "direct entry opens for {action:?}"
        );
        typed(&mut app, text);
        named(&mut app, crate::keys::NamedKey::Enter);
    }
    let c = &app.state.session.project.channels[row];
    assert!((c.pan + 0.4).abs() < 1e-5);
    assert_eq!(c.pitch_cents, 125);
    assert_eq!(c.mixer_track, 0);
    let (pan, volume, pitch, track, enabled) =
        (c.pan, c.volume, c.pitch_cents, c.mixer_track, c.enabled);
    app.save_to_for_test(path.clone());
    let saved = crate::app::read_saved_project_for_test(&path);
    let c = &saved.channels[row];
    assert!(
        (c.pan - pan).abs() < 1e-5,
        "pan survives the project format"
    );
    assert!(
        (c.volume - volume).abs() < 1e-5,
        "volume survives the project format"
    );
    assert_eq!(
        (c.pitch_cents, c.mixer_track, c.enabled),
        (pitch, track, enabled)
    );
    let _ = std::fs::remove_file(path);
}

#[test]
fn linked_reverse_undo_updates_all_clip_instances_without_waiting_for_audio() {
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.sync_samplers(None);
    app.params_tick();
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.kind.is_sampler())
        .unwrap();
    let channel = app.state.session.project.channels[row].index;
    let info = app
        .state
        .session
        .plugins
        .param_infos(row)
        .into_iter()
        .find(|p| p.name == haze_sampler::params::FX_REVERSE)
        .unwrap();
    let clips = &mut crate::playlist::arr_mut(&mut app.state.session).clips;
    clips.push(model::Clip::new(
        0,
        960,
        0,
        model::ClipSource::Channel(channel),
    ));
    clips.push(model::Clip::new(
        960,
        960,
        1,
        model::ClipSource::Channel(channel),
    ));

    let reverse = |app: &App| {
        app.state.session.project.channels[row].sound.fx.flags & model::SampleFx::REVERSE != 0
    };
    for on in [true, false, true] {
        // A linked control can be queued for the next callback, without a plugin event.
        app.state
            .session
            .params
            .set_by_linked(row, info.id, if on { 1.0 } else { 0.0 });
        app.params_tick();
        assert_eq!(reverse(&app), on);
        assert_eq!(
            crate::playlist::clips(&app.state.session)
                .iter()
                .filter(|c| c.source == model::ClipSource::Channel(channel))
                .count(),
            2
        );
    }
}
