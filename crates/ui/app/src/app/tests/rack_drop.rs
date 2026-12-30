// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::views::rack::insertion::{self, Drop};

fn rack_app() -> (App, Canvas) {
    let mut app = App::new(None);
    app.state.z = vec![Win::ChannelRack];
    (app.state.wins[3].rect.x, app.state.wins[3].rect.y) = (250.0, 90.0);
    (app.state.wins[3].rect.w, app.state.wins[3].rect.h) = (800.0, 320.0);
    crate::control_ui::settle_ids(&mut app.state);
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);
    (app, canvas)
}

fn capture(canvas: &Canvas, name: &str) {
    if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        canvas.pixmap.save_png(dir.join(name)).unwrap();
    }
}

#[test]
fn rack_drop_indicators_select_boundaries_and_replacement() {
    let (mut app, mut canvas) = rack_app();
    let panel = views::rack::panel(views::rack::rect(&app.state));
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.kind.is_sampler())
        .unwrap();
    let name = views::rack::name_rect(&app.state, row).unwrap();
    let x = panel.x + 3.0;
    assert_eq!(
        insertion::at(&app.state, x, name.y + 1.0, true),
        Some(Drop::Insert(row))
    );
    assert_eq!(
        insertion::at(&app.state, x, name.bottom() - 1.0, true),
        Some(Drop::Insert(row + 1))
    );
    assert_eq!(
        insertion::at(&app.state, name.cx(), name.cy(), true),
        Some(Drop::Replace(row))
    );
    assert!(insertion::at(&app.state, panel.right() + 1.0, name.cy(), true).is_none());
    assert!(insertion::scroll_delta(&app.state, x, panel.y + 1.0) < 0.0);
    assert!(insertion::scroll_delta(&app.state, x, panel.bottom() - 1.0) > 0.0);

    let path = std::env::temp_dir().join(format!("haze-rack-preview-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&path).unwrap(),
        48000,
        &[0.25; 9600],
    )
    .unwrap();
    app.hover_file(path);
    app.external_drop_move(x, name.y + 1.0);
    let line = app.state.drop_on.expect("insertion line").1;
    assert!(line.h <= 2.0 && line.w < panel.w);
    frame(&mut app, &mut canvas, None);
    capture(&canvas, "rack_insert.png");
    app.external_drop_move(name.cx(), name.cy());
    assert!(app.state.drop_on.expect("replacement outline").1.h > 3.0);
    frame(&mut app, &mut canvas, None);
    capture(&canvas, "rack_replace.png");
    app.cancel_hovered_file();
    assert!(app.state.drop_on.is_none());
    let _ = std::fs::remove_file(
        std::env::temp_dir().join(format!("haze-rack-preview-{}.wav", std::process::id())),
    );
}

#[test]
fn external_and_browser_samples_insert_in_order_with_undo() {
    let (mut app, _) = rack_app();
    let panel = views::rack::panel(views::rack::rect(&app.state));
    let row = 1;
    let name = views::rack::name_rect(&app.state, row).unwrap();
    let (x, y) = (panel.x + 3.0, name.y + 1.0);
    let path = std::env::temp_dir().join(format!("haze-rack-insert-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&path).unwrap(),
        48000,
        &[0.25; 9600],
    )
    .unwrap();
    let ids = |app: &App| {
        app.state
            .session
            .project
            .channels
            .iter()
            .map(|c| c.id.0)
            .collect::<Vec<_>>()
    };
    let original = ids(&app);
    app.hover_file(path.clone());
    app.external_drop_move(x, y);
    let target = app.file_drop_target().unwrap();
    assert!(
        matches!(target, crate::file_drop::Target::Rack { channel: None, before: Some(id) } if id == original[row])
    );
    app.drop_file(path.clone());
    let inserted = ids(&app);
    assert_eq!(inserted.len(), original.len() + 1);
    assert_eq!(inserted[row + 1], original[row]);
    crate::history_ui::ctrl_z(&mut app.state);
    assert_eq!(ids(&app), original);
    crate::history_ui::ctrl_alt_z(&mut app.state);
    assert_eq!(ids(&app), inserted);

    // Browser samples use the same target and insertion path as native files.
    let item = views::browser::Item::Sample(path.to_string_lossy().into_owned());
    app.mouse_move(x, y);
    app.browser_drop(item, true);
    assert_eq!(ids(&app).len(), inserted.len() + 1);
    assert_eq!(ids(&app)[row + 1], inserted[row]);
    let _ = std::fs::remove_file(path);
}

#[test]
fn multiple_files_over_a_sampler_replace_then_insert_below() {
    let (mut app, _) = rack_app();
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.kind.is_sampler())
        .unwrap();
    let name = views::rack::name_rect(&app.state, row).unwrap();
    let old = app.state.session.project.channels[row].id;
    let paths = ["first", "second"].map(|name| {
        let path =
            std::env::temp_dir().join(format!("haze-rack-multi-{}-{name}.wav", std::process::id()));
        engine::wav::write_f32_stereo(
            &mut std::fs::File::create(&path).unwrap(),
            48000,
            &[0.25; 9600],
        )
        .unwrap();
        path
    });
    let count = app.state.session.project.channels.len();
    app.drop_files_at(paths.clone(), Some((name.cx(), name.cy())));
    let channels = &app.state.session.project.channels;
    assert_eq!(channels.len(), count + 1);
    assert_eq!(channels[row].id, old);
    assert_eq!(channels[row].sample_path.as_deref(), paths[0].to_str());
    assert_eq!(channels[row + 1].sample_path.as_deref(), paths[1].to_str());
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn dragging_a_channel_reorders_once_and_escape_cancels() {
    let (mut app, mut canvas) = rack_app();
    let ids = |app: &App| {
        app.state
            .session
            .project
            .channels
            .iter()
            .map(|c| c.id.0)
            .collect::<Vec<_>>()
    };
    let original = ids(&app);
    assert!(original.len() >= 3);
    let from = views::rack::name_rect(&app.state, 0).unwrap();
    let to = views::rack::name_rect(&app.state, 2).unwrap();
    let panel = views::rack::panel(views::rack::rect(&app.state));
    app.mouse_move(from.cx(), from.cy());
    app.mouse_down();
    app.mouse_move(panel.x + 3.0, to.bottom() - 1.0);
    assert!(app.state.drop_on.is_some());
    frame(&mut app, &mut canvas, None);
    capture(&canvas, "rack_move.png");
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
        false,
        false,
    );
    app.mouse_up();
    assert_eq!(ids(&app), original);
    assert!(app.state.drop_on.is_none());

    app.mouse_move(from.cx(), from.cy());
    app.mouse_down();
    app.mouse_move(panel.x + 3.0, to.bottom() - 1.0);
    app.mouse_up();
    let mut moved = original.clone();
    let first = moved.remove(0);
    moved.insert(2, first);
    assert_eq!(ids(&app), moved);
    crate::history_ui::ctrl_z(&mut app.state);
    assert_eq!(ids(&app), original);
    crate::history_ui::ctrl_alt_z(&mut app.state);
    assert_eq!(ids(&app), moved);
}
