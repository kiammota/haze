// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// Loop edits are undo steps with FL's names but no unsaved change (ui/undo-steps.md): the loop icon is "Set
/// pattern loop mode", and its undo turns loop mode off again.
#[test]
fn loop_mode_is_an_undo_step_and_no_unsaved_change() {
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    a.state.set_pattern(1);
    a.mark_saved();
    loop_step(&mut a.state.session, LOOP_MODE_STEP);
    set_loop_mode(&mut a.state.session, true);
    crate::history::settle(&mut a.state.session);
    assert_eq!(a.state.session.history.newest_done(), Some(LOOP_MODE_STEP));
    assert!(loop_mode(&a.state.session) && !a.unsaved());
    assert!(crate::history_ui::undo(&mut a.state).is_some());
    assert!(!loop_mode(&a.state.session));
    // The icon and a loop box's drag, through their commands: a step each, no unsaved change.
    a.mark_saved();
    let n = a.state.session.history.done;
    toggle_loop_mode(&mut a.state);
    assert!(loop_mode(&a.state.session) && !a.unsaved());
    loop_box(&mut a.state, 0, 3, true);
    loop_box(&mut a.state, 0, 5, true);
    assert_eq!(loop_len_of(&a.state.session, 0), Some(5));
    assert!(!a.unsaved());
    assert_eq!(a.state.session.history.done, n + 2, "the drag's moves are one step");
    crate::history_ui::undo(&mut a.state);
    assert_eq!(loop_len_of(&a.state.session, 0), None);
    crate::history_ui::undo(&mut a.state);
    assert!(!loop_mode(&a.state.session));
}

/// The pattern shown is the project's (event 67); as in FL, showing another is no undo step but an unsaved change,
/// and an undo of another step leaves it.
#[test]
fn the_pattern_shown_is_no_undo_step_but_an_unsaved_change() {
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    a.mark_saved();
    let steps = a.state.session.history.done();
    a.state.set_pattern(2);
    assert_eq!(a.state.session.project.current_pattern, Some(2));
    assert!(a.unsaved());
    assert_eq!(a.state.session.history.done(), steps, "no step");
    crate::control_ui::edit(&mut a.state, "Project step", crate::control::command::Region::Project, |s| {
        s.session.project.project_mut_for_test().main_volume = Some(50)
    });
    a.state.set_pattern(3);
    assert!(crate::history_ui::undo(&mut a.state).is_some());
    assert_eq!(a.state.pattern(), 3, "the undo left it");
}

/// The song mode is the project's (event 9); as in FL, switching it is no undo step and no unsaved change, and an
/// undo of another step leaves it.
#[test]
fn the_song_mode_is_no_undo_step_and_no_unsaved_change() {
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    a.mark_saved();
    let steps = a.state.session.history.done();
    let song = a.state.song_mode();
    a.state.set_song_mode(!song);
    assert_eq!(a.state.session.project.song_mode, Some(!song));
    assert!(!a.unsaved());
    assert_eq!(a.state.session.history.done(), steps, "no step");
    crate::control_ui::edit(&mut a.state, "Project step", crate::control::command::Region::Project, |s| {
        s.session.project.project_mut_for_test().main_volume = Some(50)
    });
    a.state.set_song_mode(song);
    assert!(crate::history_ui::undo(&mut a.state).is_some());
    assert_eq!(a.state.song_mode(), song, "the undo left it");
}

/// Lock active/mute state is kept in the channel (the file's event 32), and as in FL it is no undo step and no
/// unsaved change; an undo of another step, a whole-project one included, leaves it as it is.
#[test]
fn a_lock_is_no_undo_step_and_no_unsaved_change() {
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    a.mark_saved();
    let steps = a.state.session.history.done();
    toggle_lock(&mut a.state.session, 0);
    assert!(is_locked(&a.state.session, 0) && !a.unsaved());
    assert_eq!(a.state.session.history.done(), steps, "no step");
    crate::control_ui::edit(&mut a.state, "Project step", crate::control::command::Region::Project, |s| {
        s.session.project.project_mut_for_test().main_volume = Some(50)
    });
    assert!(a.unsaved());
    toggle_lock(&mut a.state.session, 1);
    assert!(crate::history_ui::undo(&mut a.state).is_some(), "the project step undone");
    assert_eq!(a.state.session.project.main_volume, a.state.session.saved.0.main_volume);
    assert_eq!(locked_rows(&a.state.session.project), [0, 1].into(), "the locks stay");
}

