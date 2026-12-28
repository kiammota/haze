// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// What a save writes into the project from the interface (the tempo, the pattern shown) reaches playback: the
/// engine holds the project as it is after the save (equivalence harness, I'll Be Your Madonna and Electro).
#[test]
fn a_save_hands_what_it_writes_in_to_playback() {
    let file = std::env::temp_dir().join(format!("haze-save-dirty-{}.hz", std::process::id()));
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    (a.state.session.file, a.state.session.path) = (None, None);
    a.state.set_pattern(3);
    a.state.session.dirty = false;
    a.save_to(file.clone());
    assert_eq!(a.state.session.project.current_pattern, Some(3));
    assert!(a.state.session.dirty, "playback gets the project as saved");
    a.state.session.dirty = false;
    a.save_to(file.clone());
    assert!(!a.state.session.dirty, "a save that writes nothing new changes nothing");
    let _ = std::fs::remove_file(file);
}

/// The channel menu's Burn MIDI to ▸ (§18): Current pattern and New pattern on the right-clicked channel, enabled on
/// a channel that plays notes and greyed on an automation clip's; New pattern burns into the next empty pattern.
#[test]
fn channel_menu_burn_midi() {
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::default();
    let burn = |app: &App, r: usize| {
        let m = channel_menu(&app.state, r, 0.0, 0.0);
        let sub = m.items.iter().find(|i| i.label == "Burn MIDI to").map(|i| i.children.clone()).unwrap();
        sub.iter().map(|i| (i.label.to_string(), i.enabled, i.cmd.clone())).collect::<Vec<_>>()
    };
    let row = |new: bool| Cmd::Rack(RCmd::BurnMidi(1, new));
    assert_eq!(
        burn(&app, 1),
        [("Current pattern".to_string(), true, row(false)), ("New pattern".to_string(), true, row(true))]
    );
    let knob = crate::knobs::KnobId::ChanVol(0);
    let (tgt, name, v) = app.automation_target(&crate::app::Action::Knob(knob)).unwrap();
    crate::playlist::run(&mut app, Cmd::CreateAutomation(tgt, name, v));
    let auto = app.state.session.project.channels.len() - 1;
    assert!(burn(&app, auto).iter().all(|(_, on, _)| !on), "greyed on an automation clip's channel");

    // Burn a two-echo row of channel 1's step into a new pattern.
    let cur = app.state.pattern().max(1);
    app.state.set_pattern(cur);
    let ch = app.state.session.project.channels[1].index;
    crate::edit::patterns::pat_mut(&mut app.state.session, cur).notes.push(model::Note::step(ch, 0));
    let e = &mut app.state.session.project.project_mut_for_test().channels[1].misc.echo;
    (e.feed, e.echoes, e.time) = (0.25, 2, 48.0 / 384.0);
    let Cmd::Rack(c) = burn(&app, 1)[1].2.clone() else { panic!() };
    run(&mut app, c);
    assert_ne!(app.state.pattern(), cur);
    let p = app.state.session.project.pattern(app.state.pattern()).unwrap();
    assert_eq!(p.notes.iter().map(|n| (n.channel, n.position)).collect::<Vec<_>>(), [(ch, 0), (ch, 24), (ch, 48)]);
}

/// Channel button width ▸ Custom opens a box for the percent: the width takes it, clamped to the dots' range, and
/// Custom shows it with its radio; text that is not a number leaves it.
#[test]
fn custom_channel_button_width() {
    let mut app = App::new(None);
    let custom = |app: &App| {
        let m = options_menu(&app.state, 0.0, 0.0);
        let w = m.items.iter().find(|i| i.label == "Channel button width").unwrap();
        w.children
            .iter()
            .find(|i| i.label.starts_with("Custom"))
            .map(|i| (i.label.to_string(), i.enabled, i.mark))
            .unwrap()
    };
    assert_eq!(custom(&app), ("Custom".to_string(), true, Mark::Radio(false)));
    let typed = |app: &mut App, text: &str| {
        run(app, RCmd::NameWidthBox);
        let b = app.state.pat_ui.name_box.as_mut().expect("the box opens");
        assert_eq!(b.target, crate::patterns::BoxTarget::Rack(RBox::NameWidth));
        b.text = text.into();
        crate::patterns::accept(&mut app.state);
    };
    let w = app.state.wins[3].rect.w;
    typed(&mut app, "250%");
    assert_eq!(app.state.rack.name_pct, 250);
    assert_eq!(custom(&app), ("Custom (250%)".to_string(), true, Mark::Radio(true)));
    assert!(app.state.wins[3].rect.w > w, "the window widens with the buttons");
    typed(&mut app, "abc");
    assert_eq!(app.state.rack.name_pct, 250);
    typed(&mut app, "1000");
    assert_eq!(app.state.rack.name_pct, NAME_PCT_MAX);
    typed(&mut app, "10");
    assert_eq!(app.state.rack.name_pct, NAME_PCT_MIN);
}

