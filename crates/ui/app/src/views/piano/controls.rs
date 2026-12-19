// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Notes of one key at once (a copy laid on another, or two overlapping in part): each lies on the ones before it,
/// whose edges show as a stack above it over the time they share, a 2 px layer for each note under it, three at most.
/// The notes keep their places; only the layers tell that more lie there.
pub(super) fn stack_edges(ui: &mut Ui, g: &Geom, grid: &Rect, notes: &[Note], ch: Option<u16>) {
    const LAYER: f32 = 2.0;
    const MOST: usize = 3;
    let t = ui.t;
    // This channel's notes in view, by key, in painting order.
    let mut keys: std::collections::BTreeMap<u16, Vec<Rect>> = std::collections::BTreeMap::new();
    for n in notes.iter().filter(|n| Some(n.channel) == ch) {
        if let Some(r) = g.note_rect(n).filter(|r| r.right() > grid.x && r.x < grid.right()) {
            keys.entry(n.key).or_default().push(r);
        }
    }
    for rects in keys.values().filter(|v| v.len() > 1) {
        for (a, r) in rects.iter().enumerate() {
            let mut layer = 0;
            for under in rects[..a].iter().rev() {
                let (x0, x1) = (r.x.max(under.x) + 1.0, r.right().min(under.right()) - 1.0);
                if x1 - x0 < 1.0 {
                    continue;
                }
                layer += 1;
                let y = r.y - LAYER * layer as f32;
                ui.c.fill_rect(Rect::new(x0, y, x1 - x0, 1.0), t.note_rim);
                ui.c.fill_rect(Rect::new(x0, y + 1.0, x1 - x0, LAYER - 1.0), t.note_bottom);
                if layer == MOST {
                    break;
                }
            }
        }
    }
}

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

/// The square button with a dot above the vertical scroll bar (§1a): not available yet, greyed out.
pub(super) fn corner_button(ui: &mut Ui, b: Rect) {
    use ui::kit;
    ui.off(b, "Piano roll view options");
    kit::flat_button(ui.c, ui.t, b, kit::State::NORMAL.with_disabled(true));
    let (cx, cy) = ((b.x + b.w / 2.0).round(), (b.y + b.h / 2.0).round());
    ui.c.fill_rect(Rect::new(cx - 2.0, cy - 2.0, 3.0, 3.0), ui.t.s(0x000000));
    ui.veil(b, ui.t.scrollbar);
}

/// Toolbar icons in the title bar (§2): the editing tools and undo; the menus and helpers that are not available yet
/// are greyed out. `shift` moves the icons (the floating window draws them 4 px further left, §1a).
pub(super) fn toolbar(ui: &mut Ui, s: &State, r: Rect, shift: f32) {
    let t = ui.t;
    let active = s.piano.tool;
    let ox = r.x - 209.0 + shift;
    let items: [(f32, Icon, &'static str, Option<Action>); 15] = [
        (222.0, Icon::ArrowRight, "Piano roll options", None),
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
        (360.0, Icon::Pencil, "Draw (P)", Some(Action::PianoTool(Tool::Draw))),
        (380.0, Icon::Brush, "Paint (B): drag to paint notes along the row", Some(Action::PianoTool(Tool::Paint))),
        (402.0, Icon::Plus, "Paint and add", None),
        (422.0, Icon::Delete, "Delete (D): click or swipe to delete notes", Some(Action::PianoTool(Tool::Delete))),
        (442.0, Icon::Mute, "Mute (T): click or swipe to mute / unmute notes", Some(Action::PianoTool(Tool::Mute))),
        (463.0, Icon::Slice, "Slice (C): drag a line to cut notes", Some(Action::PianoTool(Tool::Slice))),
        (
            485.0,
            Icon::Select,
            "Select (E): drag a box to select notes, Ctrl adds",
            Some(Action::PianoTool(Tool::Select)),
        ),
        (
            507.0,
            Icon::Zoom,
            "Zoom (Z): drag a box to zoom, right-click zooms out / back",
            Some(Action::PianoTool(Tool::Zoom)),
        ),
        (
            527.0,
            Icon::Speaker,
            "Playback (Y): drag to hear the notes under the line",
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
        let c = if super::super::lemon(ui) {
            // Lemon: the active tool is a lit rounded square with a dark glyph.
            let bg = b.outset(1.0);
            if on {
                lk::lit_in(ui.c, ui.t, bg, lk::r_btn(t), hov);
            } else if hov {
                ui.c.fill_rrect(bg, lk::r_btn(t), t.button_hi);
            }
            if on { lk::ink_on_lit(ui.t) } else { t.glyph }
        } else if on {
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
