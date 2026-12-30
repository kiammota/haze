// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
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
    c.icon(
        t,
        Rect::new(cx - size / 2.0, cy - size / 2.0, size, size),
        col,
    );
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
        c.shaped_text(renderer, *font, 13.0, &[], x, y, color, text)
            .is_ok()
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
    c.fill_rect(
        Rect::new(
            BORDER - 1.0,
            ay - 1.0,
            w - 2.0 * BORDER + 2.0,
            h - ay - BORDER + 2.0,
        ),
        c_editor_line(),
    );
    let a = Rect::new(BORDER, ay, w - 2.0 * BORDER, h - ay - BORDER);
    c.fill_rect(a, c_body());
    if st.misc {
        match &st.info.misc {
            Some(v) => crate::misc_page::paint(c, &theme::current(), a.x, a.y, v, &st.misc_ui),
            None => c.text_center(Font::new(16), a, c_grey(), "No channel settings here"),
        }
    }
    let opacity = st.border_opacity();
    if st.maxed.is_none() {
        crate::views::paint_pointer_border(
            c,
            &theme::current(),
            Rect::new(0.0, 0.0, w, h),
            opacity,
        );
    }
}

/// Title bar, left to right: menu arrow, gear (boxed while the strip is shown), channel name, "(mixer target)", the
/// plugin's hint; right side: Presets box with previous / next arrows, minimize, maximize (when resizable), close.
pub fn title_bar(c: &mut Canvas, st: &State, w: f32) {
    let t = theme::current();
    let btn_state = |part: Part| -> (bool, bool) {
        let down = st.armed == Some(part) && st.hover == Some(part);
        let hov = st.hover == Some(part) || down;
        (hov, down)
    };

    let (menu_hov, menu_down) = btn_state(Part::Menu);
    ui::kit::title_button_back(c, &t, MENU_RECT, false, menu_hov, menu_down);
    let menu_col = ui::kit::title_button_ink(&t, false, menu_hov, menu_down, c_arrow());
    c.rotated_icon(
        &tb::CARET_RIGHT,
        Rect::new(14.4 - 7.7, 15.5 - 7.7, 15.4, 15.4),
        menu_col,
        st.menu_turn(),
    );

    let g = GEAR_RECT;
    let (gear_hov, gear_down) = btn_state(Part::Gear);
    ui::kit::title_button_back(c, &t, g, false, gear_hov, gear_down);
    if st.strip && !gear_hov {
        c.stroke_rrect(
            Rect::new(g.x + 1.0, g.y + 1.0, g.w - 2.0, g.h - 2.0),
            3.5,
            2.0,
            c_gear_on(),
        );
    }
    let gear_idle = if st.strip { c_gear_on() } else { c_icon() };
    let gear = ui::kit::title_button_ink(&t, false, gear_hov, gear_down, gear_idle);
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
    let nw = title_width(c, &st.info.name).min(room);
    title_text(c, nx, ty, room, c_text(), &st.info.name);
    let target = format!("({})", st.info.target);
    let tx = nx + nw + title_width(c, " ");
    let troom = (p.x - 8.0 - tx).max(0.0);
    title_text(c, tx, ty, troom, c_grey(), &target);
    let tw = title_width(c, &target).min(troom);
    let off = st
        .off_hint
        .map(crate::app::off_text)
        .or_else(|| st.box_hint.map(|k| st.box_text(k)));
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
        let rw = if right.is_empty() {
            0.0
        } else {
            c.text_width(hf, right).min((end - hx).max(0.0))
        };
        if rw > 0.0 {
            c.text_clip(hf, end - rw, hy, rw, c_caption(), right);
        }
        c.text_clip(
            hf,
            hx,
            hy,
            (end - rw - 10.0 - hx).max(0.0),
            c_caption(),
            left,
        );
    }

    // Presets box: the loaded preset's name, or "Presets" (spec: plugins/presets.md).
    c.fill_rrect(p, 3.0, c_presets());
    let (pre_hov, pre_down) = btn_state(Part::Presets);
    let pre_label_r = Rect::new(p.x, p.y, (p.w - 33.0).max(0.0), p.h);
    ui::kit::title_button_back(c, &t, pre_label_r, false, pre_hov, pre_down);
    let pre_text_col = ui::kit::title_button_ink(&t, false, pre_hov, pre_down, c_text());
    c.text_clip(
        f,
        p.x + 9.0,
        ty,
        p.w - 9.0 - 31.0,
        pre_text_col,
        st.preset.as_deref().unwrap_or("Presets"),
    );

    let prev_r = Rect::new(p.right() - 33.0, p.y, 17.0, p.h);
    let (prev_hov, prev_down) = btn_state(Part::PresetPrev);
    ui::kit::title_button_back(c, &t, prev_r, false, prev_hov, prev_down);
    let prev_col = ui::kit::title_button_ink(&t, false, prev_hov, prev_down, c_icon());
    icon_at(c, &tb::CARET_LEFT, p.right() - 22.2, 15.5, 18.9, prev_col);

    let next_r = Rect::new(p.right() - 16.0, p.y, 16.0, p.h);
    let (next_hov, next_down) = btn_state(Part::PresetNext);
    ui::kit::title_button_back(c, &t, next_r, false, next_hov, next_down);
    let next_col = ui::kit::title_button_ink(&t, false, next_hov, next_down, c_icon());
    icon_at(c, &tb::CARET_RIGHT, p.right() - 7.8, 15.5, 18.9, next_col);

    // Unified window buttons (same size, icons, and hover/press highlight as `kit::window_buttons`).
    let mw = max_w(st);
    let idle_btn = t.text_dim.mix(t.glyph, 0.6);

    let min_r = Rect::new(w - 42.0 - mw, 7.0, 17.0, 17.0);
    let (min_hov, min_down) = btn_state(Part::Minimize);
    ui::kit::title_button_back(c, &t, min_r, false, min_hov, min_down);
    c.icon(
        &tb::MINUS,
        min_r.inset(2.0),
        ui::kit::title_button_ink(&t, false, min_hov, min_down, idle_btn),
    );

    if mw > 0.0 {
        let max_r = Rect::new(w - 42.0, 7.0, 17.0, 17.0);
        let (max_hov, max_down) = btn_state(Part::Maximize);
        ui::kit::title_button_back(c, &t, max_r, false, max_hov, max_down);
        c.icon(
            &tb::SQUARES,
            max_r.inset(2.0),
            ui::kit::title_button_ink(&t, false, max_hov, max_down, idle_btn),
        );
    }

    let close_r = Rect::new(w - 23.0, 7.0, 17.0, 17.0);
    let (close_hov, close_down) = btn_state(Part::Close);
    ui::kit::title_button_back(c, &t, close_r, true, close_hov, close_down);
    c.icon(
        &tb::X,
        close_r.inset(2.0),
        ui::kit::title_button_ink(&t, true, close_hov, close_down, idle_btn),
    );
}

