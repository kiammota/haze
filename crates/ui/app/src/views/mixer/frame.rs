// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub fn paint(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    let panel_w = 221.0;
    window_body(ui, r);
    let outer = r;
    let inner = crate::views::float_frame(ui, s, Win::Mixer, r);
    let r = inner.unwrap_or(r);
    let client = crate::views::window_frame_ex(
        ui,
        s,
        Win::Mixer,
        Rect::new(r.x, r.y, r.w - panel_w, r.h),
        "",
        0.0,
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

    // Header row: "C" (scale) and "M" (master) with a distinct neutral top accent for the master strip.
    ui.c.fill_rect(Rect::new(r.x + 1.0, ly.y(HEAD_Y0), 92.0, HEAD_Y1 - HEAD_Y0 + 1.0), ui.t.s(0x2b2e30));
    ui.c.fill_rect(Rect::new(r.x + 44.0, ly.y(HEAD_Y0), STRIP_W, HEAD_Y1 - HEAD_Y0 + 1.0), ui.t.s(0x323639));
    ui.c.fill_rect(Rect::new(r.x + 44.0, ly.y(HEAD_Y0), STRIP_W, 2.0), ui.t.s(0x8d9aa3));
    ui.c.text_center(Font::new(17), Rect::new(r.x + 12.0, ly.y(HEAD_Y0), 20.0, 21.0), ui.t.s(0x6d7275), "C");
    ui.c.text_center(Font::new(17), Rect::new(r.x + 50.0, ly.y(HEAD_Y0), 22.0, 21.0), ui.t.tx(0xc6cfd4), "M");

    // "C" column: the level scale with the current track's meter (spec: ui/mixer.md §9).
    let col = Rect::new(r.x + 9.0, ly.y(METER_Y0), 28.0, bottom - 156.0 - ly.y(METER_Y0));
    let cfg = &s.mixer.meter_cfg;
    let floor = cfg.v[meters::k::FLOOR_DB];
    // The column is the law's whole range (130-924 at the measured size) squeezed evenly into its height, so marks and
    // bars keep their proportions at any mixer height (the strips' fixed-size controls do not apply here).
    let law_h = meters::LAW_BOTTOM - meters::LAW_TOP;
    let cy = |abs: f32| col.y + (abs - meters::LAW_TOP) / law_h * col.h;
    let alt = crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE);
    let hint = if col.contains(ui.mouse.0, ui.mouse.1) {
        // The level at the mouse (the scale is not linear in y: invert it through the law).
        let db = meters::db_at((col.bottom() - ui.mouse.1) / col.h.max(1.0), floor, alt);
        format!("Current  {db:.2}dB  {:.2}", 10f32.powf(db / 20.0))
    } else {
        "Level scale".to_string()
    };
    ui.hit(col, Action::Mix(MHit::Scale), hint);
    let lemon = crate::views::lemon(ui);
    if lemon {
        lk::outlined(ui.c, col, lk::r_btn(ui.t), ui.t.s(0x191d1e), ui.t.s(0x222527));
    } else {
        ui.c.fill_rrect(col, 3.0, ui.t.s(0x191d1e));
        ui.c.fill_rrect(col.inset(1.0), 2.5, ui.t.s(0x222527));
    }
    // Marks closer than a label height are skipped when the window is squished: "0" always shows, "+3" only with room
    // above it, the rest downward from "0". The alternate scale has no "+3".
    let scale = scale_marks(alt, floor);
    let (plus, below) = if alt { (None, &scale[..]) } else { (Some(scale[0]), &scale[1..]) };
    let zero = cy(below[0].1);
    let mut marks: Vec<(&str, f32)> = Vec::new();
    if let Some((m, y)) = plus.map(|(m, y)| (m, cy(y))).filter(|&(_, y)| zero - y >= 14.0) {
        marks.push((m, y));
    }
    marks.push((below[0].0, zero));
    let mut last = zero;
    for &(m, y) in &below[1..] {
        let y = cy(y);
        if y - last >= 14.0 {
            marks.push((m, y));
            last = y;
        }
    }
    for (m, y) in marks {
        ui.c.text_center(Font::new(12), Rect::new(col.x, y - 8.0, col.w, 15.0), ui.t.s(0x7f8a90), m);
        ui.c.fill_rect(Rect::new(col.x + 4.0, y + 7.0, col.w - 8.0, 1.0), ui.t.s(0x111315));
    }
    // Four unlabelled ticks below 45 (the alternate scale has none below its 30).
    for k in (0..4).filter(|_| !alt) {
        let y = cy(893.0 + 7.5 * k as f32);
        if y - last >= 10.0 {
            ui.c.fill_rect(Rect::new(col.x + 4.0, y, col.w - 8.0, 1.0), ui.t.s(0x111315));
        }
    }
    // The bars cover the labels (measured: two 13 px bars filling the column inside its 1 px border).
    ui.live(Live::Meter, col);
    if let Some(m) = s.mixer.meters.get(usize::from(s.selected_mixer)) {
        let ys = |db: f32| cy(meters::law_y(db, floor, alt)).min(col.bottom() - 1.0);
        let y0 = ys(0.0);
        ui.c.fill_rect(Rect::new(col.x + 1.0, y0, col.w - 2.0, 1.0), ui.t.s(0x4f565b));
        for i in 0..2 {
            meter_bar(ui, col.x + 1.0 + 13.0 * i as f32, 13.0, col.bottom() - 1.0, m.db[i], m.hold[i], cfg, 2.0, &ys);
        }
    }

    // The middle inserts scroll; the master strip, the scale and the left- and right-docked strips stay put (spec:
    // ui/mixer.md §6.1 "Group, Layout and CPU entries").
    let docks = docks(s);
    let area = docks.area(strips);
    let gap = area.x - MASTER_GAP;
    ui.c.fill_rect(Rect::new(gap, client.y, MASTER_GAP, client.h), ui.t.s(0x1a1e20));
    for k in 0..3 {
        ui.c.fill_rect(Rect::new(gap + 4.0, ly.y(497.0 + 3.0 * k as f32), 1.0, 1.0), ui.t.s(0x3a3e41));
    }
    let (sep_top, sep_bottom) = (ly.y(HEAD_Y0), bottom - 18.0);
    ui.c.push_clip(area);
    for &(n, off, gap) in &docks.parts[1] {
        let left = area.x + off - s.mixer_scroll;
        if left + docks.w < area.x || left - SEP_W > area.right() {
            continue;
        }
        if gap {
            separator(ui, left, sep_top, sep_bottom);
        }
        strip(ui, s, n, left, docks.w, bottom, f, &ly);
    }
    // "+" after the last strip, at the fader handle's height (spec: ui/mixer.md §1).
    let px = area.x + docks.widths[1] - s.mixer_scroll + 14.0;
    let pb = Rect::new(px - 9.0, ly.y(HANDLE_0DB) - 9.0, 18.0, 18.0);
    if px < area.right() + 10.0 {
        let hov = ui.hit(pb, Action::Mix(MHit::Add), "Add more tracks");
        if hov && lemon {
            ui.c.fill_rrect(pb, lk::r_btn(ui.t), ui.t.button_hi);
        } else if hov {
            ui.c.stroke_rrect(pb, 3.0, 1.0, ui.t.h(0xf09a28));
        }
        let ink = ui.hover_ink(hov, pb, ui.t.tx(0x9aa1a5), ui.t.tx(0xffffff));
        icons::draw(ui.c, Icon::Plus, pb.inset(3.0), ink);
    }
    ui.c.pop_clip();
    strip(ui, s, 0, r.x + 44.0, STRIP_W, bottom, f, &ly);
    for (p, x0) in [(0, strips.x + MASTER_END), (2, area.right())] {
        for &(n, off, gap) in &docks.parts[p] {
            if gap {
                separator(ui, x0 + off, sep_top, sep_bottom);
            }
            strip(ui, s, n, x0 + off, docks.w, bottom, f, &ly);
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
        docks.x(n, strips, s.mixer_scroll).unwrap_or(area.x) + 22.0 + if n == 0 { 0.0 } else { inset(docks.w) }
    };
    // Only the middle strips scroll: what is on the others is not clipped to the scrolling part.
    let fixed = |n: u16| !docks.scrolls(n);
    // Each cable is plugged in under the middle of its ⬇ and its knob, which are drawn again over the cables' ends.
    let (ay, ky) = (bottom - 38.0, bottom - 40.0);
    let cur = s.selected_mixer;
    let from = (socket_x(cur), ay);
    let sends: Vec<(u16, f64)> = (0..=mx::inserts(&s.session))
        .filter(|&n| n != cur)
        .filter_map(|n| Some((n, mx::send(&s.session, cur, n)?)))
        .collect();
    let mut cables = s.cables.borrow_mut();
    cables.begin(cur);
    for &(n, level) in &sends {
        // A send at zero is dimmed, as its knob.
        let col = if level <= 0.0 { ui.t.accent.mix(ui.t.s(0x26292b), 0.65) } else { ui.t.accent };
        cables.connect(n, from, (socket_x(n), ky), fixed(cur) || fixed(n), col);
    }
    cables.end();
    // Cables between middle strips are clipped where they scroll; those into the master or a docked strip are not.
    for (master, pts, col) in cables.each() {
        ui.c.push_clip(if master { strips } else { area });
        ui.c.polyline(pts, 2.0, col);
        ui.c.pop_clip();
    }
    drop(cables);
    if sends.is_empty() {
        return;
    }
    let clip = |n: u16| if fixed(n) { strips } else { area };
    ui.c.push_clip(clip(cur));
    down_arrow(ui, from.0, ay);
    ui.c.pop_clip();
    for (n, level) in sends {
        ui.c.push_clip(clip(n));
        send_knob(ui, s, n, socket_x(n), ky, level);
        ui.c.pop_clip();
    }
}

