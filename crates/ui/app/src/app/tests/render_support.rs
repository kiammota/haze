// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

fn frame(app: &mut App, c: &mut Canvas, damage: Option<Rect>) {
    app.paint(c, damage);
}

/// Paint what `App::take_damage` returned, as the shell does: each rect, or the whole frame.
fn frame_damage(app: &mut App, c: &mut Canvas, damage: Option<Option<Vec<Rect>>>) {
    match damage {
        Some(Some(rects)) => app.paint_region(c, Some(&rects)),
        Some(None) => app.paint(c, None),
        None => {}
    }
}

fn scroll_repaint_in() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut b = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.project.project_mut_for_test().patterns[0].notes =
        (0..16).step_by(2).map(|k| Note::step(0, k * 24)).collect();
    for (track, tick) in [(0, 0), (1, 384), (2, 768), (0, 1536)] {
        crate::playlist::place(&mut app.state, track, tick);
    }
    for (w, r) in [
        (Win::Playlist, Rect::new(220.0, 90.0, 1000.0, 480.0)),
        (Win::PianoRoll, Rect::new(300.0, 300.0, 900.0, 450.0)),
    ] {
        let ws = &mut app.state.wins[w.slot().unwrap()];
        ws.maxed = false;
        ws.rect = r;
    }
    app.state.z = vec![Win::PianoRoll, Win::Playlist, Win::ChannelRack];
    (app.state.wins[3].rect.x, app.state.wins[3].rect.y) = (1240.0, 100.0);
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    let pl = app.state.win_area(Win::Playlist);
    let check = |app: &mut App, a: &mut Canvas, b: &mut Canvas, what: &str| {
        let d = app.take_damage();
        let Some(Some(rects)) = &d else { panic!("{what}: repaints regions, not the frame") };
        // The hint panel follows the hovered thing and may be repositioned by the toolbar preset.
        let hint = crate::views::band_rect(&app.state, HINT_RECT);
        let inside = rects.iter().filter(|r| r.intersect(&hint) != **r);
        let bound = inside.fold(Rect::default(), |u, r| if u.is_empty() { *r } else { u.union(r) });
        assert!(bound.intersect(&pl) == bound, "{what}: only the playlist is repainted ({bound:?})");
        frame_damage(app, a, d);
        frame(app, b, None);
        assert_same(a, b, what);
    };
    let g = app.pl_grid.unwrap();
    // Hovering an automation clip shows its points: onto it and off it again repaints just that clip.
    let ch = crate::playlist::create_automation(&mut app.state, 0, "Auto", 0.5);
    app.state.playlist.sel.clear();
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    let pg = crate::playlist::PGeom::new(&app.state, g);
    let auto = *crate::edit::playlist::clips(&app.state.session)
        .iter()
        .find(|c| c.source == model::ClipSource::Channel(ch))
        .unwrap();
    let ar = pg.clip_rect(&auto);
    app.mouse_move(ar.x + 20.0, ar.bottom() - 10.0);
    assert!(app.state.playlist.hover_clip.is_some(), "the automation clip is hovered");
    check(&mut app, &mut a, &mut b, "automation clip hovered");
    app.mouse_move(ar.x + 20.0, ar.bottom() + 60.0);
    check(&mut app, &mut a, &mut b, "automation clip left");
    // The tool menu opens from the toolbar; picking a row changes the tool on release.
    let trigger = hit_rect(&app, &Action::PlToolMenu);
    click(&mut app, &mut a, trigger);
    frame(&mut app, &mut b, None);
    assert_same(&a, &b, "tool menu opened");
    let tool = hit_rect(&app, &Action::PlPopup(1));
    app.mouse_move(tool.cx(), tool.cy());
    app.mouse_down();
    assert_eq!(app.state.playlist.tool, crate::playlist::PlTool::Draw, "the press doesn't pick the tool");
    let d = app.take_damage();
    frame_damage(&mut app, &mut a, d);
    app.mouse_up();
    let d = app.take_damage();
    frame_damage(&mut app, &mut a, d);
    frame(&mut app, &mut b, None);
    assert_same(&a, &b, "tool button released");
    assert_eq!(app.state.playlist.tool, crate::playlist::PlTool::Paint);
    app.state.playlist.tool = crate::playlist::PlTool::Draw;
    app.invalidate();
    frame_damage(&mut app, &mut a, Some(None));
    let _ = app.take_damage();
    // Wheel over the grid: scroll down, then right, each easing over 10 ms frames (General â–¸ Display â–¸ Smoothing at
    // its default); Ctrl zooms, easing too (every frame repaints the playlist).
    app.mouse_move(g.x + 300.0, g.y + 100.0);
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    let eases = |app: &mut App, a: &mut Canvas, b: &mut Canvas, what: &str| {
        assert!(app.smooth.running(), "{what}: eases");
        for i in 0..100 {
            app.ease_step(10.0);
            if app.has_damage() {
                check(app, a, b, &format!("{what}, frame {i}"));
            }
            if !app.smooth.running() {
                return;
            }
        }
        panic!("{what}: the ease ends");
    };
    app.wheel(0.0, -2.0, false, false);
    eases(&mut app, &mut a, &mut b, "wheel scroll");
    app.wheel(-3.0, 0.0, false, false);
    eases(&mut app, &mut a, &mut b, "wheel sideways");
    app.wheel(0.0, 1.0, false, true);
    eases(&mut app, &mut a, &mut b, "ctrl+wheel zoom");
    // Drag the horizontal scroll bar.
    let bar = app.bar(Scroll::PlaylistX).unwrap();
    app.mouse_move(bar.track.x + 3.0, bar.track.cy());
    app.mouse_down();
    let _ = app.take_damage();
    frame(&mut app, &mut a, None);
    app.mouse_move(bar.track.x + 60.0, bar.track.cy());
    check(&mut app, &mut a, &mut b, "scroll bar drag");
    app.mouse_up();
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    // Drag the first clip on screen right and down.
    app.state.playlist_scroll = (0.0, 0.0);
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    let pg = crate::playlist::PGeom::new(&app.state, app.pl_grid.unwrap());
    let c0 = pg.clip_rect(&crate::edit::playlist::clips(&app.state.session)[0]);
    app.mouse_move(c0.x + 10.0, c0.y + 25.0);
    app.mouse_down();
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    for (dx, dy) in [(40.0, 0.0), (90.0, 48.0), (150.0, 96.0)] {
        app.mouse_move(c0.x + 10.0 + dx, c0.y + 25.0 + dy);
        if let Damage::Rects(rs) = &app.damage {
            let area: f32 = rs.iter().map(|r| r.w * r.h).sum();
            assert!(area < pl.w * pl.h / 4.0, "a clip drag repaints the clip, not the window ({area})");
        }
        check(&mut app, &mut a, &mut b, "clip drag");
    }
    let preview = app.state.playlist.move_preview[&0];
    assert!(preview.position > 0 && preview.track == 2, "the clip is previewed at its destination");
    app.mouse_up();
    assert_eq!(crate::edit::playlist::clips(&app.state.session)[0], preview, "release commits the preview");
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();

    // An audio clip (spec: ui/playlist.md Â§9a): hovering it shows its handles, a handle under the mouse lights,
    // dragging the fade-in triangle repaints that clip and the hint bar only.
    let wav = std::env::temp_dir().join(format!("os-repaint-clip-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &[0.4; 96000]).unwrap();
    crate::playlist::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 4, 384).expect("audio clip");
    app.state.playlist.sel.clear();
    app.state.playlist_bar_w = 240.0;
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    let pg = crate::playlist::PGeom::new(&app.state, app.pl_grid.unwrap());
    let ci = crate::edit::playlist::clips(&app.state.session).len() - 1;
    let body = pg.body(&crate::edit::playlist::clips(&app.state.session)[ci]);
    app.mouse_move(body.cx() + 30.0, body.cy());
    assert_eq!(app.state.playlist.hover_clip, Some(ci), "the audio clip is hovered");
    check(&mut app, &mut a, &mut b, "audio clip hovered");
    app.mouse_move(body.x + 2.0, body.y + 2.0);
    assert_eq!(app.state.playlist.hover_handle, Some(crate::playlist::Handle::FadeIn));
    check(&mut app, &mut a, &mut b, "fade handle hovered");
    app.mouse_down();
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    for dx in [30.0, 70.0] {
        app.mouse_move(body.x + 2.0 + dx, body.y + 2.0);
        if let Damage::Rects(rs) = &app.damage {
            let area: f32 = rs.iter().map(|r| r.w * r.h).sum();
            assert!(area < pl.w * pl.h / 4.0, "a fade drag repaints the clip, not the window ({area})");
        }
        check(&mut app, &mut a, &mut b, "fade drag");
    }
    assert!(crate::edit::playlist::clips(&app.state.session)[ci].fade_in().is_some(), "the fade was set");
    app.mouse_up();
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    // Stretch mode: resizing the audio clip repaints the playlist (every clip of its channel follows).
    crate::playlist::run(&mut app, crate::playlist::Cmd::StretchMode);
    app.invalidate();
    frame_damage(&mut app, &mut a, Some(None));
    let _ = app.take_damage();
    let r = pg.clip_rect(&crate::edit::playlist::clips(&app.state.session)[ci]);
    app.mouse_move(r.right() - 1.0, r.bottom() - 6.0);
    app.mouse_down();
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    app.mouse_move(r.right() + 60.0, r.bottom() - 6.0);
    check(&mut app, &mut a, &mut b, "stretch resize");
    app.mouse_up();
    let _ = std::fs::remove_file(&wav);
}

