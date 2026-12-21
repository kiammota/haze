// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// The icon of a kind of clip source: its picker tab's, also drawn on the left of its picker items and clip titles
/// (Haze, ui/playlist.md §1).
fn kind_icon(kind: PickKind) -> Icon {
    match kind {
        PickKind::Pattern => Icon::PianoRoll,
        PickKind::Audio => Icon::Wave,
        PickKind::Automation => Icon::Slide,
    }
}

/// The icon of clip source `src` (of kind `kind`): its channel's Change icon... choice, else its kind's.
pub(super) fn source_icon(s: &State, src: ClipSource, kind: PickKind) -> Icon {
    let row = match src {
        ClipSource::Channel(ch) => s.session.project.channels.iter().position(|c| c.index == ch),
        ClipSource::Pattern(_) => None,
    };
    row.and_then(|r| pl::window_icon(&s.session.project, r)).unwrap_or_else(|| kind_icon(kind))
}

/// Picker panel: kind tabs, then the list of clip sources of that kind (§1).
pub(super) fn picker(ui: &mut Ui, s: &State, p: Rect) {
    let t = ui.t;
    ui.c.fill_rect(p, t.picker);
    let tab_bar = Rect::new(p.x, p.y + 1.0, p.w - 6.0, 38.0);
    ui.c.fill_rect(Rect::new(tab_bar.x, tab_bar.bottom() - 1.0, tab_bar.w, 1.0), t.grid_gap.with_alpha(160));
    let tab_w = (tab_bar.w / 3.0).floor();
    for (i, (kind, hint)) in
        [(PickKind::Pattern, "Patterns"), (PickKind::Audio, "Audio clips"), (PickKind::Automation, "Automation clips")]
            .into_iter()
            .enumerate()
    {
        let icon = kind_icon(kind);
        let b = Rect::new(tab_bar.x + tab_w * i as f32 + 4.0, tab_bar.y + 5.0, tab_w - 8.0, 28.0);
        let hov = ui.hit(b, Action::PlPickTab(kind), hint);
        let on = s.playlist.picker == kind;
        if on {
            ui.c.fill_rrect(b, 3.0, t.button_hi.with_alpha(120));
            ui.c.fill_rect(Rect::new(b.x + 6.0, tab_bar.bottom() - 2.0, b.w - 12.0, 2.0), t.glyph);
        } else if hov {
            ui.c.fill_rrect(b, 3.0, t.button_hi.with_alpha(70));
        }
        icons::draw(
            ui.c,
            icon,
            Rect::new(b.cx() - 9.0, b.cy() - 9.0, 18.0, 18.0),
            if on {
                t.glyph
            } else if hov {
                t.text
            } else {
                t.text_faint
            },
        );
    }
    let items: Vec<ClipSource> = pick_items(s);
    let cur = pl::source(s);
    // spec: ui/playlist.md §1a (picker panel, measured from FL): framed list + 15 px scroll bar, 19 px footer with "+".
    let bottom = p.bottom() - FOOT_H;
    let bx = Rect::span(p.x, p.right() - 6.0, p.y + 42.0, bottom);
    if bx.h < 8.0 {
        return;
    }
    ui.c.fill_rect(bx, ui.t.s(0x131718));
    let list = Rect::span(bx.x + 1.0, bx.right() - 16.0, bx.y + 1.0, bx.bottom() - 1.0);
    ui.c.fill_rect(list, ui.t.s(0x202527));
    ui.hit(list, Action::PlPickList, "");
    // Each list keeps its own item size (a right-drag on the scroll bar, spec: ui/scroll-bars.md §3).
    let pitch = s.playlist.pick_row();
    let total = items.len() as f32 * pitch + 4.0;
    let scroll = s.playlist.pick_scroll.min((total - list.h).max(0.0)).max(0.0);
    ui.c.push_clip(list);
    let mut y = list.y + 3.0 - scroll;
    for src in items {
        if y > list.bottom() {
            break;
        }
        if y + pitch < list.y {
            y += pitch;
            continue;
        }
        let row = Rect::new(list.x + 2.0, y, list.w - 4.0, pitch - 1.0);
        // A taller item: the name in a title strip, its contents previewed under it (FL's resized picker).
        let tall = pitch > PICK_ROW;
        let title = if tall { Rect::new(row.x, row.y, row.w, PICK_TITLE) } else { row };
        let body = if tall {
            Rect::span(row.x + 3.0, row.right() - 3.0, title.bottom(), row.bottom() - 3.0)
        } else {
            row.inset(3.0)
        };
        let hov = ui.hit_in(list, row, Action::PlPick(src), "Select clip source (right-click for its menu)");
        let filled = pick_used(s, src);
        let k = if hov { 0.05 } else { 0.0 };
        let lemon = crate::views::lemon(ui);
        // The source's colour, as its clips' titles take it (§2): an audio or automation clip's channel colour, a
        // pattern's own colour when it has one; an unused source a darker shade of it.
        let tint = match src {
            ClipSource::Pattern(_) => pl::source_color(&s.session, src),
            ClipSource::Channel(_) => pl::clip_tint(&s.session, src),
        }
        .map(rgb);
        let (edge, face) = match tint {
            Some(c) if filled => (offset(c, -42), offset(c, -17)),
            Some(c) => (offset(c, -70), offset(c, -55)),
            None if filled => (ui.t.s(0x2f3539), ui.t.s(0x464e53)),
            None => (ui.t.s(0x2a2d2e), ui.t.s(0x2a2d2e)),
        };
        let face = face.shade(k);
        if filled && lemon {
            lk::outlined(ui.c, row, lk::r_btn(ui.t), edge, face);
            preview(ui, s, src, body, tall, face);
        } else if filled {
            // Used source: a button with a faint preview of its contents (pl_asher.png).
            ui.c.fill_rect(row, edge);
            ui.c.fill_rect(row.inset(1.0), face);
            preview(ui, s, src, body, tall, face);
        } else if lemon {
            ui.c.fill_rrect(row, lk::r_btn(ui.t), face);
        } else if tint.is_some() {
            ui.c.fill_rect(row, edge);
            ui.c.fill_rect(row.inset(1.0), face);
        } else {
            // Empty pattern: dark face (owner's FL screenshot).
            ui.c.fill_rect_gradient(row, ui.t.s(0x2a2d2e).shade(k), ui.t.s(0x232627).shade(k), 0.0);
        }
        if src == cur && !filled {
            ui.c.stroke_rrect(row.inset(0.5), if lemon { lk::r_btn(ui.t) } else { 0.0 }, 1.0, ui.t.a(0xa8e44a));
        }
        let ic = Color::rgb(if filled { TITLE_TEXT } else { 0xa6aaab });
        icons::draw(
            ui.c,
            source_icon(s, src, pl::source_kind(&s.session, src)),
            Rect::new(row.x + 4.0, title.cy() - 6.0, 12.0, 12.0),
            ic,
        );
        let nf = Font::new(14);
        let ty = title.cy() - ui.c.cap_mid(nf);
        ui.c.text_clip(nf, row.x + 20.0, ty, row.w - 23.0, ic, &pl::source_name(&s.session, src));
        if src == cur {
            let ax = list.x - 1.0;
            let mark = if lemon { ui.t.accent } else { Color::rgb(0xe64363) };
            ui.c.fill_polygon(&[(ax, row.cy() - 5.0), (ax + 6.0, row.cy()), (ax, row.cy() + 5.0)], mark);
        }
        y += pitch;
    }
    ui.c.pop_clip();
    let track = Rect::span(list.right(), bx.right() - 1.0, list.y, list.bottom());
    ui.c.fill_rect(Rect::new(track.x, track.y, 1.0, track.h), ui.t.s(0x131718));
    let tr = Rect::span(track.x + 1.0, track.right(), track.y, track.bottom());
    if crate::views::lemon(ui) {
        // The Lemon design's scroll bar, as the other views' (spec: ui/lemon-design.md).
        crate::views::scrollbar(ui, tr, true, scroll, list.h, total, crate::app::Scroll::PlPick);
    } else {
        classic_pick_bar(ui, tr, scroll, list.h, total);
    }
    // Footer "+": new pattern (find first empty).
    let foot = Rect::new(p.x, bottom, bx.w, FOOT_H);
    let hov = ui.hit(foot, Action::PlPickAdd, "New pattern (find first empty)");
    let pc = if hov { ui.t.tx(0xa0a4a6) } else { ui.t.s(0x545657) };
    let (cx, cy) = ((list.x + list.right()) / 2.0, foot.y + FOOT_H / 2.0);
    ui.c.fill_rect(Rect::new(cx - 3.5, cy - 0.5, 8.0, 2.0), pc);
    ui.c.fill_rect(Rect::new(cx - 0.5, cy - 3.5, 2.0, 8.0), pc);
}