/// Auto switch display filter: a newly selected channel the filter hides switches the filter to its group (else
/// Unsorted); a filter picked by hand stays while the selected channel does not change; unticked, nothing switches.
#[test]
fn auto_switch_display_filter() {
    let mut app = App::new(None);
    let s = &mut app.state;
    set_groups(
        &mut s.session,
        &[
            Group { name: "Drums".into(), members: BTreeSet::from([0, 1]) },
            Group { name: "Keys".into(), members: BTreeSet::from([2]) },
        ],
        None,
    );
    set_filter(&mut s.session, Filter::Group(0));
    s.selected_channel = 2;
    assert!(!filter_tick(s), "unticked");
    assert_eq!(crate::rack::filter(&s.session.project), Filter::Group(0));
    s.rack.opts.insert(AUTO_FILTER);
    s.selected_channel = 0;
    assert!(!filter_tick(s), "shown already");
    s.selected_channel = 2;
    assert!(filter_tick(s));
    assert_eq!(crate::rack::filter(&s.session.project), Filter::Group(1));
    set_filter(&mut s.session, Filter::Group(0));
    assert!(!filter_tick(s), "the hand-picked filter stays");
    s.selected_channel = 3;
    assert!(filter_tick(s));
    assert_eq!(crate::rack::filter(&s.session.project), Filter::Unsorted);
}

/// Focus selected channel on playback: on a start and on a stop the highest selected channel scrolls into view;
/// unticked, or with no change of the playback state, nothing scrolls.
#[test]
fn focus_selected_channel_on_playback() {
    let mut app = App::new(None);
    let s = &mut app.state;
    let last = s.session.project.channels.len() - 1;
    assert!(last >= 3);
    s.wins[3].rect.h = crate::views::rack::MIN_H;
    s.rack.sel = BTreeSet::from([last]);
    assert!(!focus_tick(s, true), "unticked");
    assert_eq!(s.rack_scroll, 0.0);
    s.rack.opts.insert(FOCUS_ON_PLAY);
    assert!(!focus_tick(s, true), "still playing");
    assert!(focus_tick(s, false), "stop");
    assert!(s.rack_scroll > 0.0);
    s.rack.sel = BTreeSet::from([0, last]);
    assert!(focus_tick(s, true), "start: the highest selected one");
    assert_eq!(s.rack_scroll, 0.0);
}

