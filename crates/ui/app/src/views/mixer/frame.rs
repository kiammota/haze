// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub fn paint(ui: &mut Ui, s: &State, r: Rect, _f: &FrameInfo) {
    let panel_w = PANEL_W;
    window_body(ui, r);
    let outer = r;
    let inner = crate::views::float_frame(ui, s, Win::Mixer, r);
    let r = inner.unwrap_or(r);
    let client = crate::views::window_frame_ex(
        ui,
        s,
        Win::Mixer,
        Rect::new(r.x, r.y, r.w - panel_w, r.h),
        ("", 0.0),
        false,
        inner.is_some(),
    );
    title_tools(ui, s, r);
    if r.h < 2.0 * TITLE_H {
        // Collapsed to the title bar: only the slot panel's title with the window buttons.
        s.cables.borrow_mut().clear();
        slot_panel(ui, s, Rect::new(r.right() - panel_w, r.y, panel_w, r.h));
        return;
    }
    let ly = Ly::new(r);

    let strips = Rect::new(r.x, client.y, r.w - panel_w - 7.0, client.h);
    ui.c.fill_rect(Rect::new(r.x, client.y, r.w - panel_w, client.h), ui.t.s(0x232527));
    ui.hit(strips, Action::MixerArea, "Mixer");
    let bottom = r.bottom();

    let header = ly.header(r.x, MASTER_X);
    ui.c.fill_rect(header, ui.t.button);
    ui.c.text_center(Font::new(13), header, ui.t.text_dim, "C");

    // The scale and the channel meters share the same vertical range and level law.
    let levels = ly.levels();
    let col = Rect::new(r.x + 8.0, levels.y, 28.0, levels.h);
    let cfg = &s.mixer.meter_cfg;
    let floor = cfg.v[meters::k::FLOOR_DB];
    let alt = crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE);
    let hint = if col.contains(ui.mouse.0, ui.mouse.1) {
        let db = meters::db_at((col.bottom() - ui.mouse.1) / col.h.max(1.0), floor, alt);
        format!("Current  {db:.2}dB  {:.2}", 10f32.powf(db / 20.0))
    } else {
        "Level scale".to_string()
    };
    ui.hit(col, Action::Mix(MHit::Scale), hint);
    if col.h >= 24.0 {
        ui::kit::sunken(ui.c, ui.t, col, ui.t.sunken_dark);
        let inner = col.inset(2.0);
        let mut last_y = f32::NEG_INFINITY;
        let marks = scale_marks(alt);
        for &(label, db) in marks {
            let y = level_y(inner, db, floor, alt);
            if y - last_y >= 14.0 && y >= inner.y && y <= inner.bottom() {
                ui.c.text_center(Font::new(10), Rect::new(inner.x, y - 7.0, inner.w, 14.0), ui.t.text_dim, label);
                last_y = y;
            }
        }
        ui.live(Live::Meter, col);
        if let Some(m) = s.mixer.meters.get(usize::from(s.selected_mixer)) {
            let ys = |db| level_y(inner, db, floor, alt);
            for i in 0..2 {
                meter_bar(ui, (inner.x + 12.0 * i as f32, 12.0, inner.bottom()), m.db[i], m.hold[i], cfg, 1.0, &ys);
            }
        }
    }

    // The middle inserts scroll; the master strip, the scale and the left- and right-docked strips stay put (spec:
    // ui/mixer.md §6.1 "Group, Layout and CPU entries").
    let docks = docks(s);
    let subdued = ui.t.subdued();
    let area = docks.area(strips);
    let gap = area.x - MASTER_GAP;
    ui.c.fill_rect(Rect::new(gap, client.y, MASTER_GAP, client.h), ui.t.s(0x1a1e20));
    for k in 0..3 {
        ui.c.fill_rect(Rect::new(gap + 4.0, r.y + r.h / 2.0 + 3.0 * k as f32, 1.0, 1.0), ui.t.s(0x3a3e41));
    }
    let (sep_top, sep_bottom) = (ly.header(r.x, MASTER_X).y, bottom - 18.0);
    ui.c.push_clip(area);
    for &(n, off, gap) in &docks.parts[1] {
        let left = area.x + off - s.mixer_scroll;
        if left + docks.w < area.x || left - SEP_W > area.right() {
            continue;
        }
        if gap {
            separator(ui, left, sep_top, sep_bottom);
        }
        strip(ui, s, n, left, docks.w, &ly, &subdued);
    }
    // The add control occupies a quiet, strip-sized placeholder after the last insert.
    let (pb, area_right) = add_button_rect(s, &docks);
    if pb.cx() - docks.w / 2.0 < area_right {
        let ghost = Rect::new(
            pb.cx() - docks.w / 2.0 + STRIP_INSET,
            ly.header(0.0, 0.0).y,
            docks.w - 2.0 * STRIP_INSET,
            (bottom - 18.0 - ly.header(0.0, 0.0).y).max(0.0),
        );
        ui.c.fill_rect(ghost, ui.t.window_body);
        ui.c.fill_rect(Rect::new(ghost.right() - 1.0, ghost.y, 1.0, ghost.h), ui.t.button_hi);
        ui.c.fill_rect(Rect::new(ghost.x, ghost.y, ghost.w, 1.0), ui.t.button_hi);
        crate::views::plus_button(ui, pb, Action::Mix(MHit::Add), "Add more tracks");
    }
    ui.c.pop_clip();
    strip(ui, s, 0, r.x + MASTER_X, STRIP_W, &ly, &subdued);
    for (p, x0) in [(0, strips.x + MASTER_END), (2, area.right())] {
        for &(n, off, gap) in &docks.parts[p] {
            if gap {
                separator(ui, x0 + off, sep_top, sep_bottom);
            }
            strip(ui, s, n, x0 + off, docks.w, &ly, &subdued);
        }
    }

    // Horizontal scroll bar under the strips.
    let sb = Rect::new(area.x + 13.0, bottom - 14.0, area.w - 20.0, 9.0);
    crate::views::scrollbar(
        ui,
        sb,
        false,
        s.mixer_scroll,
        area.w,
        docks.widths[1] + docks.w,
        crate::app::Scroll::MixerX,
    );
    chevron(ui, area.x + 5.0, bottom - 9.5, false, ui.t.s(0x5d6366));
    // View ▸ Routing cables off draws none (spec: ui/mixer.md §6.2.1).
    if mx::view_opts::cables() {
        cables(ui, s, strips, &docks, bottom);
    } else {
        s.cables.borrow_mut().clear();
    }

    slot_panel(ui, s, Rect::new(r.right() - panel_w, r.y, panel_w, r.h));
    resize_zones(ui, s, Win::Mixer, outer);
}

