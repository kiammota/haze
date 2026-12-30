// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// A check showing `on`; one that is not `enabled` (not in `LIVE`) is greyed out.
pub(super) fn check(ui: &mut Ui, key: &'static str, on: bool, x: f32, cy: f32, enabled: bool) {
    // A check declared in `crate::prefs` shows its state (the row's is its default).
    let on = crate::prefs::find_check(key).map_or(on, crate::prefs::check);
    let t = ui.t;
    let tw = ui.c.text_width(Font::new(13), key);
    let hr = Rect::new(x - 8.0, cy - 9.0, tw + 26.0, 18.0);
    let hint = if key == crate::prefs::SOLO_KEEPS_ROUTING.label {
        crate::prefs::SOLO_KEEPS_ROUTING_HINT
    } else {
        ""
    };
    let hov = enabled && ui.hit(hr, Action::Settings(SAct::Check(key)), hint);
    if !enabled {
        ui.off(hr, key);
    }
    led(ui, x, cy, on, hov);
    let col = if hov { t.glyph } else { t.text };
    let lh = ui.c.line_height(Font::new(13));
    ui.c.text(Font::new(13), x + 11.0, (cy - lh / 2.0).round(), col, key);
    if !enabled {
        grey(ui, hr);
    }
}

/// A declared check that can't be changed now, for a reason other than "not available yet": it shows its state
/// greyed out, and its hit only shows `hint` (a click and the wheel act as on the page's body).
pub(super) fn check_greyed(ui: &mut Ui, key: &'static str, x: f32, cy: f32, hint: &'static str) {
    let on = crate::prefs::find_check(key).is_some_and(crate::prefs::check);
    let t = ui.t;
    let tw = ui.c.text_width(Font::new(13), key);
    let hr = Rect::new(x - 8.0, cy - 9.0, tw + 26.0, 18.0);
    ui.hit(hr, Action::Settings(SAct::Body), hint);
    led(ui, x, cy, on, false);
    let lh = ui.c.line_height(Font::new(13));
    ui.c.text(
        Font::new(13),
        x + 11.0,
        (cy - lh / 2.0).round(),
        t.text,
        key,
    );
    grey(ui, hr);
}

/// Whether General ▸ Display's Thick lines (`crate::prefs::THICK_LINES`) can be changed on a canvas at `scale` (the
/// effective UI scale): from 200 % (spec: ui/settings-choices.md "Display: PPI ruler, Force refreshes, Thick lines,
/// High visibility (2026-10-16)").
pub fn thick_lines_live(scale: f32) -> bool {
    (scale * 100.0).round() >= 200.0
}

/// The check mark itself at (x, cy).
pub(in crate::views) fn led(ui: &mut Ui, x: f32, cy: f32, on: bool, hov: bool) {
    ui::kit::led_switch(
        ui.c,
        ui.t,
        x,
        cy,
        6.5,
        theme::design::LedPalette::SETTINGS,
        ui::kit::State::new(hov, false, on),
    );
}

/// Greys out what was just drawn in `r` on a group body using the exact card surface colour
/// so disabled controls blend seamlessly without dark mismatched boxes.
pub(in crate::views) fn grey(ui: &mut Ui, r: Rect) {
    let bg = ui.t.sunken.mix(ui.t.window_body, 0.55);
    ui.veil(r, bg);
}

