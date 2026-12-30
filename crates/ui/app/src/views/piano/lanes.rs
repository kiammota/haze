// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub(super) fn velocity_panel(
    ui: &mut Ui,
    s: &State,
    l: &Layout,
    g: &Geom,
    notes: &[Note],
    ch: Option<u16>,
    sel: &[usize],
) {
    let t = ui.t;
    // Splitter with a grip (§1): drag to share the height, double-click to hide / show the event panel (spec:
    // ui/event-panel-splitter.md). The grip stays on a collapsed band so that it can be found.
    ui.c.fill_rect(l.splitter, t.window_title);
    ui.hit(
        l.splitter,
        Action::PianoSplitter,
        "Event panel: drag to resize, double-click to hide or show",
    );
    let gx = l.grid.x + l.grid.w / 2.0 - 8.0;
    for i in 0..5 {
        ui.c.fill_rect(
            Rect::new(gx + i as f32 * 3.0, l.splitter.y + 4.0, 1.0, 1.0),
            t.text_faint,
        );
    }
    if l.panel.h < 1.0 {
        // Collapsed: only its (empty) place, which the app reads for the window's extent.
        ui.hit(l.panel, Action::PianoVelocity, "");
        return;
    }
    // Label column.
    ui.c.fill_rect(l.label, t.window_title);
    let btn = Rect::new(l.label.x, l.label.y, l.label.w, 22.0);
    let hov = ui.hit(
        btn,
        Action::PianoLaneMenu,
        "Event panel: choose which note property to edit",
    );
    ui.c.text(
        Font::new(16),
        l.label.x + 12.0,
        l.label.y + 2.0,
        if hov || s.lane_menu {
            ui.t.tx(0xffffff)
        } else {
            t.text
        },
        "Control",
    );
    ui.c.fill_polygon(
        &[
            (l.label.x + 61.0, l.label.y + 9.0),
            (l.label.x + 65.0, l.label.y + 12.5),
            (l.label.x + 61.0, l.label.y + 16.0),
        ],
        t.text_dim,
    );
    ui.c.fill_rect(
        Rect::new(l.panel.x - 2.0, l.panel.y, 1.0, l.panel.h),
        ui.t.s(0x131718),
    );
    ui.c.fill_rect(
        Rect::new(l.panel.x - 1.0, l.panel.y, 1.0, l.panel.h),
        ui.t.s(0x000205),
    );

    // Panel grid: horizontal lines every 22 px, then the time columns (§7).
    let p = l.panel;
    ui.hit(
        p,
        Action::PianoVelocity,
        "Event panel: drag to set this property of notes",
    );
    let lane = s.piano.lane;
    ui.c.push_clip(p);
    ui.c.fill_rect(p, t.pr_row);
    if let Some((a, b)) = s.piano.range {
        let r = Rect::span(g.x_of(a as f32), g.x_of(b as f32), p.y, p.bottom());
        ui.c.fill_rect(r, t.pr_row_sel);
    }
    let mut bands = Vec::new();
    let mut y = p.y;
    let mut i = 0;
    while y < p.bottom() {
        let h = 21.0f32.min(p.bottom() - y);
        bands.push((y, h, t.pr_row));
        if y + 21.0 < p.bottom() {
            ui.c.fill_rect(
                Rect::new(p.x, y + 21.0, p.w, 1.0),
                sub(t, t.pr_row, if i % 2 == 1 { 0x12 } else { 0x0a }),
            );
        }
        y += 22.0;
        i += 1;
    }
    columns(ui, s, g, p, &bands, bar_line(t), t.pr_row, false);
    ui.c.text(
        Font::new(16),
        p.x + 7.0,
        p.y + 2.0,
        t.text_faint.shade(-0.35),
        lane.name(),
    );

    if lane.is_channel() {
        control_bars(ui, s, g, p, lane, ch);
    }
    ui.c.pop_clip();
    if lane == Lane::ChanPitch {
        pitch_scroll(ui, s, l);
    }
    ui.c.push_clip(p);
    // Lollipops.
    for (idx, n) in notes
        .iter()
        .enumerate()
        .filter(|(_, n)| !lane.is_channel() && Some(n.channel) == ch)
    {
        let x = g.x_of(n.position as f32).floor();
        if x > p.right() + 4.0 {
            continue;
        }
        let end = g.x_of((n.position + piano::shown_len(&s.session, n)) as f32);
        if end < p.x - 4.0 {
            continue;
        }
        let top = lane.y_of(p, lane.get(n)).round();
        // Bipolar lanes hang the stem from the centre line.
        let base = lane
            .center()
            .map_or(p.bottom(), |c| lane.y_of(p, c).round());
        let (stem, dot) = if sel.contains(&idx) {
            (t.note_sel_top.mix(t.note_sel_bottom, 0.4), t.note_sel_rim)
        } else if n.muted() {
            (ui.t.s(0x80858a), ui.t.s(0x474a4d))
        } else {
            (t.velocity, t.velocity_dot)
        };
        ui.c.fill_rect(Rect::new(x, top.min(base), 2.0, (base - top).abs()), stem);
        ui.c.fill_rect(Rect::new(x + 4.0, top, (end - x - 4.0).max(0.0), 1.0), stem);
        ui.c.fill_circle(x + 1.0, top + 0.5, 3.5, stem);
        ui.c.fill_circle(x + 1.0, top + 0.5, 2.5, dot);
    }
    ui.c.pop_clip();
}

