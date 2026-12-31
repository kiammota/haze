// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Compact, discreet, theme-integrated notification stack painted in the top-right corner.
//!
//! Uses active `theme::Palette` colors, typography, and spacing, and animates entrance, exit,
//! and vertical stack repositioning via `crate::anim` (`Off`, `Subtle`, `Polished`, `Playful`).

use std::time::Instant;

use ui::{Color, Font, Rect};

use crate::anim;
use crate::app::{Action, State, Ui};
use crate::notifications::{Notification, NotificationKind, CARD_H, DETAILS_H};

const CARD_W: f32 = 288.0;
const MARGIN_RIGHT: f32 = 14.0;
const MARGIN_TOP: f32 = 10.0;

fn slide_px(level: anim::Level) -> f32 {
    match level {
        anim::Level::Off => 0.0,
        anim::Level::Subtle => 8.0,
        anim::Level::Polished => 14.0,
        anim::Level::Playful => 18.0,
    }
}

fn kind_accent(t: &theme::Palette, kind: NotificationKind) -> Color {
    match kind {
        NotificationKind::Info | NotificationKind::Progress => t.accent,
        NotificationKind::Success => Color::rgb(0x4ea864).mix(t.accent, 0.12),
        NotificationKind::Warning => Color::rgb(0xe8a838).mix(t.accent, 0.08),
        NotificationKind::Error => Color::rgb(0xd94f38).mix(t.window_border, 0.08),
    }
}

fn card_rect(s: &State, n: &Notification, level: anim::Level) -> (Rect, f32) {
    let top_y = super::work_y(s) + MARGIN_TOP;
    let base_x = (s.screen.0 - CARD_W - MARGIN_RIGHT).max(12.0);
    let p = n.presence.clamp(0.0, 1.0);
    let eased = anim::ease_out(f64::from(p)) as f32;
    let dx = (1.0 - eased) * slide_px(level);
    let r = Rect::new(base_x + dx, top_y + n.y_pos, CARD_W, n.card_height());
    (r, eased)
}

/// Tight bounding box covering the active & exiting notification stack (for localized damage).
pub fn stack_bounds(s: &State) -> Option<Rect> {
    let items = s.notifications.visible_items();
    if items.is_empty() {
        return None;
    }
    let level = anim::level();
    let pad = slide_px(level) + 8.0;
    let top_y = super::work_y(s) + MARGIN_TOP;
    let base_x = (s.screen.0 - CARD_W - MARGIN_RIGHT).max(12.0);
    let max_bottom = items
        .iter()
        .map(|n| top_y + n.y_pos + n.card_height())
        .fold(top_y, f32::max);
    Some(Rect::new(
        (base_x - 6.0).max(0.0),
        (top_y - 6.0).max(0.0),
        CARD_W + pad + 12.0,
        (max_bottom - top_y) + 14.0,
    ))
}

fn scale_alpha(c: Color, alpha: f32) -> Color {
    let a = ((f32::from(c.a) * alpha).round()).clamp(0.0, 255.0) as u8;
    Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a,
    }
}

