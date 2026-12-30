// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// What the grid shades from each tick on (spec: ui/piano-scale-highlighting.md §2, §6), and what it looks like:
/// a scale's rows, a key marker's from its tick, every row light with Note grid highlights off.
#[test]
fn scale_highlighting_shades_rows() {
    use crate::app::{Action, App, Win};
    use model::{scale_keys, ScaleHighlight, TimeMarker};
    let mut app = App::new(None);
    assert_eq!(
        highlight_spans(&app.state),
        vec![(0, scale_keys(0, 0))],
        "Black notes"
    );
    app.state
        .session
        .project
        .project_mut_for_test()
        .scale_highlight = Some(ScaleHighlight { mode: 0, root: 2 });
    let bar = u32::from(app.state.session.project.ppq) * 4;
    pattern_mut(&mut app.state.session)
        .markers
        .push(TimeMarker::key(bar, 9, 12));
    assert_eq!(
        highlight_spans(&app.state),
        vec![(0, scale_keys(0, 2)), (bar, scale_keys(12, 9))]
    );
    assert_eq!(label_root(&app.state), 2);

    let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    app.act(Action::ToggleWin(Win::PianoRoll));
    app.paint(&mut c, None);
    app.paint(&mut c, None);
    let g = app.piano_geom().expect("the piano roll is open");
    let (lo, hi) = g.visible_keys();
    let base = (lo + 11) / 12 * 12;
    assert!(base + 11 <= hi, "an octave in view: {lo}..{hi}");
    let mut px = vec![0u32; 1920 * 1080];
    let row = |px: &[u32], key: i32, tick: u32| {
        let x = g.x_of((tick + g.step / 2) as f32) as usize;
        px[(g.y_of(key) + g.row / 2.0) as usize * 1920 + x] & 0xffffff
    };
    c.copy_to_xrgb(&mut px);
    let (light, dark) = (row(&px, base + 4, 0), row(&px, base + 3, 0));
    assert_ne!(light, dark, "E is in D major, D# is not");
    let pcs = |px: &[u32], tick: u32| -> u16 {
        (0..12)
            .filter(|&pc| row(px, base + pc, tick) == light)
            .fold(0, |k, pc| k | 1 << pc)
    };
    assert_eq!(pcs(&px, 0), scale_keys(0, 2), "D major before the marker");
    assert_eq!(
        pcs(&px, bar),
        scale_keys(12, 9),
        "A minor pentatonic from the key marker on"
    );

    app.state.piano.highlights = false;
    app.paint(&mut c, None);
    c.copy_to_xrgb(&mut px);
    assert_eq!(
        (pcs(&px, 0), pcs(&px, bar)),
        (0xFFF, 0xFFF),
        "Note grid highlights off: every row light"
    );
}

#[test]
fn new_notes_copy_controls_not_place_or_mute() {
    use super::*;
    let mut from = Note {
        velocity: 33,
        pan: 10,
        release: 90,
        mod_x: 200,
        mod_y: 7,
        fine_pitch: 130,
        repeat: 3,
        group: 0x05,
        ..Note::step(0, 480)
    };
    from.group |= Note::MUTED | Note::PORTA;
    from.flags |= Note::SLIDE;
    let mut to = Note {
        length: 48,
        key: 72,
        ..Note::step(1, 96)
    };
    copy_controls(&from, &mut to);
    assert_eq!(
        (
            to.velocity,
            to.pan,
            to.release,
            to.mod_x,
            to.mod_y,
            to.fine_pitch,
            to.repeat
        ),
        (33, 10, 90, 200, 7, 130, 3)
    );
    assert_eq!(
        to.group,
        0x05 | Note::PORTA,
        "the colour and the portamento switch come along, the mute does not"
    );
    assert!(to.slide(), "a slide note's template makes slide notes");
    copy_controls(&Note::step(0, 0), &mut to);
    assert!(
        !to.slide() && !to.porta(),
        "a plain note's template makes plain notes"
    );
    assert_eq!(
        (to.position, to.length, to.key, to.channel),
        (96, 48, 72, 1)
    );
}

