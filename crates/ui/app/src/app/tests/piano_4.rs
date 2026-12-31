// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Piano roll edits repaint only damaged regions; the result must match a full repaint.
#[test]
fn piano_damage_matches_full() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut b = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll, Win::ChannelRack];
    app.state.wins[2].maxed = true;
    app.state.selected_channel = 4;
    (app.state.wins[3].rect.x, app.state.wins[3].rect.y) = (900.0, 300.0);
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    fn step(app: &mut App, c: &mut Canvas, f: impl FnOnce(&mut App)) {
        f(app);
        let d = app.take_damage();
        frame_damage(app, c, d);
    }
    // Add a note (click), drag it up and right, release; resize it; draw a velocity; erase it.
    step(&mut app, &mut a, |ap| {
        ap.mouse_move(500.0, 500.0);
    });
    step(&mut app, &mut a, |ap| ap.mouse_down());
    let key0 = piano::notes(&app.state.session)[0].key;
    for (x, y) in [(530.0, 490.0), (600.0, 450.0), (650.0, 430.0)] {
        step(&mut app, &mut a, move |ap| {
            ap.mouse_move(x, y);
        });
    }
    // The dragged note's key is lit on the keyboard while held.
    assert_eq!(app.state.piano.held, Some(i32::from(key0) + 4));
    // It sounds at that key until the button is released, not for a fixed preview length.
    assert_eq!(app.mouse_note.map(|n| n.1), Some(key0 + 4));
    // (The overview mini-map refreshes on release, so compare the keyboard column only.)
    frame(&mut app, &mut b, None);
    let g = app.piano_geom().unwrap();
    let keys = Rect::new(g.grid.x - 73.0, g.grid.y, 73.0, g.grid.h);
    let differs = |x: usize, y: usize| {
        let i = (y * 1920 + x) * 4;
        (0..4).any(|c| a.pixmap.data()[i + c].abs_diff(b.pixmap.data()[i + c]) > 3)
    };
    let bad = (keys.y as usize..keys.bottom() as usize)
        .flat_map(|y| (keys.x as usize..keys.right() as usize).map(move |x| (x, y)))
        .filter(|&(x, y)| differs(x, y))
        .count();
    assert_eq!(bad, 0, "keyboard while dragging a note (lit key)");
    step(&mut app, &mut a, |ap| ap.mouse_up());
    assert_eq!(app.state.piano.held, None);
    assert_eq!(app.mouse_note, None, "the note stops with the button");
    let n = piano::notes(&app.state.session)[0];
    assert!(
        n.position > 0 && n.key == key0 + 4,
        "note moved right and 4 keys up: {n:?}"
    );
    let r = app.piano_geom().unwrap().note_rect(&n).unwrap();
    step(&mut app, &mut a, |ap| {
        ap.mouse_move(r.right() - 1.0, r.cy());
    });
    step(&mut app, &mut a, |ap| ap.mouse_down());
    step(&mut app, &mut a, |ap| {
        ap.mouse_move(r.right() + 60.0, r.cy());
    });
    step(&mut app, &mut a, |ap| ap.mouse_up());
    assert!(
        piano::notes(&app.state.session)[0].length > n.length,
        "note resized"
    );
    let panel = app.piano_panel.unwrap();
    step(&mut app, &mut a, |ap| {
        ap.mouse_move(r.x + 1.0, panel.y + 20.0);
    });
    step(&mut app, &mut a, |ap| ap.mouse_down());
    step(&mut app, &mut a, |ap| {
        ap.mouse_move(r.x + 1.0, panel.bottom() - 40.0);
    });
    step(&mut app, &mut a, |ap| ap.mouse_up());
    frame(&mut app, &mut b, None);
    assert_same(&a, &b, "after move/resize/velocity");
    step(&mut app, &mut a, |ap| {
        ap.mouse_move(r.x + 4.0, r.cy());
    });
    step(&mut app, &mut a, |ap| ap.mouse_down_right());
    step(&mut app, &mut a, |ap| ap.mouse_up());
    assert!(
        piano::notes(&app.state.session).is_empty(),
        "right-click erased the note"
    );
    frame(&mut app, &mut b, None);
    assert_same(&a, &b, "after erase");
    // Hold the left button on the keyboard and slide down: each key entered is held (lit).
    let g = app.piano_geom().unwrap();
    let kx = g.grid.x - 30.0;
    step(&mut app, &mut a, |ap| {
        ap.mouse_move(kx, g.y_of(72) + 8.0);
    });
    step(&mut app, &mut a, |ap| ap.mouse_down());
    assert_eq!(app.state.piano.held, Some(72));
    assert_eq!(app.mouse_note.map(|n| n.1), Some(72));
    for key in [71, 70, 69] {
        step(&mut app, &mut a, |ap| {
            ap.mouse_move(kx, g.y_of(key) + 8.0);
        });
        assert_eq!(app.state.piano.held, Some(key));
        assert_eq!(
            app.mouse_note.map(|n| i32::from(n.1)),
            Some(key),
            "only the key under the mouse sounds"
        );
    }
    frame(&mut app, &mut b, None);
    assert_same(&a, &b, "keyboard drag");
    step(&mut app, &mut a, |ap| ap.mouse_up());
    assert_eq!(app.state.piano.held, None);
    assert_eq!(app.mouse_note, None, "the key stops with the button");
    frame(&mut app, &mut b, None);
    assert_same(&a, &b, "keyboard released");
}

