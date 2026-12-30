// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The CPU panel opens Settings > Audio; its combos open menus over the window and a choice becomes the audio
/// settings (spec: ui/main-window.md "CPU panel", ui/settings.md "Audio").
#[test]
fn cpu_panel_and_audio_settings() {
    use crate::audio_cfg::AudioCfg;
    use crate::views::settings::{SAct, AUDIO, BUFFER_LENGTH, OUTPUT_DEVICE, SAMPLE_RATE};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::CpuPanel);
    assert!(
        app.state
            .cpu
            .update(std::time::Instant::now(), Some(0.25), 3, 0, 0)
    );
    app.mouse_move(r.cx(), r.cy());
    assert!(
        app.hint.contains("Audio load 25%") && app.hint.contains("3 voices"),
        "{}",
        app.hint
    );
    // One click does nothing; the menu's Audio settings opens the Audio tab.
    click(&mut app, &mut c, r);
    assert!(!app.state.settings.open);
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    frame(&mut app, &mut c, None);
    let i = app
        .state
        .playlist
        .popup
        .as_ref()
        .expect("the panel's menu")
        .items
        .iter()
        .position(|it| it.label == "Audio settings")
        .unwrap();
    let item = hit_rect(&app, &Action::PlPopup(i));
    click(&mut app, &mut c, item);
    assert!(app.state.settings.open && app.state.settings.tab == AUDIO);
    assert!(!app.state.settings.status[0].is_empty());
    let combo = |app: &App, label: &str| {
        app.hits
            .iter()
            .rev()
            .find(|h| matches!(&h.action, Action::Settings(SAct::Combo(l, ..)) if *l == label))
            .map(|h| h.rect)
            .unwrap_or_else(|| panic!("{label} works"))
    };
    let devices = if cfg!(windows) {
        "Windows devices"
    } else {
        "Default device"
    };
    // The buffer lengths start with the device's own ("Device default", or its period where Windows says it).
    let mut menus = vec![
        (OUTPUT_DEVICE, devices),
        (SAMPLE_RATE, "Device rate"),
        (BUFFER_LENGTH, "Device"),
    ];
    if cfg!(windows) || cfg!(target_os = "linux") {
        menus.push((views::settings::MODE, views::settings::MODE_SHARED));
    }
    for (label, first) in menus {
        let r = combo(&app, label);
        click(&mut app, &mut c, r);
        let p = app
            .state
            .playlist
            .popup
            .as_ref()
            .unwrap_or_else(|| panic!("{label} opens a menu"));
        assert!(
            p.items[0].label.starts_with(first),
            "{label}: {}",
            p.items[0].label
        );
        assert!((p.y - r.bottom()).abs() < 2.0, "under its box");
        // The menu is painted over the settings window: its rows take the clicks (the first row under a heading).
        let row = if p.items[0].head { 30.0 } else { 10.0 };
        assert!(
            app.top_hit(r.x + 10.0, r.bottom() + row)
                .is_some_and(|h| matches!(h.action, Action::PlPopup(_)))
        );
        app.state.playlist.popup = None;
        frame(&mut app, &mut c, None);
    }
    let r = combo(&app, BUFFER_LENGTH);
    click(&mut app, &mut c, r);
    // (Windows shared mode offers only lengths that change something: here, longer than the buffer it grants.)
    let i = app
        .state
        .playlist
        .popup
        .as_ref()
        .unwrap()
        .items
        .iter()
        .position(|it| it.label.starts_with("2048 frames"))
        .expect("2048 offered");
    let r = hit_rect(&app, &Action::PlPopup(i));
    click(&mut app, &mut c, r);
    assert!(app.state.playlist.popup.is_none());
    assert_eq!(AudioCfg::current().buffer, Some(2048));
    assert_eq!(app.state.settings.audio.buffer, Some(2048));
    // Back to the defaults for the other tests in this process.
    AudioCfg::default().apply();
}

