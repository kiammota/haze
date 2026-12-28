// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// A new project's channel name, "Haze Sampler", fits the 100 % name button at every UI scale: the label keeps
/// 4 px on each side (§17). Runs with the platform's text engine (GDI's Cuprum on Windows, Barlow on Linux).
#[test]
fn default_name_button_shows_haze_sampler_whole() {
    let app = App::new(None);
    let w = crate::views::rack::cols(&app.state).name_w;
    assert_eq!(w, NAME_W);
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let mut c = ui::Canvas::new(64, 64, scale).expect("canvas");
        let text = c.text_width(ui::Font::new(14), crate::plugins::HAZE_SAMPLER);
        assert!(text <= w - 8.0, "{text} px at scale {scale}");
    }
}

// spec: ui/settings-choices.md "Advanced: Read sample root note and Read sample tempo information (2026-10-16)"
/// Both checks on (as found): the measured table, file by file, loaded with Load sample... into a channel whose
/// root is 50 and whose stretch is Resample x2 at +300 cents. A file without `smpl` sets the root back to C5;
/// `acid`'s beats set Auto and TIME (its tempo and root unused), PITCH and MUL kept; a file without `acid`, or with
/// 0 beats, keeps the stretch. What the file says is part of the load's history step, with none of its own.
#[test]
fn loaded_wavs_set_the_root_note_and_beats() {
    use crate::prefs::{check, READ_ROOT_NOTE, READ_TEMPO};
    assert!(check(&READ_ROOT_NOTE) && check(&READ_TEMPO), "both on by default");
    let mut app = App::new(None);
    let r = sampler_row(&app);
    let steps = app.state.session.history.len();
    let was = [0, 300, 10000, 0];
    type SampleCase<'a> = (&'a str, f32, Vec<Vec<u8>>, u8, [u32; 4]);
    let cases: [SampleCase<'_>; 6] = [
        ("none", 2.0, vec![], 60, was),
        ("smpl72", 2.0, vec![smpl(72)], 72, was),
        ("acid4", 2.0, vec![acid(4, 64, 120.0)], 60, auto(4.0, was)),
        ("both", 2.0, vec![smpl(67), acid(4, 60, 95.0)], 67, auto(4.0, was)),
        // 8 beats at 120 BPM would last 4 s: the beats count, not the tempo.
        ("acid8", 2.0, vec![acid(8, 60, 120.0)], 60, auto(8.0, was)),
        ("acid0", 2.0, vec![acid(0, 60, 120.0)], 60, was),
    ];
    for (name, secs, extra, root, stretch) in cases {
        let ch = &mut app.state.session.project.project_mut_for_test().channels[r];
        (ch.misc.root, ch.sound.stretch) = (50, was);
        let p = tagged_wav(None, name, secs, &extra);
        sample_chosen(&mut app, r, p.clone());
        let ch = &app.state.session.project.channels[r];
        assert_eq!((ch.misc.root, ch.sound.stretch), (root, stretch), "{name}");
        assert_eq!(ch.sample_path.as_deref(), Some(p.to_string_lossy().as_ref()));
        let _ = std::fs::remove_file(p);
    }
    // A plain file after an `acid` one keeps Auto and its TIME.
    let (fitted, plain) = (tagged_wav(None, "fitted", 0.5, &[acid(4, 0, 120.0)]), tagged_wav(None, "plain", 0.5, &[]));
    app.state.session.project.project_mut_for_test().channels[r].sound.stretch = was;
    sample_chosen(&mut app, r, fitted.clone());
    sample_chosen(&mut app, r, plain.clone());
    assert_eq!(app.state.session.project.channels[r].sound.stretch, auto(4.0, was));
    assert_eq!(app.state.session.history.len(), steps + 8, "a step per load, none of the read's own");
    // A file that isn't a WAV (or can't be read) has no `smpl` either.
    app.state.session.project.project_mut_for_test().channels[r].misc.root = 50;
    read_tags(
        &crate::settings_file::store(),
        &mut app.state.session.project.project_mut_for_test().channels[r],
        std::path::Path::new("Z:/no such folder/loop.mp3"),
    );
    assert_eq!(app.state.session.project.channels[r].misc.root, 60);
    for p in [fitted, plain] {
        let _ = std::fs::remove_file(p);
    }
}

