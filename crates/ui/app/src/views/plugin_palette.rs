// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The plugin palette & full-workspace FL-style Plugin Picker ("View All"):
//! modular header, search bar, kind/sort pills, virtualized compact list or multi-column card grid,
//! clickable favorite stars, and footer with `Total: N`, Scan, Manage, View All/Compact, and Plugin library.
// spec: ui/plugin-menu.md §6 (Lemon: ui/lemon-design.md §3, §9)

use ui::{kit, Font, Rect};

use super::{FrameInfo, Look};
use crate::app::{Action, Scroll, State, Ui, Win};
use crate::icons::{self, Icon};
use crate::motion::{Motion, Slot};
use crate::plugin_palette::{self as pal, PalAct, Row, KINDS, VIEWS};

/// Shortest the compact window gets in a short workspace.
pub const MIN_H: f32 = 240.0;
const TITLE_H: f32 = 32.0;
const EXP_TITLE_H: f32 = 40.0;
/// Compact mode vertical anchors from the window's top.
const SEARCH_Y: f32 = 38.0;
const SEARCH_H: f32 = 28.0;
const PILLS_Y: f32 = 74.0;
const PILL_H: f32 = 22.0;
const LIST_Y: f32 = 104.0;
const EXP_LIST_Y: f32 = 86.0;
const FOOT_H: f32 = 40.0;
const PAD: f32 = 10.0;
const EXP_PAD: f32 = 14.0;
/// The list's scroll bar.
const BAR_W: f32 = 8.0;

pub fn rect(s: &State) -> Rect {
    pal::rect(s)
}

pub fn bounds(s: &State) -> Rect {
    if s.palette.expanded {
        s.work_rect()
    } else {
        rect(s).outset(1.0)
    }
}

/// The list or grid well.
fn well(win: Rect, expanded: bool) -> Rect {
    let pad = if expanded { EXP_PAD } else { PAD };
    let top = if expanded { EXP_LIST_Y } else { LIST_Y };
    Rect::new(
        win.x + pad,
        win.y + top,
        (win.w - 2.0 * pad).max(40.0),
        (win.h - top - FOOT_H).max(40.0),
    )
}

/// Where the rows or cards show (inside the well).
fn content_rect(win: Rect, expanded: bool) -> Rect {
    let w = well(win, expanded);
    if expanded {
        Rect::new(
            w.x + 8.0,
            w.y + 8.0,
            (w.w - 16.0).max(40.0),
            (w.h - 16.0).max(40.0),
        )
    } else {
        Rect::new(
            w.x + 1.0,
            w.y + 3.0,
            (w.w - 2.0).max(40.0),
            (w.h - 6.0).max(40.0),
        )
    }
}

/// The height the rows or cards show in.
pub fn list_h(s: &State) -> f32 {
    content_rect(rect(s), s.palette.expanded).h
}

/// The inner width available to the expanded grid (excluding scrollbar reserve).
pub fn list_w(s: &State) -> f32 {
    let area = content_rect(rect(s), s.palette.expanded);
    (area.w - BAR_W - 6.0).max(120.0)
}

pub fn paint(ui: &mut Ui, s: &State, _f: &FrameInfo) {
    let t = ui.t;
    let win = rect(s);
    let keys = pal::has_keys(s);
    let expanded = s.palette.expanded;

    // Dimmed workspace backdrop behind the giant Plugin Picker; clicking outside closes it.
    if expanded {
        let work = s.work_rect();
        ui.c.fill_rect(work, t.window_body.shade(-0.55).with_alpha(188));
        ui.hit(
            work,
            Action::CloseWin(Win::PluginPalette),
            "Close Plugin Picker (Esc)",
        );
    }

    // Entrance animation on open: grows cleanly from its top-left anchor (spec: ui/animations.md §4.3).
    let anchor = if expanded {
        (win.cx(), win.cy())
    } else {
        (win.x, win.y)
    };
    let draw = s
        .motion
        .borrow_mut()
        .menu_begin(ui.c, Slot::Palette, 0, win, anchor, 1.0);
    ui.c.fill_rect(win, t.window_border);
    ui.c.fill_rect(win.inset(1.0), t.window_body);
    ui.c.fill_rect(
        Rect::new(win.x + 1.0, win.y + 1.0, win.w - 2.0, 1.0),
        t.window_title_hi,
    );
    ui.hit(win, Action::Swallow, "");

    // Compute visible rows once per frame and share across header, list/grid, and footer.
    let rows = pal::rows(s);
    if expanded {
        paint_expanded_header(ui, s, win, &rows);
        paint_expanded_toolbar(ui, s, win, keys);
        paint_grid(ui, s, win, &rows);
        paint_footer(ui, s, win, &rows, true);
    } else {
        paint_header(ui, s, win);
        paint_search(
            ui,
            s,
            Rect::new(win.x + PAD, win.y + SEARCH_Y, win.w - 2.0 * PAD, SEARCH_H),
            keys,
            "Search plugins",
        );
        paint_pills(ui, s, win.x + PAD, win.right() - PAD, win.y + PILLS_Y);
        paint_list(ui, s, win, &rows);
        paint_footer(ui, s, win, &rows, false);
    }
    Motion::menu_end(ui.c, draw);
}