/// Look check for the piano roll's vertical zoom, time markers, Tools menu and snap menus (spec: ui/piano-roll.md
/// Â§3a, Â§10a, Â§11; ui/piano-snap.md): `OS_SHOT_DIR=dir cargo test -p app piano_shots -- --ignored`.
#[test]
#[ignore]
fn piano_shots() {
    let Some(dir) = std::env::var_os("OS_SHOT_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    app.state.session.project.project_mut_for_test().patterns[0].notes = (0..16)
        .map(|i| Note {
            length: 24,
            key: 60 + (i % 5) as u16 * 2,
            ..Note::step(0, i * 48)
        })
        .collect();
    app.state.session.project.project_mut_for_test().patterns[0]
        .notes
        .push(Note {
            length: 96,
            key: 55,
            ..Note::step(1, 96)
        });
    crate::piano_tools::add_marker(&mut app.state, 384);
    frame(&mut app, &mut c, None);
    let grid = app.piano_grid.unwrap();
    piano::center_keys(&mut app.state, grid.h);
    for (name, row) in [
        ("piano_row18.png", 18.0),
        ("piano_row30.png", 30.0),
        ("piano_row8.png", 8.0),
    ] {
        let y = grid.cy();
        piano::set_rows(&mut app.state, grid, y, row);
        app.state.piano.row_h = row;
        frame(&mut app, &mut c, None);
        c.pixmap.save_png(dir.join(name)).unwrap();
    }
    app.state.piano.row_h = views::piano::ROW;
    piano::center_keys(&mut app.state, grid.h);
    let mut popup = crate::piano_tools::tools_menu(&app.state, 240.0, 120.0);
    popup.sub = popup.items.iter().position(|i| i.label == "Strum");
    app.state.playlist.popup = Some(popup);
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(dir.join("piano_tools_menu.png")).unwrap();
    // The magnet's two menus, opened as a click and a right-click open them.
    app.state.playlist.popup = None;
    app.state.piano.snap = crate::snap::EditorSnap::Grid(crate::playlist::Snap::ThirdBeat);
    frame(&mut app, &mut c, None);
    let b = hit_rect(&app, &Action::PianoSnapMenu);
    app.mouse_move(b.cx(), b.cy());
    app.mouse_down();
    app.mouse_up();
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(dir.join("piano_snap_menu.png")).unwrap();
    app.state.playlist.popup = None;
    frame(&mut app, &mut c, None);
    app.mouse_move(b.cx(), b.cy());
    app.mouse_down_right();
    app.mouse_up();
    frame(&mut app, &mut c, None);
    c.pixmap
        .save_png(dir.join("piano_snap_lengths.png"))
        .unwrap();
    // The title's target channel, hovered with its menu open (ui/piano-target-channel.md).
    app.state.playlist.popup = None;
    frame(&mut app, &mut c, None);
    let b = hit_rect(&app, &Action::PianoTarget);
    click(&mut app, &mut c, b);
    c.pixmap
        .save_png(dir.join("piano_target_menu.png"))
        .unwrap();
    // The toolbar's snap panel (ui/global-snap.md): its menu open, the longest label, snapping off.
    app.state.playlist.popup = None;
    frame(&mut app, &mut c, None);
    let combo = hit_rect(&app, &Action::GlobalSnap);
    click(&mut app, &mut c, combo);
    c.pixmap.save_png(dir.join("global_snap_menu.png")).unwrap();
    app.state.playlist.popup = None;
    app.state.global_snap.set(crate::playlist::Snap::SixthStep);
    frame(&mut app, &mut c, None);
    c.pixmap
        .save_png(dir.join("global_snap_sixth.png"))
        .unwrap();
    app.state.global_snap.toggle();
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(dir.join("global_snap_none.png")).unwrap();
}

/// PATTERNS > Open in project browser (spec: ui/browser-commands.md Â§4-5): the browser shown on the Current project
/// tab with Patterns opened and the current pattern's row selected (the section itself when the pattern is not
/// listed); other open sections stay open. Shift+Ctrl+P and the picker's pattern menu do the same.
#[test]
fn open_pattern_in_project_browser() {
    use crate::playlist::{self as pl, Cmd};
    use crate::views::browser::{project_root, rows, section_key, Item, PROJECT_TAB};
    use views::menus::{item_at, works, MENUS, PROJECT_MENU};
    use crate::keys::Key;
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state
        .session
        .project
        .project_mut_for_test()
        .patterns
        .push(model::Pattern {
            number: 2,
            name: Some("Drums".into()),
            ..Default::default()
        });
    app.state.set_pattern(2);
    let (pats, fx) = (
        section_key("Patterns").unwrap(),
        section_key("Effects").unwrap(),
    );
    let reset = |app: &mut App| {
        let s = &mut app.state;
        s.show_browser = false;
        s.browser_tab = 0;
        s.browser_search = "kick".into();
        s.browser_sel = None;
        s.browser_open.remove(&pats);
        s.browser_open.remove(&project_root());
        s.browser_open.insert(fx.clone());
    };
    let entry = MENUS[PROJECT_MENU]
        .cols
        .iter()
        .flat_map(|(_, items)| items.iter())
        .position(|it| it.label == "Open in project browser")
        .unwrap();
    assert!(works(PROJECT_MENU, item_at(PROJECT_MENU, entry).unwrap()));
    let check = |app: &App, want: &str| {
        let s = &app.state;
        assert!(s.show_browser && s.browser_tab == PROJECT_TAB && s.browser_search.is_empty());
        assert!(
            s.browser_open.contains(&project_root())
                && s.browser_open.contains(&pats)
                && s.browser_open.contains(&fx)
        );
        assert_eq!(s.browser_sel.as_deref(), Some(want));
    };
    let drums = |app: &App| {
        rows(&app.state)
            .into_iter()
            .find(|r| r.item == Item::Pattern(2))
            .map(|r| r.key)
    };
    reset(&mut app);
    app.menu_item(PROJECT_MENU, entry);
    let drums = drums(&app).expect("pattern 2 listed");
    check(&app, &drums);
    // A pattern the section does not list: the section is selected.
    reset(&mut app);
    app.state.set_pattern(7);
    app.menu_item(PROJECT_MENU, entry);
    check(&app, &pats);
    // Shift+Alt+P (moved from Ctrl+Shift+P which is now Command Palette).
    app.state.set_pattern(2);
    reset(&mut app);
    app.state.z.retain(|&w| w != Win::Playlist);
    app.shift = true;
    app.key(&Key::Character("P".into()), false, true);
    app.shift = false;
    check(&app, &drums);
    // The picker's pattern menu.
    let popup = views::menus::pattern_popup(0.0, 0.0);
    let item = popup
        .items
        .iter()
        .find(|i| i.label == "Open in project browser")
        .expect("in the pattern menu");
    assert!(item.enabled && item.cmd == Cmd::Pattern(crate::patterns::Cmd::OpenInBrowser));
    reset(&mut app);
    pl::run(&mut app, Cmd::Pattern(crate::patterns::Cmd::OpenInBrowser));
    check(&app, &drums);
}

/// The toolbar's pattern box: a short name sits at its right; a name too long for the box keeps its start, cut at
/// the spin arrow (macOS test of #61: "Haze Sampler" read "mon Sampler").
#[test]
fn pattern_box_keeps_the_start_of_long_names() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.set_pattern(1);
    // The left end of the box's text area, drawn with pattern 1 named `name`.
    let left = |app: &mut App, c: &mut Canvas, name: &str| {
        crate::edit::patterns::pat_mut(&mut app.state.session, 1).name = Some(name.into());
        frame(app, c, None);
        let pb = hit_rect(app, &Action::PatternNext);
        let (x0, y0) = (pb.x as u32 + 4, pb.y as u32 + 6);
        (x0..x0 + 12)
            .flat_map(|x| (y0..pb.bottom() as u32 - 6).map(move |y| (x, y)))
            .map(|(x, y)| c.pixmap.pixel(x, y).unwrap())
            .collect::<Vec<_>>()
    };
    let empty = left(&mut app, &mut c, "");
    assert_eq!(
        left(&mut app, &mut c, "P1"),
        empty,
        "a short name is right-aligned"
    );
    // The first letter shows: names differing only there draw differently.
    let (a, b) = (
        left(&mut app, &mut c, "Haze Sampler and more"),
        left(&mut app, &mut c, "Wemon Sampler and more"),
    );
    assert!(a != empty && a != b, "a long name shows its start");
}

