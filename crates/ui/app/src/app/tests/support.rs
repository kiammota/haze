// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.


/// The rows of the Project page, flattened.
fn project_rows(app: &App) -> Vec<views::settings::Row> {
    views::settings::page(views::settings::PROJECT, &app.state).into_iter().flat_map(|g| g.rows).collect()
}


/// Picks `choice` from the menu of the live Project combo `label` (it must offer `count` choices).
fn project_pick(app: &mut App, c: &mut Canvas, label: &str, choice: &str, count: usize) {
    use crate::views::settings::SAct;
    let r = app
        .hits
        .iter()
        .rev()
        .find(|h| matches!(&h.action, Action::Settings(SAct::Combo(l, ..)) if *l == label))
        .map(|h| h.rect)
        .unwrap_or_else(|| panic!("{label} works"));
    click(app, c, r);
    let p = app.state.playlist.popup.as_ref().unwrap_or_else(|| panic!("{label} opens a menu"));
    assert_eq!(p.items.len(), count, "{label}");
    let i = p.items.iter().position(|it| it.label == choice).unwrap_or_else(|| panic!("{choice} offered"));
    let r = hit_rect(app, &Action::PlPopup(i));
    click(app, c, r);
}


fn hit_rect(app: &App, a: &Action) -> Rect {
    app.hits.iter().rev().find(|h| &h.action == a).map(|h| h.rect).unwrap_or_else(|| panic!("no hit for {a:?}"))
}


fn click(app: &mut App, c: &mut Canvas, r: Rect) {
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    app.mouse_up();
    frame(app, c, None);
}


/// Press `k` (a character or a named key) with the modifiers given.
fn press(app: &mut App, k: crate::keys::Key, ctrl: bool, alt: bool) {
    app.key(&k, ctrl, alt);
}


fn typed(app: &mut App, s: &str) {
    press(app, crate::keys::Key::Character(s.into()), false, false);
}


fn named(app: &mut App, k: crate::keys::NamedKey) {
    press(app, crate::keys::Key::Named(k), false, false);
}


fn top_file(app: &App) -> &crate::filedlg::FileDlg {
    match &app.state.dialogs.last().expect("a dialog").body {
        crate::dialog::Body::File(f) => f,
        crate::dialog::Body::Msg(m) => panic!("a message box is on top: {}", m.plain()),
        crate::dialog::Body::Shortcuts(_) => panic!("Manage shortcuts is on top"),
        crate::dialog::Body::TimeSig(_) => panic!("the time signature dialog is on top"),
        crate::dialog::Body::Markers(_) => panic!("Marker settings is on top"),
        crate::dialog::Body::Project(_) => panic!("a project form is on top"),
    }
}


/// A piano roll with one note of `velocity` under the mouse, the button up.
fn piano_with_note(velocity: u8) -> (App, Canvas) {
    let mut c = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll, Win::ChannelRack];
    app.state.wins[2].maxed = true;
    app.state.selected_channel = 4;
    app.state.rack_pos = (900.0, 300.0);
    frame(&mut app, &mut c, None);
    app.mouse_move(500.0, 500.0);
    app.mouse_down();
    app.mouse_up();
    piano::pattern_mut(&mut app.state.session).notes[0].velocity = velocity;
    frame(&mut app, &mut c, None);
    // Subsequent presses must land in the note body, away from resize handles.
    let note = piano::notes(&app.state.session)[0];
    let rect = app.piano_geom().unwrap().note_rect(&note).unwrap();
    app.mouse_move(rect.cx(), rect.cy());
    (app, c)
}


/// Two notes of the piano roll's channel in group 1, the second four keys above the first.
fn piano_with_group() -> (App, Canvas) {
    let (mut app, mut c) = piano_with_note(100);
    let mut other = piano::notes(&app.state.session)[0];
    other.key += 4;
    piano::pattern_mut(&mut app.state.session).notes.push(other);
    piano::pattern_mut(&mut app.state.session).notes.iter_mut().for_each(|n| n.unk14 = 1);
    frame(&mut app, &mut c, None);
    (app, c)
}


/// Press on note `i`; returns its rectangle.
fn press_note(app: &mut App, i: usize) -> Rect {
    let n = piano::notes(&app.state.session)[i];
    let r = app.piano_geom().unwrap().note_rect(&n).unwrap();
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    r
}


/// Clicks entry `label` of the open popup.
fn pick(app: &mut App, c: &mut Canvas, label: &str) {
    frame(app, c, None);
    let items = &app.state.playlist.popup.as_ref().expect("a menu").items;
    let k = items.iter().position(|i| i.label == label).unwrap_or_else(|| panic!("no \"{label}\" in the menu"));
    let r = hit_rect(app, &Action::PlPopup(k));
    click(app, c, r);
}


