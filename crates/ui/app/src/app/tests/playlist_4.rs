// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[test]
fn playlist_tool_selector_uses_the_existing_tools_and_shortcuts() {
    use crate::keys::{Key, NamedKey};
    use crate::playlist::{Cmd, Mark, PlTool};

    let mut canvas = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    if app.typing_on() {
        app.toggle_typing();
    }
    frame(&mut app, &mut canvas, None);
    let trigger = hit_rect(&app, &Action::PlToolMenu);
    let snap = hit_rect(&app, &Action::PlSnap);
    click(&mut app, &mut canvas, trigger);
    let popup = app.state.playlist.popup.as_ref().expect("tool menu opens");
    assert!(popup.is_tool_menu());
    assert_eq!(popup.items.len(), PlTool::ALL.len());
    for (item, tool) in popup.items.iter().zip(PlTool::ALL) {
        let (name, key, _, icon) = tool.presentation();
        assert_eq!(
            (&*item.label, item.key, item.icon, &item.cmd),
            (name, key, Some(icon), &Cmd::Tool(tool))
        );
        assert_eq!(item.mark, Mark::Radio(app.state.playlist.tool == tool));
    }
    let paint = hit_rect(&app, &Action::PlPopup(1));
    click(&mut app, &mut canvas, paint);
    assert_eq!(app.state.playlist.tool, PlTool::Paint);
    assert!(app.state.playlist.popup.is_none());
    assert_eq!(hit_rect(&app, &Action::PlToolMenu), trigger);
    assert_eq!(hit_rect(&app, &Action::PlSnap), snap);

    app.key(&Key::Character("z".into()), false, false);
    frame(&mut app, &mut canvas, None);
    assert_eq!(app.state.playlist.tool, PlTool::Zoom);
    click(&mut app, &mut canvas, trigger);
    assert_eq!(
        app.state.playlist.popup.as_ref().unwrap().items[7].mark,
        Mark::Radio(true)
    );
    app.key(&Key::Named(NamedKey::Escape), false, false);
    frame(&mut app, &mut canvas, None);
    assert!(app.state.playlist.popup.is_none());

    click(&mut app, &mut canvas, trigger);
    click(&mut app, &mut canvas, trigger);
    assert!(
        app.state.playlist.popup.is_none(),
        "the trigger closes its menu"
    );
    click(&mut app, &mut canvas, trigger);
    click(&mut app, &mut canvas, snap);
    assert!(
        app.state.playlist.popup.is_none(),
        "an outside click closes the tool menu"
    );

    click(&mut app, &mut canvas, trigger);
    let row = hit_rect(&app, &Action::PlPopup(2));
    app.mouse_move(row.cx(), row.cy());
    app.key(&Key::Character("s".into()), false, false);
    frame(&mut app, &mut canvas, None);
    assert_eq!(app.state.playlist.tool, PlTool::Slip);
    assert!(
        app.state.playlist.popup.is_none(),
        "a tool shortcut also closes the menu"
    );

    app.toggle_typing();
    click(&mut app, &mut canvas, trigger);
    let popup = app.state.playlist.popup.as_ref().unwrap();
    assert_eq!(popup.items[4].key, "Alt+S");
    assert_eq!(popup.items[4].mark, Mark::Radio(true));
    app.key(&Key::Character("p".into()), false, true);
    frame(&mut app, &mut canvas, None);
    assert_eq!(app.state.playlist.tool, PlTool::Draw);
}

