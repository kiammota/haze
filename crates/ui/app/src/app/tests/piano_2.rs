// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Same with right-drag erasing and note moves while playing (needs an audio device).
#[test]
#[ignore]
fn app_erased_notes_stop_playing() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    frame(&mut app, &mut c, None);
    let g = app.piano_geom().unwrap();
    let y = g.y_of(64) + 8.0;
    // Draw notes by clicking, while playing.
    app.act(Action::Play);
    for i in 0..8 {
        app.mouse_move(g.x_of((i * 48) as f32) + 2.0, y);
        app.mouse_down();
        app.mouse_move(g.x_of((i * 48) as f32) + 2.0, y + 18.0 * (i % 3) as f32);
        app.mouse_up();
        frame(&mut app, &mut c, None);
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    for _ in 0..60 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        app.tick();
    }
    assert!(
        !app.state.session.transport.sounding().is_empty()
            || app.state.session.transport.peaks().0 > 0.0,
        "playing notes"
    );
    // Right-drag across all rows to erase.
    frame(&mut app, &mut c, None);
    let g = app.piano_geom().unwrap();
    for key in (55..=70).rev() {
        let yy = g.y_of(key) + 8.0;
        if !g.grid.contains(g.grid.x + 2.0, yy) {
            continue;
        }
        app.mouse_move(g.grid.x + 2.0, yy);
        app.mouse_down_right();
        for i in 0..120 {
            app.mouse_move(g.grid.x + 2.0 + i as f32 * 4.0, yy);
            if i % 8 == 0 {
                app.tick();
            }
        }
        app.mouse_up();
        frame(&mut app, &mut c, None);
    }
    let ch = piano::channel(&app.state);
    assert!(
        piano::notes(&app.state.session)
            .iter()
            .all(|n| Some(n.channel) != ch),
        "{:?}",
        piano::notes(&app.state.session)
    );
    let mut loud = 0;
    for i in 0..150 {
        std::thread::sleep(std::time::Duration::from_millis(16));
        app.tick();
        if i > 20 && !app.state.session.transport.sounding().is_empty() {
            loud += 1;
        }
    }
    assert_eq!(
        loud,
        0,
        "erased notes still sounding: {:?}",
        app.state.session.transport.sounding()
    );
}

/// The pitch lane's own scroll bar (spec: ui/piano-roll.md Â§7b): arrows move the window 455 cents, it stops at
/// Â±4800 cents, the bar and the arrows agree, and points drawn after scrolling take the scrolled value.
#[test]
fn pitch_lane_scrolls() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    app.state.piano.lane = piano::Lane::ChanPitch;
    frame(&mut app, &mut c, None);
    assert_eq!(app.state.piano.pitch_center, 0);
    for _ in 0..3 {
        app.act(Action::PitchStep(1));
    }
    assert_eq!(app.state.piano.pitch_center, 1365);
    for _ in 0..40 {
        app.act(Action::PitchStep(1));
    }
    assert_eq!(
        app.state.piano.pitch_center,
        piano::PITCH_RANGE - 241,
        "stops at the top of the range"
    );
    for _ in 0..40 {
        app.act(Action::PitchStep(-1));
    }
    assert_eq!(app.state.piano.pitch_center, -(piano::PITCH_RANGE - 241));

    // The bar maps to the same window: the thumb at the top is the top of the range.
    app.state.piano.pitch_center = 0;
    frame(&mut app, &mut c, None);
    assert!(
        app.bar(Scroll::PitchY).is_some(),
        "the lane has a scroll bar"
    );
    app.scroll_set(Scroll::PitchY, 0.0);
    assert_eq!(app.state.piano.pitch_center, piano::PITCH_RANGE - 241);
    assert_eq!(app.scroll_get(Scroll::PitchY), 0.0);
    app.state.piano.pitch_center = 1365;

    // A press at the middle of the panel sets a point at about the window's centre value.
    frame(&mut app, &mut c, None);
    let g = app.piano_geom().unwrap();
    let panel = app.piano_panel.unwrap();
    app.mouse_move(g.x_of(48.0) + 1.0, panel.y + panel.h / 2.0);
    app.mouse_down();
    app.mouse_up();
    let v = piano::controls(&app.state.session)
        .iter()
        .find(|p| p.param() == model::ControlPoint::PITCH)
        .map(|p| p.value);
    assert!(v.is_some_and(|v| (v - 1365).abs() <= 2), "{v:?}");
}