fn window_move_resize_in() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut b = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    app.state.wins.iter_mut().for_each(|w| w.maxed = false);
    app.state.z = vec![Win::Playlist, Win::Mixer];
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    let step = |app: &mut App, c: &mut Canvas, f: &dyn Fn(&mut App)| {
        f(app);
        let d = app.take_damage();
        frame_damage(app, c, d);
    };
    let r0 = app.state.win_rect(Win::Mixer);
    assert_eq!(r0, Rect::new(231.0, 565.0, 1552.0, 435.0));

    // Move by the title bar.
    let bar = hit_rect(&app, &Action::WinDrag(Win::Mixer));
    let (bx, by) = (bar.cx(), bar.cy());
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(bx, by);
    });
    step(&mut app, &mut a, &|ap| ap.mouse_down());
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(bx - 100.0, by - 50.0);
    });
    step(&mut app, &mut a, &|ap| ap.mouse_up());
    let r1 = app.state.win_rect(Win::Mixer);
    assert_eq!((r1.x, r1.y, r1.w, r1.h), (r0.x - 100.0, r0.y - 50.0, r0.w, r0.h));

    // Double-click the title bar: maximize, then double-click again: back to r1.
    for want_max in [true, false] {
        let bar = hit_rect(&app, &Action::WinDrag(Win::Mixer));
        let (bx, by) = (bar.x + 150.0, bar.cy());
        step(&mut app, &mut a, &|ap| {
            ap.mouse_move(bx, by);
        });
        for _ in 0..2 {
            step(&mut app, &mut a, &|ap| ap.mouse_down());
            step(&mut app, &mut a, &|ap| ap.mouse_up());
        }
        assert_eq!(app.state.is_max(Win::Mixer), want_max);
    }
    assert_eq!(app.state.win_rect(Win::Mixer), r1);

    // Resize from the bottom-right corner: bigger, then clamped to the minimum size.
    let corner = hit_rect(&app, &Action::WinResize(Win::Mixer, EDGE_R | EDGE_B));
    let (cx, cy) = (corner.cx(), corner.cy());
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(cx, cy);
    });
    assert_eq!(app.cursor(), Cursor::NwseResize);
    step(&mut app, &mut a, &|ap| ap.mouse_down());
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(cx - 40.0, cy + 30.0);
    });
    let r2 = app.state.win_rect(Win::Mixer);
    assert_eq!((r2.w, r2.h), (r1.w - 40.0, r1.h + 30.0));
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(cx - 3000.0, cy - 3000.0);
    });
    let r3 = app.state.win_rect(Win::Mixer);
    assert_eq!((r3.x, r3.y, r3.w, r3.h), (r1.x, r1.y, Win::Mixer.min_size().0, Win::Mixer.min_size().1));
    step(&mut app, &mut a, &|ap| ap.mouse_up());
    frame(&mut app, &mut b, None);
    assert_same(&a, &b, "after window move and resize");

    // Top-left resize keeps the opposite corner fixed.
    frame(&mut app, &mut a, None);
    let tl = hit_rect(&app, &Action::WinResize(Win::Mixer, EDGE_L | EDGE_T));
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(tl.cx(), tl.cy());
    });
    step(&mut app, &mut a, &|ap| ap.mouse_down());
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(tl.cx() - 60.0, tl.cy() - 40.0);
    });
    step(&mut app, &mut a, &|ap| ap.mouse_up());
    let r4 = app.state.win_rect(Win::Mixer);
    assert_eq!((r4.right(), r4.bottom()), (r3.right(), r3.bottom()));
    assert_eq!((r4.w, r4.h), (r3.w + 60.0, r3.h + 40.0));

    // Minimize collapses to the title bar and restores; maximize fills the workspace.
    app.act(Action::MinWin(Win::Mixer));
    frame(&mut app, &mut a, None);
    assert_eq!(app.state.win_rect(Win::Mixer).h, TITLE_H);
    assert!(
        app.hits.iter().all(|h| !matches!(h.action, Action::WinResize(Win::Mixer, _))),
        "no resize edges when collapsed"
    );
    app.act(Action::MinWin(Win::Mixer));
    assert_eq!(app.state.win_rect(Win::Mixer), r4);
    app.act(Action::MaxWin(Win::Mixer));
    frame(&mut app, &mut a, None);
    assert_eq!(app.state.win_rect(Win::Mixer), app.state.work_rect());
    assert_eq!(app.state.docked(), Some(Win::Mixer));
    app.act(Action::MaxWin(Win::Mixer));
    assert_eq!(app.state.win_rect(Win::Mixer), r4);

    // The window buttons act on the release over them: not on the press, and not when the mouse slides off
    // before the release.
    frame(&mut app, &mut a, None);
    let close = hit_rect(&app, &Action::CloseWin(Win::Mixer));
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(close.cx(), close.cy());
    });
    step(&mut app, &mut a, &|ap| ap.mouse_down());
    assert!(app.state.shown(Win::Mixer), "the press does not close");
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(close.cx() - 200.0, close.cy() + 200.0);
    });
    step(&mut app, &mut a, &|ap| ap.mouse_up());
    assert!(app.state.shown(Win::Mixer), "released off the button: nothing");
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(close.cx(), close.cy());
    });
    step(&mut app, &mut a, &|ap| ap.mouse_down());
    step(&mut app, &mut a, &|ap| ap.mouse_up());
    assert!(!app.state.shown(Win::Mixer), "released over the button: closed");

    // The mixer layout scales with its height only (1 at the measured size).
    assert_eq!(views::mixer::scale(Rect::new(209.0, 83.0, 1711.0, 997.0)), 1.0);
    assert!(views::mixer::scale(Rect::new(0.0, 0.0, 600.0, 435.0)) < 0.3);

    // Dragging a fader works at a squished size: 0 dB stays under the handle's start.
    let mut app = App::new(None);
    app.state.z = vec![Win::Mixer];
    frame(&mut app, &mut a, None);
    let f = hit_rect(&app, &Action::Fader(1));
    app.mouse_move(f.cx(), f.cy());
    app.mouse_down();
    let scale = views::mixer::scale(app.state.win_rect(Win::Mixer));
    // The 0 dB detent holds until FADER_DETENT_EXIT; move one physical pixel past its breakaway.
    let breakaway = ((views::mixer::FADER_DETENT_EXIT * 440.0 * f64::from(scale)).ceil() + 1.0) as f32;
    app.mouse_move(f.cx(), f.cy() - breakaway);
    app.mouse_up();
    let v = app.state.session.project.mixer.iter().find(|m| m.index == 1).and_then(|m| m.volume).unwrap();
    assert!(v > 0.8, "fader moved up: {v}");
}


