// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn paint(field: &mut SearchField, scale: f32, bounds: Rect) {
    let mut canvas = Canvas::new((500.0 * scale) as u32, (100.0 * scale) as u32, scale).unwrap();
    field.paint(&mut canvas, &theme::current(), bounds);
}

#[test]
fn unicode_selection_and_deletion_stay_on_character_boundaries() {
    let mut field = SearchField::default();
    field.set_text("Baß🎹");
    field.down(200.0, Rect::new(0.0, 0.0, 300.0, 32.0), false);
    field.move_caret(field.text.len(), false);
    field.key(
        EditorKey::Left,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(&field.text[field.selection()], "🎹");
    assert!(field.key(EditorKey::Char('\u{8}'), Mods::default()));
    assert_eq!(field.text(), "Baß");
    field.key(
        EditorKey::Char('a'),
        Mods {
            ctrl: true,
            ..Mods::default()
        },
    );
    assert!(field.key(EditorKey::Char('é'), Mods::default()));
    assert_eq!(field.text(), "é");
    assert!(field.key(EditorKey::Char('\u{8}'), Mods::default()));
    assert!(field.text().is_empty());
}

#[test]
fn clicks_dragging_and_horizontal_scroll_follow_measured_text_at_fractional_dpi() {
    let bounds = Rect::new(12.0, 10.0, 180.0, 34.0);
    for scale in [1.0, 1.5] {
        let mut field = SearchField::default();
        field.set_text("Bass drum and very long sustained recording");
        field.down(bounds.x + 10.0, bounds, false);
        field.move_caret(field.text.len(), false);
        paint(&mut field, scale, bounds);
        assert!(field.scroll > 0.0);
        assert!(field.advance(field.caret) - field.scroll <= bounds.w - 2.0 * PADDING);
        field.key(EditorKey::Home, Mods::default());
        paint(&mut field, scale, bounds);
        assert_eq!(field.scroll, 0.0);
        let x = bounds.x + PADDING + field.advance(4);
        field.down(x, bounds, true);
        assert_eq!(&field.text[field.selection()], "Bass");
        field.down(bounds.x + PADDING, bounds, false);
        field.drag(x, bounds);
        assert_eq!(&field.text[field.selection()], "Bass");
        field.release();
        assert!(!field.captured());
    }
}
