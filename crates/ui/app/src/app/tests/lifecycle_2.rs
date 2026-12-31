// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Settings > Project â–¸ Set as (spec: ui/settings-choices.md "Set as time division", flp/engine-events.md
/// "Project"): time division swaps the Numerator / Denominator combos for the Beats per bar (1..32) and Steps per
/// beat (1..16) boxes the mouse wheel changes; each mode keeps its own last bar while the program runs (4/4 at
/// first), switching writes it into the project (event 35 with it), and a bar is never converted. Saved and opened
/// again, the page shows the mode and the bar the file holds.
#[test]
fn project_settings_set_as_time_division() {
    use crate::playlist::Mark;
    use crate::views::settings::{
        Row, SAct, BEATS_PER_BAR, DENOMINATOR, NUMERATOR, PROJECT, SET_AS, SET_AS_DIVISION,
        SET_AS_SIGNATURE, STEPS_PER_BEAT,
    };
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    (app.state.session.file, app.state.session.path) = (None, None);
    app.mark_saved();
    app.open_settings_group(PROJECT, "Project & Info");
    frame(&mut app, &mut c, None);
    let combo = |app: &App, label: &str| {
        project_rows(app).into_iter().find_map(|r| match r {
            Row::Combo(v, _, l) if l == label => Some(v),
            _ => None,
        })
    };
    let value = |app: &App, label: &str| {
        project_rows(app).into_iter().find_map(|r| match r {
            Row::Value(v, l) if l == label => Some(v),
            _ => None,
        })
    };
    let shown = |app: &App| {
        (
            combo(app, SET_AS),
            combo(app, NUMERATOR),
            combo(app, DENOMINATOR),
            value(app, BEATS_PER_BAR),
            value(app, STEPS_PER_BEAT),
        )
    };
    let some = |v: &str| Some(v.to_string());
    assert_eq!(
        shown(&app),
        (some(SET_AS_SIGNATURE), some("4"), some("4"), None, None),
        "a file without event 35 is a time signature"
    );
    // The menu: FL's two choices, the current one marked.
    let r = app
        .hits
        .iter()
        .rev()
        .find(|h| matches!(&h.action, Action::Settings(SAct::Combo(l, ..)) if *l == SET_AS))
        .map(|h| h.rect)
        .expect("Set as works");
    click(&mut app, &mut c, r);
    let items: Vec<_> = app
        .state
        .playlist
        .popup
        .as_ref()
        .expect("a menu")
        .items
        .iter()
        .map(|it| (it.label.to_string(), it.mark))
        .collect();
    assert_eq!(
        items,
        vec![
            (SET_AS_DIVISION.to_string(), Mark::Radio(false)),
            (SET_AS_SIGNATURE.to_string(), Mark::Radio(true))
        ]
    );
    app.state.playlist.popup = None;
    frame(&mut app, &mut c, None);
    // 3/8 as a time signature, then time division: 4 and 4 at first.
    project_pick(&mut app, &mut c, NUMERATOR, "3", 16);
    project_pick(&mut app, &mut c, DENOMINATOR, "8", 4);
    project_pick(&mut app, &mut c, SET_AS, SET_AS_DIVISION, 2);
    assert_eq!(
        (
            app.state.session.project.bar,
            app.state.session.project.bar_as_signature
        ),
        (Some((4, 4)), Some(false))
    );
    assert_eq!(
        shown(&app),
        (some(SET_AS_DIVISION), None, None, some("4"), some("4"))
    );
    assert!(
        !app.hits
            .iter()
            .any(|h| matches!(&h.action, Action::Settings(SAct::Combo(l, ..)) if *l == NUMERATOR)),
        "no combos"
    );
    // The wheel: up adds one, down takes one, inside the box's range.
    let wheel = |app: &mut App, c: &mut Canvas, label: &'static str, dy: f32, times: usize| {
        let r = hit_rect(app, &Action::Settings(SAct::Number(label)));
        app.mouse_move(r.cx(), r.cy());
        for _ in 0..times {
            app.wheel(0.0, dy, false, false);
        }
        frame(app, c, None);
    };
    wheel(&mut app, &mut c, BEATS_PER_BAR, 1.0, 1);
    wheel(&mut app, &mut c, STEPS_PER_BEAT, -1.0, 1);
    assert_eq!(app.state.session.project.bar, Some((5, 3)));
    assert_eq!(
        app.state.message.as_deref(),
        Some("Time division: 5 beats of 3 steps")
    );
    assert_eq!(
        (value(&app, BEATS_PER_BAR), value(&app, STEPS_PER_BEAT)),
        (some("5"), some("3"))
    );
    // Five beats of three sixteenths: 360 ticks, what the editors' pattern lengths use.
    assert_eq!(app.state.session.project.bar_ticks(), 360);
    wheel(&mut app, &mut c, STEPS_PER_BEAT, -1.0, 5);
    wheel(&mut app, &mut c, BEATS_PER_BAR, 1.0, 40);
    assert_eq!(
        app.state.session.project.bar,
        Some((32, 1)),
        "1..32 and 1..16"
    );
    wheel(&mut app, &mut c, STEPS_PER_BEAT, 1.0, 20);
    assert_eq!(app.state.session.project.bar, Some((32, 16)));
    wheel(&mut app, &mut c, BEATS_PER_BAR, -1.0, 27);
    wheel(&mut app, &mut c, STEPS_PER_BEAT, -1.0, 13);
    assert_eq!(app.state.session.project.bar, Some((5, 3)));
    // Each mode comes back with its own bar; none is converted.
    project_pick(&mut app, &mut c, SET_AS, SET_AS_SIGNATURE, 2);
    assert_eq!(
        (
            app.state.session.project.bar,
            app.state.session.project.bar_as_signature
        ),
        (Some((3, 2)), Some(true))
    );
    assert_eq!(
        shown(&app),
        (some(SET_AS_SIGNATURE), some("3"), some("8"), None, None)
    );
    project_pick(&mut app, &mut c, SET_AS, SET_AS_DIVISION, 2);
    assert_eq!(app.state.session.project.bar, Some((5, 3)));
    assert!(app.unsaved());
    // Saved and opened again: time division, five beats of three steps.
    let path =
        std::env::temp_dir().join(format!("lemon-project-division-{}.flp", std::process::id()));
    app.save_to(path.clone());
    let mut opened = App::new(None);
    opened.open_for_test(path.clone());
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        (
            opened.state.session.project.bar,
            opened.state.session.project.bar_as_signature
        ),
        (Some((5, 3)), Some(false))
    );
    opened.open_settings(PROJECT);
    assert_eq!(
        shown(&opened),
        (some(SET_AS_DIVISION), None, None, some("5"), some("3"))
    );
    // A time-signature file whose steps per beat make no signature still shows (and plays) its bar.
    opened
        .state
        .session
        .project
        .project_mut_for_test()
        .bar_as_signature = Some(true);
    assert_eq!(
        (combo(&opened, NUMERATOR), combo(&opened, DENOMINATOR)),
        (some("5"), some("5.33"))
    );
    assert_eq!(opened.state.session.project.bar_ticks(), 360);
}

