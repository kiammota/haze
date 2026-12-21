// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Notes actually sounding at the visible pattern position.
pub(crate) fn active_notes(s: &State, tick: f64, song: bool, sounding: &[(u16, u16)]) -> Vec<usize> {
    let Some(at) = (if song { piano::pattern_tick_in_song(&s.session, tick) } else { Some(tick) }) else {
        return Vec::new();
    };
    let Some(channel) = s.session.project.channels.get(s.selected_channel).map(|c| c.index) else {
        return Vec::new();
    };
    s.session
        .project
        .pattern(s.pattern())
        .map_or(&[][..], |p| &p.notes)
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            (n.channel == channel && note_active_at(n, at, piano::shown_len(&s.session, n), sounding)).then_some(i)
        })
        .collect()
}

fn note_active_at(n: &Note, at: f64, length: u32, sounding: &[(u16, u16)]) -> bool {
    let start = f64::from(n.position);
    !n.muted() && start <= at && at < start + f64::from(length) && sounding.contains(&(n.channel, n.key))
}

pub fn paint(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    let t = ui.t;
    let channel = s.session.project.channels.get(s.selected_channel);
    let name = channel.and_then(|c| c.name.clone()).unwrap_or_else(|| "(none)".into());
    let title = "Piano roll - ";
    window_body(ui, r);
    let outer = r;
    let floating = !s.wins[Win::PianoRoll.slot().unwrap_or(0)].maxed && r.h >= 2.0 * crate::app::TITLE_H;
    let (r, _) = super::super::framed(ui, s, Win::PianoRoll, r, title, 365.0, true);
    // The target channel: name and arrow, orange with a ▾ while hovered (spec: ui/piano-target-channel.md §1).
    let font = Font::new(17);
    let nx = r.x + 365.0 + ui.c.text_width(font, title);
    let nw = ui.c.text_width(font, &name);
    // Short of the window buttons, as the title (a narrow window cuts it).
    let room = Rect::new(r.x, r.y, super::super::title_room(r, true).max(0.0), 23.0);
    ui.c.push_clip(room);
    let hov = ui.hit(
        Rect::new(nx - 2.0, r.y + 2.0, nw + 22.0, 19.0).intersect(&room),
        Action::PianoTarget,
        "Target channel (wheel: channels with notes; right-click: settings)",
    );
    let orange = t.h(0xfb9531);
    ui.c.text(font, nx, r.y + 1.0, if hov { orange } else { t.text }, &name);
    let (ax, ay) = (nx + nw + 11.0, r.y + 12.0);
    if hov {
        ui::kit::triangle(ui.c, ax, ay, 4.0, ui::kit::Dir::Down, orange);
    } else {
        ui::kit::triangle(ui.c, ax, ay, 4.0, ui::kit::Dir::Right, t.text_dim);
    }
    // The chord the selected notes make, after the channel (spec: ui/piano-chord-stamp.md §4).
    if let Some(name) = chord_name(s) {
        ui.c.text(font, ax + 14.0, r.y + 1.0, t.h(0xfb9531), &name);
    }
    ui.c.pop_clip();
    let shift = if floating { -4.0 } else { 0.0 };
    toolbar(ui, s, r, shift);
    if r.h < 2.0 * crate::app::TITLE_H {
        return; // collapsed to the title bar
    }
    let l = layout(r, s.piano.split);
    let g = Geom::new(s, l.grid);
    let ch = channel.map(|c| c.index);
    let pat = s.session.project.patterns.iter().find(|p| p.number == s.pattern());
    let notes: &[Note] = pat.map_or(&[], |p| &p.notes);
    let sel = s.piano.selection(s.pattern(), ch);
    let active = if f.playing && !f.paused { active_notes(s, f.tick, f.song, &f.sounding) } else { Vec::new() };
    // Only a ruler time selection shades the grid, and only its columns (§10).
    let range = s.piano.range.map(|(a, b)| (g.x_of(a as f32), g.x_of(b as f32)));

    // Note-colour tab (§6).
    let tab = l.tab;
    let lemon = super::super::lemon(ui);
    ui.c.fill_rect(tab, t.window_title);
    let green = t.note_top.mix(t.note_bottom, 0.6);
    if lemon {
        // Lemon (spec: ui/lemon-design.md §6): a rounded colour tile instead of the slanted tab.
        ui.c.fill_rrect(Rect::new(tab.x + 3.0, tab.y + 3.0, tab.w - 6.0, tab.h - 6.0), lk::r_btn(t), green);
    } else {
        ui.c.fill_polygon(
            &[(tab.x, tab.bottom()), (tab.x + 31.0, tab.y), (tab.right(), tab.y), (tab.right(), tab.bottom())],
            green,
        );
        ui.c.line(tab.x + 0.5, tab.bottom() - 0.5, tab.x + 31.0, tab.y + 0.5, 1.0, t.note_top.shade(0.15));
    }
    let ink = green.shade(-0.3);
    // The note type toggles (spec: ui/piano-note-properties.md §5): portamento (the step curve, O) and slide (the
    // triangle, S), lit while new notes get them.
    let (slide_on, porta_on) = piano::new_type(s);
    let porta_r = Rect::new(tab.right() - 17.0, tab.y + 3.0, 16.0, 16.0);
    let slide_r = Rect::new(tab.right() - 19.0, tab.bottom() - 20.0, 18.0, 17.0);
    let porta_hov =
        ui.hit(porta_r, Action::PianoNewType(false), "Portamento (O): new notes glide from the note before");
    let slide_hov = ui.hit(slide_r, Action::PianoNewType(true), "Slide (S): new notes slide the notes they overlap");
    let lit = t.h(0xfb9531);
    let ink_of = |on: bool, hov: bool| {
        if on {
            lit
        } else if hov {
            ink.shade(0.4)
        } else {
            ink
        }
    };
    ui.c.polyline(
        &[
            (tab.right() - 15.0, tab.y + 16.0),
            (tab.right() - 10.0, tab.y + 16.0),
            (tab.right() - 7.0, tab.y + 7.0),
            (tab.right() - 3.0, tab.y + 7.0),
        ],
        1.6,
        ink_of(porta_on, porta_hov),
    );
    ui.c.fill_polygon(
        &[
            (tab.right() - 4.0, tab.bottom() - 18.0),
            (tab.right() - 4.0, tab.bottom() - 5.0),
            (tab.right() - 17.0, tab.bottom() - 5.0),
        ],
        ink_of(slide_on, slide_hov),
    );
    // Note colours: not available yet, greyed out.
    let colours = Rect::new(tab.x, tab.y, (tab.w - 20.0).max(0.0), tab.h);
    ui.off(colours, "Note color");
    ui.veil(colours, t.window_title);

    overview(ui, s, &l, &g, notes, ch);
    // A time-signature marker shows its signature (spec: ui/pattern-time-signature.md §2).
    let markers: Vec<(u32, String)> = s
        .session
        .project
        .pattern(s.pattern())
        .map_or(&[][..], |p| &p.markers)
        .iter()
        .map(|m| (m.position, super::super::playlist::marker_label(m)))
        .collect();
    ruler(ui, &l, &g, range, s.session.pat_pos, &markers);
    // Lit keys: the one held with the mouse and this channel's notes playing now (§4).
    let mut lit: Vec<i32> = s.piano.held.into_iter().collect();
    lit.extend(s.piano.typed.iter().filter(|&&(c, _)| Some(c) == ch).map(|&(_, k)| k));
    lit.extend(f.sounding.iter().filter(|&&(c, _)| Some(c) == ch).map(|&(_, k)| i32::from(k)));
    ui.live(Live::Sounding, l.keys);
    keyboard(ui, s, &l, &g, &lit, piano::label_root(s));
    grid(
        ui,
        s,
        &l,
        &g,
        GridPaint { range, spans: &piano::highlight_spans(s), highlights: s.piano.highlights, lit: &lit },
    );

    // Notes: ghosts of the other channels first (when shown, Alt+V), then this channel's (§5).
    ui.hit(
        l.grid,
        Action::PianoGrid,
        "Piano roll: click to add a note, drag a note to move it or its end to resize, right-click to delete",
    );
    ui.c.push_clip(l.grid);
    let ghost = t.text_faint.with_alpha(110);
    for n in notes.iter().filter(|n| s.piano.ghosts && Some(n.channel) != ch) {
        if let Some(nr) = g.note_rect(n).filter(|nr| nr.intersect(&l.grid).w > 0.0) {
            ui.c.stroke_rrect(nr.inset(1.5), if lemon { 3.0 } else { 2.0 }, 1.0, ghost);
        }
    }
    let note_layout = piano::NoteLayout::new(&g, notes, ch);
    // The group a click highlighted: a cyan outline, as FL (spec: ui/piano-note-groups.md §3).
    let group_hl = crate::note_groups::highlighted(s);
    for (i, n) in notes.iter().enumerate().filter(|(_, n)| Some(n.channel) == ch) {
        let Some(nr) = note_layout.rect(i) else { continue };
        let vis = nr.intersect(&l.grid);
        if vis.w <= 0.0 || vis.h <= 0.0 {
            continue;
        }
        let selected = sel.contains(&i);
        let name = crate::note_names::note_name(&s.session.settings, i32::from(n.key));
        let hint = format!("{name}  -  velocity {}%", (u32::from(n.velocity) * 100 + 64) / 128);
        ui.hit(vis, Action::PianoNote(i), hint);
        let (top, bottom, rim, text) = if selected {
            (t.note_sel_top, t.note_sel_bottom, t.note_sel_rim, t.note_sel_text)
        } else if n.muted() {
            // Muted (§9): grey body, measured from FL.
            (ui.t.s(0x6d7276), ui.t.s(0x63686c), ui.t.s(0x474a4d), ui.t.tx(0xc4c8cc))
        } else {
            (t.note_top, t.note_bottom, t.note_rim, t.note_text)
        };
        let body = Rect::new(nr.x + 1.0, nr.y + 1.0, (nr.w - 2.0).max(1.0), (nr.h - 2.0).max(1.0));
        if lemon {
            // Rounded-square notes: rim, then the body as a soft top-light gradient.
            let rad = 3.5f32.min(nr.w / 2.0).min(nr.h / 2.0);
            ui.c.fill_rrect(nr, rad, rim);
            ui.c.fill_rect_gradient(body, top, bottom, (rad - 1.0).max(0.0));
        } else {
            ui.c.fill_rrect(nr, 2.0, rim);
            ui.c.fill_rect_gradient(body, top, bottom, 1.0);
        }
        if nr.w > 6.0 && !lemon {
            let hi = top.mix(bottom, 0.45);
            ui.c.fill_rect(Rect::new(body.x, body.y + 1.0, 1.0, body.h - 2.0), hi);
            ui.c.fill_rect(Rect::new(body.right() - 1.0, body.y + 1.0, 1.0, body.h - 2.0), hi);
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
        // A slide note shows a small filled triangle at its right end, a note with its own portamento switch a small
        // curved stroke (spec: ui/settings-choices.md "Input: Click-and-hold and both mouse buttons (2026-10-16)";
        // flp/events/patterns.md "Note flags"; audio/note-rules.md). The key name keeps clear of them.
        let mut room = nr.w;
        if (n.slide() || n.porta()) && body.w >= 8.0 && body.h >= 4.0 {
            let h = (body.h - 4.0).clamp(3.0, 9.0);
            let w = (h * 0.7).min(body.w / 2.0 - 1.0);
            let (mut x1, cy) = (body.right() - 2.0, body.y + body.h / 2.0);
            if n.slide() {
                ui.c.fill_polygon(&[(x1 - w, cy - h / 2.0), (x1, cy), (x1 - w, cy + h / 2.0)], text);
                room = x1 - w - 2.0 - nr.x;
                x1 -= w + 2.0;
            }
            if n.porta() && x1 - w > body.x {
                // A quarter of an ellipse rising from the lower left to the upper right.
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
            let pad = if lemon { 4.0 } else { 3.0 };
            let width = room - pad * 2.0;
            let mut font = font;
            while font.size > 8 && ui.c.text_width(font, &label) > width {
                font = Font::new(font.size - 1);
            }
            if ui.c.text_width(font, &label) <= width {
                ui.c.push_clip(Rect::new(nr.x + pad, nr.y + 1.0, (room - pad * 2.0).max(0.0), nr.h - 2.0));
                ui.c.text_mid(font, nr.x + pad, nr.cy(), text, &label);
                ui.c.pop_clip();
            }
        }
        if group_hl.contains(&i) {
            let rad = if lemon { 3.5f32.min(nr.w / 2.0).min(nr.h / 2.0) } else { 2.0 };
            ui.c.stroke_rrect(nr.inset(0.5), rad, 1.5, ui.t.h(0x4fd6ff));
        }
        if active.contains(&i) {
            let rad = if lemon { 3.5f32.min(nr.w / 2.0).min(nr.h / 2.0) } else { 2.0 };
            ui.c.stroke_rrect(nr.inset(0.5), rad, 1.5, t.key_lit);
        }
    }
    // Notes still held while recording, growing to the playhead (spec: ui/recording.md §2 "Shown while held").
    for n in crate::record_ui::held_notes(s, f.tick).iter().filter(|n| f.playing && Some(n.channel) == ch) {
        let Some(nr) = g.note_rect(n) else { continue };
        let body = Rect::new(nr.x + 1.0, nr.y + 1.0, (nr.w - 2.0).max(1.0), nr.h - 2.0);
        let rad = if lemon { 3.5f32.min(nr.w / 2.0).min(nr.h / 2.0) } else { 2.0 };
        ui.c.fill_rrect(nr, rad, t.note_rim);
        ui.c.fill_rect_gradient(body, t.note_top, t.note_bottom, (rad - 1.0).max(0.0));
    }
    // Tool overlays (§9): marquee and zoom box (orange, rounded), slice and scrub lines.
    match s.piano.overlay {
        Some(Overlay::Marquee(selection)) => {
            let m = g.selection_rect(selection);
            let orange = t.pill;
            ui.c.fill_rrect(m, 4.0, orange.with_alpha(48));
            ui.c.stroke_rrect(m.inset(0.5), 4.0, 1.5, orange);
        }
        Some(Overlay::ZoomBox(m)) => {
            let orange = t.pill;
            ui.c.fill_rrect(m, 4.0, orange.with_alpha(48));
            ui.c.stroke_rrect(m.inset(0.5), 4.0, 1.5, orange);
        }
        Some(Overlay::Slice(tick)) => {
            let x = g.x_of(tick as f32).round();
            ui.c.fill_rect(Rect::new(x - 1.0, l.grid.y, 2.0, l.grid.h), t.pill);
        }
        Some(Overlay::Scrub(tick)) => {
            let x = g.x_of(tick).round();
            ui.c.fill_rect(Rect::new(x, l.grid.y, 1.0, l.grid.h), ui.t.tx(0xffffff).with_alpha(200));
        }
        None => {}
    }
    // Playhead: the pattern's own in pattern mode; in song mode where the song is in this pattern, while a clip of
    // it plays there.
    let head = if !f.playing {
        None
    } else if f.song {
        piano::pattern_tick_in_song(&s.session, f.tick)
    } else {
        Some(f.tick)
    };
    if let Some(tick) = head {
        let x = g.x_of(tick as f32);
        ui.c.fill_rect(Rect::new(x, l.grid.y, 1.5, l.grid.h), t.playhead);
    } else if let Some(tick) = (!f.playing && s.song_mode())
        .then(|| piano::pattern_tick_in_song(&s.session, f64::from(s.session.song_pos)))
        .flatten()
    {
        // Stopped in song mode on a place where this pattern plays: a grey line there.
        let x = g.x_of(tick as f32).round();
        ui.c.fill_rect(Rect::new(x - 1.0, l.grid.y, 3.0, l.grid.h), ui.t.s(0x38373b));
        ui.c.fill_rect(Rect::new(x, l.grid.y, 1.0, l.grid.h), ui.t.s(0x53585c));
    } else if !f.playing {
        // Stopped: a grey line at the play-start marker (§10).
        let x = g.x_of(s.session.pat_pos as f32).round();
        ui.c.fill_rect(Rect::new(x - 1.0, l.grid.y, 3.0, l.grid.h), ui.t.s(0x38373b));
        ui.c.fill_rect(Rect::new(x, l.grid.y, 1.0, l.grid.h), ui.t.s(0x53585c));
    }
    ui.c.pop_clip();

    // Vertical scroll bar: arrow buttons at its ends; small scroll bars have none and run along the grid.
    ui.c.fill_rect(Rect::new(l.vscroll.x, l.ruler.y, l.vscroll.w, l.grid.bottom() - l.ruler.y), t.scrollbar);
    let track = if super::super::small_scrollbars() {
        Rect::new(l.vscroll.x + 1.0, l.grid.y, l.vscroll.w - 2.0, l.grid.h)
    } else {
        let up = Rect::new(l.vscroll.x, l.grid.y - 19.0, l.vscroll.w, 19.0);
        let down = Rect::new(l.vscroll.x, l.grid.bottom() - 19.0, l.vscroll.w, 19.0);
        arrow_button(ui, up, 2, Scroll::PianoY);
        arrow_button(ui, down, 3, Scroll::PianoY);
        Rect::new(l.vscroll.x + 1.0, up.bottom(), l.vscroll.w - 2.0, (down.y - up.bottom()).max(0.0))
    };
    super::super::scrollbar(ui, track, true, s.piano.scroll_y, l.grid.h, (TOP_KEY + 1) as f32 * g.row, Scroll::PianoY);

    velocity_panel(ui, s, &l, &g, notes, ch, &sel);
    if s.lane_menu {
        ui.scaled(super::super::popup_scale(ui.c.scale), |ui, k| lane_menu(ui, s, &l, k));
    }
    resize_zones(ui, s, Win::PianoRoll, outer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_only_sounding_notes_inside_their_span() {
        let n = Note { length: 24, ..Note::step(2, 48) };
        let sound = [(2, n.key)];
        assert!(!note_active_at(&n, 47.9, 24, &sound));
        assert!(note_active_at(&n, 48.0, 24, &sound));
        assert!(note_active_at(&n, 71.9, 24, &sound));
        assert!(!note_active_at(&n, 72.0, 24, &sound));
        assert!(!note_active_at(&n, 50.0, 24, &[(3, n.key)]));
        assert!(!note_active_at(&Note { group: Note::MUTED, ..n }, 50.0, 24, &sound));
    }
}
