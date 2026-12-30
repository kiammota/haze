// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// As FL 2024's arranger (measured on its GUI, 2026-11-12): the wheel with the right button held picks the next
/// tool, down for the one to the right, stopping at the ends; the Select tool's drag is a box wherever it starts,
/// Shift toggles the clips it touches; a right click on empty grid clears the selection. Ctrl+A selects every clip
/// and the selection stays.
#[test]
fn playlist_tool_wheel_and_select_box() {
    use crate::playlist::{self as pl, PlTool};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, g, bar) = ruler_app(&mut c);
    pl::arr_mut(&mut app.state.session).clips.clear();
    for (t, track) in [(0, 0), (2 * bar, 0), (0, 1), (2 * bar, 1), (4 * bar, 2)] {
        pl::arr_mut(&mut app.state.session)
            .clips
            .push(model::Clip::new(
                t,
                bar,
                track,
                model::ClipSource::Pattern(1),
            ));
    }
    frame(&mut app, &mut c, None);
    let at = |t: f32, track: u16| (g.x_of(t * bar as f32) + 4.0, g.y_of(track) + 30.0);
    let empty = at(8.0, 5);

    // The tool wheel.
    app.state.playlist.tool = PlTool::Draw;
    let turn = |app: &mut App, dy: f32| {
        app.mouse_move(empty.0, empty.1);
        app.mouse_down_right();
        app.wheel(0.0, dy, false, false);
        app.right_down = false;
        app.mouse_up_from(None);
    };
    turn(&mut app, 1.0);
    assert_eq!(
        app.state.playlist.tool,
        PlTool::Draw,
        "up from the first: it stays"
    );
    turn(&mut app, -1.0);
    assert_eq!(app.state.playlist.tool, PlTool::Paint);
    app.state.playlist.tool = PlTool::Playback;
    turn(&mut app, -1.0);
    assert_eq!(
        app.state.playlist.tool,
        PlTool::Playback,
        "down from the last: it stays"
    );
    turn(&mut app, 1.0);
    assert_eq!(app.state.playlist.tool, PlTool::Zoom);
    assert_eq!(
        pl::clips(&app.state.session).len(),
        5,
        "the right button deleted nothing"
    );
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(
        app.state.playlist.tool,
        PlTool::Zoom,
        "released: the wheel scrolls"
    );

    // The Select tool's box.
    app.state.playlist.tool = PlTool::Select;
    let boxed =
        |app: &mut App, c: &mut Canvas, (x0, y0): (f32, f32), (x1, y1): (f32, f32), shift: bool| {
            // Presses here come faster than a double click's.
            app.state.playlist.last_clip = None;
            app.shift = shift;
            app.mouse_move(x0, y0);
            app.mouse_down();
            for i in 1..=10 {
                let k = i as f32 / 10.0;
                app.mouse_move(x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
            }
            app.mouse_up();
            app.shift = false;
            frame(app, c, None);
        };
    let sel = |app: &App| {
        let mut v: Vec<(u32, u16)> = app
            .state
            .playlist
            .sel
            .iter()
            .map(|&i| pl::clips(&app.state.session)[i])
            .map(|c| (c.position / bar, c.track))
            .collect();
        v.sort_unstable();
        v
    };
    let before: Vec<_> = pl::clips(&app.state.session).to_vec();
    boxed(&mut app, &mut c, at(0.5, 0), at(2.5, 1), false);
    assert_eq!(
        sel(&app),
        [(0, 0), (0, 1), (2, 0), (2, 1)],
        "a box from a clip"
    );
    assert_eq!(pl::clips(&app.state.session), &before[..], "nothing moved");
    boxed(&mut app, &mut c, at(1.5, 0), at(2.5, 0), false);
    assert_eq!(sel(&app), [(2, 0)], "a plain box is the selection");
    boxed(&mut app, &mut c, at(0.5, 0), at(2.5, 1), true);
    assert_eq!(
        sel(&app),
        [(0, 0), (0, 1), (2, 1)],
        "Shift: the selected one goes, the others come"
    );
    let tap = |app: &mut App, c: &mut Canvas, (x, y): (f32, f32), right: bool| {
        app.mouse_move(x, y);
        if right {
            app.mouse_down_right();
            app.right_down = false;
            app.mouse_up_from(None);
        } else {
            app.mouse_down();
            app.mouse_up();
        }
        frame(app, c, None);
    };
    tap(&mut app, &mut c, at(4.5, 2), false);
    assert_eq!(sel(&app), [(4, 2)], "a click on a clip selects it");
    tap(&mut app, &mut c, empty, true);
    assert!(
        sel(&app).is_empty(),
        "a right click on empty grid clears the selection"
    );
    app.state.playlist.tool = PlTool::Draw;
    app.state.playlist.sel = vec![0, 1];
    tap(&mut app, &mut c, empty, true);
    assert!(sel(&app).is_empty(), "in the Draw tool too");
    assert_eq!(
        pl::clips(&app.state.session).len(),
        5,
        "the right click deleted nothing"
    );

    // Ctrl+A after a Ctrl+drag's box, Ctrl still held, the mouse moving on.
    for tool in [PlTool::Draw, PlTool::Select] {
        app.state.playlist.tool = tool;
        app.state.playlist.sel.clear();
        app.ctrl = true;
        boxed(&mut app, &mut c, at(1.5, 0), at(2.5, 1), false);
        app.ctrl = true;
        assert_eq!(sel(&app), [(2, 0), (2, 1)], "{tool:?}");
        app.key(&crate::keys::Key::Character("a".into()), true, false);
        for i in 0..5 {
            app.mouse_move(empty.0 + i as f32, empty.1);
            app.tick();
            frame(&mut app, &mut c, None);
        }
        app.ctrl = false;
        assert_eq!(
            app.state.playlist.sel.len(),
            5,
            "{tool:?}: every clip, and it stays"
        );
    }
}