/// Loop mode on with every channel looping under Loop all channels (Bar entries, the type 2) is still on after a save.
#[test]
fn loop_mode_with_every_channel_following_survives_a_save() {
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    a.state.set_pattern(1);
    let ch = a.state.session.project.channels[0].index;
    let follow = model::Pattern::LOOP_FOLLOW;
    let pat = crate::edit::patterns::pat_mut(&mut a.state.session, 1);
    // FL 24.1.1's form: the type (2, Loop all channels) while loop mode is on.
    (pat.loops, pat.loop_mode) = (vec![(ch, follow)], Some(2));
    assert!(loop_mode(&a.state.session) && loop_type(&a.state.session) == 1);
    let p = a.state.session.project.pattern(1).expect("pattern 1");
    assert_eq!((p.loops.clone(), p.loop_mode), (vec![(ch, follow)], Some(2)), "the file's form is kept");
    // Switched on in a pattern that had none: written so that it reads back on.
    let pat = crate::edit::patterns::pat_mut(&mut a.state.session, 1);
    (pat.loops, pat.loop_mode) = (Vec::new(), None);
    set_loop_type(&mut a.state.session, 1);
    set_loop_mode(&mut a.state.session, true);
    assert!(loop_mode(&a.state.session) && loop_type(&a.state.session) == 1);
}

/// Each pattern keeps its own loop lengths: showing another pattern loads its lengths, and a save there no longer
/// writes the first one's over them (equivalence harness, Electroconductor - Inner Days - Original.flp).
#[test]
fn loop_lengths_follow_the_pattern_shown() {
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    let ch = a.state.session.project.channels[0].index;
    for (n, len) in [(1, 3), (2, 5)] {
        let pat = crate::edit::patterns::pat_mut(&mut a.state.session, n);
        (pat.loops, pat.loop_mode) = (vec![(ch, len)], None);
    }
    a.state.set_pattern(1);
    assert_eq!(loop_lens(&a.state.session), [(0, 3)].into());
    put_loop(&mut a.state.session, 0, Some(4));
    a.state.set_pattern(2);
    assert_eq!(loop_lens(&a.state.session), [(0, 5)].into(), "pattern 2's own");
    let loops = |a: &crate::app::App, n| a.state.session.project.pattern(n).map(|p| p.loops.clone());
    assert_eq!(loops(&a, 2), Some(vec![(ch, 5)]), "pattern 2 keeps its lengths");
    assert_eq!(loops(&a, 1), Some(vec![(ch, 4)]), "pattern 1 keeps the length set while it was shown");
    a.state.set_pattern(1);
    assert_eq!(loop_lens(&a.state.session), [(0, 4)].into());
}

/// Undo of a whole-project step leaves the pattern shown as it is (as in FL) and puts the loop mode back with the
/// lengths: a pattern whose loops say "no length, mode off" keeps them when patterns are switched afterwards
/// (equivalence harness, DEDZII - NIGHT TERROR: they were rewritten with another pattern's mode, without a step).
#[test]
fn undo_of_a_project_step_keeps_the_pattern_shown_and_its_loops() {
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    let ch = a.state.session.project.channels[0].index;
    let pat = crate::edit::patterns::pat_mut(&mut a.state.session, 1);
    pat.notes.push(model::Note::step(ch, 0));
    (pat.loops, pat.loop_mode) = (vec![(ch, 0)], Some(LOOP_TYPE_CODES[0]));
    let before = a.state.session.project.pattern(1).cloned();
    a.state.set_pattern(1);
    let p2 = crate::edit::patterns::pat_mut(&mut a.state.session, 2);
    p2.notes.push(model::Note::step(ch, 0));
    (p2.loops, p2.loop_mode) = (vec![(ch, 4)], None);
    crate::control_ui::edit(&mut a.state, "Project step", crate::control::command::Region::Project, |s| {
        s.session.project.project_mut_for_test().main_volume = Some(50)
    });
    a.state.set_pattern(2);
    assert!(crate::history_ui::undo(&mut a.state).is_some());
    assert_eq!(a.state.pattern(), 2, "the pattern shown stays");
    assert_eq!(
        (loop_lens(&a.state.session), loop_mode(&a.state.session)),
        ([(0, 4)].into(), false),
        "pattern 2's own loops (mode off)"
    );
    a.state.set_pattern(3);
    assert_eq!(a.state.session.project.pattern(1).cloned(), before, "pattern 1's loops as they were");
}

