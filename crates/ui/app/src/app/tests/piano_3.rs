// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Piano-roll shortcuts (spec: ui/piano-roll.md Â§3a, Â§10a, Â§11): edits, tool menus, ghosts, markers, channel
/// cycling and the wheel zooms, driven through `App::key` / `App::wheel` like the shell does.
#[test]
fn piano_shortcuts() {
    use crate::piano_tools::NCmd;
    use crate::playlist::Cmd;
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    frame(&mut app, &mut c, None);
    let ch = piano::channel(&app.state).unwrap();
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
    let key = |app: &mut App, k: &str, ctrl: bool, alt: bool, shift: bool| {
        app.shift = shift;
        app.key(&Key::Character(k.into()), ctrl, alt);
        app.shift = false;
    };

    // Ctrl+Q quantizes starts and lengths, Shift+Q only starts (nothing selected = every note).
    put(&mut app, &[(30, 40, 60)]);
    key(&mut app, "q", true, false, false);
    assert_eq!(mine(&app), vec![(24, 48, 60)]);
    put(&mut app, &[(30, 40, 60)]);
    key(&mut app, "Q", false, false, true);
    assert_eq!(mine(&app), vec![(24, 40, 60)]);
    // Ctrl+Z undoes it.
    key(&mut app, "z", true, false, false);
    assert_eq!(mine(&app), vec![(30, 40, 60)]);

    // Shift+D: one step long; Ctrl+U chops at the steps; Ctrl+G glues them back.
    put(&mut app, &[(0, 96, 60)]);
    key(&mut app, "D", false, false, true);
    assert_eq!(mine(&app), vec![(0, 24, 60)]);
    put(&mut app, &[(0, 72, 60)]);
    key(&mut app, "u", true, false, false);
    assert_eq!(mine(&app), vec![(0, 24, 60), (24, 24, 60), (48, 24, 60)]);
    key(&mut app, "g", true, false, false);
    assert_eq!(mine(&app), vec![(0, 72, 60)]);
    // Ctrl+L: legato; the last note lasts to the end of the pattern's bar (spec: ui/piano-keys.md Â§4 rule 5).
    put(&mut app, &[(0, 10, 60), (48, 10, 62)]);
    key(&mut app, "l", true, false, false);
    assert_eq!(mine(&app), vec![(0, 48, 60), (48, 336, 62)]);
    // A selection limits the edit and follows the results.
    put(&mut app, &[(0, 72, 60), (96, 72, 62)]);
    let first = piano::notes(&app.state.session)
        .iter()
        .position(|n| n.channel == ch && n.key == 60)
        .unwrap();
    app.state.piano.select(app.state.pattern(), ch, vec![first]);
    key(&mut app, "u", true, false, false);
    assert_eq!(
        mine(&app),
        vec![(0, 24, 60), (24, 24, 60), (48, 24, 60), (96, 72, 62)]
    );
    assert_eq!(
        app.state
            .piano
            .selection(app.state.pattern(), Some(ch))
            .len(),
        3
    );
    // Ctrl+X cuts the selection, Ctrl+D deselects.
    key(&mut app, "x", true, false, false);
    assert_eq!(mine(&app), vec![(96, 72, 62)]);
    assert_eq!(app.state.piano.clipboard.len(), 3);

    // Alt+R opens Randomize (spec: ui/piano-randomize.md): Reset's settings write a new melody over the pattern's
    // bars, a note a step from C4 to B6, glued and selected; a notch of Octave moves it an octave up, the seed arrows
    // give another melody and back, the scale menu keeps the keys on the scale; with Pattern off VEL moves the
    // notes' velocities; Accept is one undo step, the settings are kept and Ã— puts the notes back.
    {
        use crate::piano_dlg::{Act as DAct, Knob as DKnob, LCmd, Tool};
        put(&mut app, &[(0, 96, 60), (96, 48, 62)]);
        let before = mine(&app);
        let (grid, end) = (
            crate::piano_snap::unit(&app.state).unwrap_or(1),
            piano::pattern_end(&app.state.session),
        );
        key(&mut app, "r", false, true, false);
        assert!(app.state.shown(Win::PianoDlg) && app.state.piano_dlg.tool == Tool::Randomize);
        let first = mine(&app);
        assert!(
            first
                .iter()
                .all(|&(p, _, k)| p % grid == 0 && (48..84).contains(&k)),
            "{first:?}"
        );
        assert_eq!(
            first.iter().map(|n| n.1).sum::<u32>(),
            end,
            "the steps tile the pattern"
        );
        assert_eq!(
            app.state
                .piano
                .selection(app.state.pattern(), Some(ch))
                .len(),
            first.len(),
            "the new notes are selected"
        );
        frame(&mut app, &mut c, None);
        let k = hit_rect(&app, &Action::Knob(KnobId::PianoDlg(DKnob::RandOctave)));
        app.mouse_move(k.cx(), k.cy());
        app.wheel(0.0, 1.0, false, false);
        assert_eq!(app.hint.as_ref(), "Octave: 5");
        let up: Vec<_> = first.iter().map(|&(p, l, k)| (p, l, k + 12)).collect();
        assert_eq!(mine(&app), up, "the same draws an octave up");
        app.act(Action::PianoDlg(DAct::Seed {
            levels: false,
            up: true,
        }));
        assert_ne!(mine(&app), up);
        app.act(Action::PianoDlg(DAct::Seed {
            levels: false,
            up: false,
        }));
        assert_eq!(mine(&app), up, "â€¹ undoes â€º");
        app.act(Action::PianoDlg(DAct::ScaleMenu));
        let pop = app
            .state
            .playlist
            .popup
            .take()
            .expect("the scale box opens its menu");
        assert_eq!(
            pop.items
                .iter()
                .filter(|i| matches!(i.cmd, Cmd::Limit(LCmd::Scale(_))))
                .count(),
            89,
            "(none) and 88 entries"
        );
        crate::playlist::run(
            &mut app,
            Cmd::Limit(LCmd::Scale(crate::chords::FIRST_SCALE)),
        );
        assert!(
            mine(&app)
                .iter()
                .all(|n| [0, 2, 4, 5, 7, 9, 11].contains(&(n.2 % 12))),
            "on C major"
        );
        frame(&mut app, &mut c, None);
        let k = hit_rect(&app, &Action::Knob(KnobId::PianoDlg(DKnob::RandLevel(1))));
        app.mouse_move(k.cx(), k.cy());
        (0..11).for_each(|_| app.wheel(0.0, 1.0, false, false));
        assert_eq!(app.hint.as_ref(), "Velocity: +100%");
        app.act(Action::PianoDlg(DAct::RandPattern));
        assert_eq!(mine(&app), before, "Pattern off: the notes stay");
        assert!(
            piano::notes(&app.state.session)
                .iter()
                .any(|n| n.channel == ch && n.velocity != 100),
            "VEL moved them"
        );
        app.act(Action::PianoDlg(DAct::RandPattern));
        frame(&mut app, &mut c, None);
        app.act(Action::PianoDlg(DAct::Accept));
        assert!(!app.state.shown(Win::PianoDlg));
        let kept = mine(&app);
        assert!(piano::undo(&mut app.state));
        assert_eq!(mine(&app), before, "one undo step");
        key(&mut app, "r", false, true, false);
        assert_eq!(
            (
                app.state.piano_dlg.rand.octave,
                app.state.piano_dlg.rand.scale
            ),
            (5, crate::chords::FIRST_SCALE),
            "kept"
        );
        assert_eq!(
            mine(&app),
            kept,
            "the same seed and settings, the same notes"
        );
        app.act(Action::CloseWin(Win::PianoDlg));
        assert_eq!(mine(&app), before, "Ã— puts the notes back");
    }
    put(&mut app, &[(0, 96, 60), (0, 96, 64), (0, 96, 67)]);

    // Alt+S opens the Strum dialog (spec: ui/piano-strum.md): it previews, Ã— puts the notes back, Accept is one
    // undo step and the next opening starts from the accepted settings.
    use crate::knobs::KnobId;
    use crate::strum::{Act, Knob};
    let chord = |app: &App| mine(app).iter().map(|n| n.0).collect::<Vec<_>>();
    key(&mut app, "s", false, true, false);
    assert!(app.state.shown(Win::Strum) && app.state.in_front(Win::Strum));
    frame(&mut app, &mut c, None);
    let time = hit_rect(&app, &Action::Knob(KnobId::Strum(Knob::Time)));
    app.mouse_move(time.cx(), time.cy());
    for _ in 0..29 {
        app.wheel(0.0, 1.0, false, false);
    }
    assert_eq!(
        chord(&app),
        vec![0, 22, 44],
        "29 notches: FL's 0:22 per note, previewed at once"
    );
    assert_eq!(app.hint.as_ref(), "Start strength: 0:22");
    let close = hit_rect(&app, &Action::CloseWin(Win::Strum));
    app.mouse_move(close.cx(), close.cy());
    app.mouse_down();
    app.mouse_up();
    assert!(!app.state.shown(Win::Strum));
    assert_eq!(chord(&app), vec![0, 0, 0], "Ã— puts the notes back");
    key(&mut app, "s", false, true, false);
    assert_eq!(chord(&app), vec![0, 0, 0], "Ã— forgot the change");
    app.state
        .set_knob(KnobId::Strum(Knob::Time), 0.5 + 29.0 / 64.0);
    frame(&mut app, &mut c, None);
    let accept = hit_rect(&app, &Action::Strum(Act::Accept));
    app.mouse_move(accept.cx(), accept.cy());
    app.mouse_down();
    app.mouse_up();
    assert!(!app.state.shown(Win::Strum));
    assert_eq!(chord(&app), vec![0, 22, 44]);
    assert!(piano::undo(&mut app.state));
    assert_eq!(chord(&app), vec![0, 0, 0], "one undo step");
    key(&mut app, "s", false, true, false);
    assert_eq!(
        chord(&app),
        vec![0, 22, 44],
        "reopened on the accepted settings"
    );
    app.act(Action::Strum(Act::Reset));
    assert_eq!(chord(&app), vec![0, 0, 0]);
    app.act(Action::CloseWin(Win::Strum));
    // VIEW > Close all windows (F12) closes it as Ã— does.
    key(&mut app, "s", false, true, false);
    app.state
        .set_knob(KnobId::Strum(Knob::Time), 0.5 + 29.0 / 64.0);
    frame(&mut app, &mut c, None);
    assert_eq!(chord(&app), vec![0, 22, 44]);
    app.close_windows(CloseAll::All);
    assert!(!app.state.shown(Win::Strum));
    assert_eq!(chord(&app), vec![0, 0, 0], "F12 puts the notes back");
    app.state.z = vec![Win::PianoRoll];

    // Alt+A opens the Arpeggiate dialog (spec: ui/piano-arpeggiate.md): the Default pattern previews at once, Ã—
    // puts the notes back, a menu entry changes the preview, Accept is one undo step.
    {
        use crate::arpeggiate::{ACmd, Act as AAct, Knob as AKnob, Menu, Sync};
        put(&mut app, &[(0, 96, 60), (0, 96, 64), (0, 96, 67)]);
        let keys = |app: &App| mine(app).iter().map(|n| n.2).collect::<Vec<_>>();
        key(&mut app, "a", false, true, false);
        assert!(app.state.shown(Win::Arp) && app.state.in_front(Win::Arp));
        assert_eq!(
            keys(&app),
            vec![60, 64, 67, 60],
            "previewed with the Default pattern"
        );
        app.act(Action::CloseWin(Win::Arp));
        assert_eq!(keys(&app), vec![60, 64, 67]);
        key(&mut app, "a", false, true, false);
        frame(&mut app, &mut c, None);
        let range = hit_rect(&app, &Action::Knob(KnobId::Arp(AKnob::Range)));
        app.mouse_move(range.cx(), range.cy());
        app.wheel(0.0, 1.0, false, false);
        assert_eq!(app.state.arp.set.range, 2);
        assert_eq!(app.hint.as_ref(), "Range: 2");
        assert_eq!(
            keys(&app),
            vec![60, 64, 67, 72],
            "the second repetition an octave up"
        );
        app.act(Action::Arp(AAct::Menu(Menu::Sync)));
        let pop = app
            .state
            .playlist
            .popup
            .take()
            .expect("Sync opens its menu");
        assert_eq!(
            pop.items
                .iter()
                .map(|i| i.label.as_ref())
                .collect::<Vec<_>>(),
            ["Time", "Block", "Chord"]
        );
        crate::playlist::run(&mut app, Cmd::Arp(ACmd::Sync(Sync::Block)));
        assert_eq!(app.state.arp.set.sync, Sync::Block);
        app.act(Action::Arp(AAct::Menu(Menu::Pattern)));
        let pop = app.state.playlist.popup.take().expect("the pattern menu");
        assert_eq!(pop.items[0].label, "Default");
        frame(&mut app, &mut c, None);
        let accept = hit_rect(&app, &Action::Arp(AAct::Accept));
        app.mouse_move(accept.cx(), accept.cy());
        app.mouse_down();
        app.mouse_up();
        assert!(!app.state.shown(Win::Arp));
        assert_eq!(keys(&app), vec![60, 64, 67, 72]);
        assert!(piano::undo(&mut app.state));
        assert_eq!(keys(&app), vec![60, 64, 67], "one undo step");
        key(&mut app, "a", false, true, false);
        assert_eq!(
            app.state.arp.set.range, 2,
            "reopened on the accepted settings"
        );
        app.act(Action::Arp(AAct::Reset));
        assert_eq!(keys(&app), vec![60, 64, 67, 60]);
        app.act(Action::CloseWin(Win::Arp));
    }

    // Alt+F, Alt+Y and Alt+X open the Flam, Flip and Scale levels dialogs in one tool window (spec:
    // ui/piano-flam.md, ui/piano-flip.md, ui/piano-level-scaling.md): each previews, Ã— puts the notes back, Accept
    // is one undo step, and opening another puts the first one's preview back.
    {
        use crate::flam::Preset;
        use crate::piano_dlg::{Act as DAct, Knob as DKnob, Tool};
        let click = |app: &mut App, a: Action| {
            let r = hit_rect(app, &a);
            app.mouse_move(r.cx(), r.cy());
            app.mouse_down();
            app.mouse_up();
        };
        put(&mut app, &[(0, 96, 60), (96, 48, 64)]);
        let ppq = u32::from(app.state.session.project.ppq);
        key(&mut app, "f", false, true, false);
        assert!(app.state.shown(Win::PianoDlg) && app.state.piano_dlg.tool == Tool::Flam);
        let d = app
            .state
            .piano_dlg
            .flam
            .offset(ppq, app.state.tempo())
            .unsigned_abs() as u32;
        assert!(d > 0);
        assert_eq!(
            mine(&app),
            vec![(0, d, 60), (d, 96, 60), (96, d, 64), (96 + d, 48, 64)],
            "leading flams, previewed"
        );
        app.act(Action::PianoDlg(DAct::Options));
        let pop = app
            .state
            .playlist
            .popup
            .take()
            .expect("Options opens the presets");
        assert_eq!(
            pop.items
                .iter()
                .map(|i| i.label.as_ref())
                .collect::<Vec<_>>(),
            ["Flam", "Early flam", "Double stroke", "Early double stroke"]
        );
        crate::playlist::run(&mut app, Cmd::FlamPreset(Preset::DoubleStroke));
        let st = ppq / 4;
        assert_eq!(
            mine(&app),
            vec![(0, 96, 60), (st, 96, 60), (96, 48, 64), (96 + st, 48, 64)],
            "a copy a step later"
        );
        // Alt+Y: the flam goes back, the window shows Flip.
        key(&mut app, "y", false, true, false);
        assert_eq!(app.state.piano_dlg.tool, Tool::Flip);
        assert_eq!(
            mine(&app),
            vec![(0, 48, 64), (96, 96, 60)],
            "mirrored in time, start spacing kept"
        );
        frame(&mut app, &mut c, None);
        click(&mut app, Action::PianoDlg(DAct::Vertical));
        assert_eq!(mine(&app), vec![(0, 48, 60), (96, 96, 64)], "and in pitch");
        click(&mut app, Action::CloseWin(Win::PianoDlg));
        assert!(!app.state.shown(Win::PianoDlg));
        assert_eq!(
            mine(&app),
            vec![(0, 96, 60), (96, 48, 64)],
            "Ã— puts the notes back"
        );
        // Alt+X on the velocity lane: Multiply 5 notches down.
        app.state.piano.lane = piano::Lane::Velocity;
        key(&mut app, "x", false, true, false);
        assert_eq!(app.state.piano_dlg.tool, Tool::Levels);
        frame(&mut app, &mut c, None);
        let m = hit_rect(&app, &Action::Knob(KnobId::PianoDlg(DKnob::Mult)));
        app.mouse_move(m.cx(), m.cy());
        for _ in 0..5 {
            app.wheel(0.0, -1.0, false, false);
        }
        assert_eq!(app.hint.as_ref(), "Multiplier: 69%");
        let vels = |app: &App| {
            piano::notes(&app.state.session)
                .iter()
                .filter(|n| n.channel == ch)
                .map(|n| n.velocity)
                .collect::<Vec<_>>()
        };
        assert_eq!(vels(&app), vec![69, 69], "FL: 100 Ã— 68.75 % = 69");
        click(&mut app, Action::PianoDlg(DAct::Accept));
        assert!(!app.state.shown(Win::PianoDlg));
        assert_eq!(vels(&app), vec![69, 69]);
        assert!(piano::undo(&mut app.state));
        assert_eq!(vels(&app), vec![100, 100], "one undo step");
        // A channel control lane: Scale levels does not open.
        app.state.piano.lane = piano::Lane::ChanVolume;
        key(&mut app, "x", false, true, false);
        assert!(!app.state.shown(Win::PianoDlg));
        assert!(
            app.state
                .message
                .as_deref()
                .is_some_and(|m| m.contains("note property"))
        );
        app.state.piano.lane = piano::Lane::Velocity;
    }
    frame(&mut app, &mut c, None);

    // Alt+K opens Limit (spec: ui/piano-limit.md): the range starts as the notes' own, the menus and the keyboard
    // preview at once, a collapsed section still applies, Accept is one undo step and the settings stay.
    {
        use crate::piano_dlg::{Act as DAct, LCmd, Tool};
        let keys = |app: &App| mine(app).iter().map(|n| n.2).collect::<Vec<_>>();
        let press = |app: &mut App, x: f32, y: f32| {
            app.mouse_move(x, y);
            app.mouse_down();
            app.mouse_up();
        };
        let click = |app: &mut App, a: Action| {
            let r = hit_rect(app, &a);
            press(app, r.cx(), r.cy());
        };
        put(
            &mut app,
            &[(0, 24, 61), (24, 24, 63), (48, 24, 66), (72, 24, 70)],
        );
        key(&mut app, "k", false, true, false);
        assert!(app.state.shown(Win::PianoDlg) && app.state.piano_dlg.tool == Tool::Limit);
        assert_eq!(
            app.state.piano_dlg.limit.range,
            Some((61, 70)),
            "the targets' span"
        );
        assert_eq!(keys(&app), vec![61, 63, 66, 70], "nothing to change yet");
        frame(&mut app, &mut c, None);
        app.act(Action::PianoDlg(DAct::ScaleMenu));
        let pop = app
            .state
            .playlist
            .popup
            .take()
            .expect("the scale box opens the chords file");
        assert_eq!(
            pop.items
                .iter()
                .filter(|i| matches!(i.cmd, Cmd::Limit(LCmd::Scale(_))))
                .count(),
            89,
            "(none) and 88 entries"
        );
        crate::playlist::run(
            &mut app,
            Cmd::Limit(LCmd::Scale(crate::chords::FIRST_SCALE)),
        );
        assert_eq!(
            keys(&app),
            vec![62, 64, 67, 61],
            "C major, ties up; B folds down an octave and stops at the range"
        );
        // A press on A4 makes it the green key: +3.
        frame(&mut app, &mut c, None);
        let (win, kb) = (
            views::piano_dlg::rect(&app.state),
            hit_rect(&app, &Action::PianoDlg(DAct::Keys)),
        );
        let at = |app: &App, k: i32| {
            win.x + 8.0 + crate::piano_dlg::white_x(k) - app.state.piano_dlg.kb_scroll + 6.0
        };
        assert_eq!(
            views::piano_dlg::kb_key(&app.state, at(&app, 57), kb.bottom() - 4.0, false),
            57
        );
        let x = at(&app, 57);
        press(&mut app, x, kb.bottom() - 4.0);
        assert_eq!(app.state.piano_dlg.limit.transpose, 3);
        assert_eq!(keys(&app), vec![65, 67, 70, 64]);
        // The name strip at C5: the low end is nearer and follows.
        let strip = hit_rect(&app, &Action::PianoDlg(DAct::Ruler));
        let x = at(&app, 60);
        press(&mut app, x, strip.cy());
        assert_eq!(app.state.piano_dlg.limit.range, Some((60, 70)));
        assert_eq!(keys(&app), vec![65, 67, 70, 63]);
        // The right button on C5: no transposition. The wheel scrolls a white key.
        app.mouse_move(at(&app, 60), kb.bottom() - 4.0);
        app.mouse_down_right();
        app.mouse_up();
        assert_eq!(app.state.piano_dlg.limit.transpose, 0);
        let s0 = app.state.piano_dlg.kb_scroll;
        app.wheel(0.0, -1.0, false, false);
        assert_eq!(app.state.piano_dlg.kb_scroll, s0 - 13.0);
        // Collapsed, the key / scale section still applies; the window is 67 px shorter.
        frame(&mut app, &mut c, None);
        click(&mut app, Action::PianoDlg(DAct::Collapse(0)));
        assert_eq!(views::piano_dlg::rect(&app.state).h, 228.0);
        assert_eq!(keys(&app), vec![62, 64, 67, 60]);
        frame(&mut app, &mut c, None);
        click(&mut app, Action::PianoDlg(DAct::Accept));
        assert!(!app.state.shown(Win::PianoDlg));
        assert_eq!(keys(&app), vec![62, 64, 67, 60]);
        assert!(piano::undo(&mut app.state));
        assert_eq!(keys(&app), vec![61, 63, 66, 70], "one undo step");
        key(&mut app, "k", false, true, false);
        let d = &app.state.piano_dlg;
        assert_eq!(
            (d.limit.scale, d.limit.range, d.collapsed),
            (crate::chords::FIRST_SCALE, Some((60, 70)), [true, false]),
            "kept"
        );
        assert_eq!(keys(&app), vec![62, 64, 67, 60]);
        app.act(Action::CloseWin(Win::PianoDlg));
        assert_eq!(keys(&app), vec![61, 63, 66, 70], "Ã— puts the notes back");
        app.state.piano_dlg.collapsed = [false; 2];
    }
    frame(&mut app, &mut c, None);

    // Alt+W opens Claw machine (spec: ui/piano-claw.md): the selected notes alone, periods still counted from tick 0,
    // preview at once, the menus and the knob too; Accept is one undo step, the selection holds the result, and the
    // settings stay.
    {
        use crate::piano_dlg::{Act as DAct, CCmd, Knob as DKnob, Tool};
        let keys = |app: &App| mine(app).iter().map(|n| n.2).collect::<Vec<_>>();
        let click = |app: &mut App, a: Action| {
            let r = hit_rect(app, &a);
            app.mouse_move(r.cx(), r.cy());
            app.mouse_down();
            app.mouse_up();
        };
        let st = u32::from(app.state.session.project.ppq) / 4;
        let steps: Vec<(u32, u32, u16)> = (0..8).map(|i| (i * st, st, 60 + i as u16)).collect();
        put(&mut app, &steps);
        let first4: Vec<usize> = piano::notes(&app.state.session)
            .iter()
            .enumerate()
            .filter(|(_, n)| n.channel == ch && n.position < 4 * st)
            .map(|(i, _)| i)
            .collect();
        app.state.piano.select(app.state.pattern(), ch, first4);
        key(&mut app, "w", false, true, false);
        assert!(app.state.shown(Win::PianoDlg) && app.state.piano_dlg.tool == Tool::Claw);
        assert_eq!(
            keys(&app),
            vec![60, 61, 62, 64, 65, 66, 67],
            "the first beat's last quarter trashed, the selection alone"
        );
        assert!(
            mine(&app).iter().any(|n| *n == (4 * st, st, 64)),
            "the notes after it stay"
        );
        frame(&mut app, &mut c, None);
        app.act(Action::PianoDlg(DAct::TrashMenu));
        let pop = app
            .state
            .playlist
            .popup
            .take()
            .expect("Trash every opens its menu");
        assert_eq!(
            pop.items
                .iter()
                .filter(|i| matches!(i.cmd, Cmd::Claw(CCmd::Trash(_))))
                .count(),
            10
        );
        crate::playlist::run(&mut app, Cmd::Claw(CCmd::Trash(9)));
        assert_eq!(
            mine(&app),
            steps,
            "(none), Time dist at the centre: unchanged"
        );
        frame(&mut app, &mut c, None);
        let k = hit_rect(&app, &Action::Knob(KnobId::PianoDlg(DKnob::ClawTime)));
        app.mouse_move(k.cx(), k.cy());
        for _ in 0..8 {
            app.wheel(0.0, 1.0, false, false);
        }
        assert_eq!(app.hint.as_ref(), "Time distribution: +25%");
        assert!(
            mine(&app)[0].1 > st && mine(&app)[3].1 < st,
            "early notes longer, late ones shorter"
        );
        frame(&mut app, &mut c, None);
        click(&mut app, Action::PianoDlg(DAct::Accept));
        assert!(!app.state.shown(Win::PianoDlg));
        assert_eq!(
            app.state
                .piano
                .selection(app.state.pattern(), Some(ch))
                .len(),
            4,
            "the selection holds the result"
        );
        assert!(piano::undo(&mut app.state));
        assert_eq!(mine(&app), steps, "one undo step");
        key(&mut app, "w", false, true, false);
        assert_eq!(app.state.piano_dlg.claw.trash, 9, "kept");
        assert_ne!(mine(&app), steps);
        app.act(Action::CloseWin(Win::PianoDlg));
        assert_eq!(mine(&app), steps, "Ã— puts the notes back");
    }
    frame(&mut app, &mut c, None);

    // Alt+O opens LFO (spec: ui/piano-lfo.md): a sine on the velocities at once, "52%" after a notch of Value, End
    // copies Start, the Shape menu; Accept is one undo step. On a channel lane it writes the lane's control points
    // instead, and Ã— takes them back.
    {
        use crate::lfo::Shape;
        use crate::piano_dlg::{Act as DAct, Knob as DKnob, Tool};
        use model::ControlPoint;
        let click = |app: &mut App, a: Action| {
            let r = hit_rect(app, &a);
            app.mouse_move(r.cx(), r.cy());
            app.mouse_down();
            app.mouse_up();
        };
        let vels = |app: &App| {
            piano::notes(&app.state.session)
                .iter()
                .filter(|n| n.channel == ch)
                .map(|n| n.velocity)
                .collect::<Vec<_>>()
        };
        let vol = |app: &App| {
            piano::controls(&app.state.session)
                .iter()
                .filter(|c| c.channel() == ch && c.param() == ControlPoint::VOLUME)
                .map(|c| (c.position, c.value))
                .collect::<Vec<_>>()
        };
        let st = u32::from(app.state.session.project.ppq) / 4;
        put(
            &mut app,
            &(0..16).map(|i| (i * st, st, 60)).collect::<Vec<_>>(),
        );
        app.state.piano.lane = piano::Lane::Velocity;
        let before = vels(&app);
        key(&mut app, "o", false, true, false);
        assert!(app.state.shown(Win::PianoDlg) && app.state.piano_dlg.tool == Tool::Lfo);
        assert_eq!(
            vels(&app)[..9],
            [64, 76, 87, 94, 96, 94, 87, 76, 64],
            "Reset's sine, a bar long"
        );
        frame(&mut app, &mut c, None);
        let k = hit_rect(&app, &Action::Knob(KnobId::PianoDlg(DKnob::LfoValue)));
        app.mouse_move(k.cx(), k.cy());
        app.wheel(0.0, 1.0, false, false);
        assert_eq!(app.hint.as_ref(), "52%");
        click(&mut app, Action::PianoDlg(DAct::LfoEnd));
        assert!(
            app.state.piano_dlg.lfo.end_on
                && app.state.piano_dlg.lfo.end == app.state.piano_dlg.lfo.start,
            "End takes Start's values"
        );
        frame(&mut app, &mut c, None);
        app.act(Action::PianoDlg(DAct::ShapeMenu));
        let pop = app
            .state
            .playlist
            .popup
            .take()
            .expect("the shape box opens its menu");
        assert_eq!(
            pop.items
                .iter()
                .filter(|i| matches!(i.cmd, Cmd::LfoShape(_)))
                .count(),
            3
        );
        crate::playlist::run(&mut app, Cmd::LfoShape(Shape::Square));
        assert_eq!(vels(&app)[..9], [98, 98, 98, 98, 98, 98, 98, 98, 34]);
        frame(&mut app, &mut c, None);
        click(&mut app, Action::PianoDlg(DAct::Accept));
        assert!(!app.state.shown(Win::PianoDlg));
        assert!(piano::undo(&mut app.state));
        assert_eq!(vels(&app), before, "one undo step");

        app.state.piano.lane = piano::Lane::ChanVolume;
        key(&mut app, "o", false, true, false);
        assert_eq!(
            app.state.piano_dlg.tool.title_on(app.state.piano.lane),
            "Events - LFO"
        );
        assert_eq!(vels(&app), before, "the notes stay");
        let pts = vol(&app);
        assert_eq!(
            pts.first(),
            Some(&(0, 9800)),
            "the settings kept: the square from 76.5 %"
        );
        assert!(
            pts.iter().all(|p| p.1 == 9800 || p.1 == 3400)
                && pts.windows(2).all(|w| w[0].1 != w[1].1),
            "its edges alone"
        );
        frame(&mut app, &mut c, None);
        click(&mut app, Action::PianoDlg(DAct::Accept));
        assert_eq!(vol(&app), pts);
        assert!(piano::undo(&mut app.state));
        assert!(vol(&app).is_empty(), "one undo step");
        key(&mut app, "o", false, true, false);
        assert!(!vol(&app).is_empty());
        app.act(Action::CloseWin(Win::PianoDlg));
        assert!(vol(&app).is_empty(), "Ã— takes the points back");
        app.state.piano.lane = piano::Lane::Velocity;
    }
    frame(&mut app, &mut c, None);

    // Alt+Q opens Quantize (spec: ui/piano-quantize.md): Reset's settings on the Default template at once, "53%"
    // after a notch of Start time, the duration and template menus; Accept is one undo step, the settings and the
    // template are kept for the next opening and Ã— puts the notes back.
    {
        use crate::piano_dlg::{Act as DAct, Knob as DKnob, Tool};
        use crate::quantize::{Mode, QCmd};
        let click = |app: &mut App, a: Action| {
            let r = hit_rect(app, &a);
            app.mouse_move(r.cx(), r.cy());
            app.mouse_down();
            app.mouse_up();
        };
        let mine = |app: &App| {
            piano::notes(&app.state.session)
                .iter()
                .filter(|n| n.channel == ch)
                .map(|n| (n.position, n.length))
                .collect::<Vec<_>>()
        };
        assert_eq!(app.state.session.project.ppq, 96);
        put(
            &mut app,
            &[(5, 20, 60), (30, 30, 62), (50, 10, 64), (70, 40, 65)],
        );
        let before = mine(&app);
        key(&mut app, "q", false, true, false);
        assert!(app.state.shown(Win::PianoDlg) && app.state.piano_dlg.tool == Tool::Quantize);
        assert_eq!(
            mine(&app),
            [(3, 22), (27, 27), (49, 5), (71, 44)],
            "Reset's settings, as FL's"
        );
        frame(&mut app, &mut c, None);
        let k = hit_rect(&app, &Action::Knob(KnobId::PianoDlg(DKnob::QStart)));
        app.mouse_move(k.cx(), k.cy());
        app.wheel(0.0, 1.0, false, false);
        assert_eq!(app.hint.as_ref(), "53%");
        frame(&mut app, &mut c, None);
        app.act(Action::PianoDlg(DAct::DurMenu));
        let pop = app
            .state
            .playlist
            .popup
            .take()
            .expect("the duration box opens its menu");
        assert_eq!(
            pop.items
                .iter()
                .filter(|i| matches!(i.cmd, Cmd::Quant(QCmd::Mode(_))))
                .count(),
            4
        );
        crate::playlist::run(&mut app, Cmd::Quant(QCmd::Mode(Mode::LeaveDuration)));
        assert_eq!(
            mine(&app).iter().map(|n| n.1).collect::<Vec<_>>(),
            [20, 30, 10, 40],
            "Leave duration keeps the lengths"
        );
        app.act(Action::PianoDlg(DAct::TemplateMenu));
        let pop = app
            .state
            .playlist
            .popup
            .take()
            .expect("the â–¸ opens the template menu");
        assert!(
            pop.items
                .iter()
                .any(|i| i.label == "Default" && i.mark == crate::playlist::Mark::Radio(true)),
            "Default ticked"
        );
        assert!(
            matches!(
                pop.items.last().map(|i| &i.cmd),
                Some(Cmd::Quant(QCmd::Snap(7)))
            ),
            "the Snap grids last"
        );
        crate::playlist::run(&mut app, Cmd::Quant(QCmd::Snap(1)));
        assert_eq!(app.state.piano_dlg.quant_tpl.0.name, "Beat");
        frame(&mut app, &mut c, None);
        click(&mut app, Action::PianoDlg(DAct::Accept));
        assert!(!app.state.shown(Win::PianoDlg));
        assert!(piano::undo(&mut app.state));
        assert_eq!(mine(&app), before, "one undo step");
        key(&mut app, "q", false, true, false);
        assert_eq!(
            (
                app.state.piano_dlg.quant.mode,
                app.state.piano_dlg.quant_tpl.0.name.as_str()
            ),
            (Mode::LeaveDuration, "Beat"),
            "kept"
        );
        assert_ne!(mine(&app), before);
        app.act(Action::CloseWin(Win::PianoDlg));
        assert_eq!(mine(&app), before, "Ã— puts the notes back");
    }
    frame(&mut app, &mut c, None);

    // Alt+U opens Chop (spec: ui/piano-chop.md): Reset's settings cut the notes into steps at once, a notch of Time
    // mul doubles them, the â–¸ menu ticks Default; Accept is one undo step, the settings are kept for the next
    // opening and Ã— puts the notes back.
    {
        use crate::piano_dlg::{Act as DAct, Knob as DKnob, Tool};
        let mine = |app: &App| {
            piano::notes(&app.state.session)
                .iter()
                .filter(|n| n.channel == ch)
                .map(|n| (n.position, n.length, n.unk14))
                .collect::<Vec<_>>()
        };
        put(&mut app, &[(0, 96, 60), (96, 48, 62)]);
        let before = mine(&app);
        key(&mut app, "u", false, true, false);
        assert!(app.state.shown(Win::PianoDlg) && app.state.piano_dlg.tool == Tool::Chop);
        assert_eq!(
            mine(&app),
            [
                (0, 24, 1),
                (24, 24, 1),
                (48, 24, 1),
                (72, 24, 1),
                (96, 24, 2),
                (120, 24, 2)
            ],
            "Default, grouped by note"
        );
        frame(&mut app, &mut c, None);
        let k = hit_rect(&app, &Action::Knob(KnobId::PianoDlg(DKnob::ChopTimeMul)));
        app.mouse_move(k.cx(), k.cy());
        app.wheel(0.0, 1.0, false, false);
        assert_eq!(app.hint.as_ref(), "Time multiplicator: x2");
        assert_eq!(mine(&app), [(0, 48, 1), (48, 48, 1), (96, 48, 2)]);
        frame(&mut app, &mut c, None);
        app.act(Action::PianoDlg(DAct::TemplateMenu));
        let pop = app
            .state
            .playlist
            .popup
            .take()
            .expect("the â–¸ opens the pattern menu");
        assert!(
            pop.items
                .iter()
                .any(|i| i.label == "Default" && i.mark == crate::playlist::Mark::Radio(true)),
            "Default ticked"
        );
        assert!(pop.items.iter().all(|i| i.sep
            || i.head
            || i.col
            || matches!(i.cmd, Cmd::ChopPattern(_))
            || !i.children.is_empty()));
        crate::playlist::run(&mut app, Cmd::ChopPattern(None));
        app.act(Action::PianoDlg(DAct::Group));
        assert_eq!(
            mine(&app),
            [(0, 48, 0), (48, 48, 0), (96, 48, 0)],
            "Group notes off"
        );
        frame(&mut app, &mut c, None);
        app.act(Action::PianoDlg(DAct::Accept));
        assert!(!app.state.shown(Win::PianoDlg));
        assert!(piano::undo(&mut app.state));
        assert_eq!(mine(&app), before, "one undo step");
        key(&mut app, "u", false, true, false);
        assert_eq!(
            (
                app.state.piano_dlg.chop.time_mul,
                app.state.piano_dlg.chop.group
            ),
            (4, false),
            "kept"
        );
        assert_ne!(mine(&app), before);
        app.act(Action::CloseWin(Win::PianoDlg));
        assert_eq!(mine(&app), before, "Ã— puts the notes back");
    }
    frame(&mut app, &mut c, None);

    // Another pattern shown while a dialog previews (New pattern, the pattern selector): the pattern previewed on
    // gets its notes back on Ã—, on Accept and when the preview starts again on the new pattern, as no undo step
    // holds the preview.
    {
        use crate::piano_dlg::Act as DAct;
        let pat = app.state.pattern();
        let notes_of = |app: &App, n: u16| {
            app.state
                .session
                .project
                .patterns
                .iter()
                .find(|p| p.number == n)
                .map(|p| p.notes.clone())
                .unwrap_or_default()
        };
        put(&mut app, &[(0, 96, 60), (96, 48, 62)]);
        let before = notes_of(&app, pat);
        for close in [
            Action::CloseWin(Win::PianoDlg),
            Action::PianoDlg(DAct::Accept),
        ] {
            key(&mut app, "u", false, true, false);
            assert_ne!(notes_of(&app, pat), before, "previewed");
            app.state.set_pattern(pat + 1);
            app.act(close.clone());
            assert_eq!(
                notes_of(&app, pat),
                before,
                "{close:?} puts back the pattern previewed on"
            );
            assert!(!app.state.shown(Win::PianoDlg));
            app.state.set_pattern(pat);
        }
        key(&mut app, "u", false, true, false);
        app.state.set_pattern(pat + 1);
        app.act(Action::PianoDlg(DAct::Group));
        assert_eq!(
            notes_of(&app, pat),
            before,
            "a preview on the new pattern puts the old one back"
        );
        app.act(Action::CloseWin(Win::PianoDlg));
        app.state.set_pattern(pat);
        assert_eq!(notes_of(&app, pat), before);
    }
    frame(&mut app, &mut c, None);

    // The toolbar's tools button opens the Tools menu.
    let r = hit_rect(&app, &Action::PianoToolsMenu);
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    app.mouse_up();
    assert!(
        app.state
            .playlist
            .popup
            .take()
            .is_some_and(|p| p.items.iter().any(|i| i.cmd == Cmd::Piano(NCmd::Glue)))
    );

    // Alt+V hides and shows the ghost channels.
    assert!(app.state.piano.ghosts);
    key(&mut app, "v", false, true, false);
    assert!(!app.state.piano.ghosts);
    frame(&mut app, &mut c, None);
    key(&mut app, "v", false, true, false);
    assert!(app.state.piano.ghosts);

    // Alt+T adds a time marker at the play-start marker (stopped), snapped to a step.
    app.state.session.pat_pos = 200;
    key(&mut app, "t", false, true, false);
    assert_eq!(
        piano::pattern_mut(&mut app.state.session).markers,
        vec![model::TimeMarker::new(192, "Marker 1")]
    );
    // It is saved with the pattern and comes back on open.
    let path = std::env::temp_dir().join(format!("os_piano_marker_{}.flp", std::process::id()));
    app.save_to(path.clone());
    assert!(
        app.state
            .message
            .as_deref()
            .is_some_and(|m| m.starts_with("Saved")),
        "{:?}",
        app.state.message
    );
    app.open(path.clone());
    let _ = std::fs::remove_file(&path);
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    assert_eq!(
        piano::pattern_mut(&mut app.state.session).markers,
        vec![model::TimeMarker::new(192, "Marker 1")]
    );
    frame(&mut app, &mut c, None);

    // Ctrl+K cycles to the next channel, wrapping; with the typing keyboard off G / K step too.
    let n = app.state.session.project.channels.len();
    key(&mut app, "k", true, false, false);
    assert_eq!(app.state.selected_channel, 1);
    if app.typing_on() {
        app.toggle_typing();
    }
    key(&mut app, "g", false, false, false);
    key(&mut app, "g", false, false, false);
    assert_eq!(app.state.selected_channel, n - 1);
    // H / J skip channels without notes in the pattern.
    key(&mut app, "j", false, false, false);
    assert!(
        piano::notes(&app.state.session)
            .iter()
            .any(|nt| Some(nt.channel) == piano::channel(&app.state))
    );
    app.state.selected_channel = 0;
    frame(&mut app, &mut c, None);

    // The wheel over the keyboard scrolls like the grid and Ctrl+wheel there zooms time; Ctrl+middle-drag zooms
    // the keys around the press (up = taller); Alt+wheel over the ruler and PgUp / PgDn zoom time.
    let keys = hit_rect(&app, &Action::PianoKeys);
    app.mouse_move(keys.cx(), keys.cy());
    let sy = app.state.piano.scroll_y;
    app.wheel(0.0, 1.0, false, false);
    app.ease_to_end();
    assert!(
        app.state.piano.scroll_y < sy,
        "wheel up over the keys scrolls up"
    );
    assert_eq!(app.state.piano.row_h, views::piano::ROW);
    let z = app.state.piano.px_per_beat;
    app.wheel(0.0, 1.0, false, true);
    app.ease_to_end();
    assert!(
        app.state.piano.px_per_beat > z,
        "Ctrl+wheel over the keys zooms time"
    );
    assert_eq!(app.state.piano.row_h, views::piano::ROW);
    frame(&mut app, &mut c, None);
    for area in [Action::PianoKeys, Action::PianoGrid] {
        let r = hit_rect(&app, &area);
        let (x, y) = (r.cx(), r.cy());
        app.state.piano.row_h = views::piano::ROW;
        app.mouse_move(x, y);
        let k0 = app.piano_geom().unwrap().key_at(y);
        app.ctrl = true;
        app.mouse_down_middle();
        app.ctrl = false;
        app.mouse_move(x, y - 60.0);
        app.ease_to_end();
        assert!(
            app.state.piano.row_h > views::piano::ROW,
            "{area:?}: dragging up makes rows taller"
        );
        assert_eq!(
            app.piano_geom().unwrap().key_at(y),
            k0,
            "{area:?}: the key at the press stays"
        );
        app.mouse_move(x, y + 200.0);
        app.ease_to_end();
        assert_eq!(
            app.state.piano.row_h,
            piano::MIN_ROW,
            "{area:?}: dragging down shrinks to the minimum"
        );
        app.mouse_up();
        frame(&mut app, &mut c, None);
    }
    // Without Ctrl the middle button still pans.
    app.state.piano.row_h = views::piano::ROW;
    let r = hit_rect(&app, &Action::PianoGrid);
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_middle();
    app.mouse_move(r.cx(), r.cy() - 40.0);
    app.mouse_up();
    assert_eq!(app.state.piano.row_h, views::piano::ROW);
    frame(&mut app, &mut c, None);
    let z = app.state.piano.px_per_beat;
    let ruler = hit_rect(&app, &Action::PianoRuler);
    app.mouse_move(ruler.cx(), ruler.cy());
    app.alt = true;
    app.wheel(0.0, 1.0, false, false);
    app.alt = false;
    app.ease_to_end();
    assert!(app.state.piano.px_per_beat > z);
    let z = app.state.piano.px_per_beat;
    app.key(&Key::Named(NamedKey::PageDown), false, false);
    assert!(app.state.piano.px_per_beat < z);
    frame(&mut app, &mut c, None);
}