/// How far ahead of an ASIO driver playback renders (spec: audio/devices.md "Render-ahead"): plays a song, muted, at
/// each buffer length for a while with an edit every second, and prints the frames queued when the driver asked for
/// a block (least, mean, most), the driver's own latency, the longest time between two blocks (a driver that
/// stalled), the audio load and the dropouts. Needs the driver installed and free. LEMON_ASIO: the driver
/// ("ASIO4ALL v2"); LEMON_ASIO_BUFFERS: the lengths ("64,128,256");
/// LEMON_SONG: an .flp to play, or "trio:<n>" for a pattern of n Lemon Trio channels playing chords on every step;
/// LEMON_PLUGINS: host the song's plugins the app's last scan found; LEMON_SECONDS: how long at each length (30);
/// LEMON_RUNS: how many times each length is played (1).
#[test]
#[ignore]
fn render_ahead_on_asio() {
    use crate::audio_cfg::AudioCfg;
    use std::time::{Duration, Instant};
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let driver = var("LEMON_ASIO").unwrap_or_else(|| "ASIO4ALL v2".into());
    let buffers: Vec<u32> = var("LEMON_ASIO_BUFFERS")
        .unwrap_or_else(|| "64,128,256".into())
        .split(',')
        .filter_map(|b| b.trim().parse().ok())
        .collect();
    let seconds: u64 = var("LEMON_SECONDS")
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    let runs: usize = var("LEMON_RUNS").and_then(|s| s.parse().ok()).unwrap_or(1);
    let Some(song) = var("LEMON_SONG") else {
        return eprintln!("LEMON_SONG names no song");
    };
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    // LEMON_PLUGINS: the plugins the app's last scan found too (the song's FL plugins, hosted as the app hosts them).
    if var("LEMON_PLUGINS").is_some() {
        app.load_plugins();
    }
    let run = |app: &mut App, ms: u64| {
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_millis(ms) {
            app.tick();
            std::thread::sleep(Duration::from_millis(4));
        }
    };
    if let Some(n) = song.strip_prefix("trio:") {
        // A heavy pattern instead of a song: `n` Lemon Trio channels, each playing four-note chords on every step,
        // a beat long.
        let index = app
            .state
            .session
            .plugins
            .index_of(crate::osc3::LEMON_TRIO)
            .expect("Lemon Trio");
        let mut notes = Vec::new();
        for c in 0..n.parse::<u16>().unwrap_or(8) {
            let row = add_plugin_channel(
                app.state.session.project.project_mut_for_test(),
                crate::osc3::LEMON_TRIO,
            );
            app.state
                .session
                .plugins
                .create(row, index)
                .expect("a Lemon Trio instance");
            app.state.session.hosted_rows.push(row);
            let ch = app.state.session.project.channels[row].index;
            for i in 0..16 {
                for k in [0, 4, 7, 11] {
                    notes.push(model::Note {
                        length: 96,
                        key: 48 + c % 12 + k,
                        ..model::Note::step(ch, i * 24)
                    });
                }
            }
        }
        app.state.session.project.project_mut_for_test().patterns[0].notes = notes;
        app.state.set_song_mode(false);
        app.state
            .session
            .transport
            .set_instruments(app.state.session.plugins.instruments());
    } else {
        app.open(song.clone().into());
    }
    let t0 = Instant::now();
    while app.loading() {
        run(&mut app, 50);
        assert!(t0.elapsed() < Duration::from_secs(180), "the song loads");
    }
    run(&mut app, 500);
    // Muted: the master track's volume at 0 (the engine renders the same).
    if let Some(m) = app
        .state
        .session
        .project
        .project_mut_for_test()
        .mixer
        .iter_mut()
        .find(|m| m.index == 0)
    {
        m.volume = Some(0.0);
    }
    let (tempo, ppq) = (
        app.state.session.project.tempo.unwrap_or(140.0),
        app.state.session.project.ppq.max(1),
    );
    eprintln!(
        "{song}: {tempo} BPM, PPQ {ppq}, {} hosted rows",
        app.state.session.hosted_rows.len()
    );
    eprintln!(
        "driver | block | rate | tick | ahead min / mean / max (frames) | mean ms | driver latency | longest gap ms | load | dropouts"
    );
    for &b in &buffers {
        for _ in 0..runs {
            AudioCfg {
                asio: true,
                device: Some(driver.clone()),
                rate: None,
                buffer: Some(b),
                exclusive: false,
                input: None,
                jack: false,
            }
            .apply();
            app.state.session.transport.reopen();
            let t0 = Instant::now();
            let info =
                loop {
                    run(&mut app, 50);
                    // The stream before the reopen may still be the one open for a moment: wait for the new length (a
                    // driver that refuses it runs at its own).
                    let settled = |i: &crate::device::DeviceInfo| {
                        i.fixed == Some(b) || t0.elapsed() > Duration::from_secs(3)
                    };
                    if let Some(i) =
                        app.state.session.transport.opened().filter(|i| {
                            i.host == crate::device::ASIO && i.name == driver && settled(i)
                        })
                    {
                        break Some(i);
                    }
                    if t0.elapsed() > Duration::from_secs(15) {
                        eprintln!(
                            "{driver} did not open: {:?}",
                            app.state.session.transport.take_error()
                        );
                        break None;
                    }
                };
            let Some(info) = info else { continue };
            app.act(Action::Play);
            run(&mut app, 2000);
            eprintln!(
                "{} instruments and {} effects hosted",
                app.state.session.hosted_rows.len(),
                app.state.session.plugins.hosted.len() - app.state.session.hosted_rows.len()
            );
            let _ = app.state.session.transport.take_ahead();
            let u0 = app.state.session.transport.underruns();
            let (mut min, mut max, mut sum, mut blocks, mut gap, mut load) =
                (u64::MAX, 0u64, 0.0f64, 0u64, 0u64, 0.0f32);
            for _ in 0..seconds {
                // An edit: the engine is rebuilt and swapped in at the position playing (LEMON_EDITS=0: none).
                if var("LEMON_EDITS").is_none_or(|v| v != "0") {
                    app.state
                        .session
                        .transport
                        .update(&app.state.session.project);
                }
                run(&mut app, 1000);
                load = load.max(app.state.session.transport.load());
                if let Some(a) = app.state.session.transport.take_ahead() {
                    (min, max, gap) = (min.min(a.min), max.max(a.max), gap.max(a.gap));
                    sum += a.mean * a.blocks as f64;
                    blocks += a.blocks;
                }
            }
            let du = app.state.session.transport.underruns() - u0;
            let rate = f64::from(info.rate);
            let mean = sum / blocks.max(1) as f64;
            let tick = rate * 60.0 / (tempo * f64::from(ppq));
            eprintln!(
                "{driver} | {} | {} | {tick:.0} | {min} / {mean:.0} / {max} | {:.2} | {:?} | {:.1} | {load:.2} | {du}",
                app.state.session.transport.block(),
                info.rate,
                mean * 1000.0 / rate,
                info.latency,
                gap as f64 / 1000.0,
            );
            app.act(Action::Stop);
            run(&mut app, 500);
        }
    }
}