/// The current pattern follows the editor selection when preparing playback.
#[test]
fn the_engine_gets_the_pattern_shown() {
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    a.state.set_pattern(1);
    a.state.session.dirty = false;
    let _ = a.state.session.project.take_written();
    a.state.set_pattern(2);
    assert!(a.state.session.project.written_at().is_some(), "playback follows the switch (a write to the project)");
    assert_eq!(play_project(&a.state).current_pattern, Some(2));
}

/// A project opens on the pattern it was saved on, with the loop lengths saved into that pattern.
#[test]
fn the_current_pattern_and_its_loops_reopen() {
    let file = std::env::temp_dir().join(format!("haze-current-pattern-{}.hz", std::process::id()));
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    a.state.session.file = None;
    a.state.session.path = None;
    // A pattern with nothing in it is not saved: pattern 2 gets a note.
    let ch = a.state.session.project.channels[0].index;
    let note = model::Note {
        id: model::Id::NONE,
        position: 0,
        length: 96,
        channel: ch,
        key: 60,
        fine_pitch: 120,
        release: 64,
        pan: 64,
        velocity: 100,
        mod_x: 128,
        mod_y: 128,
        flags: 0x4000,
        group: 0,
        unk14: 0,
        repeat: 0,
    };
    crate::edit::patterns::pat_mut(&mut a.state.session, 2).notes.push(note);
    a.state.set_pattern(2);
    put_loop(&mut a.state.session, 0, Some(8));
    a.save_to(file.clone());
    let mut b = crate::app::App::new(None);
    b.open_for_test(file.clone());
    let _ = std::fs::remove_file(&file);
    assert_eq!(b.state.pattern(), 2);
    assert_eq!(loop_lens(&b.state.session).get(&0), Some(&8));
}

/// Options ▸ Burn selected loops to pattern is the loop menu's Burn selected channels: enabled while loop mode is on
/// and a selected channel has a loop length; it burns only the selected channels' loops.
#[test]
fn options_burn_selected_loops() {
    let mut app = App::new(None);
    let burn = |app: &App| {
        options_menu(&app.state, 0.0, 0.0)
            .items
            .iter()
            .find(|i| i.label == "Burn selected loops to pattern")
            .map(|i| (i.enabled, i.cmd.clone()))
            .unwrap()
    };
    assert!(!burn(&app).0);
    set_loop_mode(&mut app.state.session, true);
    put_loop(&mut app.state.session, 0, Some(3));
    put_loop(&mut app.state.session, 1, Some(5));
    app.state.rack.sel = BTreeSet::from([2]);
    assert!(!burn(&app).0, "no selected channel loops");
    app.state.rack.sel = BTreeSet::from([1, 2]);
    let (on, c) = burn(&app);
    assert!(on);
    let Cmd::Rack(c) = c else { panic!() };
    run(&mut app, c);
    assert_eq!(loop_lens(&app.state.session), BTreeMap::from([(0, 3)]), "only the selected channel's loop burned");
}