/// An audio clip's Make unique gives it a copy of its channel; Make unique as sample renders it as it sounds (here at
/// half gain, the second half of its sample) to a new file that it then plays whole. Each is one undo step.
#[test]
fn audio_clip_make_unique_and_as_sample() {
    use crate::playlist as pl;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, _) = ruler_app(&mut c);
    let wav = std::env::temp_dir().join(format!("app-unique-{}.wav", std::process::id()));
    // A ramp: its second half is louder than its first.
    let ramp: Vec<f32> = (0..96000).flat_map(|i| [i as f32 / 96000.0; 2]).collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &ramp).unwrap();
    let i =
        pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 1, 0).expect("audio clip added");
    let rows = app.state.session.project.channels.len();
    let model::ClipSource::Channel(ch) = pl::clips(&app.state.session)[i].source else {
        panic!("an audio clip")
    };
    assert!(
        pl::clip_menu(&app.state.session, i, 0.0, 0.0)
            .items
            .iter()
            .any(|it| it.cmd == pl::Cmd::ClipUniqueSample(i))
    );

    pl::run(&mut app, pl::Cmd::ClipUnique(i));
    assert_eq!(app.state.session.project.channels.len(), rows + 1);
    let copy = app.state.session.project.channels.last().unwrap();
    assert_eq!(
        copy.sample_path,
        app.state.session.project.channels[rows - 1].sample_path
    );
    assert_eq!(
        pl::clips(&app.state.session)[i].source,
        model::ClipSource::Channel(copy.index)
    );
    assert_ne!(copy.index, ch);
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    assert_eq!(
        app.state.session.project.channels.len(),
        rows,
        "undo takes the copy away"
    );
    assert_eq!(
        pl::clips(&app.state.session)[i].source,
        model::ClipSource::Channel(ch)
    );

    // The clip's second half at half gain.
    let len = pl::clips(&app.state.session)[i].length;
    if let Some(cl) = pl::arr_mut(&mut app.state.session).clips.get_mut(i) {
        let w = cl.window.unwrap_or((0.0, 2000.0));
        cl.window = Some((w.1 / 2.0, w.1));
        cl.length = len / 2;
        cl.set_gain(0.5);
    }
    let m = pl::run(&mut app, pl::Cmd::ClipUniqueSample(i)).unwrap_or_default();
    assert!(m.starts_with("Made unique as sample"), "{m}");
    let cl = pl::clips(&app.state.session)[i];
    assert_eq!((cl.window, cl.gain(), cl.length), (None, 1.0, len / 2));
    let made = app
        .state
        .session
        .project
        .channels
        .last()
        .unwrap()
        .sample_path
        .clone()
        .unwrap();
    let smp = engine::sample::load(std::path::Path::new(&made)).expect("the new sample");
    let peak = smp.left.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(
        smp.frames() > smp.rate as usize / 2,
        "about a second: {} frames at {}",
        smp.frames(),
        smp.rate
    );
    assert!(
        peak > 0.2 && peak < 0.5 * 1.05,
        "half gain of a ramp ending near 1: {peak}"
    );
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    assert_eq!(app.state.session.project.channels.len(), rows);
    assert_eq!(
        pl::clips(&app.state.session)[i].source,
        model::ClipSource::Channel(ch)
    );
    let _ = std::fs::remove_file(&wav);
    let _ = std::fs::remove_file(&made);
}

/// Double-clicking an audio clip opens its channel's Lemon Sampler and selects the channel in the rack; one
/// click does not; a pattern clip opens its pattern in the piano roll (spec: ui/playlist.md Â§9, Â§2b).
#[test]
fn audio_clip_double_click_opens_its_sampler() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, ruler, g, bar) = ruler_app(&mut c);
    let wav = std::env::temp_dir().join(format!("app-clip-dblclick-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.5; 96000],
    )
    .unwrap();
    crate::playlist::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 1, 0)
        .expect("audio clip added");
    let row = app.state.session.project.channels.len() - 1;
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements[0]
        .clips
        .push(model::Clip::new(0, bar, 2, model::ClipSource::Pattern(1)));
    frame(&mut app, &mut c, None);
    let _ = ruler;
    let tap = |app: &mut App, c: &mut Canvas, track: u16| {
        let (x, y) = (g.x_of(10.0) + 10.0, g.y_of(track) + 30.0);
        app.mouse_move(x, y);
        app.mouse_down();
        app.mouse_up();
        frame(app, c, None);
    };
    tap(&mut app, &mut c, 1);
    assert_eq!(
        app.state.session.pending_open, None,
        "one click only selects"
    );
    app.state.session.plugins.sampler_failed.push(row);
    tap(&mut app, &mut c, 1);
    assert_eq!(
        app.state.session.pending_open,
        Some(row),
        "a double click opens the clip's sampler"
    );
    assert!(
        !app.state.session.plugins.sampler_failed.contains(&row),
        "opening retries a failed sampler"
    );
    assert_eq!(app.state.selected_channel, row);
    assert_eq!(app.state.rack.sel, std::collections::BTreeSet::from([row]));
    app.state.session.pending_open = None;
    app.state.set_pattern(2);
    tap(&mut app, &mut c, 2);
    tap(&mut app, &mut c, 2);
    assert_eq!(
        app.state.session.pending_open, None,
        "a pattern clip opens no sampler"
    );
    assert!(
        app.state.shown(Win::PianoRoll) && app.state.pattern() == 1,
        "it opens its pattern in the piano roll"
    );
    let _ = std::fs::remove_file(&wav);
}

