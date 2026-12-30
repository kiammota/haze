// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The Advanced fill dialog (§22), drawn above everything while open.
pub fn paint_fill(ui: &mut Ui, s: &State) {
    let Some(fd) = s.rack.fill.as_ref() else {
        return;
    };
    let t = ui.t;
    let r = Rect::new(fd.at.0, fd.at.1, FILL_W, FILL_H);
    ui.hit(
        Rect::new(0.0, 0.0, s.screen.0, s.screen.1),
        Action::Swallow,
        "",
    );
    ui.c.fill_rect(r, t.window_border);
    ui.c.fill_rect(r.inset(1.0), t.window_body);
    ui.hit(r, Action::RackFill(FillHit::Inside), "");
    let font = Font::new(14);
    // Title bar.
    ui.c.fill_rect(
        Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, 26.0),
        t.window_title_hi.shade(-0.05),
    );
    ui.c.text_mid(
        Font::new(15),
        r.x + 10.0,
        r.y + 14.0,
        t.text,
        "Advanced fill",
    );
    let close = Rect::new(r.right() - 22.0, r.y + 6.0, 16.0, 16.0);
    let hov =
        super::super::close_button(ui, close, close, Action::RackFill(FillHit::Close), "Close");
    icons::draw(
        ui.c,
        Icon::Close,
        close.inset(1.5),
        if hov { ui.t.tx(0xffffff) } else { t.glyph },
    );
    // Preview row: the channel.
    let name = s
        .session
        .project
        .channels
        .get(fd.row)
        .map(|c| {
            c.name
                .clone()
                .unwrap_or_else(|| format!("Channel {}", c.index + 1))
        })
        .unwrap_or_default();
    ui.c.text(font, r.x + 12.0, r.y + 34.0, t.text_dim, "Preview");
    ui.c.fill_polygon(
        &[
            (r.x + 70.0, r.y + 38.0),
            (r.x + 75.0, r.y + 42.0),
            (r.x + 70.0, r.y + 46.0),
        ],
        t.glyph,
    );
    ui.c.text_clip(font, r.x + 82.0, r.y + 34.0, r.w - 94.0, t.text, &name);
    // Ring of steps.
    let (cx, cy, rad) = (r.x + r.w / 2.0, r.y + 172.0, 105.0);
    let n = fd.steps.len().max(1);
    let pos = |k: usize| {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * k as f32 / n as f32;
        (cx + rad * a.cos(), cy + rad * a.sin())
    };
    ui.c.stroke_circle(cx, cy, rad, 1.0, ui.t.s(0x3a3e41));
    let on: Vec<(f32, f32)> = (0..n)
        .filter(|&k| fd.steps.get(k).copied().unwrap_or(false))
        .map(pos)
        .collect();
    let brown = ui.t.h(0xc07a3a);
    if on.len() >= 3 {
        ui.c.fill_polygon(&on, brown.with_alpha(50));
    }
    if on.len() >= 2 {
        let mut ring = on.clone();
        ring.push(on[0]);
        ui.c.polyline(&ring, 1.5, brown.shade(-0.2));
    }
    for k in 0..n {
        let (px, py) = pos(k);
        let active = fd.steps.get(k).copied().unwrap_or(false);
        let hr = Rect::new(px - 7.0, py - 7.0, 14.0, 14.0);
        let hov = ui.hit(
            hr,
            Action::RackFill(FillHit::Dot(k)),
            format!("Step {} - click to toggle", k + 1),
        );
        if active {
            ui.c.fill_circle(px, py, 6.0, if hov { brown.shade(0.2) } else { brown });
        } else {
            ui.c.fill_circle(px, py, 3.0, if hov { t.glyph } else { ui.t.s(0x6a6e71) });
        }
    }
    // Centre: rotation.
    for (d, label, dx) in [(-1, "Rotate left", -22.0), (1, "Rotate right", 6.0)] {
        let br = Rect::new(cx + dx, cy - 8.0, 16.0, 16.0);
        let hov = ui.hit(br, Action::RackFill(FillHit::Rotate(d)), label);
        let dir = if d < 0 {
            ui::kit::Dir::Left
        } else {
            ui::kit::Dir::Right
        };
        ui::kit::arrow_button(ui.c, t, br, dir, ui::kit::State::hover(hov));
    }
    ui.c.text_center(
        Font::new(11),
        Rect::new(cx - 20.0, cy + 10.0, 40.0, 14.0),
        t.text_dim,
        &format!("{}", fd.rotate),
    );
    // Buttons: random, reset.
    let by = r.y + 296.0;
    for (i, (label, hit)) in [("Random", FillHit::Random), ("Reset", FillHit::Reset)]
        .into_iter()
        .enumerate()
    {
        let br = Rect::new(r.x + 12.0 + i as f32 * 84.0, by, 76.0, 22.0);
        let hov = ui.hit(br, Action::RackFill(hit), label);
        ui::kit::button(ui.c, t, br, ui::kit::State::hover(hov));
        ui.c.text_center(font, br, t.text, label);
    }
    // Sequence group.
    let gy = r.y + 330.0;
    ui.c.fill_rect(Rect::new(r.x + 8.0, gy, r.w - 16.0, 18.0), t.menu_pop_head);
    ui.c.text(
        Font::new(12),
        r.x + 12.0,
        gy + 2.0,
        t.menu_pop_head_text,
        "Sequence",
    );
    type FillRow<'a> = (&'a str, String, Option<FillHit>, Option<(FillHit, FillHit)>);
    let rows: [FillRow<'_>; 3] = [
        (
            "Fill type",
            fd.kind.label().to_string(),
            Some(FillHit::Type),
            None,
        ),
        (
            "Sequence length",
            fd.len.to_string(),
            None,
            Some((FillHit::Len(-1), FillHit::Len(1))),
        ),
        (
            if fd.kind == FillType::Euclid {
                "Step count"
            } else {
                "Interval"
            },
            if fd.kind == FillType::Manual {
                "---".into()
            } else {
                fd.amount.to_string()
            },
            None,
            (fd.kind != FillType::Manual).then_some((FillHit::Amount(-1), FillHit::Amount(1))),
        ),
    ];
    for (i, (label, value, click, arrows)) in rows.into_iter().enumerate() {
        let ry = gy + 24.0 + i as f32 * 24.0;
        ui.c.text(font, r.x + 14.0, ry + 2.0, t.text_dim, label);
        let vb = Rect::new(r.x + 140.0, ry, 90.0, 21.0);
        let hov = match click {
            Some(h) => ui.hit(vb, Action::RackFill(h), "Click to change"),
            None => false,
        };
        ui::kit::sunken(
            ui.c,
            t,
            vb,
            if hov {
                t.tempo_box.shade(0.08)
            } else {
                t.tempo_box
            },
        );
        ui.c.text_center(font, vb, t.text, &value);
        if let Some((dn, up)) = arrows {
            for (j, h) in [dn, up].into_iter().enumerate() {
                let ar = Rect::new(vb.right() + 4.0 + j as f32 * 18.0, ry + 2.0, 16.0, 17.0);
                let hov = ui.hit(
                    ar,
                    Action::RackFill(h),
                    if j == 0 { "Less" } else { "More" },
                );
                let dir = if j == 0 {
                    ui::kit::Dir::Left
                } else {
                    ui::kit::Dir::Right
                };
                ui::kit::arrow_button(ui.c, t, ar, dir, ui::kit::State::hover(hov));
            }
        }
    }
    // Accept.
    let ar = Rect::new(r.right() - 92.0, r.bottom() - 32.0, 80.0, 24.0);
    let hov = ui.hit(
        ar,
        Action::RackFill(FillHit::Accept),
        "Write the sequence to the channel's steps (Enter)",
    );
    ui::kit::button(ui.c, t, ar, ui::kit::State::hover(hov));
    ui.c.text_center(font, ar, t.text, "Accept");
}