/// Options ▸ Set swing mix for selected, Create layer with selected channels and Color selected ▸ All... act on the
/// selected channels (§17); the menu greys them with nothing selected.
#[test]
fn options_swing_mix_layer_and_color_for_selected() {
    let mut app = App::new(None);
    assert!(app.state.session.project.channels.len() >= 4);
    let swing = |app: &App| app.state.session.project.channels.iter().take(4).map(|c| c.misc.swing).collect::<Vec<_>>();
    let enabled = |app: &App, label: &str| {
        let m = options_menu(&app.state, 0.0, 0.0);
        let find = |items: &[PItem]| items.iter().find(|i| i.label == label).map(|i| i.enabled);
        find(&m.items).or_else(|| m.items.iter().find_map(|i| find(&i.children)))
    };
    app.state.rack.sel.clear();
    assert_eq!(enabled(&app, "Create layer with selected channels"), Some(false));
    assert_eq!(enabled(&app, "50%"), Some(false));
    app.state.rack.sel = BTreeSet::from([0, 2]);
    assert_eq!(
        (enabled(&app, "Create layer with selected channels"), enabled(&app, "Custom..."), enabled(&app, "All...")),
        (Some(true), Some(true), Some(true))
    );

    assert_eq!(run(&mut app, RCmd::SwingSel(Some(50))).as_deref(), Some("Swing mix 50% for 2 channel(s)"));
    assert_eq!(swing(&app), [0.5, 1.0, 0.5, 1.0]);
    crate::history_ui::undo(&mut app.state);
    assert_eq!(swing(&app), [1.0; 4], "one undo step");
    run(&mut app, RCmd::SwingSel(None));
    assert_eq!(
        app.state.pat_ui.name_box.as_ref().map(|b| (b.target, b.text.clone())),
        Some((crate::patterns::BoxTarget::Rack(RBox::SwingMix), "100".into()))
    );
    app.state.pat_ui.name_box.as_mut().unwrap().text = "25".into();
    crate::patterns::accept(&mut app.state);
    assert_eq!(swing(&app), [0.25, 1.0, 0.25, 1.0]);

    run(&mut app, RCmd::ColorAll);
    assert!(app.state.pat_ui.name_box.as_ref().is_some_and(|b| b.palette));
    crate::patterns::set_color(&mut app.state, 3);
    let c = |r: usize| app.state.session.project.channels[r].color;
    assert!(
        c(0).is_some() && c(0) == c(2) && c(1) != c(0) && app.state.pat_ui.name_box.is_none(),
        "both selected, the box closes"
    );

    // Truncate swing notes for the selection; Turn off clears it.
    assert_eq!(run(&mut app, RCmd::TruncSel(true)).as_deref(), Some("Truncate swing notes on for 2 channel(s)"));
    let trunc = |app: &App| {
        app.state.session.project.channels.iter().take(3).map(|c| c.misc.truncate_swing).collect::<Vec<_>>()
    };
    assert_eq!(trunc(&app), [true, false, true]);
    run(&mut app, RCmd::TruncSel(false));
    assert_eq!(trunc(&app), [false; 3]);

    // Chokes itself: the lowest group no channel uses, as both words; again: none (§18, measured on the original).
    for c in app.state.session.project.project_mut_for_test().channels.iter_mut() {
        (c.misc.cut, c.misc.cut_by) = (0, 0);
    }
    app.state.session.project.project_mut_for_test().channels[3].misc.cut_by = 1;
    let cut = |app: &App, r: usize| {
        (app.state.session.project.channels[r].misc.cut, app.state.session.project.channels[r].misc.cut_by)
    };
    run(&mut app, RCmd::CutItself(0));
    run(&mut app, RCmd::CutItself(1));
    assert_eq!((cut(&app, 0), cut(&app, 1)), ((2, 2), (3, 3)));
    let ticked = |app: &App, r: usize| {
        channel_menu(&app.state, r, 0.0, 0.0)
            .items
            .iter()
            .find(|i| i.label == "Chokes itself")
            .map(|i| (i.enabled, i.mark))
    };
    assert_eq!(ticked(&app, 0), Some((true, Mark::Check(true))));
    run(&mut app, RCmd::CutItself(0));
    assert_eq!(cut(&app, 0), (0, 0));
    assert_eq!(ticked(&app, 0), Some((true, Mark::Check(false))));
    run(&mut app, RCmd::CutItself(2));
    assert_eq!(cut(&app, 2), (2, 2), "the freed group is taken again");
    crate::history_ui::undo(&mut app.state);
    assert_eq!(cut(&app, 2), (0, 0), "one undo step");

    let n = app.state.session.project.channels.len();
    let kids = vec![app.state.session.project.channels[0].index, app.state.session.project.channels[2].index];
    run(&mut app, RCmd::LayerSel);
    let l = app.state.session.project.channels.last().unwrap();
    assert_eq!(
        (app.state.session.project.channels.len(), l.kind, l.layer_children.clone()),
        (n + 1, model::ChannelKind::Layer, kids)
    );
}

/// Deleting a channel keeps the tempo's control points (channel 0x4000), which belong to no channel.
#[test]
fn restructuring_keeps_tempo_points() {
    let mut p = crate::projects::test_project();
    let tempo = model::ControlPoint::new(96, 0x4000, 5, 140_000);
    p.patterns[0].controls = vec![model::ControlPoint::new(0, 1, model::ControlPoint::VOLUME, 6400), tempo];
    remap_project(&mut p, &[Some(0), None, Some(1), Some(2), Some(3)]);
    assert_eq!(p.patterns[0].controls, [tempo]);
}

/// The playlist's Draw source and its clip brush, an audio or automation channel's, follow it when it moves
/// and go when it is deleted.
#[test]
fn the_draw_source_follows_its_channel() {
    let mut app = App::new(None);
    assert!(app.state.session.project.channels.len() >= 3);
    app.state.playlist.source = Some(ClipSource::Channel(2));
    app.state.playlist.brush = Some(model::Clip::new(0, 96, 0, ClipSource::Channel(2)));
    app.state.rack.select_only(2);
    move_selected(&mut app, -1);
    let brush = |s: &State| s.playlist.brush.map(|c| (c.source, c.length));
    let s = &app.state;
    assert_eq!((s.playlist.source, brush(s)), (Some(ClipSource::Channel(1)), Some((ClipSource::Channel(1), 96))));
    delete_step(&mut app, &[1]);
    let s = &app.state;
    assert_eq!((s.playlist.source, brush(s)), (None, None), "the source went with its channel");
}