/// Settings > Project â–¸ Panning law, Fast declick for cut groups, Automatic crossfades (events 23, 40, 44; spec:
/// flp/engine-events.md "Project") show the project's values; fast declick is not played yet, so greyed.
#[test]
fn project_settings_show_the_unplayed_settings() {
    use crate::views::settings::Row;
    let mut app = App::new(None);
    app.state
        .session
        .project
        .project_mut_for_test()
        .auto_crossfades = None;
    let get = |app: &App| {
        let rows = project_rows(app);
        let pan = rows.iter().find_map(|r| match r {
            Row::Combo(v, _, "Panning law") => Some(v.clone()),
            _ => None,
        });
        let declick = rows.iter().find_map(|r| match r {
            Row::Check("Fast fade for choke groups", v) => Some(*v),
            _ => None,
        });
        let fades = rows.iter().find_map(|r| match r {
            Row::Check("Automatic crossfades", v) => Some(*v),
            _ => None,
        });
        (pan, declick, fades)
    };
    assert_eq!(
        get(&app),
        (Some("Circular".into()), Some(false), Some(false)),
        "a project without the events"
    );
    let p = app.state.session.project.project_mut_for_test();
    (p.panning_law, p.fast_declick, p.auto_crossfades) = (Some(2), Some(true), Some(true));
    assert_eq!(
        get(&app),
        (Some("Triangular".into()), Some(true), Some(true))
    );
    assert!(
        views::settings::PROJECT_COMBOS.contains(&"Panning law"),
        "the panning law works"
    );
}