/// A double right click on a ghost note makes its channel the piano roll's; one right click doesn't. A pattern clip
/// opened from the arranger shows its first channel with notes, not the one shown last.
#[test]
fn ghost_note_double_right_click_and_pattern_open() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 1;
    app.state.piano.scroll_x = 0.0;
    frame(&mut app, &mut c, None);
    let g = app.piano_geom().unwrap();
    let (x, y) = (g.x_of(96.0) + 4.0, g.y_of(60) + 4.0);
    app.mouse_move(x, y);
    app.mouse_down();
    app.mouse_up();
    assert_eq!(piano::notes(&app.state.session).len(), 1, "a note on Clap");
    app.state.selected_channel = 3;
    frame(&mut app, &mut c, None);
    let right = |app: &mut App, c: &mut Canvas| {
        app.mouse_move(x, y);
        app.mouse_down_right();
        app.mouse_up_from(None);
        frame(app, c, None);
    };
    // Channel 3's notes all selected, with a time selection over them (issue #396).
    let mut own = piano::notes(&app.state.session)[0];
    own.channel = app.state.session.project.channels[3].index;
    own.position = 384;
    piano::pattern_mut(&mut app.state.session).notes.push(own);
    frame(&mut app, &mut c, None);
    let (pat, ch3) = (app.state.pattern(), own.channel);
    app.state.piano.select(pat, ch3, vec![1]);
    app.state.piano.range = Some((0, 768));
    right(&mut app, &mut c);
    assert_eq!(app.state.selected_channel, 3, "one right click");
    assert_eq!(
        app.state.piano.selection(pat, Some(ch3)),
        [1],
        "one right click keeps the selection"
    );
    right(&mut app, &mut c);
    assert_eq!(
        app.state.selected_channel, 1,
        "the second: the ghost's channel"
    );
    assert_eq!(piano::notes(&app.state.session).len(), 2, "nothing deleted");
    assert!(
        app.state.piano.selection(pat, Some(ch3)).is_empty(),
        "no notes selected"
    );
    assert_eq!(
        app.state.piano.range,
        Some((0, 768)),
        "the time selection stays"
    );
    // The tool wheel works here too.
    app.mouse_move(g.x_of(400.0), g.y_of(72) + 4.0);
    app.mouse_down_right();
    app.wheel(0.0, -1.0, false, false);
    app.right_down = false;
    app.mouse_up_from(None);
    assert_eq!(app.state.piano.tool, Tool::Paint);
    app.state.piano.tool = Tool::Draw;

    app.state.selected_channel = 4;
    crate::playlist::arr_mut(&mut app.state.session)
        .clips
        .push(model::Clip::new(0, 384, 0, model::ClipSource::Pattern(1)));
    crate::playlist::run(&mut app, crate::playlist::Cmd::ClipEditSource(0));
    assert_eq!(
        app.state.selected_channel, 1,
        "the pattern's first channel with notes"
    );
}

/// Ctrl in the Draw and Paint tools (issue #315): a Ctrl+drag selects the notes in its box, adding and moving none;
/// a Ctrl+click on a note selects that note only; without Ctrl the tool draws as before.
#[test]
fn piano_ctrl_drag_selects_in_draw() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    app.state.piano.scroll_x = 0.0;
    frame(&mut app, &mut c, None);
    let ch = piano::channel(&app.state);
    let mine = |app: &App| -> Vec<Note> {
        piano::notes(&app.state.session)
            .iter()
            .filter(|n| Some(n.channel) == ch)
            .copied()
            .collect()
    };
    let g = app.piano_geom().unwrap();
    let row = |k: i32| g.y_of(k) + 8.0;
    let click = |app: &mut App, c: &mut Canvas, x: f32, y: f32| {
        app.mouse_move(x, y);
        app.mouse_down();
        app.mouse_up();
        frame(app, c, None);
    };
    for t in [0.0, 96.0, 192.0] {
        click(&mut app, &mut c, g.x_of(t) + 2.0, row(60));
    }
    let drawn = mine(&app);
    for tool in [Tool::Draw, Tool::Paint] {
        app.state.piano.tool = tool;
        app.state.piano.clear_selection();
        // Ctrl+drag from empty grid over the first two notes.
        app.ctrl = true;
        app.mouse_move(g.x_of(0.0) + 1.0, row(62));
        app.mouse_down();
        for i in 1..=20 {
            let k = i as f32 / 20.0;
            app.mouse_move(
                g.x_of(0.0) + 1.0 + (g.x_of(120.0) - g.x_of(0.0) - 1.0) * k,
                row(62) + (row(58) - row(62)) * k,
            );
        }
        app.mouse_up();
        app.ctrl = false;
        frame(&mut app, &mut c, None);
        assert_eq!(mine(&app), drawn, "{tool:?}: no note added or moved");
        assert_eq!(
            app.state.piano.selection(app.state.pattern(), ch).len(),
            2,
            "{tool:?}"
        );
        assert!(
            app.state.piano.overlay.is_none(),
            "marquee gone after release"
        );
        // Ctrl+click on the third note: that note only.
        app.ctrl = true;
        click(&mut app, &mut c, g.x_of(192.0) + 4.0, row(60));
        app.ctrl = false;
        let sel = app.state.piano.selection(app.state.pattern(), ch);
        assert_eq!(sel.len(), 1, "{tool:?}");
        assert_eq!(piano::notes(&app.state.session)[sel[0]].position, 192);
        assert_eq!(mine(&app), drawn);
    }
    // Without Ctrl, Draw still adds a note.
    app.state.piano.tool = Tool::Draw;
    click(&mut app, &mut c, g.x_of(384.0) + 2.0, row(60));
    assert_eq!(mine(&app).len(), drawn.len() + 1);
}