/// An Info text box: the project's text, or the text being typed with its caret or selection. A one-line box scrolls
/// sideways to keep the caret in view; Comments wraps its lines at the box's width and, while edited, scrolls to the
/// caret's line.
pub(super) fn info_box(ui: &mut Ui, s: &State, field: InfoField, b: Rect) {
    let t = ui.t;
    let f = LABEL;
    let lh = ui.c.line_height(f);
    let edit = s
        .settings
        .info_edit
        .as_ref()
        .filter(|e| e.field == field)
        .map(|e| &e.text);
    let hint = match (edit.is_some(), field.multiline()) {
        (false, _) => field.hint(),
        (true, false) => "Enter accepts, Esc cancels",
        (true, true) => "Enter starts a new line; a click elsewhere accepts, Esc cancels",
    };
    let hov = ui.hit(b, Action::Settings(SAct::Info(field)), hint);
    let well = if edit.is_some() {
        t.s(0x141516)
    } else if hov {
        t.s(0x1d1f21)
    } else {
        t.s(0x191b1c)
    };
    kit::sunken(ui.c, t, b, well);
    let shown = field.get(&s.session.project.info).as_deref().unwrap_or("");
    let (text, caret, all) = match edit {
        Some(e) => (e.text.as_str(), Some(e.caret), e.all && !e.text.is_empty()),
        None => (shown, None, false),
    };
    let sel = t.a(0x2d5a8c);
    let inner = Rect::new(b.x + 6.0, b.y + 3.0, b.w - 12.0, b.h - 6.0);
    ui.c.push_clip(inner);
    if !field.multiline() {
        let caret_x = caret.map_or(0.0, |c| ui.c.text_width(f, &text[..byte_at(text, c)]));
        let x = inner.x - (caret_x - (inner.w - 2.0)).max(0.0);
        let y = (b.cy() - lh / 2.0).round();
        if all {
            let w = ui.c.text_width(f, text);
            ui.c.fill_rect(Rect::new(x - 1.0, y, w + 2.0, lh), sel);
        }
        ui.c.text(f, x, y, t.text, text);
        if caret.is_some() && !all {
            ui.c.fill_rect(Rect::new((x + caret_x).round(), y, 1.0, lh), t.text);
        }
    } else {
        let lines = wrap(ui, f, text, inner.w - 2.0);
        // The caret's line: the last one starting at or before it.
        let at = caret.map(|c| {
            lines
                .iter()
                .rposition(|&(start, _)| start <= c)
                .unwrap_or(0)
        });
        let top = at.map_or(0, |l| (l + 1).saturating_sub(COMMENT_LINES));
        for (i, &(start, n)) in lines.iter().enumerate().skip(top).take(COMMENT_LINES) {
            let y = inner.y
                + 1.0
                + (i - top) as f32 * COMMENT_LINE_H
                + ((COMMENT_LINE_H - lh) / 2.0).round();
            let line = &text[byte_at(text, start)..byte_at(text, start + n)];
            if all {
                let w = ui.c.text_width(f, line);
                ui.c.fill_rect(Rect::new(inner.x - 1.0, y, w + 2.0, lh), sel);
            }
            ui.c.text(f, inner.x, y, t.text, line);
            if let (Some(c), Some(l)) = (caret, at)
                && l == i
                && !all
            {
                let cx =
                    ui.c.text_width(f, &text[byte_at(text, start)..byte_at(text, c)]);
                ui.c.fill_rect(Rect::new((inner.x + cx).round(), y, 1.0, lh), t.text);
            }
        }
    }
    ui.c.pop_clip();
}

/// Byte offset of character `i` in `s` (its length past the end).
fn byte_at(s: &str, i: usize) -> usize {
    s.char_indices().nth(i).map_or(s.len(), |(b, _)| b)
}

/// The lines `text` shows in `w` px: (first character, characters) of each, in characters. A line longer than `w`
/// breaks after its last space that fits, else where it is full; the line break itself belongs to no line.
pub fn wrap(ui: &mut Ui, f: Font, text: &str, w: f32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut base = 0;
    for para in text.split('\n') {
        let chars: Vec<char> = para.chars().collect();
        let mut start = 0;
        loop {
            let (mut x, mut end, mut space) = (0.0, start, None);
            while end < chars.len() {
                let cw = ui.c.text_width(f, chars[end].encode_utf8(&mut [0; 4]));
                if x + cw > w && end > start {
                    break;
                }
                x += cw;
                end += 1;
                if chars[end - 1] == ' ' {
                    space = Some(end);
                }
            }
            if end < chars.len() {
                end = space.unwrap_or(end);
            }
            out.push((base + start, end - start));
            if end >= chars.len() {
                break;
            }
            start = end;
        }
        base += chars.len() + 1;
    }
    out
}

/// A list frame (lists, the folder list, the plugin table).
fn list_frame(ui: &mut Ui, b: Rect) {
    let t = ui.t;
    ui.c.fill_rect(b, t.s(0x161819));
    ui.c.fill_rect(b.inset(1.0), t.s(0x222527));
}