/// Settings > Project â–¸ Playlist (spec: ui/settings-choices.md "Project", the storage table): "Enable automatic
/// crossfades in new projects" is a program setting, on by default, and a new project's Automatic crossfades (event
/// 44) takes it, both ways; opening a file keeps the file's 44 (or its lack of one) whatever the setting.
/// "Automatic crossfades" switches the project's 44, which counts as a change and is saved.
#[test]
fn project_settings_automatic_crossfades() {
    use crate::prefs::{self, AUTO_CROSSFADES_NEW};
    use crate::views::settings::{Row, SAct, CROSSFADES_CHECK, GENERAL, PROJECT};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    assert!(prefs::check(&AUTO_CROSSFADES_NEW), "on by default");
    assert_eq!(
        default_project(&crate::settings_file::store()).auto_crossfades,
        Some(true)
    );
    let mut app = App::new(None);
    app.open_settings_group(GENERAL, "Editors");
    frame(&mut app, &mut c, None);
    // The program setting: a click switches it, and File > New follows it both ways.
    let r = hit_rect(
        &app,
        &Action::Settings(SAct::Check(AUTO_CROSSFADES_NEW.label)),
    );
    click(&mut app, &mut c, r);
    assert!(!prefs::check(&AUTO_CROSSFADES_NEW));
    assert_eq!(
        app.state.message.as_deref(),
        Some("Enable automatic crossfades in new projects: off")
    );
    app.new_project();
    assert_eq!(app.state.session.project.auto_crossfades, Some(false));
    click(&mut app, &mut c, r);
    assert!(prefs::check(&AUTO_CROSSFADES_NEW));
    app.new_project();
    assert_eq!(app.state.session.project.auto_crossfades, Some(true));
    assert!(!app.unsaved());
    // The project's check shows and switches event 44.
    app.open_settings_group(PROJECT, "Arranger / Playlist (Session)");
    frame(&mut app, &mut c, None);
    let shown = |app: &App| {
        project_rows(app).into_iter().find_map(|r| match r {
            Row::Check(CROSSFADES_CHECK, v) => Some(v),
            _ => None,
        })
    };
    assert_eq!(shown(&app), Some(true));
    assert!(
        !app.hits
            .iter()
            .any(|h| h.action == Action::Placeholder(CROSSFADES_CHECK)),
        "it works"
    );
    let r = hit_rect(&app, &Action::Settings(SAct::Check(CROSSFADES_CHECK)));
    click(&mut app, &mut c, r);
    assert_eq!(
        (app.state.session.project.auto_crossfades, shown(&app)),
        (Some(false), Some(false))
    );
    assert_eq!(
        app.state.message.as_deref(),
        Some("Automatic crossfades: off")
    );
    assert!(app.unsaved());
    // Saved (44 = 0) and opened with the setting on: the file's value. Switched on there and saved over it, then
    // opened with the setting off: on.
    let path = std::env::temp_dir().join(format!(
        "lemon-project-crossfades-{}.hz",
        std::process::id()
    ));
    app.save_to_for_test(path.clone());
    let mut opened = App::new(None);
    opened.open_for_test(path.clone());
    assert_eq!(opened.state.session.project.auto_crossfades, Some(false));
    opened.settings_act(SAct::Check(CROSSFADES_CHECK));
    assert!(opened.unsaved());
    opened.save_to_for_test(path.clone());
    prefs::set_check(&AUTO_CROSSFADES_NEW, false);
    let mut again = App::new(None);
    again.open_for_test(path.clone());
    assert_eq!(again.state.session.project.auto_crossfades, Some(true));
    // A file without event 44 opens without one (shown off), whatever the setting.
    let mut p = test_project();
    p.auto_crossfades = None;
    let no_crossfades = path.with_extension("flp");
    let mut file = flp::project::create(&p).unwrap();
    App::label_test_flp(&mut file);
    std::fs::write(&no_crossfades, file.to_bytes().unwrap()).unwrap();
    for on in [false, true] {
        prefs::set_check(&AUTO_CROSSFADES_NEW, on);
        let mut app = App::new(None);
        app.open_for_test(no_crossfades.clone());
        assert_eq!(
            (app.state.session.project.auto_crossfades, shown(&app)),
            (None, Some(false)),
            "setting {on}"
        );
    }
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(path.with_extension("hz.bak"));
    let _ = std::fs::remove_file(&no_crossfades);
}

// spec: ui/settings-choices.md "Miscellaneous: naming, detached plugins and startup"
/// Settings > General â–¸ Miscellaneous: "Name channels after their sample or plugin" (on by default) and "Name effect slots after their plugin" (off)
/// switch with a click.
#[test]
fn misc_settings_auto_name_checks() {
    use crate::prefs::{self, AUTO_NAME_CHANNELS as CHANNELS, AUTO_NAME_EFFECT_SLOTS as SLOTS};
    use crate::views::settings::{SAct, GENERAL};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    assert_eq!(
        (prefs::check(&CHANNELS), prefs::check(&SLOTS)),
        (true, false),
        "the defaults"
    );
    let mut app = App::new(None);
    app.open_settings(GENERAL);
    let above = [
        "Display",
        "Language",
        "Input",
        "Undo history",
        "Hints and warnings",
        "System",
        "Updates",
    ];
    app.state.settings.folded.extend(above);
    frame(&mut app, &mut c, None);
    for (check, said) in [
        (&CHANNELS, "Name channels after their sample or plugin: off"),
        (&SLOTS, "Name effect slots after their plugin: on"),
    ] {
        assert!(
            !app.hits
                .iter()
                .any(|h| h.action == Action::Placeholder(check.label)),
            "{} works",
            check.label
        );
        let r = hit_rect(&app, &Action::Settings(SAct::Check(check.label)));
        click(&mut app, &mut c, r);
        assert_eq!(app.state.message.as_deref(), Some(said));
    }
    assert_eq!(
        (prefs::check(&CHANNELS), prefs::check(&SLOTS)),
        (false, true)
    );
}

