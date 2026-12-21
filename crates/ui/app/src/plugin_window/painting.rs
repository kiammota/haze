// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Frame, title bar and channel strip painting.

use std::f32::consts::PI;

use super::*;
use ui::tabler as tb;
use ui::{Canvas, Color, Font};

pub fn page_tabler(p: PageIcon) -> &'static tb::TablerIcon {
    match p {
        PageIcon::Plugin => &tb::PLUG,
        PageIcon::Sample => &tb::WAVE_SINE,
        PageIcon::Envelope => &tb::TIMELINE,
    }
}

pub fn icon_at(c: &mut Canvas, t: &tb::TablerIcon, cx: f32, cy: f32, size: f32, col: Color) {
    c.icon(t, Rect::new(cx - size / 2.0, cy - size / 2.0, size, size), col);
}

// Share the shaped title font and glyph cache across plugin frames on the UI thread.
thread_local! {
    static TITLE_TEXT: std::cell::RefCell<(ui::typography::TextRenderer, ui::typography::FontId)> =
        std::cell::RefCell::new({
            let mut renderer = ui::typography::TextRenderer::default();
            let font = renderer.fonts_mut().register_bytes(ui::typography::BUNDLED_UI_FONT)
                .expect("bundled UI font must be valid")[0];
            (renderer, font)
        });
}

fn title_width(c: &mut Canvas, text: &str) -> f32 {
    let scale = c.scale();
    TITLE_TEXT.with(|cache| {
        let (renderer, font) = &mut *cache.borrow_mut();
        renderer
            .line(*font, text, 13.0 * scale, &[])
            .map(|line| line.advance / scale)
            .unwrap_or_else(|_| c.text_width(title_font(), text))
    })
}

fn title_text(c: &mut Canvas, x: f32, y: f32, width: f32, color: Color, text: &str) {
    if width <= 0.0 {
        return;
    }
    let height = c.line_height(title_font());
    c.push_clip(Rect::new(x - 2.0, y - 4.0, width + 2.0, height + 8.0));
    let drawn = TITLE_TEXT.with(|cache| {
        let (renderer, font) = &mut *cache.borrow_mut();
        c.shaped_text(renderer, *font, 13.0, &[], x, y, color, text).is_ok()
    });
    if !drawn {
        c.text(title_font(), x, y, color, text);
    }
    c.pop_clip();
}

/// The title bar's text font (FL: 8 px cap height, baseline under row 18).
pub fn title_font() -> Font {
    Font::new(13)
}

pub fn paint(c: &mut Canvas, st: &State) {
    let (w, h) = st.size();
    c.begin_frame(None);
    c.clear(c_frame());
    // 1 px outline around the window, a lighter line under its top edge.
    for r in [
        Rect::new(0.0, 0.0, w, 1.0),
        Rect::new(0.0, h - 1.0, w, 1.0),
        Rect::new(0.0, 0.0, 1.0, h),
        Rect::new(w - 1.0, 0.0, 1.0, h),
    ] {
        c.fill_rect(r, c_outline());
    }
    c.fill_rect(Rect::new(1.0, 1.0, w - 2.0, 1.0), c_top_light());
    title_bar(c, st, w);
    if st.strip {
        strip(c, st, w);
    }
    // The editor's 1 px outline; the plugin's own window covers the inside.
    let ay = st.area_y();
    c.fill_rect(Rect::new(BORDER - 1.0, ay - 1.0, w - 2.0 * BORDER + 2.0, h - ay - BORDER + 2.0), c_editor_line());
    let a = Rect::new(BORDER, ay, w - 2.0 * BORDER, h - ay - BORDER);
    c.fill_rect(a, c_body());
    if st.misc {
        match &st.info.misc {
            Some(v) => crate::misc_page::paint(c, &theme::current(), a.x, a.y, v, &st.misc_ui),
            None => c.text_center(Font::new(16), a, c_grey(), "No channel settings here"),
        }
    }
}

