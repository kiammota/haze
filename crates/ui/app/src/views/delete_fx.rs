// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Unified FL Studio-style deletion dissolve & luminous halo effect shared by Playlist clips and Piano Roll notes.

use ui::{Color, Rect};

use crate::app::Ui;

/// Paint a smooth FL Studio-inspired deletion dissolve on `r` at normalized `progress` (0.0 → 1.0).
/// Combines a softly retracting translucent ghost body, a smooth expanding coral-red halo, and a crisp
/// initial specular rim flash so deletions feel tactile and silky in both Playlist and Piano Roll.
pub fn paint_delete_fx(ui: &mut Ui, r: Rect, progress: f32, base_color: Color, radius: f32) {
    let t = progress.clamp(0.0, 1.0);
    if t >= 1.0 || r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let ease_out = 1.0 - (1.0 - t).powi(3);
    let fade = (1.0 - t).powf(1.65);

    // 1. Softly collapsing ghost body: preserves the deleted element's presence for a brief moment while dissolving.
    let shrink = (ease_out * 2.5).min(r.w * 0.35).min(r.h * 0.35);
    let body = r.inset(shrink);
    if body.w > 0.5 && body.h > 0.5 {
        let tint = base_color.mix(Color::rgb(0xff4a44), 0.35 + 0.45 * ease_out);
        let body_a = (110.0 * fade * (1.0 - t)).round().clamp(0.0, 255.0) as u8;
        if body_a > 0 {
            ui.c.fill_rrect(
                body,
                (radius - shrink * 0.3).max(0.5),
                tint.with_alpha(body_a),
            );
        }
    }

    // 2. Smooth expanding outer glow halo.
    let outer_grow = 1.5 + ease_out * 6.0;
    let outer_a = (95.0 * fade).round().clamp(0.0, 255.0) as u8;
    if outer_a > 0 {
        ui.c.stroke_rrect(
            r.outset(outer_grow),
            radius + outer_grow * 0.5,
            (3.0 * (1.0 - 0.4 * ease_out)).max(1.0),
            Color::rgb(0xff3636).with_alpha(outer_a),
        );
    }

    // 3. Crisp expanding luminous coral-red core rim.
    let mid_grow = ease_out * 3.0;
    let mid_a = (225.0 * fade).round().clamp(0.0, 255.0) as u8;
    if mid_a > 0 {
        ui.c.stroke_rrect(
            r.outset(mid_grow),
            radius + mid_grow * 0.4,
            (2.0 * (1.0 - 0.35 * ease_out)).max(1.0),
            Color::rgb(0xff5e52).with_alpha(mid_a),
        );
    }

    // 4. Brief initial specular rim flash for crisp tactile pop on delete.
    if t < 0.42 {
        let flash = (1.0 - t / 0.42).powi(2);
        let flash_a = (210.0 * flash).round().clamp(0.0, 255.0) as u8;
        if flash_a > 0 {
            ui.c.stroke_rrect(r, radius, 1.25, Color::rgb(0xffcfc8).with_alpha(flash_a));
        }
    }
}