/// The picker's scroll bar in the Classic design (§1a, measured from FL): bordered dithered track, raised thumb with
/// a dark grip.
fn classic_pick_bar(ui: &mut Ui, tr: Rect, scroll: f32, view: f32, total: f32) {
    ui.c.fill_rect(tr, ui.t.s(0x212426));
    let mut yy = tr.y;
    while yy < tr.bottom() {
        ui.c.fill_rect(Rect::new(tr.x, yy, tr.w, 1.0), ui.t.s(0x23272a));
        yy += 2.0;
    }
    let max = (total - view).max(0.0);
    let thumb = if max > 0.0 { (view / total * tr.h).max(14.0) } else { 14.0 };
    let off = if max > 0.0 { scroll / max * (tr.h - thumb) } else { 0.0 };
    let hov = ui.hit(tr, Action::Scrollbar(crate::app::Scroll::PlPick), crate::views::PICK_BAR_HINT);
    let th = Rect::new(tr.x, tr.y + off, tr.w, thumb);
    ui.c.fill_rect(th, ui.t.s(0x36383a));
    // A light thumb under High visibility (`ui::kit::scroll_thumb`).
    let face = if crate::high_visibility::on() {
        ui::kit::scroll_thumb(ui.t, ui::kit::State::hover(hov), true)
    } else {
        ui.t.s(0x2c2e30).shade(if hov { 0.06 } else { 0.0 })
    };
    ui.c.fill_rect(th.inset(1.0), face);
    ui.c.fill_rect(Rect::new(th.cx() - 1.0, th.cy() - 2.5, 2.0, 5.0), ui.t.s(0x000000));
    ui.bars.push(crate::app::Bar { target: crate::app::Scroll::PlPick, track: tr, vertical: true, max, view, thumb });
}