fn title_tools(ui: &mut Ui, s: &State, r: Rect) {
    let y = r.y + 11.5;
    let ob = Rect::new(r.x + 3.0, y - 9.0, 16.0, 18.0);
    let hov = ui.hit(ob, Action::Mix(MHit::Options), "Mixer options");
    let ink = ui.hover_ink(hov, ob, ui.t.tx(0xc4ccd0), ui.t.tx(0xffffff));
    chevron(ui, r.x + 11.0, y, true, ink);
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
    let (ix, px) = if crate::views::lemon(ui) { (10.0, 16.0) } else { (0.0, 0.0) };
    let extra = Rect::new(r.x + 76.0, y - 9.0, 16.0, 18.0);
    let hov = ui.hit(extra, Action::Mix(MHit::Extra), "View extra volume / stereo properties");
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
    let hov = ui.hit(pb, Action::Mix(MHit::AddAfter), "Add a new track after the selected track");
    let ink = ui.hover_ink(hov, pb, ui.t.tx(0xc4ccd0), ui.t.tx(0xffffff));
    icons::draw(ui.c, Icon::Plus, Rect::new(r.x + 110.0 + px, y - 7.0, 14.0, 14.0), ink);
    // The combo shows the current layout's name; its hit rect is at least 50 px and grows with a longer name.
    let label = mx::LAYOUTS.get(usize::from(s.mixer.layout)).copied().unwrap_or("Wide");
    let lw = (ui.c.text_width(Font::new(17), label) + 8.0).max(50.0);
    let lb = Rect::new(r.x + 130.0 + px, r.y + 2.0, lw, 20.0);
    let hov = ui.hit(lb, Action::Mix(MHit::Layout), "Mixer layout");
    let ink = ui.hover_ink(hov, lb, ui.t.tx(0xb8c4cb), ui.t.tx(0xffffff));
    ui.c.text(Font::new(17), r.x + 134.0 + px, r.y + 2.0, ink, label);
}
