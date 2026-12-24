// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Piano roll options menu (`▸` button) and quick selection / view commands inspired by FL Studio.

use crate::app::{App, State};
use crate::piano;
use crate::piano::tools::{scale_items, NCmd};
use crate::playlist::{Cmd, Mark, PItem, Popup};

fn item(label: &'static str, c: NCmd) -> PItem {
    PItem::new(label, Cmd::Piano(c))
}

/// The `▸` Piano roll options menu: File, Edit, Select, Transpose, Tools, and View toggles.
pub fn options_menu(s: &State, x: f32, y: f32) -> Popup {
    use crate::piano_dlg::Tool;
    use NCmd::*;
    let items = vec![
        PItem::sub(
            "File",
            vec![
                PItem::new("Import MIDI file...", Cmd::MidiImport(true)),
                PItem::new("Export as MIDI file...", Cmd::MidiExport(true)),
            ],
        ),
        PItem::sub(
            "Edit",
            vec![
                item("Duplicate", Duplicate).key("Ctrl+B"),
                item("Glue", Glue).key("Ctrl+G"),
                item("Discard lengths", DiscardLengths).key("Shift+D"),
                PItem::sub("Group", vec![item("Group", Group).key("Shift+G"), item("Ungroup", Ungroup).key("Alt+G")]),
                PItem::head("Transpose"),
                item("Transpose up (+1 semitone)", Transpose(1)).key("Shift+Up"),
                item("Transpose down (-1 semitone)", Transpose(-1)).key("Shift+Down"),
                item("Transpose up (+1 octave)", Transpose(12)).key("Ctrl+Up"),
                item("Transpose down (-1 octave)", Transpose(-12)).key("Ctrl+Down"),
                PItem::head("Note state"),
                item("Mute notes", Mute(true)).key("Alt+M"),
                item("Unmute notes", Mute(false)).key("Alt+Shift+M"),
            ],
        ),
        PItem::sub(
            "Select",
            vec![
                item("Select all", SelectAll).key("Ctrl+A"),
                item("Deselect", Deselect).key("Ctrl+D"),
                item("Invert selection", InvertSelection),
            ],
        ),
        PItem::sub(
            "Tools",
            vec![
                item("Quick quantize", Quantize { strength: 100, starts_only: false }).key("Ctrl+Q"),
                item("Quick quantize start times", Quantize { strength: 100, starts_only: true }).key("Shift+Q"),
                item("Quantize...", Dialog(Tool::Quantize)).key("Alt+Q"),
                item("Quick legato", Legato).key("Ctrl+L"),
                item("Quick chop", QuickChop).key("Ctrl+U"),
                item("Chop...", Dialog(Tool::Chop)).key("Alt+U"),
                item("Strum...", Strum).key("Alt+S"),
                item("Arpeggiate...", Arpeggiate).key("Alt+A"),
                item("Flam...", Dialog(Tool::Flam)).key("Alt+F"),
                item("Claw machine...", Dialog(Tool::Claw)).key("Alt+W"),
                item("Limit...", Dialog(Tool::Limit)).key("Alt+K"),
                item("Flip...", Dialog(Tool::Flip)).key("Alt+Y"),
                item("Randomize...", Dialog(Tool::Randomize)).key("Alt+R"),
                item("Scale levels...", Dialog(Tool::Levels)).key("Alt+X"),
                item("LFO...", Dialog(Tool::Lfo)).key("Alt+O"),
            ],
        ),
        PItem::sub(
            "View",
            vec![
                item("Ghost channels", Ghosts).key("Alt+V").mark(Mark::Check(s.piano.ghosts)),
                item("Note grid highlights", Highlights).key("Alt+B").mark(Mark::Check(s.piano.highlights)),
                PItem { children: scale_items(s), ..item("Scale highlighting", ScaleMenu) },
                item("Show chord name for selection", ChordName).mark(Mark::Check(s.piano.chord_name)),
                item("Key labels: All notes", AllKeyLabels).mark(Mark::Check(s.piano.all_key_labels)),
                item("Zoom to fit notes", ZoomFit),
            ],
        ),
        PItem::head("Mouse & editing"),
        item("Allow resizing from left", AllowLeftResize).mark(Mark::Check(s.piano.allow_left_resize)),
        item("Add time marker", AddMarker).key("Alt+T"),
    ];
    Popup { x, y, items, sub: None, scroll: [0; 2] }
}