/// Off, each check leaves its setting as the channel had it; one off doesn't stop the other.
#[test]
fn read_sample_checks_off_leave_the_channel() {
    use crate::prefs::{set_check, READ_ROOT_NOTE, READ_TEMPO};
    let mut app = App::new(None);
    let r = sampler_row(&app);
    let was = [0, 0, 0, 0];
    let both = tagged_wav(None, "off", 0.5, &[smpl(72), acid(4, 64, 120.0)]);
    let load = |app: &mut App, root: bool, tempo: bool| {
        set_check(&READ_ROOT_NOTE, root);
        set_check(&READ_TEMPO, tempo);
        let ch = &mut app.state.session.project.project_mut_for_test().channels[r];
        (ch.misc.root, ch.sound.stretch) = (50, was);
        sample_chosen(app, r, both.clone());
        let ch = &app.state.session.project.channels[r];
        (ch.misc.root, ch.sound.stretch)
    };
    assert_eq!(load(&mut app, false, false), (50, was), "both off");
    assert_eq!(load(&mut app, true, false), (72, was), "root note only");
    assert_eq!(load(&mut app, false, true), (50, auto(4.0, was)), "tempo only");
    assert_eq!(load(&mut app, true, true), (72, auto(4.0, was)), "both on");
    let _ = std::fs::remove_file(both);
}

