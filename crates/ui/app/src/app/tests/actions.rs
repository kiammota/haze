// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Shift+G groups the selected notes, Alt+G ungroups them (spec: ui/piano-note-groups.md Â§1).
#[test]
fn shift_g_groups_and_alt_g_ungroups() {
    use crate::keys::Key;
    let (mut app, _c) = piano_with_note(100);
    let mut other = piano::notes(&app.state.session)[0];
    other.key += 4;
    piano::pattern_mut(&mut app.state.session).notes.push(other);
    let ch = piano::channel(&app.state).unwrap();
    app.state.piano.select(app.state.pattern(), ch, vec![0, 1]);
    app.shift = true;
    app.key(&Key::Character("G".into()), false, false);
    app.shift = false;
    let groups = |app: &App| {
        piano::notes(&app.state.session)
            .iter()
            .map(|n| n.unk14)
            .collect::<Vec<_>>()
    };
    assert_eq!(groups(&app), [1, 1]);
    app.key(&Key::Character("g".into()), false, true);
    assert_eq!(groups(&app), [0, 0]);
    assert!(crate::enable_groups::on(), "Alt+G is not Shift+Alt+G");
}

/// Ctrl+H is TOOLS > Stop sound, the key its menu entry shows; Shift+Ctrl+H stays Realign.
#[test]
fn ctrl_h_stops_the_sound() {
    use crate::keys::Key;
    let mut app = App::new(None);
    app.state.message = None;
    app.key(&Key::Character("h".into()), true, false);
    assert_eq!(app.state.message.as_deref(), Some("Sound stopped"));
    assert!(!app.state.session.transport.playing());
}

/// Shift+4 and Shift+5 go by the number row's key: a Turkish layout's Shift+4 types "+" and is still Shift+4.
/// Without the key (a synthesized key) the US characters stand in.
#[test]
fn shift_digits_go_by_the_key_on_any_layout() {
    use crate::keys::{Key, KeyCode};
    let mut app = App::new(None);
    let plus = Key::Character("+".into());
    app.code = Some(KeyCode::Digit4);
    assert!(app.shift_digit(&plus, 4));
    assert!(!app.shift_digit(&plus, 5));
    app.code = Some(KeyCode::Equal);
    assert!(
        !app.shift_digit(&plus, 4),
        "the US layout's Shift+= is not Shift+4"
    );
    app.code = None;
    assert!(app.shift_digit(&Key::Character("$".into()), 4));
    assert!(app.shift_digit(&Key::Character("%".into()), 5));
    assert!(!app.shift_digit(&plus, 4));
    // In the playlist: a Turkish Shift+4 zooms out far.
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::Playlist];
    app.shift = true;
    app.code = Some(KeyCode::Digit4);
    let pattern = app.state.pattern();
    assert!(crate::playlist::key(&mut app, &plus, false, false));
    assert_eq!(app.state.pattern(), pattern);
}

/// Stop goes back to where playback started: the song position and the piano roll's marker stay where they were
/// put (user report: Space played the song from its beginning); with a time selection, to its start.
#[test]
fn stop_keeps_the_start_position() {
    let mut app = App::new(None);
    app.state.set_song_mode(true);
    app.state.session.song_pos = 768;
    app.act(Action::Stop);
    assert_eq!(app.state.session.song_pos, 768);
    app.state.playlist.range = Some((384, 1152));
    app.act(Action::Stop);
    assert_eq!(
        app.state.session.song_pos, 384,
        "the time selection's start"
    );
    app.state.set_song_mode(false);
    app.state.session.pat_pos = 48;
    app.act(Action::Stop);
    assert_eq!(app.state.session.pat_pos, 48);
}