/// Deleted instances retain their drawing briefly, then fade away without remaining in the project.
#[test]
fn deleted_clips_fade_away() {
    use crate::playlist as pl;
    use model::{ChannelKind, Clip, ClipSource};
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    b.app.add_clip_channel(ChannelKind::AudioClip);
    b.app.add_clip_channel(ChannelKind::Automation);
    b.app.state.z = vec![Win::Playlist];
    let channel = |b: &ClipBench, kind| {
        b.app
            .state
            .session
            .project
            .channels
            .iter()
            .rfind(|c| c.kind == kind)
            .expect("channel")
            .index
    };
    let sources = [
        ClipSource::Pattern(1),
        ClipSource::Channel(channel(&b, ChannelKind::AudioClip)),
        ClipSource::Channel(channel(&b, ChannelKind::Automation)),
    ];
    for src in sources {
        crate::anim::set_clock(false);
        b.app.invalidate();
        let clip = Clip::new(b.bar, b.bar, 3, src);
        b.g = pl::PGeom::new(&b.app.state, b.app.pl_grid().expect("playlist grid"));
        let r = b.g.clip_draw_rect(&clip).0;
        let (x, y) = (r.cx(), r.cy());
        let (bx, by) = (r.cx(), r.cy());
        b.app.mouse_move(x, y);
        frame(&mut b.app, &mut b.gone, None);
        b.set(vec![clip]);
        b.app.mouse_down_right();
        b.app.mouse_up();
        assert!(
            pl::clips(&b.app.state.session).is_empty(),
            "{src:?} was removed immediately"
        );
        let seen = b.frames("the deletion fade", |b| b.shows(bx, by));
        assert!((18..=20).contains(&seen.len()), "a short fade: {seen:?}");
        assert!(seen[0] > 0 && seen.last() == Some(&0), "{src:?}: {seen:?}");
        assert!(
            seen.windows(2).all(|w| w[1] <= w[0] + 2),
            "{src:?}: {seen:?}"
        );
        b.assert_gone("nothing remains after the fade");
    }
    crate::anim::set_clock(false);
}

/// A deletion dissolve shows at every active animation level (`Subtle`, `Polished`, `Playful`), skipping only `Off`.
#[test]
fn a_deletion_dissolve_shows_at_every_active_animation_level() {
    use crate::anim::{set_level, Level};
    use crate::playlist as pl;
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let clip = b.pattern_clip();
    let r = b.g.clip_draw_rect(&clip).0;
    let (bx, by) = (r.cx(), r.y + 0.5);
    let delete = |b: &mut ClipBench, level: Level, selected: bool| {
        set_level(level);
        b.set(vec![clip]);
        b.app.state.playlist.sel = if selected { vec![0] } else { Vec::new() };
        pl::delete(&mut b.app.state, vec![0]);
        b.app.invalidate();
        b.step("the ripple");
    };
    for level in [Level::Playful, Level::Polished, Level::Subtle] {
        delete(&mut b, level, false);
        assert!(
            b.app.animating() && b.shows(bx, by) > 30,
            "{level:?} ripples"
        );
        let p =
            b.c.pixmap
                .pixel(bx as u32, by as u32)
                .expect("in the canvas");
        assert!(
            p.red() > p.blue() + 50,
            "the deletion outline is red at {level:?}: {p:?}"
        );
        // The ghost body is translucent while the outline expands.
        let interior =
            b.c.pixmap
                .pixel(r.cx() as u32, r.cy() as u32)
                .expect("in the canvas");
        assert!(
            b.shows(r.cx(), r.cy()) > 0,
            "the ghost body is visible at {level:?}"
        );
        assert!(
            interior.red() > interior.blue(),
            "the ghost body is warm at {level:?}: {interior:?}"
        );
    }
    delete(&mut b, Level::Off, false);
    assert!(!b.app.animating(), "Off has no ripple");
    b.assert_gone("the clip just goes");
    set_level(Level::Playful);
    crate::anim::set_clock(false);
}