/// The check options that work are enabled and tick on a click; Always show advanced controls shows the loop boxes
/// with loop mode off, widening the window, the boxes showing a row's loop length or the pattern length.
#[test]
fn live_options_tick_and_always_show_loop_boxes() {
    let _native = crate::app::NativeAllowedOverride::force(true);
    let mut app = App::new(None);
    let find =
        |m: Popup, label: &str| m.items.iter().find(|i| i.label == label).map(|i| (i.enabled, i.mark)).unwrap();
    for label in [FOCUS_ON_PLAY, MUTE_REMOVED, COMPLETE_PREVIEW, PREVIEW_MUTE, AUTO_FILTER] {
        let tick = app.state.rack.opts.contains(label);
        assert_eq!(find(options_menu(&app.state, 0.0, 0.0), label), (true, Mark::Check(tick)), "{label}");
    }
    assert_eq!(find(options_menu(&app.state, 0.0, 0.0), COMPLETE_PREVIEW).1, Mark::Check(true), "on by default");
    assert_eq!(find(options_menu(&app.state, 0.0, 0.0), "Detached"), (true, Mark::Check(false)));
    app.set_detached(Win::ChannelRack, true);
    assert_eq!(find(options_menu(&app.state, 0.0, 0.0), "Detached"), (true, Mark::Check(true)));
    app.set_detached(Win::ChannelRack, false);
    assert_eq!(find(loop_menu(&app.state, 0.0, 0.0), ALWAYS_ADVANCED), (true, Mark::Check(false)));

    assert!(!loop_boxes(&app.state));
    let w = app.state.wins[3].rect.w;
    run(&mut app, RCmd::Opt(ALWAYS_ADVANCED));
    assert_eq!(find(loop_menu(&app.state, 0.0, 0.0), ALWAYS_ADVANCED).1, Mark::Check(true));
    assert!(loop_boxes(&app.state) && !loop_mode(&app.state.session));
    assert_eq!(app.state.wins[3].rect.w, w + LOOP_W, "room for the boxes");
    put_loop(&mut app.state.session, 1, Some(5));
    assert_eq!(
        (loop_box_len(&app.state.session, 1), loop_box_len(&app.state.session, 0)),
        (5, pattern_steps(&app.state.session))
    );
    assert_eq!(
        row_len(&app.state.session, 1),
        pattern_steps(&app.state.session),
        "loop mode off: the length plays no part"
    );
    run(&mut app, RCmd::Opt(ALWAYS_ADVANCED));
    assert!(!loop_boxes(&app.state));
    assert_eq!(app.state.wins[3].rect.w, w);
}

/// Mute removed steps: a step turned off keeps its note, muted (the step shows off and stays silent); turned on
/// again it gets that note back. Unticked, the note goes.
#[test]
fn mute_removed_steps_keeps_the_note() {
    let mut app = App::new(None);
    let s = &mut app.state;
    let ch = s.session.project.channels[0].index;
    let ps = per_step(&s.session);
    let at = |s: &State| {
        s.session
            .project
            .pattern(s.pattern())
            .map(|p| p.notes.iter().filter(|n| n.channel == ch && n.position / ps == 3).copied().collect::<Vec<_>>())
            .unwrap_or_default()
    };
    set_step(s, 0, 3, true);
    {
        let n = s.pattern().max(1);
        crate::edit::patterns::pat_mut(&mut s.session, n)
    }
    .notes
    .iter_mut()
    .filter(|n| n.channel == ch && n.position / ps == 3)
    .for_each(|n| n.velocity = 33);
    run(&mut app, RCmd::Opt(MUTE_REMOVED));
    let s = &mut app.state;
    set_step(s, 0, 3, false);
    let notes = at(s);
    assert!(notes.len() == 1 && notes[0].muted() && notes[0].velocity == 33, "{notes:?}");
    assert!(!step_on(&s.session.project.pattern(s.pattern()).unwrap().notes, ch, 3, ps), "a muted note shows as off");
    set_step(s, 0, 3, true);
    let notes = at(s);
    assert!(notes.len() == 1 && !notes[0].muted() && notes[0].velocity == 33, "back with its velocity: {notes:?}");
    s.rack.opts.remove(MUTE_REMOVED);
    set_step(s, 0, 3, false);
    assert!(at(s).is_empty());
}

