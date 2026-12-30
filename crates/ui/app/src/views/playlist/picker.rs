// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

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
        ClipSource::Channel(ch) => s
            .session
            .project
            .channels
            .iter()
            .position(|c| c.index == ch),
        ClipSource::Pattern(_) => None,
    };
    row.and_then(|r| pl::window_icon(&s.session.project, r))
        .unwrap_or_else(|| kind_icon(kind))
}

/// Sources currently playing in the Playlist (Song mode) or active Pattern (Pattern mode),
/// used to illuminate the FL Studio-style activity bar on the right edge of Picker Panel items.
pub fn active_picker_sources(s: &State, playing: bool, song: bool, tick: f64) -> Vec<ClipSource> {
    let mut active = Vec::new();
    if !playing {
        return active;
    }
    if song {
        let tick = tick.max(0.0);
        for c in pl::clips(&s.session) {
            if c.muted || !pl::track_on(&s.session, c.track) {
                continue;
            }
            let (start, end) = c.precise_range();
            if start <= tick && tick < end && !active.contains(&c.source) {
                active.push(c.source);
            }
        }
        active.sort_unstable_by_key(|src| match *src {
            ClipSource::Pattern(n) => (0u8, n),
            ClipSource::Channel(n) => (1u8, n),
        });
    } else {
        active.push(ClipSource::Pattern(s.pattern()));
    }
    active
}

