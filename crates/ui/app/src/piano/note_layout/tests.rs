// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn geometry(scroll_x: f32, row: f32, ppt: f32) -> Geom {
    Geom {
        grid: Rect::new(100.0, 40.0, 800.0, 400.0),
        ppt,
        scroll_x,
        scroll_y: 0.0,
        row,
        step: 24,
        beat: 96,
        bar: 384,
        bars: vec![(0, 384, 96)],
    }
}

fn note(position: u32, length: u32, key: u16, channel: u16) -> Note {
    Note {
        length,
        key,
        ..Note::step(channel, position)
    }
}

#[test]
fn overlaps_keep_the_same_full_pitch_row() {
    for (row, ppt) in [(6.0, 0.5), (18.0, 1.0), (30.0, 2.0)] {
        let g = geometry(0.0, row, ppt);
        let notes = [
            note(0, 100, 130, 0),
            note(40, 100, 130, 0),
            note(20, 100, 129, 0),
            note(40, 100, 130, 1),
        ];
        let layout = NoteLayout::new(&g, &notes, Some(0));
        let first = layout.rect(0).unwrap();
        let second = layout.rect(1).unwrap();
        assert_eq!((first.y, first.h), (second.y, second.h));
        assert_eq!(first.y, g.y_of(130));
        assert_eq!(first.h, row - 1.0);
        assert_eq!(first.bottom(), g.y_of(129) - 1.0);
        assert_eq!(layout.rect(2).unwrap().y, g.y_of(129));
        assert_eq!(layout.rect(3), None);
        assert_eq!(
            layout.at(first.x + ppt * 10.0, first.cy()),
            Some(0),
            "exposed first note"
        );
        assert_eq!(
            layout.at(second.x + ppt * 10.0, second.cy()),
            Some(1),
            "front note in overlap"
        );
        assert_eq!(
            layout.at(first.cx(), first.bottom() + 0.5),
            None,
            "grid separator stays clear"
        );
    }
}

#[test]
fn identical_notes_hit_the_last_painted_note() {
    let g = geometry(0.0, 18.0, 1.0);
    let notes = [note(10, 80, 130, 0), note(10, 80, 130, 0)];
    let layout = NoteLayout::new(&g, &notes, Some(0));
    let rect = layout.rect(0).unwrap();
    assert_eq!(layout.rect(1), Some(rect));
    assert_eq!(layout.at(rect.cx(), rect.cy()), Some(1));
}

#[test]
fn clipping_and_scrolling_do_not_change_pitch_or_note_identity() {
    let notes = [
        note(0, 200, 130, 0),
        note(40, 200, 130, 0),
        note(0, 100, 0, 0),
    ];
    let a = NoteLayout::new(&geometry(0.0, 18.0, 1.0), &notes, Some(0));
    let b = NoteLayout::new(&geometry(80.0, 18.0, 1.0), &notes, Some(0));
    for i in 0..2 {
        let (before, after) = (a.rect(i).unwrap(), b.rect(i).unwrap());
        assert_eq!((before.y, before.h), (after.y, after.h));
        assert_eq!(before.x - after.x, 80.0);
    }
    assert_eq!(a.rect(2), None);
    assert_eq!(
        b.at(99.0, b.rect(0).unwrap().cy()),
        None,
        "outside the grid"
    );
}