#[test]
fn lanes_map_values_and_centres() {
    let panel = Rect::new(0.0, 100.0, 10.0, 200.0);
    for lane in Lane::ALL.iter().copied().take(Lane::NOTE_LANES) {
        for v in [0u8, 1, 14, 64, 100, 120] {
            let v = v.min(lane.max() as u8);
            assert_eq!(lane.value_at(panel, lane.y_of(panel, v)), v, "{lane:?} {v}");
        }
        if let Some(c) = lane.center() {
            assert!(
                (lane.y_of(panel, c) - 200.0).abs() < 1.0,
                "{lane:?} centre sits mid-panel"
            );
        }
    }
    let mut n = Note::step(0, 0);
    Lane::Cutoff.set(&mut n, 77);
    assert_eq!((n.mod_x, Lane::Cutoff.get(&n)), (77, 77));
}

/// Repeat lane (spec: ui/piano-roll.md §7a): 15 values in 21 px steps of a 294 px panel, clamped at 14.
#[test]
fn repeat_lane_steps() {
    let panel = Rect::new(0.0, 621.0, 100.0, 294.0);
    assert_eq!(Lane::Repeat.value_at(panel, panel.bottom()), 0);
    assert_eq!(Lane::Repeat.value_at(panel, panel.bottom() - 21.0 * 6.0), 6);
    assert_eq!(Lane::Repeat.value_at(panel, panel.y - 40.0), 14);
    let mut n = Note::step(0, 0);
    Lane::Repeat.set(&mut n, 9);
    assert_eq!(n.repeat, 9);
}

/// Channel lanes (spec: ui/piano-roll.md §7b): linear value <-> height; volume bars start at the bottom.
#[test]
fn channel_lanes_map_values() {
    let panel = Rect::new(0.0, 621.0, 100.0, 294.0);
    for lane in [Lane::ChanVolume, Lane::ChanPan] {
        assert_eq!(lane.control_at(panel, panel.bottom(), 0), 0);
        assert_eq!(lane.control_at(panel, panel.y, 0), 12800);
        assert_eq!(lane.control_at(panel, panel.bottom() - 147.0, 0), 6400);
        assert!((lane.control_y(panel, 6400, 0) - 768.0).abs() < 0.6);
    }
    assert_eq!(Lane::ChanVolume.control_base(panel, 0), panel.bottom());
    assert!((Lane::ChanPan.control_base(panel, 0) - 768.0).abs() < 0.6);
    // Pitch: 1.64 cents per pixel around the window centre.
    assert_eq!(Lane::ChanPitch.control_at(panel, 768.0, 0), 0);
    let c = Lane::ChanPitch.control_at(panel, 768.0 - 100.0, 0);
    assert!((c - 164).abs() <= 1, "{c}");
    // Scrolled: the same height reads a different value; the zero line moves.
    assert_eq!(Lane::ChanPitch.control_at(panel, 768.0, 1365), 1365);
    let y0 = Lane::ChanPitch.control_base(panel, 1365);
    assert!(y0 > panel.bottom(), "zero line scrolled out of view: {y0}");
    assert!((Lane::ChanPitch.control_y(panel, 1365, 1365) - 768.0).abs() < 0.6);
    // Values are limited to the lane's ±4800 cents.
    assert_eq!(Lane::ChanPitch.control_at(panel, -100000.0, 0), PITCH_RANGE);
    assert_eq!(clamp_pitch_center(99999), PITCH_RANGE - 241);
    assert_eq!(clamp_pitch_center(-99999), -(PITCH_RANGE - 241));
    assert_eq!(Lane::ChanPitch.param(), Some(ControlPoint::PITCH));
}

/// Control points keep position order, replace the same position and target, erase by range, undo.
#[test]
fn control_points_edit_and_undo() {
    let mut a = app();
    let s = &mut a.state;
    snapshot(&mut s.session);
    set_control(&mut s.session, 0, ControlPoint::VOLUME, 48, 100);
    set_control(&mut s.session, 0, ControlPoint::PAN, 24, 6400);
    set_control(&mut s.session, 0, ControlPoint::VOLUME, 48, 200);
    assert_eq!(controls(&s.session).len(), 2);
    assert_eq!(controls(&s.session)[0].position, 24);
    assert_eq!(controls(&s.session)[1].value, 200);
    assert_eq!(
        erase_controls(&mut s.session, 0, ControlPoint::VOLUME, 0, 100),
        1
    );
    assert_eq!(controls(&s.session).len(), 1);
    assert!(undo(s));
    assert!(controls(&s.session).is_empty());
}