/// Settings > Project â–¸ Advanced â–¸ Panning law (spec: ui/settings-choices.md "Project", audio/gain-laws.md
/// "Panning law: Triangular"): FL's two choices with the project's marked; a pick changes event 23 at once (the
/// engine gets the project again, the project counts as changed), saved and opened again, also patched in an
/// opened file.
#[test]
fn project_settings_panning_law() {
    use crate::playlist::Mark;
    use crate::views::settings::{SAct, PANNING_LAW, PROJECT};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    (app.state.session.file, app.state.session.path) = (None, None);
    app.mark_saved();
    app.open_settings_group(PROJECT, "Project & Info");
    frame(&mut app, &mut c, None);
    assert!(
        !app.hits
            .iter()
            .any(|h| h.action == Action::Placeholder(PANNING_LAW)),
        "not greyed"
    );
    let r = app
        .hits
        .iter()
        .rev()
        .find(|h| matches!(&h.action, Action::Settings(SAct::Combo(l, ..)) if *l == PANNING_LAW))
        .map(|h| h.rect)
        .expect("Panning law works");
    click(&mut app, &mut c, r);
    let items: Vec<_> = app
        .state
        .playlist
        .popup
        .as_ref()
        .expect("a menu")
        .items
        .iter()
        .map(|it| (it.label.to_string(), it.mark))
        .collect();
    assert_eq!(
        items,
        vec![
            ("Circular".to_string(), Mark::Radio(true)),
            ("Triangular".to_string(), Mark::Radio(false))
        ],
        "a project without event 23"
    );
    app.state.playlist.popup = None;
    frame(&mut app, &mut c, None);
    app.state.session.dirty = false;
    project_pick(&mut app, &mut c, PANNING_LAW, "Triangular", 2);
    assert_eq!(app.state.session.project.panning_law, Some(2));
    assert_eq!(
        app.state.message.as_deref(),
        Some("Panning law: Triangular")
    );
    assert!(
        app.state.session.dirty && app.unsaved(),
        "playback and the title follow"
    );
    let shown = |app: &App| {
        project_rows(app).into_iter().find_map(|r| match r {
            views::settings::Row::Combo(v, _, l) if l == PANNING_LAW => Some(v),
            _ => None,
        })
    };
    assert_eq!(shown(&app).as_deref(), Some("Triangular"));
    // Saved and opened again; back to Circular in the opened project (23 = 0, patched), saved over it.
    let path =
        std::env::temp_dir().join(format!("lemon-project-panning-{}.hz", std::process::id()));
    app.save_to_for_test(path.clone());
    let mut opened = App::new(None);
    opened.open_for_test(path.clone());
    assert_eq!(opened.state.session.project.panning_law, Some(2));
    crate::playlist::run(&mut opened, crate::playlist::Cmd::PanningLaw(0));
    assert!(opened.unsaved());
    opened.save_to_for_test(path.clone());
    let back = flp::project::load(&flp::FlpFile::parse(&hz::read_project(&path).unwrap()).unwrap())
        .unwrap();
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(path.with_extension("hz.bak"));
    assert_eq!(back.panning_law, Some(0));
}

/// The tempo box's drag, Settings > Project's time settings: undo steps named as the control plane's commands, one
/// per drag or run of wheel notches, none for a press that changes nothing.
#[test]
fn tempo_and_time_settings_are_undo_steps() {
    use crate::control::command::{TEMPO, TIME_SIGNATURE};
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut a, None);
    let r = hit_rect(&app, &Action::Tempo);
    let (t0, steps) = (app.state.tempo(), app.state.session.history.at());
    let x = app.state.tempo_digits.get()[0] - 4.0;
    app.mouse_move(x, r.cy());
    app.mouse_down();
    app.mouse_up();
    assert_eq!(
        app.state.session.history.at(),
        steps,
        "a click on the tempo"
    );
    app.mouse_down();
    app.mouse_move(x, r.cy() - 10.0);
    app.mouse_move(x, r.cy() - 20.0);
    app.mouse_up();
    assert_eq!(
        (app.state.tempo(), app.state.session.history.at()),
        (t0 + 20.0, steps + 1)
    );
    assert_eq!(
        crate::history_ui::undo(&mut app.state).as_deref(),
        Some(TEMPO)
    );
    assert_eq!(app.state.tempo(), t0);
    assert_eq!(
        crate::history_ui::redo(&mut app.state).as_deref(),
        Some(TEMPO)
    );
    assert_eq!(app.state.tempo(), t0 + 20.0);

    let bar = app.state.session.project.bar();
    app.set_bar(3, 4);
    assert_eq!(
        crate::history_ui::undo(&mut app.state).as_deref(),
        Some(TIME_SIGNATURE)
    );
    assert_eq!(app.state.session.project.bar(), bar);
    crate::history_ui::redo(&mut app.state);
    assert_eq!(app.state.session.project.bar(), (3, 4));
    let at = app.state.session.history.at();
    app.set_bar(3, 4);
    assert_eq!(app.state.session.history.at(), at, "the bar it is already");
    for _ in 0..3 {
        app.settings_number(views::settings::BEATS_PER_BAR, 1);
    }
    assert_eq!(
        (
            app.state.session.project.bar(),
            app.state.session.history.at()
        ),
        ((6, 4), at + 1),
        "wheel notches in a row: one step"
    );
    crate::history_ui::undo(&mut app.state);
    assert_eq!(app.state.session.project.bar(), (3, 4));
    let signature = app.state.session.project.bar_is_signature();
    app.set_time_mode(!signature);
    assert_eq!(
        crate::history_ui::undo(&mut app.state).as_deref(),
        Some(TIME_SIGNATURE)
    );
    assert_eq!(
        (
            app.state.session.project.bar_is_signature(),
            app.state.session.project.bar()
        ),
        (signature, (3, 4))
    );
    // The Project page's switches.
    let before = app.state.session.project.clone();
    app.set_panning_law(2);
    app.toggle_play_truncated();
    app.toggle_auto_crossfades();
    let p = &app.state.session.project;
    assert!(
        p.panning_law == Some(2)
            && p.play_truncated != before.play_truncated
            && p.auto_crossfades != before.auto_crossfades
    );
    for name in [
        "Automatic crossfades",
        "Play truncated notes in clips",
        "Panning law",
    ] {
        assert_eq!(
            crate::history_ui::undo(&mut app.state).as_deref(),
            Some(name)
        );
    }
    assert!(app.state.session.project == before);
}

