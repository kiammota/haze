// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Compare the painted grid after damage updates with a fresh full render.
fn check_grid(app: &mut App, partial: &Canvas, full: &mut Canvas, what: &str) {
    frame(app, full, None);
    let grid = app.piano_grid.expect("Piano Roll grid");
    let scale = partial.scale;
    let x0 = (grid.x * scale).ceil().max(0.0) as usize;
    let x1 = (grid.right() * scale)
        .floor()
        .min(partial.pixmap.width() as f32) as usize;
    let y0 = (grid.y * scale).ceil().max(0.0) as usize;
    let y1 = (grid.bottom() * scale)
        .floor()
        .min(partial.pixmap.height() as f32) as usize;
    let width = partial.pixmap.width() as usize;
    let bad = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (y * width + x) * 4))
        .filter(|&i| {
            (0..4).any(|c| partial.pixmap.data()[i + c].abs_diff(full.pixmap.data()[i + c]) > 3)
        })
        .count();
    assert_eq!(
        bad, 0,
        "{what}: {bad} grid pixels differ from a full render at {scale}x"
    );
}

#[test]
fn overlapping_notes_keep_full_height_during_move_and_undo() {
    for (scale, row) in [(1.0_f32, 18.0_f32), (1.5, 30.0)] {
        let size = || Canvas::new((1280.0 * scale) as u32, (720.0 * scale) as u32, scale).unwrap();
        let (mut partial, mut full) = (size(), size());
        let mut app = App::new(None);
        app.state.z = vec![Win::PianoRoll];
        app.state.wins[2].maxed = true;
        app.state.selected_channel = 0;
        app.state.piano.row_h = row;
        app.state.piano.scroll_x = 0.0;
        app.state.piano.snap = crate::snap::EditorSnap::Grid(crate::playlist::Snap::None);
        frame(&mut app, &mut partial, None);
        let grid = app.piano_geom().unwrap();
        let key = grid.key_at(grid.grid.cy()) as u16;
        let channel = piano::channel(&app.state).unwrap();
        let notes = [
            Note {
                key,
                length: 200,
                ..Note::step(channel, 100)
            },
            Note {
                key,
                length: 80,
                ..Note::step(channel, 140)
            },
            Note {
                key,
                length: 150,
                ..Note::step(channel, 180)
            },
        ];
        piano::pattern_mut(&mut app.state.session).notes = notes.to_vec();
        frame(&mut app, &mut partial, None);
        let _ = app.take_damage();
        check_grid(&mut app, &partial, &mut full, "initial overlap");
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            full.pixmap
                .save_png(dir.join(format!("piano_overlap_{scale}x.png")))
                .unwrap();
        }
        let layout = piano::NoteLayout::new(&grid, piano::notes(&app.state.session), Some(channel));
        let y = layout.rect(0).expect("visible note").cy();
        for (tick, expected) in [(110.0, 0), (150.0, 1), (200.0, 2)] {
            let x = grid.x_of(tick);
            assert_eq!(
                piano::note_at(&app.state, &grid, x, y),
                Some(expected),
                "topmost at tick {tick}"
            );
        }

        let (x, y) = (grid.x_of(150.0), y);
        assert_eq!(
            app.top_hit(x, y).map(|h| &h.action),
            Some(&Action::PianoNote(1))
        );
        app.mouse_move(x, y);
        app.mouse_down();
        let damage = app.take_damage();
        frame_damage(&mut app, &mut partial, damage);
        check_grid(&mut app, &partial, &mut full, "pressed note");
        app.mouse_move(x + 220.0, y);
        let damage = app.take_damage();
        frame_damage(&mut app, &mut partial, damage);
        check_grid(&mut app, &partial, &mut full, "moved note and neighbors");
        assert!(piano::notes(&app.state.session)[1].position > notes[1].position);
        app.mouse_up();
        let damage = app.take_damage();
        frame_damage(&mut app, &mut partial, damage);
        check_grid(&mut app, &partial, &mut full, "released note");

        assert!(crate::history_ui::undo(&mut app.state).is_some());
        assert_eq!(piano::notes(&app.state.session), notes);
        app.damage_piano();
        let damage = app.take_damage();
        frame_damage(&mut app, &mut partial, damage);
        check_grid(&mut app, &partial, &mut full, "undo restores notes");
        assert!(crate::history_ui::redo(&mut app.state).is_some());
        app.damage_piano();
        let damage = app.take_damage();
        frame_damage(&mut app, &mut partial, damage);
        check_grid(&mut app, &partial, &mut full, "redo restores moved notes");
    }
}