/// The routing cables (spec: ui/mixer.md §5): one from the current track's ⬇ into each of its send knobs, sagging
/// and swinging (crate::cable). Sockets on strips scrolled out of view still hold their cable's end.
fn cables(ui: &mut Ui, s: &State, strips: Rect, docks: &Docks, bottom: f32) {
    let area = docks.area(strips);
    let socket_x = |n: u16| {
        docks.x(n, strips, s.mixer_scroll).unwrap_or(area.x) + if n == 0 { STRIP_W / 2.0 } else { docks.w / 2.0 }
    };
    // Only the middle strips scroll: what is on the others is not clipped to the scrolling part.
    let fixed = |n: u16| !docks.scrolls(n);
    // Each cable runs from the source socket to a destination send knob.
    let (ay, ky) = (bottom - 38.0, bottom - 40.0);
    let cur = s.selected_mixer;
    let cable_x = |n| {
        let x = socket_x(n);
        if fixed(n) { x } else { x.clamp(area.x, area.right()) }
    };
    let from = (cable_x(cur), ay);
    let sends: Vec<(u16, f64)> = (0..=mx::inserts(&s.session))
        .filter(|&n| n != cur)
        .filter_map(|n| Some((n, mx::send(&s.session, cur, n)?)))
        .collect();
    let mut cables = s.cables.borrow_mut();
    cables.begin(cur);
    for &(n, level) in &sends {
        // A send at zero is dimmed, as its knob.
        let col = if level <= 0.0 { ui.t.accent.mix(ui.t.s(0x26292b), 0.65) } else { ui.t.accent };
        cables.connect(n, from, (cable_x(n), ky), fixed(cur) || fixed(n), col);
    }
    cables.end();
    // Cables between middle strips are clipped where they scroll; those into the master or a docked strip are not.
    for (master, pts, col) in cables.each() {
        let mut clip = if master { strips } else { area };
        clip.h = (bottom - 17.0 - clip.y).max(0.0);
        ui.c.push_clip(clip);
        let fitted = fit_cable(pts, bottom - 18.0);
        ui.c.polyline(&fitted, 2.0, col);
        ui.c.pop_clip();
    }
    drop(cables);
    if sends.is_empty() {
        return;
    }
    let clip = |n: u16| if fixed(n) { strips } else { area };
    ui.c.push_clip(clip(cur));
    if fixed(cur) || area.contains(socket_x(cur), ay) {
        source_socket(ui, socket_x(cur), ay);
    }
    ui.c.pop_clip();
    for (n, _) in sends {
        ui.c.push_clip(clip(n));
        if fixed(n) || area.contains(socket_x(n), ky) {
            send_knob(ui, s, n, socket_x(n), ky);
            send_arrow(ui, socket_x(n), bottom - 23.0);
        }
        ui.c.pop_clip();
    }
}

