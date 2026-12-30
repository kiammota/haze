// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Piano roll note rendering: ghost notes, FL-style bevelled note bodies, hover / resize-edge feedback,
//! slide/portamento glyphs, repeat ticks, pitch labels, and live recording notes.

use super::*;

// Note rendering needs the current frame, geometry, and selection.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_notes(
    ui: &mut Ui,
    s: &State,
    f: &FrameInfo,
    l: &Layout,
    g: &Geom,
    notes: &[Note],
    ch: Option<u16>,
    sel: &[usize],
) {
    let t = ui.t;
    let ghost = t.text_faint.with_alpha(110);
    for n in notes
        .iter()
        .filter(|n| s.piano.ghosts && Some(n.channel) != ch)
    {
        if let Some(nr) = g.note_rect(n).filter(|nr| nr.intersect(&l.grid).w > 0.0) {
            ui.c.stroke_rrect(nr.inset(1.5), 2.0, 1.0, ghost);
        }
    }
    let note_layout = piano::NoteLayout::new(g, notes, ch);
    // The group a click highlighted: a cyan outline, as FL (spec: ui/piano-note-groups.md §3).
    let group_hl = crate::note_groups::highlighted(s);
    for (i, n) in notes
        .iter()
        .enumerate()
        .filter(|(_, n)| Some(n.channel) == ch)
    {
        let Some(nr) = note_layout.rect(i) else {
            continue;
        };
        let vis = nr.intersect(&l.grid);
        if vis.w <= 0.0 || vis.h <= 0.0 {
            continue;
        }
        let selected = sel.contains(&i);
        let hovered = s.piano.hover_note.filter(|&(hi, _)| hi == i);
        let name = crate::note_names::note_name(&s.session.settings, i32::from(n.key));
        let hint = format!(
            "{name}  -  velocity {}%  (Alt+wheel: adjust {})",
            (u32::from(n.velocity) * 100 + 64) / 128,
            s.piano.lane.name().to_lowercase()
        );
        ui.hit(vis, Action::PianoNote(i), hint);
        let (mut top, mut bottom, rim, text) = if selected {
            (
                t.note_sel_top,
                t.note_sel_bottom,
                t.note_sel_rim,
                t.note_sel_text,
            )
        } else if n.muted() {
            // Muted (§9): grey body, measured from FL.
            (
                ui.t.s(0x6d7276),
                ui.t.s(0x63686c),
                ui.t.s(0x474a4d),
                ui.t.tx(0xc4c8cc),
            )
        } else {
            (t.note_top, t.note_bottom, t.note_rim, t.note_text)
        };
        if hovered.is_some() {
            top = top.shade(0.08);
            bottom = bottom.shade(0.06);
        }
        let body = Rect::new(
            nr.x + 1.0,
            nr.y + 1.0,
            (nr.w - 2.0).max(1.0),
            (nr.h - 2.0).max(1.0),
        );
        ui.c.fill_rrect(nr, 2.0, rim);
        ui.c.fill_rect_gradient(body, top, bottom, 1.0);
        // Subtle FL-style top specular highlight and lower bevel for tactile separation.
        if body.h >= 5.0 {
            ui.c.fill_rect(Rect::new(body.x, body.y, body.w, 1.0), top.shade(0.14));
            ui.c.fill_rect(
                Rect::new(body.x, body.bottom() - 1.0, body.w, 1.0),
                bottom.shade(-0.10),
            );
        }
        if nr.w > 6.0 {
            let hi = top.mix(bottom, 0.45);
            ui.c.fill_rect(
                Rect::new(body.x, body.y + 1.0, 1.0, (body.h - 2.0).max(0.0)),
                hi,
            );
            ui.c.fill_rect(
                Rect::new(
                    body.right() - 1.0,
                    body.y + 1.0,
                    1.0,
                    (body.h - 2.0).max(0.0),
                ),
                hi,
            );
        }
        // Subtle resize-edge highlight when hovering a note's left or right resize handle.
        if let Some((_, Some(edge))) = hovered {
            let ex = match edge {
                piano::NoteEdge::Left => body.x,
                piano::NoteEdge::Right => (body.right() - 2.0).max(body.x),
            };
            ui.c.fill_rect(
                Rect::new(ex, body.y, 2.0_f32.min(body.w), body.h),
                ui.t.tx(0xffffff).with_alpha(150),
            );
        }
        // A repeating note shows a tick at every repeat interval inside its body (spec §7a).
        if let Some(iv) = n.repeat_ticks(s.session.project.ppq) {
            let end = n.position + piano::shown_len(&s.session, n);
            let mut at = n.position + iv;
            let px = g.x_of((n.position + iv) as f32) - g.x_of(n.position as f32);
            while at < end && px >= 2.0 {
                let x = g.x_of(at as f32).floor();
                if x >= l.grid.x && x < l.grid.right() {
                    ui.c.fill_rect(Rect::new(x, body.y, 1.0, body.h), rim);
                }
                at += iv;
            }
        }
        // Slide triangle & portamento curve.
        let mut room = nr.w;
        if (n.slide() || n.porta()) && body.w >= 8.0 && body.h >= 4.0 {
            let h = (body.h - 4.0).clamp(3.0, 9.0);
            let w = (h * 0.7).min(body.w / 2.0 - 1.0);
            let (mut x1, cy) = (body.right() - 2.0, body.y + body.h / 2.0);
            if n.slide() {
                ui.c.fill_polygon(
                    &[(x1 - w, cy - h / 2.0), (x1, cy), (x1 - w, cy + h / 2.0)],
                    text,
                );
                room = x1 - w - 2.0 - nr.x;
                x1 -= w + 2.0;
            }
            if n.porta() && x1 - w > body.x {
                let pts: Vec<(f32, f32)> = (0..=8)
                    .map(|k| {
                        let a = k as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
                        (x1 - w * a.cos(), cy + h / 2.0 - h * a.sin())
                    })
                    .collect();
                ui.c.polyline(&pts, 1.5, text);
                room = x1 - w - 2.0 - nr.x;
            }
        }
        let font = pitch_font(nr.h).or_else(|| (nr.h >= 8.5).then(|| Font::new(8)));
        if let Some(font) = font.filter(|_| room > 8.0) {
            let label = crate::note_names::note_name(&s.session.settings, i32::from(n.key));
            let pad = 3.0;
            let width = room - pad * 2.0;
            let mut font = font;
            while font.size > 8 && ui.c.text_width(font, &label) > width {
                font = Font::new(font.size - 1);
            }
            if ui.c.text_width(font, &label) <= width {
                ui.c.push_clip(Rect::new(
                    nr.x + pad,
                    nr.y + 1.0,
                    (room - pad * 2.0).max(0.0),
                    nr.h - 2.0,
                ));
                ui.c.text_mid(font, nr.x + pad, nr.cy(), text, &label);
                ui.c.pop_clip();
            }
        }
        if group_hl.contains(&i) {
            ui.c.stroke_rrect(nr.inset(0.5), 2.0, 1.5, ui.t.h(0x4fd6ff));
        }
    }
    // Notes still held while recording, growing to the playhead (spec: ui/recording.md §2 "Shown while held").
    for n in crate::record_ui::held_notes(s, f.tick)
        .iter()
        .filter(|n| f.playing && Some(n.channel) == ch)
    {
        let Some(nr) = g.note_rect(n) else { continue };
        let body = Rect::new(nr.x + 1.0, nr.y + 1.0, (nr.w - 2.0).max(1.0), nr.h - 2.0);
        let rad = 2.0;
        ui.c.fill_rrect(nr, rad, t.note_rim);
        ui.c.fill_rect_gradient(body, t.note_top, t.note_bottom, (rad - 1.0).max(0.0));
    }
    // Unified deletion dissolve & halo animation (shared with Playlist clips).
    let ripples = s.motion.borrow_mut().note_ripples();
    let note_base = t.note_top.mix(t.note_bottom, 0.5);
    let pat = s.pattern();
    for d in ripples {
        if d.pattern != pat || d.channel != ch || d.alpha <= 0.0 {
            continue;
        }
        let Some(nr) = g.note_rect(&d.note) else {
            continue;
        };
        let reach = nr.outset(10.0).intersect(&l.grid);
        if reach.is_empty() || !ui.c.visible(reach) {
            continue;
        }
        s.motion.borrow_mut().live(reach);
        super::super::delete_fx::paint_delete_fx(ui, nr, d.progress, note_base, 2.0);
    }
}