/// Advanced looping: a row's loop box sets a loop point (···, Step, Beat, Bar) by wheel order; the row then loops
/// at the end of its last used step rounded up to the unit, in playback, burning and saving.
#[test]
fn advanced_looping_loop_points() {
    let mut app = App::new(None);
    let item = |app: &App| {
        loop_menu(&app.state, 0.0, 0.0)
            .items
            .iter()
            .find(|i| i.label == "Advanced looping")
            .map(|i| (i.enabled, i.mark))
            .unwrap()
    };
    assert_eq!(item(&app), (true, Mark::Radio(false)));
    run(&mut app, RCmd::LoopType(2));
    assert_eq!(item(&app), (true, Mark::Radio(true)));
    let s = &mut app.state;
    set_loop_mode(&mut s.session, true);
    let ch = s.session.project.channels[0].index;
    let ps = per_step(&s.session);
    let n = s.pattern().max(1);
    let p = crate::edit::patterns::pat_mut(&mut s.session, n);
    p.notes.retain(|x| x.channel != ch);
    p.notes.extend([Note::step(ch, 0), Note::step(ch, 5 * ps)]);
    p.notes.sort_by_key(|x| (x.position, x.channel));
    assert_eq!((pattern_steps(&s.session), beat_steps(&s.session), bar_steps(&s.session)), (16, 4, 16));

    assert_eq!(
        (loop_box_text(&s.session, 0), loop_box_value(&s.session, 0), row_len(&s.session, 0)),
        ("···".to_string(), 0, 16),
        "no loop point: no loop"
    );
    assert_eq!(set_loop_box(&mut s.session, 0, 1), "Loop point: Step");
    assert_eq!(row_len(&s.session, 0), 6, "the last used step");
    set_loop_box(&mut s.session, 0, 2);
    assert_eq!((loop_box_text(&s.session, 0).as_str(), row_len(&s.session, 0)), ("Beat", 8));
    set_loop_box(&mut s.session, 0, 9);
    assert_eq!((loop_box_text(&s.session, 0).as_str(), row_len(&s.session, 0)), ("Bar", 16), "past the last: Bar");
    set_loop_box(&mut s.session, 0, 2);

    // Playback repeats the first beat-rounded 8 steps over the pattern.
    let steps = |p: &Project| {
        p.pattern(n).unwrap().notes.iter().filter(|x| x.channel == ch).map(|x| x.position / ps).collect::<Vec<_>>()
    };
    assert_eq!(steps(&play_project(s)), [0, 5, 8, 13]);
    // Saved as the loop point, as FL 24.1.1 writes it.
    assert!(
        s.session.project.pattern(n).unwrap().loops.contains(&(ch, model::Pattern::LOOP_BEAT)),
        "{:?}",
        s.session.project.pattern(n).unwrap().loops
    );
    // Burned: written into the pattern, the loop point gone.
    s.rack.sel = BTreeSet::from([0]);
    run(&mut app, RCmd::Burn(false));
    let s = &app.state;
    assert_eq!(steps(&s.session.project), [0, 5, 8, 13]);
    assert!(loop_units(&s.session).is_empty());
    assert_eq!(loop_box_text(&s.session, 0), "···");
}

/// Ctrl+C / Ctrl+X / Ctrl+V with the rack in front (§11, §20): copy takes the selected channels' steps, a row each;
/// paste puts the first row into the first selected channel and the next rows into the rows below it, whatever else
/// is selected; cut copies and clears. Each change is one undo step.
#[test]
fn clipboard_keys_copy_cut_and_paste_steps() {
    use crate::keys::Key;
    let mut app = App::new(None);
    app.state.z = vec![Win::ChannelRack];
    assert!(app.state.session.project.channels.len() >= 5);
    for r in 0..5 {
        set_row_notes(&mut app.state.session, r, Vec::new());
    }
    let ps = per_step(&app.state.session);
    set_step(&mut app.state, 0, 0, true);
    set_step(&mut app.state, 0, 4, true);
    set_step(&mut app.state, 1, 2, true);
    let steps =
        |app: &App, r: usize| row_notes(&app.state.session, r).iter().map(|n| n.position / ps).collect::<Vec<_>>();
    let key = |app: &mut App, k: &str| app.key(&Key::Character(k.into()), true, false);
    app.state.rack.sel = BTreeSet::from([0, 1]);
    key(&mut app, "c");
    assert_eq!(steps(&app, 0), [0, 4], "copy leaves the steps");
    app.state.rack.sel = BTreeSet::from([2, 4]);
    key(&mut app, "v");
    assert_eq!((steps(&app, 2), steps(&app, 3), steps(&app, 4)), (vec![0, 4], vec![2], vec![]), "rows 2 and 3");
    key(&mut app, "z");
    assert!(steps(&app, 2).is_empty() && steps(&app, 3).is_empty(), "one undo step");
    app.state.rack.sel = BTreeSet::from([1]);
    key(&mut app, "x");
    assert!(steps(&app, 1).is_empty(), "cut clears");
    app.state.rack.sel = BTreeSet::from([4]);
    key(&mut app, "v");
    assert_eq!(steps(&app, 4), [2], "and pastes elsewhere");
}