/// PATTERNS > Set time signature... (spec: ui/pattern-time-signature.md): the "Time signature change" dialog opens at
/// 4/4; its value boxes open the app's popup lists (Numerator 1..16, Denominator 2/4/8/16, the current value marked);
/// Accept puts a time-signature marker named after it ("3/8") at the start of the current pattern, which the marker
/// lanes show once and saving keeps. With one there already the conflict question comes first: No leaves it, Yes
/// removes it and opens the dialog, which closed without Accept leaves no start marker. The pattern menu has the
/// command too.
#[test]
fn pattern_time_signature() {
    use crate::dialog::{Answer, Body, DHit, Kind};
    use crate::playlist::{self as pl, Cmd, Mark};
    use crate::timesig::{form_open, list_open, SigForm};
    use model::TimeMarker;
    use views::menus::{item_at, works, MENUS, PROJECT_MENU};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.set_pattern(1);
    app.state.session.project.project_mut_for_test().patterns[0].markers =
        vec![TimeMarker::new(192, "Mid")];
    app.mark_saved();
    let entry = MENUS[PROJECT_MENU]
        .cols
        .iter()
        .flat_map(|(_, items)| items.iter())
        .position(|it| it.label == "Set time signature...")
        .unwrap();
    assert!(works(PROJECT_MENU, item_at(PROJECT_MENU, entry).unwrap()));
    let popup = views::menus::pattern_popup(0.0, 0.0);
    let item = popup
        .items
        .iter()
        .find(|i| i.label == "Set time signature...")
        .expect("in the pattern menu");
    assert!(item.enabled && item.cmd == Cmd::Pattern(crate::patterns::Cmd::TimeSignature));
    let form = |app: &App| match app.state.dialogs.last().map(|m| &m.body) {
        Some(Body::TimeSig(f)) => Some(*f),
        _ => None,
    };
    let start = |app: &App| {
        app.state
            .session
            .project
            .pattern(1)
            .unwrap()
            .markers
            .iter()
            .find(|m| m.position == 0 && m.kind == TimeMarker::SIGNATURE)
            .cloned()
    };
    // The dialog, at 4/4.
    app.menu_item(PROJECT_MENU, entry);
    assert_eq!(
        form(&app),
        Some(SigForm {
            pattern: 1,
            num: 4,
            den: 4,
            song: None
        })
    );
    frame(&mut app, &mut c, None);
    // Numerator: 1..16 under the box, 4 marked; 3 picked.
    let num_box = hit_rect(&app, &Action::Dlg(DHit::SigValue(false)));
    click(&mut app, &mut c, num_box);
    assert_eq!(list_open(&app.state), Some(false));
    let p = app.state.playlist.popup.clone().unwrap();
    assert_eq!(
        (p.x, p.y),
        (num_box.x, num_box.bottom() + 1.0),
        "under the box"
    );
    let labels: Vec<String> = p.items.iter().map(|i| i.label.to_string()).collect();
    assert_eq!(
        labels,
        (1..=16).map(|n: u8| n.to_string()).collect::<Vec<_>>()
    );
    let marked: Vec<String> = p
        .items
        .iter()
        .filter(|i| i.mark == Mark::Radio(true))
        .map(|i| i.label.to_string())
        .collect();
    assert_eq!(marked, ["4"]);
    let three = hit_rect(&app, &Action::PlPopup(2));
    assert!(
        app.top_hit(three.cx(), three.cy())
            .is_some_and(|h| h.action == Action::PlPopup(2)),
        "the list is over the dialog"
    );
    click(&mut app, &mut c, three);
    assert!(app.state.playlist.popup.is_none() && form_open(&app.state));
    assert_eq!(form(&app).map(|f| (f.num, f.den)), Some((3, 4)));
    // Denominator: 2, 4, 8, 16; 8 picked.
    let den_box = hit_rect(&app, &Action::Dlg(DHit::SigValue(true)));
    click(&mut app, &mut c, den_box);
    let p = app.state.playlist.popup.clone().unwrap();
    assert_eq!(
        p.items
            .iter()
            .map(|i| i.label.to_string())
            .collect::<Vec<_>>(),
        ["2", "4", "8", "16"]
    );
    let eight = hit_rect(&app, &Action::PlPopup(2));
    click(&mut app, &mut c, eight);
    assert_eq!(form(&app).map(|f| (f.num, f.den)), Some((3, 8)));
    // A click beside an open list closes it; so does Esc, before it closes the dialog.
    click(&mut app, &mut c, num_box);
    click(&mut app, &mut c, Rect::new(5.0, 5.0, 2.0, 2.0));
    assert!(app.state.playlist.popup.is_none() && form_open(&app.state));
    click(&mut app, &mut c, num_box);
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(app.state.playlist.popup.is_none() && form_open(&app.state));
    assert_eq!(form(&app).map(|f| (f.num, f.den)), Some((3, 8)));
    assert!(start(&app).is_none() && !app.unsaved(), "nothing yet");
    // Accept: a 3/8 marker at the pattern's start, before its other markers.
    app.state.session.dirty = false;
    frame(&mut app, &mut c, None);
    let accept = hit_rect(&app, &Action::Dlg(DHit::Accept));
    click(&mut app, &mut c, accept);
    assert!(!app.modal_open());
    let want = TimeMarker {
        kind: TimeMarker::SIGNATURE,
        numerator: 3,
        denominator: 8,
        ..TimeMarker::new(0, "3/8")
    };
    assert_eq!(
        app.state.session.project.pattern(1).unwrap().markers,
        [want.clone(), TimeMarker::new(192, "Mid")]
    );
    assert!(app.unsaved() && app.state.session.dirty);
    assert_eq!(
        crate::views::playlist::marker_label(&want),
        "3/8",
        "shown once in the marker lanes"
    );
    // Saved with the pattern.
    let path = std::env::temp_dir().join(format!("app-timesig-{}.hz", std::process::id()));
    app.save_to(path.clone());
    let back = session::project_io::read(&path)
        .map(|(_, project, _)| project)
        .map_err(|(error, _)| error)
        .expect("read saved project");
    assert_eq!(
        back.pattern(1).unwrap().markers,
        [want.clone(), TimeMarker::new(192, "Mid")]
    );
    let _ = std::fs::remove_file(&path);
    // Again, from the pattern menu: the conflict question; No leaves the marker.
    pl::run(&mut app, Cmd::Pattern(crate::patterns::Cmd::TimeSignature));
    let text =
        "The pattern already has a time signature defined at the start. Do you want replace it?";
    assert_eq!(
        app.top_message(),
        Some(("Time signature conflict".into(), text.into()))
    );
    let Some(Body::Msg(m)) = app.state.dialogs.last().map(|m| &m.body) else {
        panic!("a message box")
    };
    assert_eq!(
        (m.kind, &m.buttons[..]),
        (Kind::Question, &[Answer::Yes, Answer::No][..])
    );
    frame(&mut app, &mut c, None);
    let no = hit_rect(&app, &Action::Dlg(DHit::Button(1)));
    click(&mut app, &mut c, no);
    assert!(!app.modal_open());
    assert_eq!(start(&app), Some(want.clone()));
    // Yes: the marker goes at once and the dialog opens at 4/4; closed with its Ã— it leaves no start marker.
    app.menu_item(PROJECT_MENU, entry);
    app.key(&Key::Character("y".into()), false, false);
    assert_eq!(
        form(&app),
        Some(SigForm {
            pattern: 1,
            num: 4,
            den: 4,
            song: None
        })
    );
    assert!(start(&app).is_none());
    frame(&mut app, &mut c, None);
    let close = hit_rect(&app, &Action::Dlg(DHit::Close));
    click(&mut app, &mut c, close);
    assert!(!app.modal_open());
    assert_eq!(
        app.state.session.project.pattern(1).unwrap().markers,
        [TimeMarker::new(192, "Mid")]
    );
    // No marker: straight to the dialog; Enter accepts. Another pattern gets its own.
    app.state.set_pattern(2);
    app.menu_item(PROJECT_MENU, entry);
    assert_eq!(
        form(&app),
        Some(SigForm {
            pattern: 2,
            num: 4,
            den: 4,
            song: None
        })
    );
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert!(!app.modal_open());
    let four = TimeMarker {
        kind: TimeMarker::SIGNATURE,
        ..TimeMarker::new(0, "4/4")
    };
    assert_eq!(
        app.state.session.project.pattern(2).unwrap().markers,
        [four]
    );
    assert!(start(&app).is_none(), "pattern 1 keeps none");
}