/// While playing, only what playback moves is repainted (clock, playheads, the rack's playing step, sounding
/// lights, meters); each such frame must equal a full repaint of the same state.
#[test]
fn playback_repaint_matches_full() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut b = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.project.project_mut_for_test().patterns[0].notes =
        (0..16).step_by(2).map(|k| Note::step(0, k * 24)).collect();
    app.state.session.project.project_mut_for_test().patterns[0]
        .notes
        .extend((0..16).step_by(4).map(|k| Note::step(1, k * 24)));
    crate::playlist::place(&mut app.state, 0, 0);
    crate::playlist::place(&mut app.state, 1, 384);
    let play = |tick: f64, song: bool, sounding: Vec<(u16, u16)>| Shown {
        playing: true,
        paused: false,
        tick,
        song,
        sounding,
        tempo: None,
    };
    // Floating windows side by side, so every playback region is on screen.
    for (w, r) in [
        (Win::Playlist, Rect::new(220.0, 90.0, 1000.0, 480.0)),
        (Win::PianoRoll, Rect::new(220.0, 90.0, 1000.0, 480.0)),
        (Win::Mixer, Rect::new(230.0, 590.0, 1500.0, 480.0)),
    ] {
        let ws = &mut app.state.wins[w.slot().unwrap()];
        ws.maxed = false;
        ws.rect = r;
    }
    for (z, song) in [
        (vec![Win::Playlist, Win::Mixer, Win::ChannelRack], true),
        (vec![Win::Mixer, Win::PianoRoll, Win::ChannelRack], false),
    ] {
        app.state.z = z;
        (app.state.wins[3].rect.x, app.state.wins[3].rect.y) = (1240.0, 100.0);
        frame(&mut app, &mut a, None);
        let grid = if song { app.pl_grid } else { app.piano_grid }.expect("grid shown");
        // Starting playback repaints everything; then each tick only damages.
        app.show_playback(play(0.0, song, Vec::new()));
        let d = app.take_damage();
        assert_eq!(d, Some(None), "starting repaints the whole frame");
        frame_damage(&mut app, &mut a, d);
        for (i, tick) in [5.0, 23.0, 25.0, 50.0, 120.0, 383.0, 390.0, 700.0, 10.0]
            .into_iter()
            .enumerate()
        {
            let sounding = if i % 3 == 0 {
                vec![(0, 60)]
            } else if i % 3 == 1 {
                vec![(0, 60), (1, 60)]
            } else {
                Vec::new()
            };
            app.show_playback(play(tick, song, sounding));
            // Meters move too.
            app.state.mixer.meters.resize(18, Default::default());
            app.state.mixer.meters[1].db = [-6.0 - i as f32, -12.0];
            app.state.mixer.meters[2].db = [-3.0 * i as f32, -1.0];
            app.damage_live(Live::Meter);
            let d = app.take_damage();
            let Some(Some(rects)) = &d else {
                panic!("a tick repaints regions, not the frame")
            };
            assert!(
                rects.iter().any(|r| !r.intersect(&grid).is_empty()),
                "the playhead is repainted"
            );
            frame_damage(&mut app, &mut a, d);
            frame(&mut app, &mut b, None);
            assert_same(&a, &b, &format!("song {song}, tick {tick}"));
        }
        app.show_playback(Shown::default());
        let d = app.take_damage();
        frame_damage(&mut app, &mut a, d);
    }
}

#[test]
fn save_toast_is_included_in_partial_damage() {
    let mut app = App::new(None);
    app.state.screen = (1600.0, 900.0);
    let _ = app.take_damage();
    app.project_save_status = ProjectSaveStatus::Preparing;
    app.damage_rect(Rect::new(12.0, 12.0, 8.0, 8.0));
    let damage = app.take_damage().flatten().expect("partial damage");
    assert!(
        damage
            .iter()
            .any(|r| r.x <= 1300.0 && r.right() >= 1599.0 && r.y <= 899.0 && r.bottom() >= 899.0),
        "save toast is repainted with partial damage: {damage:?}"
    );
}

/// A project in the layout used before version 24.2 opens, converted to the current layout, and is saved in it.
#[test]
fn older_projects_open_converted() {
    let mut file = flp::project::create(&test_project()).expect("create");
    App::label_test_flp(&mut file);
    // Channel blocks without their end event: the older layout.
    for c in &mut file.chunks {
        if let flp::ChunkBody::Events(v) = &mut c.body {
            v.retain(|e| e.id != 51);
        }
    }
    let path = std::env::temp_dir().join(format!("lemon-legacy-{}.flp", std::process::id()));
    std::fs::write(&path, file.to_bytes().expect("bytes")).expect("write");
    let mut app = App::new(None);
    app.open_for_test(path.clone());
    let _ = std::fs::remove_file(&path);
    assert!(app.state.dialogs.is_empty() && !app.modal_open());
    assert_eq!(
        app.state.session.project.channels.len(),
        test_project().channels.len()
    );
    // The file kept for saving is the converted one: every channel block has its end event again.
    let open = app.state.session.file.as_ref().expect("the project's file");
    let events: Vec<flp::Event> = open.events().cloned().collect();
    assert_eq!(
        events.iter().filter(|e| e.id == 51).count(),
        test_project().channels.len()
    );
    assert!(!flp::project::is_legacy(&events));
}