/// 1..9, 0 mute channels 1..10 and Ctrl + a digit solos one (§10); with the typing keyboard on, the plain digits play
/// notes and Ctrl + a digit still solos.
#[test]
fn digit_keys_mute_and_solo_with_the_typing_keyboard() {
    use crate::keys::{Key, KeyCode};
    let mut app = App::new(None);
    app.state.z = vec![Win::ChannelRack];
    assert!(app.state.session.project.channels.len() >= 3);
    // One key press the way main.rs delivers it.
    let press = |app: &mut App, code: KeyCode, d: &str, ctrl: bool| {
        if !app.typing_key(code, true, ctrl, false) {
            app.key(&Key::Character(d.into()), ctrl, false);
        }
        app.typing_key(code, false, ctrl, false);
    };
    let on = |app: &App| app.state.session.project.channels.iter().map(|c| c.enabled).collect::<Vec<_>>();
    if app.typing_on() {
        app.toggle_typing();
    }
    assert!(on(&app).iter().all(|&e| e));
    press(&mut app, KeyCode::Digit2, "2", false);
    assert!(!on(&app)[1], "typing keyboard off: 2 mutes channel 2");
    press(&mut app, KeyCode::Digit2, "2", false);
    assert!(on(&app)[1], "and unmutes it");

    app.toggle_typing();
    assert!(app.typing_on());
    press(&mut app, KeyCode::Digit2, "2", false);
    assert!(on(&app)[1], "typing keyboard on: 2 plays a note");
    press(&mut app, KeyCode::Digit3, "3", true);
    assert_eq!(
        on(&app).iter().filter(|&&e| e).count(),
        1,
        "typing keyboard on: Ctrl+3 solos channel 3: {:?}",
        on(&app)
    );
    assert!(on(&app)[2]);
}

/// "Select first channel with notes when the pattern changes" (spec: ui/settings-choices.md "Miscellaneous"): on,
/// switching pattern selects (only) the lowest-numbered channel with notes or steps in it; a pattern without any
/// leaves the selection alone. Off: the selection stays.
#[test]
fn select_first_channel_with_notes_when_the_pattern_changes() {
    use crate::prefs::{set_check, SELECT_FIRST_CHANNEL};
    for on in [false, true] {
        set_check(&SELECT_FIRST_CHANNEL, on);
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
        // Pattern 2: steps on channels 4 and 2 (indices 3 and 1); pattern 3 has none.
        let notes = vec![Note::step(3, 0), Note::step(1, 96)];
        app.state.session.project.project_mut_for_test().patterns.push(model::Pattern { number: 2, notes, ..Default::default() });
        app.state.session.project.project_mut_for_test().patterns.push(model::Pattern { number: 3, ..Default::default() });
        let select = |app: &mut App, r: usize| {
            app.state.rack.select_only(r);
            app.state.selected_channel = r;
        };
        let selection =
            |app: &App| (app.state.rack.sel.iter().copied().collect::<Vec<_>>(), app.state.selected_channel);
        select(&mut app, 4);
        app.tick();
        app.state.set_pattern(2);
        app.tick();
        assert_eq!(selection(&app), if on { (vec![1], 1) } else { (vec![4], 4) }, "check {on}");
        select(&mut app, 4);
        app.state.set_pattern(3);
        app.tick();
        assert_eq!(selection(&app), (vec![4], 4), "no notes: the selection stays (check {on})");
        // The frame's damage brings it up to date too (an input's paint can come before the tick).
        app.state.set_pattern(2);
        let _ = app.take_damage();
        assert_eq!(selection(&app).1, if on { 1 } else { 4 }, "before the frame (check {on})");
    }
    set_check(&SELECT_FIRST_CHANNEL, false);
}

