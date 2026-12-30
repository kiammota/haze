// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The toolbar's analyzer columns and peak bars are solid at 150 %: no device column of the panel shows
/// through between two 1 px columns (spec: ui/ui-scaling.md Â§4).
#[test]
fn monitor_columns_tile_at_fractional_scales() {
    use crate::monitor::{k, Mode, COLS};
    for scale in [1.0, 1.25, 1.5, 1.75] {
        let mut c = Canvas::new((1920.0 * scale) as u32, (1080.0 * scale) as u32, scale)
            .expect("create test canvas");
        let mut app = App::new(None);
        app.state.monitor.mode = Mode::Spectrum;
        app.state.monitor.bars_db = [app.state.monitor.cfg.v[k::DB_TOP]; COLS];
        app.state.monitor.meter_db = [0.0; 2];
        app.invalidate();
        frame(&mut app, &mut c, None);
        if let Some(out) = std::env::var_os("OS_MONITOR_SHOT") {
            c.pixmap
                .save_png(std::path::Path::new(&out).join(format!("tiles-{scale}.png")))
                .unwrap();
        }
        let w = c.pixmap.width() as usize;
        let px = c.pixmap.pixels();
        let row = |y: f32, x0: f32, x1: f32| -> Vec<u8> {
            // These measurements are in the Monitor panel's home coordinates. The Classic preset can place
            // that panel elsewhere, so follow the same transform used by painting and hit testing.
            let r = crate::views::band_rect(&app.state, Rect::new(x0, y, x1 - x0, 1.0));
            let (dy, d0, d1) = (
                (r.y * scale) as usize,
                (r.x * scale).round() as usize,
                (r.right() * scale).round() as usize,
            );
            px[dy * w + d0..dy * w + d1]
                .iter()
                .map(|p| p.green())
                .collect()
        };
        // Analyzer: 84 full-height columns from x 881; peak bars: 75 px from x 969 at y 5 and 16 (body rows).
        let filled = |green: u8, foreground: u8| {
            let background = app.theme.colors.sunken_dark.g;
            green.abs_diff(foreground) < green.abs_diff(background)
        };
        for (what, y, x0, x1, foreground) in [
            ("analyzer", 30.0, 881.0, 965.0, app.theme.colors.glyph.g),
            ("peak L", 9.0, 969.0, 1043.0, app.theme.colors.glyph_dim.g),
            ("peak R", 20.0, 969.0, 1043.0, app.theme.colors.glyph_dim.g),
        ] {
            let got = row(y, x0, x1);
            assert!(
                got.iter().all(|&g| filled(g, foreground)),
                "{what} at {scale}: gaps in {got:?}"
            );
        }
        // Check the interior rows of both peak bars as well.
        let tip_x = (crate::views::band_rect(&app.state, Rect::new(1000.0, 5.0, 1.0, 1.0)).x
            * scale) as usize;
        for (name, y0, y1) in [("L", 6.0, 14.0), ("R", 17.0, 25.0)] {
            let y = crate::views::band_rect(&app.state, Rect::new(1000.0, y0, 1.0, y1 - y0));
            let col: Vec<u8> = ((y.y * scale).round() as usize
                ..(y.bottom() * scale).round() as usize)
                .map(|y| px[y * w + tip_x].green())
                .collect();
            assert!(
                col.iter().all(|&g| filled(g, app.theme.colors.glyph_dim.g)),
                "peak {name} rows at {scale}: {col:?}"
            );
        }
    }
}