/// ADD â–¸ Haze Sampler with "Open new plugin windows floating" on: the new channel's instance opens detached; channels added
/// before and the project's own keep docked (spec: ui/settings-choices.md "Miscellaneous: naming, detached plugins
/// and startup").
#[test]
fn added_sampler_channels_take_the_detach_check() {
    let mut a = App::new(None);
    a.state.session.plugins = crate::plugins::Plugins::default();
    a.state.session.plugins.available = crate::plugins::builtin();
    let sampler = a
        .state
        .session
        .plugins
        .index_of(crate::plugins::HAZE_SAMPLER)
        .unwrap();
    crate::plugin_menu::add_generator(&mut a, sampler, None);
    let off = a
        .state
        .session
        .pending_open
        .expect("its window opens once hosted");
    a.sync_samplers(None);
    a.state.session.pending_open = None;
    crate::prefs::set_check(&crate::prefs::DETACH_NEW, true);
    crate::plugin_menu::add_generator(&mut a, sampler, None);
    let on = a.state.session.pending_open.unwrap();
    a.sync_samplers(None);
    a.state.editor_host.sync(&mut a.state.session.plugins);
    let detached = |r: usize| {
        a.state
            .editor_host
            .editors
            .get(&r)
            .is_some_and(|e| e.detached)
    };
    assert!(detached(on));
    assert!(!detached(off), "added before: keeps its mode");
    assert!(!detached(0), "the project's channel");
}