/// Compact window title bar: drag handle, plugin icon, title, and close button.
fn paint_header(ui: &mut Ui, s: &State, win: Rect) {
    let t = ui.t;
    ui.hit(
        Rect::new(win.x + 1.0, win.y + 1.0, win.w - 34.0, TITLE_H - 2.0),
        Action::WinDrag(Win::PluginPalette),
        "Drag to move",
    );
    icons::draw(
        ui.c,
        Icon::Plug,
        Rect::new(win.x + 11.0, win.y + 9.0, 15.0, 15.0),
        t.glyph,
    );
    super::strum::label(
        ui,
        Font::new(17),
        win.x + 33.0,
        win.y + TITLE_H / 2.0,
        -1,
        t.text,
        pal::title(&s.palette),
    );
    let close = Rect::new(win.right() - 25.0, win.y + 8.0, 16.0, 16.0);
    let hov = ui.hit(close, Action::CloseWin(Win::PluginPalette), "Close (Esc)");
    icons::draw(
        ui.c,
        Icon::Close,
        close.inset(2.5),
        if hov { t.tx(0xffffff) } else { t.glyph },
    );
}

/// Full-workspace Plugin Picker header: title, prominent `Total: N` badge, Compact toggle, and close button.
fn paint_expanded_header(ui: &mut Ui, s: &State, win: Rect, rows: &[Row]) {
    let t = ui.t;
    let cy = win.y + EXP_TITLE_H / 2.0;
    icons::draw(
        ui.c,
        Icon::Plug,
        Rect::new(win.x + EXP_PAD, cy - 8.0, 16.0, 16.0),
        t.accent,
    );
    let title = pal::title(&s.palette);
    let tf = Font::new(18).bold();
    let tx = win.x + EXP_PAD + 24.0;
    super::strum::label(ui, tf, tx, cy, -1, t.text, title);

    // Prominent "Total: N" badge right next to the title.
    let total = pal::total_text(s, rows);
    let bf = Font::new(13).bold();
    let bw = (ui.c.text_width(bf, &total) + 18.0).round();
    let bx = tx + ui.c.text_width(tf, title) + 14.0;
    let badge = Rect::new(bx, (cy - 11.0).round(), bw, 22.0);
    ui.c.fill_rrect(badge, 11.0, t.accent.with_alpha(34));
    ui.c.stroke_rrect(badge, 11.0, 1.0, t.accent.with_alpha(140));
    ui.c.text_center(bf, badge, t.glyph, &total);

    let close = Rect::new(win.right() - EXP_PAD - 18.0, cy - 9.0, 18.0, 18.0);
    let hov = ui.hit(
        close,
        Action::CloseWin(Win::PluginPalette),
        "Close Plugin Picker (Esc)",
    );
    icons::draw(
        ui.c,
        Icon::Close,
        close.inset(3.0),
        if hov { t.tx(0xffffff) } else { t.glyph },
    );

    // Compact view button to return to the anchored palette.
    let cf = Font::new(13);
    let cw = (ui.c.text_width(cf, "Compact") + 16.0).round();
    let compact = Rect::new(close.x - cw - 8.0, (cy - 11.0).round(), cw, 22.0);
    let chov = ui.hit(
        compact,
        Action::Palette(PalAct::ViewAll),
        "Return to compact plugin palette",
    );
    kit::button(ui.c, t, compact, kit::State::hover(chov));
    ui.c.text_center(
        cf,
        compact,
        if chov { t.tx(0xffffff) } else { t.text },
        "Compact",
    );
}

