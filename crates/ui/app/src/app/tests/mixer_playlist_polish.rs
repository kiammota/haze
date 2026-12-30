// Copyright (C) 2026 Haze contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::keys::{Key, NamedKey};
use crate::knobs::KnobId;

#[test]
fn mixer_readouts_repaint_while_dragging() {
    crate::anim::set_level(crate::anim::Level::Off);
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::Mixer];
    let (mut partial, mut full) = (
        Canvas::new(1600, 900, 1.0).unwrap(),
        Canvas::new(1600, 900, 1.0).unwrap(),
    );
    frame(&mut app, &mut partial, None);

    for action in [Action::Knob(KnobId::MixPan(1)), Action::Fader(1)] {
        let r = hit_rect(&app, &action);
        app.mouse_move(r.cx(), r.cy());
        app.mouse_down();
        let damage = app.take_damage();
        frame_damage(&mut app, &mut partial, damage);
        for dy in [-35.0, -80.0, 25.0, 90.0, 0.0] {
            app.mouse_move(r.cx(), r.cy() + dy);
            let damage = app.take_damage();
            frame_damage(&mut app, &mut partial, damage);
            frame(&mut app, &mut full, None);
            assert_same(&partial, &full, "mixer readout during drag");
        }
        app.mouse_up();
        let damage = app.take_damage();
        frame_damage(&mut app, &mut partial, damage);
    }
    crate::anim::set_level(crate::anim::Level::Playful);
}

#[test]
fn rename_keeps_capture_until_explicit_dismissal() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::Mixer];
    let mut canvas = Canvas::new(1600, 900, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);
    let strip = hit_rect(&app, &Action::Mix(crate::mixer::MHit::Strip(1)));
    app.mouse_move(strip.x + 5.0, strip.y + 5.0);
    app.mouse_down();
    app.mouse_up();
    app.key_on(None, &Key::Named(NamedKey::F2), false, false);
    let edit = app
        .state
        .playlist
        .edit
        .as_ref()
        .expect("F2 opens the name field");
    let original = edit.text.clone();
    let field = edit.field_rect();
    frame(&mut app, &mut canvas, None);
    app.mouse_move(field.cx(), field.cy());
    app.mouse_down();
    app.mouse_up();
    app.mouse_move(5.0, 300.0);
    assert_eq!(app.state.playlist.edit.as_ref().unwrap().text, original);
    app.key_on(None, &Key::Character("x".into()), false, false);
    assert!(app.state.playlist.edit.is_some());
    app.key_on(None, &Key::Named(NamedKey::Escape), false, false);
    assert!(app.state.playlist.edit.is_none());
    assert_ne!(crate::mixer::name(&app.state.session, 1), "x");

    crate::playlist::start_edit(
        &mut app.state,
        crate::playlist::EditTarget::MixerName(1),
        (300.0, 200.0),
    );
    app.state.playlist.edit.as_mut().unwrap().text = "Renamed insert".into();
    app.key_on(None, &Key::Named(NamedKey::Enter), false, false);
    assert_eq!(crate::mixer::name(&app.state.session, 1), "Renamed insert");
    crate::playlist::start_edit(
        &mut app.state,
        crate::playlist::EditTarget::MixerName(1),
        (300.0, 200.0),
    );
    frame(&mut app, &mut canvas, None);
    app.mouse_move(5.0, 300.0);
    app.mouse_down();
    app.mouse_up();
    assert!(
        app.state.playlist.edit.is_none(),
        "an outside press accepts the edit"
    );
}

#[test]
fn sticky_clip_titles_match_full_repaint_in_both_scroll_directions() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let automation = crate::playlist::create_automation(&mut app.state, 0, "Automation", 0.5);
    let clips = &mut crate::playlist::arr_mut(&mut app.state.session).clips;
    *clips = vec![
        model::Clip::new(0, 16 * 384, 0, model::ClipSource::Pattern(1)),
        model::Clip::new(0, 16 * 384, 1, model::ClipSource::Channel(0)),
        model::Clip::new(0, 16 * 384, 2, model::ClipSource::Channel(automation)),
    ];
    app.state.z = vec![Win::Playlist];
    app.state.wins[Win::Playlist.slot().unwrap()].maxed = true;
    let (mut partial, mut full) = (
        Canvas::new(1200, 800, 1.0).unwrap(),
        Canvas::new(1200, 800, 1.0).unwrap(),
    );
    frame(&mut app, &mut partial, None);
    let _ = app.take_damage();
    let grid = app.pl_grid.expect("playlist grid");
    let row_y = crate::playlist::PGeom::new(&app.state, grid).y_of(0) as u32 + 4;
    let mut title_pixels = None;
    for x in [64.0, 128.0, 48.0, 0.0] {
        let before = app.state.playlist_scroll;
        app.state.playlist_scroll.0 = x;
        app.playlist_scrolled(before);
        let damage = app.take_damage();
        frame_damage(&mut app, &mut partial, damage);
        frame(&mut app, &mut full, None);
        assert_same(&partial, &full, "sticky titles after horizontal scroll");
        if x == 64.0 || x == 128.0 {
            let pixels: Vec<_> = (row_y..row_y + 10)
                .flat_map(|y| (grid.x as u32 + 4..grid.x as u32 + 60).map(move |x| (x, y)))
                .map(|(x, y)| partial.pixmap.pixel(x, y).unwrap())
                .collect();
            assert!(
                pixels.windows(2).any(|p| p[0] != p[1]),
                "the title contains an icon or text"
            );
            if let Some(previous) = &title_pixels {
                assert_eq!(&pixels, previous, "the title stays at the viewport edge");
            }
            title_pixels = Some(pixels);
        }
    }
}