use super::*;
use crate::app::App;

fn app() -> App {
    let mut a = App::new(None);
    a.state.selected_channel = 4;
    a
}

#[test]
fn slice_shift_paste_mute() {
    let mut a = app();
    let s = &mut a.state;
    let i = add_note(s, 4, 0, 60);
    pattern_mut(&mut s.session).notes[i].length = 96;
    assert_eq!(slice(s, 48), 1);
    let ns: Vec<(u32, u32)> = notes(&s.session)
        .iter()
        .map(|n| (n.position, n.length))
        .collect();
    assert_eq!(ns, vec![(0, 48), (48, 48)]);
    assert!(shift(s, &[0, 1], 24, 12));
    assert_eq!(
        (notes(&s.session)[0].position, notes(&s.session)[0].key),
        (24, 72)
    );
    assert!(!shift(s, &[0], -48, 0), "would go before tick 0");
    let clip = notes(&s.session).to_vec();
    paste(s, &clip, 384);
    assert_eq!(notes(&s.session).len(), 4);
    assert_eq!(s.piano.selection(s.pattern(), Some(4)).len(), 2);
    assert_eq!(notes(&s.session)[2].position, 384);
    let mut n = notes(&s.session)[0];
    n.set_muted(true);
    assert!(n.muted() && n.group == Note::MUTED);
    n.set_muted(false);
    assert_eq!(n.group, 0);
}

#[test]
fn paste_before_source_keeps_original_identity_through_undo_and_redo() {
    let mut app = app();
    let s = &mut app.state;
    let i = add_note(s, 4, 96, 60);
    session::control::settle_in(&mut s.session);
    let source = notes(&s.session)[i];
    assert!(!source.id.is_none());
    s.session.history.reset();

    paste(s, &[source], 0);
    session::history::settle(&mut s.session);
    session::control::settle_in(&mut s.session);
    // Check numeric ids explicitly because model::Id equality ignores them.
    let copy_id = notes(&s.session)
        .iter()
        .find(|n| n.position == 0)
        .unwrap()
        .id
        .0;
    let original_id = notes(&s.session)
        .iter()
        .find(|n| n.position == 96)
        .unwrap()
        .id
        .0;
    assert_ne!(copy_id, 0);
    assert_ne!(copy_id, original_id);
    assert_eq!(original_id, source.id.0);

    assert!(session::history::undo_in(&mut s.session).is_some());
    assert_eq!(notes(&s.session).len(), 1);
    assert_eq!(notes(&s.session)[0].id.0, source.id.0);
    assert!(session::history::redo_in(&mut s.session).is_some());
    assert_eq!(
        notes(&s.session)
            .iter()
            .find(|n| n.position == 0)
            .unwrap()
            .id
            .0,
        copy_id
    );
    assert_eq!(
        notes(&s.session)
            .iter()
            .find(|n| n.position == 96)
            .unwrap()
            .id
            .0,
        source.id.0
    );
}

#[test]
fn slicing_and_chopping_assign_new_ids_to_the_later_pieces() {
    let mut app = app();
    let s = &mut app.state;
    let i = add_note(s, 4, 0, 60);
    pattern_mut(&mut s.session).notes[i].length = 96;
    session::control::settle_in(&mut s.session);
    let original = notes(&s.session)[i].id.0;
    assert_ne!(original, 0);
    s.session.history.reset();

    assert_eq!(slice(s, 48), 1);
    session::history::settle(&mut s.session);
    session::control::settle_in(&mut s.session);
    let split = notes(&s.session)[1].id.0;
    assert_eq!(notes(&s.session)[0].id.0, original);
    assert_ne!(split, 0);
    assert_ne!(split, original);

    s.piano.clear_selection();
    assert!(crate::piano_tools::apply_as(
        s,
        |_, ns| crate::piano_tools::chop_from_start(ns, 24),
        Some("Piano roll chop"),
    ));
    session::history::settle(&mut s.session);
    session::control::settle_in(&mut s.session);
    let ids: std::collections::HashSet<_> = notes(&s.session).iter().map(|n| n.id.0).collect();
    assert_eq!(ids.len(), 4);
    assert!(!ids.contains(&0));
    assert_eq!(notes(&s.session)[0].id.0, original);
    assert_eq!(notes(&s.session)[2].id.0, split);
    assert!(session::history::undo_in(&mut s.session).is_some());
    assert_eq!(
        notes(&s.session).iter().map(|n| n.id.0).collect::<Vec<_>>(),
        [original, split]
    );
    assert!(session::history::redo_in(&mut s.session).is_some());
    assert_eq!(
        notes(&s.session)
            .iter()
            .map(|n| n.id.0)
            .collect::<std::collections::HashSet<_>>(),
        ids
    );
}