/// Full-workspace Plugin Picker toolbar: wide type-to-jump search bar + kind/sort pills on the right.
fn paint_expanded_toolbar(ui: &mut Ui, s: &State, win: Rect, keys: bool) {
    let y = win.y + EXP_TITLE_H + 4.0;
    let right = win.right() - EXP_PAD;
    let pills_x = paint_pills_right(ui, s, right, y + (SEARCH_H - PILL_H) / 2.0);
    let search_x = win.x + EXP_PAD;
    let search_w = (pills_x - search_x - 14.0).clamp(180.0, 420.0);
    paint_search(
        ui,
        s,
        Rect::new(search_x, y, search_w, SEARCH_H),
        keys,
        "Type to jump or search plugins...",
    );
}

/// Shared search field (§6.2): magnifier, query text or placeholder, caret while focused, clear button.
fn paint_search(ui: &mut Ui, s: &State, field: Rect, keys: bool, placeholder: &str) {
    let t = ui.t;
    let p = &s.palette;
    ui.hit(
        field,
        Action::Palette(PalAct::Search),
        "Search by name, vendor, category or format (Esc clears)",
    );
    kit::sunken(ui.c, t, field, t.window_body.shade(-0.3));
    if keys {
        ui.c.stroke_rrect(field, 0.0, 1.0, t.accent);
    }
    icons::draw(
        ui.c,
        Icon::Search,
        Rect::new(field.x + 9.0, field.cy() - 7.0, 14.0, 14.0),
        if keys { t.glyph } else { t.text_dim },
    );
    let f = Font::new(15);
    let lh = ui.c.line_height(f);
    let ty = (field.cy() - lh / 2.0).round();
    let tx = field.x + 31.0;
    let room = field.right() - 30.0 - tx;
    if p.query.is_empty() {
        ui.c.text_clip(f, tx, ty, room, t.text_faint, placeholder);
        if keys {
            ui.c.fill_rect(Rect::new(tx, ty + 2.0, 1.0, lh - 4.0), t.glyph);
        }
        return;
    }
    let style = crate::line_edit::Style {
        font: f,
        text: t.text,
        sel_bg: t.accent.with_alpha(96),
        sel_text: None,
        caret: t.glyph,
        caret_w: 1.0,
        sel_pad_x: 0.0,
        sel_inset_y: 1.0,
        caret_inset_y: 2.0,
    };
    let clip = Rect::new(tx, ty, room.max(0.0), lh);
    crate::line_edit::draw(
        ui,
        style,
        clip,
        ty,
        &p.query,
        p.query_cursor,
        p.query_anchor,
        keys,
        None,
    );
    let clear = Rect::new(field.right() - 25.0, field.cy() - 8.0, 16.0, 16.0);
    let hov = ui.hit(clear, Action::Palette(PalAct::Clear), "Clear the search");
    icons::draw(
        ui.c,
        Icon::Close,
        clear.inset(3.0),
        if hov { t.tx(0xffffff) } else { t.text_dim },
    );
}

/// Compact mode kind pills on the left and sort pills on the right (§6.2).
fn paint_pills(ui: &mut Ui, s: &State, left: f32, right: f32, y: f32) {
    let t = ui.t;
    let p = &s.palette;
    let f = Font::new(13);
    let width = |ui: &mut Ui, label: &str| (ui.c.text_width(f, label) + 18.0).round();
    if pal::mixed(p) {
        let mut x = left;
        for (k, label) in KINDS {
            let r = Rect::new(x, y, width(ui, label), PILL_H);
            let hint = match k {
                pal::Kind::All => "Instruments and effects (Tab: the next kind)",
                pal::Kind::Instruments => "Instruments only (Tab: the next kind)",
                pal::Kind::Effects => "Effects only (Tab: the next kind)",
            };
            let hov = ui.hit(r, Action::Palette(PalAct::Kind(k)), hint);
            kit::pill(
                ui.c,
                t,
                r,
                label,
                f,
                kit::State::new(hov, false, p.kind == k),
            );
            x = r.right() + 2.0;
        }
    }
    let mut x = right;
    for (v, label) in VIEWS.iter().rev() {
        let w = width(ui, label);
        x -= w;
        let r = Rect::new(x, y, w, PILL_H);
        let hint = match *label {
            "Type" => "Arrange by type",
            "A-Z" => "Arrange alphabetically",
            _ => "Arrange by vendor",
        };
        let hov = ui.hit(r, Action::Palette(PalAct::View(*v)), hint);
        kit::pill(
            ui.c,
            t,
            r,
            label,
            f,
            kit::State::new(hov, false, s.plugdb.prefs.menu_view == *v),
        );
        x -= 2.0;
    }
}