#[test]
fn restructuring_keeps_notes_with_their_channel() {
    let mut app = App::new(None);
    let n = app.state.session.project.channels.len();
    assert!(n >= 3);
    let name = |app: &App, i: usize| app.state.session.project.channels[i].name.clone();
    let (n1, n2) = (name(&app, 1), name(&app, 2));
    app.state.session.project.project_mut_for_test().patterns[0].notes = vec![model::Note::step(2, 0)];
    clone_rows(&mut app, &[2]);
    assert_eq!(app.state.session.project.channels.len(), n + 1);
    assert_eq!(
        app.state.session.project.channels[3].rack.origin, app.state.session.project.channels[2].rack.origin,
        "a clone keeps its source block"
    );
    app.state.rack.select_only(2);
    move_selected(&mut app, -1);
    assert_eq!(name(&app, 1), n2);
    assert!(
        app.state.session.project.patterns[0].notes.iter().any(|x| x.channel == 1),
        "the note moved with its channel"
    );
    delete_step(&mut app, &[1]);
    assert_eq!(app.state.session.project.channels.len(), n);
    assert_eq!(name(&app, 1), n1);
    assert!(app.state.session.project.patterns[0].notes.iter().all(|x| usize::from(x.channel) < n));
}

/// TOOLS > Select unused channels and Purge unused audio clips (spec: ui/unused-channels.md): unused = no notes in any
/// pattern and no playlist clip; purge takes only the unused audio-clip channels, after the delete confirmation.
#[test]
fn select_unused_and_purge_audio_clips() {
    use crate::views::menus::{item_at, works, PROJECT_MENU};
    use model::Clip;
    use crate::keys::{Key, NamedKey};
    let mut app = App::new(None);
    // Rows: 0 sampler with a note, 1 sampler unused, 2 audio clip with a note only, 3 audio clip with a playlist
    // clip, 4 audio clip unused.
    for r in 2..5 {
        app.state.session.project.project_mut_for_test().channels[r].kind = ChannelKind::AudioClip;
    }
    let idx = |app: &App, r: usize| app.state.session.project.channels[r].index;
    let (i0, i2, i3) = (idx(&app, 0), idx(&app, 2), idx(&app, 3));
    crate::edit::patterns::pat_mut(&mut app.state.session, 2).notes = vec![Note::step(i0, 0), Note::step(i2, 3)];
    crate::edit::playlist::arr_mut(&mut app.state.session).clips.push(Clip::new(0, 384, 0, ClipSource::Channel(i3)));
    let tools = |label: &str| (0..80).find(|&i| item_at(PROJECT_MENU, i).is_some_and(|it| it.label == label)).unwrap();
    for label in ["Select unused instruments", "Remove unused audio clips"] {
        assert!(works(PROJECT_MENU, item_at(PROJECT_MENU, tools(label)).unwrap()), "{label} is not greyed out");
    }

    app.menu_item(PROJECT_MENU, tools("Select unused instruments"));
    assert_eq!(app.state.rack.sel, BTreeSet::from([1, 4]));
    assert_eq!(app.state.message.as_deref(), Some("2 unused channel(s) selected"));

    // Purge asks first (no undo for channels yet); Cancel keeps everything.
    let names = |app: &App| {
        app.state.session.project.channels.iter().map(|c| c.name.clone().unwrap_or_default()).collect::<Vec<_>>()
    };
    let before = names(&app);
    app.menu_item(PROJECT_MENU, tools("Remove unused audio clips"));
    assert_eq!(app.state.rack.pending_delete, Some(vec![4]));
    assert!(app.state.rack.purging && app.state.pat_ui.confirm);
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert_eq!(names(&app), before);
    // Ok deletes only the unused audio-clip channel.
    assert_eq!(run(&mut app, RCmd::Purge), None);
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert_eq!(names(&app), before[..4].to_vec());
    assert!(!app.state.pat_ui.confirm);
    // Nothing left to purge: said, not asked.
    assert_eq!(run(&mut app, RCmd::Purge).as_deref(), Some("No unused audio clips"));
    assert!(!app.state.pat_ui.confirm);
    // The usual delete confirmation is worded as before.
    ask_delete(&mut app.state, vec![1]);
    assert!(!app.state.rack.purging);
}