/// Picker panel: kind tabs, then the list of clip sources of that kind (§1).
pub(super) fn picker(ui: &mut Ui, s: &State, p: Rect, f: &FrameInfo) {
    let t = ui.t;
    ui.c.fill_rect(p, t.picker);
    let tab_bar = Rect::new(p.x, p.y + 1.0, p.w - 6.0, 38.0);
    ui.c.fill_rect(
        Rect::new(tab_bar.x, tab_bar.bottom() - 1.0, tab_bar.w, 1.0),
        t.grid_gap.with_alpha(160),
    );
    let tab_w = (tab_bar.w / 3.0).floor();
    for (i, (kind, hint)) in [
        (PickKind::Pattern, "Patterns"),
        (PickKind::Audio, "Audio clips"),
        (PickKind::Automation, "Automation clips"),
    ]
    .into_iter()
    .enumerate()
    {
        let icon = kind_icon(kind);
        let b = Rect::new(
            tab_bar.x + tab_w * i as f32 + 4.0,
            tab_bar.y + 5.0,
            tab_w - 8.0,
            28.0,
        );
        let hov = ui.hit(b, Action::PlPickTab(kind), hint);
        let on = s.playlist.picker == kind;
        if on {
            ui.c.fill_rrect(b, 3.0, t.button_hi.with_alpha(120));
            ui.c.fill_rect(
                Rect::new(b.x + 6.0, tab_bar.bottom() - 2.0, b.w - 12.0, 2.0),
                t.glyph,
            );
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
    let playing_sources = active_picker_sources(s, f.playing, f.song, f.tick);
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
    let scroll = s
        .playlist
        .pick_scroll
        .min((total - list.h).max(0.0))
        .max(0.0);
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
        let title = if tall {
            Rect::new(row.x, row.y, row.w, PICK_TITLE)
        } else {
            row
        };
        let body = if tall {
            Rect::span(
                row.x + 3.0,
                row.right() - 3.0,
                title.bottom(),
                row.bottom() - 3.0,
            )
        } else {
            row.inset(3.0)
        };
        let hov = ui.hit_in(
            list,
            row,
            Action::PlPick(src),
            "Click: select  -  Ctrl+click: toggle  -  Shift+click: range  -  Drag to Playlist",
        );
        let filled = pick_used(s, src);
        let k = if hov { 0.05 } else { 0.0 };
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
        if filled {
            // Used source: a button with a faint preview of its contents (pl_asher.png).
            ui.c.fill_rect(row, edge);
            ui.c.fill_rect(row.inset(1.0), face);
            preview(ui, s, src, body, tall, face);
        } else if tint.is_some() {
            ui.c.fill_rect(row, edge);
            ui.c.fill_rect(row.inset(1.0), face);
        } else {
            // Empty pattern: dark face (owner's FL screenshot).
            ui.c.fill_rect_gradient(
                row,
                ui.t.s(0x2a2d2e).shade(k),
                ui.t.s(0x232627).shade(k),
                0.0,
            );
        }
        let selected = s.playlist.pick_is_selected(src, cur);
        if selected {
            // FL Studio-style bright luminous selection frame around selected Picker items (all 3 tabs).
            ui.c.stroke_rrect(row.outset(0.5), 1.5, 1.0, ui.t.a(0x8fd65c).with_alpha(95));
            ui.c.stroke_rrect(row.inset(0.5), 1.0, 1.5, ui.t.a(0xdcf5c8));
        }
        let ic = Color::rgb(if filled { TITLE_TEXT } else { 0xa6aaab });
        icons::draw(
            ui.c,
            source_icon(s, src, pl::source_kind(&s.session, src)),
            Rect::new(row.x + 4.0, title.cy() - 6.0, 12.0, 12.0),
            ic,
        );
        let active = playing_sources.contains(&src);
        let nf = Font::new(14);
        let ty = title.cy() - ui.c.cap_mid(nf);
        let text_w = (row.w - if active { 28.0 } else { 23.0 }).max(4.0);
        ui.c.text_clip(
            nf,
            row.x + 20.0,
            ty,
            text_w,
            ic,
            &pl::source_name(&s.session, src),
        );
        if active {
            let led = t.led(0xa8e44a);
            let bar = Rect::new(row.right() - 4.5, row.y + 1.0, 3.5, (row.h - 2.0).max(0.0));
            if bar.h > 0.0 {
                // Soft inner glow + crisp FL Studio-style luminous right-edge activity strip.
                ui.c.fill_rect(
                    Rect::new(bar.x - 2.0, bar.y, 2.0, bar.h),
                    led.with_alpha(72),
                );
                ui.c.fill_rect(bar, led);
                ui.c.fill_rect(
                    Rect::new(bar.x + 1.0, bar.y, 1.5, bar.h),
                    led.mix(Color::rgb(0xffffff), 0.55),
                );
            }
        }
        if src == cur {
            let ax = list.x - 1.0;
            let mark = Color::rgb(0xe64363);
            // Crisp dark shadow behind the red active triangle so it pops cleanly over the bright selection border.
            ui.c.fill_polygon(
                &[
                    (ax, row.cy() - 6.0),
                    (ax + 7.5, row.cy()),
                    (ax, row.cy() + 6.0),
                ],
                Color::rgb(0x131718),
            );
            ui.c.fill_polygon(
                &[
                    (ax, row.cy() - 5.0),
                    (ax + 6.0, row.cy()),
                    (ax, row.cy() + 5.0),
                ],
                mark,
            );
        }
        y += pitch;
    }
    ui.c.pop_clip();
    let track = Rect::span(list.right(), bx.right() - 1.0, list.y, list.bottom());
    ui.c.fill_rect(Rect::new(track.x, track.y, 1.0, track.h), ui.t.s(0x131718));
    let tr = Rect::span(track.x + 1.0, track.right(), track.y, track.bottom());
    classic_pick_bar(ui, tr, scroll, list.h, total);
    // Footer "+": new pattern (find first empty).
    let foot = Rect::new(
        p.x + 2.0,
        bottom + 1.0,
        (bx.w - 4.0).max(14.0),
        (FOOT_H - 2.0).max(14.0),
    );
    crate::views::plus_button(
        ui,
        foot,
        Action::PlPickAdd,
        "New pattern (find first empty)",
    );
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
    let thumb = if max > 0.0 {
        (view / total * tr.h).max(14.0)
    } else {
        14.0
    };
    let off = if max > 0.0 {
        scroll / max * (tr.h - thumb)
    } else {
        0.0
    };
    let hov = ui.hit(
        tr,
        Action::Scrollbar(crate::app::Scroll::PlPick),
        crate::views::PICK_BAR_HINT,
    );
    let th = Rect::new(tr.x, tr.y + off, tr.w, thumb);
    ui.c.fill_rect(th, ui.t.s(0x36383a));
    // A light thumb under High visibility (`ui::kit::scroll_thumb`).
    let face = if crate::high_visibility::on() {
        ui::kit::scroll_thumb(ui.t, ui::kit::State::hover(hov), true)
    } else {
        ui.t.s(0x2c2e30).shade(if hov { 0.06 } else { 0.0 })
    };
    ui.c.fill_rect(th.inset(1.0), face);
    ui.c.fill_rect(
        Rect::new(th.cx() - 1.0, th.cy() - 2.5, 2.0, 5.0),
        ui.t.s(0x000000),
    );
    ui.bars.push(crate::app::Bar {
        target: crate::app::Scroll::PlPick,
        track: tr,
        vertical: true,
        max,
        view,
        thumb,
    });
}

const FOOT_H: f32 = 19.0;

/// Sources listed in the picker: used patterns only (scrolling the selector must not add rows).
pub fn pick_items(s: &State) -> Vec<ClipSource> {
    match s.playlist.picker {
        PickKind::Pattern => {
            let v = crate::patterns::listed(s);
            if v.is_empty() {
                vec![ClipSource::Pattern(1)]
            } else {
                v.into_iter().map(ClipSource::Pattern).collect()
            }
        }
        PickKind::Audio => s
            .session
            .project
            .channels
            .iter()
            .filter(|c| c.kind == model::ChannelKind::AudioClip)
            .map(|c| ClipSource::Channel(c.index))
            .collect(),
        PickKind::Automation => s
            .session
            .project
            .automations
            .iter()
            .map(|a| ClipSource::Channel(a.channel))
            .collect(),
    }
}

fn pick_used(s: &State, src: ClipSource) -> bool {
    match src {
        ClipSource::Pattern(n) => s
            .session
            .project
            .pattern(n)
            .is_some_and(|p| !p.notes.is_empty()),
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
            let Some(p) = s.session.project.pattern(n) else {
                return;
            };
            let len = crate::piano::pattern_length(&s.session, n).max(1) as f32;
            let lo = p.notes.iter().map(|n| n.key).min().unwrap_or(0);
            let hi = p.notes.iter().map(|n| n.key).max().unwrap_or(0);
            let span = f32::from(hi - lo + 1).max(6.0);
            let c = if tall { cc(t, NOTE) } else { t.s(0x5a6268) };
            for note in &p.notes {
                let x = r.x + note.position as f32 / len * r.w;
                let w =
                    (note.length.max(s.session.project.ppq as u32 / 4) as f32 / len * r.w).max(2.0);
                let y = r.bottom() - 2.0 - f32::from(note.key - lo + 1) / span * (r.h - 2.0);
                ui.c.fill_rect(Rect::new(x, y, w.min(r.right() - x).max(0.0), 2.0), c);
            }
        }
        (PickKind::Audio, ClipSource::Channel(ch)) if tall => {
            let Some(row) = s
                .session
                .project
                .channels
                .iter()
                .position(|c| c.index == ch)
            else {
                return;
            };
            let Some(path) = s.session.project.channels[row].sample_path.clone() else {
                return;
            };
            let processed = s
                .session
                .samples
                .channel_wave(&s.session.plugins, ch, row, false)
                .map(|cw| cw.wave);
            let Some(w) =
                processed.or_else(|| s.session.samples.display_wave(&s.session.settings, &path))
            else {
                return;
            };
            if w.peaks.is_empty() {
                return;
            }
            let wave = sample_wave_color(&s.session, src, t);
            let pcm = w.pcm();
            ui::kit::waveform::draw(
                ui.c,
                r,
                f64::from(r.x),
                w.frames,
                w.per,
                w.peaks.len(),
                pcm.as_ref().map(|sample| ui::kit::waveform::Pcm {
                    left: &sample.left,
                    right: &sample.right,
                    mode: ui::kit::waveform::PcmMode::Stereo,
                }),
                0.0,
                w.frames as f64 / f64::from(r.w.max(1.0)),
                (r.h * 0.5 - 0.5).max(0.5),
                1.0 / ui.c.scale.max(1.0),
                |_| 1.0,
                wave,
                None,
                |a, b| w.range(a, b),
            );
        }
        (PickKind::Automation, ClipSource::Channel(ch)) if tall => {
            let Some(a) = s.session.project.automation(ch) else {
                return;
            };
            // Over its points' span.
            let Some(end) = a.points.last().map(|p| p.beat).filter(|&b| b > 0.0) else {
                return;
            };
            let pts: Vec<(f32, f32)> = (0..=(r.w / 2.0).ceil() as usize)
                .map(|k| {
                    let x = (r.x + 2.0 * k as f32).min(r.right());
                    let beat = f64::from((x - r.x) / r.w) * end;
                    (x, pl::value_y(r, a.value_at(beat).unwrap_or(0.0)))
                })
                .collect();
            let pts = with_points(
                pts,
                a,
                (r.x, r.right()),
                |b| r.x + (b / end) as f32 * r.w,
                |v| pl::value_y(r, v),
            );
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
        let tracks = || {
            cs.iter()
                .enumerate()
                .map(|(i, c)| pl::display_clip(s, i, c).track)
        };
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
            let col = *colors.entry(key).or_insert_with(|| {
                pl::source_color(&s.session, c.source)
                    .map(rgb)
                    .unwrap_or(ui.t.clip)
                    .shade(0.2)
            });
            let y = over.y + 3.0 + f32::from(c.track - top) / span * (over.h - 6.0);
            ui.c.fill_rect(
                Rect::new(
                    over.x + c.position as f32 * k,
                    y,
                    (c.length as f32 * k).max(1.0),
                    row_h,
                ),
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