/// The piano roll's keys as FL 26 does them (spec: ui/piano-keys.md Â§2, Â§4), sent the way main.rs sends a key (the
/// typing keyboard first, then `App::key` with the repeat flag) to the project those measurements used.
mod piano_keys {
    use super::*;
    use crate::keys::{Key, KeyCode, NamedKey};

    const CTRL: u8 = 1;
    const SHIFT: u8 = 2;
    const ALT: u8 = 4;

    /// A C5 E5 G5 chord at 0, two touching C6, two overlapping D6, an off-grid F5, D5 and C5 (pos, len, key).
    const PLAIN: [(u32, u32, u16); 10] = [
        (0, 96, 60),
        (0, 96, 64),
        (0, 96, 67),
        (384, 48, 72),
        (432, 48, 72),
        (480, 72, 74),
        (520, 72, 74),
        (581, 30, 65),
        (672, 24, 62),
        (800, 48, 60),
    ];

    /// The piano roll alone with the project on channel 0, Line snap (24 ticks), the typing keyboard off and the mouse
    /// over the grid; painted once, as the arrows need the grid.
    fn setup() -> Option<(App, Canvas)> {
        let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(test_project());
        app.state.z = vec![Win::PianoRoll];
        app.state.selected_channel = 0;
        app.state.piano.snap = crate::snap::EditorSnap::Grid(crate::playlist::Snap::Line);
        piano::pattern_mut(&mut app.state.session).notes =
            PLAIN.iter().map(|&(p, l, k)| Note { length: l, key: k, ..Note::step(0, p) }).collect();
        if app.typing_on() {
            app.toggle_typing();
        }
        frame(&mut app, &mut c, None);
        let grid = app.piano_geom().expect("the grid").grid;
        app.mouse_move(grid.cx(), grid.cy());
        assert_eq!(crate::piano_snap::unit(&app.state), Some(24));
        Some((app, c))
    }

    /// One key press (and its release) the way main.rs delivers it; `repeat` = an auto-repeat of a held key.
    fn press(app: &mut App, code: KeyCode, key: Key, mods: u8, repeat: bool) {
        let (ctrl, alt) = (mods & CTRL != 0, mods & ALT != 0);
        app.shift = mods & SHIFT != 0;
        if !app.typing_key(code, true, ctrl, alt) {
            app.repeat = repeat;
            app.key(&key, ctrl, alt);
            app.repeat = false;
        }
        app.typing_key(code, false, ctrl, alt);
        app.shift = false;
    }

