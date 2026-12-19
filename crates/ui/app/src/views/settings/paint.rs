// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Samrat Dutta
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub fn paint(ui: &mut Ui, s: &State) {
    let st = &s.settings;
    let r = rect(s);
    let t = ui.t;
    ui.hit(r, Action::Settings(SAct::Body), "");
    // Shadow, frame, title bar.
    let lemon = crate::views::lemon(ui);
    if lemon {
        // Lemon (spec: ui/lemon-design.md §10): rounded window, pill tabs, rounded groups and square checks.
        ui.c.fill_rrect(r.outset(4.0), lk::r_panel(t) + 4.0, Color::rgb(0).with_alpha(50));
        if t.style.borderless {
            lk::panel(ui.c, r, lk::r_panel(t), t.s(0x2b2d30));
        } else {
            lk::outlined(ui.c, r, lk::r_panel(t), t.s(0x1c1e21), t.s(0x2b2d30));
        }
        ui.c.fill_rrect(Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, TABS_B - 1.0), lk::r_panel(t) - 1.0, t.s(0x25272a));
        ui.c.fill_rect(Rect::new(r.x + 1.0, r.y + TABS_B - lk::r_panel(t), r.w - 2.0, lk::r_panel(t)), t.s(0x25272a));
    } else {
        ui.c.fill_rrect(r.outset(4.0), 6.0, Color::rgb(0).with_alpha(50));
        if t.style.borderless {
            ui.c.fill_rect(r, t.s(0x2b2d30));
            ui.c.fill_rect(Rect::new(r.x, r.y, r.w, TABS_B), t.s(0x25272a));
        } else {
            ui.c.fill_rect(r, t.s(0x4a5056));
            ui.c.fill_rect(r.inset(1.0), t.s(0x2b2d30));
            ui.c.fill_rect(Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, TABS_B - 1.0), t.s(0x25272a));
        }
    }
    // The title bar drags the window; the close button and the tabs take their clicks above it.
    ui.hit(Rect::new(r.x, r.y, r.w, CAPTION_H), Action::Settings(SAct::Caption), "Drag to move the window");
    ui.c.icon(&ui::tabler::SETTINGS, Rect::new(r.x + 7.0, r.y + 7.0, 16.0, 16.0), t.text_dim);
    let (_, title, _) = TABS[st.tab.min(TABS.len() - 1)];
    ui.c.text_mid(Font::new(13), r.x + 28.0, r.y + 15.0, t.text, &format!("Settings - {title}"));
    let x = Rect::new(r.right() - 26.0, r.y + 5.0, 20.0, 20.0);
    let hov = crate::views::close_button(ui, x, x, Action::Settings(SAct::Close), "Close");
    ui.c.icon(&ui::tabler::X, x.inset(3.0), if hov { t.tx(0xffffff) } else { t.text });
    // Tabs (spec §2): active text coloured by group.
    let font = Font::new(13);
    let rects = tab_rects(ui, r);
    for (i, &(label, _, grp)) in TABS.iter().enumerate() {
        let tr = rects[i];
        let hov = ui.hit(tr, Action::Settings(SAct::Tab(i)), TABS[i].1);
        let on = i == st.tab;
        let body = if on { t.s(0x1d1e1f) } else { t.s(0x222425) };
        if lemon {
            let pill = Rect::new(tr.x, tr.y + 2.0, tr.w, tr.h - 6.0);
            if on {
                lk::lit_in(ui.c, ui.t, pill, lk::r_btn(t), hov);
            } else {
                ui.c.fill_rrect(pill, lk::r_btn(t), if hov { t.button_hi } else { body });
            }
        } else {
            ui.c.fill_rect(tr, body);
            for k in 0..7 {
                // slanted right edge
                let k = k as f32;
                ui.c.fill_rect(Rect::new(tr.right() + k, tr.y + 2.0 + k * 4.0, 1.0, tr.h - 2.0 - k * 4.0), body);
            }
        }
        let col = if on && lemon {
            lk::ink_on_lit(ui.t)
        } else if on {
            match grp {
                0 => t.a(0x2da2ff),
                1 => t.h(0xfdc13d),
                _ => t.a(0xbeff3c),
            }
        } else if hov {
            t.glyph
        } else {
            t.text
        };
        let lh = ui.c.line_height(font);
        let ty = if lemon { tr.cy() - 2.0 } else { tr.cy() };
        ui.c.text(font, tr.x + 10.0, (ty - lh / 2.0).round(), col, label);
    }
    if !t.style.borderless {
        ui.c.fill_rect(Rect::new(r.x + 1.0, r.y + TABS_B, r.w - 2.0, 1.0), t.s(0x4a5056));
    }
    // Page.
    let area = Rect::new(r.x + 1.0, r.y + TABS_B + 1.0, r.w - 2.0, r.h - TABS_B - 3.0);
    let total = content_h(s);
    let scroll = st.scroll.min((total - area.h).max(0.0)).max(0.0);
    ui.c.push_clip(area);
    let mut y = area.y + 7.0 - scroll;
    for gr in page(st.tab, s) {
        let open = group_open(st, &gr);
        let h = group_h(&gr, open);
        if y + h > area.y && y < area.bottom() {
            paint_group(ui, s, &gr, Rect::new(r.x + GX, y, GW, h), open, area);
        }
        y += h + 6.0;
    }
    ui.c.pop_clip();
    if total > area.h {
        let track = Rect::new(area.right() - 10.0, area.y + 4.0, 7.0, area.h - 8.0);
        crate::views::scrollbar(ui, track, true, scroll, area.h, total, crate::app::Scroll::Settings);
    }
    if let Some(p) = st.picker.as_ref().filter(|_| st.tab == THEME) {
        picker(ui, s, p, r);
    }
    if let Some(e) = st.name_edit.as_ref().filter(|_| st.tab == THEME) {
        name_panel(ui, s, e, r);
    }
    if let Some(e) = s.midi.curve.as_ref().filter(|_| st.tab == MIDI) {
        crate::views::midi_page::paint_curve(ui, e, r);
    }
}

