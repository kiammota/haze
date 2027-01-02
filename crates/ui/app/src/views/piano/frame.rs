// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Notes actually sounding at the visible pattern position.
pub(crate) fn active_notes(
    s: &State,
    tick: f64,
    song: bool,
    sounding: &[(u16, u16)],
) -> Vec<usize> {
    let Some(at) = (if song {
        piano::pattern_tick_in_song(&s.session, tick)
    } else {
        Some(tick)
    }) else {
        return Vec::new();
    };
    let Some(channel) = s
        .session
        .project
        .channels
        .get(s.selected_channel)
        .map(|c| c.index)
    else {
        return Vec::new();
    };
    s.session
        .project
        .pattern(s.pattern())
        .map_or(&[][..], |p| &p.notes)
        .iter()
        .enumerate()
        .filter_map(|(i, n)| {
            (n.channel == channel
                && note_active_at(n, at, piano::shown_len(&s.session, n), sounding))
            .then_some(i)
        })
        .collect()
}

fn note_active_at(n: &Note, at: f64, length: u32, sounding: &[(u16, u16)]) -> bool {
    let start = f64::from(n.position);
    !n.muted()
        && start <= at
        && at < start + f64::from(length)
        && sounding.contains(&(n.channel, n.key))
}

pub fn paint(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    let t = ui.t;
    let channel = s.session.project.channels.get(s.selected_channel);
    let name = channel
        .and_then(|c| c.name.clone())
        .unwrap_or_else(|| "(none)".into());
    let title = "Piano roll - ";
    window_body(ui, r);
    let outer = r;
    let floating = !s.dock_manages(Win::PianoRoll)
        && !s.wins[Win::PianoRoll.slot().unwrap_or(0)].maxed
        && r.h >= 2.0 * crate::app::TITLE_H;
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
    ui.c.text(
        font,
        nx,
        r.y + 1.0,
        if hov { orange } else { t.text },
        &name,
    );
    let (ax, ay) = (nx + nw + 11.0, r.y + 12.0);
    let target = Rect::new(nx - 2.0, r.y + 2.0, nw + 22.0, 19.0).intersect(&room);
    let open = ui.menu_open_at(target);
    ui.menu_arrow(
        ax,
        ay,
        ui::kit::MenuIndicator::triangle(4.0),
        target,
        hov,
        open,
        if hov { orange } else { t.text_dim },
    );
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
    let pat = s
        .session
        .project
        .patterns
        .iter()
        .find(|p| p.number == s.pattern());
    let notes: &[Note] = pat.map_or(&[], |p| &p.notes);
    let sel = s.piano.selection(s.pattern(), ch);
    let active = if f.playing && !f.paused {
        active_notes(s, f.tick, f.song, &f.sounding)
    } else {
        Vec::new()
    };
    // Only a ruler time selection shades the grid, and only its columns (§10).
    let range = s
        .piano
        .range
        .map(|(a, b)| (g.x_of(a as f32), g.x_of(b as f32)));

    // Note-colour tab (§6).
    let tab = l.tab;
    ui.c.fill_rect(tab, t.window_title);
    let green = t.note_top.mix(t.note_bottom, 0.6);
    ui.c.fill_polygon(
        &[
            (tab.x, tab.bottom()),
            (tab.x + 31.0, tab.y),
            (tab.right(), tab.y),
            (tab.right(), tab.bottom()),
        ],
        green,
    );
    ui.c.line(
        tab.x + 0.5,
        tab.bottom() - 0.5,
        tab.x + 31.0,
        tab.y + 0.5,
        1.0,
        t.note_top.shade(0.15),
    );
    let ink = green.shade(-0.3);
    // The note type toggles (spec: ui/piano-note-properties.md §5): portamento (the step curve, O) and slide (the
    // triangle, S), lit while new notes get them.
    let (slide_on, porta_on) = piano::new_type(s);
    let porta_r = Rect::new(tab.right() - 17.0, tab.y + 3.0, 16.0, 16.0);
    let slide_r = Rect::new(tab.right() - 19.0, tab.bottom() - 20.0, 18.0, 17.0);
    let porta_hov = ui.hit(
        porta_r,
        Action::PianoNewType(false),
        "Portamento (O): new notes glide from the note before",
    );
    let slide_hov = ui.hit(
        slide_r,
        Action::PianoNewType(true),
        "Slide (S): new notes slide the notes they overlap",
    );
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
    let active_head = if !f.playing {
        None
    } else if f.song {
        piano::pattern_tick_in_song(&s.session, f.tick)
    } else {
        Some(f.tick)
    };
    let ruler_tick = active_head
        .or_else(|| {
            (!f.playing && s.song_mode())
                .then(|| piano::pattern_tick_in_song(&s.session, f64::from(s.session.song_pos)))
                .flatten()
        })
        .unwrap_or_else(|| f64::from(s.session.pat_pos));
    ruler(
        ui,
        &l,
        &g,
        range,
        ruler_tick as f32,
        active_head.is_some(),
        &markers,
    );
    // Lit keys: the one held with the mouse and this channel's notes playing now (§4).
    let mut lit: Vec<i32> = s.piano.held.into_iter().collect();
    lit.extend(
        s.piano
            .typed
            .iter()
            .filter(|&&(c, _)| Some(c) == ch)
            .map(|&(_, k)| k),
    );
    lit.extend(
        f.sounding
            .iter()
            .filter(|&&(c, _)| Some(c) == ch)
            .map(|&(_, k)| i32::from(k)),
    );
    ui.live(Live::Sounding, l.keys);
    keyboard(ui, s, &l, &g, &lit, piano::label_root(s));
    grid(
        ui,
        s,
        &l,
        &g,
        GridPaint {
            range,
            spans: &piano::highlight_spans(s),
            highlights: s.piano.highlights,
        },
    );

    // Notes: ghosts of the other channels first (when shown, Alt+V), then this channel's (§5).
    ui.hit(
        l.grid,
        Action::PianoGrid,
        "Piano roll: click to add a note, drag a note to move it or its end to resize, right-click to delete",
    );
    ui.c.push_clip(l.grid);
    draw_notes(ui, s, f, &l, &g, notes, ch, &sel);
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
        Some(Overlay::Slice { tick, k0, k1 }) => {
            let x = g.x_of(tick as f32).round();
            let top = g.y_of(k0.max(k1)).max(l.grid.y);
            let bottom = (g.y_of(k0.min(k1)) + g.row).min(l.grid.bottom());
            if bottom > top {
                ui.c.fill_rect(
                    Rect::new(x - 1.0, top, 2.0, bottom - top),
                    Color::rgb(0xff7a5a),
                );
            }
        }
        Some(Overlay::Scrub(tick)) => {
            let x = g.x_of(tick).round();
            ui.c.fill_rect(
                Rect::new(x, l.grid.y, 1.0, l.grid.h),
                ui.t.tx(0xffffff).with_alpha(200),
            );
        }
        None => {}
    }
    // Canonical playhead: identical asset across playlist, piano roll, and previews.
    if let Some(tick) = active_head {
        let x = g.x_of(tick as f32);
        ui::kit::playhead::draw_line(
            ui.c,
            t,
            x,
            l.grid.y,
            l.grid.bottom(),
            true,
            ui::kit::playhead::phase(tick),
        );
        if !active.is_empty() {
            let hits: Vec<(f32, f32)> = active
                .iter()
                .filter_map(|&i| notes.get(i))
                .map(|n| {
                    let y = g.y_of(i32::from(n.key));
                    (y, y + g.row)
                })
                .collect();
            ui::kit::playhead::draw_line_hits(ui.c, t, x, l.grid.y, l.grid.bottom(), &hits);
        }
    } else if !f.playing {
        let x = g.x_of(ruler_tick as f32);
        ui::kit::playhead::draw_line(
            ui.c,
            t,
            x,
            l.grid.y,
            l.grid.bottom(),
            false,
            ui::kit::playhead::phase(ruler_tick),
        );
    }
    ui.c.pop_clip();

    // Vertical scroll bar: arrow buttons at its ends; small scroll bars have none and run along the grid.
    ui.c.fill_rect(
        Rect::new(
            l.vscroll.x,
            l.ruler.y,
            l.vscroll.w,
            l.grid.bottom() - l.ruler.y,
        ),
        t.scrollbar,
    );
    let track = if super::super::small_scrollbars() {
        Rect::new(l.vscroll.x + 1.0, l.grid.y, l.vscroll.w - 2.0, l.grid.h)
    } else {
        let up = Rect::new(l.vscroll.x, l.grid.y - 19.0, l.vscroll.w, 19.0);
        let down = Rect::new(l.vscroll.x, l.grid.bottom() - 19.0, l.vscroll.w, 19.0);
        arrow_button(ui, up, 2, Scroll::PianoY);
        arrow_button(ui, down, 3, Scroll::PianoY);
        Rect::new(
            l.vscroll.x + 1.0,
            up.bottom(),
            l.vscroll.w - 2.0,
            (down.y - up.bottom()).max(0.0),
        )
    };
    super::super::scrollbar(
        ui,
        track,
        true,
        s.piano.scroll_y,
        l.grid.h,
        (TOP_KEY + 1) as f32 * g.row,
        Scroll::PianoY,
    );

    velocity_panel(ui, s, &l, &g, notes, ch, &sel);
    if s.lane_menu {
        ui.scaled(super::super::popup_scale(ui.c.scale), |ui, k| {
            lane_menu(ui, s, &l, k)
        });
    }
    resize_zones(ui, s, Win::PianoRoll, outer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_only_sounding_notes_inside_their_span() {
        let n = Note {
            length: 24,
            ..Note::step(2, 48)
        };
        let sound = [(2, n.key)];
        assert!(!note_active_at(&n, 47.9, 24, &sound));
        assert!(note_active_at(&n, 48.0, 24, &sound));
        assert!(note_active_at(&n, 71.9, 24, &sound));
        assert!(!note_active_at(&n, 72.0, 24, &sound));
        assert!(!note_active_at(&n, 50.0, 24, &[(3, n.key)]));
        assert!(!note_active_at(
            &Note {
                group: Note::MUTED,
                ..n
            },
            50.0,
            24,
            &sound
        ));
    }
}