/// Select all notes of the current channel in the active pattern.
pub fn select_all(s: &mut State) -> String {
    let Some(ch) = piano::channel(s) else {
        return "Piano roll: no target channel".into();
    };
    let all: Vec<usize> =
        piano::notes(&s.session).iter().enumerate().filter(|(_, n)| n.channel == ch).map(|(i, _)| i).collect();
    let count = all.len();
    s.piano.select(s.pattern(), ch, all);
    format!("Piano roll: selected {count} notes")
}

/// Invert selection among notes of the current channel.
pub fn invert_selection(s: &mut State) -> String {
    let Some(ch) = piano::channel(s) else {
        return "Piano roll: no target channel".into();
    };
    let cur = s.piano.selection(s.pattern(), Some(ch));
    let inv: Vec<usize> = piano::notes(&s.session)
        .iter()
        .enumerate()
        .filter(|(i, n)| n.channel == ch && !cur.contains(i))
        .map(|(i, _)| i)
        .collect();
    let count = inv.len();
    s.piano.select(s.pattern(), ch, inv);
    format!("Piano roll: selected {count} notes")
}

/// Transpose selected notes (or all channel notes when none are selected) by `semitones`.
pub fn transpose(s: &mut State, semitones: i32) -> String {
    let idx = piano::targets(s);
    if piano::shift(s, &idx, 0, semitones) {
        format!("Piano roll: transposed {semitones:+} semitones")
    } else {
        "Piano roll: transpose: nothing to change".into()
    }
}

/// Zoom horizontally and vertically to fit the channel's notes inside the grid.
pub fn zoom_fit(app: &mut App) -> String {
    let grid = app.piano_grid.unwrap_or_else(|| crate::views::piano::grid_rect(&app.state));
    if grid.w >= 1.0 && grid.h >= 1.0 {
        piano::auto_zoom(&mut app.state, grid);
        app.invalidate();
    }
    "Piano roll: zoomed to fit".into()
}

/// Shift+5 / End: zoom horizontally to the active time selection (or selected notes' span; falls back to fit all).
pub fn zoom_selection(app: &mut App) -> String {
    let grid = app.piano_grid.unwrap_or_else(|| crate::views::piano::grid_rect(&app.state));
    if grid.w < 1.0 || grid.h < 1.0 {
        return "Piano roll: zoom selection".into();
    }
    let s = &mut app.state;
    let span = s.piano.range.filter(|r| r.1 > r.0).or_else(|| {
        let ch = piano::channel(s);
        let sel = s.piano.selection(s.pattern(), ch);
        let all = piano::notes(&s.session);
        let lo = sel.iter().filter_map(|&i| all.get(i).map(|n| n.position)).min()?;
        let hi = sel.iter().filter_map(|&i| all.get(i).map(|n| n.position + piano::shown_len(&s.session, n))).max()?;
        (hi > lo).then_some((lo, hi))
    });
    if let Some((a, b)) = span {
        let ppq = f32::from(s.session.project.ppq.max(4));
        let ticks = (b - a).max(1) as f32;
        s.piano.px_per_beat = (grid.w / ticks * ppq).clamp(6.0, 1600.0);
        s.piano.scroll_x = a as f32;
        app.invalidate();
        "Piano roll: zoomed to selection".into()
    } else {
        zoom_fit(app)
    }
}

/// Shift+1 / Shift+2 / Shift+3: FL Studio horizontal zoom presets (close, medium, wide).
pub fn zoom_preset(app: &mut App, level: u8) -> String {
    let px = match level {
        1 => 144.0,
        2 => 96.0,
        _ => 48.0,
    };
    app.state.piano.px_per_beat = px;
    app.invalidate();
    format!("Piano roll: zoom preset {level}")
}