/// Browser extra search folders: a row's height, where its Folder and Browser name columns start (from the list's
/// left).
const SF_FOLDER_X: f32 = 30.0;
const SF_NAME_X: f32 = 440.0;

/// File ▸ Browser extra search folders (`crate::search_folders`; spec: ui/settings-choices.md "Browser extra search
/// folders"): the Folder and Browser name columns with a folder button at the left of each row, the filled rows first,
/// then empty ones. The cell being typed into shows its text with its caret or selection.
pub(super) fn search_folders(ui: &mut Ui, s: &State, b: Rect) {
    use crate::search_folders::{rows, shown_rows, Col};
    let t = ui.t;
    list_frame(ui, b);
    let f = Font::new(13);
    for (c, cx) in [("Folder", SF_FOLDER_X), ("Browser name", SF_NAME_X)] {
        ui.c.text(f, b.x + 6.0 + cx, b.y + 2.0, t.text_dim, c);
    }
    let filled = rows(s);
    let edit = s.settings.folder_edit.as_ref();
    for i in 0..shown_rows(s) {
        let rr = Rect::new(
            b.x + 2.0,
            b.y + 20.0 + i as f32 * SF_ROW_H,
            b.w - 4.0,
            SF_ROW_H,
        );
        if i % 2 == 1 {
            ui.c.fill_rect(rr, t.s(0x26292b));
        }
        let pick = Rect::new(rr.x + 4.0, rr.y, 22.0, rr.h);
        let hint = if i < filled.len() {
            "Choose another folder for this row"
        } else {
            "Add a folder to the browser"
        };
        let hov = ui.hit(pick, Action::Settings(SAct::FolderPick(i)), hint);
        let icon = Rect::new(pick.x + 4.0, pick.y + 2.0, 13.0, 13.0);
        crate::icons::draw(
            ui.c,
            crate::icons::Icon::Folder,
            icon,
            if hov { t.glyph } else { t.text_dim },
        );
        let Some((path, name)) = filled.get(i) else {
            continue;
        };
        let cells = [
            (
                Col::Folder,
                Rect::span(
                    rr.x + SF_FOLDER_X,
                    rr.x + SF_NAME_X - 6.0,
                    rr.y,
                    rr.bottom(),
                ),
                path,
                "The folder: click, type another one or empty it (removes it from the browser), Enter",
            ),
            (
                Col::Name,
                Rect::span(rr.x + SF_NAME_X, rr.right(), rr.y, rr.bottom()),
                name,
                "Its name in the browser (empty: the folder's name): click, type, Enter",
            ),
        ];
        for (col, cr, text, hint) in cells {
            let typing = edit.filter(|e| e.row == i && e.col == col).map(|e| &e.text);
            let hov = ui.hit(
                cr,
                Action::Settings(SAct::FolderCell(i, col)),
                if typing.is_some() {
                    "Enter accepts, Esc cancels"
                } else {
                    hint
                },
            );
            cell_text(ui, cr, text, typing, hov);
        }
    }
}

/// A list cell's text, or the text being typed into it: a darker well, the text scrolled sideways to keep the caret in
/// view, the caret or the selection.
fn cell_text(ui: &mut Ui, r: Rect, text: &str, typing: Option<&crate::dialog::Field>, hov: bool) {
    let t = ui.t;
    let f = Font::new(13);
    let lh = ui.c.line_height(f);
    let y = (r.cy() - lh / 2.0).round();
    let inner = Rect::new(r.x + 4.0, r.y, r.w - 8.0, r.h);
    let Some(e) = typing else {
        ui.c.text_clip(
            f,
            inner.x,
            y,
            inner.w,
            if hov { t.glyph } else { t.text },
            text,
        );
        return;
    };
    ui.c.fill_rect(r, t.s(0x141516));
    let sel = t.a(0x2d5a8c);
    ui.c.push_clip(inner);
    let caret_x = ui.c.text_width(f, e.before_caret());
    let x = inner.x - (caret_x - (inner.w - 2.0)).max(0.0);
    let all = e.all && !e.text.is_empty();
    if all {
        let w = ui.c.text_width(f, &e.text);
        ui.c.fill_rect(Rect::new(x - 1.0, y, w + 2.0, lh), sel);
    }
    ui.c.text(f, x, y, t.text, &e.text);
    if !all {
        ui.c.fill_rect(Rect::new((x + caret_x).round(), y, 1.0, lh), t.text);
    }
    ui.c.pop_clip();
}