/// A pattern's length follows its own time signature (spec: audio/song-structure.md, "Time signatures and a
/// pattern's length"; ui/pattern-time-signature.md Â§2, Â§4-5): the table's rows, the same in the playlist and the
/// piano roll, the channel rack's length still first. Set time signature... names its marker "3/8", shown once (the
/// playlist's "4/4" markers too); the pattern's clips that kept their natural length take the new one, and the old
/// one back when Yes takes the marker away; clips resized or cut by hand keep theirs. The piano roll's bars and
/// beats follow the pattern's signature: 3/8, a bar every 6 steps.
#[test]
fn pattern_length_follows_its_time_signature() {
    use crate::piano::Geom;
    use crate::edit::notes::pattern_length;
    use crate::playlist::{self as pl, Cmd};
    use model::{Clip, ClipSource, TimeMarker};
    use views::playlist::marker_label;
    use crate::keys::{Key, NamedKey};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.set_pattern(1);
    let note = |end: u32| Note {
        length: 100,
        ..Note::step(0, end - 100)
    };
    let sig = |pos: u32, num: u8, den: u8| TimeMarker {
        kind: TimeMarker::SIGNATURE,
        numerator: num,
        denominator: den,
        ..TimeMarker::new(pos, &format!("{num}/{den}"))
    };
    let len = |app: &App| {
        let (playlist, piano) = (
            pl::source_len(&app.state.session, ClipSource::Pattern(1)),
            pattern_length(&app.state.session, 1),
        );
        assert_eq!(playlist, piano, "the playlist and the piano roll agree");
        playlist
    };
    let set = |app: &mut App,
               project: (u16, u16),
               arr: Vec<TimeMarker>,
               own: Vec<TimeMarker>,
               end: u32| {
        app.state.session.project.project_mut_for_test().bar = Some((project.0, 16 / project.1));
        pl::arr_mut(&mut app.state.session).markers = arr;
        let p = &mut app.state.session.project.project_mut_for_test().patterns[0];
        (p.notes, p.markers, p.length) = (vec![note(end)], own, None);
    };
    // The table: 96 PPQ, the last note ends at 300; the clip at 768.
    let rows = [
        ((4, 4), vec![], vec![], 384),
        ((3, 4), vec![], vec![], 576),
        ((4, 4), vec![sig(0, 3, 4)], vec![], 384),
        ((4, 4), vec![sig(768, 3, 4)], vec![], 384),
        ((4, 4), vec![], vec![sig(0, 3, 4)], 576),
        ((4, 4), vec![], vec![sig(192, 3, 4)], 480),
    ];
    pl::arr_mut(&mut app.state.session).clips =
        vec![Clip::new(768, 384, 0, ClipSource::Pattern(1))];
    for (i, (project, arr, own, want)) in rows.into_iter().enumerate() {
        set(&mut app, project, arr, own, 300);
        assert_eq!(len(&app), want, "row {}", i + 1);
    }
    set(&mut app, (4, 4), vec![], vec![sig(0, 3, 4)], 500);
    assert_eq!(
        len(&app),
        576,
        "a note ending at 500 with the 3/4 marker at 0"
    );
    set(&mut app, (4, 4), vec![], vec![sig(0, 3, 4)], 384);
    assert_eq!(len(&app), 576, "at least one bar");
    set(&mut app, (4, 4), vec![], vec![], 384);
    assert_eq!(len(&app), 384, "a note ending on a bar line");
    app.state.session.project.project_mut_for_test().patterns[0].length = Some(192);
    assert_eq!(len(&app), 192, "the channel rack's length wins");
    // The piano roll's grid at 3/4 from tick 192: 4/4 bars before it, a bar line at it, 3/4 bars after it.
    set(&mut app, (4, 4), vec![], vec![sig(192, 3, 4)], 300);
    let g = Geom::new(&app.state, Rect::new(0.0, 0.0, 800.0, 400.0));
    assert_eq!(g.bar_lines(1000.0), [(0, 1), (192, 2), (480, 3), (768, 4)]);
    assert_eq!(
        [96, 192, 288, 384, 480].map(|t| g.line_at(t)),
        [
            (false, true),
            (true, true),
            (false, true),
            (false, true),
            (true, true)
        ]
    );
    // Set time signature... 3/8 on a 4/4 pattern with clips: natural length (in both arrangements), resized and cut
    // by hand, and another pattern's.
    set(&mut app, (4, 4), vec![], vec![], 300);
    let natural = Clip::new(0, 384, 0, ClipSource::Pattern(1));
    let resized = Clip::new(384, 768, 1, ClipSource::Pattern(1));
    let cut = Clip {
        window: Some((96.0, 480.0)),
        ..Clip::new(1536, 384, 2, ClipSource::Pattern(1))
    };
    let other = Clip::new(0, 384, 3, ClipSource::Pattern(2));
    pl::arr_mut(&mut app.state.session).clips = vec![natural, resized, cut, other];
    let mut second = app.state.session.project.arrangements[0].clone();
    second.clips = vec![natural];
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements
        .push(second);
    let lengths = |app: &App| {
        app.state
            .session
            .project
            .arrangements
            .iter()
            .map(|a| a.clips.iter().map(|c| c.length).collect::<Vec<_>>())
            .collect::<Vec<_>>()
    };
    assert_eq!(len(&app), 384);
    pl::run(&mut app, Cmd::Pattern(crate::patterns::Cmd::TimeSignature));
    app.sig_pick(false, 3);
    app.sig_pick(true, 8);
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert!(!app.modal_open());
    let marker = &app.state.session.project.pattern(1).unwrap().markers[0];
    assert_eq!(
        (marker, marker.name.as_str(), marker_label(marker).as_str()),
        (&sig(0, 3, 8), "3/8", "3/8")
    );
    assert_eq!(len(&app), 432, "three bars of 144");
    assert_eq!(lengths(&app), [vec![432, 768, 384, 384], vec![432]]);
    let g = Geom::new(&app.state, Rect::new(0.0, 0.0, 800.0, 400.0));
    assert_eq!((g.step, g.beat, g.bar), (24, 48, 144));
    let bars: Vec<u32> = (0..=12).filter(|&i| g.line_at(i * 24).0).collect();
    let beats: Vec<u32> = (0..=12).filter(|&i| g.line_at(i * 24).1).collect();
    assert_eq!(
        (bars, beats),
        (vec![0, 6, 12], vec![0, 2, 4, 6, 8, 10, 12]),
        "a bar every 6 steps, a beat every 2"
    );
    assert_eq!(g.bar_lines(500.0), [(0, 1), (144, 2), (288, 3), (432, 4)]);
    // An empty 3/8 pattern is one 3/8 bar (Â§4).
    app.state.session.project.project_mut_for_test().patterns[0]
        .notes
        .clear();
    assert_eq!(len(&app), 144);
    app.state.session.project.project_mut_for_test().patterns[0].notes = vec![note(300)];
    // Yes to the conflict question takes the marker away at once: back to 4/4 bars and lengths.
    pl::run(&mut app, Cmd::Pattern(crate::patterns::Cmd::TimeSignature));
    app.key(&Key::Character("y".into()), false, false);
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(
        !app.modal_open()
            && app
                .state
                .session
                .project
                .pattern(1)
                .unwrap()
                .markers
                .is_empty()
    );
    assert_eq!(len(&app), 384);
    assert_eq!(lengths(&app), [vec![384, 768, 384, 384], vec![384]]);
    // The playlist's own time-signature markers ("4/4", from the same dialog) are shown once too; they leave the
    // pattern's length alone.
    pl::run(&mut app, Cmd::AddSignature);
    assert!(crate::timesig::form_open(&app.state));
    app.key(&Key::Named(NamedKey::Enter), false, false);
    let m = pl::arr_mut(&mut app.state.session)
        .markers
        .last()
        .cloned()
        .unwrap();
    assert_eq!((m.name.as_str(), marker_label(&m).as_str()), ("4/4", "4/4"));
    assert_eq!(len(&app), 384);
    // A named signature marker still shows its name after the signature.
    assert_eq!(
        marker_label(&TimeMarker {
            name: "Verse".into(),
            ..sig(0, 3, 4)
        }),
        "3/4 Verse"
    );
    // The piano roll draws the 3/8 grid.
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    crate::timesig::set_start(&mut app.state, 1, 3, 8);
    frame(&mut app, &mut c, None);
}

