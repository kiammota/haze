// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Width threshold below which two-column rows (`Check2`, `Pair`) stack vertically instead of crowding.
pub(super) const STACK_THRESHOLD: f32 = 430.0;

/// Keep the colour and its frequency together on narrower settings cards.
pub(super) fn wave_columns(gw: f32) -> usize {
    if gw >= 360.0 { 3 } else { 2 }
}

pub(super) fn button_rows(bs: &[(&'static str, f32)], gw: f32) -> usize {
    let avail = (gw - 24.0).max(120.0);
    let mut rows = 1usize;
    let mut x = 0.0_f32;
    for &(_, w) in bs {
        let bw = w.min(avail);
        if x > 0.0 && x + bw > avail + 0.5 {
            rows += 1;
            x = 0.0;
        }
        x += bw + 8.0;
    }
    rows
}

pub(super) fn row_h(r: &Row, gw: f32) -> f32 {
    match r {
        Row::Check(..) | Row::Off(..) => 21.0,
        Row::Check2(..) => {
            if gw < STACK_THRESHOLD {
                42.0
            } else {
                21.0
            }
        }
        Row::Combo(..) | Row::Value(..) | Row::ValueR(..) => 27.0,
        Row::Buttons(bs) => button_rows(bs, gw) as f32 * 34.0 + 2.0,
        Row::Slider(..) | Row::Ppi => 28.0,
        Row::List(c, _, n) => {
            (if c.iter().any(|c| !c.0.is_empty()) {
                18.0
            } else {
                0.0
            }) + 17.0 * *n as f32
                + 10.0
        }
        Row::Text(text, dim) => {
            let lines = text_lines(text, gw);
            let per = if *dim { 16.0 } else { 18.0 };
            lines as f32 * per + 4.0
        }
        Row::Big(_) => 28.0,
        Row::Tiles(_, t, _) => t.len().div_ceil(tiles_per_row(gw)) as f32 * TILE_PITCH_Y + 4.0,
        Row::ThemeKnobs => 140.0,
        Row::WaveGradient => 58.0 + 28.0 * 6usize.div_ceil(wave_columns(gw)) as f32,
        Row::WaveBands => 76.0,
        Row::ThemeWarn => 36.0,
        Row::Gap(h) => *h,
        Row::Pair(a, b) => {
            if gw < STACK_THRESHOLD {
                row_h(a, gw) + row_h(b, gw)
            } else {
                row_h(a, gw * 0.5).max(row_h(b, gw * 0.5))
            }
        }
        Row::Dim(_, r) => row_h(r, gw),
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
        Row::Binding(..) => 29.0,
        Row::BindingConflict => 36.0,
        Row::MotionTuning => {
            let per_row = if gw < 450.0 { 46.0 } else { 28.0 };
            24.0 + crate::motion::TUNING_PARAMS.len() as f32 * per_row + 8.0
        }
    }
}

/// Conservative line count estimate for a `Row::Text` inside a `gw`-wide settings card (`gw - 24` px).
/// Keeps wrapped status lines from overflowing the card or colliding with following rows at any window width.
pub(super) fn text_lines(text: &str, gw: f32) -> usize {
    if text.is_empty() {
        return 1;
    }
    let max_chars = (((gw - 24.0).max(120.0)) / 6.9).floor() as usize;
    let max_chars = max_chars.max(18);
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
            } else if col + 1 + wlen <= max_chars {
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
    lines.clamp(1, 8)
}

pub(super) fn group_h(gr: &Group, open: bool, gw: f32) -> f32 {
    let head = if gr.title.is_empty() { 8.0 } else { 30.0 };
    if !open {
        return head;
    }
    head + gr.rows.iter().map(|r| row_h(r, gw)).sum::<f32>() + 8.0
}

pub(super) fn group_open(st: &SettingsUi, gr: &Group) -> bool {
    !st.find.trim().is_empty() || !gr.fold || (!gr.closed ^ st.folded.contains(gr.title))
}

/// Total content height of the current page or filtered search results (for scrolling).
pub fn content_h(s: &State) -> f32 {
    let (_, gw) = card_geom(rect(s));
    let mut sum: f32 = matching_groups(s)
        .iter()
        .map(|(_, gr)| group_h(gr, group_open(&s.settings, gr), gw) + 8.0)
        .sum();
    if s.settings.feedback.is_some() {
        sum += 32.0;
    }
    sum + 18.0
}

/// Visible page height.
pub fn page_h(s: &State) -> f32 {
    let banner = if s.settings.feedback.is_some() {
        28.0
    } else {
        0.0
    };
    rect(s).h - TABS_B - 4.0 - banner
}

/// Vertical scroll offset placing `title`'s group at the top of the current Settings page.
pub fn scroll_to_group(s: &State, title: &str) -> f32 {
    let (_, gw) = card_geom(rect(s));
    let mut y = 0.0;
    for (_, gr) in matching_groups(s) {
        if gr.title == title {
            return y;
        }
        y += group_h(&gr, group_open(&s.settings, &gr), gw) + 8.0;
    }
    0.0
}