/// Haze Sampler's settings are saved with the project and come back when it is reopened (spec:
/// plugins/lemon-sampler.md Â§7): envelopes and LFOs, the channel filter, declick, the sampler flags, the start
/// offset, the precomputed settings and the root note page. Untouched settings keep the channel's own values.
#[test]
fn sampler_settings_save_and_reopen() {
    use serde_json::json;
    let flp = std::env::temp_dir().join(format!("os_sampler_settings_{}.flp", std::process::id()));
    let mut a = App::new(None);
    a.state.session.plugins = crate::plugins::Plugins::default();
    a.state.session.plugins.available = crate::plugins::builtin();
    a.sync_samplers(None);
    let row = (0..a.state.session.project.channels.len())
        .find(|&r| a.state.session.project.channels[r].kind.is_sampler())
        .expect("a sampler channel");
    assert!(a.state.session.hosted_rows.contains(&row));
    let untouched = a.state.session.project.channels[row].clone();
    let edits = [
        ("envvol_on", json!({ "bool": true })),
        ("envvol_att", json!({ "f32": 0.5 })),
        ("envvol_tempo", json!({ "bool": true })),
        ("envvol_lfo_amt", json!({ "f32": -0.5 })),
        ("envvol_lfo_shape", json!({ "i32": 2 })),
        ("envpitch_amt", json!({ "f32": 0.25 })),
        ("f_cut", json!({ "f32": 0.25 })),
        ("f_type", json!({ "i32": 3 })),
        ("declick", json!({ "i32": 2 })),
        ("loop_use", json!({ "bool": false })),
        ("fx_reverse", json!({ "bool": true })),
        ("fx_boost", json!({ "f32": 0.5 })),
        ("fx_start", json!({ "f32": 0.25 })),
        ("fx_sdelay", json!({ "f32": -0.5 })),
        ("envpan_lfo_global", json!({ "bool": true })),
        ("keep_disk", json!({ "bool": true })),
        ("resample", json!({ "bool": true })),
        ("start_offset", json!({ "f32": 0.125 })),
        ("root", json!({ "i32": 48 })),
        ("fine", json!({ "i32": -20 })),
        ("main_pitch", json!({ "bool": false })),
        ("add_key", json!({ "bool": true })),
        ("zone_lo", json!({ "i32": 37 })),
        ("zone_hi", json!({ "i32": 60 })),
    ];
    let st =
        crate::plugins::with_params(&a.state.session.plugins.state(row).unwrap(), &edits).unwrap();
    assert!(a.state.session.plugins.set_state(row, &st));

    // Saving copies them into the channel, in the file's units.
    a.save_to(flp.clone());
    assert!(
        a.state
            .message
            .as_deref()
            .is_some_and(|m| m.starts_with("Saved")),
        "{:?}",
        a.state.message
    );
    let ch = &a.state.session.project.channels[row];
    let vol = &ch.envelopes[model::Envelope::VOLUME];
    assert!(
        vol.enabled
            && vol.attack == 32768
            && vol.flags & 1 == 1
            && vol.lfo_amount == -64
            && vol.lfo_shape == 2
    );
    // The pitch record's amount is in cents (Â±2400).
    assert_eq!(ch.envelopes[model::Envelope::PITCH].amount, 600);
    assert_eq!(
        ch.envelopes[model::Envelope::PAN].flags & 0x20,
        0x20,
        "global LFO"
    );
    // FL's new channel's flags (Load regions, Use loop points), loop points off, Keep on disk and Resample on.
    assert_eq!(
        (
            ch.sound.cutoff,
            ch.sound.filter_type,
            ch.sound.declick,
            ch.sound.sampler_flags
        ),
        (64, 3, 2, Some(0x103))
    );
    assert_eq!(ch.sound.start_offset(), 0.125);
    let m = ch.misc;
    assert_eq!(
        (m.root, m.fine, m.main_pitch, m.add_key, m.key_range),
        (48, -20, false, true, [37, 60])
    );
    let fx = ch.sound.fx;
    assert_eq!(
        (fx.flags, fx.boost, fx.stereo_delay, fx.start()),
        (model::SampleFx::REVERSE, 128, 1024, 0.25)
    );
    // Everything not edited is as it was.
    assert_eq!(
        ch.envelopes[model::Envelope::PAN].attack,
        untouched.envelopes[model::Envelope::PAN].attack
    );
    assert_eq!(
        (fx.fade_in, fx.pogo, fx.length_bits),
        (
            untouched.sound.fx.fade_in,
            untouched.sound.fx.pogo,
            untouched.sound.fx.length_bits
        )
    );
    assert_eq!(ch.sound.resonance, untouched.sound.resonance);

    // Reopened: the file holds them, and the new Haze Sampler starts with them.
    let saved = ch.clone();
    let mut b = App::new(None);
    b.state.session.plugins = crate::plugins::Plugins::default();
    b.state.session.plugins.available = crate::plugins::builtin();
    b.open(flp.clone());
    let _ = std::fs::remove_file(&flp);
    let t0 = std::time::Instant::now();
    while !b.state.session.hosted_rows.contains(&row)
        && t0.elapsed() < std::time::Duration::from_secs(20)
    {
        b.plugin_tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let reopened = &b.state.session.project.channels[row];
    assert_eq!(
        (reopened.envelopes, reopened.sound),
        (saved.envelopes, saved.sound)
    );
    let (m, n) = (reopened.misc, saved.misc);
    assert_eq!(
        (m.root, m.fine, m.main_pitch, m.add_key, m.key_range),
        (n.root, n.fine, n.main_pitch, n.add_key, n.key_range)
    );
    let st = b
        .state
        .session
        .plugins
        .state(row)
        .expect("Haze Sampler hosted again");
    let v: serde_json::Value = serde_json::from_slice(&st[8..]).unwrap();
    for (id, want) in &edits {
        let got = &v["params"][*id];
        match (got.get("f32"), want.get("f32")) {
            (Some(g), Some(w)) => {
                assert!(
                    (g.as_f64().unwrap() - w.as_f64().unwrap()).abs() < 1e-6,
                    "{id}: {got} != {want}"
                )
            }
            _ => assert_eq!(got, want, "{id}"),
        }
    }
}

#[test]
fn sampler_reverse_tracks_edits_undo_redo_and_reopen() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target")
        .join(format!("os_sampler_reverse_{}.flp", std::process::id()));
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    let undo_knob_tweaks = app
        .state
        .session
        .settings
        .check(&crate::prefs::UNDO_KNOB_TWEAKS);
    app.state
        .session
        .settings
        .set_check(&crate::prefs::UNDO_KNOB_TWEAKS, true);
    app.sync_samplers(None);
    app.params_tick();
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|ch| ch.kind.is_sampler())
        .expect("a sampler channel");
    let info = app
        .state
        .session
        .plugins
        .param_infos(row)
        .into_iter()
        .find(|i| i.name == haze_sampler::params::FX_REVERSE)
        .expect("the sample Reverse parameter");
    let owner = app.state.session.project.channels[row].id.0;
    let reversed = |app: &App| {
        app.state.session.project.channels[row].sound.fx.flags & model::SampleFx::REVERSE != 0
    };
    let set = |app: &mut App, on| {
        assert!(app.state.session.plugins.set_param_named(
            row,
            haze_sampler::params::FX_REVERSE,
            if on { 1.0 } else { 0.0 }
        ));
        app.state.session.params.reread(row);
    };

    assert!(!reversed(&app));
    let initial = app.state.session.plugins.param_value(row, info.id).unwrap();
    crate::control::param_edit(&mut app.state.session, owner, &[(info.id, initial)], false);
    assert_eq!(
        app.state.session.history.newest_done(),
        Some(crate::control::command::PLUGIN_PARAMETER)
    );
    set(&mut app, true);
    app.state.session.control.saw_param(owner, info.id, 1.0);
    app.params_tick();
    assert!(
        reversed(&app),
        "activating Reverse updates the channel model immediately"
    );

    assert_eq!(
        crate::history_ui::undo(&mut app.state).as_deref(),
        Some(crate::control::command::PLUGIN_PARAMETER)
    );
    app.host_commands();
    assert!(
        app.state.session.plugins.param_value(row, info.id).unwrap() < 0.5,
        "Undo sets the sampler parameter"
    );
    app.params_tick();
    assert!(
        !reversed(&app),
        "Undo restores Reverse in the channel model"
    );

    assert_eq!(
        crate::history_ui::redo(&mut app.state).as_deref(),
        Some(crate::control::command::PLUGIN_PARAMETER)
    );
    app.host_commands();
    app.params_tick();
    assert!(reversed(&app), "Redo restores Reverse in the channel model");

    let before_off = app.state.session.plugins.param_value(row, info.id).unwrap();
    crate::control::param_edit(
        &mut app.state.session,
        owner,
        &[(info.id, before_off)],
        false,
    );
    set(&mut app, false);
    app.params_tick();
    assert!(
        !reversed(&app),
        "deactivating Reverse updates the channel model"
    );

    app.save_to(path.clone());
    let mut reopened = App::new(None);
    reopened.state.session.plugins = crate::plugins::Plugins::default();
    reopened.state.session.plugins.available = crate::plugins::builtin();
    reopened.open(path.clone());
    let started = std::time::Instant::now();
    while reopened.state.session.loading.is_some()
        || !reopened.state.session.hosted_rows.contains(&row)
    {
        reopened.plugin_tick();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(30),
            "sampler reopens"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        !reversed(&reopened),
        "the saved channel setting stays off after reopening"
    );
    let value = reopened
        .state
        .session
        .plugins
        .param_value(row, info.id)
        .unwrap();
    assert!(
        value < 0.5,
        "the reopened sampler state matches the channel: {value}"
    );
    let _ = std::fs::remove_file(path);
    app.state
        .session
        .settings
        .set_check(&crate::prefs::UNDO_KNOB_TWEAKS, undo_knob_tweaks);
}