/// An undo brings the clip back with nothing over it, at once, as in FL (spec: ui/animations.md Â§2.2).
#[test]
fn an_undo_ends_the_ripple() {
    use crate::playlist as pl;
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let clip = b.pattern_clip();
    b.set(vec![clip]);
    let there = b.grid_pixels(&b.c);
    pl::snapshot_as(&mut b.app.state.session, "Arranger delete clip");
    pl::delete(&mut b.app.state, vec![0]);
    b.app.invalidate();
    b.step("the ripple");
    assert!(b.app.animating());
    assert!(crate::history_ui::undo(&mut b.app.state).is_some());
    assert_eq!(pl::clips(&b.app.state.session).len(), 1, "the clip is back");
    b.app.invalidate();
    b.step("the undo");
    assert!(!b.app.animating(), "nothing is rippling over it");
    assert!(
        b.grid_pixels(&b.c) == there,
        "the grid is as it was before the delete"
    );
    crate::anim::set_clock(false);
}

#[test]
fn eraser_sweeps_clips_and_history_cancels_the_fade() {
    use crate::playlist as pl;
    use model::{Clip, ClipSource};
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let clips: Vec<_> = (0..3)
        .map(|n| Clip::new(n * b.bar, b.bar, 3, ClipSource::Pattern(1)))
        .collect();
    b.set(clips.clone());
    let first = b.g.clip_rect(&clips[0]);
    let last = b.g.clip_rect(&clips[2]);
    b.app.state.playlist.tool = pl::PlTool::Delete;
    b.app.mouse_move(first.cx(), first.cy());
    b.app.mouse_down();
    // A single pointer event crosses the middle clip.
    b.app.mouse_move(last.cx(), last.cy());
    b.app.mouse_up();
    assert!(pl::clips(&b.app.state.session).is_empty());
    assert!(
        b.app.state.session.project.pattern(1).is_some(),
        "the source remains in the project"
    );
    assert!(crate::history_ui::undo(&mut b.app.state).is_some());
    assert_eq!(pl::clips(&b.app.state.session), &clips[..]);
    assert!(
        b.app.state.motion.borrow_mut().ripples().is_empty(),
        "undo cancels the fading overlays"
    );
    assert!(crate::history_ui::redo(&mut b.app.state).is_some());
    assert!(pl::clips(&b.app.state.session).is_empty());
    crate::anim::set_clock(false);
}

/// Deleting a track or a time selection's space moves what's around the clips: they just go.
#[test]
fn edits_that_move_the_rest_dont_ripple() {
    use crate::playlist as pl;
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let clip = b.pattern_clip();
    b.set(vec![clip]);
    pl::delete_track(&mut b.app.state, clip.track);
    assert!(pl::clips(&b.app.state.session).is_empty());
    b.app.invalidate();
    b.step("the track's delete");
    assert!(!b.app.animating(), "deleting a track has no ripple");
    b.set(vec![clip]);
    b.app.state.playlist.range = Some((b.bar, 2 * b.bar));
    assert!(pl::delete_space(&mut b.app.state));
    assert!(pl::clips(&b.app.state.session).is_empty());
    b.app.state.playlist.range = None;
    b.app.invalidate();
    b.step("the space's delete");
    assert!(
        !b.app.animating(),
        "deleting a time selection's space has no ripple"
    );
    crate::anim::set_clock(false);
}

/// A ripple shows over the arrangement its clip was in, not over the one shown next.
#[test]
fn a_ripple_stays_on_its_arrangement() {
    use crate::playlist as pl;
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let clip = b.pattern_clip();
    b.set(vec![clip]);
    pl::delete(&mut b.app.state, vec![0]);
    b.app.invalidate();
    b.step("the ripple");
    assert!(b.app.animating());
    pl::run(&mut b.app, pl::Cmd::ArrAdd);
    pl::commit_edit(&mut b.app.state);
    b.app.invalidate();
    b.step("the other arrangement");
    assert!(!b.app.animating(), "nothing ripples on another arrangement");
    crate::anim::set_clock(false);
}

/// A scroll during a ripple or a clip's glide repaints: what they draw is no part of what the frame's pixels can
/// carry along. With neither, pixels move again.
#[test]
fn a_scroll_repaints_under_a_ripple_and_a_glide() {
    use crate::playlist as pl;
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let scrolled = |b: &mut ClipBench, what: &str| {
        let before = b.app.state.playlist_scroll;
        b.app.state.playlist_scroll.0 += 64.0;
        b.app.playlist_scrolled(before);
        crate::anim::advance(16);
        b.app.tick();
        let d = b.app.take_damage();
        frame_damage(&mut b.app, &mut b.c, d);
        let moved = !b.app.take_moved().is_empty();
        frame(&mut b.app, &mut b.whole, None);
        assert_same(&b.c, &b.whole, what);
        moved
    };
    let clip = b.pattern_clip();
    let other = model::Clip {
        position: 3 * b.bar,
        track: 5,
        ..clip
    };
    b.set(vec![clip, other]);
    pl::delete(&mut b.app.state, vec![0]);
    b.app.invalidate();
    b.step("the ripple");
    assert!(
        !scrolled(&mut b, "a scroll during the ripple"),
        "a ripple's pixels aren't moved"
    );
    b.step("the ripple after the scroll");
    while b.app.animating() {
        b.step("the ripple after the scroll");
    }
    assert!(
        scrolled(&mut b, "a scroll after the ripple"),
        "with no ripple they are"
    );
    // The clip left is dragged a bar, and let go.
    b.app.state.playlist_scroll = (0.0, 0.0);
    b.set(vec![other]);
    let r = b.g.clip_rect(&other);
    b.drag_move(r.x + 10.0, r.y + 25.0, false);
    b.app.mouse_move(r.x + 10.0 + b.g.bar_w, r.y + 25.0);
    b.app.mouse_up();
    b.step("the glide");
    assert!(b.app.animating(), "it is on its way");
    assert!(
        !scrolled(&mut b, "a scroll during the glide"),
        "a glide's pixels aren't moved"
    );
    while b.app.animating() {
        b.step("the glide after the scroll");
    }
    crate::anim::set_clock(false);
}