#[test]
fn add_sort_select_undo() {
    let mut a = app();
    let s = &mut a.state;
    snapshot(&mut s.session);
    let i = add_note(s, 4, 192, 72);
    assert_eq!(notes(&s.session)[i].length, 48, "first note is PPQ/2 long");
    assert_eq!(notes(&s.session)[i].velocity, 100);
    snapshot(&mut s.session);
    let j = add_note(s, 4, 0, 60);
    s.piano.select(s.pattern(), 4, vec![j]);
    finish_edit(s);
    assert_eq!(notes(&s.session)[0].position, 0, "sorted by position");
    assert_eq!(
        s.piano.selection(s.pattern(), Some(4)),
        vec![0],
        "selection follows the sort"
    );
    assert!(undo(s));
    assert_eq!(notes(&s.session).len(), 1);
    assert!(undo(s));
    assert!(notes(&s.session).is_empty());
    assert!(!undo(s));
}

#[test]
fn geometry_round_trips() {
    let a = app();
    let g = Geom::new(&a.state, Rect::new(282.0, 147.0, 1600.0, 700.0));
    for key in [0, 59, 60, 72, 131] {
        let y = g.y_of(key) + 8.0;
        assert_eq!(g.key_at(y), key);
    }
    assert_eq!(
        crate::piano_snap::place(&a.state, &g, g.tick_at(g.x_of(100.0)), false),
        96
    );
    assert_eq!(key_name_check(60), "C5");
}

/// A new project's empty channels play the built-in tone, and the pattern ends on the bar.
#[test]
fn new_project_notes_are_audible() {
    let mut a = app();
    add_note(&mut a.state, 4, 0, 72);
    let mut lib = engine::SampleLibrary::new(None);
    let mut e = engine::Engine::new(
        &a.state.session.project,
        &mut lib,
        48000,
        engine::PlayMode::Pattern(1),
    );
    let mut buf = vec![0.0f32; 2 * 512];
    e.process(&mut buf);
    assert_eq!(
        e.sounding().collect::<Vec<_>>(),
        vec![(4, 72)],
        "the note is reported while it plays"
    );
    let mut peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    while !e.past_end() {
        e.process(&mut buf);
        peak = buf.iter().fold(peak, |m, v| m.max(v.abs()));
    }
    assert!(peak > 0.05, "peak {peak}");
    // One bar at 130 BPM (PPQ 96): 4 beats = 88615 frames at 48 kHz; blocks of 512.
    assert!(
        e.position().abs_diff(88_615) < 512,
        "loop point {}",
        e.position()
    );
}

/// An edit swapped in mid-pattern is heard right away: notes ahead of the playhead play, notes
/// behind it are not retriggered.
#[test]
fn live_edits_continue_at_position() {
    let mut a = app();
    let mut lib = engine::SampleLibrary::new(None);
    let mode = engine::PlayMode::Pattern(1);
    add_note(&mut a.state, 4, 0, 60);
    let mut old = engine::Engine::new(&a.state.session.project, &mut lib, 48000, mode);
    let mut buf = vec![0.0f32; 2 * 512];
    for _ in 0..40 {
        old.process(&mut buf); // ~0.43 s: past beat 1 (0.46 s at 130 BPM is beat 2)
    }
    let pos = old.position();
    add_note(&mut a.state, 4, 96, 72); // beat 2, ahead of the playhead
    let mut e = engine::Engine::new(&a.state.session.project, &mut lib, 48000, mode);
    e.continue_from(&mut old);
    assert_eq!(e.position(), pos);
    let mut keys = Vec::new();
    for _ in 0..20 {
        e.process(&mut buf);
        keys.extend(e.sounding().map(|(_, k)| k));
    }
    assert!(keys.contains(&72), "new note ahead plays");
    assert!(!keys.contains(&60), "old note is not retriggered");
}