/// L flips the PAT / SONG switch (FL's key); with the typing keyboard on, L is a note instead.
#[test]
fn l_flips_pat_and_song() {
    use crate::keys::{Key, KeyCode};
    let mut app = App::new(None);
    if app.typing_on() {
        app.toggle_typing();
    }
    let song = app.state.song_mode();
    app.key(&Key::Character("l".into()), false, false);
    assert_eq!(app.state.song_mode(), !song);
    app.key(&Key::Character("L".into()), false, false);
    assert_eq!(app.state.song_mode(), song);
    app.key(&Key::Character("l".into()), true, false);
    assert_eq!(app.state.song_mode(), song, "Ctrl+L is not the switch");
    app.toggle_typing();
    assert!(
        app.typing_key(KeyCode::KeyL, true, false, false),
        "the typing keyboard takes L"
    );
}

/// The piano roll title's target channel (spec: ui/piano-target-channel.md): hint, the channel menu and a pick,
/// the wheel through the channels with notes, right-click for the channel's window.
/// "Enter value..." (spec: ui/type-in-value.md): the knob menu's item opens the value box at the mouse; typed text
/// sets the knob on Enter, Esc leaves it; the box is modal; the mode buttons switch and the accepted mode is kept.
#[test]
fn type_in_value() {
    use crate::knobs::KnobId;
    use crate::playlist::EditTarget;
    use crate::typein::{Target, TiAct};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::ChannelRack];
    frame(&mut app, &mut c, None);
    let typ = |app: &mut App, text: &str| {
        for ch in text.chars() {
            let k = if ch == ' ' {
                Key::Named(NamedKey::Space)
            } else {
                Key::Character(ch.to_string())
            };
            app.key(&k, false, false);
        }
    };
    let enter = |app: &mut App| app.key(&Key::Named(NamedKey::Enter), false, false);
    // Right-click the first row's volume knob, pick "Enter value...".
    let open = |app: &mut App, c: &mut Canvas, k: KnobId| {
        let r = hit_rect(app, &Action::Knob(k));
        app.mouse_move(r.cx(), r.cy());
        app.mouse_down_right();
        app.mouse_up();
        let menu = app.state.playlist.popup.clone().expect("knob menu");
        let i = menu
            .items
            .iter()
            .position(|i| i.label == "Enter value...")
            .expect("item");
        assert!(menu.items[i].enabled);
        app.mouse_move(r.cx() + 40.0, r.cy() + 300.0);
        app.act(Action::PlPopup(i));
        frame(app, c, None);
    };
    let vol = KnobId::ChanVol(0);
    open(&mut app, &mut c, vol);
    let e = app.state.playlist.edit.clone().expect("value box");
    assert_eq!(e.target, EditTarget::TypeIn(Target::Knob(vol), false));
    assert!(e.sel, "the field opens selected");
    assert_eq!(
        e.text,
        crate::typein_ui::text(&app.state, Target::Knob(vol), false)
    );
    assert!(e.text.ends_with("dB"), "{}", e.text);
    // Bottom-right corner 10 px right of / below the mouse (Â§1).
    let (mx, my) = app.mouse;
    assert_eq!(
        (e.at.0 + crate::typein::W, e.at.1 + crate::typein::H),
        (mx + 10.0, my + 10.0)
    );
    assert_eq!(
        crate::typein_ui::caption(&app.state, Target::Knob(vol)),
        "Value for Channel volume"
    );
    // Typing replaces the selected text; Enter sets -6 dB.
    typ(&mut app, "-6 dB");
    assert_eq!(app.state.playlist.edit.as_ref().unwrap().text, "-6 dB");
    enter(&mut app);
    assert!(app.state.playlist.edit.is_none());
    assert!(
        app.state.knob_text(vol).contains("-6.0dB"),
        "{}",
        app.state.knob_text(vol)
    );
    // Esc leaves the value; unreadable text too (OS).
    frame(&mut app, &mut c, None);
    let before = app.state.knob(vol);
    open(&mut app, &mut c, vol);
    typ(&mut app, "-20");
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(app.state.playlist.edit.is_none());
    assert_eq!(app.state.knob(vol), before);
    frame(&mut app, &mut c, None);
    open(&mut app, &mut c, vol);
    typ(&mut app, "abc");
    enter(&mut app);
    assert_eq!(app.state.knob(vol), before);
    // Modal: a click elsewhere keeps the box; the A button switches to normalized, âœ“ accepts and the mode stays.
    frame(&mut app, &mut c, None);
    open(&mut app, &mut c, vol);
    app.mouse_move(5.0, 1000.0);
    app.mouse_down();
    app.mouse_up();
    assert!(app.state.playlist.edit.is_some(), "modal");
    frame(&mut app, &mut c, None);
    let a = hit_rect(&app, &Action::TypeIn(TiAct::Mode(true)));
    click(&mut app, &mut c, a);
    let e = app.state.playlist.edit.clone().unwrap();
    assert_eq!(e.target, EditTarget::TypeIn(Target::Knob(vol), true));
    assert!(e.sel);
    typ(&mut app, "0.5");
    let ok = hit_rect(&app, &Action::TypeIn(TiAct::Accept));
    click(&mut app, &mut c, ok);
    assert!(app.state.playlist.edit.is_none());
    assert!((app.state.knob(vol) - 0.5).abs() < 1e-6);
    assert!(app.state.playlist.typein_norm, "the accepted mode is kept");
    // The pan box then opens in A; switch back to the value mode and type a pan.
    let pan = KnobId::ChanPan(0);
    open(&mut app, &mut c, pan);
    assert_eq!(app.state.playlist.edit.as_ref().unwrap().text, "0.5");
    let v = hit_rect(&app, &Action::TypeIn(TiAct::Mode(false)));
    click(&mut app, &mut c, v);
    assert_eq!(app.state.playlist.edit.as_ref().unwrap().text, "Centered");
    typ(&mut app, "25% left");
    enter(&mut app);
    assert_eq!(app.state.knob_text(pan), "Channel panning: 25% left");
    assert!(!app.state.playlist.typein_norm);
    // âœ— closes.
    frame(&mut app, &mut c, None);
    open(&mut app, &mut c, pan);
    typ(&mut app, "50");
    let x = hit_rect(&app, &Action::TypeIn(TiAct::Close));
    click(&mut app, &mut c, x);
    assert!(app.state.playlist.edit.is_none());
    assert_eq!(app.state.knob_text(pan), "Channel panning: 25% left");
    // Accepting the field as it opened keeps the exact value.
    app.state.set_knob(pan, 0.6234);
    frame(&mut app, &mut c, None);
    open(&mut app, &mut c, pan);
    enter(&mut app);
    assert_eq!(app.state.knob(pan), 0.6234);
}