/// Settings > Project (spec: ui/settings-choices.md "Project", audio/song-structure.md): the Numerator and
/// Denominator combos list their choices with the project's signature marked, and a pick changes the project's bar
/// at once (events 17, 18 = beats per bar, 16 / denominator steps per beat; the pattern lengths the editors use
/// follow; the project counts as changed); "Play truncated notes in clips" shows and switches the project's
/// setting, on in a new project. Both survive a save and reopen, of a new project and of an opened one.
#[test]
fn project_settings_time_signature_and_truncated_notes() {
    use crate::playlist::Mark;
    use crate::views::settings::{SAct, DENOMINATOR, NUMERATOR, PROJECT, TRUNCATED_CHECK};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    (app.state.session.file, app.state.session.path) = (None, None);
    // A note ending at tick 300 of the current pattern: one 4/4 bar.
    app.state.session.project.project_mut_for_test().patterns[0].notes = vec![Note {
        length: 276,
        ..Note::step(0, 24)
    }];
    assert_eq!(
        crate::edit::notes::pattern_length(&app.state.session, app.state.pattern()),
        384
    );
    app.mark_saved();
    app.open_settings_group(PROJECT, "Project & Info");
    frame(&mut app, &mut c, None);
    let shown = |app: &App, label: &str| {
        views::settings::page(PROJECT, &app.state)
            .into_iter()
            .flat_map(|g| g.rows)
            .find_map(|r| match r {
                views::settings::Row::Combo(v, _, l) if l == label => Some(v),
                _ => None,
            })
    };
    assert_eq!(
        (
            shown(&app, NUMERATOR).as_deref(),
            shown(&app, DENOMINATOR).as_deref()
        ),
        (Some("4"), Some("4")),
        "4/4 when the file has none"
    );
    let pick = |app: &mut App, c: &mut Canvas, label: &str, choice: &str, count: usize| {
        let r = app
            .hits
            .iter()
            .rev()
            .find(|h| matches!(&h.action, Action::Settings(SAct::Combo(l, ..)) if *l == label))
            .map(|h| h.rect)
            .unwrap_or_else(|| panic!("{label} works"));
        click(app, c, r);
        let p = app
            .state
            .playlist
            .popup
            .as_ref()
            .unwrap_or_else(|| panic!("{label} opens a menu"));
        assert_eq!(p.items.len(), count, "{label}");
        let now = shown(app, label).unwrap();
        assert!(
            p.items
                .iter()
                .all(|it| it.mark == Mark::Radio(it.label == now)),
            "{label}: the current value is marked"
        );
        let i = p
            .items
            .iter()
            .position(|it| it.label == choice)
            .unwrap_or_else(|| panic!("{choice} offered"));
        let r = hit_rect(app, &Action::PlPopup(i));
        click(app, c, r);
    };
    pick(&mut app, &mut c, NUMERATOR, "3", 16);
    assert_eq!(
        app.state.session.project.bar,
        Some((3, 4)),
        "three beats of four sixteenths"
    );
    assert_eq!(app.state.message.as_deref(), Some("Time signature: 3/4"));
    assert!(app.unsaved(), "a change to the project");
    // Patterns are whole bars of the signature: 288 ticks in 3/4.
    assert_eq!(
        crate::edit::notes::pattern_length(&app.state.session, app.state.pattern()),
        576
    );
    assert_eq!(
        crate::edit::playlist::source_len(
            &app.state.session,
            model::ClipSource::Pattern(app.state.pattern())
        ),
        576
    );
    pick(&mut app, &mut c, DENOMINATOR, "8", 4);
    assert_eq!(
        app.state.session.project.bar,
        Some((3, 2)),
        "an eighth is two sixteenths"
    );
    assert_eq!(
        (
            shown(&app, NUMERATOR).as_deref(),
            shown(&app, DENOMINATOR).as_deref()
        ),
        (Some("3"), Some("8"))
    );
    assert_eq!(
        crate::edit::notes::pattern_length(&app.state.session, app.state.pattern()),
        432
    );
    // Play truncated notes: on in a new project, as in FL's default template (spec: flp/engine-events.md "Event
    // 30"), on File > New too; a click switches it.
    assert!(default_project(&crate::settings_file::store()).play_truncated);
    app.state.settings.scroll = crate::views::settings::scroll_to_group(&app.state, "Advanced");
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Settings(SAct::Group("Advanced")));
    click(&mut app, &mut c, r);
    assert!(
        !app.hits
            .iter()
            .any(|h| h.action == Action::Placeholder(TRUNCATED_CHECK)),
        "it works"
    );
    let r = hit_rect(&app, &Action::Settings(SAct::Check(TRUNCATED_CHECK)));
    let on = |app: &App| {
        views::settings::page(PROJECT, &app.state)
            .into_iter()
            .flat_map(|g| g.rows)
            .find_map(|r| match r {
                views::settings::Row::Check(k, v) if k == TRUNCATED_CHECK => Some(v),
                _ => None,
            })
    };
    assert_eq!(
        (app.state.session.project.play_truncated, on(&app)),
        (true, Some(true))
    );
    for want in [false, true] {
        click(&mut app, &mut c, r);
        assert_eq!(
            (app.state.session.project.play_truncated, on(&app)),
            (want, Some(want))
        );
    }
    // Saved and opened again.
    let path =
        std::env::temp_dir().join(format!("lemon-project-settings-{}.hz", std::process::id()));
    app.save_to(path.clone());
    assert!(
        app.state
            .message
            .as_deref()
            .is_some_and(|m| m.starts_with("Saved")),
        "{:?}",
        app.state.message
    );
    assert!(!app.unsaved());
    let mut opened = App::new(None);
    opened.open_for_test(path.clone());
    assert_eq!(
        (
            opened.state.session.project.bar,
            opened.state.session.project.play_truncated
        ),
        (Some((3, 2)), true)
    );
    // Changed in the opened project and saved over it (the file's events patched), then opened again.
    crate::playlist::run(&mut opened, crate::playlist::Cmd::Bar(7, 1));
    opened.settings_act(SAct::Check(TRUNCATED_CHECK));
    assert!(opened.unsaved());
    opened.save_to(path.clone());
    let mut again = App::new(None);
    again.open_for_test(path.clone());
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        (
            again.state.session.project.bar,
            again.state.session.project.play_truncated
        ),
        (Some((7, 1)), false)
    );
    assert_eq!(again.state.session.project.signature(), Some((7, 16)));
}