// spec: ui/settings-choices.md "Hints and warnings: Manage messages and Project data size warning (2026-10-16)"
/// The channel delete confirmation has Remember my choice at its bottom left, off each time it opens. Ticked with
/// Cancel nothing goes and "Delete channel" stays on; ticked with Ok the channel goes and the entry turns off.
/// While it is off, Delete... and Purge unused audio clips delete at once with no box (Purge still takes only the
/// unused audio-clip channels).
#[test]
fn delete_channel_remembers_ok_and_skips_the_box_when_off() {
    use crate::app::Action;
    use crate::messages::{on, set, DELETE_CHANNEL};
    use crate::patterns::Hit;
    use model::Clip;
    use ui::Canvas;
    let mut c = Canvas::new(1280, 800, 1.0).expect("create test canvas");
    let press = |app: &mut App, c: &mut Canvas, h: Hit| {
        app.paint(c, None);
        let r = app.hits.iter().rev().find(|x| x.action == Action::Pat(h)).map(|x| x.rect).expect("drawn");
        app.mouse_move(r.cx(), r.cy());
        app.mouse_down();
        app.mouse_up();
    };
    // Channels told apart by name (deleting renumbers their indexes).
    let named = || {
        let mut app = App::new(None);
        for (i, ch) in app.state.session.project.project_mut_for_test().channels.iter_mut().enumerate() {
            ch.name = Some(format!("c{i}"));
        }
        app
    };
    let ids = |app: &App| {
        app.state.session.project.channels.iter().map(|c| c.name.clone().unwrap_or_default()).collect::<Vec<_>>()
    };
    let mut app = named();
    let mut want = ids(&app);
    run(&mut app, RCmd::Delete(1));
    assert!(app.state.pat_ui.confirm && !app.state.pat_ui.remember);
    press(&mut app, &mut c, Hit::ConfirmRemember);
    assert!(app.state.pat_ui.remember);
    press(&mut app, &mut c, Hit::ConfirmCancel);
    assert_eq!((ids(&app), on(&DELETE_CHANNEL), app.state.pat_ui.confirm), (want.clone(), true, false), "Cancel");
    run(&mut app, RCmd::Delete(1));
    assert!(app.state.pat_ui.confirm && !app.state.pat_ui.remember, "Remember my choice is off again");
    press(&mut app, &mut c, Hit::ConfirmRemember);
    press(&mut app, &mut c, Hit::ConfirmOk);
    want.remove(1);
    assert_eq!((ids(&app), on(&DELETE_CHANNEL), app.state.pat_ui.confirm), (want.clone(), false, false), "Ok");
    // Off: as if Ok was pressed.
    assert_eq!(run(&mut app, RCmd::Delete(0)).as_deref(), Some("Deleted the channel"));
    want.remove(0);
    assert_eq!((ids(&app), app.state.pat_ui.confirm), (want, false));

    // Purge: rows 2 to 4 are audio clips, 2 with a note, 3 with a playlist clip, 4 unused.
    let mut app = named();
    for r in 2..5 {
        app.state.session.project.project_mut_for_test().channels[r].kind = ChannelKind::AudioClip;
    }
    let (i2, i3) = (app.state.session.project.channels[2].index, app.state.session.project.channels[3].index);
    crate::edit::patterns::pat_mut(&mut app.state.session, 2).notes = vec![Note::step(i2, 0)];
    crate::edit::playlist::arr_mut(&mut app.state.session).clips.push(Clip::new(0, 384, 0, ClipSource::Channel(i3)));
    let before = ids(&app);
    assert_eq!(run(&mut app, RCmd::Purge).as_deref(), Some("Deleted the channel"));
    assert!(!app.state.pat_ui.confirm && !app.state.rack.purging);
    assert_eq!(ids(&app), before[..4].to_vec());
    set(&DELETE_CHANNEL, true);
}