/// "Right button clears steps", off as found (spec: ui/settings-choices.md "Input: Click-and-hold
/// and both mouse buttons (2026-10-16)", the table's Off column): a left or a right click toggles the step; a left
/// drag sets each step it crosses on, a right drag sets each one off.
#[test]
fn step_buttons_with_both_mouse_buttons_off() {
    use crate::prefs::{check, BOTH_MOUSE_BUTTONS};
    let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    assert!(!check(&BOTH_MOUSE_BUTTONS), "off by default");
    for (right, start, want, row) in [
        (false, vec![], vec![2], "left click on an off step: on"),
        (false, vec![2], vec![], "left click on an on step: off"),
        (true, vec![2], vec![], "right click on an on step: off"),
        (true, vec![], vec![2], "right click on an off step: on"),
    ] {
        let mut app = step_app(&mut c, &start);
        press(&mut app, right, 2, 2);
        assert_eq!(steps(&app), want, "{row}");
        assert_eq!(app.state.selected_channel, 0, "{row}: the row is selected");
    }
    // Drags, from an off and from an on step: left sets every step crossed, right clears them.
    let mut app = step_app(&mut c, &[5, 9]);
    press(&mut app, false, 3, 7);
    assert_eq!(steps(&app), vec![3, 4, 5, 6, 7, 9], "left drag along the row");
    let mut app = step_app(&mut c, &[2, 3, 5, 6, 7, 9]);
    press(&mut app, true, 2, 6);
    assert_eq!(steps(&app), vec![7, 9], "right drag along the row");
    let mut app = step_app(&mut c, &[4, 9]);
    press(&mut app, false, 4, 6);
    assert_eq!(steps(&app), vec![4, 5, 6, 9], "left drag from an on step");
    let mut app = step_app(&mut c, &[9]);
    press(&mut app, true, 4, 6);
    assert_eq!(steps(&app), vec![9], "right drag from an off step");
}

/// The check on (spec, as above, the On column): the left button only sets a step, the right one only clears it;
/// drags as with it off (the spec's choice for Haze).
#[test]
fn step_buttons_with_both_mouse_buttons_on() {
    use crate::prefs::{set_check, BOTH_MOUSE_BUTTONS};
    let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    set_check(&BOTH_MOUSE_BUTTONS, true);
    for (right, start, want, row) in [
        (false, vec![], vec![2], "left click on an off step: on"),
        (false, vec![2], vec![2], "left click on an on step: stays on"),
        (true, vec![2], vec![], "right click on an on step: off"),
        (true, vec![], vec![], "right click on an off step: stays off"),
    ] {
        let mut app = step_app(&mut c, &start);
        press(&mut app, right, 2, 2);
        assert_eq!(steps(&app), want, "{row}");
    }
    let mut app = step_app(&mut c, &[5, 9]);
    press(&mut app, false, 3, 7);
    assert_eq!(steps(&app), vec![3, 4, 5, 6, 7, 9], "left drag along the row");
    let mut app = step_app(&mut c, &[2, 3, 5, 6, 7, 9]);
    press(&mut app, true, 2, 6);
    assert_eq!(steps(&app), vec![7, 9], "right drag along the row");
    // Back the other way: a drag to the left covers the same steps.
    let mut app = step_app(&mut c, &[]);
    press(&mut app, false, 7, 4);
    assert_eq!(steps(&app), vec![4, 5, 6, 7], "left drag leftwards");
    set_check(&BOTH_MOUSE_BUTTONS, false);
}