    /// A letter key held for `n` key-downs (the first press and `n - 1` repeats).
    fn letter(app: &mut App, l: char, mods: u8, n: usize) {
        let code = match l {
            'a' => KeyCode::KeyA,
            'b' => KeyCode::KeyB,
            'c' => KeyCode::KeyC,
            'd' => KeyCode::KeyD,
            'e' => KeyCode::KeyE,
            'h' => KeyCode::KeyH,
            'i' => KeyCode::KeyI,
            'k' => KeyCode::KeyK,
            'l' => KeyCode::KeyL,
            'm' => KeyCode::KeyM,
            'p' => KeyCode::KeyP,
            'r' => KeyCode::KeyR,
            'u' => KeyCode::KeyU,
            'v' => KeyCode::KeyV,
            'z' => KeyCode::KeyZ,
            _ => unreachable!("add the key"),
        };
        let text = if mods & SHIFT != 0 { l.to_ascii_uppercase() } else { l };
        for i in 0..n {
            press(app, code, Key::Character(text.to_string()), mods, i > 0);
        }
    }

    fn named(app: &mut App, k: NamedKey, mods: u8, n: usize) {
        let code = match k {
            NamedKey::ArrowUp => KeyCode::ArrowUp,
            NamedKey::ArrowDown => KeyCode::ArrowDown,
            NamedKey::ArrowLeft => KeyCode::ArrowLeft,
            NamedKey::ArrowRight => KeyCode::ArrowRight,
            NamedKey::Delete => KeyCode::Delete,
            NamedKey::Enter => KeyCode::Enter,
            _ => unreachable!("add the key"),
        };
        for i in 0..n {
            press(app, code, Key::Named(k), mods, i > 0);
        }
    }

    /// Channel 0's notes as (pos, len, key), sorted.
    fn spans(app: &App) -> Vec<(u32, u32, u16)> {
        let mut v: Vec<(u32, u32, u16)> = piano::notes(&app.state.session)
            .iter()
            .filter(|n| n.channel == 0)
            .map(|n| (n.position, n.length, n.key))
            .collect();
        v.sort_unstable();
        v
    }

    fn select(app: &mut App, pos: u32, key: u16) {
        let i =
            piano::notes(&app.state.session).iter().position(|n| n.position == pos && n.key == key).expect("the note");
        app.state.piano.select(app.state.pattern(), 0, vec![i]);
    }

    fn selected(app: &App) -> Vec<(u32, u16)> {
        let all = piano::notes(&app.state.session);
        let mut v: Vec<(u32, u16)> = app
            .state
            .piano
            .selection(app.state.pattern(), Some(0))
            .iter()
            .map(|&i| (all[i].position, all[i].key))
            .collect();
        v.sort_unstable();
        v
    }

    fn moved(dt: i64, dk: i32) -> Vec<(u32, u32, u16)> {
        let mut v: Vec<(u32, u32, u16)> =
            PLAIN.iter().map(|&(p, l, k)| ((i64::from(p) + dt) as u32, l, (i32::from(k) + dk) as u16)).collect();
        v.sort_unstable();
        v
    }

    /// Held keys (Â§4 rule 1): FL's 5 key-downs of Shift+Up = 5 semitones, 4 of Shift+Right = 4 steps, 3 of Ctrl+B =
    /// 3 copies; a held switch acts once; nothing repeats into the channel rack.
    #[test]
    fn held_keys_repeat_the_moving_and_copying_keys() {
        let Some((mut app, mut _c)) = setup() else { return };
        named(&mut app, NamedKey::ArrowUp, SHIFT, 5);
        assert_eq!(spans(&app), moved(0, 5));
        named(&mut app, NamedKey::ArrowRight, SHIFT, 4);
        assert_eq!(spans(&app), moved(96, 5));
        named(&mut app, NamedKey::ArrowDown, CTRL, 2);
        assert_eq!(spans(&app), moved(96, -19));
        select(&mut app, 896, 41);
        letter(&mut app, 'b', CTRL, 3);
        let copies: Vec<u32> = spans(&app).iter().filter(|n| n.2 == 41 && n.0 >= 800).map(|n| n.0).collect();
        assert_eq!(copies, [896, 944, 992, 1040]);
        // L (PAT / SONG) held: one flip; Ctrl+L held: one legato.
        let song = app.state.song_mode();
        letter(&mut app, 'l', 0, 3);
        assert_eq!(app.state.song_mode(), !song);
        letter(&mut app, 'l', 0, 1);
        app.state.piano.clear_selection();
        letter(&mut app, 'l', CTRL, 1);
        let once = spans(&app);
        app.repeat = true;
        app.shift = false;
        app.key(&Key::Character("l".into()), true, false);
        app.repeat = false;
        assert_eq!(spans(&app), once, "a repeat of Ctrl+L does nothing");
        // The channel rack in front takes the keys: no repeats reach the notes.
        app.state.z = vec![Win::PianoRoll, Win::ChannelRack];
        frame(&mut app, &mut _c, None);
        let rack = crate::views::rack::rect(&app.state);
        app.mouse_move(rack.cx(), rack.cy());
        app.repeat = true;
        app.shift = true;
        app.key(&Key::Named(NamedKey::ArrowUp), false, false);
        app.repeat = false;
        app.shift = false;
        assert_eq!(spans(&app), once);
    }