/// A clip the magnet moved is there at once, and drawn on its way there, at every level but Off and with Smoothing
/// above 0 (spec: ui/animations.md Â§4.10; FL's jumps).
#[test]
fn snapped_clips_glide_to_their_place() {
    use crate::anim::{set_level, Level};
    use crate::prefs::{set_slider, SMOOTHING};
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let start = b.pattern_clip();
    let (r0, r1) = (
        b.g.clip_rect(&start),
        b.g.clip_rect(&model::Clip {
            position: 2 * b.bar,
            ..start
        }),
    );
    let y = r0.y + 25.0;
    let run = |b: &mut ClipBench| {
        b.set(vec![start]);
        b.drag_move(r0.x + 10.0, y, false);
        b.app.mouse_move(r0.x + 10.0 + b.g.bar_w, y);
        assert_eq!(
            b.app.state.playlist.move_preview[&0].position,
            2 * b.bar,
            "the preview is there at once"
        );
        let seen = b.frames("the glide", |b| b.left_of(r0.x - 2.0, r1.right(), y));
        b.app.mouse_up();
        seen
    };
    for level in [Level::Playful, Level::Polished, Level::Subtle] {
        set_level(level);
        let seen = run(&mut b);
        assert!(
            seen[0] > r0.x && seen[0] < r1.x,
            "{level:?}: on its way on the first frame: {seen:?}"
        );
        assert!(
            seen.windows(2).all(|w| w[1] >= w[0]),
            "{level:?}: toward its place: {seen:?}"
        );
        assert_eq!(
            *seen.last().unwrap(),
            r1.x,
            "{level:?}: and there: {seen:?}"
        );
        assert!(
            (5..=13).contains(&seen.len()),
            "{level:?}: quickly: {seen:?}"
        );
    }
    set_level(Level::Off);
    assert_eq!(run(&mut b), [r1.x], "at Off it jumps");
    set_level(Level::Playful);
    set_slider(&SMOOTHING, 0);
    assert_eq!(run(&mut b), [r1.x], "at Smoothing 0 it jumps");
    set_slider(&SMOOTHING, 128);
    crate::anim::set_clock(false);
}

/// A clip that jumps further than it is wide passes over what the drag's own damage doesn't cover.
#[test]
fn a_long_snap_paints_the_way() {
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let start = model::Clip::new(0, b.bar / 4, 3, model::ClipSource::Pattern(1));
    let r0 = b.g.clip_rect(&start);
    let y = r0.y + 25.0;
    b.set(vec![start]);
    b.drag_move(r0.x + 2.0, y, false);
    b.app.mouse_move(r0.x + 2.0 + 3.0 * b.g.bar_w, y);
    let to = b.g.clip_rect(&b.app.state.playlist.move_preview[&0]);
    let seen = b.frames("the long glide", |b| b.left_of(r0.x, to.right() + 1.0, y));
    b.app.mouse_up();
    assert!(
        seen[0] > r0.right() && seen[0] < to.x - to.w,
        "the first frame is between the two: {seen:?} of {} to {}",
        r0.x,
        to.x
    );
    crate::anim::set_clock(false);
}

/// With no magnet (Alt) a clip stays with the mouse sideways, with none of the delay a glide would give. A track is
/// always a step, so that still glides.
#[test]
fn a_clip_without_a_magnet_stays_with_the_mouse() {
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let start = b.pattern_clip();
    let r0 = b.g.clip_rect(&start);
    let y = r0.y + 25.0;
    b.set(vec![start]);
    b.drag_move(r0.x + 10.0, y, true);
    b.app.mouse_move(r0.x + 10.0 + 37.0, y);
    let r1 = b.g.clip_rect(&b.app.state.playlist.move_preview[&0]);
    assert!(r1.x > r0.x + 30.0, "it moved: {} to {}", r0.x, r1.x);
    let seen = b.frames("the Alt drag", |b| b.left_of(r0.x - 2.0, r1.right(), y));
    assert_eq!(seen, [r1.x.floor()], "it is under the mouse at once");
    // Two tracks down.
    let down = model::Clip {
        track: 5,
        ..b.app.state.playlist.move_preview[&0]
    };
    let r2 = b.g.clip_rect(&down);
    b.app.mouse_move(r0.x + 10.0 + 37.0, y + (r2.y - r1.y));
    assert_eq!(
        b.app.state.playlist.move_preview[&0].track, 5,
        "the preview moved down"
    );
    let seen = b.frames("the Alt drag down", |b| {
        b.top_of(r1.y - 2.0, r2.bottom(), r1.cx())
    });
    b.app.mouse_up();
    assert!(
        seen[0] > r1.y && seen[0] < r2.y,
        "on its way on the first frame: {seen:?} of {} to {}",
        r1.y,
        r2.y
    );
    assert_eq!(*seen.last().unwrap(), r2.y, "and there: {seen:?}");
    b.app.alt = false;
    crate::anim::set_clock(false);
}