const FOOT_H: f32 = 19.0;

/// Sources listed in the picker: used patterns only (scrolling the selector must not add rows).
pub fn pick_items(s: &State) -> Vec<ClipSource> {
    match s.playlist.picker {
        PickKind::Pattern => {
            let v = crate::patterns::listed(s);
            if v.is_empty() { vec![ClipSource::Pattern(1)] } else { v.into_iter().map(ClipSource::Pattern).collect() }
        }
        PickKind::Audio => s
            .session
            .project
            .channels
            .iter()
            .filter(|c| c.kind == model::ChannelKind::AudioClip)
            .map(|c| ClipSource::Channel(c.index))
            .collect(),
        PickKind::Automation => s.session.project.automations.iter().map(|a| ClipSource::Channel(a.channel)).collect(),
    }
}

fn pick_used(s: &State, src: ClipSource) -> bool {
    match src {
        ClipSource::Pattern(n) => s.session.project.pattern(n).is_some_and(|p| !p.notes.is_empty()),
        _ => true,
    }
}

/// Preview of a picker item's contents in `r`: a pattern's notes, faint behind the name of an item at the measured
/// size; a `tall` item (resized, spec: ui/scroll-bars.md §3) shows them, an audio clip's waveform or an automation
/// clip's curve under its title strip, as a clip's body shows them (§2). `face`: the item's colour.
fn preview(ui: &mut Ui, s: &State, src: ClipSource, r: Rect, tall: bool, face: Color) {
    if r.h < 4.0 {
        return;
    }
    let t = ui.t;
    match (pl::source_kind(&s.session, src), src) {
        (PickKind::Pattern, ClipSource::Pattern(n)) => {
            let Some(p) = s.session.project.pattern(n) else { return };
            let len = crate::piano::pattern_length(&s.session, n).max(1) as f32;
            let lo = p.notes.iter().map(|n| n.key).min().unwrap_or(0);
            let hi = p.notes.iter().map(|n| n.key).max().unwrap_or(0);
            let span = f32::from(hi - lo + 1).max(6.0);
            let c = if tall { cc(t, NOTE) } else { t.s(0x5a6268) };
            for note in &p.notes {
                let x = r.x + note.position as f32 / len * r.w;
                let w = (note.length.max(s.session.project.ppq as u32 / 4) as f32 / len * r.w).max(2.0);
                let y = r.bottom() - 2.0 - f32::from(note.key - lo + 1) / span * (r.h - 2.0);
                ui.c.fill_rect(Rect::new(x, y, w.min(r.right() - x).max(0.0), 2.0), c);
            }
        }
        (PickKind::Audio, ClipSource::Channel(ch)) if tall => {
            let Some(path) = s.session.project.channel(ch).and_then(|c| c.sample_path.clone()) else { return };
            let Some(w) = s.session.samples.wave(&s.session.settings, &path) else { return };
            if w.peaks.is_empty() {
                return;
            }
            // The whole sample: each pixel column spans its peaks' minimum to maximum.
            let wave = pl::clip_tint(&s.session, src).map(rgb).map_or(cc(t, WAVE), |c| offset(c, 80));
            let (mid, amp) = (r.cy(), r.h / 2.0 - 1.0);
            let n = r.w.floor().max(1.0) as usize;
            let (mut top, mut bottom) = (Vec::with_capacity(n), Vec::with_capacity(n));
            for i in 0..n {
                let a = (i * w.peaks.len() / n).min(w.peaks.len() - 1);
                let b = ((i + 1) * w.peaks.len() / n).max(a + 1).min(w.peaks.len());
                let (lo, hi) = w.range(a, b).expect("a waveform column has at least one peak");
                let x = r.x + i as f32 + 0.5;
                top.push((x, mid - hi.clamp(-1.0, 1.0) * amp - 0.35));
                bottom.push((x, mid - lo.clamp(-1.0, 1.0) * amp + 0.35));
            }
            top.extend(bottom.into_iter().rev());
            ui.c.fill_polygon(&top, wave);
        }
        (PickKind::Automation, ClipSource::Channel(ch)) if tall => {
            let Some(a) = s.session.project.automation(ch) else { return };
            // Over its points' span.
            let Some(end) = a.points.last().map(|p| p.beat).filter(|&b| b > 0.0) else { return };
            let pts: Vec<(f32, f32)> = (0..=(r.w / 2.0).ceil() as usize)
                .map(|k| {
                    let x = (r.x + 2.0 * k as f32).min(r.right());
                    let beat = f64::from((x - r.x) / r.w) * end;
                    (x, pl::value_y(r, a.value_at(beat).unwrap_or(0.0)))
                })
                .collect();
            let pts = with_points(pts, a, (r.x, r.right()), |b| r.x + (b / end) as f32 * r.w, |v| pl::value_y(r, v));
            let mut area = pts.clone();
            area.push((r.right(), r.bottom()));
            area.push((r.x, r.bottom()));
            ui.c.fill_polygon(&area, face.shade(0.07));
            ui.c.polyline(&pts, 1.5, cc(t, CURVE));
        }
        _ => {}
    }
}