/// "Monophonic painting in piano roll" (spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default
/// template and Startup project"): on, a draw-tool click and each note of a paint drag delete the notes of other
/// keys whose time overlaps the new note, in the same channel and pattern, as part of the paint's undo step. Off,
/// and for other channels or notes beside it, the notes stay.
#[test]
fn monophonic_painting_in_piano_roll() {
    use crate::prefs::{set_check, MONO_PAINTING};
    use model::Note;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let note = |ch: u16, key: u16, at: u32, len: u32| Note {
        key,
        length: len,
        ..Note::step(ch, at)
    };
    let keys = |app: &App, ch: u16| {
        let mut v: Vec<(u16, u32)> = piano::notes(&app.state.session)
            .iter()
            .filter(|n| n.channel == ch)
            .map(|n| (n.key, n.position))
            .collect();
        v.sort_unstable();
        v
    };
    for on in [false, true] {
        set_check(&MONO_PAINTING, on);
        let mut app = App::new(None);
        app.state.z = vec![Win::PianoRoll];
        app.state.selected_channel = 0;
        // A draw-tool click: an eighth-long G5 (ppq 96) over channel 1's C5; channel 2's G5 and channel 1's later
        // D5 are not under it. The click's drag then moves the new note a beat on (it still is the one dragged).
        let start = vec![note(0, 60, 0, 96), note(1, 67, 0, 96), note(0, 62, 384, 96)];
        piano::pattern_mut(&mut app.state.session).notes = start.clone();
        frame(&mut app, &mut c, None);
        let g = app.piano_geom().expect("piano roll shown");
        let at =
            |g: &Geom, key: i32, tick: u32| (g.x_of(tick as f32) + 2.0, g.y_of(key) + g.row / 2.0);
        let (x, y) = at(&g, 67, 0);
        app.mouse_move(x, y);
        app.mouse_down();
        let (x, y) = at(&g, 67, 96);
        app.mouse_move(x, y);
        app.mouse_up();
        let want: Vec<(u16, u32)> = if on {
            vec![(62, 384), (67, 96)]
        } else {
            vec![(60, 0), (62, 384), (67, 96)]
        };
        assert_eq!(keys(&app, 0), want, "draw click, check {on}");
        assert_eq!(keys(&app, 1), vec![(67, 0)], "another channel's notes stay");
        assert!(piano::undo(&mut app.state));
        assert_eq!(
            piano::notes(&app.state.session),
            &start[..],
            "one undo step, check {on}"
        );

        // A paint drag of E5s an eighth apart over a run of C5s: each E5 deletes the C5 under it.
        let run: Vec<Note> = (0..3).map(|k| note(0, 60, 96 * k, 48)).collect();
        piano::pattern_mut(&mut app.state.session).notes = run.clone();
        app.state.piano.last_len = 48;
        app.act(Action::PianoTool(Tool::Paint));
        frame(&mut app, &mut c, None);
        let g = app.piano_geom().expect("piano roll shown");
        let (x, y) = at(&g, 64, 0);
        app.mouse_move(x, y);
        app.mouse_down();
        let (x, y) = at(&g, 64, 200);
        app.mouse_move(x, y);
        app.mouse_up();
        let painted: Vec<(u16, u32)> = (0..5).map(|k| (64, 48 * k)).collect();
        let kept: Vec<(u16, u32)> = if on {
            Vec::new()
        } else {
            run.iter().map(|n| (60, n.position)).collect()
        };
        let mut want = [kept, painted].concat();
        want.sort_unstable();
        assert_eq!(keys(&app, 0), want, "paint drag, check {on}");
        assert!(piano::undo(&mut app.state));
        assert_eq!(
            piano::notes(&app.state.session),
            &run[..],
            "one undo step for the drag, check {on}"
        );
    }
    set_check(&MONO_PAINTING, false);
}