/// In a resize the edge the magnet moved is drawn on its way, and the other stays (spec: ui/animations.md Â§4.10).
#[test]
fn a_resized_clips_edge_glides() {
    use crate::playlist::{self as pl, PlDrag};
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let start = b.pattern_clip();
    let r0 = b.g.clip_rect(&start);
    let y = r0.y + 25.0;
    let w = b.g.bar_w;
    // The right edge a bar out.
    b.set(vec![start]);
    b.app.mouse_move(r0.right(), y);
    b.app.drag = Some(Drag::Pl(PlDrag::ResizeR {
        x0: r0.right(),
        orig: vec![(0, start)],
    }));
    b.app.mouse_move(r0.right() + w, y);
    assert_eq!(
        pl::clips(&b.app.state.session)[0].length,
        2 * b.bar,
        "the clip is that long at once"
    );
    let seen = b.frames("the right edge", |b| {
        (
            b.left_of(r0.x - 2.0, r0.right() + w + 2.0, y),
            b.right_of(r0.x - 2.0, r0.right() + w + 2.0, y),
        )
    });
    b.app.mouse_up();
    assert!(
        seen.iter().all(|e| e.0 == r0.x),
        "the left edge stays: {seen:?}"
    );
    assert!(
        seen[0].1 > r0.right() && seen[0].1 < r0.right() + w,
        "the right edge is on its way: {seen:?}"
    );
    assert_eq!(
        seen.last().unwrap().1,
        r0.right() + w,
        "and there: {seen:?}"
    );
    // The left edge half a bar in.
    b.set(vec![start]);
    b.app.state.playlist.snap = crate::snap::EditorSnap::Grid(crate::playlist::Snap::Beat);
    b.app.mouse_move(r0.x, y);
    b.app.drag = Some(Drag::Pl(PlDrag::ResizeL {
        x0: r0.x,
        orig: vec![(0, start)],
    }));
    b.app.mouse_move(r0.x + w / 2.0, y);
    assert_eq!(
        pl::clips(&b.app.state.session)[0].position,
        b.bar + b.bar / 2,
        "the clip starts there at once"
    );
    let seen = b.frames("the left edge", |b| {
        (
            b.left_of(r0.x - 2.0, r0.right() + 2.0, y),
            b.right_of(r0.x - 2.0, r0.right() + 2.0, y),
        )
    });
    b.app.mouse_up();
    assert!(
        seen.iter().all(|e| e.1 == r0.right()),
        "the right edge stays: {seen:?}"
    );
    assert!(
        seen[0].0 > r0.x && seen[0].0 < r0.x + w / 2.0,
        "the left edge is on its way: {seen:?}"
    );
    assert_eq!(
        seen.last().unwrap().0,
        r0.x + w / 2.0,
        "and there: {seen:?}"
    );
    crate::anim::set_clock(false);
}

/// A clip drawn with its edges elsewhere keeps its content where it is, as a resize does.
#[test]
fn a_clip_drawn_with_other_edges_keeps_its_content() {
    use crate::playlist as pl;
    use model::{Clip, ClipSource};
    let Some(b) = ClipBench::new() else { return };
    let s = &b.app.state;
    let px = |ticks: f32| ticks * b.g.ppt;
    let c = Clip {
        window: Some((192.0, 576.0)),
        ..Clip::new(b.bar, 384, 3, ClipSource::Pattern(1))
    };
    let drawn = pl::with_edges(&s.session, &b.g, &c, px(-96.0), 0.0);
    assert_eq!(
        (drawn.position, drawn.length, drawn.window),
        (b.bar - 96, 480, Some((96.0, 576.0))),
        "the left edge out"
    );
    let drawn = pl::with_edges(&s.session, &b.g, &c, px(96.0), 0.0);
    assert_eq!(
        (drawn.position, drawn.length, drawn.window),
        (b.bar + 96, 288, Some((288.0, 576.0))),
        "the left edge in"
    );
    let drawn = pl::with_edges(&s.session, &b.g, &c, 0.0, px(96.0));
    assert_eq!(
        (drawn.position, drawn.length, drawn.window),
        (b.bar, 480, Some((192.0, 672.0))),
        "the right edge out"
    );
    let drawn = pl::with_edges(&s.session, &b.g, &c, px(-384.0), 0.0);
    assert_eq!(
        (drawn.position, drawn.window.map(|w| w.0)),
        (b.bar - 384, Some(0.0)),
        "no further than the source's start"
    );
}