/// Settings > Project â–¸ Timebase (PPQ) (spec: ui/settings-choices.md "Project"): FL's eleven choices, the
/// project's marked; a pick rescales every tick count of the project at once (notes, pattern controls, clips,
/// markers; automation data stays) and asks nothing. The editors follow (marker, song position, selections,
/// clipboards, undo steps), so an undo after it restores the new timebase's ticks. Saved, the file's header holds
/// the new PPQ; choosing the old one again gives back the same project.
#[test]
fn project_settings_timebase_rescales() {
    use crate::playlist::Mark;
    use crate::views::settings::{SAct, PROJECT, TIMEBASE, TIMEBASES};
    use model::{Arrangement, Clip, ClipSource, TimeMarker};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    (app.state.session.file, app.state.session.path) = (None, None);
    let note = Note {
        length: 276,
        ..Note::step(0, 24)
    };
    app.state.session.project.project_mut_for_test().patterns[0].notes = vec![note];
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements = vec![Arrangement {
        clips: vec![Clip::new(192, 384, 0, ClipSource::Pattern(1))],
        markers: vec![TimeMarker::new(96, "Verse")],
        ..Default::default()
    }];
    // Editor state in ticks: the piano roll's marker, clipboard and an undo step; the song position and selection.
    app.state.session.pat_pos = 48;
    app.state.piano.clipboard = vec![note];
    crate::edit::notes::snapshot(&mut app.state.session);
    app.state.session.project.project_mut_for_test().patterns[0].notes[0].position = 72;
    app.state.session.song_pos = 96;
    app.state.playlist.range = Some((96, 192));
    app.mark_saved();
    let before = app.state.session.project.clone();
    app.open_settings_group(PROJECT, "Project & Info");
    frame(&mut app, &mut c, None);
    let r = app
        .hits
        .iter()
        .rev()
        .find(|h| matches!(&h.action, Action::Settings(SAct::Combo(l, ..)) if *l == TIMEBASE))
        .map(|h| h.rect)
        .expect("Timebase works");
    click(&mut app, &mut c, r);
    let items = &app.state.playlist.popup.as_ref().expect("a menu").items;
    assert_eq!(
        items
            .iter()
            .map(|it| it.label.to_string())
            .collect::<Vec<_>>(),
        TIMEBASES.iter().map(u16::to_string).collect::<Vec<_>>()
    );
    assert!(
        items
            .iter()
            .all(|it| it.mark == Mark::Radio(it.label == "96"))
    );
    assert_eq!(
        TIMEBASES,
        &[24, 48, 72, 96, 120, 144, 168, 192, 384, 768, 960]
    );
    app.state.playlist.popup = None;
    frame(&mut app, &mut c, None);
    project_pick(&mut app, &mut c, TIMEBASE, "192", 11);
    let p = &app.state.session.project;
    assert_eq!(p.ppq, 192);
    assert_eq!(
        (
            p.patterns[0].notes[0].position,
            p.patterns[0].notes[0].length
        ),
        (144, 552)
    );
    let a = &p.arrangements[0];
    assert_eq!(
        (
            a.clips[0].position,
            a.clips[0].length,
            a.markers[0].position
        ),
        (384, 768, 192)
    );
    assert_eq!(app.state.message.as_deref(), Some("Timebase: 192 PPQ"));
    assert!(app.unsaved());
    assert_eq!(
        (
            app.state.session.pat_pos,
            app.state.piano.clipboard[0].position
        ),
        (96, 48)
    );
    assert_eq!(
        (app.state.session.song_pos, app.state.playlist.range),
        (192, Some((192, 384)))
    );
    // The pattern is still one 4/4 bar long, in the new ticks.
    assert_eq!(
        crate::edit::notes::pattern_length(&app.state.session, app.state.pattern()),
        768
    );
    // The change is one step, "Project settings": undone, the old timebase and its ticks, and the undo step made
    // before it then works in those; redone, both come back in the new ticks.
    assert_eq!(
        crate::history_ui::undo(&mut app.state).as_deref(),
        Some(crate::history::PROJECT_SETTINGS)
    );
    assert_eq!(
        (
            app.state.session.project.ppq,
            app.state.session.project.patterns[0].notes[0].position
        ),
        (96, 72)
    );
    assert_eq!(
        (app.state.session.pat_pos, app.state.session.song_pos),
        (48, 96)
    );
    assert!(crate::piano::undo(&mut app.state));
    assert_eq!(app.state.session.project.patterns[0].notes[0].position, 24);
    crate::history_ui::redo(&mut app.state);
    crate::history_ui::redo(&mut app.state);
    assert_eq!(
        (
            app.state.session.project.ppq,
            app.state.session.project.patterns[0].notes[0].position
        ),
        (192, 144)
    );
    assert!(
        std::mem::take(&mut app.state.session.retimed),
        "playback stops"
    );
    // Back to 96: the same project as before (every tick was doubled, none rounded).
    project_pick(&mut app, &mut c, TIMEBASE, "96", 11);
    assert!(app.state.session.project == before && !app.unsaved());
    // Saved at 72: the header holds the new PPQ, the ticks are the new ones (rounded to the nearest).
    project_pick(&mut app, &mut c, TIMEBASE, "72", 11);
    let path =
        std::env::temp_dir().join(format!("lemon-project-timebase-{}.hz", std::process::id()));
    app.save_to(path.clone());
    let back = flp::project::load(&session::project_io::read(&path).unwrap().0).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        (
            back.ppq,
            back.patterns[0].notes[0].position,
            back.patterns[0].notes[0].length
        ),
        (72, 54, 207)
    );
    assert_eq!(
        (
            back.arrangements[0].clips[0].position,
            back.arrangements[0].markers[0].position
        ),
        (144, 72)
    );
}

// spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default template and Startup project"
/// Alternate meter marks share the default scale's zero and map to its measured levels.
#[test]
fn alternate_meter_scale_marks() {
    let floor = crate::meters::Settings::default().v[crate::meters::k::FLOOR_DB];
    for (alternate, standard) in crate::meters::ALTERNATE {
        assert!(
            (crate::meters::frac(alternate, floor, true)
                - crate::meters::frac(standard, floor, false))
            .abs()
                < 1e-5
        );
    }
    assert_eq!(
        crate::meters::frac(0.0, floor, true),
        crate::meters::frac(0.0, floor, false)
    );
}

/// Show detected MIDI chords near the status bar (spec: ui/toolbar-menu.md Â§8): the chord of the keys held on the
/// typing keyboard is kept while they are held; the entry ticks and unticks.
#[test]
fn held_keys_name_their_chord() {
    let mut app = App::new(None);
    app.state.toggles.push("typing");
    let entry = |app: &App| {
        crate::views::menus::toolbar_items(&app.state)
            .into_iter()
            .find(|i| i.label.starts_with("Show detected MIDI chords"))
            .unwrap()
    };
    assert_eq!(
        (entry(&app).enabled, entry(&app).mark),
        (true, crate::playlist::Mark::Check(false))
    );
    app.toolbar_switch(crate::views::toolbar::Switch::Chords);
    assert_eq!(entry(&app).mark, crate::playlist::Mark::Check(true));
    for code in [KeyCode::KeyZ, KeyCode::KeyC] {
        assert!(app.typing_key(code, true, false, false));
    }
    assert_eq!(
        app.state.chord_held, None,
        "C and E alone are no chord of the list"
    );
    assert!(app.typing_key(KeyCode::KeyB, true, false, false));
    assert_eq!(app.state.chord_held.as_deref(), Some("C Major"));
    app.typing_key(KeyCode::KeyB, false, false, false);
    assert_eq!(app.state.chord_held, None);
    app.toolbar_switch(crate::views::toolbar::Switch::Chords);
}

/// Song mode: the piano roll follows too, by its pattern's position, while a clip of the pattern plays there; past
/// the clips it stays (spec: ui/auto-scrolling.md Â§5, issue 192).
#[test]
fn piano_roll_follows_in_song_mode() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    crate::edit::playlist::arr_mut(&mut app.state.session)
        .clips
        .clear();
    let bar = app.state.session.project.bar_ticks();
    let c = crate::playlist::place(&mut app.state, 0, 2 * bar);
    crate::edit::playlist::arr_mut(&mut app.state.session).clips[c].length = 8 * bar;
    let n = app.state.pattern();
    app.state
        .session
        .project
        .project_mut_for_test()
        .patterns
        .iter_mut()
        .filter(|p| p.number == n)
        .for_each(|p| p.length = Some(8 * bar));
    let ws = &mut app.state.wins[Win::PianoRoll.slot().unwrap()];
    ws.maxed = false;
    ws.rect = Rect::new(220.0, 90.0, 1000.0, 480.0);
    app.state.z = vec![Win::PianoRoll];
    crate::autoscroll::toggle();
    frame(&mut app, &mut a, None);
    let g = app.piano_grid.expect("piano roll shown");
    let ppq = f64::from(app.state.session.project.ppq.max(4));
    let per_px = ppq / f64::from(app.state.piano.px_per_beat);
    let play = |tick: f64| Shown {
        playing: true,
        paused: false,
        tick,
        song: true,
        sounding: Vec::new(),
        tempo: None,
    };
    app.show_playback(play(0.0));
    // In the clip: the pattern position, 0.9 of the width in, is held at a third.
    let p = f64::from(g.w) * 0.9 * per_px;
    for k in 1..=9 {
        app.show_playback(play(f64::from(2 * bar) + p * f64::from(k) / 9.0));
        frame(&mut app, &mut a, None);
    }
    let want = g.w * 0.9 - g.w / 3.0;
    assert!(
        (app.scroll_get(Scroll::PianoX) - want).abs() <= 1.0,
        "{} != {want}",
        app.scroll_get(Scroll::PianoX)
    );
    // Past the clip: the view stays.
    app.show_playback(play(f64::from(20 * bar)));
    assert!((app.scroll_get(Scroll::PianoX) - want).abs() <= 1.0);
}