/// The name panel over the Theme page (`crate::theme_library`): a title, the name box (not for Delete), OK and Cancel.
fn name_panel(ui: &mut Ui, s: &State, e: &crate::theme_library::NameEdit, win: Rect) {
    let t = ui.t;
    let (panel, field, ok, cancel) = crate::theme_library::name_rects(e, win);
    let lemon = crate::views::lemon(ui);
    let rad = if lemon { lk::r_panel(t) } else { 0.0 };
    ui.hit(panel, Action::Settings(SAct::NameBody), "");
    ui.c.fill_rrect(panel.outset(3.0), rad + 3.0, Color::rgb(0).with_alpha(70));
    ui.c.fill_rrect(panel, rad, t.s(0x1c1e21));
    ui.c.fill_rrect(panel.inset(1.0), (rad - 1.0).max(0.0), t.s(0x2b2d30));
    ui.c.text_clip(Font::new(13).bold(), panel.x + 10.0, panel.y + 9.0, panel.w - 20.0, t.text, &e.target.title(s));
    if e.target.typed() {
        kit::sunken(ui.c, t, field, t.s(0x141516));
        let f = LABEL;
        let lh = ui.c.line_height(f);
        let inner = Rect::new(field.x + 6.0, field.y + 2.0, field.w - 12.0, field.h - 4.0);
        let y = (field.cy() - lh / 2.0).round();
        let style = crate::line_edit::Style {
            font: f,
            text: t.text,
            sel_bg: if lemon { t.brand_sel(theme::design::lemon::COLORED_DARK) } else { t.a(0x2d5a8c) },
            sel_text: None,
            caret: t.text,
            caret_w: 1.0,
            sel_pad_x: 1.0,
            sel_inset_y: 1.0,
            caret_inset_y: 1.0,
        };
        crate::line_edit::draw(ui, style, inner, y, &e.text.text, e.text.caret, e.text.resolved_anchor(), true, None);
    } else {
        ui.c.text_clip(
            Font::new(13),
            field.x,
            field.y + 4.0,
            field.w,
            t.text_dim,
            "The file goes from your themes folder.",
        );
    }
    for (b, act, label, hint) in
        [(ok, SAct::NameOk, e.target.ok(), "Enter"), (cancel, SAct::NameCancel, "Cancel", "Esc")]
    {
        let hov = ui.hit(b, Action::Settings(act), hint);
        if lemon {
            lk::outlined(ui.c, b, lk::r_btn(t), t.s(0x161819), lk::face(t.s(0x2a2d2f), kit::State::hover(hov)));
        } else {
            kit::bordered(ui.c, b, 2.0, t.s(0x161819), kit::face(t.s(0x212425), kit::State::hover(hov)));
        }
        ui.c.text_center(Font::new(13), b, if hov { t.glyph } else { t.text }, label);
    }
}

/// A circle of radius `r` split into equal slices of `colours`, the first from the bottom round by the left.
pub(super) fn pie(c: &mut ui::Canvas, cx: f32, cy: f32, r: f32, colours: &[Color]) {
    let n = colours.len();
    if n <= 1 {
        return c.fill_circle(cx, cy, r, colours.first().copied().unwrap_or(Color::rgb(0)));
    }
    let tau = std::f32::consts::TAU;
    for (k, col) in colours.iter().enumerate() {
        let a0 = tau / 4.0 + k as f32 * tau / n as f32;
        let steps = (48 / n).max(4);
        let mut pts = vec![(cx, cy)];
        pts.extend((0..=steps).map(|j| {
            let a = a0 + j as f32 / steps as f32 * tau / n as f32;
            (cx + r * a.cos(), cy + r * a.sin())
        }));
        c.fill_polygon(&pts, *col);
    }
}