    /// Delete with nothing selected, Ctrl+A's time selection with Ctrl+B and Ctrl+D, Ctrl+Enter (Â§4 rules 3, 4, 12).
    #[test]
    fn delete_select_all_and_ctrl_enter() {
        let Some((mut app, _c)) = setup() else { return };
        named(&mut app, NamedKey::Delete, 0, 1);
        assert!(spans(&app).is_empty(), "nothing selected: every note goes");
        letter(&mut app, 'z', CTRL, 1);
        assert_eq!(spans(&app), moved(0, 0), "one undo step");
        letter(&mut app, 'a', CTRL, 1);
        assert_eq!(selected(&app).len(), 10);
        assert_eq!(app.state.piano.range, Some((0, 1152)), "bars 1 to 3: the notes end at 848");
        letter(&mut app, 'b', CTRL, 1);
        let mut both = moved(0, 0);
        both.extend(moved(1152, 0));
        both.sort_unstable();
        assert_eq!(spans(&app), both, "the copies move by the pattern's length in bars");
        letter(&mut app, 'd', CTRL, 1);
        assert!(selected(&app).is_empty());
        assert_eq!(app.state.piano.range, None);
        select(&mut app, 800, 60);
        named(&mut app, NamedKey::Enter, CTRL, 1);
        assert_eq!((app.state.piano.range, app.state.session.pat_pos), (Some((800, 848)), 800));
        assert_eq!(selected(&app), [(800, 60)]);
    }

    /// Ctrl+L, Ctrl+U and Ctrl+V as measured (Â§2 "Editing", "Paste"; Â§4 rules 5 to 7).
    #[test]
    fn legato_chop_and_paste() {
        let Some((mut app, _c)) = setup() else { return };
        letter(&mut app, 'l', CTRL, 1);
        let s = spans(&app);
        assert!(s.contains(&(0, 384, 60)) && s.contains(&(581, 91, 65)), "{s:?}");
        assert!(s.contains(&(800, 352, 60)), "the last note: to the end of bar 3");
        letter(&mut app, 'z', CTRL, 1);
        letter(&mut app, 'u', CTRL, 1);
        let s = spans(&app);
        assert!(s.contains(&(581, 24, 65)) && s.contains(&(605, 6, 65)), "{s:?}");
        assert!([520, 544, 568].iter().all(|&t| s.contains(&(t, 24, 74))), "{s:?}");
        letter(&mut app, 'z', CTRL, 1);
        assert_eq!(spans(&app), moved(0, 0));

        // The marker never placed: the note's place in its bar, in bar 1; a second paste onto the first moves a unit.
        select(&mut app, 432, 72);
        letter(&mut app, 'c', CTRL, 1);
        letter(&mut app, 'd', CTRL, 1);
        letter(&mut app, 'v', CTRL, 1);
        assert_eq!(selected(&app), [(48, 72)]);
        letter(&mut app, 'd', CTRL, 1);
        letter(&mut app, 'v', CTRL, 1);
        assert_eq!(selected(&app), [(72, 72)]);
        // C5 from 800 lands at 32, inside the chord's C5: one unit later.
        select(&mut app, 800, 60);
        letter(&mut app, 'c', CTRL, 1);
        letter(&mut app, 'd', CTRL, 1);
        letter(&mut app, 'v', CTRL, 1);
        assert_eq!(selected(&app), [(56, 60)]);
        // Pasting again while that copy is still selected lands on it.
        letter(&mut app, 'v', CTRL, 1);
        assert_eq!(selected(&app), [(56, 60)]);
        assert_eq!(spans(&app).iter().filter(|n| n.0 == 56).count(), 2);
        // A placed marker: there.
        app.state.session.pat_pos = 480;
        app.state.piano.marker_placed = true;
        letter(&mut app, 'v', CTRL, 1);
        assert_eq!(selected(&app), [(480, 60)]);
    }