/// A clicked note sounds at its own velocity, and keeps it when dragged to other keys (issue #384).
#[test]
fn a_clicked_note_sounds_at_its_velocity() {
    let (mut app, mut c) = piano_with_note(37);
    let key = piano::notes(&app.state.session)[0].key;
    app.mouse_down();
    assert_eq!(app.mouse_note.map(|n| (n.1, n.2)), Some((key, 37)));
    app.mouse_move(500.0, 400.0);
    frame(&mut app, &mut c, None);
    let moved = app.mouse_note.unwrap();
    assert_ne!(moved.1, key, "dragged to another key");
    assert_eq!(moved.2, 37, "the dragged note keeps its velocity");
    app.mouse_up();
    assert_eq!(app.mouse_note, None);
}

/// A double-click on a note opens its Note properties; the window's velocity knob edits it, Accept is one undo step
/// (spec: ui/piano-note-properties.md Â§1, Â§2).
#[test]
fn a_double_click_on_a_note_opens_its_properties() {
    let (mut app, mut c) = piano_with_note(37);
    let n = piano::notes(&app.state.session)[0];
    let r = app.piano_geom().unwrap().note_rect(&n).unwrap();
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    app.mouse_up();
    assert!(!app.state.shown(Win::NoteProps), "one click only selects");
    app.mouse_down();
    app.mouse_up();
    assert!(app.state.shown(Win::NoteProps) && app.state.in_front(Win::NoteProps));
    assert_eq!(
        piano::notes(&app.state.session)[0],
        n,
        "the double-click moved nothing"
    );
    frame(&mut app, &mut c, None);
    app.state.set_knob(crate::knobs::KnobId::NoteProp(1), 0.5);
    assert_eq!(
        piano::notes(&app.state.session)[0].velocity,
        37,
        "no preview: the note waits for Accept"
    );
    frame(&mut app, &mut c, None);
    hit_rect(&app, &Action::NoteProps(crate::note_props::Act::Accept)); // the window draws its Accept button
    app.act(Action::NoteProps(crate::note_props::Act::Accept));
    assert_eq!(piano::notes(&app.state.session)[0].velocity, 64);
    assert!(!app.state.shown(Win::NoteProps));
    assert!(piano::undo(&mut app.state));
    assert_eq!(
        piano::notes(&app.state.session)[0].velocity,
        37,
        "one step for the window"
    );
}

/// A click on a grouped note highlights its group without selecting it, as FL (no selection bit), and a drag moves
/// the group (spec: ui/piano-note-groups.md Â§3).
#[test]
fn a_grouped_note_drags_its_group() {
    let (mut app, mut c) = piano_with_group();
    let n = piano::notes(&app.state.session)[0];
    let r = press_note(&mut app, 0);
    frame(&mut app, &mut c, None); // drawn with its outline
    let ch = piano::channel(&app.state);
    assert!(
        app.state
            .piano
            .selection(app.state.pattern(), ch)
            .is_empty(),
        "highlighted, not selected"
    );
    assert_eq!(
        crate::note_groups::highlighted(&app.state),
        [0, 1],
        "the group is highlighted"
    );
    app.mouse_move(r.cx() + 200.0, r.cy());
    app.mouse_up();
    let notes = piano::notes(&app.state.session);
    assert!(
        notes[0].position > n.position && notes[1].position == notes[0].position,
        "both moved"
    );
    assert!(
        app.state
            .piano
            .selection(app.state.pattern(), ch)
            .is_empty()
    );
    // A click on the grid clears the highlight.
    app.mouse_move(1500.0, 300.0);
    app.mouse_down();
    app.mouse_up();
    assert!(crate::note_groups::highlighted(&app.state).is_empty());
}

#[test]
fn a_grouped_note_drag_is_one_undo_step() {
    let (mut app, _canvas) = piano_with_group();
    let before = piano::notes(&app.state.session).to_vec();
    let steps = app.state.session.history.len();
    let r = press_note(&mut app, 0);
    for dx in [80.0, 160.0, 240.0] {
        app.mouse_move(r.cx() + dx, r.cy());
    }
    app.mouse_up();
    let after = piano::notes(&app.state.session).to_vec();
    assert_ne!(after, before, "the group moved");
    assert_eq!(
        app.state.session.history.len(),
        steps + 1,
        "one step for the drag"
    );
    assert!(crate::history_ui::undo(&mut app.state).is_some());
    assert_eq!(piano::notes(&app.state.session), before);
    assert!(crate::history_ui::redo(&mut app.state).is_some());
    assert_eq!(piano::notes(&app.state.session), after);
}

/// The Paint tool drags one note of a group alone: the group moves with Draw and Select only.
#[test]
fn paint_drags_one_grouped_note() {
    let (mut app, _c) = piano_with_group();
    app.state.piano.tool = Tool::Paint;
    let n = piano::notes(&app.state.session)[0];
    let r = press_note(&mut app, 0);
    app.mouse_move(r.cx() + 200.0, r.cy());
    app.mouse_up();
    // The notes may be sorted after the move: find them by key.
    let at = |k: u16| {
        piano::notes(&app.state.session)
            .iter()
            .find(|m| m.key == k)
            .unwrap()
            .position
    };
    assert!(at(n.key) > n.position);
    assert_eq!(at(n.key + 4), n.position, "its mate stayed");
}