/// Theme ▸ Adjustments' colour picker (`crate::theme_adjust`), over the page: a saturation / brightness square, a hue
/// strip, the new colour over the old one with its hex value, Revert, and chips for circles with several colours.
fn picker(ui: &mut Ui, s: &State, p: &crate::theme_adjust::Picker, win: Rect) {
    use crate::theme_adjust::{self as adj, from_hsv, SWATCHES};
    let t = ui.t;
    let text = adj::applied_text(s, t.style.design);
    let parts = adj::parts(&text, p.swatch);
    let rr = adj::picker_rects(p, parts.len(), win);
    let lemon = crate::views::lemon(ui);
    let rad = if lemon { lk::r_panel(t) } else { 0.0 };
    ui.hit(rr.panel, Action::Settings(SAct::PickBody), "");
    ui.c.fill_rrect(rr.panel.outset(3.0), rad + 3.0, Color::rgb(0).with_alpha(70));
    ui.c.fill_rrect(rr.panel, rad, t.s(0x1c1e21));
    ui.c.fill_rrect(rr.panel.inset(1.0), (rad - 1.0).max(0.0), t.s(0x2b2d30));
    let title = match parts.get(p.part) {
        Some(part) if parts.len() > 1 => format!("{} colour {}", SWATCHES[p.swatch], part.label.to_lowercase()),
        _ => format!("{} colour", SWATCHES[p.swatch]),
    };
    ui.c.text(Font::new(13).bold(), rr.panel.x + 10.0, rr.panel.y + 9.0, t.text, &title);
    let hov = crate::views::close_button(ui, rr.close, rr.close, Action::Settings(SAct::PickClose), "Close (Esc)");
    ui.c.icon(&ui::tabler::X, rr.close.inset(3.0), if hov { t.tx(0xffffff) } else { t.text });
    for (k, (b, part)) in rr.chips.iter().zip(&parts).enumerate() {
        let hov = ui.hit(*b, Action::Settings(SAct::PickPart(k as u8)), "Pick this colour");
        let frame = if k == p.part {
            if lemon { t.brand_sel(theme::design::lemon::MAIN) } else { t.a(0x2d7cd0) }
        } else if hov {
            t.s(0x8a8c8e)
        } else {
            t.s(0x161819)
        };
        ui.c.fill_rrect(*b, 4.0, frame);
        ui.c.fill_rrect(b.inset(2.0), 3.0, part.colour);
        let ink = if part.colour.hsl().2 > 0.55 { Color::rgb(0x111111) } else { Color::rgb(0xf2f2f2) };
        ui.c.text_center(Font::new(12), *b, ink, &part.label);
    }
    // Saturation left to right, brightness bottom to top, at the picked hue; a ring marks the colour.
    let (w, h) = (48usize, 36usize);
    let sv: Vec<u32> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let c = from_hsv([p.hsv[0], x as f32 / (w - 1) as f32, 1.0 - y as f32 / (h - 1) as f32]);
            u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)
        })
        .collect();
    ui.hit(rr.sv, Action::Settings(SAct::PickSv), "Saturation (left to right) and brightness (bottom to top)");
    ui.c.image(rr.sv, w, h, &sv);
    let (mx, my) = (rr.sv.x + p.hsv[1] * rr.sv.w, rr.sv.y + (1.0 - p.hsv[2]) * rr.sv.h);
    ui.c.stroke_circle(mx, my, 5.0, 1.5, Color::rgb(0));
    ui.c.stroke_circle(mx, my, 4.0, 1.5, Color::rgb(0xffffff));
    let hue: Vec<u32> = (0..64)
        .map(|y| {
            let c = from_hsv([y as f32 / 63.0 * 360.0, 1.0, 1.0]);
            u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)
        })
        .collect();
    ui.hit(rr.hue, Action::Settings(SAct::PickHue), "Hue");
    ui.c.image(rr.hue, 1, 64, &hue);
    let hy = (rr.hue.y + p.hsv[0] / 360.0 * rr.hue.h).round();
    ui.c.fill_rect(Rect::new(rr.hue.x - 2.0, hy - 2.0, rr.hue.w + 4.0, 4.0), Color::rgb(0));
    ui.c.fill_rect(Rect::new(rr.hue.x - 1.0, hy - 1.0, rr.hue.w + 2.0, 2.0), Color::rgb(0xffffff));
    // New colour over the old one (a click goes back to it), the hex value, Revert.
    let new = from_hsv(p.hsv);
    let before = p.before.clone().unwrap_or_else(|| theme::design::default_text(t.style.design));
    let old = adj::parts(&before, p.swatch).get(p.part).map_or(new, |q| q.colour);
    ui.c.fill_rect(rr.new, new);
    ui.hit(rr.old, Action::Settings(SAct::PickRevert), "The colour before: click to go back to it");
    ui.c.fill_rect(rr.old, old);
    ui.c.stroke_rrect(Rect::new(rr.new.x, rr.new.y, rr.new.w, rr.old.bottom() - rr.new.y), 0.0, 1.0, t.s(0x161819));
    let hex = format!("#{:02x}{:02x}{:02x}", new.r, new.g, new.b);
    ui.c.text_center(Font::new(13), Rect::new(rr.new.x, rr.old.bottom() + 4.0, rr.new.w, 20.0), t.text, &hex);
    let b = rr.revert;
    let hov = ui.hit(b, Action::Settings(SAct::PickRevert), "Back to the colours from before the picker opened");
    if lemon {
        lk::outlined(ui.c, b, lk::r_btn(t), t.s(0x161819), lk::face(t.s(0x2a2d2f), kit::State::hover(hov)));
    } else {
        kit::bordered(ui.c, b, 2.0, t.s(0x161819), kit::face(t.s(0x212425), kit::State::hover(hov)));
    }
    ui.c.text_center(Font::new(13), b, if hov { t.glyph } else { t.text }, "Revert");
}