/// Expanded mode pills laid out right-to-left (sort pills, then kind pills); returns the leftmost x used.
fn paint_pills_right(ui: &mut Ui, s: &State, right: f32, y: f32) -> f32 {
    let t = ui.t;
    let p = &s.palette;
    let f = Font::new(13);
    let width = |ui: &mut Ui, label: &str| (ui.c.text_width(f, label) + 18.0).round();
    let mut x = right;
    for (v, label) in VIEWS.iter().rev() {
        let w = width(ui, label);
        x -= w;
        let r = Rect::new(x, y, w, PILL_H);
        let hint = match *label {
            "Type" => "Arrange by type",
            "A-Z" => "Arrange alphabetically",
            _ => "Arrange by vendor",
        };
        let hov = ui.hit(r, Action::Palette(PalAct::View(*v)), hint);
        kit::pill(
            ui.c,
            t,
            r,
            label,
            f,
            kit::State::new(hov, false, s.plugdb.prefs.menu_view == *v),
        );
        x -= 2.0;
    }
    if pal::mixed(p) {
        x -= 10.0;
        for (k, label) in KINDS.iter().rev() {
            let w = width(ui, label);
            x -= w;
            let r = Rect::new(x, y, w, PILL_H);
            let hint = match k {
                pal::Kind::All => "Instruments and effects (Tab: the next kind)",
                pal::Kind::Instruments => "Instruments only (Tab: the next kind)",
                pal::Kind::Effects => "Effects only (Tab: the next kind)",
            };
            let hov = ui.hit(r, Action::Palette(PalAct::Kind(*k)), hint);
            kit::pill(
                ui.c,
                t,
                r,
                label,
                f,
                kit::State::new(hov, false, p.kind == *k),
            );
            x -= 2.0;
        }
    }
    x
}