/// With Enable groups off, a grouped note moves and deletes alone; the groups are kept (Haze's choice, as
/// the playlist: FL not measured).
#[test]
fn with_groups_off_a_grouped_note_acts_alone() {
    let (mut app, mut c) = piano_with_group();
    assert!(!crate::enable_groups::toggle());
    let n = piano::notes(&app.state.session)[0];
    let r = press_note(&mut app, 0);
    app.mouse_move(r.cx() + 200.0, r.cy());
    app.mouse_up();
    // The notes may be sorted after the move: find them by key.
    let at = |k: u16| {
        piano::notes(&app.state.session)
            .iter()
            .find(|m| m.key == k)
            .unwrap()
            .position
    };
    assert!(at(n.key) > n.position);
    assert_eq!(at(n.key + 4), n.position, "its mate stayed");
    assert!(
        piano::notes(&app.state.session)
            .iter()
            .all(|n| n.unk14 == 1),
        "the group is kept"
    );
    frame(&mut app, &mut c, None);
    let m = piano::notes(&app.state.session)[1];
    let r = app.piano_geom().unwrap().note_rect(&m).unwrap();
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    app.mouse_up();
    assert_eq!(
        piano::notes(&app.state.session).len(),
        1,
        "right-click deletes the one note"
    );
    assert!(crate::enable_groups::toggle());
}

/// A double-click on a grouped note opens Note properties on that one note (spec: ui/piano-note-properties.md Â§1).
#[test]
fn a_double_click_on_a_grouped_note_opens_that_note() {
    let (mut app, _c) = piano_with_group();
    press_note(&mut app, 0);
    app.mouse_up();
    app.mouse_down();
    app.mouse_up();
    assert!(app.state.shown(Win::NoteProps));
    assert!(
        !app.state.note_props.many(),
        "Note properties, not Step properties"
    );
}

/// Copies of grouped notes (Ctrl+B, Ctrl+C / Ctrl+V, a Shift+drag) make groups of their own, so deleting a copy
/// leaves the originals (as the playlist's clip copies, `regroup_copies`).
#[test]
fn copies_of_grouped_notes_make_groups_of_their_own() {
    use crate::keys::Key;
    let (mut app, mut c) = piano_with_group();
    let ch = piano::channel(&app.state).unwrap();
    // The group numbers in order (an edit may sort the notes).
    let groups = |app: &App| {
        let mut g: Vec<u16> = piano::notes(&app.state.session)
            .iter()
            .map(|n| n.unk14)
            .collect();
        g.sort_unstable();
        g
    };
    app.state.piano.select(app.state.pattern(), ch, vec![0, 1]);
    app.key(&Key::Character("b".into()), true, false);
    assert_eq!(groups(&app), [1, 1, 2, 2], "Ctrl+B");
    app.state.piano.select(app.state.pattern(), ch, vec![0, 1]);
    app.key(&Key::Character("c".into()), true, false);
    app.key(&Key::Character("v".into()), true, false);
    assert_eq!(groups(&app), [1, 1, 2, 2, 3, 3], "Ctrl+V");
    app.state.piano.clear_selection();
    frame(&mut app, &mut c, None);
    app.shift = true;
    let r = press_note(&mut app, 0);
    for k in 1..=10 {
        app.mouse_move(r.cx() + 20.0 * k as f32, r.cy());
    }
    app.mouse_up();
    app.shift = false;
    assert_eq!(
        groups(&app),
        [1, 1, 2, 2, 3, 3, 4, 4],
        "a Shift+drag's copies"
    );
    // Deleting a copy deletes its own group only.
    frame(&mut app, &mut c, None);
    let m = *piano::notes(&app.state.session)
        .iter()
        .find(|n| n.unk14 == 2)
        .unwrap();
    let r = app.piano_geom().unwrap().note_rect(&m).unwrap();
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    app.mouse_up();
    assert_eq!(groups(&app), [1, 1, 3, 3, 4, 4]);
}

/// Note properties close with their project, and when the piano roll shows another pattern.
#[test]
fn note_properties_close_with_their_project_or_pattern() {
    let (mut app, _c) = piano_with_note(37);
    app.open_note_props(0);
    assert!(app.state.shown(Win::NoteProps));
    app.forget_project_ui();
    assert!(!app.state.shown(Win::NoteProps) && !app.state.note_props.is_open());
    let (mut app, _c) = piano_with_note(37);
    app.open_note_props(0);
    app.state.set_pattern(2);
    app.tick();
    assert!(!app.state.shown(Win::NoteProps) && !app.state.note_props.is_open());
}