pub fn strip(c: &mut Canvas, st: &State, w: f32) {
    let t = theme::current();
    // Strip box with a 1 px outline (its bottom edge is the editor's outline).
    let (dx, dy) = (w - STRIP_RIGHT, TITLE_H - 24.0);
    c.fill_rect(
        Rect::new(BORDER - 1.0, TITLE_H, w - 2.0 * BORDER + 2.0, STRIP_H),
        c_strip_line(),
    );
    c.fill_rect(
        Rect::new(BORDER, TITLE_H + 1.0, w - 2.0 * BORDER, STRIP_H - 1.0),
        c_strip(),
    );
    // Page tabs, then the Misc wrench (always the last tab).
    let n = st.pages.len();
    for i in 0..=n {
        let cell = tab_rect(i);
        let active = if i == n {
            st.misc
        } else {
            !st.misc && st.page == i
        };
        let hovered = st.hover == Some(Part::Tab(i));
        if active {
            c.fill_rect(cell, c_body());
        } else if hovered {
            ui::kit::title_button_back(c, &t, cell.inset(3.0), false, true, false);
        }
        let col = if active {
            t.a(0x49f1b1)
        } else if hovered {
            t.h(0xffe69c)
        } else {
            c_icon()
        };
        let icon = if i == n {
            &tb::TOOL
        } else {
            page_tabler(st.pages[i])
        };
        icon_at(c, icon, cell.cx(), cell.cy(), 26.0, col);
    }
    // ON LED.
    let (lx, ly) = (349.0 + dx, 43.0 + dy);
    ui::kit::led(
        c,
        &t,
        lx,
        ly,
        7.5,
        ui::kit::State::NORMAL.with_on(st.info.enabled),
    );
    caption(c, lx, "ON");
    let at = |r: Rect| Rect::new(r.x, r.y - 35.0 + 32.0 + dy, r.w, r.h);
    value_box(c, at(range_box(dx)), &st.info.range.to_string());
    for (k, x, cap) in [
        (Knob::Pan, 383.0, "PAN"),
        (Knob::Vol, 417.0, "VOL"),
        (Knob::Pitch, 455.0, "PITCH"),
    ] {
        // Indicator dots: pan teal, volume green, pitch red.
        let dot = t.a(match k {
            Knob::Pan => 0x43aebd,
            Knob::Vol => 0x47f49a,
            _ => 0xbb465f,
        });
        knob(c, x + dx, 43.0 + dy, st.knob_value(k), k != Knob::Vol, dot);
        caption(
            c,
            if k == Knob::Pitch {
                x + dx - 3.0
            } else {
                x + dx
            },
            cap,
        );
    }
    caption(c, 484.0 + dx, "RANGE");
    let track = if st.info.track == 0 {
        "---".to_string()
    } else {
        st.info.track.to_string()
    };
    value_box(c, at(track_rect(dx)), &track);
    caption(c, 537.0 + dx, "TRACK");
    // Greyed out (`strip_off`): from ON on in an effect's window.
    if !st.channel() {
        c.fill_rect(
            Rect::span(
                334.0 + dx,
                561.0 + dx,
                TITLE_H + 2.0,
                TITLE_H + STRIP_H - 1.0,
            ),
            c_strip().with_alpha(crate::app::OFF_VEIL),
        );
    }
}

pub fn caption(c: &mut Canvas, cx: f32, s: &str) {
    caption_at(c, cx, TITLE_H + 33.0, s);
}

pub fn caption_at(c: &mut Canvas, cx: f32, y: f32, s: &str) {
    let f = Font::condensed(9, 4).bold();
    let w = c.text_width(f, s);
    c.text(f, (cx - w / 2.0).round(), y, c_caption(), s);
}

pub fn knob(c: &mut Canvas, cx: f32, cy: f32, v: f32, bipolar: bool, dot: Color) {
    let r = 11.0;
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
    c.fill_rrect(r, 4.0, Color::rgb(0x631d25));
    c.fill_rect_gradient(
        r.inset(1.0),
        Color::rgb(0x8d434b),
        Color::rgb(0x833941),
        3.0,
    );
    let f = Font::light(22, 0);
    let w = c.text_width(f, s);
    let lh = c.line_height(f);
    let ink = Color::rgb(0xe8dfe2);
    let x = r.right() - 11.0 - w;
    c.text(f, x, (r.cy() - lh / 2.0).round(), ink, s);
}