/// The main toolbar's snap panel (spec: ui/global-snap.md): the combo's menu, right-click and wheel, the magnet
/// and Backspace, and what follows the global snap: the piano roll's and the playlist's Main, Quick quantize.
#[test]
fn global_snap() {
    use crate::piano_tools::NCmd;
    use crate::playlist::{self as pl, Cmd, Mark, Snap};
    use crate::snap::EditorSnap;
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    let ch = piano::channel(&app.state).unwrap();
    piano::pattern_mut(&mut app.state.session)
        .notes
        .retain(|n| n.channel != ch);
    frame(&mut app, &mut c, None);
    let hint = |app: &App, a: Action| {
        app.hits
            .iter()
            .rev()
            .find(|h| h.action == a)
            .map(|h| h.hint.to_string())
            .unwrap()
    };
    let now = |app: &App| app.state.global_snap.now;
    let mine = |app: &App| -> Vec<(u32, u32)> {
        piano::notes(&app.state.session)
            .iter()
            .filter(|n| n.channel == ch)
            .map(|n| (n.position, n.length))
            .collect()
    };
    let put = |app: &mut App, pos: u32, length: u32| {
        let p = piano::pattern_mut(&mut app.state.session);
        p.notes.retain(|n| n.channel != ch);
        p.notes.push(Note {
            length,
            key: 60,
            ..Note::step(ch, pos)
        });
        app.state.piano.clear_selection();
    };
    // A Draw click at tick `t` on C5's empty row; returns where the new note starts (and removes it).
    let place = |app: &mut App, c: &mut Canvas, t: f32| -> u32 {
        frame(app, c, None);
        let g = app.piano_geom().unwrap();
        click(app, c, Rect::new(g.x_of(t), g.y_of(60) + 8.0, 0.0, 0.0));
        frame(app, c, None);
        let p = piano::pattern_mut(&mut app.state.session);
        let i = p
            .notes
            .iter()
            .position(|n| n.channel == ch && n.key == 60)
            .expect("a note was drawn");
        p.notes.remove(i).position
    };
    let backspace = |app: &mut App| app.key(&Key::Named(NamedKey::Backspace), false, false);
    let quantize = |app: &mut App| app.key(&Key::Character("q".into()), true, false);

    // The panel is live: Line by default, the magnet left of the combo, the hints of Â§6.
    let combo = hit_rect(&app, &Action::GlobalSnap);
    let magnet = hit_rect(&app, &Action::GlobalSnapToggle);
    assert_eq!(now(&app), Snap::Line);
    assert!(magnet.right() <= combo.x && magnet.cy() == combo.cy());
    assert_eq!(hint(&app, Action::GlobalSnap), crate::snap::HINT);
    assert_eq!(
        hint(&app, Action::GlobalSnapToggle),
        crate::snap::MAGNET_HINT
    );

    // A click opens the Snap menu under the combo, Line marked (Â§2); Beat is picked from it.
    click(&mut app, &mut c, combo);
    let pop = app
        .state
        .playlist
        .popup
        .take()
        .expect("the Snap menu opens");
    assert_eq!((pop.x, pop.y), (combo.x, combo.bottom()));
    assert_eq!(pop.items.iter().filter(|i| !i.sep).count(), 14);
    assert_eq!(
        (pop.items[0].label.as_ref(), pop.items[0].mark),
        ("Line", Mark::Radio(true))
    );
    assert!(
        pop.items
            .iter()
            .any(|i| i.label == "Beat" && i.cmd == Cmd::GlobalSnap(Snap::Beat))
    );
    assert_eq!(
        pl::run(&mut app, Cmd::GlobalSnap(Snap::Beat)).as_deref(),
        Some("Main snap: Beat")
    );

    // The piano roll's Main follows it: Draw clicks at ticks 40 and 60 land on the nearest beat (Â§3).
    assert_eq!(app.state.piano.snap, EditorSnap::Main);
    assert_eq!(
        (place(&mut app, &mut c, 40.0), place(&mut app, &mut c, 60.0)),
        (0, 96)
    );

    // Quick quantize uses the piano roll's snap: Main reads the global Beat, Step its own unit (Â§3).
    put(&mut app, 40, 48);
    quantize(&mut app);
    assert_eq!(mine(&app), vec![(0, 96)]);
    pl::run(
        &mut app,
        Cmd::Piano(NCmd::Snap(EditorSnap::Grid(Snap::Step))),
    );
    put(&mut app, 40, 48);
    quantize(&mut app);
    assert_eq!(
        mine(&app),
        vec![(48, 48)],
        "the piano roll's Step, not the global Beat"
    );
    pl::run(&mut app, Cmd::Piano(NCmd::Snap(EditorSnap::Main)));

    // The magnet turns snapping off: Main places at the tick, Quick quantize changes nothing (Â§1, Â§6).
    click(&mut app, &mut c, magnet);
    assert_eq!(now(&app), Snap::None);
    assert_eq!(app.state.message.as_deref(), Some("Main snap: (none)"));
    assert_eq!(place(&mut app, &mut c, 43.0), 43);
    put(&mut app, 40, 48);
    quantize(&mut app);
    assert_eq!(mine(&app), vec![(40, 48)]);
    // Backspace with the piano roll focused: back to the last setting; it deletes nothing.
    backspace(&mut app);
    assert_eq!(now(&app), Snap::Beat);
    assert_eq!(mine(&app), vec![(40, 48)]);

    // The wheel over the combo: down to Bar, down again wraps to Line, up goes back to Bar (Â§1).
    frame(&mut app, &mut c, None);
    app.mouse_move(combo.cx(), combo.cy());
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(now(&app), Snap::Bar);
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(now(&app), Snap::Line);
    app.wheel(0.0, 1.0, false, false);
    assert_eq!(
        (now(&app), app.state.message.as_deref()),
        (Snap::Bar, Some("Main snap: Bar"))
    );
    // Right-click: Stock note lengths at the mouse; the snap stays (Â§4).
    app.mouse_down_right();
    app.mouse_up();
    let pop = app
        .state
        .playlist
        .popup
        .take()
        .expect("Stock note lengths opens");
    assert_eq!((pop.x, pop.y), (combo.cx(), combo.cy()));
    assert!(pop.items[0].head && pop.items[0].label == "Stock note lengths");
    assert_eq!(now(&app), Snap::Bar);

    // The playlist's Main follows it too: clicks at 2.78, 4.67 and 7.62 bars land on the nearest bar, and with
    // the global Beat on the nearest beat (Â§3, ui/playlist.md Â§4).
    app.state.z = vec![Win::Playlist];
    app.state.playlist.row_h = pl::ROW_H;
    pl::arr_mut(&mut app.state.session).clips.clear();
    frame(&mut app, &mut c, None);
    let g = pl::PGeom::new(&app.state, app.pl_grid().expect("playlist grid"));
    let ppq = u32::from(app.state.session.project.ppq);
    assert_eq!(app.state.playlist.snap, EditorSnap::Main);
    let draw = |app: &mut App, c: &mut Canvas, bars: f32, track: u16| -> u32 {
        click(
            app,
            c,
            Rect::new(
                g.x_of(bars * (4 * ppq) as f32),
                g.y_of(track) + 30.0,
                0.0,
                0.0,
            ),
        );
        pl::clips(&app.state.session)
            .iter()
            .find(|c| c.track == track)
            .expect("a clip was placed")
            .position
    };
    assert_eq!(draw(&mut app, &mut c, 2.78, 0), 3 * 4 * ppq);
    assert_eq!(draw(&mut app, &mut c, 4.67, 1), 5 * 4 * ppq);
    assert_eq!(draw(&mut app, &mut c, 7.62, 2), 8 * 4 * ppq);
    app.state.global_snap.set(Snap::Beat);
    assert_eq!(draw(&mut app, &mut c, 2.78, 3), 11 * ppq);
    // Its own menu: Main first and marked; Events and Markers last, radios that work.
    let m = pl::snap_menu(&app.state, 0.0, 0.0);
    assert_eq!(
        (m.items[0].label.as_ref(), m.items[0].mark),
        ("Main", Mark::Radio(true))
    );
    let n = m.items.len();
    assert_eq!(
        m.items[n - 2..]
            .iter()
            .map(|i| (i.label.as_ref(), i.enabled, i.cmd.clone()))
            .collect::<Vec<_>>(),
        [
            ("Events", true, pl::Cmd::Snap(EditorSnap::Events)),
            ("Markers", true, pl::Cmd::Snap(EditorSnap::Markers))
        ]
    );
    // Markers: a click within 7 px of a time marker lands on it (FL: 6.4 px did, 7.6 px did not), farther off on
    // the tick under the pointer; Events: on a clip's start or end the same way. The song position on the ruler
    // follows Markers too.
    pl::arr_mut(&mut app.state.session).clips.clear();
    pl::arr_mut(&mut app.state.session).markers = vec![model::TimeMarker::new(1000, "M")];
    app.state.playlist.snap = EditorSnap::Markers;
    let at =
        |app: &App, px: f32| pl::snap_place(&app.state, &g, g.tick_at(g.x_of(1000.0) + px), false);
    assert_eq!((at(&app, 4.0), at(&app, -5.0)), (1000, 1000));
    assert_eq!(
        at(&app, 8.0),
        g.tick_at(g.x_of(1000.0) + 8.0) as u32,
        "farther off: no snapping"
    );
    assert_eq!(
        pl::snap_place(&app.state, &g, 1000.0 + 3.0 / g.ppt, true),
        (1000.0 + 3.0 / g.ppt) as u32,
        "Alt: no snapping"
    );
    assert_eq!(pl::grid_snap(&app.state), Snap::None);
    app.state.playlist.snap = EditorSnap::Events;
    assert_eq!(
        at(&app, 3.0),
        g.tick_at(g.x_of(1000.0) + 3.0) as u32,
        "markers are not events"
    );
    pl::arr_mut(&mut app.state.session)
        .clips
        .push(model::Clip::new(500, 500, 9, model::ClipSource::Pattern(1)));
    assert_eq!(
        (at(&app, 3.0), at(&app, -4.0)),
        (1000, 1000),
        "the clip's end"
    );
    app.state.playlist.snap = EditorSnap::Main;
    pl::arr_mut(&mut app.state.session).clips.clear();
    pl::arr_mut(&mut app.state.session).markers.clear();
    // Backspace with the playlist focused toggles too.
    backspace(&mut app);
    assert_eq!(now(&app), Snap::None);
    backspace(&mut app);
    assert_eq!(now(&app), Snap::Beat);

    // Program settings: opening another project keeps all three (Â§6).
    app.state.playlist.snap = EditorSnap::Grid(Snap::Cell);
    app.state.piano.reset();
    app.state.session.pat_pos = 0;
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    assert_eq!(
        (now(&app), app.state.piano.snap, app.state.playlist.snap),
        (Snap::Beat, EditorSnap::Main, EditorSnap::Grid(Snap::Cell))
    );
}