/// A Haze Sampler state read back into the channel it started from changes nothing: every value the file holds,
/// even one a knob cannot show exactly, is kept while its knob is untouched.
#[test]
fn untouched_sampler_settings_store_as_they_were() {
    let mut pl = crate::plugins::Plugins::default();
    pl.available = crate::plugins::builtin();
    let index = pl.index_of(crate::plugins::HAZE_SAMPLER).unwrap();
    let mut ch = test_project().channels.remove(0);
    let vol = &mut ch.envelopes[model::Envelope::VOLUME];
    (
        vol.enabled,
        vol.attack,
        vol.sustain,
        vol.lfo_amount,
        vol.lfo_shape,
        vol.flags,
    ) = (true, 50, 77, -3, 1, 0x20 | 4 | 2);
    (
        ch.envelopes[model::Envelope::PITCH].amount,
        ch.envelopes[model::Envelope::PITCH].lfo_amount,
    ) = (1201, -7);
    (
        ch.sound.cutoff,
        ch.sound.resonance,
        ch.sound.filter_type,
        ch.sound.declick,
        ch.sound.sampler_flags,
    ) = (300, 64, 5, 6, Some(0x10b));
    (ch.sound.start_offset_bits, ch.sound.loop_points) = (0.3f64.to_bits(), Some([12, 34]));
    (
        ch.misc.root,
        ch.misc.fine,
        ch.misc.main_pitch,
        ch.misc.add_key,
        ch.misc.key_range,
    ) = (48, -35, false, true, [37, 300]);
    ch.sound.fx = model::SampleFx {
        flags: model::SampleFx::SWAP,
        boost: 77,
        trim: 32768,
        start_bits: 0.1f64.to_bits(),
        crossfade: 3,
        ..Default::default()
    };
    pl.create_with(
        0,
        index,
        Some(&crate::plugins::sampler_state(
            &crate::settings_file::store(),
            &ch,
        )),
    )
    .unwrap();
    let mut back = ch.clone();
    crate::plugins::store_sampler(
        &crate::settings_file::store(),
        &mut back,
        &pl.state(0).unwrap(),
    );
    assert_eq!(back, ch);
}