/// S and O (typing keyboard off) make new notes slide and portamento notes; the colour tab's toggles show it (spec:
/// ui/piano-note-properties.md Â§5).
#[test]
fn s_and_o_set_the_type_of_new_notes() {
    use crate::keys::Key;
    let (mut app, mut c) = piano_with_note(100);
    app.state.toggles.retain(|t| *t != "typing");
    app.key(&Key::Character("s".into()), false, false);
    app.key(&Key::Character("o".into()), false, false);
    assert_eq!(piano::new_type(&app.state), (true, true));
    app.mouse_move(700.0, 500.0);
    app.mouse_down();
    app.mouse_up();
    let n = *piano::notes(&app.state.session).last().unwrap();
    assert!(n.slide() && n.porta(), "the new note took both");
    frame(&mut app, &mut c, None);
    app.act(Action::PianoNewType(true));
    assert_eq!(
        piano::new_type(&app.state),
        (false, true),
        "the tab's slide toggle"
    );
}

/// A Stamp draws its chord from the clicked key, one undo step; "Only one" goes back to single notes (spec:
/// ui/piano-chord-stamp.md Â§2).
#[test]
fn a_stamp_draws_its_chord() {
    use crate::piano_tools::NCmd;
    let (mut app, mut c) = piano_with_note(100);
    piano::pattern_mut(&mut app.state.session).notes.clear();
    crate::playlist::run(&mut app, crate::playlist::Cmd::Piano(NCmd::StampOnlyOne));
    crate::playlist::run(
        &mut app,
        crate::playlist::Cmd::Piano(NCmd::Stamp(crate::chord_stamp::Pick::Named(5))),
    );
    frame(&mut app, &mut c, None);
    let g = app.piano_geom().unwrap();
    let key = g.key_at(500.0);
    app.mouse_move(500.0, 500.0);
    app.mouse_down();
    app.mouse_up();
    let mut keys: Vec<i32> = piano::notes(&app.state.session)
        .iter()
        .map(|n| i32::from(n.key))
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, [key, key + 4, key + 7], "a Major chord");
    assert_eq!(
        app.state.piano.stamp.map(|s| s.pick),
        Some(crate::chord_stamp::Pick::None),
        "only one: back to single notes"
    );
    let ch = piano::channel(&app.state);
    assert_eq!(
        app.state.piano.selection(app.state.pattern(), ch).len(),
        3,
        "the stamped notes are selected"
    );
    assert!(
        piano::notes(&app.state.session)
            .iter()
            .all(|n| n.unk14 == 1),
        "as one group"
    );
    let name = crate::views::piano::chord_name(&app.state).expect("a chord name for the selection");
    assert!(name.ends_with(" Major"), "{name}");
    assert!(piano::undo(&mut app.state));
    assert!(piano::notes(&app.state.session).is_empty(), "one undo step");
}

/// Alt+right and the Playback tool play the other channels' notes of the pattern too, while the ghost notes are
/// shown, each on its own channel, for as long as the button is held (issue #349; spec: ui/piano-roll.md Â§9).
#[test]
fn playing_under_the_mouse_sounds_the_ghost_notes() {
    let (mut app, mut c) = piano_with_note(37);
    let n = piano::notes(&app.state.session)[0];
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.index == n.channel)
        .unwrap();
    let other = (row + 1) % app.state.session.project.channels.len();
    let mut ghost = n;
    (ghost.channel, ghost.key, ghost.velocity) = (
        app.state.session.project.channels[other].index,
        n.key + 5,
        90,
    );
    // A ghost note alone, a bar later.
    let mut later = ghost;
    later.position = n.position + u32::from(app.state.session.project.ppq) * 4;
    piano::pattern_mut(&mut app.state.session)
        .notes
        .extend([ghost, later]);
    frame(&mut app, &mut c, None);
    let g = app.piano_geom().unwrap();
    let r = g.note_rect(&n).unwrap();
    let l = g.note_rect(&later).unwrap();
    app.mouse_move(r.cx(), r.cy());
    app.alt = true;
    app.mouse_down_right();
    let mut held = app.scrub_notes.clone();
    held.sort_unstable();
    let mut want = vec![(row, n.key, 37), (other, ghost.key, 90)];
    want.sort_unstable();
    assert_eq!(held, want, "both channels sound, each at its velocity");
    app.mouse_move(l.cx(), r.cy());
    assert_eq!(
        app.scrub_notes,
        [(other, later.key, 90)],
        "a column with only a ghost note sounds it"
    );
    app.mouse_up();
    app.alt = false;
    assert!(app.scrub_notes.is_empty(), "held until the button goes up");
    assert_eq!(
        piano::notes(&app.state.session).len(),
        3,
        "nothing was deleted"
    );
    // Ghost notes hidden: only the piano roll's channel.
    app.state.piano.ghosts = false;
    app.state.piano.tool = Tool::Playback;
    frame(&mut app, &mut c, None);
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    assert_eq!(app.scrub_notes, [(row, n.key, 37)]);
    app.mouse_move(l.cx(), r.cy());
    assert!(app.scrub_notes.is_empty());
    app.mouse_up();
}