/// Title bar, left to right: menu arrow, gear (boxed while the strip is shown), channel name, "(mixer target)", the
/// plugin's hint; right side: Presets box with previous / next arrows, minimize, close.
pub fn title_bar(c: &mut Canvas, st: &State, w: f32) {
    icon_at(c, &tb::CARET_RIGHT, 14.4, 15.5, 15.4, c_arrow());
    let g = GEAR_RECT;
    let lemon = ui::kit::lemon::on(&theme::current());
    if st.strip && lemon {
        // Lemon (spec: ui/lemon-design.md §11): the gear is a lit rounded square while the strip shows.
        ui::kit::lemon::lit(c, g, 6.0, false);
    } else if st.strip {
        c.stroke_rrect(Rect::new(g.x + 1.0, g.y + 1.0, g.w - 2.0, g.h - 2.0), 3.5, 2.0, c_gear_on());
    }
    let gear = if st.strip && lemon {
        ui::kit::lemon::ink_on_lemon()
    } else if st.strip {
        c_gear_on()
    } else {
        c_icon()
    };
    icon_at(c, &tb::SETTINGS_FILLED, g.cx(), g.cy(), 18.4, gear);
    let p = presets_rect(st);
    let f = title_font();
    // The title row is centred on y 15.5 (the gear, the carets and the icon).
    let ty = (15.5 - c.cap_mid(f)).round();
    let mut nx = 48.0;
    if let Some(i) = st.info.icon {
        crate::icons::draw(c, i, Rect::new(nx, 8.0, 15.0, 15.0), c_text());
        nx += 21.0;
    }
    let room = (p.x - 8.0 - nx).max(0.0);
    let name = crate::project_plugins::display_name(&st.info.name);
    let nw = title_width(c, &name).min(room);
    title_text(c, nx, ty, room, c_text(), &name);
    let target = format!("({})", st.info.target);
    let tx = nx + nw + title_width(c, " ");
    let troom = (p.x - 8.0 - tx).max(0.0);
    title_text(c, tx, ty, troom, c_grey(), &target);
    let tw = title_width(c, &target).min(troom);
    let off = st.off_hint.map(crate::app::off_text).or_else(|| st.box_hint.map(|k| st.box_text(k)));
    let hint = if let Some(o) = &off {
        o
    } else if st.misc {
        &st.misc_ui.hint
    } else {
        &st.hint
    };
    if !hint.is_empty() {
        let hx = tx + tw + 14.0;
        let hf = Font::new(12);
        let hy = (19.0 - c.ascent(hf)).round();
        // A tab splits the hint: the part after it sits right-aligned before the Presets box (spec: plugins/host-link.md).
        let (left, right) = hint.split_once('\t').unwrap_or((hint, ""));
        let end = p.x - 8.0;
        let rw = if right.is_empty() { 0.0 } else { c.text_width(hf, right).min((end - hx).max(0.0)) };
        if rw > 0.0 {
            c.text_clip(hf, end - rw, hy, rw, c_caption(), right);
        }
        c.text_clip(hf, hx, hy, (end - rw - 10.0 - hx).max(0.0), c_caption(), left);
    }
    // Presets box: the loaded preset's name, or "Presets" (spec: plugins/presets.md).
    c.fill_rrect(p, if lemon { 6.0 } else { 3.0 }, c_presets());
    c.text_clip(f, p.x + 9.0, ty, p.w - 9.0 - 31.0, c_text(), st.preset.as_deref().unwrap_or("Presets"));
    icon_at(c, &tb::CARET_LEFT, p.right() - 22.2, 15.5, 18.9, c_icon());
    icon_at(c, &tb::CARET_RIGHT, p.right() - 7.8, 15.5, 18.9, c_icon());
    let mw = max_w(st);
    c.icon_stroke(&tb::MINUS, Rect::new(w - 39.5 - mw, 7.0, 12.0, 12.0), c_icon(), 2.0);
    if mw > 0.0 {
        c.icon(&tb::SQUARES, Rect::new(w - 40.0, 9.0, 13.0, 13.0), c_icon());
    }
    c.icon_stroke(&tb::X, Rect::new(w - 22.25, 7.75, 15.5, 15.5), c_icon(), 1.6);
}