/// Playlist (spec: ui/playlist.md): Draw places / moves / resizes clips, undo, Mute tool, right-click delete,
/// Ctrl+B, time selection + Ctrl+Insert, track LED, automation clip + point, save and reload.
#[test]
fn playlist_editing() {
    use crate::playlist::{self as pl, PlTool};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let grid = app.pl_grid().expect("playlist grid");
    let g = pl::PGeom::new(&app.state, grid);
    let bar = 4 * u32::from(app.state.session.project.ppq);
    // Clicks land 10 px into a cell: Cell places clips at its start (Line would round to the nearest beat).
    app.state.playlist.snap = crate::snap::EditorSnap::Grid(pl::Snap::Cell);
    let at = |t: u32, track: u16| (g.x_of(t as f32) + 10.0, g.y_of(track) + 30.0);
    let drag =
        |app: &mut App, c: &mut Canvas, (x0, y0): (f32, f32), (x1, y1): (f32, f32), right: bool| {
            app.mouse_move(x0, y0);
            if right {
                app.mouse_down_right()
            } else {
                app.mouse_down()
            }
            for i in 1..=10 {
                let k = i as f32 / 10.0;
                app.mouse_move(x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
            }
            app.mouse_up();
            frame(app, c, None);
        };
    let tap = |app: &mut App, c: &mut Canvas, p: (f32, f32), right: bool| drag(app, c, p, p, right);
    let on_track = |app: &App, t: u16| -> Vec<model::Clip> {
        pl::clips(&app.state.session)
            .iter()
            .filter(|c| c.track == t)
            .copied()
            .collect()
    };

    // Draw: a click places the current pattern (one bar when empty).
    tap(&mut app, &mut c, at(0, 0), false);
    tap(&mut app, &mut c, at(2 * bar, 2), false);
    assert_eq!(pl::clips(&app.state.session).len(), 2);
    let a = on_track(&app, 0)[0];
    assert_eq!(
        (a.position, a.length, a.source),
        (0, bar, model::ClipSource::Pattern(1))
    );
    // Drag the body moves (snapped); dragging the right edge resizes.
    drag(
        &mut app,
        &mut c,
        at(0, 0),
        (g.x_of(4.0 * bar as f32) + 10.0, g.y_of(0) + 30.0),
        false,
    );
    assert_eq!(on_track(&app, 0)[0].position, 4 * bar);
    let b = on_track(&app, 2)[0];
    let end = g.x_of(b.end() as f32) - 2.0;
    drag(
        &mut app,
        &mut c,
        (end, g.y_of(2) + 30.0),
        (end + g.bar_w, g.y_of(2) + 30.0),
        false,
    );
    assert_eq!(on_track(&app, 2)[0].length, 2 * bar);
    // Undo restores the length.
    app.key(&Key::Character("z".into()), true, false);
    assert_eq!(on_track(&app, 2)[0].length, bar);
    frame(&mut app, &mut c, None);

    // Mute tool toggles; right-click deletes.
    pl::run(&mut app, pl::Cmd::Tool(PlTool::Mute));
    tap(&mut app, &mut c, at(2 * bar, 2), false);
    assert!(on_track(&app, 2)[0].muted);
    pl::run(&mut app, pl::Cmd::Tool(PlTool::Draw));
    tap(&mut app, &mut c, at(2 * bar, 2), true);
    assert!(on_track(&app, 2).is_empty());

    // Ctrl+A, Ctrl+B duplicates the selection after itself.
    app.key(&Key::Character("a".into()), true, false);
    app.key(&Key::Character("b".into()), true, false);
    let t0: Vec<u32> = on_track(&app, 0).iter().map(|c| c.position).collect();
    assert_eq!(t0.len(), 2, "{t0:?}");
    assert!(t0.contains(&(5 * bar)), "{t0:?}");
    app.key(&Key::Character("d".into()), true, false);
    frame(&mut app, &mut c, None);

    // Right-drag in the ruler selects time; Ctrl+Insert inserts that much space.
    let ruler = hit_rect(&app, &Action::PlRuler);
    drag(
        &mut app,
        &mut c,
        (g.x_of(0.0) + 1.0, ruler.cy()),
        (g.x_of(bar as f32), ruler.cy()),
        true,
    );
    assert_eq!(app.state.playlist.range, Some((0, bar)));
    app.key(&Key::Named(NamedKey::Insert), true, false);
    let mut t0: Vec<u32> = on_track(&app, 0).iter().map(|c| c.position).collect();
    t0.sort_unstable();
    assert_eq!(t0, vec![5 * bar, 6 * bar]);
    frame(&mut app, &mut c, None);
    // One left click in the ruler keeps the time selection; a double click clears it.
    let r = (g.x_of(2.0 * bar as f32), ruler.cy());
    app.state.playlist.last_ruler = None;
    tap(&mut app, &mut c, r, false);
    assert_eq!(
        app.state.playlist.range,
        Some((0, bar)),
        "a single click keeps it"
    );
    tap(&mut app, &mut c, r, false);
    assert_eq!(app.state.playlist.range, None, "a double click clears it");
    tap(&mut app, &mut c, r, false);
    drag(
        &mut app,
        &mut c,
        (g.x_of(0.0) + 1.0, ruler.cy()),
        (g.x_of(bar as f32), ruler.cy()),
        true,
    );
    tap(&mut app, &mut c, r, false);
    assert_eq!(
        app.state.playlist.range,
        Some((0, bar)),
        "a third click starts a new count"
    );
    frame(&mut app, &mut c, None);

    // The track LED mutes the track.
    let led = hit_rect(&app, &Action::PlLed(0));
    tap(&mut app, &mut c, (led.cx(), led.cy()), false);
    assert!(!pl::track_on(&app.state.session, 0));

    // An automation clip (tempo), then a left-click on its curve adds a point.
    app.state.playlist.range = None;
    pl::run(
        &mut app,
        pl::Cmd::CreateAutomation(model::target::TEMPO, "Tempo".into(), 0.5),
    );
    frame(&mut app, &mut c, None);
    let ch = app
        .state
        .session
        .project
        .automations
        .last()
        .unwrap()
        .channel;
    let ac = *pl::clips(&app.state.session)
        .iter()
        .find(|c| c.source == model::ClipSource::Channel(ch))
        .unwrap();
    let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
    let body = g.body(&ac);
    let x = g.x_of((ac.position + ac.length / 4) as f32); // the midpoint is the tension handle
    let n = app
        .state
        .session
        .project
        .automation(ch)
        .unwrap()
        .points
        .len();
    app.mouse_move(x, pl::value_y(body, 0.5));
    app.mouse_down();
    app.mouse_up();
    assert_eq!(
        app.state
            .session
            .project
            .automation(ch)
            .unwrap()
            .points
            .len(),
        n + 1
    );

    // Save (new project) and read back.
    let path = std::env::temp_dir().join(format!("haze-pl-{}.hz", std::process::id()));
    app.save_to(path.clone());
    let back = session::project_io::read(&path)
        .map(|(_, project, _)| project)
        .map_err(|(error, _)| error)
        .expect("read saved project");
    let _ = std::fs::remove_file(&path);
    let arr = back.arrangement().expect("arrangement saved");
    assert_eq!(arr.clips.len(), pl::clips(&app.state.session).len());
    assert!(!arr.tracks[0].enabled);
    assert_eq!(back.automation(ch).map(|a| a.points.len()), Some(n + 1));
}

/// The playlist's tool letters switch its tools with Shift too, typing keyboard on or off (it takes the plain letters
/// as notes); Shift+T and Shift+Z keep Place loop and Zoom to selection (as the piano roll's, spec: ui/piano-keys.md
/// Â§4 rule 16).
#[test]
fn playlist_alt_letters_switch_tools_with_typing_enabled() {
    use crate::playlist::PlTool;
    use crate::keys::{Key, KeyCode};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    // The piano roll behind: a letter the playlist leaves goes on to the piano roll's tools.
    app.state.z = vec![Win::PianoRoll, Win::Playlist];
    assert!(app.pl_focus());
    // One key press the way main.rs delivers it.
    let press = |app: &mut App, code: KeyCode, l: &str, shift: bool| {
        app.shift = shift;
        if !app.typing_key(code, true, false, false) {
            app.key(&Key::Character(l.into()), false, false);
        }
        app.typing_key(code, false, false, false);
        app.shift = false;
    };
    if app.typing_on() {
        app.toggle_typing();
    }
    press(&mut app, KeyCode::KeyE, "e", false);
    assert_eq!(
        app.state.playlist.tool,
        PlTool::Select,
        "typing keyboard off: E"
    );
    press(&mut app, KeyCode::KeyP, "P", true);
    assert_eq!(
        app.state.playlist.tool,
        PlTool::Draw,
        "typing keyboard off: Shift+P"
    );

    app.toggle_typing();
    assert!(app.typing_on());
    let piano = app.state.piano.tool;
    press(&mut app, KeyCode::KeyE, "e", false);
    assert_eq!(
        app.state.playlist.tool,
        PlTool::Draw,
        "typing keyboard on: E plays a note"
    );
    for (code, l, t) in [
        (KeyCode::KeyE, "E", PlTool::Select),
        (KeyCode::KeyB, "B", PlTool::Paint),
        (KeyCode::KeyS, "S", PlTool::Slip),
        (KeyCode::KeyD, "D", PlTool::Delete),
        (KeyCode::KeyY, "Y", PlTool::Playback),
        (KeyCode::KeyP, "P", PlTool::Draw),
        (KeyCode::KeyC, "C", PlTool::Slice),
        (KeyCode::KeyT, "T", PlTool::Mute),
        (KeyCode::KeyZ, "Z", PlTool::Zoom),
    ] {
        assert!(!app.typing_key(code, true, false, true));
        app.key(&Key::Character(l.into()), false, true);
        app.typing_key(code, false, false, true);
        assert_eq!(app.state.playlist.tool, t, "typing keyboard on: Alt+{l}");
        assert!(t.hint(true).contains(&format!("Alt+{l}")));
        assert!(!t.hint(false).contains("Alt+"));
    }
    // Shift+C selects by source; plain C selects Slice when typing is off.
    press(&mut app, KeyCode::KeyC, "C", true);
    assert_eq!(
        app.state.playlist.tool,
        PlTool::Zoom,
        "Shift+C preserves the selected tool"
    );
    app.toggle_typing();
    press(&mut app, KeyCode::KeyC, "c", false);
    assert_eq!(app.state.playlist.tool, PlTool::Slice);
    app.toggle_typing();
    assert_eq!(app.state.piano.tool, piano, "the piano roll's tool stays");
    let tool = app.state.playlist.tool;
    let bar = 4 * u32::from(app.state.session.project.ppq);
    let clip = {
        let clips = &mut crate::edit::playlist::arr_mut(&mut app.state.session).clips;
        let i = clips.len();
        clips.push(model::Clip::new(
            8 * bar,
            bar,
            0,
            model::ClipSource::Pattern(1),
        ));
        i
    };
    app.state.playlist.sel = vec![clip];
    app.state.playlist_scroll.0 = 0.0;
    app.state.playlist.range = Some((8 * bar, 9 * bar));
    press(&mut app, KeyCode::KeyZ, "Z", true);
    assert!(
        app.state.playlist_scroll.0 > 0.0,
        "Shift+Z zooms to the selection"
    );
    assert_eq!(app.state.playlist.tool, tool);
    press(&mut app, KeyCode::KeyT, "T", true);
    let is_loop =
        |m: &model::TimeMarker| m.kind == model::TimeMarker::LOOP && m.position == 8 * bar;
    assert!(
        crate::playlist::markers(&app.state.session)
            .iter()
            .any(is_loop),
        "Shift+T places a loop"
    );
    assert_eq!(app.state.playlist.tool, tool);
    press(&mut app, KeyCode::KeyT, "T", true);
    assert!(
        !crate::playlist::markers(&app.state.session)
            .iter()
            .any(is_loop),
        "Shift+T removes the loop"
    );
}

/// Playlist navigation and editing shortcuts (spec: ui/playlist.md Â§3, Â§3a, Â§4, Â§5, Â§6): Alt+wheel = track
/// height (FL's 6 px steps and limits), Ctrl+wheel and the plain wheel over the ruler = time zoom, End = zoom on
/// selection, Shift+G / Alt+G / Alt+U clip groups (lowest free number, move together, duplicates get their own
/// group, ungroup deselects, saved), Right-Shift+drag slice in Draw, Shift+Tab snap cycle, Ctrl+Insert without a
/// time selection, Ctrl+P / Ctrl+Shift+P switch performance mode, F5 raises, the view saved in the project (event 242).
#[test]
fn playlist_edit_shortcuts_multiple_clips() {
    use crate::keys::{Key, NamedKey};
    use crate::playlist as pl;
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.playlist.reset();
    app.state.z = vec![Win::Playlist];
    pl::arr_mut(&mut app.state.session).clips.clear();
    let bar = 4 * u32::from(app.state.session.project.ppq);
    let a = pl::place(&mut app.state, 0, 0);
    let b = pl::place(&mut app.state, 0, bar);
    for c in &mut pl::arr_mut(&mut app.state.session).clips {
        c.length = bar;
    }
    app.state.playlist.sel = vec![a, b];
    let ch = |app: &mut App, c: &str, ctrl, alt, shift| {
        app.shift = shift;
        app.key(&Key::Character(c.into()), ctrl, alt);
        app.shift = false;
    };
    ch(&mut app, "m", false, true, false);
    assert!(pl::clips(&app.state.session).iter().all(|c| c.muted));
    ch(&mut app, "m", false, true, true);
    assert!(pl::clips(&app.state.session).iter().all(|c| !c.muted));
    ch(&mut app, "g", false, false, true);
    assert!(pl::clips(&app.state.session).iter().all(|c| c.group() != 0));
    ch(&mut app, "g", false, true, false);
    assert!(pl::clips(&app.state.session).iter().all(|c| c.group() == 0));
    app.state.playlist.sel = vec![0, 1];
    app.shift = true;
    app.key(&Key::Named(NamedKey::ArrowDown), false, false);
    app.shift = false;
    assert!(pl::clips(&app.state.session).iter().all(|c| c.track == 1));
    ch(&mut app, "m", false, false, true);
    assert!(app.state.playlist.stretch);
    ch(&mut app, "b", true, false, false);
    assert_eq!(pl::clips(&app.state.session).len(), 4);
    ch(&mut app, "z", true, false, false);
    assert_eq!(pl::clips(&app.state.session).len(), 2);
    app.state.playlist.sel = vec![0, 1];
    ch(&mut app, "g", true, false, false);
    assert_eq!(
        pl::clips(&app.state.session).len(),
        1,
        "pattern clips merge"
    );
    ch(&mut app, "z", true, false, false);
    assert_eq!(pl::clips(&app.state.session).len(), 2);
    app.state.playlist.range = Some((bar, 2 * bar));
    app.key(&Key::Named(NamedKey::Insert), true, false);
    app.key(&Key::Named(NamedKey::Delete), true, false);
    assert_eq!(pl::clips(&app.state.session).len(), 2);
}

#[test]
fn playlist_selection_navigation_and_slice_shortcuts() {
    use crate::keys::{Key, NamedKey};
    use crate::playlist as pl;
    let mut canvas = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.playlist.reset();
    app.state.z = vec![Win::Playlist];
    pl::arr_mut(&mut app.state.session).clips.clear();
    let beat = u32::from(app.state.session.project.ppq);
    let a = pl::place(&mut app.state, 0, 0);
    let b = pl::place(&mut app.state, 1, 2 * beat);
    let c = pl::place(&mut app.state, 2, 0);
    pl::arr_mut(&mut app.state.session).clips[a].length = 4 * beat;
    pl::arr_mut(&mut app.state.session).clips[c].source = model::ClipSource::Channel(0);
    frame(&mut app, &mut canvas, None);
    app.state.playlist.sel = vec![a];
    app.shift = true;
    app.key(&Key::Character("c".into()), false, false);
    assert!(app.state.playlist.sel.contains(&a) && app.state.playlist.sel.contains(&b));
    assert!(!app.state.playlist.sel.contains(&c));
    app.key(&Key::Character("i".into()), false, false);
    assert_eq!(app.state.playlist.sel, vec![c]);
    app.shift = false;
    app.key(&Key::Named(NamedKey::Enter), true, false);
    let clip = pl::clips(&app.state.session)[c];
    assert_eq!(app.state.playlist.range, Some((clip.position, clip.end())));
    app.state.session.song_pos = beat;
    app.key(&Key::Named(NamedKey::Home), false, false);
    assert_eq!(app.state.session.song_pos, 0);
    app.state.playlist.snap = crate::snap::EditorSnap::Grid(pl::Snap::Beat);
    let grid = app.pl_grid().unwrap();
    let g = pl::PGeom::new(&app.state, grid);
    app.mouse = (g.x_of(beat as f32), g.y_of(0) + 10.0);
    let before = pl::clips(&app.state.session).len();
    app.key(&Key::Named(NamedKey::Insert), false, false);
    assert_eq!(
        pl::clips(&app.state.session).len(),
        before + 1,
        "mouse={:?} grid={grid:?} track={} clips={:?} focus={}",
        app.mouse,
        g.track_at(app.mouse.1),
        pl::clips(&app.state.session),
        app.pl_focus()
    );
    app.key(&Key::Character("z".into()), true, false);
    assert_eq!(pl::clips(&app.state.session).len(), before);
    let i = pl::clips(&app.state.session)
        .iter()
        .position(|c| c.track == 1)
        .unwrap();
    pl::arr_mut(&mut app.state.session).clips[i].position = beat + 1;
    app.state.playlist.sel = vec![i];
    app.shift = true;
    app.key(&Key::Character("q".into()), false, false);
    assert_ne!(pl::clips(&app.state.session)[i].position, beat + 1);
    app.shift = false;
}

#[test]
fn playlist_keybinds() {
    use crate::playlist::{self as pl, Snap};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.playlist.row_h = pl::ROW_H;
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let grid = app.pl_grid().expect("playlist grid");
    let g = pl::PGeom::new(&app.state, grid);
    let bar = 4 * u32::from(app.state.session.project.ppq);
    // Clicks land 10 px into a cell: Cell places clips at its start (Line would round to the nearest beat).
    app.state.playlist.snap = crate::snap::EditorSnap::Grid(pl::Snap::Cell);
    let at = |t: u32, track: u16| (g.x_of(t as f32) + 10.0, g.y_of(track) + 30.0);
    let drag = |app: &mut App, c: &mut Canvas, (x0, y0): (f32, f32), (x1, y1): (f32, f32)| {
        app.mouse_move(x0, y0);
        app.mouse_down();
        for i in 1..=10 {
            let k = i as f32 / 10.0;
            app.mouse_move(x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
        }
        app.mouse_up();
        frame(app, c, None);
    };
    let on_track = |app: &App, t: u16| -> Vec<model::Clip> {
        let mut v: Vec<model::Clip> = pl::clips(&app.state.session)
            .iter()
            .filter(|c| c.track == t)
            .copied()
            .collect();
        v.sort_by_key(|c| c.position);
        v
    };

    // Shift+Tab cycles Line, Cell, Beat, Bar, none; from Main (the default) it goes to Line.
    app.state.playlist.snap = crate::snap::EditorSnap::Main;
    app.shift = true;
    let mut seen = Vec::new();
    for _ in 0..6 {
        app.key(&Key::Named(NamedKey::Tab), false, false);
        seen.push(app.state.playlist.snap);
    }
    app.shift = false;
    let grid_of = crate::snap::EditorSnap::Grid;
    assert_eq!(
        seen,
        vec![
            grid_of(Snap::Line),
            grid_of(Snap::Cell),
            grid_of(Snap::Beat),
            grid_of(Snap::Bar),
            grid_of(Snap::None),
            grid_of(Snap::Line)
        ]
    );
    app.state.playlist.snap = grid_of(Snap::Cell);

    // Two clips, grouped with Shift+G: they select and move as one.
    drag(&mut app, &mut c, at(0, 0), at(0, 0));
    drag(&mut app, &mut c, at(bar, 1), at(bar, 1));
    assert_eq!(pl::clips(&app.state.session).len(), 2);
    app.key(&Key::Character("a".into()), true, false);
    app.shift = true;
    app.key(&Key::Character("G".into()), false, false);
    app.shift = false;
    let groups: Vec<u16> = pl::clips(&app.state.session)
        .iter()
        .map(|c| c.group())
        .collect();
    assert!(groups[0] != 0 && groups[0] == groups[1], "{groups:?}");
    app.key(&Key::Character("d".into()), true, false);
    drag(
        &mut app,
        &mut c,
        at(0, 0),
        (g.x_of(2.0 * bar as f32) + 10.0, g.y_of(0) + 30.0),
    );
    assert_eq!(
        (on_track(&app, 0)[0].position, on_track(&app, 1)[0].position),
        (2 * bar, 3 * bar),
        "the group moved together"
    );
    assert_eq!(
        app.state.playlist.sel.len(),
        2,
        "clicking a grouped clip selects its group"
    );
    // A duplicate is a group of its own; the copy keeps the shape.
    app.key(&Key::Character("b".into()), true, false);
    let (orig, copy) = (on_track(&app, 0)[0], on_track(&app, 0)[1]);
    assert_eq!(
        (orig.group(), copy.group(), on_track(&app, 1)[1].group()),
        (1, 2, 2),
        "the copy takes the lowest free number"
    );
    // The group survives saving.
    let path = std::env::temp_dir().join(format!("haze-pl-groups-{}.hz", std::process::id()));
    app.save_to(path.clone());
    let back = session::project_io::read(&path)
        .map(|(_, project, _)| project)
        .map_err(|(error, _)| error)
        .expect("read saved project");
    let _ = std::fs::remove_file(&path);
    let saved: Vec<u16> = back
        .arrangement()
        .unwrap()
        .clips
        .iter()
        .map(|c| c.group())
        .collect();
    assert_eq!(
        saved.iter().filter(|&&g| g == orig.group()).count(),
        2,
        "{saved:?}"
    );
    // Alt+G and Alt+U take groups apart.
    app.key(&Key::Character("d".into()), true, false);
    app.state.playlist.last_clip = None; // not a double click
    drag(&mut app, &mut c, at(2 * bar, 0), at(2 * bar, 0));
    app.key(&Key::Character("g".into()), false, true);
    assert_eq!(on_track(&app, 0)[0].group(), 0);
    assert_eq!(on_track(&app, 1)[0].group(), 0);
    assert!(
        app.state.playlist.sel.is_empty(),
        "ungrouping deselects the clips, as in FL"
    );
    // A new group takes the lowest number no clip uses: group 2 left, group 1 free again.
    app.key(&Key::Character("a".into()), true, false);
    let loose: Vec<usize> = (0..pl::clips(&app.state.session).len())
        .filter(|&i| pl::clips(&app.state.session)[i].group() == 0)
        .collect();
    app.state.playlist.sel = loose;
    app.shift = true;
    app.key(&Key::Character("G".into()), false, false);
    app.shift = false;
    assert_eq!(
        (on_track(&app, 0)[0].group(), on_track(&app, 1)[0].group()),
        (1, 1)
    );
    app.key(&Key::Character("a".into()), true, false);
    app.key(&Key::Character("u".into()), false, true);
    assert!(pl::clips(&app.state.session).iter().all(|c| c.group() == 0));
    app.key(&Key::Character("d".into()), true, false);

    // End zooms on the selection (all clips when none is selected).
    app.state.playlist.sel = vec![
        pl::clips(&app.state.session)
            .iter()
            .position(|c| c.track == 0 && c.position == 2 * bar)
            .unwrap(),
    ];
    app.key(&Key::Named(NamedKey::End), false, false);
    assert!(
        (app.state.playlist_bar_w - pl::MAX_BAR_W.min(grid.w)).abs() < 0.01,
        "one bar fills the view: {}",
        app.state.playlist_bar_w
    );
    assert!((app.state.playlist_scroll.0 - 2.0 * app.state.playlist_bar_w).abs() < 0.01);
    assert_eq!(
        app.state.playlist.row_h,
        pl::ROW_MAX,
        "one selected track fills the view's height (up to the maximum)"
    );
    app.state.playlist.row_h = pl::ROW_H;
    app.state.playlist_bar_w = crate::views::playlist::BAR_W;
    app.state.playlist_scroll = (0.0, 0.0);
    app.state.playlist.sel.clear();
    frame(&mut app, &mut c, None);

    // Right-Shift+drag across clips from empty grid (Draw tool) slices them; no clip is placed. The left Shift
    // does not start a slice (FL places a clip there).
    let g = pl::PGeom::new(&app.state, grid);
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements[0]
        .clips
        .push(model::Clip::new(
            0,
            2 * bar,
            4,
            model::ClipSource::Pattern(1),
        ));
    let n = pl::clips(&app.state.session).len();
    app.shift = true;
    app.mouse_move(g.x_of(bar as f32), g.y_of(3) + 30.0);
    app.mouse_down();
    assert!(
        !matches!(app.state.playlist.overlay, Some(pl::Overlay::Slice { .. })),
        "left Shift: no slice"
    );
    app.mouse_up();
    // Shift let go first: Ctrl+Shift+Z would redo.
    app.shift = false;
    app.key(&Key::Character("z".into()), true, false);
    assert_eq!(pl::clips(&app.state.session).len(), n);
    app.shift = true;
    app.rshift = true;
    drag(
        &mut app,
        &mut c,
        (g.x_of(bar as f32), g.y_of(3) + 30.0),
        (g.x_of(bar as f32), g.y_of(5) + 30.0),
    );
    app.shift = false;
    app.rshift = false;
    assert_eq!(pl::clips(&app.state.session).len(), n + 1);
    assert_eq!(
        on_track(&app, 4)
            .iter()
            .map(|c| (c.position, c.length))
            .collect::<Vec<_>>(),
        vec![(0, bar), (bar, bar)]
    );

    // Alt+wheel (headers, ruler or grid) changes the track height by 6 px a notch, 16..280 px; Ctrl+wheel over the
    // headers and the plain wheel over the ruler zoom time.
    let header = hit_rect(&app, &Action::PlHeader(2));
    app.mouse_move(header.cx(), header.cy());
    let w0 = app.state.playlist_bar_w;
    app.alt = true;
    app.wheel(0.0, 2.0, false, false);
    let h = app.state.playlist.row_h;
    assert_eq!(
        (h, app.state.playlist_bar_w),
        (pl::ROW_H + 12.0, w0),
        "taller tracks, same zoom"
    );
    frame(&mut app, &mut c, None);
    let g = pl::PGeom::new(&app.state, grid);
    assert_eq!(g.rows.top(3), 3.0 * h);
    assert_eq!(g.clip_rect(&on_track(&app, 4)[0]).h, h - 3.0);
    assert!(
        hit_rect(&app, &Action::PlLed(0)).bottom() <= g.y_of(0) + h,
        "the LED stays inside its row"
    );
    for _ in 0..60 {
        app.wheel(0.0, -1.0, false, false);
    }
    assert_eq!(app.state.playlist.row_h, pl::ROW_MIN);
    frame(&mut app, &mut c, None);
    let g = pl::PGeom::new(&app.state, grid);
    assert!(
        hit_rect(&app, &Action::PlLed(0)).bottom() <= g.y_of(0) + pl::ROW_MIN,
        "the LED fits the smallest row"
    );
    app.state.playlist_scroll = (0.0, 0.0);
    frame(&mut app, &mut c, None);
    let grid_pt = (g.x_of(20.0 * bar as f32), g.y_of(2) + 5.0);
    app.mouse_move(grid_pt.0, grid_pt.1);
    for _ in 0..60 {
        app.wheel(0.0, 1.0, false, false);
    }
    app.alt = false;
    assert_eq!(
        app.state.playlist.row_h,
        pl::ROW_MAX,
        "Alt+wheel over the grid, up to the maximum"
    );
    app.state.playlist.row_h = pl::ROW_H;
    app.state.playlist_scroll = (0.0, 0.0);
    frame(&mut app, &mut c, None);
    let header = hit_rect(&app, &Action::PlHeader(2));
    app.mouse_move(header.cx(), header.cy());
    app.wheel(0.0, 1.0, false, true);
    app.ease_to_end();
    assert!(
        app.state.playlist_bar_w > w0 && app.state.playlist.row_h == pl::ROW_H,
        "Ctrl+wheel over the headers zooms time"
    );
    app.state.playlist_bar_w = w0;
    app.state.playlist_scroll = (0.0, 0.0);
    frame(&mut app, &mut c, None);
    let ruler = hit_rect(&app, &Action::PlRuler);
    app.mouse_move(ruler.cx(), ruler.cy());
    app.wheel(0.0, 1.0, false, false);
    app.ease_to_end();
    assert!(
        app.state.playlist_bar_w > w0,
        "the plain wheel over the ruler zooms in"
    );
    app.alt = true;
    let w1 = app.state.playlist_bar_w;
    app.wheel(0.0, 1.0, false, false);
    app.alt = false;
    assert_eq!(
        (app.state.playlist_bar_w, app.state.playlist.row_h),
        (w1, pl::ROW_H + 6.0),
        "Alt+wheel over the ruler: track height"
    );
    app.state.playlist.row_h = pl::ROW_H;
    app.state.playlist_bar_w = w0;
    app.state.playlist_scroll = (0.0, 0.0);

    // Ctrl+Insert without a time selection inserts one bar at the song position.
    app.state.playlist.range = None;
    app.state.session.song_pos = bar;
    let before: Vec<u32> = on_track(&app, 4).iter().map(|c| c.position).collect();
    app.key(&Key::Named(NamedKey::Insert), true, false);
    let after: Vec<u32> = on_track(&app, 4).iter().map(|c| c.position).collect();
    assert_eq!((before, after), (vec![0, bar], vec![0, 2 * bar]));

    // Ctrl+P and Ctrl+Shift+P switch performance mode (spec: ui/performance-mode.md Â§1).
    // Ctrl+P switches performance mode (spec: ui/performance-mode.md §1), while Ctrl+Shift+P opens Command Palette.
    app.key(&Key::Character("p".into()), true, false);
    assert_eq!(
        (
            app.state.message.as_deref(),
            app.state.session.project.performance
        ),
        (Some("Performance mode: on"), Some(true))
    );
    app.key(&Key::Character("p".into()), true, false);
    assert_eq!(
        (
            app.state.message.as_deref(),
            app.state.session.project.performance
        ),
        (Some("Performance mode: off"), Some(false))
    );
    app.shift = true;
    app.key(&Key::Character("P".into()), true, false);
    app.shift = false;
    assert!(app.state.cmd_palette.open);
    app.close_command_palette();

    // The track height, time zoom and scroll are saved with the project and come back when it opens.
    app.state.playlist.row_h = 60.0;
    app.state.playlist_bar_w = 90.0;
    app.state.playlist_scroll = (180.0, 24.0);
    let path = std::env::temp_dir().join(format!("haze-pl-view-{}.hz", std::process::id()));
    app.save_to(path.clone());
    let back = session::project_io::read(&path)
        .map(|(_, project, _)| project)
        .map_err(|(error, _)| error)
        .expect("read saved project");
    let v = back.playlist_view.expect("view saved");
    assert_eq!((v.row_px(), v.height(), v.scroll_y()), (60, 22, 24));
    assert!(
        (v.ticks_per_px() - f64::from(bar) / 90.0).abs() < 1e-9
            && (v.left() - 180.0 * f64::from(bar) / 90.0).abs() < 1e-6
    );
    app.state.playlist.row_h = pl::ROW_H;
    app.state.playlist_bar_w = w0;
    app.state.playlist_scroll = (0.0, 0.0);
    app.open(path.clone());
    let _ = std::fs::remove_file(&path);
    assert_eq!(app.state.playlist.row_h, 60.0);
    assert!(
        (app.state.playlist_bar_w - 90.0).abs() < 1e-3
            && (app.state.playlist_scroll.0 - 180.0).abs() < 1e-2
    );
    assert_eq!(app.state.playlist_scroll.1, 24.0);
    app.state.z = vec![Win::Playlist];

    // F5 brings a covered playlist to the front.
    app.state.z = vec![Win::Playlist, Win::Mixer];
    app.key(&Key::Named(NamedKey::F5), false, false);
    assert_eq!(app.state.z.last(), Some(&Win::Playlist));
    assert!(app.state.shown(Win::Playlist));
}

/// Look check for playlist states (markers, time selection, selected / muted clips, automation points,
/// options menu with a submenu): `OS_SHOT_DIR=dir cargo test -p app playlist_shots -- --ignored`.
#[test]
#[ignore]
fn playlist_shots() {
    use crate::playlist as pl;
    let Some(dir) = std::env::var_os("OS_SHOT_DIR") else {
        return;
    };
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.z = vec![Win::Playlist];
    app.state.session.project.project_mut_for_test().patterns[0].notes = (0..16)
        .map(|i| Note {
            length: 24,
            key: 60 + (i % 5) as u16 * 2,
            ..Note::step(0, i * 48)
        })
        .collect();
    let bar = 4 * u32::from(app.state.session.project.ppq);
    {
        let a = pl::arr_mut(&mut app.state.session);
        for k in 0..4 {
            a.clips.push(model::Clip::new(
                k * 2 * bar,
                2 * bar,
                0,
                model::ClipSource::Pattern(1),
            ));
        }
        a.clips[1].muted = true;
        a.markers.push(model::TimeMarker::new(2 * bar, "Drop"));
        a.tracks[1].color = Some(model::Rgb::new(0x90, 0x58, 0x87));
        a.tracks[1].name = Some("Vocals".into());
    }
    app.state.playlist.sel = vec![2];
    app.state.playlist.range = Some((bar, 3 * bar));
    pl::run(
        &mut app,
        pl::Cmd::CreateAutomation(model::target::TEMPO, "Tempo".into(), 0.3),
    );
    let ch = app
        .state
        .session
        .project
        .automations
        .last()
        .unwrap()
        .channel;
    pl::add_point(&mut app.state.session, ch, 6.0, 0.9);
    pl::add_point(&mut app.state.session, ch, 11.0, 0.1);
    app.state.playlist.range = None;
    frame(&mut app, &mut c, None);
    app.state.playlist.hover_clip = pl::clips(&app.state.session)
        .iter()
        .position(|c| c.source == model::ClipSource::Channel(ch));
    let mut popup = pl::options_menu(&app.state, 220.0, 105.0);
    popup.sub = Some(0);
    app.state.playlist.popup = Some(popup);
    frame(&mut app, &mut c, None);
    let dir = std::path::PathBuf::from(dir);
    c.pixmap.save_png(dir.join("pl_states.png")).unwrap();
    // Track heights (Alt+wheel): tall and the minimum.
    app.state.playlist.popup = None;
    for (h, name) in [
        (96.0, "pl_rows_tall.png"),
        (pl::ROW_MIN, "pl_rows_short.png"),
    ] {
        app.state.playlist.row_h = h;
        frame(&mut app, &mut c, None);
        c.pixmap.save_png(dir.join(name)).unwrap();
    }
    // The picker's three lists with tall items (a right-drag on its scroll bar, ui/scroll-bars.md Â§3), in both
    // designs. The audio clip's waveform is made up.
    app.state.playlist.row_h = pl::ROW_H;
    app.add_clip_channel(ChannelKind::AudioClip);
    let audio = app
        .state
        .session
        .project
        .project_mut_for_test()
        .channels
        .iter_mut()
        .rfind(|c| c.kind == ChannelKind::AudioClip)
        .unwrap();
    audio.sample_path = Some("shot.wav".into());
    let peaks = (0..400)
        .map(|i| (i as f32 / 9.0).sin().abs() * (1.0 - i as f32 / 400.0))
        .map(|a| (-a, a))
        .collect();
    let wave = pl::Wave::new(44100, 400 * 64, 64, peaks);
    app.state
        .session
        .samples
        .waves
        .borrow_mut()
        .insert("shot.wav".into(), Some(std::rc::Rc::new(wave)));
    {
        let name = "citrus";
        for (kind, list) in [
            (pl::PickKind::Pattern, "patterns"),
            (pl::PickKind::Audio, "audio"),
            (pl::PickKind::Automation, "automation"),
        ] {
            app.state.playlist.picker = kind;
            app.state.playlist.pick_rows[kind as usize] = 90.0;
            frame(&mut app, &mut c, None);
            c.pixmap
                .save_png(dir.join(format!("pl_pick_{list}_{name}.png")))
                .unwrap();
        }
    }
}

/// An automation clip's channel window (spec: audio/automation.md "Range", "The LFO"): a new clip's range is 0..1
/// (its pan knob the minimum at 0, its volume knob the maximum at 1); the LFO's switch and mode flip on a click and
/// its knobs turn, each an undo step; everything saves into the project and loads back.
#[test]
fn automation_clip_window_sets_range_and_lfo() {
    use crate::knobs::{KnobId, LfoKnob};
    use views::menus::{item_at, PLUGINS_MENU};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let entry = |label: &str| {
        (0..)
            .find(|&i| item_at(PLUGINS_MENU, i).is_some_and(|it| it.label == label))
            .unwrap()
    };
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.wins.iter_mut().for_each(|w| w.maxed = false);
    app.menu_item(PLUGINS_MENU, entry("Automation clip"));
    let row = app.state.session.project.channels.len() - 1;
    let ch = app.state.session.project.channels[row].clone();
    assert_eq!(
        (ch.pan, ch.volume),
        (-1.0, 1.0),
        "a new clip's range is 0..1"
    );
    assert!(app.state.shown(Win::Plugin) && app.state.plugin_channel == row);
    frame(&mut app, &mut c, None);
    assert_eq!(app.state.knob_text(KnobId::ChanPan(row)), "Minimum: 0%");
    assert_eq!(app.state.knob_text(KnobId::ChanVol(row)), "Maximum: 100%");
    assert_eq!(
        app.state.knob_text(KnobId::AutoLfo(row, LfoKnob::On)),
        "LFO: off"
    );
    assert_eq!(
        app.state.knob_text(KnobId::AutoLfo(row, LfoKnob::Speed)),
        "LFO speed: 1.00 cycles per beat"
    );
    let lfo = |app: &App| {
        app.state
            .session
            .project
            .automation(ch.index)
            .unwrap()
            .lfo
            .clone()
    };
    let steps = app.state.session.history.done();

    // The switch and the mode: a click flips each.
    for k in [LfoKnob::On, LfoKnob::Mode] {
        let r = hit_rect(&app, &Action::Knob(KnobId::AutoLfo(row, k)));
        click(&mut app, &mut c, r);
    }
    assert_eq!(
        (lfo(&app).switch, lfo(&app).mode),
        (-1, 0),
        "on; the untargeted clip's mode was add, now multiply"
    );
    // Amount: dragged up by 64 px at the default rate.
    let id = KnobId::AutoLfo(row, LfoKnob::Amount);
    let r = hit_rect(&app, &Action::Knob(id));
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    app.mouse_move(r.cx(), r.cy() - 128.0);
    app.mouse_up();
    frame(&mut app, &mut c, None);
    assert_eq!(
        lfo(&app).amount,
        64 + (128.0 * id.drag_rate() * 128.0).round() as i32
    );
    // The range: the minimum up to 25 %, through the window's MIN knob.
    let r = hit_rect(&app, &Action::Knob(KnobId::ChanPan(row)));
    assert!(
        app.state.plugin_pos.1 < r.y,
        "the knob is in the channel window"
    );
    app.state.set_knob(KnobId::ChanPan(row), 0.25);
    assert_eq!(app.state.session.project.channels[row].pan, -0.5);
    assert_eq!(model::clip_lfo::range(-0.5, 1.0), (0.25, 0.75));
    // Each change is an undo step; undo puts them back.
    assert_eq!(app.state.session.history.done(), steps + 3);
    crate::history_ui::undo(&mut app.state);
    assert_eq!(lfo(&app).amount, 64);
    crate::history_ui::undo(&mut app.state);
    assert_eq!(lfo(&app).mode, 1);
    crate::history_ui::redo(&mut app.state);
    crate::history_ui::redo(&mut app.state);
    // Middle click: the minimum goes back to 0, not to the centre.
    app.state.reset_knob(KnobId::ChanPan(row));
    assert_eq!(app.state.session.project.channels[row].pan, -1.0);
    app.state.set_knob(KnobId::ChanPan(row), 0.25);
    app.state
        .set_knob(KnobId::AutoLfo(row, LfoKnob::Pulse), 0.75);
    // Saved and loaded back: the levels as the range, the LFO's fields as set.
    let path = std::env::temp_dir().join(format!("os_clip_lfo_{}.hz", std::process::id()));
    app.save_to(path.clone());
    let back = session::project_io::read(&path)
        .map(|(_, project, _)| project)
        .map_err(|(error, _)| error)
        .expect("read saved project");
    let _ = std::fs::remove_file(&path);
    let bc = back.channels.iter().find(|x| x.index == ch.index).unwrap();
    assert_eq!((bc.pan, bc.volume), (-0.5, 1.0));
    let want = lfo(&app);
    assert_eq!((want.switch, want.mode, want.pulse_width), (-1, 0, 64));
    assert_eq!(back.automation(ch.index).unwrap().lfo, want);
}