/// Expanded FL-style multi-column Plugin Picker card grid.
fn paint_grid(ui: &mut Ui, s: &State, win: Rect, rows: &[Row]) {
    let t = ui.t;
    let p = &s.palette;
    let w = well(win, true);
    ui.c.fill_rect(w, t.rack_inset_border);
    ui.c.fill_rect(w.inset(1.0), t.rack_inset);
    ui.hit(w, Action::Palette(PalAct::List), "");

    let mut area = content_rect(win, true);
    let grid_w = (area.w - BAR_W - 6.0).max(120.0);
    let (rects, total) = pal::grid_layout(rows, grid_w);
    let view = area.h;
    let scroll = p.scroll.min((total - view).max(0.0));
    if total > view {
        let track = Rect::new(area.right() - BAR_W, area.y, BAR_W, area.h);
        super::scrollbar(ui, track, true, scroll, view, total, Scroll::Palette);
        area.w = grid_w;
    }

    let name_f = Font::new(15).bold();
    let small = Font::new(12);
    let lh = ui.c.line_height(name_f);
    let slh = ui.c.line_height(small);

    ui.c.push_clip(area);
    for (i, row) in rows.iter().enumerate() {
        let rel = rects[i];
        let r = Rect::new(area.x + rel.x, area.y + rel.y - scroll, rel.w, rel.h);
        if r.bottom() < area.y || r.y > area.bottom() {
            continue;
        }
        match row {
            Row::Head { label, major: true } => {
                let f = Font::new(15).bold();
                super::strum::label(ui, f, r.x + 2.0, r.cy(), -1, t.text, label);
            }
            Row::Head { label, .. } => {
                let cy = r.cy();
                super::strum::label(ui, small, r.x + 2.0, cy, -1, t.text_dim, label);
                let x = r.x + 12.0 + ui.c.text_width(small, label);
                if x < r.right() - 4.0 {
                    ui.c.fill_rect(
                        Rect::new(x, cy.round(), r.right() - 4.0 - x, 1.0),
                        t.rack_inset_border,
                    );
                }
            }
            Row::Note(text) => {
                super::strum::label(ui, Font::new(14), r.x + 6.0, r.cy(), -1, t.text_faint, text)
            }
            &Row::Plugin { effect, at } => {
                let Some(e) = pal::entry(s, effect, at) else {
                    continue;
                };
                let hint = if p.replacing {
                    format!("Replace with {}", e.label)
                } else {
                    format!("Add {} (Shift+click: keep open)", e.label)
                };
                let hov = ui.hit(r, Action::Palette(PalAct::Row(i)), hint);
                let sel = i == p.sel;

                let bg = if sel {
                    t.menu_drop_hi
                } else if hov {
                    t.window_body.shade(0.22)
                } else {
                    t.window_body.shade(0.10)
                };
                ui.c.fill_rrect(r, 6.0, bg);
                let border = if sel {
                    t.accent
                } else if hov {
                    t.rack_inset_border.mix(t.glyph, 0.25)
                } else {
                    t.rack_inset_border
                };
                ui.c.stroke_rrect(r, 6.0, if sel { 1.5 } else { 1.0 }, border);

                // Subtle left accent strip differentiating instruments vs effects.
                let strip_col = if effect {
                    t.accent.mix(t.glyph, 0.35)
                } else {
                    t.accent
                };
                ui.c.fill_rrect(
                    Rect::new(r.x + 2.0, r.y + 8.0, 3.0, r.h - 16.0),
                    1.5,
                    strip_col,
                );

                // Top row: kind icon, highlighted plugin name, and clickable favorite star.
                let kind_icon = if effect { Icon::Plug } else { Icon::PianoRoll };
                icons::draw(
                    ui.c,
                    kind_icon,
                    Rect::new(r.x + 12.0, r.y + 12.0, 14.0, 14.0),
                    if sel || hov { t.glyph } else { t.text_dim },
                );

                let star_r = Rect::new(r.right() - 24.0, r.y + 8.0, 18.0, 18.0);
                let star_hov = ui.hit(
                    star_r,
                    Action::Palette(PalAct::Star(i)),
                    if e.favorite {
                        "Remove from favourites"
                    } else {
                        "Add to favourites"
                    },
                );
                if e.favorite || hov || sel || star_hov {
                    let scol = if e.favorite {
                        t.accent
                    } else if star_hov {
                        t.glyph
                    } else {
                        t.text_faint
                    };
                    icons::draw(ui.c, Icon::Star, star_r.inset(3.5), scol);
                }

                let nx = r.x + 31.0;
                let nroom = (star_r.x - 4.0 - nx).max(20.0);
                let ink = if sel || hov { t.glyph } else { t.text };
                let hi = pal::highlight_indices(s, &e.label);
                super::draw_highlighted_text(
                    ui.c,
                    name_f,
                    nx,
                    (r.y + 19.0 - lh / 2.0).round(),
                    nroom,
                    ink,
                    t.accent,
                    &e.label,
                    &hi,
                );

                // Bottom row: vendor on the left, format badge on the right.
                let by = (r.bottom() - 16.0 - slh / 2.0).round();
                let fmt = pal::format_text(e);
                let fw = ui.c.text_width(small, fmt);
                let fx = r.right() - 10.0 - fw;
                ui.c.text_clip(small, fx, by, fw + 2.0, t.text_faint, fmt);
                let vroom = (fx - 8.0 - (r.x + 12.0)).max(20.0);
                ui.c.text_clip(small, r.x + 12.0, by, vroom, t.text_dim, &e.vendor);
            }
        }
    }
    ui.c.pop_clip();
}

