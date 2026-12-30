// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub fn paint(ui: &mut Ui, s: &State) {
    let st = &s.settings;
    let r = rect(s);
    let t = ui.t;
    let draw = s.motion.borrow_mut().menu_begin(
        ui.c,
        crate::motion::Slot::Settings,
        crate::motion::key("settings_window"),
        r,
        (r.cx(), r.y + HEADER_H * 0.5),
        1.0,
    );
    ui.hit(r, Action::Settings(SAct::Body), "");
    // Frame & backdrop using semantic palette colors.
    ui.c.fill_rrect(r.outset(5.0), 8.0, t.window_border.with_alpha(65));
    let frame_bg = t.window_body;
    let header_bg = t.toolbar.mix(t.window_body, 0.35);
    let sidebar_bg = t.sunken.mix(t.window_body, 0.45);
    let divider = t.window_border.mix(t.window_body, 0.55);
    ui.c.fill_rrect(r, 5.0, divider);
    ui.c.fill_rrect(r.inset(1.0), 4.0, frame_bg);

    // Header band.
    let hdr = Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, HEADER_H - 1.0);
    ui.c.fill_rect(hdr, header_bg);
    ui.c.fill_rect(Rect::new(hdr.x, r.y + HEADER_H, hdr.w, 1.0), divider);
    ui.hit(
        hdr,
        Action::Settings(SAct::Caption),
        "Drag to move Settings",
    );

    let sw = sidebar_w(r.w);
    let (gx, gw) = card_geom(r);

    // Title on the left over the sidebar header, vertically anchored to `hdr.cy()`.
    let hdr_cy = hdr.cy();
    ui.c.icon(
        &ui::tabler::SETTINGS,
        Rect::new(r.x + 14.0, (hdr_cy - 8.0).round(), 16.0, 16.0),
        t.accent,
    );
    ui.c.text_clip(
        Font::new(14).bold(),
        r.x + 36.0,
        (hdr_cy - 8.5).round(),
        (sw - 42.0).max(40.0),
        t.text,
        "Settings",
    );

    // Header actions on the right: Reset defaults + Close, vertically anchored to `hdr.cy()`.
    let close_s = 24.0;
    let close = Rect::new(
        r.right() - close_s - 10.0,
        (hdr_cy - close_s * 0.5).round(),
        close_s,
        close_s,
    );
    let chov = crate::views::close_button(
        ui,
        close,
        close,
        Action::Settings(SAct::Close),
        "Close (Esc)",
    );
    ui.c.icon(
        &ui::tabler::X,
        close.inset(5.0),
        if chov { t.glyph } else { t.text },
    );

    let reset_left = if st.tab < TABS.len() {
        let reset_w = if r.w >= 620.0 { 108.0 } else { 78.0 };
        let reset_label = if r.w >= 620.0 {
            "Reset defaults"
        } else {
            "Reset"
        };
        let reset_h = 28.0;
        let reset = Rect::new(
            close.x - reset_w - 10.0,
            (hdr_cy - reset_h * 0.5).round(),
            reset_w,
            reset_h,
        );
        let rhov = ui.hit(
            reset,
            Action::Settings(SAct::ResetCategory),
            "Restore default global settings for this category",
        );
        ui.c.fill_rrect(reset, 4.0, if rhov { t.button_hi } else { t.button });
        ui.c.stroke_rrect(reset, 4.0, 1.0, divider);
        ui.c.text_center(
            Font::new(12),
            reset,
            if rhov { t.glyph } else { t.text },
            reset_label,
        );
        reset.x - 10.0
    } else {
        close.x - 10.0
    };

    // Unified Settings search bar (Ctrl+F / click to filter across all categories), responsive to `r.w`.
    let search_h = 28.0;
    let search_w = (reset_left - gx).clamp(110.0, 340.0);
    let search = Rect::new(gx, (hdr_cy - search_h * 0.5).round(), search_w, search_h);
    let search_hint = st.bindings.hint(
        "settings_find",
        "Search settings across all categories (Ctrl+F)",
    );
    let search_label = st
        .bindings
        .hint("settings_find", "Search settings... (Ctrl+F)");
    crate::line_edit::SearchInput {
        rect: search,
        text: &st.find,
        cursor: st.find_cursor,
        anchor: st.find_anchor,
        focused: st.finding,
        placeholder: if search.w >= 210.0 {
            &search_label
        } else {
            "Search..."
        },
        action: Action::Settings(SAct::Find),
        clear_action: Action::Settings(SAct::ClearFind),
        hint: search_hint.into(),
        view: &st.find_view,
    }
    .paint(ui);

    // Left category sidebar (8 main categories + bottom About Haze).
    let side = Rect::new(
        r.x + 1.0,
        r.y + HEADER_H + 1.0,
        sw - 1.0,
        r.h - HEADER_H - 2.0,
    );
    ui.c.fill_rect(side, sidebar_bg);
    ui.c.fill_rect(Rect::new(r.x + sw, side.y, 1.0, side.h), divider);

    let searching = !st.find.trim().is_empty();
    let cat_font = Font::new(13);
    let about_r = Rect::new(side.x + 8.0, side.bottom() - 40.0, side.w - 16.0, 30.0);
    // Track highlight glide in sidebar-local coordinates so dragging or resizing Settings moves it 1:1
    // with zero trailing lag, while switching categories still glides smoothly.
    let nav_local_target = if searching {
        None
    } else if st.tab == ABOUT {
        Some(Rect::new(
            about_r.x - side.x,
            about_r.y - side.y,
            about_r.w,
            about_r.h,
        ))
    } else if st.tab < TABS.len() {
        Some(Rect::new(
            8.0,
            10.0 + st.tab as f32 * 36.0,
            side.w - 16.0,
            32.0,
        ))
    } else {
        None
    };
    if let Some(nav_local) = s.motion.borrow_mut().glide(
        crate::motion::Slot::Settings,
        crate::motion::key("settings_nav"),
        nav_local_target,
        side,
    ) {
        let nav = Rect::new(
            side.x + nav_local.x,
            side.y + nav_local.y,
            nav_local.w,
            nav_local.h,
        );
        ui.c.fill_rrect(nav, 5.0, t.accent.with_alpha(34));
        ui.c.stroke_rrect(nav, 5.0, 1.0, t.accent.with_alpha(95));
        ui.c.fill_rrect(
            Rect::new(nav.x + 2.0, nav.y + 6.0, 3.0, (nav.h - 12.0).max(6.0)),
            1.5,
            t.accent,
        );
    }

    for (i, &(label, desc, _)) in TABS.iter().enumerate() {
        let tr = Rect::new(
            side.x + 8.0,
            side.y + 10.0 + i as f32 * 36.0,
            side.w - 16.0,
            32.0,
        );
        let hov = ui.hit(tr, Action::Settings(SAct::Tab(i)), desc);
        let on = !searching && st.tab == i;
        let hfade = s.motion.borrow_mut().hover_timed(
            crate::motion::key(("settings_tab_hov", i)),
            hov && !on,
            tr,
            (0.07, 0.14),
        );
        if !on && hfade > 0.01 {
            ui.c.fill_rrect(
                tr,
                4.0,
                t.window_border.with_alpha((46.0 * hfade).round() as u8),
            );
        }
        let fg = if on {
            t.glyph
        } else if hov {
            t.text
        } else if hfade > 0.01 {
            t.text_dim.mix(t.text, hfade)
        } else {
            t.text_dim
        };
        ui.c.text_mid(
            if on { cat_font.bold() } else { cat_font },
            tr.x + 12.0,
            tr.cy(),
            fg,
            label,
        );
    }

    // Sidebar footer: About Haze (accessible without crowding the 8 primary categories).
    ui.c.fill_rect(
        Rect::new(side.x + 12.0, about_r.y - 8.0, side.w - 24.0, 1.0),
        divider,
    );
    let ahov = ui.hit(
        about_r,
        Action::Settings(SAct::Tab(ABOUT)),
        "About Haze & licence",
    );
    let aon = !searching && st.tab == ABOUT;
    let ahfade = s.motion.borrow_mut().hover_timed(
        crate::motion::key("settings_about_hov"),
        ahov && !aon,
        about_r,
        (0.07, 0.14),
    );
    if !aon && ahfade > 0.01 {
        ui.c.fill_rrect(
            about_r,
            4.0,
            t.window_border.with_alpha((46.0 * ahfade).round() as u8),
        );
    }
    ui.c.text_mid(
        Font::new(12),
        about_r.x + 12.0,
        about_r.cy(),
        if aon || ahov {
            t.text
        } else {
            t.text_dim.mix(t.text, ahfade)
        },
        "About Haze",
    );

    // Animate category changes. Search results update immediately as the query changes.
    let feedback_h = if st.feedback.is_some() { 28.0 } else { 0.0 };
    let area = Rect::new(
        r.x + sw + 1.0,
        r.y + HEADER_H + 1.0,
        r.w - sw - 2.0,
        r.h - HEADER_H - 2.0 - feedback_h,
    );
    let groups = matching_groups(s);
    let total = content_h(s);
    let scroll = st.scroll.min((total - area.h).max(0.0)).max(0.0);
    let pane_tok = crate::motion::key(st.tab);
    let pane_draw = s.motion.borrow_mut().transition_begin(
        ui.c,
        crate::motion::key("settings_pane"),
        pane_tok,
        1.0,
        area,
        std::time::Duration::from_millis(125),
        7.0,
    );
    ui.c.push_clip(area);
    let mut y = area.y + 10.0 - scroll;
    if groups.is_empty() && searching {
        ui.c.text_clip(
            Font::new(13),
            gx,
            area.y + 24.0,
            gw,
            t.text_dim,
            &format!("No settings matched \"{}\"", st.find.trim()),
        );
    } else {
        for (_, gr) in &groups {
            let open = group_open(st, gr);
            let h = group_h(gr, open, gw);
            if y + h > area.y && y < area.bottom() {
                paint_group(ui, s, gr, Rect::new(gx, y, gw, h), open, area);
            }
            y += h + 8.0;
        }
    }
    ui.c.pop_clip();
    crate::motion::Motion::transition_end(ui.c, pane_draw);

    if total > area.h {
        let track = Rect::new(area.right() - 10.0, area.y + 6.0, 6.0, area.h - 12.0);
        crate::views::scrollbar(
            ui,
            track,
            true,
            scroll,
            area.h,
            total,
            crate::app::Scroll::Settings,
        );
    }

    if let Some(msg) = st.feedback.as_deref() {
        let bar = Rect::new(area.x, area.bottom(), area.w, feedback_h);
        let fb_draw = s.motion.borrow_mut().transition_begin(
            ui.c,
            crate::motion::key("settings_feedback"),
            crate::motion::key(msg),
            -1.0,
            bar,
            std::time::Duration::from_millis(140),
            5.0,
        );
        ui.c.fill_rect(bar, t.sunken.mix(t.window_body, 0.35));
        ui.c.fill_rect(Rect::new(bar.x, bar.y, bar.w, 1.0), divider);
        ui.c.fill_circle(bar.x + 18.0, bar.cy(), 3.5, t.accent);
        ui.c.text_clip(
            Font::new(12),
            bar.x + 28.0,
            bar.y + 6.0,
            bar.w - 38.0,
            t.text,
            msg,
        );
        crate::motion::Motion::transition_end(ui.c, fb_draw);
    }

    if let Some(p) = st.picker.as_ref().filter(|_| st.tab == APPEARANCE) {
        picker(ui, s, p, r);
    }
    if let Some(e) = st.name_edit.as_ref().filter(|_| st.tab == APPEARANCE) {
        name_panel(ui, s, e, r);
    }
    if let Some(e) = s.midi.curve.as_ref().filter(|_| st.tab == MIDI) {
        crate::views::midi_page::paint_curve(ui, e, r);
    }

    // Subtle bottom-right resize grip + 8-direction edge/corner resize zones.
    use crate::app::{EDGE_B, EDGE_L, EDGE_R, EDGE_T};
    let grip_col = t.text_dim.with_alpha(130);
    for k in 0..3 {
        let d = 4.0 + k as f32 * 3.5;
        ui.c.fill_rect(
            Rect::new(r.right() - d - 2.0, r.bottom() - 4.0, 2.0, 2.0),
            grip_col,
        );
        if k > 0 {
            ui.c.fill_rect(
                Rect::new(r.right() - 4.0, r.bottom() - d - 2.0, 2.0, 2.0),
                grip_col,
            );
        }
    }
    let e = 5.0;
    let c = 10.0;
    for (zone, edges) in [
        (
            Rect::new(r.x - e, r.y + c, e + 2.0, (r.h - c * 2.0).max(0.0)),
            EDGE_L,
        ),
        (
            Rect::new(r.right() - 2.0, r.y + c, e + 2.0, (r.h - c * 2.0).max(0.0)),
            EDGE_R,
        ),
        (
            Rect::new(r.x + c, r.y - e, (r.w - c * 2.0).max(0.0), e + 2.0),
            EDGE_T,
        ),
        (
            Rect::new(r.x + c, r.bottom() - 2.0, (r.w - c * 2.0).max(0.0), e + 2.0),
            EDGE_B,
        ),
        (Rect::new(r.x - e, r.y - e, c + e, c + e), EDGE_L | EDGE_T),
        (
            Rect::new(r.right() - c, r.y - e, c + e, c + e),
            EDGE_R | EDGE_T,
        ),
        (
            Rect::new(r.x - e, r.bottom() - c, c + e, c + e),
            EDGE_L | EDGE_B,
        ),
        (
            Rect::new(r.right() - c, r.bottom() - c, c + e, c + e),
            EDGE_R | EDGE_B,
        ),
    ] {
        ui.hit(
            zone,
            Action::Settings(SAct::Resize(edges)),
            "Drag to resize Settings",
        );
    }

    crate::motion::Motion::menu_end(ui.c, draw);
    crate::views::floating_pointer_border(
        ui,
        r,
        crate::motion::key("settings pointer border"),
        s.pointer_focus == Some(crate::focus::PointerFocus::Settings),
    );
}