fn scroll_moves_at(wav: &std::path::Path, scale: f32) {
    use crate::playlist as pl;
    let (w, h) = ((1920.0 * scale).round() as u32, (1080.0 * scale).round() as u32);
    let mut a = Canvas::new(w, h, scale).expect("create test canvas");
    let mut b = Canvas::new(w, h, scale).unwrap();
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.project.project_mut_for_test().patterns[0].notes =
        (0..32).map(|i| Note { length: 30, key: 60 + (i % 7) as u16, ..Note::step(0, i * 24) }).collect();
    let bar = 4 * u32::from(app.state.session.project.ppq);
    for t in 0..14u16 {
        for k in 0..8u32 {
            if (u32::from(t) + k) % 3 != 0 {
                pl::place(&mut app.state, t, (k * 3 + u32::from(t % 2)) * bar);
            }
        }
    }
    let ci = pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 4, bar / 2).expect("audio clip");
    let ch = pl::create_automation(&mut app.state, 0, "Auto", 0.5);
    pl::add_point(&mut app.state.session, ch, 3.0, 0.9);
    pl::add_point(&mut app.state.session, ch, 7.5, 0.1);
    {
        let arr = pl::arr_mut(&mut app.state.session);
        arr.clips[ci].set_fade_in(Some((300.0, 0.3)));
        arr.clips[ci].set_fade_out(Some((900.0, -0.4)));
        arr.markers.push(model::TimeMarker::new(2 * bar, "Drop"));
        arr.markers.push(model::TimeMarker::new(9 * bar + 7, "Break"));
        arr.tracks[2].color = Some(model::Rgb::new(0x90, 0x58, 0x87));
        arr.tracks[3].grouped = true;
        arr.tracks[4].grouped = true;
    }
    app.state.playlist.sel = vec![3, 7];
    app.state.playlist.range = Some((bar + 5, 5 * bar));
    // A zoom off the drawing grid, a start between device pixels (on the 1/256 px lattice: whole steps from it stay
    // exact in f32; a step that is not exact repaints, see "off-grid step"), a track height as a user leaves them.
    app.state.playlist_bar_w = 37.37;
    app.state.playlist_scroll = (123.457_03, 0.0);
    app.state.playlist.row_h = 46.0;
    let ws = &mut app.state.wins[Win::Playlist.slot().unwrap()];
    ws.maxed = false;
    ws.rect = Rect::new(150.3, 90.0, 1600.0, 900.0);
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut a, None);
    // Exercise the scroll blit on a device-aligned row origin. Fractional
    // origins are covered by the full-paint comparison and must repaint.
    let grid_y = app.pl_grid.unwrap().y;
    let aligned_y = (grid_y * scale).round() / scale;
    app.state.wins[Win::Playlist.slot().unwrap()].rect.y += aligned_y - grid_y;
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    let pl = app.state.win_area(Win::Playlist);
    let g = app.pl_grid.unwrap();
    let what_at = |what: &str| format!("{what} at {scale}");
    // Paint what is pending; `moves`: pixels were moved (else the window repainted); `small`: under a quarter of the
    // playlist painted. Then the result must equal a full repaint.
    let check =
        |app: &mut App, a: &mut Canvas, b: &mut Canvas, what: &str, moves: Option<bool>, small: bool| -> Vec<Rect> {
            let what = what_at(what);
            let d = app.take_damage();
            let Some(Some(_)) = &d else { panic!("{what}: repaints regions, not the frame") };
            frame_damage(app, a, d);
            let region = a.region();
            let area: f32 = region.iter().map(|r| r.w * r.h).sum();
            let moved = app.take_moved();
            if let Some(m) = moves {
                assert_eq!(!moved.is_empty(), m, "{what}: the drawn pixels moved");
            }
            if small {
                assert!(area < pl.w * pl.h / 4.0, "{what}: painted {area} of {} pxÂ²: {region:?}", pl.w * pl.h);
            }
            frame(app, b, None);
            assert_same(a, b, &what);
            region
        };
    let full = |app: &mut App, a: &mut Canvas| {
        app.invalidate();
        let d = app.take_damage();
        frame_damage(app, a, d);
    };
    let over_grid = (g.x + 300.0, g.y + 200.0);
    app.mouse_move(over_grid.0, over_grid.1);
    full(&mut app, &mut a);
    // Wheel steps at once (General â–¸ Display â–¸ Smoothing 0; eased steps below): down, up, right, left, Shift =
    // sideways, several before one paint.
    crate::prefs::set_slider(&crate::prefs::SMOOTHING, 0);
    app.wheel(0.0, -1.0, false, false);
    check(&mut app, &mut a, &mut b, "wheel down", Some(true), true);
    app.wheel(0.0, -2.0, false, false);
    check(&mut app, &mut a, &mut b, "wheel down two", Some(true), true);
    app.wheel(0.0, 1.0, false, false);
    check(&mut app, &mut a, &mut b, "wheel up", Some(true), true);
    app.wheel(-1.0, 0.0, false, false);
    check(&mut app, &mut a, &mut b, "wheel right", Some(true), true);
    app.wheel(1.0, 0.0, false, false);
    check(&mut app, &mut a, &mut b, "wheel left", Some(true), true);
    app.wheel(0.0, -1.0, true, false);
    check(&mut app, &mut a, &mut b, "shift+wheel", Some(true), true);
    app.wheel(-1.0, 0.0, false, false);
    app.wheel(0.0, -1.0, false, false);
    app.wheel(-1.0, 0.0, false, false);
    check(&mut app, &mut a, &mut b, "three steps", Some(true), true);
    // Eased steps (Smoothing 128, 10 ms frames): every frame of the ease moves the drawn pixels, in whole steps of
    // the drawing grid at 150 %; a notch sideways during the ease too.
    crate::prefs::set_slider(&crate::prefs::SMOOTHING, 128);
    app.wheel(0.0, -2.0, false, false);
    let mut frames = 0;
    while app.smooth.running() {
        if frames == 6 {
            app.wheel(-1.0, 0.0, false, false);
        }
        app.ease_step(10.0);
        frames += 1;
        if app.has_damage() {
            check(&mut app, &mut a, &mut b, &format!("eased frame {frames}"), Some(true), true);
        }
        assert!(frames < 100, "{}: the ease ends", what_at("eased"));
    }
    assert!(frames > 10, "{}: the steps eased over {frames} frames", what_at("eased"));
    crate::prefs::set_slider(&crate::prefs::SMOOTHING, 0);
    // Over the track headers: rows move, the time line stays; the hovered group arrow (lit) moves off the mouse.
    app.state.playlist_scroll.1 = 0.0;
    full(&mut app, &mut a);
    let arrow = hit_rect(&app, &Action::PlGroupArrow(2));
    app.mouse_move(arrow.cx(), arrow.cy());
    full(&mut app, &mut a);
    app.wheel(0.0, -1.0, false, false);
    check(&mut app, &mut a, &mut b, "wheel over the headers", Some(true), true);
    app.mouse_move(over_grid.0, over_grid.1);
    // At the start: a part of a step moves; a step off the drawing grid repaints the window.
    app.state.playlist_scroll.0 = 30.0;
    full(&mut app, &mut a);
    app.wheel(1.0, 0.0, false, false);
    assert_eq!(app.state.playlist_scroll.0, 0.0);
    check(&mut app, &mut a, &mut b, "wheel to the start", Some(true), true);
    app.state.playlist_scroll.0 = 25.3;
    full(&mut app, &mut a);
    app.wheel(1.0, 0.0, false, false);
    check(&mut app, &mut a, &mut b, "off-grid step", Some(false), false);
    app.state.playlist_scroll.0 = 123.457_03;
    full(&mut app, &mut a);
    // Song playback: the playhead moves between steps.
    let pg = pl::PGeom::new(&app.state, g);
    let tick = f64::from(pg.tick_at(g.x + 400.0));
    let shown = |tick: f64| Shown { playing: true, paused: false, tick, song: true, sounding: Vec::new(), tempo: None };
    app.show_playback(shown(tick));
    full(&mut app, &mut a);
    // The playhead's damage before a step was taken where it was drawn; its pixels move with the step.
    app.show_playback(shown(tick + 400.0));
    app.wheel(-1.0, 0.0, false, false);
    app.show_playback(shown(tick + 900.0));
    check(&mut app, &mut a, &mut b, "scroll while playing", Some(true), true);
    app.show_playback(shown(tick + 1300.0));
    app.wheel(0.0, -1.0, false, false);
    app.show_playback(shown(tick + 1700.0));
    check(&mut app, &mut a, &mut b, "scroll down while playing", Some(true), true);
    app.show_playback(Shown::default());
    full(&mut app, &mut a);
    // Dragging the overview's thumb, then grabbing the grid with the middle button.
    let bar_x = app.bar(Scroll::PlaylistX).unwrap();
    let pos = app.scroll_get(Scroll::PlaylistX);
    let thumb_x = bar_x.track.x + pos / bar_x.max * (bar_x.track.w - bar_x.thumb) + bar_x.thumb / 2.0;
    app.mouse_move(thumb_x, bar_x.track.cy());
    app.mouse_down();
    full(&mut app, &mut a);
    // The shell paints only when `has_damage` says so: every move of these drags must ask for a frame.
    for dx in [37.0, 81.0, 60.0] {
        app.mouse_move(thumb_x + dx, bar_x.track.cy());
        assert!(app.has_damage(), "scroll bar drag at {scale}: the move asks for a frame");
        check(&mut app, &mut a, &mut b, "scroll bar drag", Some(true), true);
    }
    app.mouse_up();
    full(&mut app, &mut a);
    app.mouse_move(over_grid.0, over_grid.1);
    app.mouse_down_middle();
    full(&mut app, &mut a);
    for (dx, dy) in [(23.0, 31.0), (-50.0, 7.0), (-90.0, -60.0)] {
        app.mouse_move(over_grid.0 + dx, over_grid.1 + dy);
        assert!(app.has_damage(), "middle-drag grab at {scale}: the move asks for a frame");
        check(&mut app, &mut a, &mut b, "middle-drag grab", Some(true), true);
    }
    app.mouse_up();
    full(&mut app, &mut a);
    // An open popup takes the wheel (spec: ui/menus.md "The wheel in menus"): the playlist stays put.
    app.mouse_move(over_grid.0, over_grid.1);
    app.state.playlist.popup = Some(pl::options_menu(&app.state, g.x + 900.0, g.y + 100.0));
    full(&mut app, &mut a);
    let view = app.state.playlist_scroll;
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(app.state.playlist_scroll, view, "popup open at {scale}: the playlist did not scroll");
    assert!(app.warp.take().is_some());
    check(&mut app, &mut a, &mut b, "popup open", Some(false), false);
    app.state.playlist.popup = None;
    // Menu navigation moves the pointer to a row. Return it to the grid before scrolling.
    app.mouse_move(over_grid.0, over_grid.1);
    full(&mut app, &mut a);

    // Windows over the playlist: a piano roll and the channel rack.
    let ws = &mut app.state.wins[Win::PianoRoll.slot().unwrap()];
    ws.maxed = false;
    ws.rect = Rect::new(g.x - 60.0, g.bottom() - 220.0, 700.0, 400.0);
    app.state.z = vec![Win::Playlist, Win::PianoRoll, Win::ChannelRack];
    (app.state.wins[3].rect.x, app.state.wins[3].rect.y) = (g.right() - 380.0, g.y + 120.0);
    full(&mut app, &mut a);
    assert_eq!(
        app.top_hit(over_grid.0, over_grid.1).map(|h| h.action.clone()),
        Some(Action::PlaylistArea),
        "the mouse is over the grid"
    );
    // They did not change: the insides of their frames keep their pixels (their edges and what they uncover paint).
    let insides = [views::rack::rect(&app.state).inset(3.0), app.state.win_rect(Win::PianoRoll).inset(3.0)];
    for (what, dx, dy) in [
        ("covered: down", 0.0, -1.0),
        ("covered: right", -2.0, 0.0),
        ("covered: up", 0.0, 2.0),
        ("covered: left", 1.0, 0.0),
    ] {
        app.wheel(dx, dy, false, false);
        let region = check(&mut app, &mut a, &mut b, what, Some(true), false);
        for inside in insides {
            let painted: f32 = region.iter().map(|r| r.intersect(&inside)).map(|r| r.w * r.h).sum();
            assert!(
                painted < inside.w * inside.h / 10.0,
                "{what} at {scale}: painted {painted} pxÂ² inside {inside:?}: {region:?}"
            );
        }
    }
    // (The press raises the playlist; put the windows back over it.)
    let covered = vec![Win::Playlist, Win::PianoRoll, Win::ChannelRack];
    app.mouse_down_middle();
    app.state.z = covered.clone();
    full(&mut app, &mut a);
    app.mouse_move(over_grid.0 + 41.0, over_grid.1 - 17.0);
    check(&mut app, &mut a, &mut b, "covered: grab", Some(true), false);
    app.mouse_up();
    app.state.z = covered.clone();
    full(&mut app, &mut a);
    // A window over the playlist moving after a step, before the paint: its old pixels moved with the step.
    assert!(app.playlist_covers().len() > 1, "windows over the playlist");
    app.wheel(0.0, -1.0, false, false);
    let old = app.win_bounds(Win::ChannelRack);
    app.state.wins[3].rect.y += 90.0;
    app.damage_rect(old);
    app.damage_rect(app.win_bounds(Win::ChannelRack));
    check(&mut app, &mut a, &mut b, "covered: a window moved after a step", Some(true), false);

    // Random steps: one to three wheel steps a frame, the mouse wandering over the grid (hover changes), playback.
    let mut seed = 0x2545_f491_u32;
    let mut rnd = |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    for i in 0..40 {
        if rnd(4) == 0 {
            let (x, y) = (g.x + 20.0 + rnd(700) as f32 * 0.75, g.y + 10.0 + rnd(500) as f32 * 0.5);
            if app.top_hit(x, y).is_some_and(|h| h.action == Action::PlaylistArea) {
                app.mouse_move(x, y);
            }
        }
        if rnd(5) == 0 {
            app.show_playback(shown(tick + f64::from(i) * 13.0));
            if rnd(2) == 0 {
                full(&mut app, &mut a);
            }
        }
        for _ in 0..=rnd(3) {
            let step = [-2.0, -1.0, 1.0, 2.0][rnd(4) as usize];
            if rnd(2) == 0 {
                app.wheel(step, 0.0, false, false);
            } else {
                app.wheel(0.0, step, false, false);
            }
        }
        if app.has_damage() {
            check(&mut app, &mut a, &mut b, &format!("random step {i}"), None, false);
        }
    }
}