/// Piano-roll tools driven with the mouse and keys (spec: ui/piano-roll.md Â§9).
#[test]
fn piano_tools() {
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    frame(&mut app, &mut c, None);
    let ch = piano::channel(&app.state);
    let mine = |app: &App| -> Vec<Note> {
        piano::notes(&app.state.session)
            .iter()
            .filter(|n| Some(n.channel) == ch)
            .copied()
            .collect()
    };
    let g = app.piano_geom().unwrap();
    let row = |k: i32| g.y_of(k) + 8.0;
    let click = |app: &mut App, c: &mut Canvas, x: f32, y: f32| {
        app.mouse_move(x, y);
        app.mouse_down();
        app.mouse_up();
        frame(app, c, None);
    };
    let swipe =
        |app: &mut App, c: &mut Canvas, (x0, y0): (f32, f32), (x1, y1): (f32, f32), right: bool| {
            app.mouse_move(x0, y0);
            if right {
                app.mouse_down_right()
            } else {
                app.mouse_down()
            }
            for i in 1..=20 {
                let k = i as f32 / 20.0;
                app.mouse_move(x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
            }
            app.mouse_up();
            frame(app, c, None);
        };
    let n0 = mine(&app).len();

    // Draw three notes on C5 (48 ticks each, a beat apart).
    for t in [0.0, 96.0, 192.0] {
        click(&mut app, &mut c, g.x_of(t) + 2.0, row(60));
    }
    assert_eq!(mine(&app).len(), n0 + 3);

    // Letters switch tools; Select marquee over the first two notes.
    app.key(&Key::Character("e".into()), false, false);
    assert_eq!(app.state.piano.tool, Tool::Select);
    swipe(
        &mut app,
        &mut c,
        (g.x_of(0.0) + 1.0, row(61)),
        (g.x_of(120.0), row(59)),
        false,
    );
    assert_eq!(app.state.piano.selection(app.state.pattern(), ch).len(), 2);
    assert!(
        app.state.piano.overlay.is_none(),
        "marquee gone after release"
    );

    // Shift+Right moves the selection one step; Ctrl+Up an octave; plain Right scrolls.
    app.shift = true;
    app.key(&Key::Named(NamedKey::ArrowRight), false, false);
    app.shift = false;
    app.key(&Key::Named(NamedKey::ArrowUp), true, false);
    let moved: Vec<(u32, u16)> = mine(&app).iter().map(|n| (n.position, n.key)).collect();
    assert!(
        moved.contains(&(24, 72)) && moved.contains(&(120, 72)) && moved.contains(&(192, 60)),
        "{moved:?}"
    );
    app.key(&Key::Named(NamedKey::ArrowRight), false, false);
    assert!(app.state.piano.scroll_x > 0.0);
    app.state.piano.scroll_x = 0.0;
    frame(&mut app, &mut c, None);

    // Right button in Select acts like the left button (no delete).
    let before = mine(&app).len();
    app.mouse_move(g.x_of(200.0), row(60));
    app.mouse_down_right();
    app.mouse_up();
    frame(&mut app, &mut c, None);
    assert_eq!(mine(&app).len(), before);

    // Mute: click toggles; a swipe follows the first note's new state.
    app.key(&Key::Character("t".into()), false, false);
    click(&mut app, &mut c, g.x_of(200.0), row(60));
    assert!(mine(&app).iter().any(|n| n.position == 192 && n.muted()));
    swipe(
        &mut app,
        &mut c,
        (g.x_of(30.0), row(72)),
        (g.x_of(130.0), row(72)),
        false,
    );
    assert_eq!(
        mine(&app)
            .iter()
            .filter(|n| n.key == 72 && n.muted())
            .count(),
        2
    );

    // Paint: drag along D5 from tick 0 to past 288 -> notes 48 apart, key locked.
    app.key(&Key::Character("b".into()), false, false);
    swipe(
        &mut app,
        &mut c,
        (g.x_of(0.0) + 2.0, row(62)),
        (g.x_of(300.0), row(66)),
        false,
    );
    let painted: Vec<u32> = mine(&app)
        .iter()
        .filter(|n| n.key == 62)
        .map(|n| n.position)
        .collect();
    assert_eq!(painted, vec![0, 48, 96, 144, 192, 240, 288]);

    // Slice: a line at tick 24 cuts the D5 note at 0 (48 long) in two.
    app.key(&Key::Character("c".into()), false, false);
    swipe(
        &mut app,
        &mut c,
        (g.x_of(24.0), row(70)),
        (g.x_of(24.0), row(55)),
        false,
    );
    let d5: Vec<(u32, u32)> = mine(&app)
        .iter()
        .filter(|n| n.key == 62)
        .map(|n| (n.position, n.length))
        .take(2)
        .collect();
    assert_eq!(d5, vec![(0, 24), (24, 24)]);

    // Delete: swipe across the D5 row removes every note touched.
    app.key(&Key::Character("d".into()), false, false);
    swipe(
        &mut app,
        &mut c,
        (g.x_of(1.0), row(62)),
        (g.x_of(330.0), row(62)),
        false,
    );
    assert_eq!(mine(&app).iter().filter(|n| n.key == 62).count(), 0);

    // Right button in another tool deletes while held.
    app.key(&Key::Character("p".into()), false, false);
    app.mouse_move(g.x_of(200.0), row(60));
    app.mouse_down_right();
    app.mouse_up();
    frame(&mut app, &mut c, None);
    assert!(!mine(&app).iter().any(|n| n.position == 192 && n.key == 60));

    // Ctrl+A, Ctrl+C, Ctrl+V: the marker was never placed, so the copy keeps the first note's place in its bar
    // (tick 0, onto the selected originals), and it is selected.
    let count = mine(&app).len();
    app.key(&Key::Character("a".into()), true, false);
    app.key(&Key::Character("c".into()), true, false);
    app.key(&Key::Character("v".into()), true, false);
    assert_eq!(mine(&app).len(), count * 2);
    assert_eq!(
        app.state.piano.selection(app.state.pattern(), ch).len(),
        count
    );
    // Ctrl+B duplicates right after the selection's end.
    app.key(&Key::Character("b".into()), true, false);
    assert_eq!(mine(&app).len(), count * 3);
    assert_eq!(
        app.state.piano.tool,
        Tool::Draw,
        "Ctrl+letters don't switch tools"
    );

    // Ruler (Â§10): left-drag moves the play-start marker (snapped to steps); right-drag
    // selects the notes starting in a time range, which is the only shaded selection.
    let ruler = app
        .hits
        .iter()
        .find(|h| h.action == Action::PianoRuler)
        .map(|h| h.rect)
        .unwrap();
    let ry = ruler.cy();
    swipe(
        &mut app,
        &mut c,
        (g.x_of(0.0) + 1.0, ry),
        (g.x_of(190.0), ry),
        false,
    );
    assert_eq!(app.state.session.pat_pos, 192);
    assert!(app.state.piano.marker_placed);
    assert_eq!(
        piano::paste_tick(&app.state, &[Note::step(0, 500)]),
        192,
        "placed: paste at the marker"
    );
    swipe(
        &mut app,
        &mut c,
        (g.x_of(0.0) + 1.0, ry),
        (g.x_of(100.0), ry),
        true,
    );
    assert_eq!(app.state.piano.range, Some((0, 96)));
    let sel = app.state.piano.selection(app.state.pattern(), ch);
    let notes = piano::notes(&app.state.session);
    assert!(!sel.is_empty() && sel.iter().all(|&i| notes[i].position < 96));
    app.key(&Key::Character("a".into()), true, false);
    assert_eq!(
        app.state.piano.range,
        Some((0, piano::pattern_end(&app.state.session))),
        "Ctrl+A: the whole pattern"
    );
}

/// Ctrl+B with a time selection (spec: ui/piano-roll.md Â§9, Â§10): the copies move by the range's length, keeping
/// the space before the notes, and the range moves on over them; without one, right after the notes' end.
#[test]
fn piano_duplicate_follows_the_time_selection() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let ch = piano::channel(&app.state).expect("a channel");
    piano::pattern_mut(&mut app.state.session).notes = vec![Note {
        length: 24,
        ..Note::step(ch, 48)
    }];
    let starts = |app: &App| {
        let mut v: Vec<u32> = piano::notes(&app.state.session)
            .iter()
            .filter(|n| n.channel == ch)
            .map(|n| n.position)
            .collect();
        v.sort_unstable();
        v
    };
    // A bar-long range (0..384) with the note 48 ticks in: the copy lands 48 ticks into the next bar.
    piano::select_range(&mut app.state, 0, 384);
    crate::piano_tools::duplicate(&mut app.state);
    assert_eq!(starts(&app), [48, 432]);
    assert_eq!(
        app.state.piano.range,
        Some((384, 768)),
        "the range moves on"
    );
    assert_eq!(
        app.state
            .piano
            .selection(app.state.pattern(), Some(ch))
            .len(),
        1,
        "the copy is selected"
    );
    // Again: from the moved range.
    crate::piano_tools::duplicate(&mut app.state);
    assert_eq!(starts(&app), [48, 432, 816]);
    // An empty range only moves on.
    piano::select_range(&mut app.state, 1000, 1100);
    crate::piano_tools::duplicate(&mut app.state);
    assert_eq!(starts(&app).len(), 3);
    assert_eq!(app.state.piano.range, Some((1100, 1200)));
    // No range: right after the selection's end.
    app.state.piano.select(app.state.pattern(), ch, vec![0]);
    crate::piano_tools::duplicate(&mut app.state);
    assert_eq!(starts(&app), [48, 72, 432, 816]);
}