/// Keep the cable's sockets fixed while fitting its sag above the scrollbar.
pub(super) fn fit_cable(points: &[(f32, f32)], bottom: f32) -> std::borrow::Cow<'_, [(f32, f32)]> {
    if points.len() < 2 {
        return std::borrow::Cow::Borrowed(points);
    }
    let start = points[0].1;
    let end = points[points.len() - 1].1;
    let baseline = |i: usize| start + (end - start) * i as f32 / (points.len() - 1) as f32;
    let mut scale = 1.0f32;
    for (i, &(_, y)) in points.iter().enumerate() {
        let base = baseline(i);
        if y > bottom && y > base {
            scale = scale.min(((bottom - base) / (y - base)).clamp(0.0, 1.0));
        }
    }
    if scale >= 1.0 {
        return std::borrow::Cow::Borrowed(points);
    }
    std::borrow::Cow::Owned(
        points.iter().enumerate().map(|(i, &(x, y))| (x, baseline(i) + (y - baseline(i)) * scale)).collect(),
    )
}

fn title_tools(ui: &mut Ui, s: &State, r: Rect) {
    let y = r.y + 11.5;
    let ob = Rect::new(r.x + 3.0, y - 9.0, 16.0, 18.0);
    let hov = ui.hit(ob, Action::Mix(MHit::Options), "Mixer options");
    let ink = ui.hover_ink(hov, ob, ui.t.tx(0xc4ccd0), ui.t.tx(0xffffff));
    icons::draw_menu(ui.c, ob, ink);
    // View buttons (multi-touch, waveforms, extra properties, track inspector). Multi-touch and the inspector are not
    // available yet, greyed out (drawn in their colours faded into the title bar, like `Ui::veil`; a veil would show
    // over the bar's gradient). View waveforms and Extra volume / stereo properties are Options ▸ View ▸'s switches
    // (§6.5), white while on. Lemon centres them and the "+" 24 px apart: its inspector sits 10 px further right, the
    // "+" and the combo 16 px.
    let bg = ui.t.window_title;
    let dim = |c: Color| c.mix(bg, f32::from(crate::app::OFF_VEIL) / 255.0);
    let b = Rect::new(r.x + 37.0 - 9.0, y - 9.0, 18.0, 18.0);
    ui.off(b, "Multi-touch control");
    icons::draw(ui.c, Icon::Touch, b.inset(1.0), dim(ui.t.tx(0xc4ccd0)));
    let b = Rect::new(r.x + 61.0 - 9.0, y - 9.0, 18.0, 18.0);
    let hov = ui.hit(b, Action::Mix(MHit::Waveforms), "View waveforms (Alt+W)");
    let on = s.mixer.waveforms;
    let ink = if on {
        ui.t.tx(0xffffff)
    } else {
        ui.hover_ink(hov, b, dim(ui.t.tx(0xc4ccd0)).mix(ui.t.tx(0xc4ccd0), 0.5), ui.t.tx(0xffffff))
    };
    icons::draw(ui.c, Icon::Plug, b.inset(1.0), ink);
    let (ix, px) = (0.0, 0.0);
    let extra = Rect::new(r.x + 76.0, y - 9.0, 16.0, 18.0);
    let hov = ui.hit(extra, Action::Mix(MHit::Extra), "Show stereo properties in track menu");
    ui.off(Rect::new(r.x + 92.0 + ix, y - 9.0, 15.0, 18.0), "Track inspector");
    // Bow-tie (stereo) in blue, layout square in orange, then "+" and the view combo.
    let mut g = Glyph::new();
    let cx = r.x + 85.0;
    g.polygon(&[(cx - 8.0, y - 6.0), (cx - 1.0, y), (cx - 8.0, y + 6.0)]).polygon(&[
        (cx + 8.0, y - 6.0),
        (cx + 1.0, y),
        (cx + 8.0, y + 6.0),
    ]);
    g.rect(cx - 8.5, y - 6.0, 1.5, 12.0);
    let blue = Color::rgb(0x5fb6f0);
    let ink = ui.hover_ink(hov, extra, if s.mixer.extra { blue } else { dim(blue) }, ui.t.tx(0xffffff));
    ui.c.glyph(ink, &g);
    let mut g = Glyph::new();
    g.frame(Rect::new(r.x + 93.0 + ix, y - 6.0, 12.0, 12.0), 1.6);
    ui.c.glyph(dim(ui.t.h(0xf3b234)), &g);
    ui.c.fill_rect(Rect::new(r.x + 101.5 + ix, y - 4.5, 2.0, 9.0), dim(Color::rgb(0xd03a2a)));
    let pb = Rect::new(r.x + 109.0 + px, y - 8.0, 16.0, 16.0);
    crate::views::plus_button(ui, pb, Action::Mix(MHit::AddAfter), "Add a new track after the selected track");
    // The combo shows the current layout's name; its hit rect is at least 50 px and grows with a longer name.
    let label = mx::LAYOUTS.get(usize::from(s.mixer.layout)).copied().unwrap_or("Wide");
    let lw = (ui.c.text_width(Font::new(17), label) + 8.0).max(50.0);
    let lb = Rect::new(r.x + 130.0 + px, r.y + 2.0, lw, 20.0);
    let hov = ui.hit(lb, Action::Mix(MHit::Layout), "Mixer layout");
    let ink = ui.hover_ink(hov, lb, ui.t.tx(0xb8c4cb), ui.t.tx(0xffffff));
    ui.c.text(Font::new(17), r.x + 134.0 + px, r.y + 2.0, ink, label);

    // The search stays in the title bar; focusing it never changes strip geometry.
    let x = lb.right() + 8.0;
    let width = (r.right() - PANEL_W - 8.0 - x).clamp(0.0, 220.0);
    if width >= 60.0 {
        crate::line_edit::SearchInput {
            rect: Rect::new(x, r.y + 2.0, width, 20.0),
            text: &s.mixer.find,
            cursor: s.mixer.find_cursor,
            anchor: s.mixer.find_anchor,
            focused: s.mixer.finding,
            placeholder: "Search tracks...",
            action: Action::MixerSearch,
            clear_action: Action::MixerSearchClear,
            hint: s.settings.bindings.hint("mixer_find", "Search mixer tracks (Ctrl+F)").into(),
            view: &s.mixer.find_view,
        }
        .paint(ui);
    }
}