/// Tab rects in window `r`: text width + 10 px each side, 11 px apart, 15 px more between groups. When that is wider
/// than the window (eleven tabs since Recording), the sides narrow first, to 4 px, then the gaps, to 8 px (Citrus's
/// slanted edges need 7), so About stays inside.
fn tab_rects(ui: &mut Ui, r: Rect) -> Vec<Rect> {
    let font = Font::new(13);
    let texts: Vec<f32> = TABS.iter().map(|t| ui.c.text_width(font, t.0)).collect();
    let n = TABS.len() as f32;
    let groups = TABS.windows(2).filter(|w| w[0].2 != w[1].2).count() as f32;
    // 3 px margins, and room for the last tab's slanted edge.
    let room = r.w - 13.0 - texts.iter().sum::<f32>() - 15.0 * groups;
    let (side, gap) = {
        let over = (2.0 * 10.0 * n + 11.0 * (n - 1.0) - room).max(0.0);
        let side = (10.0 - over / (2.0 * n)).max(4.0);
        let over = (2.0 * side * n + 11.0 * (n - 1.0) - room).max(0.0);
        (side, (11.0 - over / (n - 1.0)).max(8.0))
    };
    let mut x = r.x + 3.0;
    let mut v = Vec::new();
    for (i, &(_, _, grp)) in TABS.iter().enumerate() {
        if i > 0 && TABS[i - 1].2 != grp {
            x += 15.0;
        }
        let w = texts[i] + 2.0 * side;
        v.push(Rect::new(x.round(), r.y + 34.0, w.round(), TABS_B - 34.0));
        x += w + gap;
    }
    v
}

fn paint_group(ui: &mut Ui, s: &State, gr: &Group, r: Rect, open: bool, clip: Rect) {
    let t = ui.t;
    let lemon = crate::views::lemon(ui);
    if !t.style.borderless {
        let edge = t.s(0x474d53);
        if lemon {
            lk::outlined(ui.c, r, lk::r_panel(t) - 2.0, edge, t.s(0x25272a));
        } else {
            ui.c.fill_rect(r, edge);
            ui.c.fill_rect(r.inset(1.0), t.s(0x25272a));
        }
    }
    let mut y = r.y + 8.0;
    if !gr.title.is_empty() {
        let f = Font::new(13).bold();
        let tw = ui.c.text_width(f, gr.title);
        ui.c.text(f, r.x + if lemon { 8.0 } else { 6.0 }, r.y + 4.0, t.accent, gr.title);
        if !gr.note.is_empty() {
            ui.c.text(Font::new(13), r.x + if lemon { 8.0 } else { 4.0 } + tw, r.y + 4.0, t.text_dim, gr.note);
        }
        if gr.fold {
            let bar = Rect::new(r.x, r.y, r.w, 26.0);
            if clip.contains(bar.cx(), bar.cy()) {
                ui.hit(bar, Action::Settings(SAct::Group(gr.title)), if open { "Fold" } else { "Unfold" });
            }
            kit::chevron(ui.c, r.right() - 10.0, r.y + 13.0, 4.0, if open { Dir::Up } else { Dir::Down }, t.text_dim);
        }
        y = r.y + 30.0;
    }
    if !open {
        return;
    }
    for row in &gr.rows {
        let h = row_h(row);
        if y + h > clip.y && y < clip.bottom() {
            paint_row(ui, s, gr.title, row, r, y, h);
        }
        y += h;
    }
}