/// Enable groups (spec: ui/enable-groups.md): the toolbar button, OPTIONS > Enable groups and Shift+Alt+G toggle it
/// and deselect the clips; while off, a grouped clip selects and moves alone and Shift+G groups only the selection;
/// the groups themselves are kept.
#[test]
fn enable_groups_switch() {
    use crate::playlist as pl;
    use crate::keys::Key;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.playlist.row_h = pl::ROW_H;
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let g = pl::PGeom::new(&app.state, app.pl_grid().expect("playlist grid"));
    let bar = 4 * u32::from(app.state.session.project.ppq);
    // Clicks land 10 px into a cell: Cell places clips at its start (Line would round to the nearest beat).
    app.state.playlist.snap = crate::snap::EditorSnap::Grid(pl::Snap::Cell);
    let at = |t: u32, track: u16| (g.x_of(t as f32) + 10.0, g.y_of(track) + 30.0);
    let drag = |app: &mut App, c: &mut Canvas, (x0, y0): (f32, f32), (x1, y1): (f32, f32)| {
        app.state.playlist.last_clip = None;
        app.mouse_move(x0, y0);
        app.mouse_down();
        for i in 1..=10 {
            let k = i as f32 / 10.0;
            app.mouse_move(x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
        }
        app.mouse_up();
        frame(app, c, None);
    };
    let pos = |app: &App, t: u16| {
        pl::clips(&app.state.session)
            .iter()
            .find(|c| c.track == t)
            .map(|c| (c.position, c.group()))
            .unwrap()
    };
    // Clips on tracks 0 and 1 grouped; a loose clip on track 2.
    for t in 0..3 {
        drag(
            &mut app,
            &mut c,
            at(t as u32 * bar, t),
            at(t as u32 * bar, t),
        );
    }
    app.state.playlist.sel = vec![0, 1];
    app.shift = true;
    app.key(&Key::Character("G".into()), false, false);
    app.shift = false;

    // The toolbar button (lit while on) turns it off and deselects.
    assert!(crate::enable_groups::on());
    let r = hit_rect(&app, &Action::EnableGroups);
    assert_eq!((r.x, r.y), (679.0, 45.0));
    click(&mut app, &mut c, r);
    assert!(!crate::enable_groups::on());
    assert!(
        app.state.playlist.sel.is_empty(),
        "toggling deselects, as in FL"
    );
    // Off: the grouped clip moves alone; the group is kept.
    drag(&mut app, &mut c, at(0, 0), at(bar, 0));
    assert_eq!(
        (pos(&app, 0).0, pos(&app, 1).0),
        (bar, bar),
        "only the dragged clip moved"
    );
    assert_eq!(app.state.playlist.sel.len(), 1);
    assert!(pos(&app, 0).1 != 0 && pos(&app, 0).1 == pos(&app, 1).1);
    // Off: Shift+G groups just the selection (track 0 and the loose clip), leaving its old mate behind.
    let i0 = pl::clips(&app.state.session)
        .iter()
        .position(|c| c.track == 0)
        .unwrap();
    let i2 = pl::clips(&app.state.session)
        .iter()
        .position(|c| c.track == 2)
        .unwrap();
    app.state.playlist.sel = vec![i0, i2];
    app.shift = true;
    app.key(&Key::Character("G".into()), false, false);
    app.shift = false;
    assert_eq!(pos(&app, 0).1, pos(&app, 2).1);
    assert_ne!(pos(&app, 0).1, pos(&app, 1).1);

    // Shift+Alt+G and OPTIONS > Enable groups toggle it too; on again, a click selects the whole group.
    app.shift = true;
    app.key(&Key::Character("G".into()), false, true);
    app.shift = false;
    assert!(crate::enable_groups::on());
    let opt = (0..60)
        .find(|&i| {
            views::menus::item_at(views::menus::EDIT_MENU, i)
                .is_some_and(|it| it.label == "Grouped clips move together")
        })
        .unwrap();
    app.menu_item(views::menus::EDIT_MENU, opt);
    assert!(!crate::enable_groups::on());
    app.menu_item(views::menus::EDIT_MENU, opt);
    assert!(crate::enable_groups::on());
    drag(&mut app, &mut c, at(2 * bar, 2), at(3 * bar, 2));
    assert_eq!(
        (pos(&app, 0).0, pos(&app, 2).0),
        (2 * bar, 3 * bar),
        "the group moved together"
    );
    assert_eq!(app.state.playlist.sel.len(), 2);
}

/// The toolbar's song position slider (spec: ui/song-position-slider.md), with FL's measured numbers: an 8.25-bar
/// song; a click beside the handle steps 1/88 of it toward the pointer and holding repeats up to the pointer; the
/// handle drags; right-click jumps; the wheel moves 3/64 (down = later); PAT mode moves through the pattern (the
/// play-start marker); an empty playlist disables it in SONG mode.
#[test]
fn song_position_slider() {
    use crate::song_pos_ui::PANEL;
    use crate::song_pos_ui::handle_x;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements = vec![model::Arrangement {
        number: 1,
        clips: vec![model::Clip::new(0, 3168, 0, model::ClipSource::Pattern(1))],
        ..Default::default()
    }];
    app.state.set_song_mode(true);
    app.state.session.song_pos = 0;
    frame(&mut app, &mut c, None);
    assert_eq!(hit_rect(&app, &Action::SongPos), PANEL);
    let y = 62.0;
    let pos = |app: &App| app.state.session.song_pos;

    // A click beside the handle: one step (36 ticks); the release ends it.
    app.mouse_move(480.0, y);
    app.mouse_down();
    app.mouse_up();
    assert_eq!(pos(&app), 36);
    assert_eq!(app.hint, "Song position: 1:02:12");
    // Held: steps every repeat until the handle is under the pointer (1584 ticks), then it stays.
    app.mouse_down();
    assert_eq!(pos(&app), 72);
    let t0 = std::time::Instant::now();
    for i in 1..60 {
        app.song_pos_tick(t0 + std::time::Duration::from_millis(250 * i));
    }
    assert_eq!(pos(&app), 1584, "stopped under the pointer");
    assert!(app.animating(), "the hold ticks at animation rate");
    app.mouse_up();
    assert!(!matches!(
        app.drag,
        Some(Drag::SongPos { .. } | Drag::SongPosHold { .. })
    ));
    // The handle drags (keeping the grab offset).
    frame(&mut app, &mut c, None);
    assert_eq!(handle_x(1584, 3168), 480.0);
    app.mouse_move(482.0, y);
    app.mouse_down();
    app.mouse_move(438.0, y);
    assert_eq!(pos(&app), 764);
    app.mouse_up();
    // Right click jumps to the pointer, clamped to the last tick.
    app.mouse_move(565.0, y);
    app.mouse_down_right();
    assert_eq!(pos(&app), 3167);
    // The wheel: up = earlier, down = later, 149 ticks a notch.
    frame(&mut app, &mut c, None);
    app.wheel(0.0, 1.0, false, false);
    assert_eq!(pos(&app), 3018);
    app.wheel(0.0, -2.0, false, false);
    assert_eq!(pos(&app), 3167);

    // PAT mode: through the (empty, one-bar) pattern; right-click at the middle.
    app.state.set_song_mode(false);
    frame(&mut app, &mut c, None);
    app.mouse_move(480.0, y);
    app.mouse_down_right();
    assert_eq!(app.state.session.pat_pos, 192);
    assert_eq!(app.hint, "Song position: 1:09:00");

    // SONG mode with an empty playlist: disabled.
    app.state.set_song_mode(true);
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements[0]
        .clips
        .clear();
    frame(&mut app, &mut c, None);
    assert!(app.hits.iter().all(|h| h.action != Action::SongPos));
    app.mouse_down_right();
    assert_eq!(pos(&app), 3167);
}

/// A wheel reporting quarter notches (high-resolution wheels, touchpads; Linux often sends them) steps the
/// controls that move one step a notch once for each whole notch (issue #484): the pattern picker, a channel's
/// mixer track box and a knob. A turn the other way starts counting again, and so does another control.
#[test]
fn quarter_notches_step_once_a_notch() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.set_pattern(1);
    app.state.z = vec![Win::ChannelRack];
    frame(&mut app, &mut c, None);
    let turns = [
        0.25, 0.25, 0.25, 0.25, 0.25, 0.25, 0.25, 0.25, -0.25, -0.25, -0.25, -0.25,
    ];
    let seen = |app: &mut App, a: Action, read: &dyn Fn(&App) -> f32| {
        let r = hit_rect(app, &a);
        app.mouse_move(r.cx(), r.cy());
        let v0 = read(app);
        turns
            .iter()
            .map(|&d| {
                app.wheel(0.0, d, false, false);
                read(app) - v0
            })
            .collect::<Vec<f32>>()
    };
    let steps = |one: f32| {
        [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0, 1.0]
            .map(|n| n * one)
            .to_vec()
    };
    assert_eq!(
        seen(&mut app, Action::PatternNext, &|a| f32::from(
            a.state.pattern()
        )),
        steps(1.0),
        "pattern picker"
    );
    let track = |a: &App| f32::from(a.state.session.project.channels[0].mixer_track);
    assert_eq!(
        seen(&mut app, Action::RackMixer(0), &track),
        steps(1.0),
        "mixer track box"
    );
    let id = crate::knobs::KnobId::MasterVol;
    if app.hits.iter().any(|h| h.action == Action::Knob(id)) {
        app.state.set_knob(id, 0.5);
        let got = seen(&mut app, Action::Knob(id), &|a| a.state.knob(id));
        let want = steps(id.notch());
        assert!(
            got.iter().zip(&want).all(|(g, w)| (g - w).abs() < 1e-4),
            "main volume knob: {got:?}"
        );
    }
}
