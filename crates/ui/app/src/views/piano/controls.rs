// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Scroll arrow button (§1a): delegates to the unified modern editor scrollbar arrow.
pub(super) fn arrow_button(ui: &mut Ui, b: Rect, dir: u8, target: Scroll) {
    super::super::scroll_arrow_button(ui, b, dir, target);
}

/// Vertical-zoom ("stretch") corner button above the vertical scroll bar (§1a).
pub(super) fn corner_button(ui: &mut Ui, s: &State, b: Rect) {
    let frac = super::super::vzoom_frac(s.piano.row_h, piano::MIN_ROW, piano::MAX_ROW);
    super::super::vzoom_corner_button(
        ui,
        b,
        Action::PianoZoomFit,
        "Drag vertically: zoom key height  -  double-click: zoom to fit",
        frac,
    );
}

/// Toolbar icons in the title bar (§2): the editing tools and undo; the menus and helpers that are not available yet
/// are greyed out. `shift` moves the icons (the floating window draws them 4 px further left, §1a).
pub(super) fn toolbar(ui: &mut Ui, s: &State, r: Rect, shift: f32) {
    let t = ui.t;
    let active = s.piano.tool;
    let ox = r.x - 209.0 + shift;
    let items: [(f32, Icon, &'static str, Option<Action>); 15] = [
        (
            222.0,
            Icon::ArrowRight,
            "Piano roll options",
            Some(Action::PianoOptionsMenu),
        ),
        (
            242.0,
            Icon::MidiControl,
            "Piano roll tools: quantize, chop, glue, strum, arpeggiate, randomize...",
            Some(Action::PianoToolsMenu),
        ),
        (263.0, Icon::Magnet, "", Some(Action::PianoSnapMenu)),
        (
            283.0,
            Icon::Note,
            "Snap to scale (right-click: scale and options)",
            Some(Action::PianoScaleSnap),
        ),
        (
            305.0,
            Icon::Blend,
            "Stamp: chords and scales",
            Some(Action::PianoStampMenu),
        ),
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
        let hint: std::borrow::Cow<'static, str> = if action == Action::PianoSnapMenu {
            crate::piano_snap::hint(s).into()
        } else if let Action::PianoTool(tool) = &action {
            let key = match tool {
                Tool::Draw => "P",
                Tool::Paint => "B",
                Tool::Delete => "D",
                Tool::Mute => "T",
                Tool::Slice => "C",
                Tool::Select => "E",
                Tool::Zoom => "Z",
                Tool::Playback => "Y",
            };
            s.settings
                .bindings
                .scoped_hint(crate::shortcuts::bindings::Scope::Piano, key, hint)
                .into()
        } else if action == Action::PianoUndo {
            s.settings.bindings.hint("global_undo", hint).into()
        } else {
            hint.into()
        };
        let menu = action == Action::PianoOptionsMenu;
        let hov = ui.hit(b, action.clone(), hint);
        let down = ui.down(b, &action);
        super::super::toolbar_icon_button(ui, b, on, hov, down, |c, ink| {
            if menu {
                icons::draw_menu(c, b, ink);
            } else {
                icons::draw(c, icon, b, ink);
            }
        });
    }
    icons::draw(
        ui.c,
        Icon::Speaker,
        Rect::new(ox + 547.0, r.y + 3.0, 15.0, 15.0),
        t.text,
    );
}