/// While the tapper is open, typing-keyboard notes and Touch controller presses tap like MIDI keys, a chord once
/// (spec: ui/tempo-tapper.md Â§8); auto-repeat, the other keys and a glissando do not, and a closed tapper ignores them.
#[test]
fn tempo_tapper_typing_and_touch_keys_tap() {
    use crate::touch::TouchAct;
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.selected_channel = 1;
    app.state.toggles.push("typing");
    let key = |app: &mut App, t: f64, code: KeyCode| {
        app.state.tapper.test_time = Some(t);
        app.typing_key(code, true, false, false)
    };
    assert!(key(&mut app, 1.0, KeyCode::KeyZ));
    app.typing_key(KeyCode::KeyZ, false, false, false);
    assert!(
        app.state.tapper.test_clicks.is_empty(),
        "the tapper is closed"
    );

    app.act(Action::ToggleWin(Win::Tapper));
    assert!(key(&mut app, 10.0, KeyCode::KeyZ));
    assert!(
        key(&mut app, 10.03, KeyCode::KeyX),
        "a chord's second key plays"
    );
    assert!(key(&mut app, 10.2, KeyCode::KeyZ), "auto-repeat");
    assert_eq!(app.typing_held.len(), 2);
    app.typing_key(KeyCode::KeyZ, false, false, false);
    app.typing_key(KeyCode::KeyX, false, false, false);
    assert!(!key(&mut app, 10.3, KeyCode::F1), "not a note key");
    assert!(key(&mut app, 10.5, KeyCode::KeyC));
    app.typing_key(KeyCode::KeyC, false, false, false);
    assert_eq!(
        (app.state.tapper.count.taps(), app.state.tempo()),
        (2, 120.0)
    );

    app.state.tapper.test_time = Some(11.0);
    app.act(Action::Touch(TouchAct::Note(56)));
    assert_eq!(app.state.touch.held, Some((56, 1)), "the pad plays");
    app.state.tapper.test_time = Some(11.2);
    app.touch_hold(Some(57));
    app.touch_hold(None);
    let (t, f) = (true, false);
    assert_eq!(
        (app.state.tapper.test_clicks.as_slice(), app.state.tempo()),
        ([t, f, f].as_slice(), 120.0)
    );
}

/// The tapper's flash fades on the ticks (spec: ui/tempo-tapper.md Â§4, Â§8): each repaints just the pad, which shows
/// the same as a full paint, in both designs; once out, ticking stops.
#[test]
fn tempo_tapper_flash_repaints_the_pad() {
    use std::time::{Duration, Instant};
    {
        let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        let mut b = Canvas::new(1920, 1080, 1.0).unwrap();
        let mut app = App::new(None);
        app.act(Action::ToggleWin(Win::Tapper));
        app.state.tapper.test_time = Some(1.0);
        app.act(Action::Tapper(crate::tapper::TapAct::Pad));
        app.state.tapper.test_time = Some(1.5);
        app.act(Action::Tapper(crate::tapper::TapAct::Pad));
        frame(&mut app, &mut a, None);
        let _ = app.take_damage();
        let pad = views::tapper::pad_rect(&app.state);
        for (ms, what) in [(100, "fading"), (300, "gone")] {
            app.state.tapper.flash_at = Some(Instant::now() - Duration::from_millis(ms));
            app.tick();
            let d = app.take_damage();
            let Some(Some(rects)) = &d else {
                panic!("{what}: repaints regions, not the frame")
            };
            assert!(
                rects.iter().any(|r| r.intersect(&pad) == pad),
                "{what}: the pad is repainted ({rects:?})"
            );
            frame_damage(&mut app, &mut a, d);
            frame(&mut app, &mut b, None);
            assert_same(&a, &b, &format!("flash {what}"));
        }
        assert!(!app.animating() && app.state.tapper.flash == 0.0);
    }
}

/// An empty project with a Lemon Trio played from the typing keyboard while the UI ticks, then in a playing
/// pattern: the streams keep up (no run of dropouts) and the voices end.
#[test]
#[ignore]
fn playing_lemon_3x_osc_keeps_the_audio_going() {
    use std::time::{Duration, Instant};
    use crate::keys::KeyCode;
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    let row = add_plugin_channel(
        app.state.session.project.project_mut_for_test(),
        crate::osc3::LEMON_TRIO,
    );
    let index = app
        .state
        .session
        .plugins
        .index_of(crate::osc3::LEMON_TRIO)
        .unwrap();
    app.state.session.plugins.create(row, index).unwrap();
    app.state.session.hosted_rows.push(row);
    app.state
        .session
        .transport
        .set_instruments(app.state.session.plugins.instruments());
    app.state.selected_channel = row;
    app.state.toggles.push("typing");
    let run = |app: &mut App, ms: u64| {
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_millis(ms) {
            app.tick();
            std::thread::sleep(Duration::from_millis(4));
        }
    };
    run(&mut app, 300);
    // Past the live stream's first 4095 ticks (about 18 s at 140 BPM): it used to go silent there.
    let u0 = app.state.session.transport.underruns();
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(25) {
        app.typing_key(KeyCode::KeyZ, true, false, false);
        run(&mut app, 200);
        app.typing_key(KeyCode::KeyZ, false, false, false);
        run(&mut app, 300);
    }
    let du = app.state.session.transport.underruns() - u0;
    eprintln!("long live: {du} dropouts");
    assert!(du < 5, "long live run: {du} dropouts");
    let keys = [
        KeyCode::KeyZ,
        KeyCode::KeyX,
        KeyCode::KeyC,
        KeyCode::KeyV,
        KeyCode::KeyB,
        KeyCode::KeyN,
        KeyCode::KeyM,
        KeyCode::KeyQ,
        KeyCode::KeyW,
        KeyCode::KeyE,
    ];
    let phase = |app: &mut App, name: &str| {
        let u0 = app.state.session.transport.underruns();
        for round in 0..30 {
            for (i, &k) in keys.iter().enumerate() {
                if (round + i) % 3 != 0 {
                    app.typing_key(k, true, false, false);
                }
            }
            run(app, 30);
            for &k in &keys {
                app.typing_key(k, false, false, false);
            }
            run(app, 15);
        }
        run(app, 1500);
        let du = app.state.session.transport.underruns() - u0;
        let voices =
            app.state.session.transport.engine_voices() + app.state.session.plugins.voices();
        eprintln!("{name}: {du} dropouts, {voices} voices after");
        (du, voices)
    };
    let (du, v) = phase(&mut app, "live");
    assert!(du < 5 && v == 0, "live notes: {du} dropouts, {v} voices");
    // A pattern of the synth playing, with live notes on top, then Stop.
    app.state.session.project.project_mut_for_test().patterns[0].notes = (0..16)
        .map(|i| model::Note {
            length: 24,
            key: 48 + (i % 5) as u16 * 3,
            ..model::Note::step(app.state.session.project.channels[row].index, i * 24)
        })
        .collect();
    app.act(Action::Play);
    run(&mut app, 300);
    let (du, _) = phase(&mut app, "playing");
    app.act(Action::Stop);
    run(&mut app, 500);
    let v = app.state.session.transport.engine_voices() + app.state.session.plugins.voices();
    assert!(
        du < 5 && v == 0,
        "while playing: {du} dropouts; {v} voices after Stop"
    );
}