/// Saves a failed comparison's two frames in the temp folder, named after the process: suites running side by side
/// would otherwise overwrite each other's.
fn dump(a: &Canvas, b: &Canvas) {
    let id = std::process::id();
    let _ = a.pixmap.save_png(std::env::temp_dir().join(format!("os_partial_{id}.png")));
    let _ = b.pixmap.save_png(std::env::temp_dir().join(format!("os_full_{id}.png")));
}

fn assert_same(a: &Canvas, b: &Canvas, what: &str) {
    let width = a.pixmap.width() as usize;
    let clear = a.pixmap.data().as_chunks::<4>().0.iter().filter(|p| p[3] != 255).count();
    assert_eq!(clear, 0, "{what}: pixels that aren't opaque");
    let diffs = a
        .pixmap
        .data()
        .iter()
        .zip(b.pixmap.data())
        .enumerate()
        .filter(|(_, (x, y))| x.abs_diff(**y) > 3)
        .map(|(i, _)| i / 4);
    let (n, bbox) = diffs.fold((0, (usize::MAX, usize::MAX, 0, 0)), |(n, m), i| {
        (n + 1, (m.0.min(i % width), m.1.min(i / width), m.2.max(i % width), m.3.max(i / width)))
    });
    if n > 0 {
        dump(a, b);
    }
    assert_eq!(n, 0, "{what}: differing pixels in x {}..{} y {}..{}", bbox.0, bbox.2, bbox.1, bbox.3);
}

/// Follows a playlist render (Consolidate, Export all playlist tracks) as the app's tick does, until it is done.
fn finish_playlist_render(app: &mut App) -> String {
    let t0 = std::time::Instant::now();
    while app.state.session.export.is_some() || app.playlist_render.is_some() {
        assert!(t0.elapsed().as_secs() < 120, "the render did not finish");
        app.export_tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.state.message.clone().unwrap_or_default()
}