/// The pitch lane's own vertical scroll bar with arrow buttons, right of the panel (spec §7b): the window
/// is 482 cents tall over ±4800 cents and each arrow click moves it 455 cents. In the vertical scroll bar's column.
pub(super) fn pitch_scroll(ui: &mut Ui, s: &State, l: &Layout) {
    let t = ui.t;
    let col = Rect::new(l.vscroll.x + 2.0, l.panel.y, l.vscroll.w - 3.0, l.panel.h);
    // Small scroll bars: no arrow buttons.
    let btn = if super::super::small_scrollbars() {
        0.0
    } else {
        20.0_f32.min(col.h / 3.0)
    };
    let (up, down) = (
        Rect::new(col.x, col.y, col.w, btn),
        Rect::new(col.x, col.bottom() - btn, col.w, btn),
    );
    let track = Rect::new(col.x, up.bottom(), col.w, (down.y - up.bottom()).max(1.0));
    // Content in cents: the top edge of the window is `4800 - pos`.
    let total = (2 * piano::PITCH_RANGE) as f32;
    let view = 482.0;
    let top_edge = (s.piano.pitch_center as f32 + view / 2.0).min(piano::PITCH_RANGE as f32);
    super::super::scrollbar(
        ui,
        track,
        true,
        piano::PITCH_RANGE as f32 - top_edge,
        view,
        total,
        Scroll::PitchY,
    );
    let arrows = if btn > 0.0 {
        vec![
            (up, 1, "Scroll the lane up"),
            (down, -1, "Scroll the lane down"),
        ]
    } else {
        Vec::new()
    };
    for (r, dir, name) in arrows {
        let hov = ui.hit(r, Action::PitchStep(dir), name);
        ui.c.fill_rect(
            r,
            if hov {
                t.scrollbar.shade(0.2)
            } else {
                t.scrollbar.shade(0.1)
            },
        );
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        let d = if dir > 0 { -2.0 } else { 2.0 };
        // Light under High visibility (`ui::kit::scroll_arrow`).
        let col =
            ui::kit::scroll_arrow(t, ui::kit::State::hover(hov), crate::high_visibility::on())
                .unwrap_or(t.text_dim);
        ui.c.fill_polygon(&[(cx - 4.0, cy - d), (cx, cy + d), (cx + 4.0, cy - d)], col);
    }
}