/// Double-clicking a clip highlights only that specific clip instance (by clip ID, not shared channel/source)
/// with a discreet header/rim highlight that decays smoothly; other instances of the same sample or pattern stay untouched.
#[test]
fn double_clicked_clips_flash_only_clicked_instance() {
    use model::{ChannelKind, Clip, ClipSource};
    let (mut c, mut whole) = (
        Canvas::new(1920, 1080, 1.0).expect("create test canvas"),
        Canvas::new(1920, 1080, 1.0).expect("create test canvas"),
    );
    let (mut app, _, g, bar) = ruler_app(&mut c);
    app.add_clip_channel(ChannelKind::AudioClip);
    let audio_ch = app
        .state
        .session
        .project
        .channels
        .iter()
        .rfind(|c| c.kind == ChannelKind::AudioClip)
        .expect("audio")
        .index;
    {
        let clips = &mut crate::edit::playlist::arr_mut(&mut app.state.session).clips;
        clips.clear();
        clips.push(Clip::new(0, bar, 3, ClipSource::Channel(audio_ch)));
        clips.push(Clip::new(0, bar, 4, ClipSource::Channel(audio_ch)));
        clips.push(Clip::new(0, bar, 5, ClipSource::Pattern(1)));
    }
    frame(&mut app, &mut c, None);
    let header_spot = |track: u16| {
        (
            g.x_of(bar as f32 * 0.5) as u32,
            (g.y_of(track) + 6.0) as u32,
        )
    };
    let body_spot = |track: u16| {
        (
            g.x_of(bar as f32 * 0.5) as u32,
            (g.y_of(track) + 30.0) as u32,
        )
    };
    let (clicked_hdr, clicked_body, twin_hdr, other_hdr) =
        (header_spot(3), body_spot(3), header_spot(4), header_spot(5));
    let lum = |c: &Canvas, (x, y): (u32, u32)| {
        c.pixmap.pixel(x, y).map_or(0, |p| {
            u32::from(p.red()) + u32::from(p.green()) + u32::from(p.blue())
        })
    };
    let (clicked0, body0, twin0, other0) = (
        lum(&c, clicked_hdr),
        lum(&c, clicked_body),
        lum(&c, twin_hdr),
        lum(&c, other_hdr),
    );
    crate::anim::set_clock(true);
    let mut flash = |app: &mut App, c: &mut Canvas| {
        for _ in 0..2 {
            app.mouse_move(g.x_of(10.0) + 10.0, g.y_of(3) + 30.0);
            app.mouse_down();
            app.mouse_up();
        }
        // Keep Playlist in front so its pixels can be inspected directly.
        app.state.z = vec![Win::Playlist];
        frame(app, c, None);
        let mut seen = vec![(
            lum(c, clicked_hdr),
            lum(c, clicked_body),
            lum(c, twin_hdr),
            lum(c, other_hdr),
        )];
        while app.animating() {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(app, c, d);
            frame(app, &mut whole, None);
            assert_same(c, &whole, "a frame of the flash");
            seen.push((
                lum(c, clicked_hdr),
                lum(c, clicked_body),
                lum(c, twin_hdr),
                lum(c, other_hdr),
            ));
            assert!(seen.len() < 80, "it ends");
        }
        seen
    };
    let seen = flash(&mut app, &mut c);
    let hdrs: Vec<u32> = seen.iter().map(|s| s.0).collect();
    assert!(
        (25..=29).contains(&seen.len()),
        "about 420 ms smooth fade: {hdrs:?}"
    );
    let peak = hdrs
        .iter()
        .position(|&v| v == *hdrs.iter().max().unwrap())
        .unwrap();
    let lift = hdrs[peak].saturating_sub(clicked0);
    // The tint blends toward white, so its absolute lift depends on the
    // underlying colour. Allow for frame sampling and 8-bit rounding.
    let contrast_to_white = 3 * 255 - clicked0;
    let min_lift = (contrast_to_white * 18 / 100).max(1);
    let max_lift = contrast_to_white * 25 / 100;
    assert!(
        (min_lift..=max_lift).contains(&lift) && (2..=5).contains(&peak),
        "discreet header highlight: lift={lift} {hdrs:?}"
    );
    assert!(
        hdrs[peak..].windows(2).all(|w| w[1] <= w[0]) && *hdrs.last().unwrap() == clicked0,
        "fades smoothly back to original color: {hdrs:?}"
    );
    assert!(
        seen.iter().all(|s| s.1 == body0),
        "clip body interior is not flooded"
    );
    assert!(
        seen.iter().all(|s| s.2 == twin0),
        "another instance of the same sample stays completely untouched"
    );
    assert!(
        seen.iter().all(|s| s.3 == other0),
        "another source's clip does not flash"
    );
    // At Off it is a still discreet tint on only the clicked clip for the same duration.
    crate::anim::set_level(crate::anim::Level::Off);
    let seen = flash(&mut app, &mut c);
    let hdrs: Vec<u32> = seen.iter().map(|s| s.0).collect();
    assert!(
        (25..=29).contains(&seen.len())
            && (min_lift..=max_lift).contains(&hdrs[0].saturating_sub(clicked0)),
        "{hdrs:?}"
    );
    assert!(
        hdrs[..hdrs.len() - 1].iter().all(|&v| v == hdrs[0]) && *hdrs.last().unwrap() == clicked0,
        "{hdrs:?}"
    );
    assert!(
        seen.iter().all(|s| s.2 == twin0),
        "twin instance stays untouched at Off too"
    );
    crate::anim::set_level(crate::anim::Level::Playful);
    crate::anim::set_clock(false);
}