/// Miniature of the arrangement inside the overview bar (§1).
pub(super) fn overview(ui: &mut Ui, s: &State, over: Rect, total_ticks: f32) {
    if !ui.c.visible(over) {
        return;
    }
    let cs = pl::clips(&s.session);
    let k = over.w / total_ticks.max(1.0);
    if !cs.is_empty() && !super::miniature::paint(ui.c, ui.t, s, over, total_ticks) {
        // The overview shows the drag preview, including clips moved beyond the original track range.
        let tracks = || cs.iter().enumerate().map(|(i, c)| pl::display_clip(s, i, c).track);
        let top = tracks().min().unwrap_or(0);
        let bottom = tracks().max().unwrap_or(0);
        let span = f32::from(bottom - top + 1).max(1.0);
        let row_h = ((over.h - 6.0) / span).clamp(1.0, 3.0);
        let mut colors = std::collections::HashMap::new();
        for (i, c) in cs.iter().enumerate() {
            let c = pl::display_clip(s, i, c);
            let key = match c.source {
                model::ClipSource::Pattern(n) => (false, n),
                model::ClipSource::Channel(n) => (true, n),
            };
            let col = *colors
                .entry(key)
                .or_insert_with(|| pl::source_color(&s.session, c.source).map(rgb).unwrap_or(ui.t.clip).shade(0.2));
            let y = over.y + 3.0 + f32::from(c.track - top) / span * (over.h - 6.0);
            ui.c.fill_rect(
                Rect::new(over.x + c.position as f32 * k, y, (c.length as f32 * k).max(1.0), row_h),
                col.with_alpha(170),
            );
        }
    }
    // A flag per time marker (§7a "Look"): a 5 x 5 px right triangle with its upright edge on the marker's place, in its
    // action's colour, the edge a darker shade.
    for m in pl::markers(&s.session) {
        let x = (over.x + m.position as f32 * k).round();
        let col = Color::rgb(match m.kind {
            TimeMarker::PLAIN | TimeMarker::LOOP | TimeMarker::SKIP => 0xffffa9,
            TimeMarker::MARKER_LOOP => 0xa9ffff,
            TimeMarker::PAUSE => 0xffa9ff,
            TimeMarker::START => 0xff0000,
            _ => 0xffffff,
        });
        let y = over.y + 1.0;
        ui.c.fill_polygon(&[(x, y), (x + 6.0, y), (x, y + 6.0)], col.shade(-0.4));
        ui.c.fill_polygon(&[(x, y), (x + 5.0, y), (x, y + 5.0)], col);
    }
}