/// Lock, zip, groups, swing, loop lengths and a restructured rack survive saving into an opened file ("Saving").
#[test]
fn rack_settings_save_and_reopen() {
    let path = std::env::temp_dir().join(format!("os_rack_save_{}.hz", std::process::id()));
    let mut app = App::new(None);
    crate::edit::patterns::pat_mut(&mut app.state.session, 1).notes =
        vec![model::Note::step(2, 0), model::Note::step(0, 1)];
    app.save_to(path.clone());
    app.open_for_test(path.clone());
    let n = app.state.session.project.channels.len();
    let names: Vec<Option<String>> = app.state.session.project.channels.iter().map(|c| c.name.clone()).collect();
    // Clone channel 0, delete channel 1, then set the rack state on the new rows.
    clone_rows(&mut app, &[0]);
    delete_step(&mut app, &[2]);
    let s = &mut app.state;
    s.session.project.project_mut_for_test().swing = Some(64);
    toggle_lock(&mut s.session, 1);
    set_zipped(&mut s.session, &[2].into());
    set_groups(&mut s.session, &[Group { name: "Drums".into(), members: [0, 2].into() }], None);
    set_filter(&mut s.session, Filter::Group(0));
    put_loop(&mut s.session, 0, Some(5));
    set_loop_mode(&mut s.session, true);
    app.save_to(path.clone());
    assert!(app.state.message.as_deref().is_some_and(|m| m.starts_with("Saved")), "{:?}", app.state.message);
    app.open_for_test(path.clone());
    let _ = std::fs::remove_file(&path);
    let s = &app.state;
    let p = &s.session.project;
    assert_eq!(p.channels.len(), n);
    assert_eq!(p.channels[0].name, names[0]);
    assert_eq!(p.channels[2].name, names[2]);
    assert!(p.channels.iter().enumerate().all(|(i, c)| usize::from(c.index) == i));
    assert_eq!(p.swing, Some(64));
    let mut notes: Vec<u16> = p.patterns[0].notes.iter().map(|x| x.channel).collect();
    notes.sort_unstable();
    assert_eq!(notes, vec![0, 2], "the clone has no notes; channel 2 moved back to row 2");
    assert_eq!(locked_rows(p), [1].into());
    assert_eq!(zipped_rows(p), [2].into());
    assert_eq!(crate::rack::groups(&s.session.project).len(), 1);
    assert_eq!(crate::rack::groups(&s.session.project)[0].members, [0, 2].into());
    assert_eq!(crate::rack::filter(&s.session.project), Filter::Group(0));
    assert_eq!(loop_lens(&s.session), [(0, 5)].into());
    assert!(loop_mode(&s.session));
}

#[test]
fn euclid_spreads_hits() {
    let e = euclid(16, 4);
    assert_eq!(e.iter().filter(|&&b| b).count(), 4);
    assert!(e[0] && e[4] && e[8] && e[12]);
    let e = euclid(8, 3);
    assert_eq!(e.iter().filter(|&&b| b).count(), 3);
    assert!(e[0]);
}

#[test]
fn graph_values_round_trip() {
    let mut n = Note::step(0, 96);
    for t in Tab::ALL {
        t.set(&mut n, 0.5, 24);
        assert!((t.get(&n, 24) - 0.5).abs() < 0.08, "{t:?}: {}", t.get(&n, 24));
    }
    assert_eq!(n.position / 24, 4, "time shift stays inside its step");
    assert_eq!(Tab::Vel.text(&Note::step(0, 0), 24), "Velocity 78%");
    assert_eq!(key_name(60), "C5");
}

