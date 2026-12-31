// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[test]
fn overlapping_notes_stay_in_their_pitch_row_and_hit_the_front_note() {
    for (scale, row) in [(1.0_f32, 18.0_f32), (1.5, 30.0)] {
        let mut canvas =
            Canvas::new((1280.0 * scale) as u32, (720.0 * scale) as u32, scale).unwrap();
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(test_project());
        app.state.z = vec![Win::PianoRoll];
        app.state.wins[Win::PianoRoll.slot().unwrap()].maxed = true;
        app.state.selected_channel = 0;
        app.state.piano.row_h = row;
        app.state.piano.scroll_x = 0.0;
        app.state.piano.scroll_y = (piano::TOP_KEY - 68) as f32 * row - 80.0;
        let channel = piano::channel(&app.state).unwrap();
        let notes: Vec<_> = [0, 96, 192]
            .into_iter()
            .map(|position| Note {
                key: 68,
                length: 192,
                ..Note::step(channel, position)
            })
            .collect();
        piano::pattern_mut(&mut app.state.session).notes = notes.clone();
        frame(&mut app, &mut canvas, None);
        let g = app.piano_geom().unwrap();
        let rects: Vec<_> = notes
            .iter()
            .map(|note| g.note_rect(note).unwrap())
            .collect();
        for rect in &rects {
            assert_eq!(rect.y, g.y_of(68), "the note stays on G#5");
            assert_eq!(rect.h, row - 1.0, "overlap never compresses note height");
        }
        let y = rects[0].cy();
        for (tick, index) in [(48.0, 0), (144.0, 1), (240.0, 2)] {
            assert_eq!(piano::note_at(&app.state, &g, g.x_of(tick), y), Some(index));
        }
        assert_eq!(
            piano::note_at(&app.state, &g, g.x_of(144.0), rects[0].y - 0.5),
            None
        );

        // Opt-in artifacts allow visual comparison in an isolated desktop session.
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            let dir = std::path::PathBuf::from(dir);
            std::fs::create_dir_all(&dir).unwrap();
            canvas
                .pixmap
                .save_png(dir.join(format!("piano-overlap-{scale}x.png")))
                .unwrap();
            let project = &app.state.session.project;
            let file = hz::document::Document::from_project(project);
            hz::write_atomic(
                &dir.join("piano-overlap.hz"),
                "test",
                "piano-overlap",
                project.ppq,
                project.tempo,
                &file.to_bytes().unwrap(),
                &[],
                &[],
            )
            .unwrap();
        }
    }
}
