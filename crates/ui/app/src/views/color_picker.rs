// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared saturation, brightness and hue controls.

use ui::{Color, Rect};

use crate::app::Ui;
use crate::theme_adjust::from_hsv;

pub(crate) fn paint(ui: &mut Ui, sv: Rect, hue: Rect, hsv: [f32; 3]) {
    let (w, h) = (48usize, 36usize);
    let rgb = |c: Color| u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b);
    let square: Vec<_> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            rgb(from_hsv([
                hsv[0],
                x as f32 / (w - 1) as f32,
                1.0 - y as f32 / (h - 1) as f32,
            ]))
        })
        .collect();
    ui.c.image(sv, w, h, &square);
    let (x, y) = (sv.x + hsv[1] * sv.w, sv.y + (1.0 - hsv[2]) * sv.h);
    ui.c.stroke_circle(x, y, 5.0, 1.5, Color::rgb(0));
    ui.c.stroke_circle(x, y, 4.0, 1.5, Color::rgb(0xffffff));
    let strip: Vec<_> = (0..64)
        .map(|y| rgb(from_hsv([y as f32 / 63.0 * 360.0, 1.0, 1.0])))
        .collect();
    ui.c.image(hue, 1, 64, &strip);
    let y = (hue.y + hsv[0] / 360.0 * hue.h).round();
    ui.c.fill_rect(
        Rect::new(hue.x - 2.0, y - 2.0, hue.w + 4.0, 4.0),
        Color::rgb(0),
    );
    ui.c.fill_rect(
        Rect::new(hue.x - 1.0, y - 1.0, hue.w + 2.0, 2.0),
        Color::rgb(0xffffff),
    );
}