/// Ctrl and Alt with the right button don't delete: Ctrl zooms to a box, Alt plays what is under the mouse (#305).
#[test]
fn right_modifiers_in_the_piano_roll_keep_the_notes() {
    let (mut app, mut c) = piano_with_note(37);
    let n = piano::notes(&app.state.session)[0];
    let r = app.piano_geom().unwrap().note_rect(&n).unwrap();
    app.mouse_move(r.cx(), r.cy());
    app.alt = true;
    app.mouse_down_right();
    assert_eq!(
        app.scrub_notes.iter().map(|m| m.1).collect::<Vec<_>>(),
        [n.key]
    );
    app.mouse_up();
    app.alt = false;
    assert!(app.scrub_notes.is_empty());
    assert_eq!(
        piano::notes(&app.state.session).len(),
        1,
        "Alt+right kept the note"
    );
    frame(&mut app, &mut c, None);
    let zoom = app.state.piano.px_per_beat;
    app.mouse_move(r.cx(), r.cy());
    app.ctrl = true;
    app.mouse_down_right();
    app.mouse_move(r.cx() + 100.0, r.cy() + 60.0);
    app.mouse_up();
    app.ctrl = false;
    assert_eq!(
        piano::notes(&app.state.session).len(),
        1,
        "Ctrl+right kept the note"
    );
    assert_ne!(app.state.piano.px_per_beat, zoom, "Ctrl+right-drag zoomed");
    let (mut app, _c) = piano_with_note(37);
    let r = app
        .piano_geom()
        .unwrap()
        .note_rect(&piano::notes(&app.state.session)[0])
        .unwrap();
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    app.mouse_up();
    assert!(
        piano::notes(&app.state.session).is_empty(),
        "a plain right-click still deletes"
    );
}

/// The piano roll's scroll-bar arrows step their axis (spec: ui/piano-roll.md Â§1a).
#[test]
fn piano_scroll_arrows_step() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    frame(&mut app, &mut c, None);
    for t in [Scroll::PianoY, Scroll::PianoX] {
        let v0 = app.scroll_get(t);
        let r = hit_rect(&app, &Action::ScrollStep(t, 1));
        click(&mut app, &mut c, r);
        // The step eases (General â–¸ Display â–¸ Smoothing).
        assert!(app.smooth.running(), "{t:?} eases");
        app.ease_to_end();
        assert!(app.scroll_get(t) > v0, "{t:?} steps forward");
        let r = hit_rect(&app, &Action::ScrollStep(t, -1));
        click(&mut app, &mut c, r);
        app.ease_to_end();
        assert!(
            (app.scroll_get(t) - v0).abs() < 0.01,
            "{t:?} steps back: {v0} -> {}",
            app.scroll_get(t)
        );
    }
}

/// Needs an audio device: `cargo test -p app -- --ignored app_deleted_notes`.
#[test]
#[ignore]
fn app_deleted_notes_stop_playing() {
    use crate::keys::{Key, NamedKey};
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    let ch = piano::channel(&app.state).unwrap();
    for i in 0..8 {
        piano::add_note(&mut app.state, ch, i * 48, 60);
    }
    app.act(Action::Play);
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        app.tick();
    }
    assert!(app.state.session.transport.playing());
    app.key(&Key::Character("a".into()), true, false);
    app.key(&Key::Named(NamedKey::Delete), false, false);
    assert!(piano::notes(&app.state.session).is_empty());
    let mut loud = 0;
    for i in 0..120 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        app.tick();
        if i > 20 && !app.state.session.transport.sounding().is_empty() {
            loud += 1;
        }
    }
    assert_eq!(loud, 0, "deleted notes still sounding");
}

/// A click in the event panel sets the note already playing where it lands (the latest start at or before it),
/// above or below its line, in a gap after it too; left of the first note, the first note (spec: ui/piano-roll.md
/// Â§7, "Drag in the event panel").
#[test]
fn event_panel_click_sets_the_note_already_playing() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    let ch = piano::channel(&app.state).unwrap();
    let p = piano::pattern_mut(&mut app.state.session);
    p.notes.retain(|n| n.channel != ch);
    p.notes.extend([96, 192].map(|pos| model::Note {
        length: 48,
        key: 60,
        velocity: 64,
        ..model::Note::step(ch, pos)
    }));
    frame(&mut app, &mut c, None);
    let (g, panel) = (app.piano_geom().unwrap(), app.piano_panel.unwrap());
    let vel = |app: &App| -> Vec<u8> {
        piano::notes(&app.state.session)
            .iter()
            .filter(|n| n.channel == ch)
            .map(|n| n.velocity)
            .collect()
    };
    let (low, high) = (panel.bottom() - panel.h * 0.1, panel.y + panel.h * 0.1);
    let click = |app: &mut App, tick: f32, y: f32| {
        let x = g.x_of(tick);
        app.paint_velocity(x, y, x, y);
    };
    click(&mut app, 10.0, low);
    let first = vel(&app);
    assert!(
        first[0] < 20 && first[1] == 64,
        "left of the first note: {first:?}"
    );
    click(&mut app, 160.0, high);
    let gap = vel(&app);
    assert!(
        gap[0] > 100 && gap[1] == 64,
        "a gap: the note before it: {gap:?}"
    );
    click(&mut app, 200.0, low);
    let inside = vel(&app);
    assert!(
        inside[0] > 100 && inside[1] < 20,
        "inside the second note: {inside:?}"
    );
}
