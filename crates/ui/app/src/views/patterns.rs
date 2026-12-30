// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Pattern name box (with suggestions and colour swatches) and the delete confirmation.
// spec: ui/pattern-menu.md §3, §4

use ui::{Color, Font, Glyph, Rect};

use super::rgb;
use crate::app::{Action, State, Ui};
use crate::patterns::{self as pt, BoxTarget, Hit, BOX_H, BOX_W, SWATCHES, WORDS};

const BG: u32 = 0x1c2023;
const SUG_W: f32 = 96.0;
const SUG_ROW: f32 = 18.0;
const SW: f32 = 22.0;

fn cross(ui: &mut Ui, r: Rect, c: Color) {
    ui::kit::cross(ui.c, r, c);
}

fn tick(ui: &mut Ui, r: Rect, c: Color) {
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    ui.c.line(x - 5.0, y, x - 1.0, y + 4.0, 1.5, c);
    ui.c.line(x - 1.0, y + 4.0, x + 5.0, y - 4.0, 1.5, c);
}

fn panel(ui: &mut Ui, r: Rect, fill: Color) {
    ui.c.fill_rect(r, fill);
    ui.c.stroke_rrect(r, 0.0, 1.0, ui.t.menu_pop_border);
}

/// The name box's colour tab (opens the swatches): a left-pointing tab down the box's right edge, with a dark
/// rim and a lit top edge (spec: ui/pattern-menu.md §4).
fn colour_tab(ui: &mut Ui, r: Rect, col: Color, hint: &'static str) {
    let t = ui.t;
    let tab = Rect::new(r.right() - 22.0, r.y + 4.0, 18.0, r.h - 8.0);
    let hov = ui.hit(tab, Action::Pat(Hit::Color), hint);
    // The tab's outline: a body with a point at the middle of its left side.
    let shape = |k: f32| {
        let (x0, x1, y0, y1, cy) = (
            tab.x + 6.0 + k,
            tab.right() - k,
            tab.y + k,
            tab.bottom() - k,
            tab.y + tab.h / 2.0,
        );
        let p = 6.0 - k * 0.6;
        [
            (x0, y0),
            (x1, y0),
            (x1, y1),
            (x0, y1),
            (x0, cy + p),
            (tab.x + k * 1.6, cy),
            (x0, cy - p),
        ]
    };
    let mut g = Glyph::new();
    g.polygon(&shape(0.0));
    ui.c.glyph(if hov { t.glyph } else { Color::rgb(0x0e1012) }, &g);
    let mut g = Glyph::new();
    g.polygon(&shape(1.0));
    ui.c.glyph(if hov { col.shade(0.12) } else { col }, &g);
    // Lit top edge and a darker bottom edge on the body, like Classic's raised faces.
    ui.c.fill_rect(
        Rect::new(tab.x + 7.0, tab.y + 1.0, tab.w - 8.0, 1.0),
        col.shade(0.25),
    );
    ui.c.fill_rect(
        Rect::new(tab.x + 7.0, tab.bottom() - 2.0, tab.w - 8.0, 1.0),
        col.shade(-0.25),
    );
}