/// Search folders (spec: ui/plugin-manager.md §2): a check, the path, the tag; added folders end with a remove button.
pub(super) fn folders(ui: &mut Ui, list: &[(String, &'static str, bool, bool)], b: Rect) {
    let t = ui.t;
    list_frame(ui, b);
    let f = Font::new(13);
    let lh = ui.c.line_height(f);
    if list.is_empty() {
        ui.c.text(
            f,
            b.x + 8.0,
            (b.y + 2.0 + 10.5 - lh / 2.0).round(),
            t.text_dim,
            "(no folders)",
        );
    }
    for (i, (path, tag, on, added)) in list.iter().enumerate() {
        let rr = Rect::new(b.x + 2.0, b.y + 2.0 + i as f32 * 21.0, b.w - 4.0, 21.0);
        if i % 2 == 1 {
            ui.c.fill_rect(rr, t.s(0x26292b));
        }
        let ty = (rr.cy() - lh / 2.0).round();
        let right = if *added {
            rr.right() - 26.0
        } else {
            rr.right() - 8.0
        };
        let tag_w = ui.c.text_width(f, tag);
        let hr = Rect::span(rr.x, right - tag_w - 8.0, rr.y, rr.bottom());
        let hov = ui.hit(
            hr,
            Action::Settings(SAct::Plug(Plug::Folder(i))),
            if *on {
                "Searched: click to skip this folder"
            } else {
                "Skipped: click to search this folder"
            },
        );
        led(ui, rr.x + 12.0, rr.cy(), *on, hov);
        let col = if !*on {
            t.text_dim
        } else if hov {
            t.glyph
        } else {
            t.text
        };
        ui.c.text_clip(f, rr.x + 26.0, ty, hr.right() - rr.x - 30.0, col, path);
        ui.c.text_right(f, right, ty, t.text_dim, tag);
        if *added {
            let xr = Rect::new(rr.right() - 21.0, rr.y + 2.0, 17.0, 17.0);
            let hov = ui.hit(
                xr,
                Action::Settings(SAct::Plug(Plug::Remove(i))),
                "Remove this folder",
            );
            ui.c.icon(
                &ui::tabler::X,
                xr.inset(2.0),
                if hov { t.glyph } else { t.text_dim },
            );
        }
    }
}

/// The preferred format switch (spec: ui/plugin-manager.md §3): VST3, CLAP, VST2.
pub(super) fn prefer(ui: &mut Ui, cur: Prefer, x0: f32, y: f32, ty: f32) {
    let t = ui.t;
    let f = LABEL;
    let lw = ui.c.text(f, x0, ty, t.text, "Preferred format");
    let mut x = x0 + lw + 12.0;
    for p in [Prefer::Vst3, Prefer::Clap, Prefer::Vst2] {
        let b = Rect::new(x, y + 3.0, 54.0, 21.0);
        let on = p == cur;
        let hov = ui.hit(
            b,
            Action::Settings(SAct::Plug(Plug::Prefer(p))),
            "Listed when a plugin is found in several formats",
        );
        let ink = if on {
            kit::bordered(ui.c, b, 2.0, t.s(0x161819), t.h(0xf09672));
            t.s(0x1c1e21)
        } else {
            kit::bordered(
                ui.c,
                b,
                2.0,
                t.s(0x161819),
                kit::face(t.s(0x212425), kit::State::hover(hov)),
            );
            if hov { t.glyph } else { t.text }
        };
        ui.c.text_center(Font::new(13), b, ink, p.label());
        x += 58.0;
    }
}

/// A filled star (favourite).
const STAR_ON: ui::tabler::TablerIcon = ui::tabler::TablerIcon {
    filled: true,
    d: ui::tabler::STAR.d,
};

/// The plugin table (spec: ui/plugin-manager.md §2): filter pills, sortable columns, ★ / Show toggles, Find box,
/// and selected-plugin Inspector card.
pub(super) fn table(ui: &mut Ui, s: &State, area: Rect) {
    let t = ui.t;
    let d = &s.plugdb;
    let f = Font::new(13);
    let small = Font::new(11);
    let lh = ui.c.line_height(f);
    let slh = ui.c.line_height(small);

    // Filter pills strip along the top edge.
    let mut px = area.x;
    for flt in db::Filter::ALL {
        let count = d.filter_count(flt);
        let label = if flt == db::Filter::All || count > 0 {
            format!("{} ({count})", flt.label())
        } else {
            flt.label().to_string()
        };
        let pw = (ui.c.text_width(small, &label) + 12.0).min(116.0);
        if px + pw > area.right() {
            break;
        }
        let pr = Rect::new(px, area.y + 1.0, pw, 22.0);
        let active = d.filter == flt;
        let hov = ui.hit(
            pr,
            Action::Settings(SAct::Plug(Plug::Filter(flt))),
            format!("Filter: {}", flt.label()),
        );
        let pill_fade = s.motion.borrow_mut().hover_timed(
            crate::motion::key(("plug_flt", flt as usize)),
            hov || active,
            pr,
            (0.07, 0.14),
        );
        let (bg, fg, border) = if active {
            (
                t.sunken_dark
                    .mix(t.accent.with_alpha(52), pill_fade.max(0.4)),
                t.glyph,
                t.window_border.mix(t.accent, pill_fade.max(0.4)),
            )
        } else {
            (
                t.sunken_dark.mix(t.s(0x2a2e31), pill_fade),
                t.text_dim.mix(t.glyph, pill_fade),
                t.window_border.mix(t.window_body, 0.5 * (1.0 - pill_fade)),
            )
        };
        ui.c.fill_rrect(pr, 4.0, bg);
        ui.c.stroke_rrect(pr, 4.0, 1.0, border);
        ui.c.text_clip(
            small,
            pr.x + 6.0,
            (pr.cy() - slh / 2.0).round(),
            pr.w - 12.0,
            fg,
            &label,
        );
        px += pw + 4.0;
    }

    let b = Rect::new(
        area.x,
        area.y + 30.0,
        area.w,
        4.0 + 18.0 + TABLE_ROW_H * TABLE_ROWS as f32 + 2.0,
    );
    list_frame(ui, b);
    ui.hit(b, Action::Settings(SAct::Plug(Plug::Table)), "");
    let x0 = b.x + 2.0;
    // Column titles.
    let hy = b.y + 2.0;
    for (col, &(cx, cw)) in Col::ALL.iter().zip(&COLS) {
        let hr = Rect::new(x0 + cx, hy, cw, 18.0);
        let hov = ui.hit(
            hr,
            Action::Settings(SAct::Plug(Plug::Sort(*col))),
            "Sort by this column",
        );
        let tw = ui.c.text(
            f,
            hr.x + 4.0,
            (hr.cy() - lh / 2.0).round(),
            if hov { t.glyph } else { t.text_dim },
            col.title(),
        );
        if d.sort.0 == *col {
            kit::chevron(
                ui.c,
                hr.x + 4.0 + tw + 6.0,
                hr.cy(),
                3.0,
                if d.sort.1 { Dir::Up } else { Dir::Down },
                t.text_dim,
            );
        }
    }
    ui.c.fill_rect(
        Rect::new(b.x + 1.0, hy + 18.0, b.w - 2.0, 1.0),
        t.s(0x161819),
    );
    // Rows.
    let ry0 = hy + 19.0;
    let n = d.rows.len();
    let scroll = n > TABLE_ROWS;
    let rw = b.w - 4.0 - if scroll { 10.0 } else { 0.0 };
    if n == 0 {
        let msg = if d.find.is_empty() && d.filter == db::Filter::All {
            "(no plugins)"
        } else {
            "(no plugin matches)"
        };
        ui.c.text(f, x0 + 8.0, ry0 + 1.0, t.text_dim, msg);
    }
    let pq = (!d.find.trim().is_empty()).then(|| crate::fuzzy::PreparedQuery::new(&d.find));
    for (vi, row) in d.rows.iter().enumerate().skip(d.top).take(TABLE_ROWS) {
        let rr = Rect::new(x0, ry0 + (vi - d.top) as f32 * TABLE_ROW_H, rw, TABLE_ROW_H);
        let selected = d.selected == Some(vi);
        let row_hov = ui.hit(
            rr,
            Action::Settings(SAct::Plug(Plug::Row(vi))),
            match (row.path.is_empty(), row.note.is_empty()) {
                (false, false) => format!("{}: {}", row.path, row.note),
                (false, true) => row.path.clone(),
                (true, false) => row.note.clone(),
                (true, true) => String::new(),
            },
        );
        let rfade = s.motion.borrow_mut().hover_timed(
            crate::motion::key(("plug_row_hov", vi)),
            row_hov && !selected,
            rr,
            (0.06, 0.13),
        );
        if selected {
            ui.c.fill_rect(rr, t.accent.with_alpha(44));
            ui.c.fill_rect(Rect::new(rr.x, rr.y, 2.0, rr.h), t.accent);
        } else {
            if (vi - d.top) % 2 == 1 {
                ui.c.fill_rect(rr, t.s(0x26292b));
            }
            if rfade > 0.01 {
                ui.c.fill_rect(rr, t.window_border.with_alpha((34.0 * rfade).round() as u8));
            }
        }
        let ty = (rr.cy() - lh / 2.0).round();
        if row.toggles {
            let sr = Rect::new(x0 + COLS[0].0, rr.y, COLS[0].1, rr.h);
            let hov = ui.hit(
                sr,
                Action::Settings(SAct::Plug(Plug::Star(vi))),
                if row.favorite {
                    "Favourite: listed first in the plugin menus"
                } else {
                    "Star: list it first in the plugin menus"
                },
            );
            let ir = Rect::new(sr.cx() - 6.5, sr.cy() - 6.5, 13.0, 13.0);
            if row.favorite {
                ui.c.icon(&STAR_ON, ir, t.h(0xfdc13d));
            } else {
                ui.c.icon(
                    &ui::tabler::STAR,
                    ir,
                    if hov { t.glyph } else { t.s(0x58595a) },
                );
            }
            let shr = Rect::new(x0 + COLS[1].0, rr.y, COLS[1].1, rr.h);
            let hov = ui.hit(
                shr,
                Action::Settings(SAct::Plug(Plug::Show(vi))),
                if row.shown {
                    "Listed in the plugin menus: click to hide"
                } else {
                    "Hidden from the plugin menus: click to list"
                },
            );
            led(ui, shr.cx(), shr.cy(), row.shown, hov);
        }
        let col = if selected {
            t.glyph
        } else if row.dim || !row.shown {
            t.text_dim
        } else {
            t.text
        };
        let failed = row.quarantined
            || (!row.toggles
                && !row.status.is_empty()
                && row.status != "ok"
                && row.status != db::Status::Unsupported.text());
        let warn = row.missing || (row.duplicate && !row.dim);
        let status_col = if failed {
            t.h(0xe8502a)
        } else if warn {
            t.h(0xf0b240)
        } else {
            col
        };
        let (name_hi, vendor_hi) = pq.as_ref().map_or_else(
            || (Vec::new(), Vec::new()),
            |q| db::match_row_indices(q, row),
        );
        let cells: [(&str, Color, &[usize]); 6] = [
            (&row.name, col, &name_hi),
            (row.format, col, &[]),
            (row.kind, col, &[]),
            (&row.vendor, col, &vendor_hi),
            (&row.status, status_col, &[]),
            (&row.file, col, &[]),
        ];
        for (k, (text, c, hi)) in cells.iter().enumerate() {
            let (cx, cw) = COLS[k + 2];
            let w = (cw - 8.0).min(rr.right() - (x0 + cx) - 6.0);
            crate::views::draw_highlighted_text(
                ui.c,
                f,
                x0 + cx + 4.0,
                ty,
                w,
                *c,
                t.accent,
                text,
                hi,
            );
        }
    }
    if scroll {
        let track = Rect::new(
            b.right() - 10.0,
            ry0 + 2.0,
            7.0,
            TABLE_ROW_H * TABLE_ROWS as f32 - 4.0,
        );
        crate::views::scrollbar(
            ui,
            track,
            true,
            d.top as f32 * TABLE_ROW_H,
            TABLE_ROW_H * TABLE_ROWS as f32,
            n as f32 * TABLE_ROW_H,
            crate::app::Scroll::PlugTable,
        );
    }
    // Count and Find box.
    let fy = b.bottom() + 6.0;
    let all = d.all_rows.len();
    let count = if n == all {
        format!("{n} plugins")
    } else {
        format!("{n} of {all} plugins")
    };
    ui.c.text(
        f,
        b.x + 4.0,
        (fy + 11.0 - lh / 2.0).round(),
        t.text_dim,
        &count,
    );
    crate::line_edit::SearchInput {
        rect: Rect::new(b.right() - 220.0, fy - 2.0, 220.0, 26.0),
        text: &d.find,
        cursor: s.plugdb_find_cursor,
        anchor: s.plugdb_find_anchor,
        focused: d.finding,
        placeholder: "Search plugins...",
        action: Action::Settings(SAct::Plug(Plug::Find)),
        clear_action: Action::Settings(SAct::Plug(Plug::ClearFind)),
        hint: "Search plugins by name, vendor or file".into(),
        view: &s.plugdb_find_view,
    }
    .paint(ui);

    // Selected-plugin Inspector card.
    let card = Rect::new(area.x, fy + 28.0, area.w, 112.0);
    ui.c.fill_rrect(card, 5.0, t.sunken_dark);
    ui.c.stroke_rrect(card, 5.0, 1.0, t.window_border.mix(t.window_body, 0.45));
    let Some(row) = d.selected_row() else {
        ui.c.text_center(
            Font::new(12),
            card,
            t.text_dim,
            "Select a plugin row above to inspect architecture, isolation mode, diagnostics & actions.",
        );
        return;
    };

    let ix = card.x + 10.0;
    let iw = card.w - 20.0;
    let mut y = card.y + 8.0;
    ui.c.text_clip(Font::new(13).bold(), ix, y, iw - 210.0, t.text, &row.name);
    let badge = if row.path.is_empty() {
        "Built-in"
    } else if row.managed {
        "Managed by Haze"
    } else {
        "External"
    };
    let origin = format!("{} • {} • {}", row.format, row.kind, badge);
    ui.c.text_right(
        Font::new(11),
        card.right() - 10.0,
        y + 1.0,
        t.accent,
        &origin,
    );

    y += 19.0;
    let ver = if row.version.is_empty() {
        "-"
    } else {
        &row.version
    };
    let vendor = if row.vendor.is_empty() {
        "-"
    } else {
        &row.vendor
    };
    let arch = if row.arch.is_empty() {
        "unknown"
    } else {
        &row.arch
    };
    let meta = format!(
        "Vendor: {vendor}   •   Version: {ver}   •   Arch: {arch}   •   Isolation: {}",
        row.isolation
    );
    ui.c.text_clip(Font::new(12), ix, y, iw, t.text_dim, &meta);

    y += 17.0;
    let path_line = if row.path.is_empty() {
        "Path: Built-in Haze module".to_string()
    } else {
        format!("Path: {}", row.path)
    };
    ui.c.text_clip(Font::new(12), ix, y, iw, t.text_dim, &path_line);

    y += 17.0;
    let diag = if row.note.is_empty() {
        format!("Status: {}", row.status)
    } else {
        format!("Status: {} — {}", row.status, row.note)
    };
    let bad =
        row.quarantined || row.missing || row.incompatible || (!row.toggles && row.status != "ok");
    ui.c.text_clip(
        Font::new(12),
        ix,
        y,
        iw,
        if bad { t.h(0xf0b240) } else { t.text_dim },
        &diag,
    );

    let by = card.bottom() - 28.0;
    if row.path.is_empty() {
        ui.c.text_clip(
            Font::new(11),
            ix,
            by + 4.0,
            iw,
            t.text_dim,
            "Built-in Haze plugin — loaded directly and always available.",
        );
        return;
    }

    let mut bx = ix;
    let btns: [(&str, f32, Plug, &str); 3] = [
        (
            "Rescan",
            74.0,
            Plug::RescanOne,
            "Rescan this plugin file in the isolated scanner",
        ),
        (
            if row.quarantined {
                "Restore"
            } else {
                "Quarantine"
            },
            86.0,
            Plug::ToggleQuarantine,
            if row.quarantined {
                "Remove from quarantine and allow loading in menus"
            } else {
                "Quarantine this plugin to skip scanning and exclude it from menus"
            },
        ),
        (
            if row.managed { "Uninstall" } else { "Remove" },
            84.0,
            Plug::RemoveSelected,
            if row.managed {
                "Delete Haze-managed plugin files from Haze's plugin folder"
            } else {
                "Remove from Haze's plugin database without deleting the external file on disk"
            },
        ),
    ];
    for (label, bw, act, hint) in btns {
        let r = Rect::new(bx, by, bw, 22.0);
        let hov = ui.hit(r, Action::Settings(SAct::Plug(act)), hint);
        if t.style.borderless {
            ui.c.fill_rrect(r, 3.0, kit::face(t.s(0x313438), kit::State::hover(hov)));
        } else {
            kit::bordered(
                ui.c,
                r,
                2.0,
                t.s(0x4d545a),
                kit::face(t.s(0x2a2d30), kit::State::hover(hov)),
            );
        }
        ui.c.text_center(Font::new(12), r, if hov { t.glyph } else { t.text }, label);
        bx += bw + 8.0;
    }
}

/// General ▸ Display's PPI ruler from `x` (the page's left margin), centred a little above `cy` (spec:
/// ui/settings-choices.md "Display: PPI ruler, Force refreshes, Thick lines, High visibility (2026-10-16)"): a dark
/// track as long as 400 device pixels with ticks under it every 100, filled from its left end N device pixels long
/// (+1 for the rounded end), grey at rest and orange (Lemon: the accent) while the mouse is over the bar or drags it.
pub(super) fn ppi_ruler(ui: &mut Ui, s: &State, x: f32, cy: f32) {
    let t = ui.t;
    // Logical px per device px.
    let px = 1.0 / ui.c.scale.max(0.01);
    let n = crate::ppi::ppi(s.display_scale);
    let track = Rect::new(x, cy - 6.0, f32::from(crate::ppi::MAX) * px, 6.0);
    let a = Action::Settings(SAct::Ppi);
    let hit = Rect::new(track.x - 4.0, track.y - 4.0, track.w + 8.0, 18.0);
    let hov = ui.hit(hit, a.clone(), "Display PPI: drag, or turn the mouse wheel");
    let active = hov || ui.held(&a);
    ui.c.fill_rrect(track, 3.0, t.s(0x161819));
    for i in 1..=4 {
        let tx = x + 100.0 * i as f32 * px;
        ui.c.fill_rect(
            Rect::new(tx - px, track.bottom() + 2.0, px, 4.0),
            t.text_dim,
        );
    }
    let col = if active {
        t.h(0xffbc40)
    } else {
        t.tx(0xb9bfc3)
    };
    ui.c.fill_rrect(
        Rect::new(x, track.y, f32::from(n + 1) * px, track.h),
        3.0,
        col,
    );
}

/// A slider's track `tr` filled up to `v` (0..=1) and its handle there, centred on `cy`.
pub(super) fn slider_track(ui: &mut Ui, tr: Rect, cy: f32, v: f32) {
    let t = ui.t;
    ui.c.fill_rect(tr, t.s(0x161819));
    ui.c.fill_rect(Rect::new(tr.x, tr.y, tr.w * v, tr.h), t.h(0xc8312e));
    let hx = tr.x + tr.w * v;
    ui.c.fill_circle(hx, cy, 8.0, t.s(0x111213));
    ui.c.fill_circle(hx, cy, 7.0, t.s(0x4a4d50));
    ui.c.fill_rect(Rect::new(hx - 0.5, cy - 6.0, 1.0, 5.0), t.s(0x1a1b1c));
}

pub(in crate::views) fn value_red(ui: &mut Ui, b: Rect, v: &str) {
    let t = ui.t;
    kit::bordered(ui.c, b, 3.0, t.h(0x5a2229), t.h(0x863c44));
    ui.c.text_center(Font::new(15), b, t.tx(0xf2e4e6), v);
}
