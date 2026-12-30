// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Browser-to-Playlist placement, history and project persistence.

use super::*;
use crate::views::browser::{self, Item};
use model::{ChannelKind, ClipSource};

fn open_browser_section(app: &mut App, canvas: &mut Canvas, name: &str) {
    let rows = browser::rows(&app.state);
    let row = rows
        .iter()
        .position(|r| r.label == name && r.open.is_some())
        .expect(name);
    if rows[row].open == Some(false) {
        let rect = hit_rect(app, &Action::BrowserRow(row));
        click(app, canvas, rect);
    }
}

#[test]
fn browser_playlist_drops_match_preview_history_and_reopen() {
    let root =
        std::env::temp_dir().join(format!("haze-playlist-drop-audit-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let wave = root.join("Audio.wav");
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wave).unwrap(),
        48_000,
        &[0.25; 19_200],
    )
    .unwrap();

    for case in 0..3 {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(test_project());
        let audio = crate::playlist::add_clip_channel(&mut app.state, ChannelKind::AudioClip);
        app.state.session.project.project_mut_for_test().channels[audio].sample_path =
            Some(wave.to_string_lossy().into_owned());
        let automation = crate::playlist::create_automation(
            &mut app.state,
            model::target::TEMPO,
            "Tempo curve",
            0.5,
        );
        let auto_row = app
            .state
            .session
            .project
            .channels
            .iter()
            .position(|c| c.index == automation)
            .unwrap();
        let (item, source) = match case {
            0 => (Item::Pattern(1), ClipSource::Pattern(1)),
            1 => (
                Item::Channel(audio),
                ClipSource::Channel(app.state.session.project.channels[audio].index),
            ),
            _ => (Item::Channel(auto_row), ClipSource::Channel(automation)),
        };
        app.state.playlist.brush = None;
        // A stale source must never determine what the Browser places.
        app.state.playlist.source = Some(if case == 0 {
            ClipSource::Channel(automation)
        } else {
            ClipSource::Pattern(1)
        });
        app.state.z = vec![Win::Playlist];
        let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
        frame(&mut app, &mut canvas, None);
        let tab = hit_rect(&app, &Action::BrowserTab(1));
        click(&mut app, &mut canvas, tab);
        open_browser_section(
            &mut app,
            &mut canvas,
            if case == 0 { "Patterns" } else { "Generators" },
        );
        let index = browser::rows(&app.state)
            .iter()
            .position(|r| r.item == item)
            .expect("source row");
        let from = hit_rect(&app, &Action::BrowserRow(index));
        let grid = app.pl_grid().expect("Playlist grid");
        let (x, y) = (grid.x + 123.0, grid.y + app.state.playlist.row_h * 3.5);
        app.mouse_move(from.cx(), from.cy());
        app.mouse_down();
        app.mouse_move(from.cx() + 30.0, from.cy());
        app.mouse_move(x, y);

        let plan = app
            .playlist_transfer_target(&item)
            .expect("a Playlist destination");
        let geom = crate::playlist::PGeom::new(&app.state, grid);
        assert_eq!(plan.source, source);
        assert_eq!(plan.track, geom.track_at(y));
        assert_eq!(
            plan.tick,
            crate::playlist::snap_place(&app.state, &geom, geom.tick_at(x), app.alt)
        );
        let (win, ghost) = app.state.drop_on.expect("visible placement preview");
        assert_eq!(win, Win::Playlist);
        assert_eq!(
            ghost,
            crate::browser::playlist_drop_rect_geom(
                &geom,
                grid,
                plan.track,
                plan.tick,
                Some(plan.len_ticks)
            )
            .unwrap()
        );
        let count = crate::playlist::clips(&app.state.session).len();
        let channels = app.state.session.project.channels.len();
        app.mouse_up();
        assert!(app.state.drop_on.is_none());
        let clips = crate::playlist::clips(&app.state.session);
        assert_eq!(clips.len(), count + 1, "{item:?}");
        let placed = *clips.last().unwrap();
        assert_eq!((placed.source, placed.track), (source, plan.track));
        if case == 1 {
            let (start, end) = placed.precise_range();
            assert!((start - plan.precise_tick).abs() <= 1.0 / 65536.0);
            assert!((end - start - f64::from(plan.len_ticks)).abs() <= 1.0 / 65536.0);
        } else {
            assert_eq!(
                (placed.position, placed.length),
                (plan.tick, plan.len_ticks)
            );
        }
        assert_eq!(
            app.state.session.project.channels.len(),
            channels,
            "existing sources are reused"
        );
        assert!(crate::history_ui::undo(&mut app.state).is_some());
        assert_eq!(crate::playlist::clips(&app.state.session).len(), count);
        assert!(crate::history_ui::redo(&mut app.state).is_some());
        assert_eq!(
            *crate::playlist::clips(&app.state.session).last().unwrap(),
            placed
        );

        let project = root.join(format!("case-{case}.hz"));
        app.save_to_for_test(project.clone());
        let mut reopened = App::new(None);
        reopened.open_for_test(project);
        let clips = crate::playlist::clips(&reopened.state.session);
        assert!(
            clips
                .iter()
                .any(|c| (c.source, c.track, c.position, c.length, c.subticks)
                    == (
                        placed.source,
                        placed.track,
                        placed.position,
                        placed.length,
                        placed.subticks
                    )),
            "{item:?} survives reopening"
        );
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn picker_drag_previews_cancels_and_places_each_clip_kind() {
    use crate::playlist::PickKind;

    for kind in [PickKind::Pattern, PickKind::Audio, PickKind::Automation] {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(test_project());
        let audio = crate::playlist::add_clip_channel(&mut app.state, ChannelKind::AudioClip);
        let automation = crate::playlist::create_automation(
            &mut app.state,
            model::target::TEMPO,
            "Tempo curve",
            0.5,
        );
        let source = match kind {
            PickKind::Pattern => ClipSource::Pattern(1),
            PickKind::Audio => ClipSource::Channel(app.state.session.project.channels[audio].index),
            PickKind::Automation => ClipSource::Channel(automation),
        };
        app.state.playlist.brush = None;
        app.state.z = vec![Win::Playlist];
        let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
        frame(&mut app, &mut canvas, None);
        let tab = hit_rect(&app, &Action::PlPickTab(kind));
        click(&mut app, &mut canvas, tab);
        let from = hit_rect(&app, &Action::PlPick(source));
        let grid = app.pl_grid().expect("Playlist grid");
        let geom = crate::playlist::PGeom::new(&app.state, grid);
        let (x, y) = (grid.x + 123.0, grid.y + app.state.playlist.row_h * 3.5);
        let track = geom.track_at(y);
        let tick = crate::playlist::snap_place(&app.state, &geom, geom.tick_at(x), false);
        let precise_tick =
            crate::playlist::snap_place_precise(&app.state, &geom, geom.tick_at64(x), false);
        let before = crate::playlist::clips(&app.state.session).len();

        let start = |app: &mut App| {
            app.mouse_move(from.cx(), from.cy());
            app.mouse_down();
            app.mouse_move(from.cx() + 30.0, from.cy());
            app.mouse_move(x, y);
        };
        start(&mut app);
        let len = crate::playlist::source_len(&app.state.session, source).max(1);
        assert_eq!(
            app.state.drop_on,
            crate::browser::playlist_drop_rect_geom(&geom, grid, track, tick, Some(len))
                .map(|r| (Win::Playlist, r)),
            "{kind:?} preview"
        );
        named(&mut app, crate::keys::NamedKey::Escape);
        app.mouse_up();
        assert!(app.state.drop_on.is_none());
        assert_eq!(
            crate::playlist::clips(&app.state.session).len(),
            before,
            "Escape cancels {kind:?}"
        );

        start(&mut app);
        app.mouse_up();
        let clips = crate::playlist::clips(&app.state.session);
        assert_eq!(clips.len(), before + 1, "{kind:?}");
        let placed = *clips.last().unwrap();
        assert_eq!((placed.source, placed.track), (source, track));
        if kind == PickKind::Audio {
            assert!((placed.precise_range().0 - precise_tick).abs() <= 1.0 / 65536.0);
        } else {
            assert_eq!(placed.position, tick);
        }
        assert!(crate::history_ui::undo(&mut app.state).is_some());
        assert_eq!(crate::playlist::clips(&app.state.session).len(), before);
        assert!(crate::history_ui::redo(&mut app.state).is_some());
        assert_eq!(
            *crate::playlist::clips(&app.state.session).last().unwrap(),
            placed
        );
    }
}

#[test]
fn professional_sample_drag_shows_waveform_snaps_to_real_duration_and_reports_target_states() {
    use crate::views::drag_preview::{DragKind, DropStatus};

    let root = std::env::temp_dir().join(format!("haze-pro-dnd-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    // 8.0 second stereo sine @ 48 kHz -> ~4.3 bars at 130 BPM (> 260 px at default zoom, exceeding old 160 px cap).
    let wav_path = root.join("Bass Loop 04.wav");
    let mut pcm = Vec::with_capacity(384_000 * 2);
    for i in 0..384_000 {
        let s = (i as f32 * 110.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.65;
        pcm.push(s);
        pcm.push(s * 0.8);
    }
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav_path).unwrap(), 48_000, &pcm)
        .unwrap();

    let mut app = App::new(None);
    app.state.z = vec![Win::Mixer, Win::ChannelRack, Win::Playlist];
    app.state.show_browser = true;
    let (mut canvas, mut whole) = (
        Canvas::new(1920, 1080, 1.0).unwrap(),
        Canvas::new(1920, 1080, 1.0).unwrap(),
    );
    frame(&mut app, &mut canvas, None);

    // Pre-cache waveform (as clicking/previewing in Browser does) -> drag card gets waveform without waiting/rebuilding.
    let path_str = wav_path.to_string_lossy().into_owned();
    let cached = app
        .state
        .session
        .samples
        .wave(&app.state.session.settings, &path_str);
    assert!(cached.is_some(), "sample wave cached");
    let _ = app.state.session.samples.take_display_updates();

    let grid = app.pl_grid().expect("Playlist grid");
    let geom = crate::playlist::PGeom::new(&app.state, grid);

    // Place an existing audio clip on track 0 so we can test Replace mode too.
    let existing =
        crate::playlist::add_audio_clip(&mut app.state, &path_str, 0, 96).expect("seed audio clip");
    let existing_rect = geom.clip_rect(&crate::playlist::clips(&app.state.session)[existing]);
    // Lock track 2 to a Pattern so dragging a Sample onto track 2 reports Invalid.
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangement_mut()
        .unwrap()
        .tracks[2]
        .clip_lock = Some(ClipSource::Pattern(1));

    frame(&mut app, &mut canvas, None);

    let item = Item::Sample(path_str.clone());
    let start_pos = (120.0, 220.0);
    app.drag = Some(Drag::Transfer {
        item: item.clone(),
        label: "Bass Loop 04".into(),
        m0: start_pos,
        started: true,
    });

    // 1. Move rapidly inside Browser (Neutral state), verifying 1:1 cursor tracking & cached DragWave reuse.
    app.mouse_move(140.0, 260.0);
    let first_wave = {
        let g = app.state.browser_drag.as_ref().expect("drag card active");
        assert_eq!(g.kind, DragKind::Sample);
        assert_eq!(g.status, DropStatus::Neutral);
        assert_eq!((g.x, g.y), (140.0, 260.0));
        g.wave
            .clone()
            .expect("cached waveform attached immediately")
    };
    app.mouse_move(175.0, 310.0);
    assert_eq!(
        app.state
            .browser_drag
            .as_ref()
            .and_then(|g| g.wave.as_ref()),
        Some(&first_wave),
        "waveform is retained across moves without reconstruction"
    );

    // 2. Move over open Playlist track 1 (Valid state): preview must snap & span real duration (> 160 px).
    let (vx, vy) = (
        grid.x + 115.0,
        geom.y_of(1) + app.state.playlist.row_h * 0.5,
    );
    app.mouse_move(vx, vy);
    assert_eq!(app.state.drop_status, DropStatus::Valid);
    assert_eq!(app.state.drop_track, Some(1));
    let preview = app
        .external_drop_preview
        .as_ref()
        .expect("playlist sample preview");
    let len_ticks = preview
        .len_ticks
        .expect("real duration resolved from cached wave");
    let preview_rect = crate::browser::playlist_drop_rect_precise(
        &geom,
        grid,
        preview.track,
        preview.precise_tick,
        Some(len_ticks),
    )
    .expect("preview rect");
    let expected_w = (geom.x64(preview.precise_tick + f64::from(len_ticks))
        - geom.x64(preview.precise_tick)) as f32;
    assert!(
        (preview_rect.w - expected_w).abs() < 0.01,
        "expected {expected_w}, got {}",
        preview_rect.w
    );
    assert!(
        preview_rect.w > crate::browser::DROP_PREVIEW_MAX_W,
        "uses true sample duration ({})",
        preview_rect.w
    );
    assert_eq!(
        preview.tick,
        crate::playlist::snap_place(&app.state, &geom, geom.tick_at(vx), false)
    );

    let d = app.take_damage();
    frame_damage(&mut app, &mut canvas, d);
    frame(&mut app, &mut whole, None);
    assert_same(
        &canvas,
        &whole,
        "playlist valid sample drag matches full frame",
    );
    if let Some(dir) = std::env::var_os("HAZE_DRAG_SHOT_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        canvas
            .pixmap
            .save_png(dir.join("drag_playlist_valid.png"))
            .unwrap();
    }

    // 3. Move over existing audio clip on track 0 (Replace state).
    let (rx, ry) = (
        existing_rect.cx().clamp(grid.x + 2.0, grid.right() - 2.0),
        existing_rect.cy(),
    );
    app.mouse_move(rx, ry);
    assert_eq!(app.state.drop_status, DropStatus::Replace);
    assert_eq!(app.state.drop_track, Some(0));
    assert_eq!(
        app.external_drop_preview
            .as_ref()
            .and_then(|p| p.replace_clip),
        Some(existing)
    );
    let d = app.take_damage();
    frame_damage(&mut app, &mut canvas, d);
    frame(&mut app, &mut whole, None);
    assert_same(&canvas, &whole, "playlist replace clip matches full frame");
    if let Some(dir) = std::env::var_os("HAZE_DRAG_SHOT_DIR") {
        canvas
            .pixmap
            .save_png(std::path::PathBuf::from(dir).join("drag_playlist_replace.png"))
            .unwrap();
    }

    // 4. Move over locked track 2 (Invalid state).
    let (ix, iy) = (
        grid.x + 140.0,
        geom.y_of(2) + app.state.playlist.row_h * 0.5,
    );
    app.mouse_move(ix, iy);
    assert_eq!(app.state.drop_status, DropStatus::Invalid);
    assert_eq!(app.state.drop_track, Some(2));
    assert!(app.external_drop_preview.is_none());
    let d = app.take_damage();
    frame_damage(&mut app, &mut canvas, d);
    frame(&mut app, &mut whole, None);
    assert_same(&canvas, &whole, "playlist invalid track matches full frame");
    if let Some(dir) = std::env::var_os("HAZE_DRAG_SHOT_DIR") {
        canvas
            .pixmap
            .save_png(std::path::PathBuf::from(dir).join("drag_playlist_invalid.png"))
            .unwrap();
    }

    // 5. Move over Channel Rack sampler name (Replace) and Mixer strip (Valid sample route).
    app.state.z = vec![Win::Playlist, Win::ChannelRack];
    frame(&mut app, &mut canvas, None);
    let rack_sampler = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.kind.is_sampler())
        .unwrap();
    let rack_name = crate::views::rack::name_rect(&app.state, rack_sampler).unwrap();
    app.mouse_move(rack_name.cx(), rack_name.cy());
    assert_eq!(app.state.drop_status, DropStatus::Replace);
    assert_eq!(app.state.drop_on.map(|(w, _)| w), Some(Win::ChannelRack));
    if let Some(dir) = std::env::var_os("HAZE_DRAG_SHOT_DIR") {
        frame(&mut app, &mut canvas, None);
        canvas
            .pixmap
            .save_png(std::path::PathBuf::from(dir).join("drag_rack_replace.png"))
            .unwrap();
    }

    app.state.z = vec![Win::Playlist, Win::Mixer];
    frame(&mut app, &mut canvas, None);
    let strip_rect = hit_rect(&app, &Action::Mix(crate::mixer::MHit::Strip(1)));
    app.mouse_move(strip_rect.cx(), strip_rect.cy());
    assert_eq!(app.state.drop_status, DropStatus::Valid);
    assert_eq!(app.state.drop_on, Some((Win::Mixer, strip_rect)));

    assert!(app.browser_cancel());
    let _ = std::fs::remove_dir_all(root);
}
