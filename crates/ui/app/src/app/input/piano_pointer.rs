// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Repaint only the visible grid rows whose sounding state changed.
    pub(in crate::app) fn damage_piano_keys(&mut self, keys: impl IntoIterator<Item = i32>) {
        let Some(g) = self.piano_geom() else { return };
        let mut rows = [false; crate::piano::TOP_KEY as usize + 1];
        for key in keys {
            if (0..=crate::piano::TOP_KEY).contains(&key) {
                rows[key as usize] = true;
            }
        }
        let mut key = 0;
        while key < rows.len() {
            if !rows[key] {
                key += 1;
                continue;
            }
            let first = key;
            while key + 1 < rows.len() && rows[key + 1] {
                key += 1;
            }
            let top = g.y_of(key as i32);
            let bottom = g.y_of(first as i32) + g.row;
            self.damage_rect(Rect::new(g.grid.x, top, g.grid.w, bottom - top).intersect(&g.grid));
            key += 1;
        }
    }

    /// Velocity of a click on the piano roll's keyboard at `x`: soft at the keys' left end, loud at their tips (as FL).
    pub(in crate::app) fn key_click_velocity(&self, x: f32, key: i32) -> u8 {
        let Some(g) = self.piano_geom() else {
            return TYPING_VELOCITY;
        };
        g.keyboard_velocity(x, key)
    }

    pub(in crate::app) fn hold_key(&mut self, key: Option<i32>, play: bool) {
        if self.state.piano.held == key {
            return;
        }
        let old = std::mem::replace(&mut self.state.piano.held, key);
        if let Some((row, k, _)) = self.mouse_note.take() {
            self.preview_note_off(row, k);
        }
        let row = piano::channel(&self.state).and_then(|ch| {
            self.state
                .session
                .project
                .channels
                .iter()
                .position(|c| c.index == ch)
        });
        if let (Some(k), true, Some(row)) = (key, play, row) {
            let k = k.clamp(0, crate::piano::TOP_KEY) as u16;
            self.sync_live();
            let velocity = std::mem::replace(&mut self.key_velocity, TYPING_VELOCITY);
            self.preview_note_on(row, k, velocity);
            self.mouse_note = Some((row, k, velocity));
        }
        // The keyboard column.
        match self.piano_grid {
            Some(g) => self.damage_rect(Rect::new(g.x - 73.0, g.y, 73.0, g.h)),
            None => self.invalidate(),
        }
        self.damage_piano_keys(old.into_iter().chain(key));
    }

    /// Left click in the piano roll (spec: ui/piano-roll.md §8 Draw tool, §9 other tools).
    pub(in crate::app) fn piano_click(&mut self, a: &Action) {
        let (x, y) = self.mouse;
        let Some(g) = self.piano_geom() else { return };
        let Some(ch) = piano::channel(&self.state) else {
            self.state.message = Some("Piano roll: no channel selected".into());
            return;
        };
        let tool = self.state.piano.tool;
        // Ctrl in the Draw and Paint tools selects without switching tools (issue #315): a Ctrl+drag draws the Select
        // tool's marquee, and a Ctrl+click on a note selects that note only (spec: ui/piano-keys.md "Selecting").
        if self.ctrl
            && matches!(tool, Tool::Draw | Tool::Paint)
            && matches!(a, Action::PianoGrid | Action::PianoNote(_))
        {
            let s = &mut self.state;
            let original = s.piano.selection(s.pattern(), Some(ch));
            let mut base = if self.shift {
                original.clone()
            } else {
                Vec::new()
            };
            if let Action::PianoNote(i) = *a
                && !base.contains(&i)
            {
                base.push(i);
            }
            s.piano.select(s.pattern(), ch, base.clone());
            self.drag = Some(Drag::Marquee {
                anchor: g.selection_point(x, y),
                base,
                original,
            });
            self.damage_piano();
            return;
        }
        // A click on the grid clears the group highlight (spec: ui/piano-note-groups.md §3).
        if *a == Action::PianoGrid {
            self.state.piano.group_hl = None;
        }
        // A double-click on a note opens its Note properties (spec: ui/piano-note-properties.md §1).
        if let Action::PianoNote(i) = *a {
            let count = matches!(tool, Tool::Draw | Tool::Paint | Tool::Select)
                && !self.shift
                && !self.ctrl
                && !self.alt;
            if crate::note_props::double_click(&mut self.state, i, count) {
                self.open_note_props(i);
                return;
            }
        }
        if matches!(a, Action::PianoGrid | Action::PianoNote(_)) && tool != Tool::Draw {
            let s = &mut self.state;
            let note = if let Action::PianoNote(i) = *a {
                Some(i)
            } else {
                None
            };
            match tool {
                Tool::Delete => {
                    piano::snapshot_as(&mut s.session, "Piano roll delete note");
                    self.drag = Some(Drag::NoteErase);
                    self.erase_at(x, y);
                    return;
                }
                Tool::Mute => {
                    let Some(i) = note else { return };
                    piano::snapshot(&mut s.session);
                    let on = !piano::notes(&s.session)[i].muted();
                    self.drag = Some(Drag::NoteMute { on });
                    self.mute_at(x, y, on);
                    return;
                }
                Tool::Paint if note.is_none() => {
                    piano::snapshot_as(&mut s.session, "Piano roll add note");
                    s.piano.clear_selection();
                    let key = g.key_at(y).clamp(0, crate::piano::TOP_KEY);
                    let start = crate::piano_snap::place(s, &g, g.tick_at(x), self.alt);
                    let key = crate::scale_snap::drawn(s, start, key, g.key_frac(y));
                    let i = piano::add_note(s, ch, start, key);
                    let i = piano::paint_mono(s, i);
                    let n = piano::notes(&s.session)[i];
                    let len = n.length;
                    s.session.dirty = true;
                    self.drag = Some(Drag::NotePaint { key, start, len });
                    self.key_velocity = n.velocity;
                    let play = self.audition();
                    self.hold_key(Some(key), play);
                    self.damage_piano();
                    return;
                }
                Tool::Slice => {
                    let k = g.key_at(y).clamp(0, crate::piano::TOP_KEY);
                    let t = crate::piano_snap::place(&self.state, &g, g.tick_at(x), self.alt);
                    self.drag = Some(Drag::Slice { y0: y });
                    self.state.piano.overlay = Some(Overlay::Slice {
                        tick: t,
                        k0: k,
                        k1: k,
                    });
                    self.damage_piano();
                    return;
                }
                Tool::Zoom => {
                    self.drag = Some(Drag::ZoomBox { x0: x, y0: y });
                    return;
                }
                Tool::Playback => {
                    let t = g.tick_at(x).max(0.0);
                    self.drag = Some(Drag::Scrub { tick: t });
                    self.scrub(t, t);
                    self.state.piano.overlay = Some(Overlay::Scrub(t));
                    self.damage_piano();
                    return;
                }
                Tool::Select if note.is_none() => {
                    let original = s.piano.selection(s.pattern(), Some(ch));
                    let base = if self.ctrl {
                        s.piano.selection(s.pattern(), Some(ch))
                    } else {
                        Vec::new()
                    };
                    s.piano.select(s.pattern(), ch, base.clone());
                    self.drag = Some(Drag::Marquee {
                        anchor: g.selection_point(x, y),
                        base,
                        original,
                    });
                    self.damage_piano();
                    return;
                }
                Tool::Select => {
                    // Clicking an unselected note selects it (Ctrl adds), then drags as Draw does.
                    let i = note.unwrap_or(0);
                    let mut sel = s.piano.selection(s.pattern(), Some(ch));
                    if !sel.contains(&i) {
                        if !self.ctrl {
                            sel.clear();
                        }
                        // A grouped note's group is highlighted, not selected (spec: ui/piano-note-groups.md §3).
                        sel.push(i);
                        s.piano.select(s.pattern(), ch, sel);
                    }
                }
                // Paint on a note: drags that one note like Draw (no group move).
                _ => s.piano.clear_selection(),
            }
        }
        let s = &mut self.state;
        match *a {
            Action::PianoGrid => {
                if let Some(st) = s.piano.stamp.filter(|st| st.on()) {
                    // A Stamp draws its chord or scale as a selected group (spec: ui/piano-chord-stamp.md §3); a drag
                    // moves it.
                    piano::snapshot_as(&mut s.session, crate::chord_stamp::STEP);
                    s.piano.clear_selection();
                    let start = crate::piano_snap::place(s, &g, g.tick_at(x), self.alt);
                    let idx = crate::chord_stamp::stamp(s, ch, start, g.key_at(y), st);
                    if st.only_one {
                        s.piano.stamp = Some(crate::chord_stamp::Stamp {
                            pick: crate::chord_stamp::Pick::None,
                            ..st
                        });
                    }
                    s.piano.select(s.pattern(), ch, idx.clone());
                    let notes = piano::notes(&s.session);
                    let orig: Vec<(usize, Note)> = idx
                        .iter()
                        .filter_map(|&i| notes.get(i).map(|&n| (i, n)))
                        .collect();
                    s.session.dirty = true;
                    if let Some(&(_, n)) = orig.first() {
                        s.piano.last_len = n.length;
                        self.key_velocity = n.velocity;
                        let play = self.audition();
                        self.hold_key(Some(i32::from(n.key)), play);
                    }
                    self.drag = Some(Drag::NoteMove { x0: x, y0: y, orig });
                    return;
                }
                piano::snapshot_as(&mut s.session, "Piano roll add note");
                s.piano.clear_selection();
                let start = crate::piano_snap::place(s, &g, g.tick_at(x), self.alt);
                let i = piano::add_note(
                    s,
                    ch,
                    start,
                    crate::scale_snap::drawn(s, start, g.key_at(y), g.key_frac(y)),
                );
                let i = piano::paint_mono(s, i);
                let n = piano::notes(&s.session)[i];
                s.piano.last_len = n.length;
                self.drag = Some(Drag::NoteMove {
                    x0: x,
                    y0: y,
                    orig: vec![(i, n)],
                });
                self.key_velocity = n.velocity;
                let play = self.audition();
                self.hold_key(Some(i32::from(n.key)), play);
                // Held without a move, the new note's type cycles (Click-and-hold & special gesture functions).
                self.hold_start(crate::hold::Kind::NewNote);
            }
            Action::PianoNote(i) => {
                let Some(&n) = piano::notes(&s.session).get(i) else {
                    return;
                };
                piano::snapshot(&mut s.session);
                let sel = s.piano.selection(s.pattern(), Some(ch));
                let idx = if sel.contains(&i) && tool.moves_groups() {
                    crate::note_groups::with_groups(piano::notes(&s.session), sel)
                } else {
                    s.piano.clear_selection();
                    // A grouped note brings its group along with Draw and Select, not with Paint (spec:
                    // ui/piano-note-groups.md §3).
                    if tool.moves_groups() {
                        crate::note_groups::with_groups(piano::notes(&s.session), vec![i])
                    } else {
                        vec![i]
                    }
                };
                // Its group is highlighted, not selected: FL sets no selection bit (§3).
                if tool.moves_groups() {
                    crate::note_groups::press(s, i);
                } else {
                    s.piano.group_hl = None;
                }
                let notes = piano::notes(&s.session);
                // The clicked note first: it is the one auditioned while dragging.
                let orig: Vec<(usize, Note)> = std::iter::once(i)
                    .chain(idx.into_iter().filter(|&j| j != i))
                    .filter_map(|j| notes.get(j).map(|&m| (j, m)))
                    .collect();
                s.piano.last_len = n.length.max(g.step);
                s.piano.last_controls = Some(n);
                let nr = g.note_rect(&n).unwrap_or_default();
                self.drag = Some(if let Some(edge) = note_resize_edge(&self.state, nr, x) {
                    self.resize_cursor = true;
                    Drag::NoteResize {
                        x0: x,
                        left: edge == piano::NoteEdge::Left,
                        orig,
                    }
                } else {
                    self.key_velocity = n.velocity;
                    let play = self.audition();
                    self.hold_key(Some(i32::from(n.key)), play);
                    Drag::NoteMove { x0: x, y0: y, orig }
                });
                // Shift+drag drags copies of the notes (§8); held without a move, the notes are cloned (Click-and-hold &
                // special gesture functions).
                self.shift_clone = self.shift && matches!(self.drag, Some(Drag::NoteMove { .. }));
                if matches!(self.drag, Some(Drag::NoteMove { .. })) && !self.shift_clone {
                    self.hold_start(crate::hold::Kind::Notes);
                }
            }
            Action::PianoVelocity => {
                piano::snapshot(&mut s.session);
                self.drag = Some(Drag::Velocity {
                    last_x: x,
                    last_y: y,
                });
                self.paint_velocity(x, y, x, y);
            }
            Action::PianoKeys => {
                let k = g.keyboard_key_at(x, y);
                if self.ctrl {
                    let mut sel = if self.shift {
                        s.piano.selection(s.pattern(), Some(ch))
                    } else {
                        Vec::new()
                    };
                    for (i, n) in piano::notes(&s.session).iter().enumerate() {
                        if n.channel == ch && i32::from(n.key) == k && !sel.contains(&i) {
                            sel.push(i);
                        }
                    }
                    s.piano.select(s.pattern(), ch, sel);
                    self.damage_piano();
                    return;
                }
                self.drag = Some(Drag::PianoKeys { key: k });
                self.key_velocity = self.key_click_velocity(x, k);
                self.hold_key(Some(k), true);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{App, Shown, Win};

    #[test]
    fn sounding_changes_damage_only_the_affected_grid_rows() {
        let mut app = App::new(None);
        app.state.z = vec![Win::PianoRoll];
        app.state.selected_channel = 0;
        let ch = crate::piano::channel(&app.state).unwrap();
        let mut canvas = ui::Canvas::new(1920, 1080, 1.0).expect("canvas");
        app.paint(&mut canvas, None);
        let g = app.piano_geom().expect("piano grid");
        app.show_playback(Shown {
            playing: true,
            ..Shown::default()
        });
        let _ = app.take_damage();
        app.show_playback(Shown {
            playing: true,
            sounding: vec![(ch, 60), (ch, 61)],
            ..Shown::default()
        });
        let Some(Some(rects)) = app.take_damage() else {
            panic!("expected partial damage")
        };
        let row = ui::Rect::new(g.grid.x, g.y_of(61), g.grid.w, g.row * 2.0);
        assert!(
            rects
                .iter()
                .any(|r| r.intersect(&row).w == row.w && r.intersect(&row).h == row.h)
        );
        assert!(!rects.iter().any(|r| r.intersect(&g.grid) == g.grid));
    }
}
