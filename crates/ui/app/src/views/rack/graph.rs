// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Graph editor (§14): one column per step, the focused channel's step values as bars, the tab row below.
pub(super) fn graph_editor(ui: &mut Ui, s: &State, sx: f32, first: u32, shown: u32) {
    let (Some(g), Some(bars)) = (graph_rect(s), graph_bars(s)) else {
        return;
    };
    let t = ui.t;
    let tab = s.rack.graph_tab;
    let ps = rk::per_step(&s.session);
    ui.c.fill_rect(g, ui.t.s(0x15181a));
    ui.c.stroke_rrect(g, 0.0, 1.0, ui.t.s(0x0c0e0f));
    ui.hit(g, Action::Swallow, "");
    let ch = s
        .session
        .project
        .channels
        .get(s.selected_channel)
        .map(|c| c.index);
    let notes = rk::row_notes(&s.session, s.selected_channel);
    ui.c.push_clip(bars);
    let x0 = rect(s).x + cols(s).step_x;
    let group = rk::beat_steps(&s.session);
    for k in first..first + shown + 1 {
        let cx = x0 + STEP_W * k as f32 - sx;
        let col = Rect::new(cx - 1.0, bars.y, STEP_W, bars.h);
        ui.c.fill_rect(
            col,
            if (k / group).is_multiple_of(2) {
                ui.t.s(0x1b1e20)
            } else {
                ui.t.s(0x202326)
            },
        );
        ui.c.fill_rect(
            Rect::new(col.right() - 1.0, col.y, 1.0, col.h),
            ui.t.s(0x111315),
        );
        let Some(n) = notes.iter().find(|n| n.position / ps == k) else {
            continue;
        };
        let v = tab.get(n, ps);
        let c = ui.t.a(tab.color());
        if tab.centred() {
            let mid = bars.y + bars.h / 2.0;
            let yv = bars.bottom() - v * bars.h;
            ui.c.fill_rect(
                Rect::span(cx + 3.0, cx + 10.0, yv.min(mid), yv.max(mid) + 1.0),
                c.shade(-0.35),
            );
            ui.c.fill_rect(Rect::new(cx + 2.0, yv - 1.0, 9.0, 2.0), c);
        } else if tab == Tab::Note {
            let yv = bars.bottom() - v * (bars.h - 14.0) - 7.0;
            ui.c.fill_rect(Rect::new(cx + 1.0, yv - 2.0, 11.0, 4.0), c);
            ui.c.text_center(
                Font::new(10),
                Rect::new(cx - 4.0, yv - 16.0, 22.0, 12.0),
                c,
                &rk::key_name(n.key),
            );
        } else {
            let yv = bars.bottom() - v * bars.h;
            ui.c.fill_rect(
                Rect::span(cx + 3.0, cx + 10.0, yv, bars.bottom()),
                c.shade(-0.4),
            );
            ui.c.fill_rect(Rect::new(cx + 3.0, yv, 7.0, 2.0), c);
        }
    }
    ui.c.pop_clip();
    let hint = match ch {
        Some(_) => format!(
            "Step parameters: {} - click / drag to set (left or right button)",
            tab.label()
        ),
        None => "Step parameters".into(),
    };
    ui.hit(bars, Action::RackGraphArea, hint);
    // Tab row.
    let tr = Rect::new(g.x, g.bottom() - GRAPH_TABS_H, g.w, GRAPH_TABS_H);
    ui.c.fill_rect(tr, ui.t.s(0x23272a));
    let tw = (tr.w / Tab::ALL.len() as f32).floor();
    for (i, tb) in Tab::ALL.into_iter().enumerate() {
        let r = Rect::new(tr.x + i as f32 * tw, tr.y, tw, tr.h);
        let hov = ui.hit(r, Action::RackGraphTab(i), tb.label());
        let c = if tb == tab {
            ui.t.a(tb.color())
        } else if hov {
            t.glyph
        } else {
            t.text_dim
        };
        ui.c.push_clip(r);
        ui.c.text_center(Font::new(12), r, c, tb.label());
        ui.c.pop_clip();
    }
}

/// Mini piano roll of one channel (§6) in `block` (one 30 px row): the pattern's whole length spans the block,
/// whatever the step scroll (§23). `bars`: the pattern's bars in ticks, the last ending at its length. `grid`: with
/// Show complete piano roll preview unticked (§17), the x of tick 0 and the pixels per tick of the steps, so the
/// preview shows the notes of the bars in view, under their steps.
#[allow(clippy::too_many_arguments)]
pub(super) fn mini_roll(
    ui: &mut Ui,
    block: Rect,
    notes: &[model::Note],
    ch: u16,
    per_step: u32,
    bars: &[(u32, u32)],
    focused: bool,
    grid: Option<(f32, f32)>,
) {
    // (separator, fill) for odd and even bars.
    let shades = if focused {
        [
            (ui.t.s(0x040709), ui.t.s(0x111416)),
            (ui.t.s(0x000002), ui.t.s(0x0a0d0f)),
        ]
    } else {
        [
            (ui.t.s(0x0a0d0f), ui.t.s(0x171a1c)),
            (ui.t.s(0x030608), ui.t.s(0x101315)),
        ]
    };
    let end = bars.last().map_or(1, |b| b.1).max(1);
    let (x0, scale) = grid.unwrap_or((block.x, block.w / end as f32));
    let x_of = |tick: u32| x0 + tick as f32 * scale;
    ui.c.push_clip(block);
    if grid.is_some() {
        ui.c.fill_rect(block, shades[0].1);
    }
    for (k, &(a, b)) in bars.iter().enumerate() {
        let span = Rect::span(x_of(a).round(), x_of(b).round(), block.y, block.bottom());
        let (sep, fill) = shades[k % 2];
        ui.c.fill_rect(span, sep);
        ui.c.fill_rect(
            Rect::span(span.x, span.right(), span.y + 1.0, span.bottom() - 1.0),
            fill,
        );
    }
    let mine: Vec<&model::Note> = notes.iter().filter(|n| n.channel == ch).collect();
    let lo = mine.iter().map(|n| n.key).min().unwrap_or(60);
    let hi = mine.iter().map(|n| n.key).max().unwrap_or(60);
    let range = f32::from((hi - lo).max(1));
    for n in mine {
        let nx = x_of(n.position);
        let len = if n.length == 0 { per_step } else { n.length };
        let nw = (len as f32 * scale - 1.0).max(2.0);
        let t = if hi == lo {
            0.5
        } else {
            f32::from(n.key - lo) / range
        };
        let ny = (block.bottom() - 7.0 - t * (block.h - 10.0)).round();
        ui.c.fill_rect(Rect::new(nx, ny, nw, 1.0), ui.t.a(0x698a6f));
        ui.c.fill_rect(Rect::new(nx, ny + 1.0, nw, 3.0), ui.t.a(0x9ed1a5));
    }
    ui.c.pop_clip();
}