/// Every way a sample goes into a sampler channel reads it: a drop on the row, a drop below the rows (a new
/// channel), the browser's send. An audio clip channel keeps its settings.
#[test]
fn every_sample_load_reads_the_file() {
    use crate::browser::BCmd;
    let mut app = App::new(None);
    let r = sampler_row(&app);
    let y = crate::views::rack::name_rect(&app.state, r).unwrap().cy();
    let was = app.state.session.project.channels[r].sound.stretch;
    let dropped = tagged_wav(None, "drop", 0.5, &[smpl(72)]);
    app.sample_to_rack(dropped.to_string_lossy().into_owned(), y);
    assert_eq!(app.state.session.project.channels[r].misc.root, 72, "a drop on the row");
    let new = tagged_wav(None, "new", 0.5, &[smpl(67), acid(4, 60, 95.0)]);
    let n = app.state.session.project.channels.len();
    app.sample_to_rack(new.to_string_lossy().into_owned(), crate::views::rack::rect(&app.state).bottom() + 40.0);
    assert_eq!(app.state.session.project.channels.len(), n + 1);
    let ch = &app.state.session.project.channels[n];
    assert_eq!((ch.misc.root, ch.sound.stretch), (67, auto(4.0, [0; 4])), "a drop below the rows");
    // The browser's send, from a folder holding one sample.
    let dir = std::env::temp_dir().join(format!("app-tags-browser-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sent = tagged_wav(Some(&dir), "sent", 0.5, &[smpl(71), acid(2, 0, 120.0)]);
    app.state.browser_folders.push(dir.clone());
    app.state.browser_open.insert(crate::views::browser::disk_key(&dir));
    app.state.selected_channel = r;
    app.browser_cmd(BCmd::Send(1));
    let ch = &app.state.session.project.channels[r];
    assert_eq!(ch.sample_path.as_deref(), Some(sent.to_string_lossy().as_ref()));
    assert_eq!((ch.misc.root, ch.sound.stretch), (71, auto(2.0, was)), "the browser's send");
    // Not measured for audio clip channels: they keep theirs.
    let mut clip = app.state.session.project.channels[r].clone();
    (clip.kind, clip.misc.root) = (model::ChannelKind::AudioClip, 50);
    read_tags(&crate::settings_file::store(), &mut clip, &new);
    assert_eq!((clip.misc.root, clip.sound.stretch), (50, auto(2.0, was)));
    for p in [dropped, new] {
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The channel's Haze Sampler gets the root note and stretch the load read, with the sample, in the next tick;
/// a plain file after it keeps the stretch there too.
#[test]
fn haze_sampler_takes_what_the_load_read() {
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    let r = sampler_row(&app);
    app.plugin_tick();
    assert!(app.state.session.hosted_rows.contains(&r), "Haze Sampler hosts the row");
    let params = |app: &App| {
        let st = app.state.session.plugins.state(r).expect("state");
        let (_, json) = crate::plugins::state_json(&st);
        serde_json::from_slice::<serde_json::Value>(json).unwrap()["params"].clone()
    };
    let read = |app: &App| {
        let p = params(app);
        let steps = haze_sampler::params::time_steps(p["ts_time"]["f32"].as_f64().unwrap() as f32);
        (p["root"]["i32"].as_i64().unwrap(), p["ts_mode"]["i32"].as_i64().unwrap(), steps.round() as i64)
    };
    let auto_index = i64::from(haze_sampler::params::stretch_index(model::stretch_mode::AUTO));
    let both = tagged_wav(None, "hosted", 0.5, &[smpl(67), acid(4, 60, 95.0)]);
    sample_chosen(&mut app, r, both.clone());
    app.plugin_tick();
    assert_eq!(app.state.session.plugins.sampler_path(r).as_deref(), Some(both.to_string_lossy().as_ref()));
    assert_eq!(read(&app), (67, auto_index, 16), "root 67, Auto, 4 beats = 16 steps");
    let plain = tagged_wav(None, "hosted-plain", 0.5, &[]);
    sample_chosen(&mut app, r, plain.clone());
    app.plugin_tick();
    assert_eq!(app.state.session.plugins.sampler_path(r).as_deref(), Some(plain.to_string_lossy().as_ref()));
    assert_eq!(read(&app), (60, auto_index, 16), "back to C5, the stretch kept");
    for p in [both, plain] {
        let _ = std::fs::remove_file(p);
    }
}

// spec: ui/settings-choices.md "Undo history: the four checks (2026-10-16)", "Load channel sample(s)"
/// A sample load is one history step, "Load channel sample(s)", whichever way it comes in (Load sample..., a drop
/// on the row, the browser's send). Undo puts back the old sample, the old name ("Name channels after their sample or plugin" changed it),
/// root note and stretch, and the entry is drawn grey; redo loads the new ones again.
#[test]
fn a_sample_load_is_one_history_step() {
    use crate::browser::BCmd;
    use crate::history::LOAD_SAMPLE;
    use crate::history_ui::ctrl_alt_z;
    use crate::history_ui::ctrl_z;
    let mut app = App::new(None);
    let r = sampler_row(&app);
    let y = crate::views::rack::name_rect(&app.state, r).unwrap().cy();
    let dir = std::env::temp_dir().join(format!("app-tags-history-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    app.state.browser_folders.push(dir.clone());
    app.state.browser_open.insert(crate::views::browser::disk_key(&dir));
    let side = |app: &App| {
        let ch = &app.state.session.project.channels[r];
        (ch.sample_path.clone(), ch.name.clone(), ch.misc.root, ch.sound.stretch)
    };
    let was = [0, 300, 10000, 0];
    for how in ["Load sample...", "a drop on the row", "the browser's send"] {
        let ch = &mut app.state.session.project.project_mut_for_test().channels[r];
        (ch.sample_path, ch.name, ch.misc.root, ch.sound.stretch) =
            (Some("C:/old/808 Clap.wav".into()), Some("808 Clap".into()), 50, was);
        let before = side(&app);
        let steps = app.state.session.history.len();
        let file = tagged_wav(Some(&dir), "step", 0.5, &[smpl(67), acid(4, 60, 95.0)]);
        let path = file.to_string_lossy().into_owned();
        match how {
            "Load sample..." => sample_chosen(&mut app, r, file.clone()),
            "a drop on the row" => app.sample_to_rack(path.clone(), y),
            _ => {
                app.state.selected_channel = r;
                app.browser_cmd(BCmd::Send(1));
            }
        }
        let after = (Some(path), stem(&file), 67, auto(4.0, was));
        assert_eq!(side(&app), after, "{how}");
        assert_eq!(app.state.session.history.len(), steps + 1, "{how}: one step");
        assert_eq!(
            app.state.session.history.entries(&crate::settings_file::store()).last(),
            Some(&(steps + 1, LOAD_SAMPLE)),
            "{how}"
        );
        assert!(!app.state.session.history.undone(steps + 1));
        assert_eq!(ctrl_z(&mut app.state).as_deref(), Some("Undo: load channel sample(s)"));
        assert_eq!(side(&app), before, "{how}: undone");
        assert!(app.state.session.history.undone(steps + 1), "{how}: the undone step is drawn grey");
        assert_eq!(ctrl_alt_z(&mut app.state).as_deref(), Some("Redo: load channel sample(s)"));
        assert_eq!(side(&app), after, "{how}: redone");
        assert!(!app.state.session.history.undone(steps + 1));
        // Only one file at a time in the browser's folder: its send picks it.
        let _ = std::fs::remove_file(file);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_hosted_sampler_follows_undo_and_redo() {
    use crate::history_ui::ctrl_z;
    use crate::history_ui::ctrl_alt_z;
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    let r = sampler_row(&app);
    app.plugin_tick();
    assert!(app.state.session.hosted_rows.contains(&r));
    let start = sampler_side(&app, r);
    let auto_index = i64::from(haze_sampler::params::stretch_index(model::stretch_mode::AUTO));
    let (plain, both) =
        (tagged_wav(None, "undo-plain", 0.5, &[]), tagged_wav(None, "undo-both", 0.5, &[smpl(67), acid(4, 60, 95.0)]));
    let (plain_s, both_s) = (plain.to_string_lossy().into_owned(), both.to_string_lossy().into_owned());
    sample_chosen(&mut app, r, plain.clone());
    app.plugin_tick();
    sample_chosen(&mut app, r, both.clone());
    app.plugin_tick();
    assert_eq!(sampler_side(&app, r), (both_s.clone(), 67, auto_index, 16));
    ctrl_z(&mut app.state);
    app.plugin_tick();
    assert_eq!(sampler_side(&app, r), (plain_s.clone(), 60, 0, 0), "the plain file, C5, Resample");
    ctrl_alt_z(&mut app.state);
    app.plugin_tick();
    assert_eq!(sampler_side(&app, r), (both_s.clone(), 67, auto_index, 16), "redone");
    ctrl_z(&mut app.state);
    ctrl_z(&mut app.state);
    app.plugin_tick();
    assert_eq!(sampler_side(&app, r), start, "back to the channel's first sample (none)");
    // A drop below the rows: its channel's instrument goes with it and comes back.
    let n = app.state.session.project.channels.len();
    app.sample_to_rack(both_s.clone(), crate::views::rack::rect(&app.state).bottom() + 40.0);
    app.plugin_tick();
    assert_eq!(sampler_side(&app, n), (both_s.clone(), 67, auto_index, 16));
    ctrl_z(&mut app.state);
    app.plugin_tick();
    assert!(
        !app.state.session.plugins.hosted.contains_key(&n) && !app.state.session.hosted_rows.contains(&n),
        "the instrument goes"
    );
    ctrl_alt_z(&mut app.state);
    app.plugin_tick();
    assert!(app.state.session.hosted_rows.contains(&n));
    assert_eq!(sampler_side(&app, n), (both_s, 67, auto_index, 16), "hosted again from the channel");
    for p in [plain, both] {
        let _ = std::fs::remove_file(p);
    }
}

/// Change icon... ▸, Show waveform preview and MIDI channel through (§18; the first two are Haze's design):
/// the icon is the plugin window's, the waveform check is greyed on a channel without a sample and follows its
/// channel when the rows move, MIDI channel through is ticked by default.
#[test]
fn icon_waveform_and_through_entries() {
    let mut app = lock_app();
    app.state.session.project.project_mut_for_test().channels[0].sample_path = Some("kick.wav".into());
    app.state.session.project.project_mut_for_test().channels[1].sample_path = None;
    app.state.session.control.settle(app.state.session.project.project_mut_for_test());
    let entry = |app: &App, r: usize, label: &str| {
        let m = channel_menu(&app.state, r, 0.0, 0.0);
        m.items.into_iter().find(|i| i.label == label).unwrap_or_else(|| panic!("{label}"))
    };
    let icons = entry(&app, 0, "Change icon...");
    assert_eq!(icons.children.len(), 1 + crate::playlist::ICONS.len());
    assert_eq!((icons.children[0].label.as_ref(), icons.children[0].mark), ("None", Mark::Check(true)));
    crate::playlist::run(&mut app, icons.children[8].cmd.clone());
    assert_eq!(crate::playlist::window_icon(&app.state.session.project, 0), Some(crate::icons::Icon::Star));
    assert_eq!(entry(&app, 0, "Change icon...").children[8].mark, Mark::Check(true));

    assert!(!entry(&app, 1, "Show waveform preview").enabled, "no sample");
    let wave = entry(&app, 0, "Show waveform preview");
    assert_eq!((wave.enabled, wave.mark), (true, Mark::Check(false)));
    run(&mut app, RCmd::WavePreview(0));
    assert_eq!(entry(&app, 0, "Show waveform preview").mark, Mark::Check(true));
    assert_eq!(wave_preview(&app.state, 0), Some("kick.wav"));
    app.state.rack.select_only(0);
    run(&mut app, RCmd::MoveSel(1));
    assert_eq!(
        (wave_preview(&app.state, 0), wave_preview(&app.state, 1)),
        (None, Some("kick.wav")),
        "it follows its channel"
    );
    run(&mut app, RCmd::WavePreview(1));
    assert_eq!(wave_preview(&app.state, 1), None);

    assert_eq!(entry(&app, 0, "MIDI channel through").mark, Mark::Check(true), "ticked by default");
    run(&mut app, RCmd::Through(0));
    assert_eq!(entry(&app, 0, "MIDI channel through").mark, Mark::Check(false));
    assert!(!through(&app.state, 0) && through(&app.state, 1));
}

/// The name button draws the channel's icon and, with Show waveform preview ticked, its sample's waveform.
#[test]
fn name_button_shows_the_icon_and_the_waveform() {
    let wav = std::env::temp_dir().join(format!("os_rack_wave_{}.wav", std::process::id()));
    let frames: Vec<f32> = (0..9600).flat_map(|i| [(i as f32 * 0.05).sin() * 0.8; 2]).collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &frames).unwrap();
    let mut app = lock_app();
    let path = wav.to_string_lossy().into_owned();
    assert!(app.state.session.samples.wave(&app.state.session.settings, &path).is_some(), "prepare the waveform");
    app.state.session.project.project_mut_for_test().channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    app.state.session.control.settle(app.state.session.project.project_mut_for_test());
    app.state.raise(Win::ChannelRack);
    let button = |app: &mut App| -> Vec<u8> {
        let mut c = ui::Canvas::new(1600, 1000, 1.0).unwrap();
        app.paint(&mut c, None);
        let r = crate::views::rack::name_rect(&app.state, 0).expect("row 0 shown");
        let w = c.pixmap.width() as usize;
        let data = c.pixmap.data();
        (r.y as usize + 2..(r.y + r.h) as usize - 2)
            .flat_map(|y| data[(y * w + r.x as usize + 2) * 4..(y * w + (r.x + r.w) as usize - 2) * 4].to_vec())
            .collect()
    };
    let plain = button(&mut app);
    run(&mut app, RCmd::WavePreview(0));
    let waved = button(&mut app);
    assert_ne!(plain, waved, "the waveform shows");
    crate::playlist::run(&mut app, crate::playlist::Cmd::SetIcon(0, Some(0)));
    assert_ne!(button(&mut app), waved, "the icon shows");
    let _ = std::fs::remove_file(&wav);
}