    /// Shift+E / Shift+P and the other tool letters switch tools with or without the typing keyboard, which takes the
    /// plain letters as notes; Shift+C and Shift+D keep their editing commands (Â§4 rule 16).
    #[test]
    fn shift_letters_switch_tools() {
        let Some((mut app, _c)) = setup() else { return };
        letter(&mut app, 'e', 0, 1);
        assert_eq!(app.state.piano.tool, Tool::Select, "typing keyboard off: E");
        letter(&mut app, 'p', 0, 1);
        assert_eq!(app.state.piano.tool, Tool::Draw, "typing keyboard off: P");
        letter(&mut app, 'e', SHIFT, 1);
        assert_eq!(app.state.piano.tool, Tool::Select, "typing keyboard off: Shift+E");
        letter(&mut app, 'p', SHIFT, 1);
        assert_eq!(app.state.piano.tool, Tool::Draw, "typing keyboard off: Shift+P");

        app.toggle_typing();
        assert!(app.typing_on());
        letter(&mut app, 'e', 0, 1);
        assert_eq!(app.state.piano.tool, Tool::Draw, "typing keyboard on: E plays a note");
        letter(&mut app, 'e', SHIFT, 1);
        assert_eq!(app.state.piano.tool, Tool::Select, "typing keyboard on: Shift+E");
        letter(&mut app, 'p', SHIFT, 1);
        assert_eq!(app.state.piano.tool, Tool::Draw, "typing keyboard on: Shift+P");
        letter(&mut app, 'b', SHIFT, 1);
        assert_eq!(app.state.piano.tool, Tool::Paint);
        letter(&mut app, 'z', SHIFT, 1);
        assert_eq!(app.state.piano.tool, Tool::Zoom);

        letter(&mut app, 'p', SHIFT, 1);
        letter(&mut app, 'd', SHIFT, 1);
        assert_eq!(app.state.piano.tool, Tool::Draw, "Shift+D discards lengths");
        assert!(spans(&app).iter().all(|&(_, l, _)| l == 24), "one snap unit long: {:?}", spans(&app));
        letter(&mut app, 'c', SHIFT, 1);
        assert_eq!(app.state.piano.tool, Tool::Draw, "Shift+C selects a colour");
        assert_eq!(selected(&app).len(), 10);
    }

    /// Alt+arrows, rotation, mute, the selection keys and Shift+K / Shift+H (Â§4 rules 8 to 11, 13, 14).
    #[test]
    fn alt_arrows_rotate_mute_and_select() {
        let Some((mut app, _c)) = setup() else { return };
        named(&mut app, NamedKey::ArrowRight, ALT, 2);
        assert_eq!(spans(&app), moved(2, 0));
        named(&mut app, NamedKey::ArrowUp, ALT, 1);
        assert_eq!(spans(&app), moved(2, 12), "Alt+Up transposes an octave up");
        named(&mut app, NamedKey::ArrowDown, ALT, 1);
        assert_eq!(spans(&app), moved(2, 0), "Alt+Down transposes an octave down");
        named(&mut app, NamedKey::ArrowLeft, ALT, 3);
        assert_eq!(spans(&app), moved(0, 0), "Alt+Left stops at 0");
        named(&mut app, NamedKey::ArrowUp, CTRL | SHIFT, 1);
        assert_eq!(spans(&app), moved(0, 0), "Ctrl+Shift+Up moves no notes");
        named(&mut app, NamedKey::ArrowLeft, CTRL | SHIFT, 1);
        let s = spans(&app);
        assert!(s.contains(&(1128, 96, 60)) && s.contains(&(776, 48, 60)), "the chord wraps to 1152 - 24: {s:?}");
        letter(&mut app, 'z', CTRL, 1);
        assert_eq!(spans(&app), moved(0, 0));

        letter(&mut app, 'm', ALT, 1);
        assert!(piano::notes(&app.state.session).iter().all(|n| n.muted()), "nothing selected: all");
        select(&mut app, 800, 60);
        letter(&mut app, 'm', ALT | SHIFT, 1);
        assert_eq!(piano::notes(&app.state.session).iter().filter(|n| n.muted()).count(), 9);

        letter(&mut app, 'i', SHIFT, 1);
        assert_eq!(selected(&app).len(), 9);
        assert!(!selected(&app).contains(&(800, 60)));
        letter(&mut app, 'r', SHIFT, 1);
        assert_eq!(selected(&app).len(), 1);
        letter(&mut app, 'm', SHIFT, 1);
        assert!((1..=10).contains(&selected(&app).len()));
        letter(&mut app, 'c', SHIFT, 1);
        assert_eq!(selected(&app).len(), 10, "one colour: all");
        assert_eq!(app.state.piano.tool, Tool::Draw, "Shift+C is no tool letter");

        // Shift+K / Shift+H work with the typing keyboard on.
        app.toggle_typing();
        assert!(app.typing_on());
        letter(&mut app, 'k', SHIFT, 1);
        assert_eq!(app.state.selected_channel, 1);
        letter(&mut app, 'h', SHIFT, 1);
        assert_eq!(app.state.selected_channel, 0, "the next channel with notes, wrapping");
    }
}