/// Channel control lanes (spec: ui/piano-roll.md §7b): a step graph of the lane's points; each bar runs from its
/// point to the next (the last to the panel's end) and is filled from the lane's baseline to the value.
pub(super) fn control_bars(ui: &mut Ui, s: &State, g: &Geom, p: Rect, lane: Lane, ch: Option<u16>) {
    let (Some(ch), Some(param)) = (ch, lane.param()) else {
        return;
    };
    // Fills measured from FL; the edge of the volume bars was measured, the others are derived from their fill.
    let (fill, edge) = match lane {
        Lane::ChanVolume => (Color::rgb(0x6e4a4c), Color::rgb(0x895556)),
        Lane::ChanPan => (ui.t.a(0x57643f), ui.t.a(0x6f7d51)),
        _ => (Color::rgb(0x6b4669), Color::rgb(0x865c83)),
    };
    let kind = model::ControlPoint::new(0, ch, param, 0).kind;
    let points: Vec<_> = piano::controls(&s.session)
        .iter()
        .filter(|c| c.kind == kind)
        .collect();
    let center = s.piano.pitch_center;
    let base = lane.control_base(p, center).round();
    for (i, c) in points.iter().enumerate() {
        let x0 = g.x_of(c.position as f32).floor();
        let x1 = points
            .get(i + 1)
            .map_or(p.right(), |n| g.x_of(n.position as f32).floor());
        if x1 < p.x || x0 > p.right() {
            continue;
        }
        let y = lane.control_y(p, c.value, center).round();
        let r = Rect::new(
            x0,
            y.min(base),
            (x1 - x0).max(1.0),
            (base - y).abs().max(1.0),
        );
        ui.c.fill_rect(r, fill);
        ui.c.fill_rect(Rect::new(x0, r.y, 1.0, r.h), edge);
    }
}

/// The event panel's Control menu (spec: ui/piano-roll.md §7a): same look as the menu bar dropdowns. `k`: the canvas is
/// at the Pop-ups scaling, a window position `x` is `x / k` (see `Ui::scaled`).
pub(super) fn lane_menu(ui: &mut Ui, s: &State, l: &Layout, k: f32) {
    let t = ui.t;
    const ROW: f32 = 19.0;
    const HEAD: f32 = 16.0;
    let (w0, w1) = (170.0, 124.0);
    let h = HEAD + 7.0 * ROW;
    let win_h = ui.c.size().1;
    let r = Rect::new(
        (l.label.x + 9.0) / k,
        ((l.label.y + 24.0) / k).min(win_h - h - 8.0),
        w0 + w1 + 6.0,
        h + 4.0,
    );
    let key = crate::motion::key(("lane_menu", r.x.to_bits(), r.y.to_bits()));
    crate::views::animated_menu(ui, s, key, r, (r.x, r.y), k, |ui| {
        ui.c.fill_rect(r, t.menu_pop);
        ui.c.stroke_rrect(r.inset(1.0), 0.0, 2.0, t.menu_pop_border);
        ui.hit(r, Action::Swallow, "");
        let body = r.inset(2.0);
        let font = Font::new(14);
        let head = |ui: &mut Ui, x: f32, w: f32, text: &str| {
            ui.c.fill_rect(Rect::new(x, body.y, w, HEAD), t.menu_pop_head);
            ui.c.text(
                Font::new(12),
                x + 4.0,
                body.y + 1.0,
                t.menu_pop_head_text,
                text,
            );
        };
        head(ui, body.x, w0, "Note properties");
        head(ui, body.x + w0 + 2.0, w1, "Channel controls");
        ui.c.fill_rect(
            Rect::new(body.x + w0, body.y, 2.0, body.h),
            t.menu_pop_border,
        );
        for (i, lane) in Lane::ALL.iter().enumerate() {
            // Note properties fill the left column, channel controls the right one.
            let rr = if i < Lane::NOTE_LANES {
                Rect::new(body.x, body.y + HEAD + i as f32 * ROW, w0, ROW)
            } else {
                Rect::new(
                    body.x + w0 + 2.0,
                    body.y + HEAD + (i - Lane::NOTE_LANES) as f32 * ROW,
                    w1,
                    ROW,
                )
            };
            if ui.hit(rr, Action::PianoLanePick(i), lane.menu_name()) || *lane == s.piano.lane {
                ui.c.fill_rect(rr, t.menu_pop_hi);
            }
            ui.c.text(
                font,
                rr.x + 20.0,
                rr.y + 2.0,
                t.menu_pop_text,
                lane.menu_name(),
            );
        }
    });
}