/// TOOLS > Set keyboard focus of all plugins to ▸: Enabled / Disabled set the editors' keyboard switch, the current
/// one dotted; greyed where editors' keys cannot be held back (spec: ui/channel-switches.md §6).
#[test]
fn keyboard_focus_of_all_plugins() {
    let marks = || key_focus_items().iter().map(|i| (i.label.to_string(), i.enabled, i.mark)).collect::<Vec<_>>();
    #[cfg(any(windows, target_os = "macos"))]
    {
        let mut app = crate::app::App::new(None);
        assert_eq!(
            marks(),
            [("Enabled".into(), true, Mark::Radio(true)), ("Disabled".into(), true, Mark::Radio(false))]
        );
        assert_eq!(key_focus_items()[1].cmd, Cmd::Rack(RCmd::EditorKeys(false)));
        run(&mut app, RCmd::EditorKeys(false));
        assert!(!crate::plugin_window::editor_keys());
        assert_eq!(marks()[1].2, Mark::Radio(true));
        run(&mut app, RCmd::EditorKeys(true));
        assert!(crate::plugin_window::editor_keys());
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    assert!(marks().iter().all(|m| !m.1));
}

/// Receive notes from ▸ Computer keyboard (§18, measured on the original 2026-10-30): the locked channel takes the
/// typing keyboard's notes whichever channel is focused, the focused one no longer does, the hint names the lock,
/// and the lock follows the channel when the rows move.
#[test]
fn computer_keyboard_lock_takes_the_typing_notes() {
    use crate::keys::KeyCode;
    let mut app = lock_app();
    let unlocked = receive(&app, 1);
    assert_eq!(unlocked[0], ("Unlock".to_string(), false, Mark::None), "nothing to unlock yet");
    assert_eq!(unlocked[1], ("Computer keyboard".to_string(), true, Mark::Check(true)), "notes follow the focus");
    run(&mut app, RCmd::ReceiveFrom(1, NoteSrc::Typing));
    assert_eq!(receive(&app, 1)[1].2, Mark::Check(true));
    assert_eq!(receive(&app, 0)[1].2, Mark::Check(false), "the focused channel no longer gets them");
    assert!(app.typing_key(KeyCode::KeyZ, true, false, false));
    let index = |app: &App, r: usize| app.state.session.project.channels[r].index;
    assert_eq!(app.state.piano.typed, [(index(&app, 1), 48)], "the note plays the locked channel");
    let name =
        app.state.session.project.channels[1].name.clone().unwrap_or_else(|| format!("Channel {}", index(&app, 1) + 1));
    assert_eq!(app.state.message.as_deref(), Some(format!("{name} (locked to computer keyboard)").as_str()));
    app.typing_key(KeyCode::KeyZ, false, false, false);
    assert!(app.state.piano.typed.is_empty());

    app.state.rack.select_only(1);
    run(&mut app, RCmd::MoveSel(1));
    assert_eq!(app.state.rack.note_lock[NoteSrc::Typing as usize], Some(2), "the lock moves with its channel");
    app.typing_key(KeyCode::KeyX, true, false, false);
    assert_eq!(app.state.piano.typed, [(index(&app, 2), 50)]);
}

/// Receive notes from ▸ Touch controller (§18; Haze's entry where the original has a Touch Keyboard ▸
/// submenu): the controller's pads play the locked channel, and locking ends a note it holds.
#[test]
fn touch_controller_lock_takes_the_touch_notes() {
    let mut app = lock_app();
    app.touch_hold(Some(60));
    assert_eq!(app.state.touch.held, Some((60, 0)), "the focused channel plays");
    run(&mut app, RCmd::ReceiveFrom(2, NoteSrc::Touch));
    assert_eq!(app.state.touch.held, None, "the held note ends");
    assert_eq!(receive(&app, 2)[2], ("Touch controller".to_string(), true, Mark::Check(true)));
    assert_eq!(receive(&app, 2)[1].2, Mark::Check(true), "the computer keyboard still follows the focus");
    app.touch_hold(Some(62));
    assert_eq!(app.state.touch.held, Some((62, 2)), "the locked channel plays");
    app.touch_hold(None);
}

/// Receive notes from ▸ Unlock (§18, measured on the original 2026-10-30): enabled only on a locked channel; it ends
/// that channel's locks, and the sources play the focused channel again. A deleted channel's lock ends too.
#[test]
fn unlock_ends_the_channel_locks() {
    let mut app = lock_app();
    run(&mut app, RCmd::ReceiveFrom(1, NoteSrc::Typing));
    run(&mut app, RCmd::ReceiveFrom(1, NoteSrc::Touch));
    assert_eq!(receive(&app, 1)[0], ("Unlock".to_string(), true, Mark::None));
    assert!(!receive(&app, 2)[0].1, "greyed on a channel without a lock");
    run(&mut app, RCmd::Unlock(1));
    assert_eq!(app.state.rack.note_lock, [None, None]);
    assert_eq!(app.state.rack.note_row(NoteSrc::Typing, 3), 3, "the focused channel plays again");

    run(&mut app, RCmd::ReceiveFrom(2, NoteSrc::Typing));
    app.state.rack.remap(&|r| if r == 2 { None } else { Some(r) });
    assert_eq!(app.state.rack.note_lock[NoteSrc::Typing as usize], None, "removed with its channel");
}
