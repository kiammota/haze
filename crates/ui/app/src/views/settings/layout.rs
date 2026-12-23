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
        Row::Text(text, dim) => {
            let lines = text_lines(text);
            let per = if *dim { 16.0 } else { 18.0 };
            lines as f32 * per + 4.0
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
        Row::ScanProgress => 22.0,
        Row::Table => plugin_table_h(),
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
        Row::ShortcutItem(_) => 29.0,
        Row::ShortcutRef(..) => 24.0,
    }
}

/// Conservative line count estimate for a `Row::Text` inside a `GW`-wide settings card (`GW - 24` px).
/// Keeps wrapped status lines from overflowing the card or colliding with following rows.
pub(super) fn text_lines(text: &str) -> usize {
    if text.is_empty() {
        return 1;
    }
    const MAX_CHARS_PER_LINE: usize = 84;
    let mut lines = 0usize;
    for raw in text.split('\n') {
        let mut col = 0usize;
        let mut line_started = false;
        for word in raw.split_whitespace() {
            let wlen = word.chars().count();
            if !line_started {
                lines += 1;
                col = wlen;
                line_started = true;
            } else if col + 1 + wlen <= MAX_CHARS_PER_LINE {
                col += 1 + wlen;
            } else {
                lines += 1;
                col = wlen;
            }
        }
        if !line_started {
            lines += 1;
        }
    }
    lines.clamp(1, 6)
}

pub(super) fn group_h(gr: &Group, open: bool) -> f32 {
    let head = if gr.title.is_empty() { 8.0 } else { 30.0 };
    if !open {
        return head;
    }
    head + gr.rows.iter().map(row_h).sum::<f32>() + 8.0
}

pub(super) fn group_open(st: &SettingsUi, gr: &Group) -> bool {
    !st.find.trim().is_empty() || !gr.fold || (!gr.closed ^ st.folded.contains(gr.title))
}

/// Total content height of the current page or filtered search results (for scrolling).
pub fn content_h(s: &State) -> f32 {
    let mut sum: f32 = matching_groups(s)
        .iter()
        .map(|(_, gr)| group_h(gr, group_open(&s.settings, gr)) + 8.0)
        .sum();
    if s.settings.feedback.is_some() {
        sum += 32.0;
    }
    sum + 18.0
}

/// Visible page height.
pub fn page_h(s: &State) -> f32 {
    let banner = if s.settings.feedback.is_some() { 28.0 } else { 0.0 };
    rect(s).h - TABS_B - 4.0 - banner
}

/// Vertical scroll offset placing `title`'s group at the top of the current Settings page.
pub fn scroll_to_group(s: &State, title: &str) -> f32 {
    let mut y = 0.0;
    for (_, gr) in matching_groups(s) {
        if gr.title == title {
            return y;
        }
        y += group_h(&gr, group_open(&s.settings, &gr)) + 8.0;
    }
    0.0
}
