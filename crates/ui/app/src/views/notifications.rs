// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Top-right cascading notification queue rendering.

use std::time::Instant;

use ui::{Color, Font, Rect};

use crate::app::{Action, State, Ui};
use crate::notifications::{Notification, NotifyKind};

const CARD_W: f32 = 336.0;
const CARD_PAD_X: f32 = 12.0;
const CARD_GAP: f32 = 6.0;
const MARGIN_RIGHT: f32 = 14.0;
const TOP_OFFSET: f32 = 10.0;

fn card_height(n: &Notification) -> f32 {
    if n.body.is_empty() { 40.0 } else { 60.0 }
}

/// Bounding rect covering the active top-right notification cascade (for partial-paint damage).
pub fn stack_bounds(s: &State) -> Option<Rect> {
    let items = s.notifications.items();
    if items.is_empty() {
        return None;
    }
    let (sw, sh) = s.screen;
    let w = CARD_W.min((sw - 28.0).max(200.0));
    let x = (sw - w - MARGIN_RIGHT).max(8.0);
    let y0 = super::work_y(s) + TOP_OFFSET;
    let total_h: f32 = items.iter().map(card_height).sum::<f32>()
        + CARD_GAP * items.len().saturating_sub(1) as f32;
    Some(Rect::new(x - 6.0, y0 - 4.0, w + 12.0, (total_h + 10.0).min(sh)))
}

fn accent_for(t: &theme::Palette, kind: NotifyKind) -> Color {
    match kind {
        NotifyKind::Info => t.accent,
        NotifyKind::Success => Color::rgb(0x4ea864),
        NotifyKind::Warning => Color::rgb(0xf0b240),
        NotifyKind::Error => Color::rgb(0xe8502a),
    }
}

pub fn paint(ui: &mut Ui, s: &State) {
    let items = s.notifications.items();
    if items.is_empty() {
        return;
    }
    let t = ui.t;
    let (sw, sh) = ui.c.size();
    let w = CARD_W.min((sw - 28.0).max(200.0));
    let x = (sw - w - MARGIN_RIGHT).max(8.0);
    let mut y = super::work_y(s) + TOP_OFFSET;
    let now = Instant::now();
    let title_font = Font::new(13).bold();
    let body_font = Font::new(12);

    // Paint newest at the top of the cascade or chronological top-to-bottom.
    for n in items.iter().rev() {
        let h = card_height(n);
        if y + h > sh - 44.0 {
            break;
        }
        let card = Rect::new(x, y, w, h);
        let accent = accent_for(t, n.kind);
        let close_r = Rect::new(card.right() - 24.0, card.y + 6.0, 18.0, 18.0);
        let card_hov = ui.hit(card, Action::NotifyDismiss(n.id), "Click to dismiss notification");
        let close_hov = ui.hit(close_r, Action::NotifyDismiss(n.id), "Dismiss");

        // Soft drop shadow + themed surface.
        ui.c.fill_rrect(card.outset(2.0), 7.0, Color::rgb(0x000000).with_alpha(64));
        let bg = if card_hov {
            t.window_body.mix(t.s(0x2d3238), 0.35)
        } else {
            t.window_body.mix(accent, 0.08)
        };
        ui.c.fill_rrect(card, 6.0, bg);
        ui.c.stroke_rrect(card, 6.0, 1.0, t.window_border.mix(accent, 0.4));

        // Left severity bar.
        ui.c.fill_rrect(Rect::new(card.x + 1.0, card.y + 5.0, 3.0, card.h - 10.0), 1.5, accent);

        // Title and dismiss button.
        let tx = card.x + CARD_PAD_X;
        let tw = (card.w - CARD_PAD_X - 28.0).max(40.0);
        ui.c.text_clip(title_font, tx, card.y + 8.0, tw, t.text, &n.title);
        ui.c.icon(&ui::tabler::X, close_r.inset(3.0), if close_hov { t.glyph } else { t.text_dim });

        if !n.body.is_empty() {
            ui.c.text_clip(body_font, tx, card.y + 29.0, card.w - CARD_PAD_X * 2.0, t.text_dim, &n.body);
        }

        // Remaining TTL progress strip along bottom edge.
        if let Some(exp) = n.expires_at {
            let total = exp.saturating_duration_since(n.created_at).as_secs_f32().max(0.1);
            let rem = exp.saturating_duration_since(now).as_secs_f32().clamp(0.0, total);
            let frac = (rem / total).clamp(0.0, 1.0);
            let bw = ((card.w - 8.0) * frac).max(0.0);
            if bw > 0.0 {
                ui.c.fill_rect(Rect::new(card.x + 4.0, card.bottom() - 2.0, bw, 1.5), accent.with_alpha(170));
            }
        }

        y += h + CARD_GAP;
    }
}