/// A typed note whose key is up ends though its release never came (issue #274: on Linux a key let go of over a
/// docked plugin editor goes to the editor); the keys still down keep playing.
#[test]
fn typed_notes_end_when_their_key_is_up() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.selected_channel = 1;
    app.state.toggles.push("typing");
    assert!(app.typing_key(KeyCode::KeyZ, true, false, false));
    assert!(app.typing_key(KeyCode::KeyX, true, false, false));
    assert_eq!(app.typing_held.len(), 2);
    // All keys still down: nothing ends.
    app.release_keys_up(|_| true);
    assert_eq!(app.typing_held.len(), 2);
    // Z let go of where the app did not see it.
    app.release_keys_up(|code| code == KeyCode::KeyX);
    assert_eq!(
        app.typing_held.iter().map(|h| h.0).collect::<Vec<_>>(),
        [KeyCode::KeyX]
    );
    assert_eq!(
        app.state.piano.typed.len(),
        1,
        "the piano roll's keyboard lights the held key alone"
    );
    // Its own release, coming late, changes nothing.
    assert!(!app.typing_key(KeyCode::KeyZ, false, false, false));
    app.release_keys_up(|_| false);
    assert!(app.typing_held.is_empty());
}

/// Visual and geometry regression fixture for selected notes, ghost channels and the snap grid.
/// Set OS_SHOT_DIR to retain the frames for visual review.
#[test]
fn piano_selection_ghosts_and_snap_grid_visual_fixture() {
    use crate::playlist::Snap;
    use crate::snap::EditorSnap;

    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    let channel = app.state.session.project.channels[0].index;
    let other = app.state.session.project.channels[1].index;
    let notes = &mut app.state.session.project.project_mut_for_test().patterns[0].notes;
    *notes = vec![
        Note {
            key: 60,
            length: 48,
            ..Note::step(channel, 0)
        },
        Note {
            key: 64,
            length: 48,
            ..Note::step(channel, 96)
        },
        Note {
            key: 67,
            length: 96,
            ..Note::step(channel, 192)
        },
        Note {
            key: 62,
            length: 24,
            ..Note::step(channel, 336)
        },
        Note {
            key: 69,
            length: 72,
            ..Note::step(channel, 432)
        },
        Note {
            key: 55,
            length: 72,
            ..Note::step(other, 48)
        },
        Note {
            key: 72,
            length: 96,
            ..Note::step(other, 240)
        },
    ];
    app.state.piano.ghosts = true;
    app.state
        .piano
        .select(app.state.pattern(), channel, vec![1, 2, 3]);
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);
    let grid = app.piano_grid.expect("piano grid");
    piano::center_keys(&mut app.state, grid.h);
    let mut adaptive = Vec::new();
    let mut previous = Vec::new();
    for (name, zoom, snap) in [
        ("piano_adaptive_low.png", 48.0, Snap::Line),
        ("piano_adaptive_high.png", 192.0, Snap::Line),
        ("piano_fixed_half_beat.png", 192.0, Snap::HalfBeat),
    ] {
        app.state.piano.px_per_beat = zoom;
        app.state.piano.snap = EditorSnap::Grid(snap);
        let geom = piano::Geom::new(&app.state, grid);
        let unit = crate::piano_snap::interval(&app.state, &geom, 0).expect("grid interval");
        adaptive.push(unit);
        let lines = crate::piano_snap::lines(&app.state, &geom, grid.x, grid.right(), 1.0);
        assert!(
            lines
                .iter()
                .any(|(_, kind)| *kind == crate::piano_snap::GridLine::Bar)
        );
        assert!(
            lines
                .iter()
                .any(|(_, kind)| *kind == crate::piano_snap::GridLine::Beat)
        );
        assert_ne!(lines, previous, "the grid changes with zoom or snap");
        previous = lines;
        assert_eq!(
            app.state
                .piano
                .selection(app.state.pattern(), Some(channel)),
            [1, 2, 3]
        );
        frame(&mut app, &mut canvas, None);
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            canvas.pixmap.save_png(dir.join(name)).unwrap();
        }
    }
    assert!(adaptive[1] < adaptive[0], "adaptive snap refines with zoom");
    assert_eq!(
        adaptive[2],
        f64::from(u32::from(app.state.session.project.ppq)) / 2.0
    );
}