/// Haze Sampler's Keep on disk (spec: plugins/lemon-sampler.md "Keep on disk (Haze)"): an export, high
/// quality off (the instances stay in realtime mode), of an audio clip playing from disk and a copy trimmed to start
/// half way into the file is the export with the sample in memory, to the bit, and no decoded copy of the file is
/// held while it plays from disk (the host's engine keeps only its length).
#[test]
fn an_export_playing_from_disk_is_the_one_from_memory() {
    use serde_json::json;
    use std::time::Duration;
    // 20 seconds of two tones and their overtones at 44100 Hz (the sampler resamples it to 48 kHz).
    let wav = std::env::temp_dir().join(format!("app-keep-on-disk-{}.wav", std::process::id()));
    let src: Vec<f32> = (0..20 * 44100)
        .flat_map(|f| {
            let t = f as f32 / 44100.0;
            let tone = |hz: f32| (std::f32::consts::TAU * hz * t).sin();
            [
                0.3 * tone(220.0) + 0.1 * tone(661.0),
                0.3 * tone(331.0) + 0.1 * tone(997.0),
            ]
        })
        .collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 44100, &src).unwrap();
    let export = |keep: bool| -> Vec<u8> {
        let mut a = App::new(None);
        a.state.session.plugins = crate::plugins::Plugins::default();
        a.state.session.plugins.available = crate::plugins::builtin();
        a.state.session.plugins.set_rate(48000);
        crate::playlist::add_audio_clip(&mut a.state, &wav.to_string_lossy(), 0, 0)
            .expect("audio clip added");
        let row = a.state.session.project.channels.len() - 1;
        a.plugin_tick();
        assert!(
            a.state.session.hosted_rows.contains(&row),
            "Haze Sampler hosts the audio clip channel"
        );
        let st = crate::plugins::with_params(
            &a.state.session.plugins.state(row).unwrap(),
            &[("keep_disk", json!({ "bool": keep }))],
        )
        .unwrap();
        assert!(a.state.session.plugins.set_state(row, &st));
        if keep {
            assert!(
                haze_sampler::stream::open_files() > 0,
                "the sample plays from disk"
            );
        }
        a.state
            .session
            .transport
            .set_instruments(a.state.session.plugins.instruments());
        let first = *crate::edit::playlist::arr_mut(&mut a.state.session)
            .clips
            .last()
            .unwrap();
        let second = model::Clip {
            position: first.position + first.length,
            length: first.length / 2,
            window: Some((10_000.0, 20_000.0)),
            ..first
        };
        crate::edit::playlist::arr_mut(&mut a.state.session)
            .clips
            .push(second);
        let p = crate::rack::play_project(&a.state);
        let out = std::env::temp_dir().join(format!(
            "app-keep-on-disk-{}-{keep}.wav",
            std::process::id()
        ));
        // As `start_export` does with high quality off.
        a.state.session.plugins.set_offline(false);
        haze_sampler::stream::export_started();
        a.state
            .session
            .transport
            .export(&p, PlayMode::Song, 48000, crate::export::Job::wav(&out));
        let t0 = std::time::Instant::now();
        loop {
            match a.state.session.transport.export_status() {
                crate::transport::Export::Done(r) => break assert!(r.is_ok(), "{r:?}"),
                _ if t0.elapsed() > Duration::from_secs(120) => panic!("export did not finish"),
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        haze_sampler::stream::export_finished();
        // Playing from disk, nothing holds the decoded file: the engine that rendered the export (and its sample
        // library, which plays on) kept only the length. From memory, the instance holds it.
        assert_eq!(
            engine::sample::held(&wav),
            !keep,
            "the decoded file is held: keep on disk {keep}"
        );
        let bytes = std::fs::read(&out).expect("file written");
        let _ = std::fs::remove_file(&out);
        bytes
    };
    let (ram, disk) = (export(false), export(true));
    let _ = std::fs::remove_file(&wav);
    assert_eq!(ram.len(), disk.len());
    let frames = |b: &[u8]| {
        b[44..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|v| f32::from_le_bytes([v[0], v[1], v[2], v[3]]))
            .collect::<Vec<f32>>()
    };
    let (a, b) = (frames(&ram), frames(&disk));
    // Sound all the way through both clips (30 seconds).
    assert!(
        a.len() >= 2 * 29 * 48000
            && a[..2 * 29 * 48000]
                .chunks(2 * 4800)
                .all(|c| c.iter().any(|v| v.abs() > 0.05))
    );
    let first = a
        .iter()
        .zip(&b)
        .position(|(x, y)| x.to_bits() != y.to_bits());
    assert_eq!(first, None, "{:?}", first.map(|i| (i / 2, a[i], b[i])));
}

#[test]
fn large_project_reads_run_off_thread_and_report_the_file() {
    let path = std::env::temp_dir().join(format!("os_large_open_{}.flp", std::process::id()));
    std::fs::write(&path, vec![0; 2 * 1024 * 1024]).unwrap();
    let mut app = App::new(None);
    app.open(path.clone());
    assert!(
        app.loading(),
        "large project opening is represented as loading"
    );
    let (progress, status) = app.project_loading().expect("opening status");
    assert!((0.0..=1.0).contains(&progress));
    assert!(status.contains("os_large_open_"), "{status}");
    assert!(!status.contains('\n'), "the progress is a single line");
    let started = std::time::Instant::now();
    while app.loading() && started.elapsed() < std::time::Duration::from_secs(10) {
        app.plugin_tick();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(!app.loading(), "the failed parse completes");
    assert!(
        app.state
            .message
            .as_deref()
            .is_some_and(|m| m.contains("Could not open")),
        "{:?}",
        app.state.message
    );
    let _ = std::fs::remove_file(path);

    let obsolete =
        std::env::temp_dir().join(format!("os_obsolete_open_{}.flp", std::process::id()));
    std::fs::write(&obsolete, vec![0; 2 * 1024 * 1024]).unwrap();
    app.open(obsolete.clone());
    let replacement =
        std::env::temp_dir().join(format!("os_missing_open_{}.flp", std::process::id()));
    app.open(replacement.clone());
    assert!(
        !app.loading(),
        "the newer request replaces the background parse"
    );
    let message = app.state.message.clone();
    std::thread::sleep(std::time::Duration::from_millis(10));
    app.plugin_tick();
    assert_eq!(
        app.state.message, message,
        "an obsolete parse cannot replace a newer result"
    );
    let _ = std::fs::remove_file(obsolete);
}

#[test]
fn corrupt_hz_checks_its_backup_on_the_open_worker() {
    use crate::dialog::{Answer, Body, Reply, Then};

    let dir = std::env::temp_dir().join(format!("haze-backup-open-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.hz");
    let backup = path.with_extension("hz.bak");
    let mut source = App::new(None);
    source.state.set_tempo(147.0);
    source.save_to_for_test(path.clone());
    let saved = std::fs::read(&path).expect("saved project");
    std::fs::write(&backup, &saved).unwrap();
    std::fs::write(&path, b"damaged project").unwrap();

    let mut app = App::new(None);
    app.open(path.clone());
    assert!(
        app.opening.is_some(),
        "backup validation runs on the opening worker"
    );
    app.wait_for_project_open();
    let then = match &app.state.dialogs.last().expect("backup offer").body {
        Body::Msg(message) => message.then.clone(),
        _ => panic!("expected a backup offer"),
    };
    assert_eq!(then, Then::OpenProjectBackup(backup.clone()));
    app.state.dialogs.pop();
    app.dialog_done(then, Reply::Button(Answer::Yes));
    app.wait_for_project_open();
    assert_eq!(app.state.tempo(), 147.0);
    assert!(
        app.state.session.path.is_none(),
        "the backup opens as untitled"
    );
    assert!(app.unsaved(), "the recovered project needs Save As");
    assert_eq!(std::fs::read(&path).unwrap(), b"damaged project");
    assert_eq!(std::fs::read(&backup).unwrap(), saved);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn associated_flp_opens_its_hz_on_the_open_worker() {
    let dir = std::env::temp_dir().join(format!("haze-associated-open-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let flp = dir.join("song.flp");
    let hz = dir.join("song.hz");
    let mut source = App::new(None);
    source.save_to(flp.clone());
    let original = std::fs::read(&flp).expect("saved FLP");
    source.state.set_tempo(151.0);
    source.save_to_for_test(hz.clone());
    assert!(hz.is_file(), "saved HZ");
    crate::recent::associate_flp_hz(&flp, &hz);

    let mut app = App::new(None);
    app.open(flp.clone());
    assert!(
        app.opening.is_some(),
        "associated HZ is read on the opening worker"
    );
    app.wait_for_project_open();
    assert_eq!(app.state.session.path.as_ref(), Some(&hz));
    assert_eq!(app.state.tempo(), 151.0);
    assert_eq!(std::fs::read(&flp).unwrap(), original);
    let _ = std::fs::remove_dir_all(dir);
}