pub fn strip(c: &mut Canvas, st: &State, w: f32) {
    // Strip box with a 1 px outline (its bottom edge is the editor's outline).
    let (dx, dy) = (w - STRIP_RIGHT, TITLE_H - 24.0);
    c.fill_rect(Rect::new(BORDER - 1.0, TITLE_H, w - 2.0 * BORDER + 2.0, STRIP_H), c_strip_line());
    c.fill_rect(Rect::new(BORDER, TITLE_H + 1.0, w - 2.0 * BORDER, STRIP_H - 1.0), c_strip());
    // Page tabs, then the Misc wrench (always the last tab).
    let n = st.pages.len();
    for i in 0..=n {
        let cell = tab_rect(i);
        let active = if i == n { st.misc } else { !st.misc && st.page == i };
        if active && ui::kit::lemon::on(&theme::current()) {
            c.fill_rrect(cell.inset(2.0), 6.0, c_body());
        } else if active {
            c.fill_rect(cell, c_body());
        }
        let col = if active { theme::current().a(0x49f1b1) } else { c_icon() };
        let t = if i == n { &tb::TOOL } else { page_tabler(st.pages[i]) };
        icon_at(c, t, cell.cx(), cell.cy(), 26.0, col);
    }
    // ON LED.
    let (lx, ly) = (349.0 + dx, 43.0 + dy);
    ui::kit::led(c, &theme::current(), lx, ly, 7.5, ui::kit::State::NORMAL.with_on(st.info.enabled));
    caption(c, lx, "ON");
    let at = |r: Rect| Rect::new(r.x, r.y - 35.0 + 32.0 + dy, r.w, r.h);
    value_box(c, at(range_box(dx)), &st.info.range.to_string());
    for (k, x, cap) in [(Knob::Pan, 383.0, "PAN"), (Knob::Vol, 417.0, "VOL"), (Knob::Pitch, 455.0, "PITCH")] {
        // Indicator dots: pan teal, volume green, pitch red.
        let dot = theme::current().a(match k {
            Knob::Pan => 0x43aebd,
            Knob::Vol => 0x47f49a,
            _ => 0xbb465f,
        });
        knob(c, x + dx, 43.0 + dy, st.knob_value(k), k != Knob::Vol, dot);
        caption(c, if k == Knob::Pitch { x + dx - 3.0 } else { x + dx }, cap);
    }
    let lemon = lemon_look();
    caption(c, if lemon { range_rect(dx).cx() } else { 484.0 + dx }, "RANGE");
    let track = if st.info.track == 0 { "M".to_string() } else { st.info.track.to_string() };
    value_box(c, at(track_rect(dx)), &track);
    caption(c, if lemon { track_rect(dx).cx() } else { 537.0 + dx }, "TRACK");
    // Greyed out (`strip_off`): from ON on in an effect's window.
    if !st.channel() {
        c.fill_rect(
            Rect::span(334.0 + dx, 561.0 + dx, TITLE_H + 2.0, TITLE_H + STRIP_H - 1.0),
            c_strip().with_alpha(crate::app::OFF_VEIL),
        );
    }
}

pub fn caption(c: &mut Canvas, cx: f32, s: &str) {
    let f = Font::condensed(9, 4).bold();
    let w = c.text_width(f, s);
    c.text(f, (cx - w / 2.0).round(), TITLE_H + 33.0, c_caption(), s);
}

pub fn knob(c: &mut Canvas, cx: f32, cy: f32, v: f32, bipolar: bool, dot: Color) {
    let r = 11.0;
    let p = theme::current();
    if ui::kit::lemon::on(&p) {
        let look = ui::kit::KnobLook::Mixer { halo: r + 4.0, arc: true };
        return ui::kit::knob(c, &p, cx, cy, r, v, bipolar, look, ui::kit::State::NORMAL);
    }
    c.fill_circle(cx, cy, r + 4.0, theme::current().s(0x191c1f));
    c.fill_circle(cx, cy, r + 3.0, theme::current().s(0x23262a));
    c.fill_circle(cx, cy, r + 1.5, theme::current().s(0x191c1f));
    c.fill_rect_gradient(
        Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r),
        theme::current().s(0x4e5154),
        theme::current().s(0x14171a),
        r,
    );
    c.fill_rect_gradient(
        Rect::new(cx - r + 1.6, cy - r + 1.2, 2.0 * r - 3.2, 2.0 * r - 3.2),
        theme::current().s(0x2a2d30),
        theme::current().s(0x1a1d20),
        r - 1.6,
    );
    let half = 175.0 * PI / 180.0;
    let ang = |v: f32| -half + 2.0 * half * v.clamp(0.0, 1.0);
    let (a, from) = (ang(v), if bipolar { 0.0 } else { ang(0.0) });
    if (a - from).abs() > 0.01 {
        let (s, e) = if a > from { (from, a) } else { (a, from) };
        c.arc(cx, cy, r + 2.5, s - PI / 2.0, e - s, 2.0, c_green());
    }
    c.fill_circle(cx + (r - 5.0) * a.sin(), cy - (r - 5.0) * a.cos(), 1.4, dot);
}

pub fn value_box(c: &mut Canvas, r: Rect, s: &str) {
    let p = theme::current();
    let lemon = ui::kit::lemon::on(&p);
    if lemon {
        use theme::design::lemon as brand;
        let well = p.brand_lit(brand::COLORED_DARK);
        ui::kit::lemon::outlined(c, r, 4.0, well.shade(-0.25), well);
    } else {
        c.fill_rrect(r, 4.0, Color::rgb(0x631d25));
        c.fill_rect_gradient(r.inset(1.0), Color::rgb(0x8d434b), Color::rgb(0x833941), 3.0);
    }
    // Classic: FL's large digits, right-aligned; Lemon: smaller digits centred in the box.
    let f = if lemon { Font::light(18, 0) } else { Font::light(22, 0) };
    let w = c.text_width(f, s);
    let lh = c.line_height(f);
    let ink = if lemon { p.brand_lit(theme::design::lemon::HIGHLIGHT) } else { Color::rgb(0xe8dfe2) };
    let x = if lemon { (r.cx() - w / 2.0).round() } else { r.right() - 11.0 - w };
    c.text(f, x, (r.cy() - lh / 2.0).round(), ink, s);
}