/// Regression: Alt+Up / Alt+Down octave transposition for single/multiple selection, property
/// preservation, MIDI/key bounds without interval deformation, Undo/Redo, and focus isolation.
#[test]
fn alt_arrow_octave_transposition_selection_bounds_undo_and_conflicts() {
    use crate::keys::{Key, NamedKey};

    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    let ch = piano::channel(&app.state).unwrap();
    let other = app.state.session.project.channels[1].index;

    let mut custom = Note {
        length: 72,
        key: 60,
        velocity: 87,
        pan: 41,
        release: 93,
        mod_x: 150,
        mod_y: 44,
        fine_pitch: 112,
        repeat: 2,
        ..Note::step(ch, 48)
    };
    custom.set_slide(true);
    let chord_e = Note {
        length: 36,
        key: 64,
        velocity: 105,
        ..Note::step(ch, 48)
    };
    let chord_g = Note {
        length: 48,
        key: 67,
        velocity: 99,
        ..Note::step(ch, 96)
    };
    let unselected = Note {
        length: 24,
        key: 55,
        velocity: 70,
        ..Note::step(ch, 192)
    };
    let other_ch = Note {
        length: 48,
        key: 60,
        ..Note::step(other, 240)
    };
    piano::pattern_mut(&mut app.state.session).notes =
        vec![custom, chord_e, chord_g, unselected, other_ch];

    // Single selected note: preserves all properties and stays selected across consecutive calls.
    app.state.piano.select(app.state.pattern(), ch, vec![0]);
    app.key(&Key::Named(NamedKey::ArrowUp), false, true);
    let notes = piano::notes(&app.state.session);
    assert_eq!(notes[0], Note { key: 72, ..custom });
    assert_eq!(notes[1..], [chord_e, chord_g, unselected, other_ch]);
    assert_eq!(
        app.state.piano.selection(app.state.pattern(), Some(ch)),
        [0]
    );

    app.key(&Key::Named(NamedKey::ArrowDown), false, true);
    assert_eq!(piano::notes(&app.state.session)[0], custom);

    // Multi-note selection: preserves harmonic intervals, consecutive repeats, and Undo/Redo.
    app.state
        .piano
        .select(app.state.pattern(), ch, vec![0, 1, 2]);
    let steps_before = app.state.session.history.len();
    app.key(&Key::Named(NamedKey::ArrowUp), false, true);
    app.key(&Key::Named(NamedKey::ArrowUp), false, true);
    assert_eq!(app.state.session.history.len(), steps_before + 2);
    let keys_of = |a: &App, idxs: &[usize]| -> Vec<u16> {
        let ns = piano::notes(&a.state.session);
        idxs.iter().map(|&i| ns[i].key).collect()
    };
    assert_eq!(keys_of(&app, &[0, 1, 2]), [84, 88, 91]);
    assert_eq!(piano::notes(&app.state.session)[3], unselected);
    assert_eq!(piano::notes(&app.state.session)[4], other_ch);
    assert_eq!(
        app.state.piano.selection(app.state.pattern(), Some(ch)),
        [0, 1, 2]
    );

    // Undo / Redo via Ctrl+Z / Ctrl+Shift+Z.
    app.key(&Key::Character("z".into()), true, false);
    assert_eq!(keys_of(&app, &[0, 1, 2]), [72, 76, 79]);
    app.shift = true;
    app.key(&Key::Character("z".into()), true, false);
    app.shift = false;
    assert_eq!(keys_of(&app, &[0, 1, 2]), [84, 88, 91]);
    assert!(crate::history_ui::undo(&mut app.state).is_some());
    assert!(crate::history_ui::undo(&mut app.state).is_some());
    assert_eq!(keys_of(&app, &[0, 1, 2]), [60, 64, 67]);

    // Bounds check: refused when any note in the selection would leave 0..=TOP_KEY, keeping intervals intact.
    piano::pattern_mut(&mut app.state.session).notes = vec![
        Note {
            length: 24,
            key: 60,
            ..Note::step(ch, 0)
        },
        Note {
            length: 24,
            key: (piano::TOP_KEY - 5) as u16,
            ..Note::step(ch, 48)
        },
    ];
    app.state.piano.select(app.state.pattern(), ch, vec![0, 1]);
    let hist_top = app.state.session.history.len();
    app.key(&Key::Named(NamedKey::ArrowUp), false, true);
    assert_eq!(
        keys_of(&app, &[0, 1]),
        [60, (piano::TOP_KEY - 5) as u16],
        "intervals preserved at top bound"
    );
    assert_eq!(
        app.state.session.history.len(),
        hist_top,
        "refused move adds no undo step"
    );

    piano::pattern_mut(&mut app.state.session).notes = vec![
        Note {
            length: 24,
            key: 5,
            ..Note::step(ch, 0)
        },
        Note {
            length: 24,
            key: 60,
            ..Note::step(ch, 48)
        },
    ];
    app.state.piano.select(app.state.pattern(), ch, vec![0, 1]);
    let hist_bot = app.state.session.history.len();
    app.key(&Key::Named(NamedKey::ArrowDown), false, true);
    assert_eq!(
        keys_of(&app, &[0, 1]),
        [5, 60],
        "intervals preserved at bottom bound"
    );
    assert_eq!(
        app.state.session.history.len(),
        hist_bot,
        "refused move adds no undo step"
    );

    // Focus / handler conflict checks: ChannelRack, Mixer, Playlist, and open menus must not transpose PianoRoll.
    piano::pattern_mut(&mut app.state.session).notes = vec![Note {
        length: 24,
        key: 60,
        ..Note::step(ch, 0)
    }];
    app.state.piano.select(app.state.pattern(), ch, vec![0]);
    for z in [
        vec![Win::PianoRoll, Win::ChannelRack],
        vec![Win::PianoRoll, Win::Mixer],
        vec![Win::PianoRoll, Win::Playlist],
    ] {
        app.state.z = z.clone();
        app.key(&Key::Named(NamedKey::ArrowUp), false, true);
        assert_eq!(
            piano::notes(&app.state.session)[0].key,
            60,
            "blocked when {z:?} is in front"
        );
    }
    app.state.z = vec![Win::PianoRoll];
    app.state.menu_open = Some(0);
    app.key(&Key::Named(NamedKey::ArrowUp), false, true);
    assert_eq!(
        piano::notes(&app.state.session)[0].key,
        60,
        "blocked when menu bar is open"
    );
    app.state.menu_open = None;

    // Works when PianoRoll is back in front, even with typing keyboard enabled.
    app.toggle_typing();
    app.key(&Key::Named(NamedKey::ArrowUp), false, true);
    assert_eq!(piano::notes(&app.state.session)[0].key, 72);
    app.toggle_typing();
}