fn peak(buf: &[f32]) -> f32 {
    buf.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

/// Pattern playback loops inside the engine, exactly on the bar line (no gap, no rebuild).
#[test]
fn pattern_loop_is_sample_accurate() {
    let mut a = app();
    add_note(&mut a.state, 4, 0, 60);
    let mut lib = engine::SampleLibrary::new(None);
    let mut e = engine::Engine::new(
        &a.state.session.project,
        &mut lib,
        48000,
        engine::PlayMode::Pattern(1),
    );
    e.set_looping(true);
    let mut buf = vec![0.0f32; 2 * 512];
    let mut retriggered = false;
    for i in 0..200 {
        e.process(&mut buf);
        // One bar at 130 BPM is 88615 frames: block 173 holds the loop point.
        if i == 173 {
            retriggered = e.sounding().any(|(_, k)| k == 60);
        }
    }
    assert!(!e.finished());
    assert_eq!(
        e.position(),
        200 * 512 - 88_615,
        "wrapped on the exact frame"
    );
    assert!(retriggered, "the first note plays again at the loop point");
}

/// Channel volume / mute and mixer fader edits reach a voice that is already ringing.
#[test]
fn mixer_and_channel_edits_reach_ringing_voices() {
    let mode = engine::PlayMode::Pattern(1);
    let mut lib = engine::SampleLibrary::new(None);
    let mut buf = vec![0.0f32; 2 * 512];
    for edit in 0..3 {
        let mut a = app();
        add_note(&mut a.state, 4, 0, 60);
        let mut old = engine::Engine::new(&a.state.session.project, &mut lib, 48000, mode);
        for _ in 0..4 {
            old.process(&mut buf);
        }
        assert!(peak(&buf) > 0.05, "pluck rings");
        let p = a.state.session.project.project_mut_for_test();
        match edit {
            0 => p.channels[4].volume = 0.0,
            1 => p.channels[4].enabled = false,
            _ => {
                let t = p.channels[4].mixer_track;
                p.mixer.iter_mut().find(|m| m.index == t).unwrap().volume = Some(0.0);
            }
        }
        let mut e = engine::Engine::new(&a.state.session.project, &mut lib, 48000, mode);
        e.continue_from(&mut old);
        // The rest of the tick already rendered, then the ramp down: a mixer gain moves at most 0.001 per sample at
        // 44.1 kHz (about 1000 samples from unity to silence; spec: audio/mixer.md "Gains ramp").
        for _ in 0..3 {
            e.process(&mut buf);
        }
        e.process(&mut buf);
        assert_eq!(peak(&buf), 0.0, "edit {edit} silences the ringing voice");
    }
}

/// A tempo change keeps the musical position: the tick goes on where it was, the frames continue, and the ticks
/// after it follow the new tempo.
#[test]
fn tempo_change_keeps_tick() {
    let mut a = app();
    add_note(&mut a.state, 4, 0, 60);
    let mut lib = engine::SampleLibrary::new(None);
    let mode = engine::PlayMode::Pattern(1);
    a.state.session.project.project_mut_for_test().tempo = Some(130.0);
    let mut old = engine::Engine::new(&a.state.session.project, &mut lib, 48000, mode);
    let mut buf = vec![0.0f32; 2 * 500];
    for _ in 0..10 {
        old.process(&mut buf);
    }
    let (tick, frame) = (old.tick_position(), old.position());
    a.state.session.project.project_mut_for_test().tempo = Some(65.0);
    let mut e = engine::Engine::new(&a.state.session.project, &mut lib, 48000, mode);
    e.continue_from(&mut old);
    assert_eq!(
        (e.tick_position(), e.position()),
        (tick, frame),
        "same tick, same frame"
    );
    // Past the tick already rendered, ticks are 48000 * 60 / (65 * 96) = 461.5 frames long.
    e.process(&mut buf);
    let (t0, f0) = (e.tick_position(), e.position());
    let mut ten = vec![0.0f32; 2 * 4615];
    e.process(&mut ten);
    let per_tick = (e.position() - f0) as f64 / (e.tick_position() - t0);
    assert!((per_tick - 461.5).abs() < 1.0, "{per_tick} frames per tick");
}

/// Live notes ring until note off, then fade out within the release; the engine with no
/// schedule stays idle (finished) until a note arrives.
#[test]
fn live_note_on_off() {
    let a = app();
    let mut lib = engine::SampleLibrary::new(None);
    let mut e = engine::Engine::new(
        &a.state.session.project,
        &mut lib,
        48000,
        engine::PlayMode::Pattern(1),
    );
    e.clear_schedule();
    assert!(e.finished());
    let mut buf = vec![0.0f32; 2 * 256];
    e.note_on(4, 60, 100);
    assert!(!e.finished());
    e.process(&mut buf);
    assert!(peak(&buf) > 0.01, "sounds in the first block");
    assert_eq!(e.sounding().collect::<Vec<_>>(), vec![(4, 60)]);
    for _ in 0..20 {
        e.process(&mut buf); // held: rings on
    }
    assert!(
        peak(&buf) > 0.001 && e.sounding().count() == 1,
        "held note rings"
    );
    e.note_off(4, 60);
    assert_eq!(e.sounding().count(), 0);
    for _ in 0..5 {
        e.process(&mut buf); // the rest of the tick already rendered, the 15 ms fade (720 frames), a silent block
    }
    assert_eq!(peak(&buf), 0.0, "released");
    assert!(e.finished());
}

/// Typing keyboard: physical keys map to notes on the selected channel, light the keys, take the
/// tool letters, shift octaves, and every note is released.
#[test]
fn typing_keyboard_keys() {
    use crate::keys::KeyCode;
    let mut a = app();
    assert!(a.typing_on(), "on by default");
    assert!(a.typing_key(KeyCode::KeyZ, true, false, false));
    assert!(a.typing_key(KeyCode::KeyQ, true, false, false));
    assert!(
        a.typing_key(KeyCode::KeyQ, true, false, false),
        "repeat is taken, not replayed"
    );
    assert_eq!(a.state.piano.typed, vec![(4, 48), (4, 60)]);
    assert!(a.typing_key(KeyCode::KeyZ, false, false, false));
    assert_eq!(a.state.piano.typed, vec![(4, 60)]);
    assert!(
        !a.typing_key(KeyCode::KeyP, true, true, false),
        "Ctrl+letter stays a shortcut"
    );
    assert!(!a.typing_key(KeyCode::Space, true, false, false));
    assert!(a.typing_key(KeyCode::NumpadAdd, true, false, false));
    assert!(a.typing_key(KeyCode::KeyC, true, false, false));
    assert_eq!(
        a.state.piano.typed,
        vec![(4, 60), (4, 64)],
        "octave up: C is E5"
    );
    a.toggle_typing();
    assert!(!a.typing_on());
    assert!(
        a.state.piano.typed.is_empty(),
        "switching off releases held notes"
    );
    assert!(
        !a.typing_key(KeyCode::KeyZ, true, false, false),
        "letters are shortcuts again"
    );
}

/// Mixer and channel knobs, the fader and mute mark the project for the playing engine.
#[test]
fn playback_edits_are_flagged() {
    use crate::knobs::KnobId;
    let mut a = app();
    for id in [
        KnobId::MixPan(1),
        KnobId::ChanVol(0),
        KnobId::ChanPan(0),
        KnobId::MasterVol,
        KnobId::MasterPitch,
    ] {
        a.state.session.dirty = false;
        a.state.set_knob(id, 0.2);
        assert!(a.state.session.dirty, "{id:?}");
    }
    a.state.session.dirty = false;
    a.act(crate::app::Action::ChannelEnable(0));
    assert!(a.state.session.dirty, "channel mute");
}

fn key_name_check(k: i32) -> String {
    crate::views::piano::key_name(k)
}

/// "Auto zoom in piano roll" (spec: ui/settings-choices.md "Miscellaneous"): opening the window zooms on the
/// pattern (from bar 1, its length plus half a bar fills the grid) and on the channel's pitch range (centred, rows
/// the tallest fitting it plus four spare rows, at most the default × 1.25); without notes, C5 is centred at the
/// smallest rows. Off: the zoom stays.
#[test]
fn auto_zoom_in_piano_roll() {
    use super::*;
    use crate::app::{Action, App, Win};
    use crate::prefs::{set_check, AUTO_ZOOM_PIANO};
    for on in [false, true] {
        set_check(&AUTO_ZOOM_PIANO, on);
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
        app.state.selected_channel = 0;
        // A floating window: a grid about 300 px tall.
        let ws = &mut app.state.wins[Win::PianoRoll.slot().expect("a window")];
        (ws.maxed, ws.rect) = (false, Rect::new(300.0, 150.0, 1000.0, 560.0));
        // C4, D4 ... F#5 (19 keys), an eighth each from the second eighth on: they end in bar 2, a 2-bar pattern.
        let notes: Vec<Note> = (0..10u16)
            .map(|k| Note {
                key: 48 + 2 * k,
                length: 48,
                ..Note::step(0, 48 * (u32::from(k) + 1))
            })
            .collect();
        pattern_mut(&mut app.state.session).notes = notes;
        let open = |app: &mut App| {
            app.state.hide(Win::PianoRoll);
            app.tick();
            app.act(Action::ToggleWin(Win::PianoRoll));
            app.tick();
            let grid = crate::views::piano::grid_rect(&app.state);
            (grid, Geom::new(&app.state, grid))
        };
        let before = (app.state.piano.px_per_beat, app.state.piano.row_h);
        let (grid, g) = open(&mut app);
        if !on {
            assert_eq!(
                (app.state.piano.px_per_beat, app.state.piano.row_h),
                before,
                "off: the zoom stays"
            );
            continue;
        }
        let bar = app.state.session.project.bar_ticks() as f32;
        assert!(
            (grid.w / g.ppt / bar - 2.5).abs() < 0.01,
            "2 bars + half a bar fill the grid: {}",
            grid.w / g.ppt / bar
        );
        assert_eq!(g.scroll_x, 0.0, "from bar 1");
        assert_eq!(
            g.row,
            (grid.h / 23.0).floor(),
            "19 keys + 4 spare rows in {} px",
            grid.h
        );
        assert!(g.row < 22.0);
        let mid = (g.y_of(66) + g.y_of(48) + g.row) / 2.0;
        assert!(
            (mid - grid.cy()).abs() <= g.row,
            "the range is centred: {mid} in {grid:?}"
        );
        // The grid opened is where the window paints it.
        {
            let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
            app.paint(&mut c, None);
            assert_eq!(app.piano_grid, Some(grid));
        }
        // Short notes on few keys: the rows stop at the default × 1.25.
        pattern_mut(&mut app.state.session).notes.truncate(1);
        let (_, g) = open(&mut app);
        assert_eq!(g.row, (ROW * 1.25).floor());
        // No notes: C5 centred at the smallest rows.
        pattern_mut(&mut app.state.session).notes.clear();
        let (grid, g) = open(&mut app);
        assert_eq!(g.row, MIN_ROW);
        assert!(
            (g.y_of(60) + g.row / 2.0 - grid.cy()).abs() <= g.row,
            "C5 centred"
        );
    }
    set_check(&AUTO_ZOOM_PIANO, false);
}

/// Checkered Piano Roll grid: natural vs sharp row differentiation, four-bar phrase alternation,
/// line hierarchy, alignment with notes/ruler/keys across zooms, and partial-damage parity.
#[test]
fn checkered_grid_tones_hierarchy_and_zoom_alignment() {
    use crate::app::{App, Win};
    use crate::playlist::Snap;
    use crate::snap::EditorSnap;

    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    app.state.piano.snap = EditorSnap::Grid(Snap::Line);
    let ch = channel(&app.state).unwrap();
    let note = Note {
        length: 96,
        key: 60,
        ..Note::step(ch, 96)
    };
    pattern_mut(&mut app.state.session).notes = vec![note];

    let mut canvas = ui::Canvas::new(1920, 1080, 1.0).expect("canvas");
    app.paint(&mut canvas, None);
    let grid = app.piano_grid.expect("piano grid");
    center_keys(&mut app.state, grid.h);

    let px_at = |c: &ui::Canvas, x: f32, y: f32| {
        let p = c.pixmap.pixel(x.round() as u32, y.round() as u32).unwrap();
        (p.red(), p.green(), p.blue())
    };
    let lum = |(r, g, b): (u8, u8, u8)| u16::from(r) + u16::from(g) + u16::from(b);

    // Default zoom (96 px/beat): four distinct tones and bar > beat > step line hierarchy.
    app.state.piano.px_per_beat = 96.0;
    app.paint(&mut canvas, None);
    let g = app.piano_geom().unwrap();
    let y_nat = g.y_of(62) + g.row / 2.0; // D5 (natural, no note)
    let y_sharp = g.y_of(61) + g.row / 2.0; // C#5 (sharp, no note)
    let nat_even = px_at(&canvas, g.x_of(36.0), y_nat);
    let nat_odd = px_at(&canvas, g.x_of((4 * g.bar) as f32 + 36.0), y_nat);
    let sharp_even = px_at(&canvas, g.x_of(36.0), y_sharp);
    let sharp_odd = px_at(&canvas, g.x_of((4 * g.bar) as f32 + 36.0), y_sharp);
    assert_ne!(
        nat_even, nat_odd,
        "alternating phrases differ on natural rows"
    );
    assert_ne!(
        sharp_even, sharp_odd,
        "alternating phrases differ on sharp rows"
    );
    assert!(
        lum(nat_even) > lum(sharp_even) && lum(nat_odd) > lum(sharp_odd),
        "natural rows stay lighter than sharps"
    );
    assert!(
        lum(nat_even) > lum(sharp_odd),
        "shaded sharp rows stay darker than natural rows"
    );

    // Visual line hierarchy on natural row: bar < beat < step division < cell fill.
    let bar2_x = g.x_of(384.0).floor();
    let beat2_x = g.x_of(96.0).floor();
    let step1_x = g.x_of(24.0).floor();
    let (p_bar, p_beat, p_step) = (
        px_at(&canvas, bar2_x, y_nat),
        px_at(&canvas, beat2_x, y_nat),
        px_at(&canvas, step1_x, y_nat),
    );
    assert!(lum(p_bar) < lum(p_beat), "bar {p_bar:?} < beat {p_beat:?}");
    assert!(
        lum(p_beat) < lum(p_step),
        "beat {p_beat:?} < step {p_step:?}"
    );
    assert!(
        lum(p_step) < lum(nat_even),
        "step {p_step:?} (at x={step1_x}) < cell {nat_even:?}"
    );

    // Alignment across zooms: note rect edges align to the beat line and key row, and zoom preserves ticks.
    for zoom in [12.0_f32, 48.0, 96.0, 192.0] {
        app.state.piano.px_per_beat = zoom;
        app.paint(&mut canvas, None);
        let geom = app.piano_geom().unwrap();
        let nr = geom.note_rect(&note).expect("note rect");
        assert!(
            (nr.x - geom.x_of(96.0)).abs() < 1e-4,
            "note x aligned at zoom {zoom}"
        );
        assert!(
            (nr.y - geom.y_of(60)).abs() < 1e-4,
            "note y aligned at zoom {zoom}"
        );
        assert_eq!(
            notes(&app.state.session)[0],
            note,
            "zoom {zoom} preserves note ticks"
        );
    }

    // Zoomed way out (12 px/beat): beat lines are omitted, and phrases still alternate.
    app.state.piano.px_per_beat = 12.0;
    app.paint(&mut canvas, None);
    let g_low = app.piano_geom().unwrap();
    let y_nat_low = g_low.y_of(62) + g_low.row / 2.0;
    let bar1_beat1 = px_at(&canvas, g_low.x_of(48.0), y_nat_low);
    let bar1_beat2 = px_at(&canvas, g_low.x_of(144.0), y_nat_low);
    let next_phrase = px_at(
        &canvas,
        g_low.x_of((4 * g_low.bar) as f32 + 48.0),
        y_nat_low,
    );
    assert_eq!(
        bar1_beat1, bar1_beat2,
        "beat lines/checkerboard hidden at very low zoom"
    );
    assert_ne!(bar1_beat1, next_phrase, "four-bar phrases alternate");

    // Localized damage repaint matches full repaint pixel-for-pixel with the checkered grid.
    app.state.piano.px_per_beat = 96.0;
    app.paint(&mut canvas, None);
    let _ = app.take_damage();
    let sub_rect = Rect::new(g.x_of(90.0), g.y_of(63), 120.0, g.row * 4.0);
    app.damage_rect(sub_rect);
    let damage = app.take_damage();
    let Some(Some(rects)) = damage else {
        panic!("expected localized note damage")
    };
    app.paint_region(&mut canvas, Some(&rects));
    let mut full = ui::Canvas::new(1920, 1080, 1.0).expect("full canvas");
    app.invalidate();
    app.paint(&mut full, None);
    assert_eq!(
        canvas.pixmap.data(),
        full.pixmap.data(),
        "localized repaint matches full checkered grid"
    );
}