pub fn paint(ui: &mut Ui, s: &State) {
    let t = ui.t;
    let font = Font::new(14);
    let rb = 2.0;
    if let Some(b) = s.pat_ui.name_box.as_ref() {
        let r = Rect::new(b.at.0, b.at.1, BOX_W, BOX_H);
        panel(ui, r, Color::rgb(BG));
        ui.hit(r, Action::Pat(Hit::Inside), "");
        let named = matches!(b.target, BoxTarget::Name(_));
        // The colour tab: patterns and channels (spec: ui/channel-rack.md §13).
        let tabbed = named
            || matches!(
                b.target,
                BoxTarget::Rack(crate::rack::RBox::Channel(_) | crate::rack::RBox::ColorSel)
            );
        let field = Rect::new(
            r.x + 4.0,
            r.y + 4.0,
            r.w - if !tabbed { 8.0 } else { 30.0 },
            22.0,
        );
        ui.c.fill_rect(field, t.tempo_box);
        let len = crate::line_edit::char_len(&b.text);
        let (cursor, anchor) = if b.fresh {
            (len, (len > 0).then_some(0))
        } else {
            (b.cursor, b.anchor)
        };
        let style = crate::line_edit::Style {
            font,
            text: t.glyph,
            sel_bg: Color::rgb(0x3d6a8a),
            sel_text: None,
            caret: t.glyph,
            caret_w: 1.0,
            sel_pad_x: 1.0,
            sel_inset_y: 2.0,
            caret_inset_y: 2.0,
        };
        let clip = Rect::new(
            field.x + 4.0,
            field.y + 1.0,
            (field.w - 6.0).max(0.0),
            field.h - 2.0,
        );
        crate::line_edit::draw(
            ui,
            style,
            clip,
            field.y + 3.0,
            &b.text,
            cursor,
            anchor,
            true,
            None,
        );
        let row = r.y + 29.0;
        let mut x = r.x + 4.0;
        if named {
            let a = Rect::new(x, row, 18.0, 18.0);
            let hov = ui.hit(a, Action::Pat(Hit::Suggestions), "Name suggestions");
            ui.c.fill_rrect(a, rb, if hov { t.menu_pop_hi } else { t.menu_pop });
            let open = ui.menu_open_at(a);
            ui.menu_caret(a.inset(3.0), a, hov, open, t.glyph);
            x += 20.0;
        }
        let ok = Rect::new(x, row, 18.0, 18.0);
        let hov = ui.hit(ok, Action::Pat(Hit::Accept), "Accept");
        ui.c.fill_rrect(ok, rb, if hov { t.menu_pop_hi } else { t.menu_pop });
        tick(ui, ok, t.glyph);
        let no = Rect::new(x + 20.0, row, 18.0, 18.0);
        let hov = ui.hit(no, Action::Pat(Hit::Cancel), "Cancel");
        ui.c.fill_rrect(no, rb, if hov { t.menu_pop_hi } else { t.menu_pop });
        cross(ui, no, t.glyph);
        let caption = if b.color_edit.is_some() {
            "RGB hex colour".to_string()
        } else {
            match b.target {
                BoxTarget::Name(n) => format!("Pattern {n} name"),
                BoxTarget::Transpose(_) => "Semitones".to_string(),
                BoxTarget::Rack(rb) => crate::rack::box_caption(s, rb),
            }
        };
        ui.c.text_clip(
            Font::new(12),
            x + 44.0,
            row + 2.0,
            r.right() - x - 74.0,
            t.glyph_dim,
            &caption,
        );
        let tab_col = match b.target {
            BoxTarget::Name(n) => Some(s.session.project.pattern(n).and_then(|p| p.color)),
            BoxTarget::Rack(crate::rack::RBox::Channel(r)) => {
                Some(s.session.project.channels.get(r).and_then(|c| c.color))
            }
            BoxTarget::Rack(crate::rack::RBox::ColorSel) => Some(
                s.rack
                    .sel
                    .first()
                    .and_then(|&r| s.session.project.channels.get(r))
                    .and_then(|c| c.color),
            ),
            _ => None,
        };
        if b.color_edit.is_some() {
            let preview = pt::parse_rgb(&b.text).map_or(Color::rgb(0x444444), rgb);
            ui.c.fill_rect(
                Rect::new(r.right() - 22.0, r.y + 4.0, 18.0, r.h - 8.0),
                preview,
            );
        } else if let Some(col) = tab_col {
            let col = col.map_or(Color::rgb(0x925755), rgb);
            let hint = if named {
                "Pattern colour"
            } else {
                "Channel colour"
            };
            colour_tab(ui, r, col, hint);
        }
        if b.suggestions {
            let cols: Vec<Vec<String>> = std::iter::once(s.pat_ui.recent.clone())
                .chain(
                    WORDS
                        .iter()
                        .map(|c| c.iter().map(|w| w.to_string()).collect()),
                )
                .collect();
            let rows = cols.iter().map(Vec::len).max().unwrap_or(0) as f32;
            let p = Rect::new(
                r.x,
                r.bottom(),
                SUG_W * cols.len() as f32 + 2.0,
                rows * SUG_ROW + 2.0,
            );
            let key = crate::motion::key(("pat_suggestions", p.x.to_bits(), p.y.to_bits()));
            crate::views::animated_menu(ui, s, key, p, (p.x, p.y), 1.0, |ui| {
                panel(ui, p, t.menu_pop);
                ui.hit(p, Action::Pat(Hit::Inside), "");
                for (ci, col) in cols.iter().enumerate() {
                    let cx = p.x + 1.0 + ci as f32 * SUG_W;
                    if ci > 0 {
                        ui.c.fill_rect(
                            Rect::new(cx - 1.0, p.y + 1.0, 1.0, p.h - 2.0),
                            t.menu_pop_head,
                        );
                    }
                    for (ri, w) in col.iter().enumerate() {
                        let rr =
                            Rect::new(cx, p.y + 1.0 + ri as f32 * SUG_ROW, SUG_W - 1.0, SUG_ROW);
                        if ui.hit(rr, Action::Pat(Hit::Suggest(ci, ri)), "Use this name") {
                            ui.c.fill_rect(rr, t.menu_pop_hi);
                        }
                        ui.c.text_clip(
                            Font::new(13),
                            rr.x + 6.0,
                            rr.y + 1.0,
                            rr.w - 8.0,
                            t.menu_pop_text,
                            w,
                        );
                    }
                }
            });
        }
        if b.palette {
            let (w, h) = (SW * 10.0 + 2.0, SW * 2.0 + 26.0);
            let x = (r.right() - w).clamp(0.0, (s.screen.0 - w).max(0.0));
            let y = if r.bottom() + h <= s.screen.1 {
                r.bottom()
            } else {
                (r.y - h).max(0.0)
            };
            let p = Rect::new(x, y, w, h);
            let key = crate::motion::key(("pat_palette", p.x.to_bits(), p.y.to_bits()));
            crate::views::animated_menu(ui, s, key, p, (p.right(), p.y), 1.0, |ui| {
                ui.c.fill_rect(p, t.menu_pop);
                ui.hit(p, Action::Pat(Hit::Inside), "");
                for (i, &c) in SWATCHES.iter().enumerate() {
                    let sr = Rect::new(
                        p.x + 1.0 + (i % 10) as f32 * SW,
                        p.y + 1.0 + (i / 10) as f32 * SW,
                        SW,
                        SW,
                    );
                    let hov = ui.hit(sr, Action::Pat(Hit::Swatch(i)), "Set the colour");
                    ui.c.fill_rect(sr.inset(2.0), Color::rgb(c));
                    if hov {
                        ui.c.stroke_rrect(sr.inset(1.0), 0.0, 1.0, t.glyph);
                    }
                }
                let custom = Rect::new(p.x + 2.0, p.y + SW * 2.0 + 2.0, p.w - 4.0, 22.0);
                let hov = ui.hit(
                    custom,
                    Action::Pat(Hit::CustomColor),
                    "Enter a specific RGB colour",
                );
                if hov {
                    ui.c.fill_rect(custom, t.menu_pop_hi);
                }
                ui.c.text_center(Font::new(13), custom, t.menu_pop_text, "Custom color...");
            });
        }
        if let Some(edit) = &b.color_edit {
            let (bounds, sv, hue) = color_edit_rects(r, s.screen);
            panel(ui, bounds, Color::rgb(BG));
            ui.hit(bounds, Action::Pat(Hit::Inside), "");
            ui.hit(sv, Action::Pat(Hit::ColorSv), "Saturation and brightness");
            ui.hit(hue, Action::Pat(Hit::ColorHue), "Hue");
            crate::views::color_picker::paint(ui, sv, hue, edit.hsv);
        }
    }
    if s.pat_ui.confirm {
        let (w, h) = (380.0, 120.0);
        let r = Rect::new(
            ((s.screen.0 - w) / 2.0).round(),
            ((s.screen.1 - h) / 2.0).round(),
            w,
            h,
        );
        ui.c.fill_rect(
            Rect::new(0.0, 0.0, s.screen.0, s.screen.1),
            Color::rgb(0).with_alpha(80),
        );
        ui.hit(
            Rect::new(0.0, 0.0, s.screen.0, s.screen.1),
            Action::Swallow,
            "",
        );
        panel(ui, r, Color::rgb(BG));
        ui.hit(r, Action::Pat(Hit::Inside), "");
        ui.c.text(Font::new(13), r.x + 12.0, r.y + 8.0, t.glyph_dim, "Confirm");
        // spec: ui/channel-rack.md §18 (channels), ui/pattern-menu.md (patterns)
        let msg = match &s.rack.pending_delete {
            // spec: ui/unused-channels.md §4
            Some(rows) if s.rack.purging => {
                format!(
                    "{} unused audio clip channel(s) are about to be deleted.",
                    rows.len()
                )
            }
            Some(rows) if rows.len() == 1 => {
                "The selected channel is about to be deleted.".to_string()
            }
            Some(rows) => format!(
                "The {} selected channels are about to be deleted.",
                rows.len()
            ),
            None => format!(
                "{} is about to be deleted.",
                pt::name_of(&s.session, s.pattern().max(1))
            ),
        };
        ui.c.text_clip(font, r.x + 12.0, r.y + 40.0, r.w - 24.0, t.glyph, &msg);
        // spec: ui/settings-choices.md "Hints and warnings: Manage messages and Project data size warning (2026-10-16)"
        super::remember_check(
            ui,
            r.x + 12.0,
            r.bottom() - 22.0,
            s.pat_ui.remember,
            Action::Pat(Hit::ConfirmRemember),
        );
        for (i, (label, hit)) in [("Ok", Hit::ConfirmOk), ("Cancel", Hit::ConfirmCancel)]
            .into_iter()
            .enumerate()
        {
            let br = Rect::new(
                r.right() - 180.0 + i as f32 * 86.0,
                r.bottom() - 34.0,
                80.0,
                24.0,
            );
            let hov = ui.hit(br, Action::Pat(hit), label);
            ui.c.fill_rrect(br, rb, if hov { t.menu_pop_hi } else { t.menu_pop });
            let lw = ui.c.text_width(font, label);
            ui.c.text(font, br.x + (br.w - lw) / 2.0, br.y + 4.0, t.glyph, label);
        }
    }
}

fn color_edit_rects(name: Rect, screen: (f32, f32)) -> (Rect, Rect, Rect) {
    let (w, h) = (224.0, 124.0);
    let x = name.right().min(screen.0).max(w) - w;
    let y = if name.bottom() + h <= screen.1 {
        name.bottom()
    } else {
        (name.y - h).max(0.0)
    };
    let panel = Rect::new(x, y, w, h);
    let sv = Rect::new(x + 8.0, y + 8.0, 184.0, 108.0);
    let hue = Rect::new(x + 200.0, y + 8.0, 16.0, 108.0);
    (panel, sv, hue)
}