/// Compact list (§6.2-6.4): headings, plugin rows with highlight & clickable star, notes, and scrollbar.
fn paint_list(ui: &mut Ui, s: &State, win: Rect, rows: &[Row]) {
    let t = ui.t;
    let p = &s.palette;
    let w = well(win, false);
    ui.c.fill_rect(w, t.rack_inset_border);
    ui.c.fill_rect(w.inset(1.0), t.rack_inset);
    ui.hit(w, Action::Palette(PalAct::List), "");

    let (tops, total) = pal::tops(rows);
    let mut area = content_rect(win, false);
    let view = area.h;
    let scroll = p.scroll.min((total - view).max(0.0));
    if total > view {
        let track = Rect::new(area.right() - BAR_W - 2.0, area.y, BAR_W, area.h);
        super::scrollbar(ui, track, true, scroll, view, total, Scroll::Palette);
        area.w -= BAR_W + 3.0;
    }

    let name_f = Font::new(15);
    let small = Font::new(12);
    let lh = ui.c.line_height(name_f);
    let slh = ui.c.line_height(small);

    ui.c.push_clip(area);
    // Smooth arrangement transition on kind/view changes; instant snap while typing/clearing search.
    s.motion
        .borrow_mut()
        .palette_list(rows, &tops, scroll, view, &p.query);
    let list_moving = s.motion.borrow().list_moving();
    if list_moving {
        let gone = s.motion.borrow().list_gone();
        for (row, y, shows) in gone {
            let r = Rect::new(area.x, area.y + y, area.w, row.height());
            let l = ui.c.begin_layer(r, false);
            paint_row(ui, s, &row, r, None, name_f, small, lh, slh);
            ui.c.end_layer(l, shows);
        }
    }

    let mut showing = 0;
    let mut fading = false;
    for (i, row) in rows.iter().enumerate() {
        let ry = area.y + tops[i] - scroll;
        let h = row.height();
        let (off, shows) = if list_moving {
            s.motion.borrow().list_row(row)
        } else {
            (0.0, 1.0)
        };
        let there = !(ry + h < area.y || ry > area.bottom());
        if !(there || ry + off + h >= area.y && ry + off <= area.bottom()) {
            continue;
        }
        let place = Rect::new(area.x, ry, area.w, h);
        let r = Rect::new(area.x, ry + off, area.w, h);
        let opens = s.motion.borrow().palette_row(showing);
        showing += 1;
        // Clicks hit the final settled slot from the first frame.
        let hit = there.then_some((i, place));
        if shows < 1.0 {
            let l = ui.c.begin_layer(r, false);
            paint_row(ui, s, row, r, hit, name_f, small, lh, slh);
            ui.c.end_layer(l, shows);
        } else {
            paint_row(ui, s, row, r, hit, name_f, small, lh, slh);
        }
        if opens < 1.0 {
            ui.c.fill_rect(r, t.rack_inset.with_alpha(((1.0 - opens) * 255.0) as u8));
            fading = true;
        }
    }
    ui.c.pop_clip();
    if fading || list_moving {
        s.motion.borrow_mut().live(area);
    }
}

/// A compact row of the list drawn in `r`; `hit`: its index in the list and click target rect.
#[allow(clippy::too_many_arguments)]
fn paint_row(
    ui: &mut Ui,
    s: &State,
    row: &Row,
    r: Rect,
    hit: Option<(usize, Rect)>,
    name_f: Font,
    small: Font,
    lh: f32,
    slh: f32,
) {
    let t = ui.t;
    let h = row.height();
    match row {
        Row::Head { label, major: true } => {
            let f = Font::new(14).bold();
            super::strum::label(ui, f, r.x + 10.0, r.y + h / 2.0 + 2.0, -1, t.text, label);
        }
        Row::Head { label, .. } => {
            let cy = r.y + h / 2.0 + 1.0;
            super::strum::label(ui, small, r.x + 10.0, cy, -1, t.text_dim, label);
            let x = r.x + 18.0 + ui.c.text_width(small, label);
            if x < r.right() - 10.0 {
                ui.c.fill_rect(
                    Rect::new(x, cy.round(), r.right() - 10.0 - x, 1.0),
                    t.rack_inset_border,
                );
            }
        }
        Row::Note(text) => super::strum::label(
            ui,
            Font::new(14),
            r.x + 12.0,
            r.cy(),
            -1,
            t.text_faint,
            text,
        ),
        &Row::Plugin { effect, at } => {
            let Some(e) = pal::entry(s, effect, at) else {
                return;
            };
            let hint = if s.palette.replacing {
                format!("Replace with {}", e.label)
            } else {
                format!("Add {} (Shift+click: keep the palette open)", e.label)
            };
            let hov =
                hit.is_some_and(|(i, place)| ui.hit(place, Action::Palette(PalAct::Row(i)), hint));
            let sel = hit.is_some_and(|(i, _)| i == s.palette.sel);
            let bar = Rect::new(r.x + 3.0, r.y + 1.0, r.w - 6.0, r.h - 2.0);
            if sel {
                let bg = t.menu_drop_hi;
                ui.c.fill_rrect(bar, 4.0, if hov { bg.mix(t.button_hi, 0.25) } else { bg });
                ui.c.fill_rrect(
                    Rect::new(bar.x, bar.y + 4.0, 3.0, bar.h - 8.0),
                    1.5,
                    t.accent,
                );
            } else if hov {
                kit::row_highlight(ui.c, t, Rect::new(r.x, r.y + 1.0, r.w, r.h - 2.0));
            }

            // Clickable favorite star registered after the row hit so clicking the star toggles favorite directly.
            let star_r = Rect::new(r.x + 8.0, r.cy() - 8.0, 16.0, 16.0);
            let star_hov = hit.is_some_and(|(i, place)| {
                let sp = Rect::new(place.x + 8.0, place.cy() - 8.0, 16.0, 16.0);
                ui.hit(
                    sp,
                    Action::Palette(PalAct::Star(i)),
                    if e.favorite {
                        "Remove from favourites"
                    } else {
                        "Add to favourites"
                    },
                )
            });
            if e.favorite || hov || star_hov {
                let scol = if e.favorite {
                    t.accent
                } else if star_hov {
                    t.glyph
                } else {
                    t.text_faint
                };
                icons::draw(ui.c, Icon::Star, star_r.inset(2.5), scol);
            }

            let ink = if sel || hov { t.glyph } else { t.text };
            let detail = pal::detail(s, e, effect);
            let dw = ui.c.text_width(small, &detail).min(r.w * 0.4);
            let dx = r.right() - 10.0 - dw;
            ui.c.text_clip(
                small,
                dx,
                (r.cy() - slh / 2.0).round(),
                dw,
                t.text_dim,
                &detail,
            );
            let nx = r.x + 27.0;
            let hi = pal::highlight_indices(s, &e.label);
            super::draw_highlighted_text(
                ui.c,
                name_f,
                nx,
                (r.cy() - lh / 2.0).round(),
                dx - 10.0 - nx,
                ink,
                t.accent,
                &e.label,
                &hi,
            );
        }
    }
}

