// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Visual fixture for the piano keyboard at different scales, row heights and theme palettes.

#[test]
fn piano_toolbar_undo_fades_after_mouse_release() {
    crate::anim::set_clock(true);
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    let slot = Win::PianoRoll.slot().unwrap();
    app.state.wins[slot].maxed = false;
    app.state.wins[slot].rect = Rect::new(230.0, 100.0, 1400.0, 700.0);
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);
    let button = hit_rect(&app, &Action::PianoUndo);
    let face = |c: &Canvas| {
        c.pixmap
            .pixel((button.x + 1.0) as u32, (button.y + 1.0) as u32)
    };
    let brightness = |c: &Canvas| {
        let mut sum = 0u32;
        for y in button.y as u32..button.bottom() as u32 {
            for x in button.x as u32..button.right() as u32 {
                let p = c.pixmap.pixel(x, y).unwrap();
                sum += u32::from(p.red()) + u32::from(p.green()) + u32::from(p.blue());
            }
        }
        sum
    };
    let idle = brightness(&canvas);
    let idle_face = face(&canvas);
    app.mouse_move(button.cx(), button.cy());
    frame(&mut app, &mut canvas, None);
    crate::anim::advance(160);
    frame(&mut app, &mut canvas, None);
    let hovered = brightness(&canvas);
    assert!(hovered > idle);
    assert_ne!(face(&canvas), idle_face, "hover highlights the button face");
    app.mouse_down();
    frame(&mut app, &mut canvas, None);
    app.mouse_up();
    app.mouse_move(10.0, 10.0);
    frame(&mut app, &mut canvas, None);
    crate::anim::advance(100);
    frame(&mut app, &mut canvas, None);
    let fading = brightness(&canvas);
    assert!(
        fading > idle && fading < hovered,
        "{idle} < {fading} < {hovered}"
    );
    crate::anim::advance(300);
    frame(&mut app, &mut canvas, None);
    assert_eq!(brightness(&canvas), idle);
    assert_eq!(face(&canvas), idle_face);
    crate::anim::set_clock(false);
}

use super::*;

#[test]
fn piano_keyboard_scales_and_theme_contrast_visual_fixture() {
    assert_eq!(crate::note_names::name_in(60, 0, false), "C5");
    let black: Vec<_> = (0..12).filter(|&key| views::piano::is_black(key)).collect();
    assert_eq!(black, [1, 3, 6, 8, 10]);
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    app.state.session.project.project_mut_for_test().patterns[0].notes = (0..16)
        .map(|i| Note {
            key: 55 + (i % 10) as u16,
            length: 24,
            ..Note::step(0, i * 48)
        })
        .collect();

    let light = theme::fl::set_key(theme::presets::PRESETS[1].1, "Lightness", "0");
    let mut palettes: Vec<(&str, &str)> = theme::presets::PRESETS.to_vec();
    // This temporary custom palette exercises the light rendering path without installing a theme.
    palettes.push(("Custom light", &light));
    for (name, text) in palettes {
        for (scale, row) in [(1.0_f32, 6.0), (1.25, 18.0), (1.5, 30.0), (2.0, 48.0)] {
            app.theme = crate::app::citrus_theme(name, Some(text));
            assert_ne!(
                app.theme.colors.key_white, app.theme.colors.key_black,
                "{name} key contrast"
            );
            let mut canvas =
                Canvas::new((1280.0 * scale) as u32, (720.0 * scale) as u32, scale).unwrap();
            frame(&mut app, &mut canvas, None);
            let grid = app.piano_grid.expect("piano grid");
            app.state.piano.row_h = row;
            piano::center_keys(&mut app.state, grid.h);
            let geom = piano::Geom::new(&app.state, grid);
            let (low, high) = geom.visible_keys();
            for key in low..=high {
                let y = geom.y_of(key) + geom.row / 2.0;
                if y >= grid.y && y < grid.bottom() {
                    assert_eq!(geom.key_at(y), key, "{name} at {scale}x, row {row}");
                }
            }
            frame(&mut app, &mut canvas, None);
            if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
                let dir = std::path::PathBuf::from(dir);
                std::fs::create_dir_all(&dir).unwrap();
                let filename = format!("piano_keys_{}_{}x.png", name.replace(' ', "_"), scale);
                canvas.pixmap.save_png(dir.join(filename)).unwrap();
            }
        }
    }
}