fn ruler_app(c: &mut Canvas) -> (App, Rect, crate::playlist::PGeom, u32) {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.z = vec![Win::Playlist];
    frame(&mut app, c, None);
    let g = crate::playlist::PGeom::new(&app.state, app.pl_grid().expect("playlist grid"));
    let ruler = hit_rect(&app, &Action::PlRuler);
    let bar = 4 * u32::from(app.state.session.project.ppq);
    (app, ruler, g, bar)
}


fn ruler_press(app: &mut App, c: &mut Canvas, x0: f32, x1: f32, y: f32, right: bool) {
    app.mouse_move(x0, y);
    if right {
        app.mouse_down_right()
    } else {
        app.mouse_down()
    }
    app.mouse_move(x1, y);
    app.mouse_up();
    frame(app, c, None);
}


/// An app whose rack has a hosted plugin channel (Lemon Trio) playing a note in pattern 1, which one playlist clip
/// on track 0 plays.
fn plugin_clip_app() -> (App, u32) {
    use model::{Clip, ClipSource};
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    // The export renders at the output device's rate; hosted plugins run at it.
    app.state.session.plugins.set_rate(Transport::device_rate().unwrap_or(44100));
    app.state.session.project = crate::locked::Locked::new(test_project());
    let row = add_plugin_channel(app.state.session.project.project_mut_for_test(), crate::osc3::LEMON_TRIO);
    let index = app.state.session.plugins.index_of(crate::osc3::LEMON_TRIO).unwrap();
    app.state.session.plugins.create(row, index).unwrap();
    app.state.session.hosted_rows.push(row);
    app.state.session.transport.set_instruments(app.state.session.plugins.instruments());
    let ppq = u32::from(app.state.session.project.ppq);
    let ch = app.state.session.project.channels[row].index;
    app.state.session.project.project_mut_for_test().patterns[0].notes =
        vec![model::Note { length: ppq, ..model::Note::step(ch, 0) }];
    crate::playlist::arr_mut(&mut app.state.session).clips = vec![Clip::new(0, 4 * ppq, 0, ClipSource::Pattern(1))];
    app.state.session.path = Some(std::env::temp_dir().join(format!("os-plugin-render-{}.flp", std::process::id())));
    (app, ppq)
}


/// A playlist with nothing on it (`gone`) to put clips on, and repaint frame by frame, every partial repaint checked
/// against a whole one.
struct ClipBench {
    app: App,
    c: Canvas,
    whole: Canvas,
    gone: Canvas,
    g: crate::playlist::PGeom,
    bar: u32,
}


impl ClipBench {
    fn new() -> Option<Self> {
        let size = || Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        let (mut c, whole, mut gone) = (size(), size(), size());
        let (mut app, _, g, bar) = ruler_app(&mut c);
        frame(&mut app, &mut gone, None);
        Some(Self { app, c, whole, gone, g, bar })
    }

    fn pattern_clip(&self) -> model::Clip {
        model::Clip::new(self.bar, self.bar, 3, model::ClipSource::Pattern(1))
    }

    /// `clips` are what's in the playlist, painted with nothing moving, and the clock runs.
    fn set(&mut self, clips: Vec<model::Clip>) {
        crate::anim::set_clock(false);
        self.app.state.motion.borrow_mut().ripples_over();
        crate::edit::playlist::arr_mut(&mut self.app.state.session).clips = clips;
        self.app.state.playlist.sel.clear();
        self.app.invalidate();
        frame(&mut self.app, &mut self.c, None);
        let _ = self.app.take_damage();
        crate::anim::set_clock(true);
    }

    /// What changed is painted, and then every frame until nothing moves. `probe`'s view of each.
    fn frames<T>(&mut self, what: &str, probe: impl Fn(&Self) -> T) -> Vec<T> {
        let d = self.app.take_damage();
        frame_damage(&mut self.app, &mut self.c, d);
        frame(&mut self.app, &mut self.whole, None);
        assert_same(&self.c, &self.whole, what);
        let mut seen = vec![probe(self)];
        while self.app.animating() {
            self.step(what);
            seen.push(probe(self));
            assert!(seen.len() < 80, "{what} ends");
        }
        seen
    }

    /// A frame on, at 60 Hz.
    fn step(&mut self, what: &str) {
        crate::anim::advance(16);
        self.app.tick();
        let d = self.app.take_damage();
        frame_damage(&mut self.app, &mut self.c, d);
        frame(&mut self.app, &mut self.whole, None);
        assert_same(&self.c, &self.whole, what);
    }

