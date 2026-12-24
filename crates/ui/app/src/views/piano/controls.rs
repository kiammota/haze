// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Scroll arrow button (§1a): raised face with a 1 px dark rim and a chevron pointing `dir`
/// (0 left, 1 right, 2 up, 3 down); a click steps `target` that way.
pub(super) fn arrow_button(ui: &mut Ui, b: Rect, dir: u8, target: Scroll) {
    use ui::kit::{self, Dir};
    let (d, step) = match dir {
        0 => (Dir::Left, -1),
        1 => (Dir::Right, 1),
        2 => (Dir::Up, -1),
        _ => (Dir::Down, 1),
    };
    let act = Action::ScrollStep(target, step);
    let hov = ui.hit(b, act.clone(), "Scroll");
    let st = kit::State::new(hov, ui.down(b, &act), false);
    kit::scroll_arrow_button(ui.c, ui.t, b, d, st);
}

/// The square button with a dot above the vertical scroll bar (§1a): click to zoom-to-fit notes.
pub(super) fn corner_button(ui: &mut Ui, b: Rect) {
    use ui::kit;
    let act = Action::PianoZoomFit;
    let hov = ui.hit(b, act.clone(), "Drag vertically: zoom key height  -  double-click: zoom to fit");
    let st = kit::State::new(hov, ui.down(b, &act), false);
    kit::flat_button(ui.c, ui.t, b, st);
    let (cx, cy) = ((b.x + b.w / 2.0).round(), (b.y + b.h / 2.0).round());
    let dot = if hov { ui.t.tx(0xffffff) } else { ui.t.glyph };
    ui.c.fill_rect(Rect::new(cx - 2.0, cy - 2.0, 4.0, 4.0), dot);
}

/// Toolbar icons in the title bar (§2): the editing tools and undo; the menus and helpers that are not available yet
/// are greyed out. `shift` moves the icons (the floating window draws them 4 px further left, §1a).
pub(super) fn toolbar(ui: &mut Ui, s: &State, r: Rect, shift: f32) {
    let t = ui.t;
    let active = s.piano.tool;
    let ox = r.x - 209.0 + shift;
    let items: [(f32, Icon, &'static str, Option<Action>); 15] = [
        (222.0, Icon::ArrowRight, "Piano roll options", Some(Action::PianoOptionsMenu)),
        (
            242.0,
            Icon::MidiControl,
            "Piano roll tools: quantize, chop, glue, strum, arpeggiate, randomize...",
            Some(Action::PianoToolsMenu),
        ),
        (263.0, Icon::Magnet, "", Some(Action::PianoSnapMenu)),
        (283.0, Icon::Note, "Snap to scale (right-click: scale and options)", Some(Action::PianoScaleSnap)),
        (305.0, Icon::Blend, "Stamp: chords and scales", Some(Action::PianoStampMenu)),
        (327.0, Icon::Undo, "Undo (Ctrl+Z)", Some(Action::PianoUndo)),
        (
            360.0,
            Icon::Pencil,
            if s.toggles.contains(&"typing") {
                "Draw (Shift+P / Alt+P): click to add, drag to move, right-click deletes"
            } else {
                "Draw (P): click to add, drag to move, right-click deletes"
            },
            Some(Action::PianoTool(Tool::Draw)),
        ),
        (
            380.0,
            Icon::Brush,
            if s.toggles.contains(&"typing") {
                "Paint (Shift+B): drag to paint notes along the row"
            } else {
                "Paint (B): drag to paint notes along the row"
            },
            Some(Action::PianoTool(Tool::Paint)),
        ),
        (402.0, Icon::Plus, "Paint and add", None),
        (
            422.0,
            Icon::Delete,
            if s.toggles.contains(&"typing") {
                "Delete (Alt+D): click or swipe to delete notes"
            } else {
                "Delete (D): click or swipe to delete notes"
            },
            Some(Action::PianoTool(Tool::Delete)),
        ),
        (
            442.0,
            Icon::Mute,
            if s.toggles.contains(&"typing") {
                "Mute (Shift+T): click or swipe to mute / unmute notes"
            } else {
                "Mute (T): click or swipe to mute / unmute notes"
            },
            Some(Action::PianoTool(Tool::Mute)),
        ),
        (
            463.0,
            Icon::Slice,
            if s.toggles.contains(&"typing") {
                "Slice (Alt+C): click a note or drag across rows to cut only those notes"
            } else {
                "Slice (C): click a note or drag across rows to cut only those notes"
            },
            Some(Action::PianoTool(Tool::Slice)),
        ),
        (
            485.0,
            Icon::Select,
            if s.toggles.contains(&"typing") {
                "Select (Shift+E / Alt+E): drag a box to select notes, Ctrl+Shift adds"
            } else {
                "Select (E): drag a box to select notes, Ctrl+Shift adds"
            },
            Some(Action::PianoTool(Tool::Select)),
        ),
        (
            507.0,
            Icon::Zoom,
            if s.toggles.contains(&"typing") {
                "Zoom (Shift+Z / Alt+Z): drag a box to zoom, right-click zooms out / back"
            } else {
                "Zoom (Z): drag a box to zoom, right-click zooms out / back"
            },
            Some(Action::PianoTool(Tool::Zoom)),
        ),
        (
            527.0,
            Icon::Speaker,
            if s.toggles.contains(&"typing") {
                "Playback (Shift+Y): drag to hear the notes under the line"
            } else {
                "Playback (Y): drag to hear the notes under the line"
            },
            Some(Action::PianoTool(Tool::Playback)),
        ),
    ];
    for (x, icon, hint, action) in items {
        let b = Rect::new(ox + x - 9.0, r.y + 2.0, 18.0, 18.0);
        let Some(action) = action else {
            ui.off(b, hint);
            icons::draw(ui.c, icon, b, t.text_faint);
            continue;
        };
        let on = action == Action::PianoTool(active)
            || (action == Action::PianoScaleSnap && s.piano.scale_snap.notes)
            || (action == Action::PianoStampMenu && s.piano.stamp.is_some_and(|st| st.on()));
        // The magnet's hint names the current snap (spec: ui/piano-snap.md §8).
        let hint: std::borrow::Cow<'static, str> =
            if action == Action::PianoSnapMenu { crate::piano_snap::hint(s).into() } else { hint.into() };
        let hov = ui.hit(b, action, hint);
        let c = if on {
            t.pill
        } else if hov {
            ui.t.tx(0xffffff)
        } else {
            t.glyph
        };
        icons::draw(ui.c, icon, b, c);
    }
    icons::draw(ui.c, Icon::Speaker, Rect::new(ox + 547.0, r.y + 3.0, 15.0, 15.0), t.text);
}