#[test]
fn piano_target_channel() {
    use crate::playlist::Mark;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    // Notes on Kick, Clap and Hat (rows 0, 1, 2); Snare and Pluck have none.
    let p = piano::pattern_mut(&mut app.state.session);
    for ch in 0..3u16 {
        p.notes.push(Note::step(ch, u32::from(ch) * 24));
    }
    frame(&mut app, &mut c, None);
    let b = hit_rect(&app, &Action::PianoTarget);
    let hint = app
        .hits
        .iter()
        .rev()
        .find(|h| h.action == Action::PianoTarget)
        .map(|h| h.hint.to_string())
        .unwrap();
    assert!(hint.starts_with("Target channel"), "{hint}");

    // Click: the menu 4 px left of the name, 11 px below the title's centre (Â§2).
    click(&mut app, &mut c, b);
    let menu = app.state.playlist.popup.clone().expect("channel menu");
    assert_eq!((menu.x, menu.y), (b.x - 2.0, b.cy() + 11.0));
    let labels: Vec<&str> = menu.items.iter().map(|i| i.label.as_ref()).collect();
    assert_eq!(
        labels,
        [
            "Current pattern",
            "Kick",
            "Clap",
            "Hat",
            "Unsorted",
            "Kick",
            "Clap",
            "Hat",
            "Snare",
            "Pluck",
            "",
            "Auto locate"
        ]
    );
    let ticked: Vec<bool> = menu
        .items
        .iter()
        .map(|i| i.mark == Mark::Check(true))
        .collect();
    assert_eq!(
        ticked,
        [
            false, true, true, true, false, true, true, true, false, false, false, false
        ]
    );
    assert_eq!(
        (menu.items[11].enabled, menu.items[11].mark),
        (true, Mark::Check(false)),
        "Auto locate: off"
    );

    // Picking Snare retargets the piano roll; the rack follows.
    let i = menu.items.iter().position(|i| i.label == "Snare").unwrap();
    app.act(Action::PlPopup(i));
    assert_eq!(app.state.selected_channel, 3);
    assert!(app.state.rack.sel.contains(&3) && app.state.rack.sel.len() == 1);
    assert_eq!(app.state.message.as_deref(), Some("Piano roll: Snare"));
    assert!(app.state.playlist.popup.is_none());

    // A filter group gets its own section, before Unsorted.
    crate::edit::rack::set_groups(
        &mut app.state.session,
        &[crate::rack::Group {
            name: "Drums".into(),
            members: [0, 3].into_iter().collect(),
        }],
        None,
    );
    let menu = crate::piano_tools::target_menu(&app.state, 0.0, 0.0);
    let labels: Vec<&str> = menu.items.iter().map(|i| i.label.as_ref()).collect();
    assert_eq!(
        labels[4..],
        [
            "Drums",
            "Kick",
            "Snare",
            "Unsorted",
            "Clap",
            "Hat",
            "Pluck",
            "",
            "Auto locate"
        ]
    );
    crate::edit::rack::set_groups(&mut app.state.session, &[], None);

    // Wheel (Â§3): from Snare (no notes) down gives Kick (wrapping), up from Snare gives Hat.
    frame(&mut app, &mut c, None);
    let wheel = |app: &mut App, c: &mut Canvas, dy: f32| {
        let b = hit_rect(app, &Action::PianoTarget);
        app.mouse_move(b.cx(), b.cy());
        app.wheel(0.0, dy, false, false);
        frame(app, c, None);
        app.state.selected_channel
    };
    assert_eq!(wheel(&mut app, &mut c, -1.0), 0);
    assert_eq!(wheel(&mut app, &mut c, -1.0), 1);
    assert_eq!(wheel(&mut app, &mut c, -1.0), 2);
    assert_eq!(wheel(&mut app, &mut c, -1.0), 0, "wraps");
    assert_eq!(wheel(&mut app, &mut c, 1.0), 2, "up goes back");
    assert!(app.state.rack.sel.contains(&2));
    app.state.selected_channel = 3;
    assert_eq!(
        wheel(&mut app, &mut c, 1.0),
        2,
        "up from a channel without notes"
    );
    // With one channel holding notes, every notch stays on it.
    piano::pattern_mut(&mut app.state.session)
        .notes
        .retain(|n| n.channel == 1);
    assert_eq!(wheel(&mut app, &mut c, -1.0), 1);
    assert_eq!(wheel(&mut app, &mut c, -1.0), 1);
    assert_eq!(wheel(&mut app, &mut c, 1.0), 1);

    // Right-click: the channel's settings window (Â§4).
    let b = hit_rect(&app, &Action::PianoTarget);
    app.mouse_move(b.cx(), b.cy());
    app.mouse_down_right();
    assert_eq!(
        app.state.session.pending_open,
        Some(1),
        "Clap's sampler window opens"
    );
}