pub fn paint(ui: &mut Ui, s: &State) {
    let items = s.notifications.visible_items();
    if items.is_empty() {
        return;
    }
    let t = ui.t;
    let now = Instant::now();
    let level = anim::level();

    for n in items {
        let (card, alpha) = card_rect(s, n, level);
        if alpha <= 0.01 {
            continue;
        }
        let accent = kind_accent(t, n.kind);

        // Subtle shadow + compact theme-derived surface.
        let shadow = Rect::new(card.x + 1.0, card.y + 2.0, card.w, card.h);
        ui.c.fill_rrect(
            shadow,
            6.0,
            scale_alpha(Color::rgb(0x000000).with_alpha(88), alpha),
        );

        let bg = t.window_body.mix(t.window_border, 0.14).with_alpha(244);
        let border = t.window_border.mix(accent, 0.28);
        ui.c.fill_rrect(card, 6.0, scale_alpha(bg, alpha));
        ui.c.stroke_rrect(card, 6.0, 1.0, scale_alpha(border, alpha));

        // Slim 3px accent bar on left edge.
        let bar = Rect::new(card.x + 1.0, card.y + 6.0, 3.0, (CARD_H - 12.0).max(8.0));
        ui.c.fill_rrect(bar, 1.5, scale_alpha(accent, alpha));

        // Action controls on the top-right: optional details toggle + compact close button.
        let close_r = Rect::new(card.right() - 22.0, card.y + 6.0, 16.0, 16.0);
        let details_r = n
            .details
            .as_ref()
            .map(|_| Rect::new(close_r.x - 46.0, card.y + 6.0, 42.0, 16.0));

        let mut close_hov = false;
        let mut details_hov = false;
        if !n.exiting {
            let (action, hint) = match n.action {
                Some(crate::notifications::NotificationAction::OpenHazeUpdate) => {
                    (Action::NotifyOpenUpdate(n.id), "Review Haze update")
                }
                None => (Action::NotifyDismiss(n.id), "Dismiss notification"),
            };
            let _ = ui.hit(card, action, hint);
            if let Some(dr) = details_r {
                details_hov = ui.hit(
                    dr,
                    Action::NotifyToggleDetails(n.id),
                    if n.details_expanded {
                        "Hide technical details"
                    } else {
                        "Show technical details"
                    },
                );
            }
            close_hov = ui.hit(close_r, Action::NotifyDismiss(n.id), "Dismiss");
        }

        // Compact header + message.
        let text_x = card.x + 12.0;
        let right_reserved = if details_r.is_some() { 76.0 } else { 30.0 };
        let title_w = (card.w - 14.0 - right_reserved).max(40.0);
        let title_text = if n.count > 1 {
            format!("{}  (×{})", n.title, n.count)
        } else {
            n.title.clone()
        };
        ui.c.text_clip(
            Font::new(11).bold(),
            text_x,
            card.y + 7.0,
            title_w,
            scale_alpha(t.text, alpha),
            &title_text,
        );
        ui.c.text_clip(
            Font::new(10),
            text_x,
            card.y + 23.0,
            (card.w - 24.0).max(40.0),
            scale_alpha(t.text_dim, alpha),
            &n.message,
        );

        // On-demand technical details pill.
        if let Some(dr) = details_r {
            let pill_bg = if details_hov || n.details_expanded {
                accent.with_alpha(46)
            } else {
                t.window_border.with_alpha(64)
            };
            ui.c.fill_rrect(dr, 3.0, scale_alpha(pill_bg, alpha));
            ui.c.text_center(
                Font::new(9),
                dr,
                scale_alpha(
                    if n.details_expanded {
                        accent
                    } else {
                        t.text_dim
                    },
                    alpha,
                ),
                if n.details_expanded {
                    "Hide"
                } else {
                    "Details"
                },
            );
        }

        // Subtle close icon.
        let close_col = if close_hov { t.text } else { t.text_dim };
        ui.c.text_center(Font::new(10), close_r, scale_alpha(close_col, alpha), "×");

        // Expandable technical details drawer (on-demand only).
        if n.details_expanded
            && let Some(details) = &n.details
        {
            let drawer = Rect::new(
                card.x + 8.0,
                card.y + CARD_H,
                card.w - 16.0,
                DETAILS_H - 6.0,
            );
            let drawer_bg = t.window_body.mix(Color::rgb(0x000000), 0.25);
            ui.c.fill_rrect(drawer, 4.0, scale_alpha(drawer_bg, alpha));
            ui.c.stroke_rrect(
                drawer,
                4.0,
                1.0,
                scale_alpha(t.window_border.with_alpha(120), alpha),
            );
            let mut ly = drawer.y + 5.0;
            for line in details.lines().take(3) {
                ui.c.text_clip(
                    Font::new(9),
                    drawer.x + 6.0,
                    ly,
                    drawer.w - 12.0,
                    scale_alpha(t.text_dim, alpha),
                    line.trim(),
                );
                ly += 14.0;
            }
        }

        // Slim 2px bottom progress / TTL indicator.
        let bar_y = card.bottom() - 2.0;
        if n.kind == NotificationKind::Progress {
            let frac = n.progress.unwrap_or(0.35).clamp(0.05, 1.0);
            let track = Rect::new(card.x + 6.0, bar_y, card.w - 12.0, 2.0);
            ui.c.fill_rrect(
                track,
                1.0,
                scale_alpha(t.window_border.with_alpha(90), alpha),
            );
            let fill = Rect::new(track.x, track.y, (track.w * frac).max(4.0), 2.0);
            ui.c.fill_rrect(fill, 1.0, scale_alpha(accent, alpha));
        } else if let Some(frac) = n.remaining_frac(now) {
            let fill = Rect::new(card.x + 6.0, bar_y, ((card.w - 12.0) * frac).max(0.0), 1.5);
            ui.c.fill_rrect(fill, 1.0, scale_alpha(accent.with_alpha(150), alpha));
        }
    }
}