/// The footer (§6.2): plugin count (`Total: N` in expanded picker), then Scan, Manage, View All/Compact, and Library.
fn paint_footer(ui: &mut Ui, s: &State, win: Rect, rows: &[Row], expanded: bool) {
    let t = ui.t;
    let pad = if expanded { EXP_PAD } else { PAD };
    let cy = win.bottom() - FOOT_H / 2.0 + 1.0;
    let f = Font::new(13);
    let left_text = if expanded {
        format!(
            "{}   ·   Type to jump  ·  Arrows  ·  Enter  ·  Esc",
            pal::total_text(s, rows)
        )
    } else {
        pal::count_text(s, rows)
    };
    super::strum::label(ui, f, win.x + pad + 4.0, cy, -1, t.text_dim, &left_text);

    let scanning = s.plugdb.progress.is_some();
    let mut x = win.right() - pad;
    let lib = Rect::new(x - 26.0, cy - 12.0, 26.0, 24.0);
    let hov = ui.hit(
        lib,
        Action::Palette(PalAct::Library),
        "Plugin library (Shift+F8)",
    );
    super::button_face(ui, lib, if hov { Look::Hover } else { Look::Off });
    icons::draw(
        ui.c,
        Icon::Browser,
        lib.inset(5.5),
        if hov { t.tx(0xffffff) } else { t.glyph },
    );
    x = lib.x - 4.0;

    let view_label = if expanded { "Compact" } else { "View All" };
    let view_hint = if expanded {
        "Return to compact plugin palette"
    } else {
        "Open full-screen Plugin Picker (all plugins)"
    };
    for (act, label, hint, off) in [
        (PalAct::ViewAll, view_label, view_hint, false),
        (
            PalAct::Manage,
            "Manage",
            "Manage plugins & scan folders (Settings > Plugins)",
            false,
        ),
        (
            PalAct::Scan,
            "Scan",
            if scanning {
                "Scanning for new plugins..."
            } else {
                "Find new plugins (a background scan)"
            },
            scanning,
        ),
    ] {
        let w = (ui.c.text_width(f, label) + 14.0).round();
        let r = Rect::new(x - w, cy - 12.0, w, 24.0);
        let hov = ui.hit(r, Action::Palette(act), hint) && !off;
        kit::button(ui.c, t, r, kit::State::hover(hov).with_disabled(off));
        let ink = if off {
            t.text_faint
        } else if hov {
            t.tx(0xffffff)
        } else {
            t.text
        };
        ui.c.text_center(f, r, ink, label);
        x = r.x - 4.0;
    }
}