/// "Restore previous state after solo" (spec: ui/settings-choices.md "Miscellaneous"), as measured in the channel
/// rack, the playlist and the mixer: mute B, solo A (the second time moving the solo on to C), unsolo. Off:
/// everything on; on: the states from before the first solo (B muted). A locked channel keeps its state.
#[test]
fn restore_previous_state_after_solo() {
    use crate::prefs::{set_check, RESTORE_AFTER_SOLO};
    for on in [false, true] {
        set_check(&RESTORE_AFTER_SOLO, on);
        for moved in [false, true] {
            let what =
                format!("check {}, solo {}", if on { "on" } else { "off" }, if moved { "moved" } else { "kept" });
            let (a, b, c) = (0, 1, 2);
            let want = |i: usize| !(on && i == b);
            let mut app = App::new(None);
            app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
            let s = &mut app.state;

            // Channel rack (Ctrl+click on the LEDs); channel 5 is locked and muted.
            toggle_mute(s, b);
            toggle_mute(s, 4);
            toggle_lock(&mut s.session, 4);
            solo(s, a);
            assert!(
                s.session.project.channels.iter().enumerate().all(|(i, ch)| ch.enabled == (i == a)),
                "rack solo, {what}"
            );
            if moved {
                solo(s, c);
                assert!(
                    s.session.project.channels.iter().enumerate().all(|(i, ch)| ch.enabled == (i == c)),
                    "rack solo moved, {what}"
                );
            }
            solo(s, if moved { c } else { a });
            let got: Vec<bool> = s.session.project.channels.iter().map(|ch| ch.enabled).collect();
            assert_eq!(got, (0..5).map(|i| i != 4 && want(i)).collect::<Vec<_>>(), "rack, {what}");

            // Playlist tracks.
            let tracks = |s: &mut State| {
                crate::edit::playlist::arr_mut(&mut s.session).tracks.iter().map(|t| t.enabled).collect::<Vec<bool>>()
            };
            crate::playlist::toggle_track(s, b as u16);
            crate::playlist::toggle_solo(s, a as u16);
            if moved {
                crate::playlist::toggle_solo(s, c as u16);
                assert!(tracks(s).iter().enumerate().all(|(i, &on)| on == (i == c)), "playlist solo moved, {what}");
            }
            crate::playlist::toggle_solo(s, if moved { c } else { a } as u16);
            assert!(tracks(s).iter().enumerate().all(|(i, &on)| on == want(i)), "playlist, {what}");

            // Mixer inserts (right-click on the LEDs): inserts 1, 2 and 3 are A, B and C.
            crate::edit::mixer::track_mut(&mut s.session, 2).expect("insert 2").enabled = false;
            crate::mixer::solo(s, 1);
            if moved {
                crate::mixer::solo(s, 3);
                assert!(
                    s.session.project.mixer.iter().all(|m| m.enabled == matches!(m.index, 0 | 3)),
                    "mixer solo moved, {what}"
                );
            }
            crate::mixer::solo(s, if moved { 3 } else { 1 });
            assert!(s.session.project.mixer.iter().all(|m| m.enabled == (!on || m.index != 2)), "mixer, {what}");
        }
    }
    set_check(&RESTORE_AFTER_SOLO, false);
}

/// A plain click on a playlist track's LED during a solo unmutes only that track: the soloed track stays on, the
/// others stay muted. ("Restore previous state after solo" is not read on this path; the setting is left alone so
/// as not to race `restore_previous_state_after_solo`.)
#[test]
fn playlist_click_after_solo_unmutes_only_that_track() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    let s = &mut app.state;
    let tracks = |s: &mut State| {
        crate::edit::playlist::arr_mut(&mut s.session).tracks.iter().map(|t| t.enabled).collect::<Vec<bool>>()
    };
    crate::playlist::toggle_solo(s, 0);
    crate::playlist::toggle_track(s, 2);
    let got = tracks(s);
    assert!(got.iter().enumerate().all(|(i, &e)| e == (i == 0 || i == 2)), "{got:?}");
    assert!(s.playlist.solo.is_none(), "the solo is over");
    // Again: only that track is muted again.
    crate::playlist::toggle_track(s, 2);
    let got = tracks(s);
    assert!(got.iter().enumerate().all(|(i, &e)| e == (i == 0)), "again: {got:?}");
}

/// "Auto-collapse empty channels" (spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default template and
/// Startup project"), the measured case: steps on Kick and HiHat in pattern 1 and on Clap in pattern 2. On, each
/// pattern switch unzips the channels with notes or steps in the new pattern and zips the others; an empty pattern
/// unzips them all; zipping by hand holds until the next switch. Off: the zips stay as they are.
#[test]
fn auto_zip_empty_channels() {
    use crate::prefs::{set_check, AUTO_ZIP_EMPTY};
    for on in [false, true] {
        set_check(&AUTO_ZIP_EMPTY, on);
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
        // Rows: 0 Kick, 1 Clap, 2 Hat, 3 Snare, 4 Pluck.
        let pat = |number: u16, notes: Vec<Note>| model::Pattern { number, notes, ..Default::default() };
        app.state.session.project.project_mut_for_test().patterns = vec![
            pat(1, vec![Note::step(0, 0), Note::step(2, 48)]),
            pat(2, vec![Note::step(1, 96)]),
            pat(3, Vec::new()),
        ];
        let zips = |app: &App| zipped_rows(&app.state.session.project).into_iter().collect::<Vec<usize>>();
        set_zipped(&mut app.state.session, &[4].into());
        app.tick();
        assert_eq!(zips(&app), vec![4], "no switch yet, check {on}");
        let switch = |app: &mut App, p: u16| {
            app.state.set_pattern(p);
            app.tick();
            zips(app)
        };
        assert_eq!(switch(&mut app, 2), if on { vec![0, 2, 3, 4] } else { vec![4] }, "pattern 2, check {on}");
        assert_eq!(switch(&mut app, 1), if on { vec![1, 3, 4] } else { vec![4] }, "pattern 1, check {on}");
        // Zipping by hand works between switches.
        let mut rows = zipped_rows(&app.state.session.project);
        rows.insert(0);
        set_zipped(&mut app.state.session, &rows);
        app.tick();
        assert_eq!(zips(&app), if on { vec![0, 1, 3, 4] } else { vec![0, 4] }, "zipped by hand, check {on}");
        // A pattern without notes (as one just made with "+") unzips every channel.
        assert_eq!(switch(&mut app, 3), if on { Vec::new() } else { vec![0, 4] }, "empty pattern, check {on}");
        assert_eq!(switch(&mut app, 9), if on { Vec::new() } else { vec![0, 4] }, "a pattern with no data, check {on}");
    }
    set_check(&AUTO_ZIP_EMPTY, false);
}