    /// How much a pixel differs from the empty playlist, over its channels.
    fn shows(&self, x: f32, y: f32) -> u32 {
        let px = |c: &Canvas| c.pixmap.pixel(x as u32, y as u32).expect("in the canvas");
        let (a, b) = (px(&self.c), px(&self.gone));
        u32::from(a.red().abs_diff(b.red()))
            + u32::from(a.green().abs_diff(b.green()))
            + u32::from(a.blue().abs_diff(b.blue()))
    }

    /// The playlist's grid as `c` shows it (the rest of the window tells of other things, such as what was edited).
    fn grid_pixels(&self, c: &Canvas) -> Vec<[u8; 3]> {
        let g = self.g.grid;
        let row = |y| (g.x as u32..g.right() as u32).filter_map(move |x| c.pixmap.pixel(x, y));
        (g.y as u32..g.bottom() as u32).flat_map(row).map(|p| [p.red(), p.green(), p.blue()]).collect()
    }

    /// The grid shows what the empty playlist showed.
    fn assert_gone(&self, what: &str) {
        assert!(self.grid_pixels(&self.c) == self.grid_pixels(&self.gone), "{what}");
    }

    /// The first column in `x0..x1` with something on the empty playlist, on row `y`.
    fn left_of(&self, x0: f32, x1: f32, y: f32) -> f32 {
        (x0 as u32..x1 as u32).find(|&x| self.shows(x as f32, y) > 0).expect("a clip on the row") as f32
    }

    /// The last such column, one past it.
    fn right_of(&self, x0: f32, x1: f32, y: f32) -> f32 {
        (x0 as u32..x1 as u32).rfind(|&x| self.shows(x as f32, y) > 0).expect("a clip on the row") as f32 + 1.0
    }

    /// The first row in `y0..y1` with something on the empty playlist, in column `x`.
    fn top_of(&self, y0: f32, y1: f32, x: f32) -> f32 {
        (y0 as u32..y1 as u32).find(|&y| self.shows(x, y as f32) > 0).expect("a clip in the column") as f32
    }

    /// A drag of clip 0 from (x, y) is under way.
    fn drag_move(&mut self, x: f32, y: f32, alt: bool) {
        let orig = vec![(0, crate::edit::playlist::clips(&self.app.state.session)[0])];
        self.app.mouse_move(x, y);
        self.app.alt = alt;
        self.app.drag = Some(Drag::Pl(crate::playlist::PlDrag::Move { x0: x, y0: y, orig, fresh: false }));
    }
}


/// Opens the Toolbars menu on the hint panel and clicks its entry `label`.
fn toolbars_pick(app: &mut App, c: &mut Canvas, label: &str) {
    let at = hit_rect(app, &Action::DragWindow);
    app.mouse_move(at.x + 200.0, 20.0);
    app.mouse_down_right();
    app.mouse_up();
    frame(app, c, None);
    let i = app
        .state
        .playlist
        .popup
        .as_ref()
        .expect("the Toolbars menu")
        .items
        .iter()
        .position(|it| it.label == label)
        .unwrap_or_else(|| panic!("{label}"));
    click(app, c, hit_rect(app, &Action::PlPopup(i)));
}


/// Press at `from`, move half way (painted) and on to `to`, release there.
fn drag_to(app: &mut App, c: &mut Canvas, from: (f32, f32), to: (f32, f32)) {
    app.mouse_move(from.0, from.1);
    app.mouse_down();
    app.mouse_move((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    frame(app, c, None);
    app.mouse_move(to.0, to.1);
    app.mouse_up();
    frame(app, c, None);
}
/// Wait for the project reader, leaving the separate plugin/sample loading stage to the caller.
impl App {
    pub(crate) fn wait_for_project_open(&mut self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while self.opening.is_some() && std::time::Instant::now() < deadline {
            self.opening_tick();
            if self.opening.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        assert!(self.opening.is_none(), "project opening timed out: {:?}", self.project_loading());
    }

    /// Open a project and wait for the reader to adopt it. Opening errors remain test failures.
    pub(crate) fn open_for_test(&mut self, path: std::path::PathBuf) {
        self.open(path.clone());
        self.wait_for_project_open();
        assert!(
            self.state.message.as_deref().is_some_and(|message| message.starts_with("Opened ")),
            "opening {} failed: {:?}",
            path.display(),
            self.state.message
        );
    }

    /// Wait for the reader and the actual sample/plugin loading stage.
    pub(crate) fn wait_for_project_loading(&mut self) {
        self.wait_for_project_open();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while self.loading() && std::time::Instant::now() < deadline {
            self.plugin_tick();
            if self.loading() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        assert!(!self.loading(), "project loading timed out: {:?}", self.project_loading());
    }
}