/// The piano roll's magnet button (spec: ui/piano-snap.md): its two menus, where clicks, moves, resizes and the
/// snap's commands land under each kind of setting, Alt, the zoom-dependent Line unit, kept over a reset.
#[test]
fn piano_snap() {
    use crate::snap::EditorSnap;
    use crate::piano_tools::NCmd;
    use crate::playlist::{Cmd, Mark, Snap};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    frame(&mut app, &mut c, None);
    let ch = piano::channel(&app.state).unwrap();
    let g = app.piano_geom().unwrap();
    assert_eq!(g.ppt, 1.0, "96 px per beat at PPQ 96: Line is a step");
    let row = |k: i32| g.y_of(k) + 8.0;
    let x_of = |app: &App, t: f32| app.piano_geom().unwrap().x_of(t);
    let mine = |app: &App| -> Vec<(u32, u32, u16)> {
        piano::notes(&app.state.session)
            .iter()
            .filter(|n| n.channel == ch)
            .map(|n| (n.position, n.length, n.key))
            .collect()
    };
    let put = |app: &mut App, notes: &[(u32, u32, u16)]| {
        let p = piano::pattern_mut(&mut app.state.session);
        p.notes.retain(|n| n.channel != ch);
        for &(pos, length, key) in notes {
            p.notes.push(Note {
                length,
                key,
                ..Note::step(ch, pos)
            });
        }
        p.notes.sort_by_key(|n| n.position);
        app.state.piano.clear_selection();
    };
    let click = |app: &mut App, c: &mut Canvas, x: f32, y: f32| {
        app.mouse_move(x, y);
        app.mouse_down();
        app.mouse_up();
        frame(app, c, None);
    };
    // A left-drag along C5's row between two ticks.
    let drag = |app: &mut App, c: &mut Canvas, t0: f32, t1: f32| {
        frame(app, c, None);
        let (x0, x1, y) = (x_of(app, t0), x_of(app, t1), row(60));
        app.mouse_move(x0, y);
        app.mouse_down();
        for i in 1..=10 {
            app.mouse_move(x0 + (x1 - x0) * i as f32 / 10.0, y);
        }
        app.mouse_up();
        frame(app, c, None);
    };
    // A Draw click at tick `t` on C5's empty row; returns where the new note starts (and removes it).
    let place = |app: &mut App, c: &mut Canvas, t: f32| -> u32 {
        frame(app, c, None);
        let x = x_of(app, t);
        click(app, c, x, row(60));
        let p = piano::pattern_mut(&mut app.state.session);
        let i = p
            .notes
            .iter()
            .position(|n| n.channel == ch && n.key == 60)
            .expect("a note was drawn");
        let at = p.notes.remove(i).position;
        frame(app, c, None);
        at
    };
    let pick = |app: &mut App, p: EditorSnap| crate::playlist::run(app, Cmd::Piano(NCmd::Snap(p)));
    let hint = |app: &App| {
        app.hits
            .iter()
            .rev()
            .find(|h| h.action == Action::PianoSnapMenu)
            .map(|h| h.hint.to_string())
            .unwrap()
    };
    let key = |app: &mut App, k: &str, ctrl: bool, shift: bool| {
        app.shift = shift;
        app.key(&Key::Character(k.into()), ctrl, false);
        app.shift = false;
    };
    let nudge = |app: &mut App| {
        app.shift = true;
        app.key(&Key::Named(NamedKey::ArrowRight), false, false);
        app.shift = false;
    };

    // The magnet is live: its hint names the setting; a click opens the Snap menu 11 px left of and below its
    // centre, Main marked (Â§1, Â§2, Â§8).
    let b = hit_rect(&app, &Action::PianoSnapMenu);
    assert_eq!(
        hint(&app),
        "Snap to grid: Main (right-click: stock note lengths)"
    );
    click(&mut app, &mut c, b.cx(), b.cy());
    let pop = app
        .state
        .playlist
        .popup
        .take()
        .expect("the Snap menu opens");
    assert_eq!((pop.x, pop.y), (b.cx() - 11.0, b.cy() + 11.0));
    let marked: Vec<&str> = pop
        .items
        .iter()
        .filter(|i| i.mark == Mark::Radio(true))
        .map(|i| &*i.label)
        .collect();
    assert_eq!(marked, vec!["Main"]);
    assert_eq!(pop.items.iter().filter(|i| !i.sep).count(), 17);
    assert_eq!(
        pick(&mut app, EditorSnap::Grid(Snap::ThirdBeat)).as_deref(),
        Some("Piano roll snap: 1/3 beat")
    );
    frame(&mut app, &mut c, None);
    assert_eq!(
        hint(&app),
        "Snap to grid: 1/3 beat (right-click: stock note lengths)"
    );
    assert_eq!(
        (place(&mut app, &mut c, 40.0), place(&mut app, &mut c, 50.0)),
        (32, 64)
    );

    // Placing (Â§3, Â§5): the nearest unit, Cell down, (none) the tick under the pointer, Alt never snaps.
    for (p, t, alt, want) in [
        (EditorSnap::Main, 40.0, false, 48),
        (EditorSnap::Grid(Snap::Line), 30.0, false, 24),
        (EditorSnap::Grid(Snap::Step), 40.0, false, 48),
        (EditorSnap::Grid(Snap::HalfBeat), 40.0, false, 48),
        (EditorSnap::Grid(Snap::Cell), 47.0, false, 24),
        (EditorSnap::Grid(Snap::None), 40.0, false, 40),
        (EditorSnap::Main, 40.0, true, 40),
    ] {
        pick(&mut app, p);
        app.alt = alt;
        assert_eq!(place(&mut app, &mut c, t), want, "{p:?} at {t}, alt {alt}");
        app.alt = false;
    }

    // Line refines beyond a step at high zoom and reaches individual ticks.
    pick(&mut app, EditorSnap::Main);
    for (ppb, t, want) in [
        (30.0, 70.0, 48),
        (30.0, 80.0, 96),
        (600.0, 40.0, 39),
        (800.0, 40.3, 40),
    ] {
        app.state.piano.px_per_beat = ppb;
        frame(&mut app, &mut c, None);
        assert_eq!(place(&mut app, &mut c, t), want, "{ppb} px per beat");
    }
    app.state.piano.px_per_beat = 96.0;
    frame(&mut app, &mut c, None);

    // Events: the edges of a note from 240 to 312 catch clicks within 5 px; Markers the same with a marker.
    put(&mut app, &[(240, 72, 64)]);
    pick(&mut app, EditorSnap::Events);
    for (t, want) in [(244.0, 240), (247.0, 247), (309.0, 312), (318.0, 318)] {
        assert_eq!(place(&mut app, &mut c, t), want, "Events at {t}");
    }
    pick(&mut app, EditorSnap::Markers);
    piano::pattern_mut(&mut app.state.session).markers = vec![model::TimeMarker::new(192, "M")];
    for (t, want) in [(187.0, 192), (195.0, 192), (198.0, 198), (244.0, 244)] {
        assert_eq!(place(&mut app, &mut c, t), want, "Markers at {t}");
    }
    piano::pattern_mut(&mut app.state.session).markers.clear();

    // The grabbed edge lands on the visible grid. A group retains its spacing, and Alt moves freely.
    pick(&mut app, EditorSnap::Main);
    put(&mut app, &[(40, 48, 60)]);
    drag(&mut app, &mut c, 64.0, 94.0);
    assert_eq!(mine(&app), vec![(72, 48, 60)]);
    app.alt = true;
    drag(&mut app, &mut c, 96.0, 126.0);
    app.alt = false;
    assert_eq!(mine(&app), vec![(102, 48, 60)]);
    put(&mut app, &[(40, 48, 60)]);
    drag(&mut app, &mut c, 87.0, 104.0);
    assert_eq!(
        mine(&app),
        vec![(40, 56, 60)],
        "the end dragged +17 ticks lands on 96"
    );
    drag(&mut app, &mut c, 95.0, 20.0);
    assert_eq!(
        mine(&app),
        vec![(40, 1, 60)],
        "a resize keeps at least one tick"
    );
    pick(&mut app, EditorSnap::Grid(Snap::None));
    put(&mut app, &[(40, 24, 60)]);
    drag(&mut app, &mut c, 63.0, 20.0);
    assert_eq!(mine(&app), vec![(40, 1, 60)], "one tick without a unit");
    // Events: the dragged start goes to another note's edge within 5 px.
    pick(&mut app, EditorSnap::Events);
    put(&mut app, &[(40, 48, 60), (240, 72, 64)]);
    drag(&mut app, &mut c, 64.0, 261.0);
    assert!(mine(&app).contains(&(240, 48, 60)), "{:?}", mine(&app));

    // Shift+arrows, Discard lengths and Quick chop use the unit; without one a tick, length 0, one-tick pieces.
    // Quick quantize keeps the global snap (Line) (Â§6).
    for (p, moved, discarded) in [
        (EditorSnap::Grid(Snap::None), 101, 0),
        (EditorSnap::Main, 124, 24),
        (EditorSnap::Grid(Snap::Beat), 196, 96),
    ] {
        pick(&mut app, p);
        put(&mut app, &[(100, 96, 60)]);
        nudge(&mut app);
        key(&mut app, "d", false, true);
        assert_eq!(mine(&app), vec![(moved, discarded, 60)], "{p:?}");
    }
    pick(&mut app, EditorSnap::Grid(Snap::None));
    put(&mut app, &[(96, 96, 60)]);
    key(&mut app, "u", true, false);
    assert_eq!(mine(&app).len(), 96);
    assert!(mine(&app).iter().all(|n| n.1 == 1));
    pick(&mut app, EditorSnap::Grid(Snap::HalfBeat));
    put(&mut app, &[(96, 96, 60)]);
    key(&mut app, "u", true, false);
    assert_eq!(mine(&app), vec![(96, 48, 60), (144, 48, 60)]);
    // Quick quantize uses the piano roll's snap: nothing changes without a unit (spec: ui/global-snap.md Â§3).
    pick(&mut app, EditorSnap::Grid(Snap::None));
    put(&mut app, &[(30, 40, 60)]);
    key(&mut app, "q", true, false);
    assert_eq!(mine(&app), vec![(30, 40, 60)]);
    pick(&mut app, EditorSnap::Main);
    key(&mut app, "q", true, false);
    assert_eq!(mine(&app), vec![(24, 48, 60)]);
    pick(&mut app, EditorSnap::Grid(Snap::None));

    // Right-click: Stock note lengths at the mouse; Beat makes the next notes 96 ticks, the snap stays (Â§7).
    put(&mut app, &[]);
    app.mouse_move(b.cx(), b.cy());
    app.mouse_down_right();
    app.mouse_up();
    let pop = app
        .state
        .playlist
        .popup
        .take()
        .expect("Stock note lengths opens");
    assert_eq!((pop.x, pop.y), (b.cx(), b.cy()));
    assert!(pop.items[0].head && pop.items[0].label == "Stock note lengths");
    assert!(
        pop.items
            .iter()
            .any(|i| i.cmd == Cmd::Piano(NCmd::StockLength(Snap::Beat)))
    );
    let m = crate::playlist::run(&mut app, Cmd::Piano(NCmd::StockLength(Snap::Beat)));
    assert_eq!(m.as_deref(), Some("New notes: Beat"));
    assert_eq!(app.state.piano.snap, EditorSnap::Grid(Snap::None));
    frame(&mut app, &mut c, None);
    assert_eq!(place(&mut app, &mut c, 50.0), 50);
    assert_eq!(
        app.state.piano.last_len, 96,
        "the drawn note was a beat long"
    );

    // The setting outlives a project change (Â§8).
    app.state.piano.reset();
    app.state.session.pat_pos = 0;
    assert_eq!(app.state.piano.snap, EditorSnap::Grid(Snap::None));
}
