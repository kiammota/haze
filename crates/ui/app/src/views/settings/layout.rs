// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Samrat Dutta
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub(super) fn row_h(r: &Row) -> f32 {
    match r {
        Row::Check(..) | Row::Check2(..) | Row::Off(..) => 21.0,
        Row::Combo(..) | Row::Value(..) | Row::ValueR(..) => 27.0,
        Row::Buttons(..) => 36.0,
        Row::Slider(..) | Row::Ppi => 28.0,
        Row::List(c, _, n) => (if c.iter().any(|c| !c.0.is_empty()) { 18.0 } else { 0.0 }) + 17.0 * *n as f32 + 10.0,
        Row::Text(_, dim) => {
            if *dim {
                16.0
            } else {
                20.0
            }
        }
        Row::Big(_) => 28.0,
        Row::Tiles(_, t, _) => t.len().div_ceil(TILES_PER_ROW) as f32 * TILE_PITCH_Y + 4.0,
        Row::ThemeKnobs => 140.0,
        Row::ThemeWarn => 36.0,
        Row::Gap(h) => *h,
        Row::Pair(a, b) => row_h(a).max(row_h(b)),
        Row::Dim(_, r) => row_h(r),
        Row::Folders(f) => 21.0 * f.len().max(1) as f32 + 10.0,
        Row::SearchFolders(n) => 18.0 + SF_ROW_H * *n as f32 + 10.0,
        Row::Prefer(_) => 27.0,
        Row::Table => 4.0 + 18.0 + TABLE_ROW_H * TABLE_ROWS as f32 + 4.0 + 34.0,
        Row::Edit(f, _) => {
            if f.multiline() {
                COMMENT_LINE_H * COMMENT_LINES as f32 + 12.0
            } else {
                28.0
            }
        }
        Row::InfoFooter(lines) => (lines.len() as f32 * FOOTER_LINE_H + 8.0).max(36.0),
        Row::DataFolder => crate::views::data_folder::FOLDER_ROW_H,
        Row::FactoryFolder => crate::views::factory_folder::ROW_H,
        Row::AsioLogo => ASIO_LOGO_H + 4.0,
        Row::Midi(m) => m.height(),
    }
}

pub(super) fn group_h(gr: &Group, open: bool) -> f32 {
    let head = if gr.title.is_empty() { 8.0 } else { 30.0 };
    if !open {
        return head;
    }
    head + gr.rows.iter().map(row_h).sum::<f32>() + 8.0
}

pub(super) fn group_open(st: &SettingsUi, gr: &Group) -> bool {
    !gr.fold || (!gr.closed ^ st.folded.contains(gr.title))
}

/// Total content height of the current page (for scrolling).
pub fn content_h(s: &State) -> f32 {
    page(s.settings.tab, s).iter().map(|gr| group_h(gr, group_open(&s.settings, gr)) + 6.0).sum::<f32>() + 16.0
}

/// Visible page height.
pub fn page_h(s: &State) -> f32 {
    rect(s).h - TABS_B - 4.0
}