/// A sample dropped below the rows makes a channel: the step covers the channel itself. Undone, it goes; redone,
/// it comes back as it was.
#[test]
fn undoing_a_drop_below_the_rows_removes_its_channel() {
    use crate::history::LOAD_SAMPLE;
    use crate::history_ui::ctrl_z;
    use crate::history_ui::ctrl_alt_z;
    let mut app = App::new(None);
    let n = app.state.session.project.channels.len();
    let file = tagged_wav(None, "new-row", 0.5, &[smpl(67), acid(4, 60, 95.0)]);
    app.sample_to_rack(file.to_string_lossy().into_owned(), crate::views::rack::rect(&app.state).bottom() + 40.0);
    assert_eq!(app.state.session.project.channels.len(), n + 1);
    assert_eq!(
        app.state.session.history.entries(&crate::settings_file::store()).last().map(|e| e.1),
        Some(LOAD_SAMPLE)
    );
    let made = app.state.session.project.channels[n].clone();
    assert_eq!((made.name.clone(), made.misc.root), (stem(&file), 67));
    ctrl_z(&mut app.state);
    assert_eq!(app.state.session.project.channels.len(), n, "the channel goes");
    assert!(app.state.selected_channel < n && app.state.rack.sel.iter().all(|&r| r < n));
    ctrl_alt_z(&mut app.state);
    assert_eq!(app.state.session.project.channels.len(), n + 1);
    assert_eq!(app.state.session.project.channels[n], made, "it comes back as it was");
    let _ = std::fs::remove_file(file);
}

/// Restretch all (§17, Ctrl+Alt+R; Haze's design): the audio clips get their lengths at the tempo at once,
/// and the hint counts the channels the tempo stretches; with none it says so.
#[test]
fn restretch_all_fits_the_clips_at_once() {
    use crate::playlist as pl;
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    app.state.session.project.project_mut_for_test().ppq = 96;
    app.state.set_tempo(130.0);
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    let enabled = |app: &App| {
        options_menu(&app.state, 0.0, 0.0).items.iter().find(|i| i.label == "Restretch all").map(|i| (i.enabled, i.key))
    };
    assert_eq!(enabled(&app), Some((true, "Ctrl+Alt+R")));
    assert_eq!(run(&mut app, RCmd::Restretch).as_deref(), Some("No stretched channels to restretch"));
    let wav = std::env::temp_dir().join(format!("os-rack-restretch-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 44100, &vec![0.25; 2 * 282240]).unwrap();
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).expect("audio clip added");
    let src = model::ClipSource::Channel(app.state.session.project.channels.last().unwrap().index);
    let len = |app: &App| pl::clips(&app.state.session).iter().find(|c| c.source == src).map(|c| c.length);
    // 6.4 s at 130 BPM, PPQ 96 (ui/playlist.md §9c); at 120 BPM 1229 ticks.
    pl::fit_audio(&mut app.state.session);
    assert_eq!(len(&app), Some(1331));
    app.state.set_tempo(120.0);
    assert_eq!(run(&mut app, RCmd::Restretch).as_deref(), Some("Restretched 1 channel to 120 BPM"));
    assert_eq!(len(&app), Some(1229), "fitted at once");
    app.state.set_tempo(122.5);
    assert_eq!(run(&mut app, RCmd::Restretch).as_deref(), Some("Restretched 1 channel to 122.5 BPM"));
    let _ = std::fs::remove_file(&wav);
}