/// The name panel over Appearance > Themes: a title, the name box (not for Delete), OK and Cancel.
fn name_panel(ui: &mut Ui, s: &State, e: &crate::theme_library::NameEdit, win: Rect) {
    let t = ui.t;
    let (panel, field, ok, cancel) = crate::theme_library::name_rects(e, win);
    ui.hit(panel, Action::Settings(SAct::NameBody), "");
    ui.c.fill_rrect(panel.outset(3.0), 6.0, t.window_border.with_alpha(75));
    ui.c.fill_rrect(panel, 4.0, t.window_border);
    ui.c.fill_rrect(panel.inset(1.0), 3.0, t.window_body);
    ui.c.text_clip(
        Font::new(13).bold(),
        panel.x + 10.0,
        panel.y + 9.0,
        panel.w - 20.0,
        t.text,
        &e.target.title(s),
    );
    if e.target.typed() {
        kit::sunken(ui.c, t, field, t.sunken_dark);
        let f = LABEL;
        let lh = ui.c.line_height(f);
        let inner = Rect::new(field.x + 6.0, field.y + 2.0, field.w - 12.0, field.h - 4.0);
        let y = (field.cy() - lh / 2.0).round();
        let style = crate::line_edit::Style {
            font: f,
            text: t.text,
            sel_bg: t.accent.with_alpha(95),
            sel_text: None,
            caret: t.text,
            caret_w: 1.0,
            sel_pad_x: 1.0,
            sel_inset_y: 1.0,
            caret_inset_y: 1.0,
        };
        crate::line_edit::draw(
            ui,
            style,
            inner,
            y,
            &e.text.text,
            e.text.caret,
            e.text.resolved_anchor(),
            true,
            None,
        );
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
    for (b, act, label, hint) in [
        (ok, SAct::NameOk, e.target.ok(), "Enter"),
        (cancel, SAct::NameCancel, "Cancel", "Esc"),
    ] {
        let hov = ui.hit(b, Action::Settings(act), hint);
        kit::bordered(
            ui.c,
            b,
            3.0,
            t.window_border,
            kit::face(t.button, kit::State::hover(hov)),
        );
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
    let text = adj::applied_text(s);
    let parts = adj::parts(&text, p.swatch);
    let rr = adj::picker_rects(p, parts.len(), win);
    let bounds = rr.panel.outset(3.0);
    let key = crate::motion::key((
        "theme_picker",
        p.swatch,
        rr.panel.x.to_bits(),
        rr.panel.y.to_bits(),
    ));
    crate::views::animated_menu(ui, s, key, bounds, (rr.panel.cx(), rr.panel.y), 1.0, |ui| {
        ui.hit(rr.panel, Action::Settings(SAct::PickBody), "");
        ui.c.fill_rrect(rr.panel.outset(3.0), 6.0, t.window_border.with_alpha(75));
        ui.c.fill_rrect(rr.panel, 4.0, t.window_border);
        ui.c.fill_rrect(rr.panel.inset(1.0), 3.0, t.window_body);
        let wave_position = (p.swatch == adj::WAVES)
            .then(|| adj::wave_stops(&text).get(p.part).map(|stop| stop.1))
            .flatten();
        let title = match (wave_position, parts.get(p.part)) {
            (Some(pos), _) => format!("Wave colour at {}", adj::wave_frequency_label(pos)),
            (_, Some(part)) if parts.len() > 1 => {
                format!(
                    "{} colour {}",
                    SWATCHES[p.swatch],
                    part.label.to_lowercase()
                )
            }
            _ => format!("{} colour", SWATCHES[p.swatch]),
        };
        ui.c.text(
            Font::new(13).bold(),
            rr.panel.x + 10.0,
            rr.panel.y + 9.0,
            t.text,
            &title,
        );
        let hov = crate::views::close_button(
            ui,
            rr.close,
            rr.close,
            Action::Settings(SAct::PickClose),
            "Close (Esc)",
        );
        ui.c.icon(
            &ui::tabler::X,
            rr.close.inset(3.0),
            if hov { t.glyph } else { t.text },
        );
        for (k, (b, part)) in rr.chips.iter().zip(&parts).enumerate() {
            let hint = if p.swatch == adj::WAVES {
                adj::wave_stops(&text).get(k).map_or_else(
                    || "Pick this colour".into(),
                    |stop| format!("Pick the colour at {}", adj::wave_frequency_label(stop.1)),
                )
            } else {
                "Pick this colour".into()
            };
            let hov = ui.hit(*b, Action::Settings(SAct::PickPart(k as u8)), hint);
            let frame = if k == p.part {
                t.accent
            } else if hov {
                t.text_dim
            } else {
                t.window_border
            };
            ui.c.fill_rrect(*b, 4.0, frame);
            ui.c.fill_rrect(b.inset(2.0), 3.0, part.colour);
            let ink = if part.colour.hsl().2 > 0.55 {
                Color::rgb(0x111111)
            } else {
                Color::rgb(0xf2f2f2)
            };
            ui.c.text_center(Font::new(12), *b, ink, &part.label);
        }
        ui.hit(
            rr.sv,
            Action::Settings(SAct::PickSv),
            "Saturation (left to right) and brightness (bottom to top)",
        );
        ui.hit(rr.hue, Action::Settings(SAct::PickHue), "Hue");
        crate::views::color_picker::paint(ui, rr.sv, rr.hue, p.hsv);
        let new = from_hsv(p.hsv);
        let before = p.before.clone().unwrap_or_else(theme::design::default_text);
        let old = adj::parts(&before, p.swatch)
            .get(p.part)
            .map_or(new, |q| q.colour);
        ui.c.fill_rect(rr.new, new);
        ui.hit(
            rr.old,
            Action::Settings(SAct::PickRevert),
            "The colour before: click to go back to it",
        );
        ui.c.fill_rect(rr.old, old);
        ui.c.stroke_rrect(
            Rect::new(rr.new.x, rr.new.y, rr.new.w, rr.old.bottom() - rr.new.y),
            0.0,
            1.0,
            t.window_border,
        );
        let hex = format!("#{:02x}{:02x}{:02x}", new.r, new.g, new.b);
        ui.c.text_center(
            Font::new(13),
            Rect::new(rr.new.x, rr.old.bottom() + 4.0, rr.new.w, 20.0),
            t.text,
            &hex,
        );
        let b = rr.revert;
        let hov = ui.hit(
            b,
            Action::Settings(SAct::PickRevert),
            "Back to the colours from before the picker opened",
        );
        kit::bordered(
            ui.c,
            b,
            3.0,
            t.window_border,
            kit::face(t.button, kit::State::hover(hov)),
        );
        ui.c.text_center(
            Font::new(13),
            b,
            if hov { t.glyph } else { t.text },
            "Revert",
        );
    });
}

fn paint_group(ui: &mut Ui, s: &State, gr: &Group, r: Rect, open: bool, clip: Rect) {
    let t = ui.t;
    let card_bg = t.sunken.mix(t.window_body, 0.55);
    let card_edge = t.window_border.mix(t.window_body, 0.5);
    ui.c.fill_rrect(r, 4.0, card_edge);
    ui.c.fill_rrect(r.inset(1.0), 3.0, card_bg);
    let mut y = r.y + 8.0;
    if !gr.title.is_empty() {
        let f = Font::new(13).bold();
        // Global vs Project scope pill badge (computed first so title/note never collide with it).
        let badge_label = match gr.scope {
            Scope::Global => "Global",
            Scope::Project => "Project",
        };
        let bw = ui.c.text_width(Font::new(11), badge_label) + 12.0;
        let right_pad = if gr.fold { 24.0 } else { 10.0 };
        let badge = Rect::new(r.right() - right_pad - bw, r.y + 6.0, bw, 16.0);
        let title_max_w = (badge.x - 10.0 - (r.x + 12.0)).max(40.0);
        let tw = ui.c.text_width(f, gr.title).min(title_max_w);
        if !s.settings.find.trim().is_empty() {
            let pq = crate::fuzzy::PreparedQuery::new(&s.settings.find);
            let indices = crate::fuzzy::match_query(&pq, gr.title, "")
                .map_or_else(Vec::new, |m| m.title_indices);
            crate::views::draw_highlighted_text(
                ui.c,
                f,
                r.x + 12.0,
                r.y + 6.0,
                title_max_w,
                t.accent,
                t.glyph,
                gr.title,
                &indices,
            );
        } else {
            ui.c.text_clip(f, r.x + 12.0, r.y + 6.0, title_max_w, t.accent, gr.title);
        }
        if !gr.note.is_empty() {
            let nx = r.x + 20.0 + tw;
            let nw = (badge.x - 8.0 - nx).max(0.0);
            if nw > 12.0 {
                ui.c.text_clip(Font::new(12), nx, r.y + 7.0, nw, t.text_dim, gr.note);
            }
        }
        let (badge_bg, badge_fg) = match gr.scope {
            Scope::Project => (t.accent.with_alpha(45), t.accent),
            Scope::Global => (t.window_border.with_alpha(45), t.text_dim),
        };
        ui.c.fill_rrect(badge, 3.0, badge_bg);
        ui.c.text_center(Font::new(11), badge, badge_fg, badge_label);
        if gr.fold {
            let bar = Rect::new(r.x, r.y, r.w, 28.0);
            if clip.contains(bar.cx(), bar.cy()) {
                ui.hit(
                    bar,
                    Action::Settings(SAct::Group(gr.title)),
                    if open { "Fold" } else { "Unfold" },
                );
            }
            kit::chevron(
                ui.c,
                r.right() - 12.0,
                r.y + 14.0,
                4.0,
                if open { Dir::Up } else { Dir::Down },
                t.text_dim,
            );
        }
        y = r.y + 30.0;
    }
    if !open {
        return;
    }
    // Clip all row content strictly inside the card bounds so long status strings or labels can never overflow.
    ui.c.push_clip(r.inset(1.0));
    for row in &gr.rows {
        let h = row_h(row, r.w);
        if y + h > clip.y && y < clip.bottom() {
            paint_row(ui, s, gr.title, row, r, y, h);
        }
        y += h;
    }
    ui.c.pop_clip();
}