/// Loop points are frames of the sample file and Haze Sampler's loop knobs fractions of its last frame's index
/// (2000 for this 2001-frame file; spec: plugins/lemon-sampler.md Â§7): FL's values for the sample's ends show the
/// whole sample, stored points come back while the knobs are untouched, and a moved knob stores its frame.
#[test]
fn sampler_loop_points_are_frames_of_the_file() {
    use serde_json::json;
    let wav = std::env::temp_dir().join(format!("os_loop_points_{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        44100,
        &[0.25; 4002],
    )
    .unwrap();
    let mut pl = crate::plugins::Plugins::default();
    pl.available = crate::plugins::builtin();
    let index = pl.index_of(crate::plugins::HAZE_SAMPLER).unwrap();
    let mut ch = test_project().channels.remove(0);
    ch.sample_path = Some(wav.to_string_lossy().into_owned());
    let knobs = |pl: &crate::plugins::Plugins| {
        let v: serde_json::Value = serde_json::from_slice(&pl.state(0).unwrap()[8..]).unwrap();
        (
            v["params"]["loop_start"]["f32"].as_f64().unwrap(),
            v["params"]["loop_end"]["f32"].as_f64().unwrap(),
        )
    };
    for (points, want) in [([-1, i64::MAX], (0.0, 1.0)), ([500, 1500], (0.25, 0.75))] {
        ch.sound.loop_points = Some(points);
        pl.create_with(
            0,
            index,
            Some(&crate::plugins::sampler_state(
                &crate::settings_file::store(),
                &ch,
            )),
        )
        .unwrap();
        assert_eq!(knobs(&pl), want);
        let mut back = ch.clone();
        crate::plugins::store_sampler(
            &crate::settings_file::store(),
            &mut back,
            &pl.state(0).unwrap(),
        );
        assert_eq!(back.sound.loop_points, Some(points), "untouched");
    }
    let st = crate::plugins::with_params(
        &pl.state(0).unwrap(),
        &[("loop_start", json!({ "f32": 0.5 }))],
    )
    .unwrap();
    crate::plugins::store_sampler(&crate::settings_file::store(), &mut ch, &st);
    assert_eq!(ch.sound.loop_points, Some([1000, 1500]));
    // A channel without loop points gets them once a knob moves.
    ch.sound.loop_points = None;
    pl.create_with(
        0,
        index,
        Some(&crate::plugins::sampler_state(
            &crate::settings_file::store(),
            &ch,
        )),
    )
    .unwrap();
    let st = crate::plugins::with_params(
        &pl.state(0).unwrap(),
        &[("loop_end", json!({ "f32": 0.5 }))],
    )
    .unwrap();
    crate::plugins::store_sampler(&crate::settings_file::store(), &mut ch, &st);
    let _ = std::fs::remove_file(&wav);
    assert_eq!(ch.sound.loop_points, Some([0, 1000]));
}

/// An opened project decodes its samples on worker threads, then starts its samplers behind the progress panel;
/// loading ends with every sampler channel hosted on the shared decode (spec: ui/project-loading.md).
#[test]
fn opened_projects_load_their_samplers_first() {
    let flp = std::env::temp_dir().join(format!("os_loading_{}.flp", std::process::id()));
    let wav = std::env::temp_dir().join(format!("os_loading_{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.25; 96000],
    )
    .unwrap();
    let wav = wav.to_string_lossy().into_owned();
    let mut app = App::new(None);
    for c in app
        .state
        .session
        .project
        .project_mut_for_test()
        .channels
        .iter_mut()
        .filter(|c| c.kind.is_sampler())
    {
        c.sample_path = Some(wav.clone());
    }
    let rows: Vec<usize> = (0..app.state.session.project.channels.len())
        .filter(|&r| app.state.session.project.channels[r].kind.is_sampler())
        .collect();
    assert!(rows.len() > 1);
    app.save_to(flp.clone());
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    app.open(flp.clone());
    let _ = std::fs::remove_file(&flp);
    assert!(app.loading(), "opening starts loading");
    assert!(app.animating(), "the panel keeps ticking");
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    app.paint(&mut canvas, None);
    let t0 = std::time::Instant::now();
    while app.loading() && t0.elapsed() < std::time::Duration::from_secs(20) {
        app.plugin_tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!app.loading(), "loading ends");
    for &r in &rows {
        assert!(
            app.state.session.hosted_rows.contains(&r),
            "row {r} has its Haze Sampler"
        );
        assert_eq!(
            app.state.session.plugins.sampler_path(r).as_deref(),
            Some(wav.as_str())
        );
    }
    let _ = std::fs::remove_file(&wav);
}

/// The Misc tab's values are saved with the channel and come back on open (spec: audio/channel-misc.md
/// "Settings", audio/voice-levels.md, audio/swing.md, audio/note-rules.md), tracking, the arpeggiator and the echo
/// delay included: the first save adds their events, a later one patches them. Full portamento is not saved yet.
#[test]
fn channel_misc_save_and_reopen() {
    use crate::misc_page::M;
    let flp = std::env::temp_dir().join(format!("os_channel_misc_{}.hz", std::process::id()));
    let reopen = |a: &mut App| {
        a.save_to_for_test(flp.clone());
        assert!(
            a.state
                .message
                .as_deref()
                .is_some_and(|m| m.starts_with("Saved")),
            "{:?}",
            a.state.message
        );
        let mut b = App::new(None);
        b.state.session.plugins = crate::plugins::Plugins::default();
        b.open_for_test(flp.clone());
        b.wait_for_project_loading();
        b
    };
    let mut a = App::new(None);
    a.state.session.plugins = crate::plugins::Plugins::default();
    let row = 0;
    let untouched = a.state.session.project.channels[row].misc;
    // Values the file's units hold exactly.
    let first = [
        (M::LevelPan, 0.25),
        (M::LevelVol, 0.75),
        (M::LevelModX, 0.625),
        (M::LevelModY, 0.375),
        (M::PolyMax, 3.0),
        (M::PolySlide, 820.0 / 1024.0),
        (M::Porta, 1.0),
        (M::Mono, 1.0),
        (M::TimeGate, 499.0 / 997.0),
        (M::TimeShift, 0.25),
        (M::TimeSwing, 0.5),
        (M::Cut, 2.0),
        (M::CutBy, 3.0),
        (M::Root, 48.0),
        (M::Fine, -35.0),
        (M::MainPitch, 0.0),
        (M::AddKey, 1.0),
        (M::VolMid, 80.0),
        (M::VolPan, 0.75),
        (M::VolModX, 0.25),
        (M::VolModY, 1.0),
        (M::KeyMid, 72.0),
        (M::KeyPan, 0.0),
        (M::KeyModY, 0.625),
        (M::ArpDir, 4.0),
        (M::ArpTime, 600.0 / 997.0),
        (M::ArpGate, 0.625),
        (M::ArpRange, 0.0),
        (M::ArpRepeat, 3.0),
        (M::ArpSlide, 1.0),
        (M::ArpChord, 7.0),
        (M::EchoFeed, 0.375),
        (M::EchoPan, 0.625),
        (M::EchoModX, 0.25),
        (M::EchoModY, 0.625),
        (M::EchoPitch, 0.625),
        (M::EchoTime, 0.125),
        (M::Echoes, 7.0),
        (M::PingPong, 1.0),
        (M::FatMode, 1.0),
    ];
    for (m, v) in first {
        crate::misc_ui::set(&mut a, row, m, v);
    }
    let want = a.state.session.project.channels[row].misc;
    assert_ne!(want, untouched);
    let mut b = reopen(&mut a);
    assert_eq!(b.state.session.project.channels[row].misc, want);

    let second = [
        (M::LevelPan, 0.5),
        (M::LevelVol, 0.25),
        (M::PolyMax, 0.0),
        (M::Mono, 0.0),
        (M::TimeGate, 1.0),
        (M::TimeShift, 0.5),
        (M::TimeSwing, 1.0),
        (M::CutBy, 0.0),
        (M::Root, 72.0),
        (M::Fine, 20.0),
        (M::MainPitch, 1.0),
        (M::VolMid, 100.0),
        (M::KeyPan, 0.625),
        (M::ArpDir, 3.0),
        (M::ArpChord, -1.0),
        (M::ArpRepeat, 1.0),
        (M::EchoFeed, 0.5),
        (M::EchoModY, 0.5),
        (M::FatMode, 0.0),
    ];
    for (m, v) in second {
        crate::misc_ui::set(&mut b, row, m, v);
    }
    let want = b.state.session.project.channels[row].misc;
    let c = reopen(&mut b);
    let _ = std::fs::remove_file(&flp);
    assert_eq!(c.state.session.project.channels[row].misc, want);
}

/// An effect dragged from the plugin database onto the mixer goes into the current track's first free slot
/// (spec: ui/browser.md Â§3).
#[test]
fn browser_effect_drops_into_a_mixer_slot() {
    use crate::views::browser::{rows, Item};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.plugins.effects = vec![crate::plugin_db::fake("Test FX", host::Kind::Effect)];
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.state.z = vec![Win::Mixer];
    app.state.browser_tab = 2;
    app.state.browser_open.extend([
        "2:Plugin library/Effects".into(),
        "2:Plugin library/Effects/Other".into(),
    ]);
    frame(&mut app, &mut c, None);
    let i = rows(&app.state)
        .iter()
        .position(|r| r.item == Item::Effect(0))
        .expect("effect row");
    let src = hit_rect(&app, &Action::BrowserRow(i));
    let dst = hit_rect(&app, &Action::MixerArea);
    app.mouse_move(src.cx(), src.cy());
    app.mouse_down();
    app.mouse_move(src.cx() + 30.0, src.cy());
    app.mouse_move(dst.cx(), dst.cy());
    app.mouse_up();
    let t = app.state.selected_mixer;
    assert_eq!(
        crate::edit::mixer::slot_name(&app.state.session, t, 0).as_deref(),
        Some("Test FX")
    );
}

/// The wheel over a mixer effect slot moves the effect a slot a notch, up for wheel up, trading places with its
/// neighbour (spec: ui/mixer.md Â§7). With the mouse still, more notches move the same effect, which has left the
/// cursor; the first and last slots are the ends.
#[test]
fn wheel_moves_a_mixer_effect() {
    use crate::mixer::{run, MCmd, MHit};
    use crate::edit::mixer::slot_name;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.plugins.effects = vec![
        crate::plugin_db::fake("FX A", host::Kind::Effect),
        crate::plugin_db::fake("FX B", host::Kind::Effect),
    ];
    app.state.z = vec![Win::Mixer];
    run(&mut app, MCmd::AddEffect(0, 0));
    run(&mut app, MCmd::AddEffect(3, 1));
    frame(&mut app, &mut c, None);
    let t = app.state.selected_mixer;
    let slots = |app: &App| {
        (0..10)
            .map(|k| slot_name(&app.state.session, t, k).unwrap_or_default())
            .collect::<Vec<_>>()
    };
    let at = |app: &App, k: u8| hit_rect(app, &Action::Mix(MHit::SlotName(k)));
    let r = at(&app, 0);
    app.mouse_move(r.cx(), r.cy());
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(slots(&app)[..4], ["", "FX A", "", "FX B"], "down a slot");
    app.wheel(0.0, -1.0, false, false);
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(
        slots(&app)[..4],
        ["", "", "FX B", "FX A"],
        "the same effect, past the other one"
    );
    frame(&mut app, &mut c, None);
    let r = at(&app, 2);
    app.mouse_move(r.cx(), r.cy());
    app.wheel(0.0, 3.0, false, false);
    assert_eq!(
        slots(&app)[..4],
        ["FX B", "", "", "FX A"],
        "up, and no further than the first slot"
    );
}

/// Shift+wheel over a channel's name button (spec: ui/channel-rack.md Â§13): the channel moves a row a notch, up for
/// wheel up, and is the only one selected. With the mouse still, more notches move the same channel, which has left
/// the cursor. Without Shift, or over the steps, no channel moves.
#[test]
fn shift_wheel_moves_a_channel() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    let order = |app: &App| {
        (0..app.state.session.project.channels.len())
            .map(|r| crate::edit::rack::channel_name(&app.state.session, r))
            .collect::<Vec<_>>()
    };
    let b = order(&app);
    assert!(b.len() >= 5);
    let rows = |ix: [usize; 5]| ix.map(|i| b[i].clone());
    let name = hit_rect(&app, &Action::ChannelSelect(2));
    app.mouse_move(name.cx(), name.cy());
    app.wheel(0.0, -1.0, true, false);
    assert_eq!(order(&app)[..5], rows([0, 1, 3, 2, 4]), "down a row");
    assert_eq!(app.state.rack.sel, std::collections::BTreeSet::from([3]));
    frame(&mut app, &mut c, None);
    app.wheel(0.0, 1.0, true, false);
    app.wheel(0.0, 1.0, true, false);
    assert_eq!(
        order(&app)[..5],
        rows([0, 2, 1, 3, 4]),
        "the same channel, two rows up"
    );
    assert_eq!(app.state.rack.sel, std::collections::BTreeSet::from([1]));
    // Each move is a "Move channel" step, as the menu's: undo puts them back.
    assert_eq!(
        app.state.session.history.newest_done(),
        Some("Move channel")
    );
    while crate::history_ui::undo(&mut app.state).is_some() {}
    assert_eq!(order(&app), b, "undone back to the start");
    frame(&mut app, &mut c, None);
    let moved = order(&app);
    let name = hit_rect(&app, &Action::ChannelSelect(4));
    app.mouse_move(name.cx(), name.cy());
    app.wheel(0.0, 1.0, false, false);
    let step = hit_rect(&app, &Action::Step(4, 2));
    app.mouse_move(step.cx(), step.cy());
    app.wheel(0.0, 1.0, true, false);
    assert_eq!(order(&app), moved, "no Shift, or over the steps");
}
