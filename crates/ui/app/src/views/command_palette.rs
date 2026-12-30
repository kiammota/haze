// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Command Palette modal overlay (`Ctrl+Shift+P`): centered search field, ranked results,
//! category tags, shortcut pills, and keyboard navigation hints.

use ui::{kit, Color, Font, Rect};

use crate::app::{Action, Scroll, State, Ui};
use crate::command_palette::{collect_entries, EntryKind, PalCmd};

pub const W: f32 = 580.0;
pub const SEARCH_H: f32 = 42.0;
pub const ROW_H: f32 = 34.0;
pub const VISIBLE_ROWS: usize = 10;
pub const FOOT_H: f32 = 26.0;

pub fn card_rect(s: &State, visible_rows: usize) -> Rect {
    let (sw, sh) = s.screen;
    let w = W.min((sw - 32.0).max(260.0));
    let list_h = visible_rows.max(1) as f32 * ROW_H + 8.0;
    let h = SEARCH_H + 1.0 + list_h + FOOT_H;
    let x = ((sw - w) / 2.0).round();
    let y = (sh * 0.13).clamp(40.0, (sh - h - 20.0).max(40.0)).round();
    Rect::new(x, y, w, h)
}

pub fn paint(ui: &mut Ui, s: &State) {
    let p = &s.cmd_palette;
    if !p.open {
        return;
    }
    let t = ui.t;
    let (sw, sh) = ui.c.size();
    let entries = collect_entries(s, &p.query);
    let shown_rows = entries.len().clamp(1, VISIBLE_ROWS);
    let card = card_rect(s, shown_rows);

    let open_u = s
        .motion
        .borrow()
        .open_progress(crate::motion::Slot::CommandPalette);
    let dim_alpha = (96.0 * open_u).round().clamp(0.0, 96.0) as u8;
    // Subtle dimmer backdrop; clicking outside dismisses the Command Palette.
    let screen = Rect::new(0.0, 0.0, sw, sh);
    ui.hit(screen, Action::CmdPalette(PalCmd::Backdrop), "");
    ui.c.fill_rect(screen, Color::rgb(0x000000).with_alpha(dim_alpha));
    if open_u < 1.0 && !crate::anim::instant() && crate::anim::level() != crate::anim::Level::Off {
        s.motion.borrow_mut().live(screen);
    }

    let draw = s.motion.borrow_mut().menu_begin(
        ui.c,
        crate::motion::Slot::CommandPalette,
        crate::motion::key("command_palette"),
        card,
        (card.cx(), card.y + SEARCH_H * 0.5),
        1.0,
    );

    // Depth shadow + crisp Ableton-inspired shell.
    ui.c.fill_rrect(card.outset(6.0), 10.0, Color::rgb(0x000000).with_alpha(56));
    ui.c.fill_rrect(card.outset(2.0), 8.0, Color::rgb(0x000000).with_alpha(72));
    ui.c.fill_rrect(card, 7.0, t.window_body);
    ui.c.stroke_rrect(card, 7.0, 1.0, t.window_border);
    ui.hit(card, Action::Swallow, "");

    // Search header bar.
    let sr = Rect::new(card.x + 1.0, card.y + 1.0, card.w - 2.0, SEARCH_H - 1.0);
    ui.c.fill_rrect(sr, 6.0, t.sunken_dark);
    ui.hit(sr, Action::CmdPalette(PalCmd::Query), "");
    ui.c.icon(
        &ui::tabler::SEARCH,
        Rect::new(sr.x + 14.0, sr.cy() - 7.5, 15.0, 15.0),
        t.accent,
    );

    let clear_w = if p.query.is_empty() { 44.0 } else { 66.0 };
    let sf = Font::new(14);
    let slh = ui.c.line_height(sf);
    let sty = (sr.cy() - slh / 2.0).round();
    let tx = sr.x + 38.0;
    let clip = Rect::new(tx, sr.y + 4.0, (sr.w - 38.0 - clear_w).max(0.0), sr.h - 8.0);
    if p.query.is_empty() {
        ui.c.text_clip(
            sf,
            tx,
            sty,
            clip.w,
            t.text_dim,
            "Type a command, setting, or plugin...",
        );
    } else {
        let style = crate::line_edit::Style {
            font: sf,
            text: t.text,
            sel_bg: t.accent.with_alpha(96),
            sel_text: None,
            caret: t.accent,
            caret_w: 1.5,
            sel_pad_x: 0.0,
            sel_inset_y: 2.0,
            caret_inset_y: 3.0,
        };
        crate::line_edit::draw(
            ui, style, clip, sty, &p.query, p.cursor, p.anchor, true, None,
        );
    }

    if !p.query.is_empty() {
        let cr = Rect::new(sr.right() - 60.0, sr.cy() - 9.0, 18.0, 18.0);
        let hov = ui.hit(cr, Action::CmdPalette(PalCmd::Clear), "Clear search");
        ui.c.icon(
            &ui::tabler::X,
            cr.inset(3.0),
            if hov { t.glyph } else { t.text_dim },
        );
    }
    let esc_pill = Rect::new(sr.right() - 38.0, sr.cy() - 9.0, 28.0, 18.0);
    let hov_esc = ui.hit(
        esc_pill,
        Action::CmdPalette(PalCmd::Close),
        "Close Command Palette (Esc)",
    );
    ui.c.fill_rrect(
        esc_pill,
        3.0,
        kit::face(t.window_body, kit::State::hover(hov_esc)),
    );
    ui.c.text_center(Font::new(11), esc_pill, t.text_dim, "Esc");

    // Divider below search bar.
    let div_y = card.y + SEARCH_H;
    ui.c.fill_rect(
        Rect::new(card.x + 1.0, div_y, card.w - 2.0, 1.0),
        t.window_border.mix(t.window_body, 0.5),
    );

    // Ranked results list with smooth query transition + selection glide.
    let ly0 = div_y + 4.0;
    let total = entries.len();
    let scroll = total > VISIBLE_ROWS;
    let rw = card.w - 16.0 - if scroll { 10.0 } else { 0.0 };
    let list_area = Rect::new(
        card.x + 4.0,
        ly0 - 2.0,
        card.w - 8.0,
        shown_rows as f32 * ROW_H + 6.0,
    );
    let pane_draw = s.motion.borrow_mut().transition_begin(
        ui.c,
        crate::motion::key("cmd_pal_results"),
        crate::motion::key(&p.query),
        1.0,
        list_area,
        std::time::Duration::from_millis(105),
        5.0,
    );
    if entries.is_empty() {
        let er = Rect::new(card.x + 12.0, ly0, rw, ROW_H);
        ui.c.text_center(
            Font::new(13),
            er,
            t.text_dim,
            "No matching commands, settings, or plugins",
        );
    } else {
        let top = p.top.min(total.saturating_sub(VISIBLE_ROWS));
        let title_f = Font::new(13);
        let sub_f = Font::new(11);
        let tag_f = Font::new(10);
        let tlh = ui.c.line_height(title_f);
        let slh = ui.c.line_height(sub_f);

        let sel_target = (p.selected >= top && p.selected < top + VISIBLE_ROWS).then(|| {
            Rect::new(
                card.x + 8.0,
                ly0 + (p.selected - top) as f32 * ROW_H,
                rw,
                ROW_H - 2.0,
            )
        });
        if let Some(sel_bar) = s.motion.borrow_mut().glide(
            crate::motion::Slot::CommandPalette,
            crate::motion::key(("cmd_pal_sel", top)),
            sel_target,
            list_area,
        ) {
            ui.c.fill_rrect(sel_bar, 4.0, t.accent.with_alpha(44));
            ui.c.fill_rect(
                Rect::new(sel_bar.x, sel_bar.y + 4.0, 2.5, sel_bar.h - 8.0),
                t.accent,
            );
        }

        for (offset, entry) in entries.iter().enumerate().skip(top).take(VISIBLE_ROWS) {
            let ry = ly0 + (offset - top) as f32 * ROW_H;
            let rr = Rect::new(card.x + 8.0, ry, rw, ROW_H - 2.0);
            let selected = offset == p.selected;
            let hov = ui.hit(
                rr,
                Action::CmdPalette(PalCmd::Row(offset)),
                entry.subtitle.clone(),
            );
            let hfade = s.motion.borrow_mut().hover_timed(
                crate::motion::key(("cmd_pal_hov", offset)),
                hov && !selected,
                rr,
                (0.06, 0.12),
            );
            if !selected && hfade > 0.01 {
                ui.c.fill_rrect(
                    rr,
                    4.0,
                    t.window_border.with_alpha((44.0 * hfade).round() as u8),
                );
            }

            // Category tag pill.
            let tag_col = match entry.kind {
                EntryKind::Command => t.accent,
                EntryKind::Setting => t.h(0x69b4e8),
                EntryKind::Instrument => t.h(0x66c584),
                EntryKind::Effect => t.h(0xe89954),
            };
            let tag_r = Rect::new(rr.x + 8.0, rr.cy() - 8.5, 36.0, 17.0);
            ui.c.fill_rrect(tag_r, 3.0, tag_col.with_alpha(36));
            ui.c.stroke_rrect(tag_r, 3.0, 1.0, tag_col.with_alpha(120));
            ui.c.text_center(tag_f, tag_r, tag_col, entry.kind.tag());

            // Right shortcut pill if present.
            let right_edge = if entry.shortcut.is_empty() {
                rr.right() - 8.0
            } else {
                let sw_pill = (ui.c.text_width(sub_f, &entry.shortcut) + 12.0).max(32.0);
                let sp = Rect::new(rr.right() - 8.0 - sw_pill, rr.cy() - 9.0, sw_pill, 18.0);
                ui.c.fill_rrect(sp, 3.0, t.sunken_dark);
                ui.c.stroke_rrect(sp, 3.0, 1.0, t.window_border.mix(t.window_body, 0.4));
                ui.c.text_center(sub_f, sp, t.text, &entry.shortcut);
                sp.x - 10.0
            };

            let tx = tag_r.right() + 10.0;
            let avail = (right_edge - tx).max(20.0);
            let title_col = if selected { t.glyph } else { t.text };
            if entry.subtitle.is_empty() {
                super::draw_highlighted_text(
                    ui.c,
                    title_f,
                    tx,
                    (rr.cy() - tlh / 2.0).round(),
                    avail,
                    title_col,
                    t.accent,
                    &entry.label,
                    &entry.label_indices,
                );
            } else {
                super::draw_highlighted_text(
                    ui.c,
                    title_f,
                    tx,
                    rr.y + 3.0,
                    avail,
                    title_col,
                    t.accent,
                    &entry.label,
                    &entry.label_indices,
                );
                super::draw_highlighted_text(
                    ui.c,
                    sub_f,
                    tx,
                    rr.y + 18.0 + (12.0 - slh).max(0.0) * 0.2,
                    avail,
                    t.text_dim,
                    t.accent.mix(t.text_dim, 0.25),
                    &entry.subtitle,
                    &entry.sub_indices,
                );
            }
        }
        if scroll {
            let track = Rect::new(
                card.right() - 10.0,
                ly0 + 2.0,
                6.0,
                VISIBLE_ROWS as f32 * ROW_H - 6.0,
            );
            super::scrollbar(
                ui,
                track,
                true,
                top as f32 * ROW_H,
                VISIBLE_ROWS as f32 * ROW_H,
                total as f32 * ROW_H,
                Scroll::CommandPalette,
            );
        }
    }
    crate::motion::Motion::transition_end(ui.c, pane_draw);

    // Footer bar.
    let fy = card.bottom() - FOOT_H;
    ui.c.fill_rect(
        Rect::new(card.x + 1.0, fy, card.w - 2.0, 1.0),
        t.window_border.mix(t.window_body, 0.5),
    );
    let foot_f = Font::new(11);
    let flh = ui.c.line_height(foot_f);
    let fty = (fy + (FOOT_H - flh) / 2.0).round();
    let matches_txt = if total == 1 {
        "1 match".to_string()
    } else {
        format!("{total} matches")
    };
    ui.c.text(foot_f, card.x + 12.0, fty, t.text_dim, &matches_txt);
    ui.c.text_right(
        foot_f,
        card.right() - 12.0,
        fty,
        t.text_dim,
        "Up/Down Navigate   Enter Run   Esc Close",
    );
    crate::motion::Motion::menu_end(ui.c, draw);
}
