// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Piano roll options menu (`▸` button) and quick selection / view commands inspired by FL Studio.

use crate::app::{App, State};
use crate::piano;
use crate::piano::tools::{scale_items, NCmd};
use crate::playlist::{Cmd, PItem, Popup};

fn item(label: &'static str, c: NCmd) -> PItem {
    PItem::new(label, Cmd::Piano(c))
}

/// The Piano roll options menu.
pub fn options_menu(s: &State, x: f32, y: f32) -> Popup {
    use crate::piano_dlg::Tool;
    use NCmd::*;
    use crate::views::settings::APPEARANCE;
    let items = vec![
        PItem::head("MIDI"),
        PItem::new("Import MIDI file…", Cmd::MidiImport(true)),
        PItem::new("Export as MIDI file…", Cmd::MidiExport(true)),
        PItem::sep(),
        PItem::head("Edit & Selection"),
        item("Glue", Glue).key("Ctrl+G"),
        item(
            "Quick quantize",
            Quantize {
                strength: 100,
                starts_only: false,
            },
        )
        .key("Ctrl+Q"),
        item("Quick legato", Legato).key("Ctrl+L"),
        item("Quick chop", QuickChop).key("Ctrl+U"),
        item("Group", Group).key("Shift+G"),
        item("Ungroup", Ungroup).key("Alt+G"),
        item("Invert selection", InvertSelection),
        item("Add time marker", AddMarker).key("Alt+T"),
        PItem::sub(
            "Tools",
            vec![
                item("Quantize…", Dialog(Tool::Quantize)).key("Alt+Q"),
                item("Chop…", Dialog(Tool::Chop)).key("Alt+U"),
                item("Strum…", Strum).key("Alt+S"),
                item("Arpeggiate…", Arpeggiate).key("Alt+A"),
                item("Flam…", Dialog(Tool::Flam)).key("Alt+F"),
                item("Claw machine…", Dialog(Tool::Claw)).key("Alt+W"),
                item("Limit…", Dialog(Tool::Limit)).key("Alt+K"),
                item("Flip…", Dialog(Tool::Flip)).key("Alt+Y"),
                item("Randomize…", Dialog(Tool::Randomize)).key("Alt+R"),
                item("Scale levels…", Dialog(Tool::Levels)).key("Alt+X"),
                item("LFO…", Dialog(Tool::Lfo)).key("Alt+O"),
            ],
        ),
        PItem {
            children: flat_scale_items(s),
            ..item("Scale highlighting", ScaleMenu)
        },
        PItem::sep(),
        PItem::new(
            "Piano roll appearance & settings…",
            Cmd::SettingsGroup(APPEARANCE, crate::editor_settings::PIANO),
        ),
    ];
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// The options menu allows one submenu level, so show incoming MIDI switches inline.
fn flat_scale_items(s: &State) -> Vec<PItem> {
    let mut items = Vec::new();
    for item in scale_items(s) {
        if item.label == "Snap incoming MIDI" {
            items.push(PItem::head("Snap incoming MIDI"));
            items.extend(item.children);
        } else {
            items.push(item);
        }
    }
    items
}

/// Select all notes of the current channel in the active pattern.
pub fn select_all(s: &mut State) -> String {
    let Some(ch) = piano::channel(s) else {
        return "Piano roll: no target channel".into();
    };
    let all: Vec<usize> = piano::notes(&s.session)
        .iter()
        .enumerate()
        .filter(|(_, n)| n.channel == ch)
        .map(|(i, _)| i)
        .collect();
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
    let grid = app
        .piano_grid
        .unwrap_or_else(|| crate::views::piano::grid_rect(&app.state));
    if grid.w >= 1.0 && grid.h >= 1.0 {
        piano::auto_zoom(&mut app.state, grid);
        app.invalidate();
    }
    "Piano roll: zoomed to fit".into()
}

/// Shift+5 / End: zoom horizontally to the active time selection (or selected notes' span; falls back to fit all).
pub fn zoom_selection(app: &mut App) -> String {
    let grid = app
        .piano_grid
        .unwrap_or_else(|| crate::views::piano::grid_rect(&app.state));
    if grid.w < 1.0 || grid.h < 1.0 {
        return "Piano roll: zoom selection".into();
    }
    let s = &mut app.state;
    let span = s.piano.range.filter(|r| r.1 > r.0).or_else(|| {
        let ch = piano::channel(s);
        let sel = s.piano.selection(s.pattern(), ch);
        let all = piano::notes(&s.session);
        let lo = sel
            .iter()
            .filter_map(|&i| all.get(i).map(|n| n.position))
            .min()?;
        let hi = sel
            .iter()
            .filter_map(|&i| {
                all.get(i)
                    .map(|n| n.position + piano::shown_len(&s.session, n))
            })
            .max()?;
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