/// A pattern picked in the pattern selector becomes the playlist's clip source even after a click on a clip made
/// another pattern the source, so a new pattern is what Draw places (issue #94).
#[test]
fn pattern_selector_sets_the_clip_source() {
    use crate::views::menus::{PATTERN_PICK, PROJECT_MENU};
    use model::ClipSource;
    let mut app = App::new(None);
    app.state.playlist.source = Some(ClipSource::Pattern(1));
    app.menu_item(PROJECT_MENU, PATTERN_PICK + 2);
    assert_eq!(app.state.pattern(), 2);
    assert_eq!(crate::playlist::source(&app.state), ClipSource::Pattern(2));
    crate::playlist::place(&mut app.state, 0, 0);
    assert_eq!(
        crate::edit::playlist::clips(&app.state.session)
            .last()
            .map(|c| c.source),
        Some(ClipSource::Pattern(2))
    );
}

/// Double-click on audio clips follows General â–¸ Input â–¸ Manage shortcuts: the row whose modifier is held wins,
/// Show clip properties does nothing yet, and a row set to "(disabled)" never fires (spec: ui/settings-choices.md
/// "Input: Manage shortcuts (2026-10-16)").
#[test]
fn audio_clip_double_click_follows_manage_shortcuts() {
    use crate::shortcuts::{Form, CLIP_CHANNEL, CLIP_PROPERTIES};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, g, _) = ruler_app(&mut c);
    let wav = std::env::temp_dir().join(format!("app-clip-dblclick-sc-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.5; 96000],
    )
    .unwrap();
    crate::playlist::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 1, 0)
        .expect("audio clip added");
    let row = app.state.session.project.channels.len() - 1;
    frame(&mut app, &mut c, None);
    let double = |app: &mut App, c: &mut Canvas, alt: bool| {
        let (x, y) = (g.x_of(10.0) + 10.0, g.y_of(1) + 30.0);
        app.alt = alt;
        for _ in 0..2 {
            app.mouse_move(x, y);
            app.mouse_down();
            app.mouse_up();
            frame(app, c, None);
        }
        app.alt = false;
        app.state.session.pending_open.take()
    };
    // The defaults: Alt is Show clip properties (no window yet), no modifier Show channel settings.
    assert_eq!(
        double(&mut app, &mut c, true),
        None,
        "Show clip properties opens nothing yet"
    );
    assert_eq!(double(&mut app, &mut c, false), Some(row));
    // Show channel settings to Alt (Show clip properties takes "(none)"): only Alt opens the sampler.
    let mut f = Form::applied();
    f.pick(8, 2);
    f.apply();
    assert_eq!(
        (
            crate::prefs::choice(&CLIP_PROPERTIES),
            crate::prefs::choice(&CLIP_CHANNEL)
        ),
        ("(none)", "Alt")
    );
    assert_eq!(double(&mut app, &mut c, false), None);
    assert_eq!(double(&mut app, &mut c, true), Some(row));
    // Show channel settings "(disabled)": no double-click opens it.
    f.pick(8, 0);
    f.apply();
    assert_eq!(
        double(&mut app, &mut c, true),
        None,
        "(disabled) never fires"
    );
    assert_eq!(double(&mut app, &mut c, false), None);
    let _ = std::fs::remove_file(&wav);
}

/// A pattern playing when the ruler is clicked goes on as the song from the clicked position (needs an audio
/// device).
#[test]
#[ignore]
fn ruler_click_takes_a_playing_pattern_to_the_song() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, ruler, g, bar) = ruler_app(&mut c);
    let ch = app.state.session.project.channels[0].index;
    app.state.session.project.project_mut_for_test().patterns = vec![Pattern {
        number: 1,
        notes: vec![Note {
            length: 24,
            key: 60,
            ..Note::step(ch, 0)
        }],
        ..Pattern::default()
    }];
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements = vec![model::Arrangement {
        number: 1,
        clips: vec![model::Clip::new(
            0,
            8 * bar,
            0,
            model::ClipSource::Pattern(1),
        )],
        ..Default::default()
    }];
    app.act(Action::Play);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(app.state.session.transport.playing() && !app.state.session.transport.song());
    ruler_press(
        &mut app,
        &mut c,
        g.x_of(4.0 * bar as f32) + 1.0,
        g.x_of(4.0 * bar as f32) + 1.0,
        ruler.cy(),
        false,
    );
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(
        app.state.song_mode()
            && app.state.session.transport.playing()
            && app.state.session.transport.song(),
        "the song plays"
    );
    let tick = app.state.session.transport.tick();
    assert!(
        tick >= f64::from(4 * bar) && tick < f64::from(5 * bar),
        "from the clicked bar: {tick}"
    );
    app.act(Action::Stop);
}

/// The overview follows a clip dragged above the original range of tracks.
#[test]
fn overview_repaints_when_a_clip_moves_above_its_original_track() {
    let Some(mut b) = ClipBench::new() else {
        return;
    };
    let clip = b.pattern_clip();
    b.set(vec![clip]);
    let from = b.g.clip_rect(&clip);
    let to = b.g.clip_rect(&model::Clip { track: 1, ..clip });
    b.drag_move(from.x + 10.0, from.y + 25.0, true);
    b.app
        .mouse_move(from.x + 10.0, from.y + 25.0 + to.y - from.y);
    assert_eq!(b.app.state.playlist.move_preview[&0].track, 1);
    let damage = b.app.take_damage();
    frame_damage(&mut b.app, &mut b.c, damage);
    frame(&mut b.app, &mut b.whole, None);
    assert_same(&b.c, &b.whole, "the overview follows the preview");
    b.app.mouse_up();
    b.app.alt = false;
    crate::anim::set_clock(false);
}
