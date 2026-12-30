// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Paint tool: fill `key`'s row with notes `len` apart from `start` up to the mouse (either
    /// direction), skipping slots that already hold a note of this channel on that key. Each note laid deletes the
    /// other keys' notes under it with "Monophonic painting in piano roll" on (`piano::paint_mono`).
    pub(in crate::app) fn paint_notes(&mut self, key: i32, start: u32, len: u32) {
        let (Some(g), Some(ch)) = (self.piano_geom(), piano::channel(&self.state)) else {
            return;
        };
        let len = len.max(1);
        let t = g.tick_at(self.mouse.0).max(0.0) as i64;
        let k = (t - i64::from(start)).div_euclid(i64::from(len));
        let (a, b) = (k.min(0), k.max(0));
        let (mut added, mut deleted) = (Vec::new(), false);
        for j in a..=b {
            let pos = i64::from(start) + j * i64::from(len);
            if pos < 0 {
                continue;
            }
            let pos = pos as u32;
            let taken = piano::notes(&self.state.session)
                .iter()
                .any(|n| n.channel == ch && i32::from(n.key) == key && n.position == pos);
            if !taken {
                let i = piano::add_note(&mut self.state, ch, pos, key);
                piano::pattern_mut(&mut self.state.session).notes[i].length = len;
                let before = piano::notes(&self.state.session).len();
                let i = piano::paint_mono(&mut self.state, i);
                deleted |= piano::notes(&self.state.session).len() < before;
                added.push(piano::notes(&self.state.session)[i]);
            }
        }
        if deleted {
            self.damage_piano();
        } else if !added.is_empty() {
            self.state.session.dirty = true;
            let rects: Vec<Rect> = added.iter().filter_map(|n| g.note_rect(n)).collect();
            self.damage_notes(&rects);
        }
    }

    /// Set the event panel's property of this channel's notes whose start lies between the last and
    /// current x; in a channel lane, set a control point at every snap step the cursor path crosses.
    pub(in crate::app) fn paint_velocity(&mut self, last_x: f32, last_y: f32, x: f32, y: f32) {
        let (Some(g), Some(panel)) = (self.piano_geom(), self.piano_panel) else {
            return;
        };
        let lane = self.state.piano.lane;
        if lane.is_channel() {
            let (Some(ch), Some(param)) = (piano::channel(&self.state), lane.param()) else {
                return;
            };
            let center = self.state.piano.pitch_center;
            let t0 = crate::piano_snap::cell(&self.state, g.tick_at(last_x));
            let t1 = crate::piano_snap::cell(&self.state, g.tick_at(x));
            // A point is set when the cursor enters a snap unit (its value is the path height at the
            // unit's start, as in FL's captured ramps) and on the press; staying inside a unit keeps it.
            // Without a unit, one point at the pointer (spec: ui/piano-snap.md Â§8).
            let (lo, hi, step) = match crate::piano_snap::unit(&self.state) {
                Some(u) => (t0.min(t1), t0.max(t1), u),
                None => (t1, t1, 1),
            };
            let press = last_x == x && last_y == y;
            let mut t = lo;
            loop {
                if t != t0 || (t0 == t1 && press) {
                    let px = g.x_of(t as f32);
                    let at = if (x - last_x).abs() < 0.5 {
                        1.0
                    } else {
                        ((px - last_x) / (x - last_x)).clamp(0.0, 1.0)
                    };
                    let y_at = last_y + (y - last_y) * at;
                    piano::set_control(
                        &mut self.state.session,
                        ch,
                        param,
                        t,
                        lane.control_at(panel, y_at, center),
                    );
                }
                if t >= hi {
                    break;
                }
                t += step;
            }
            self.damage_rect(panel);
            return;
        }
        let v = lane.value_at(panel, y);
        let (ta, tb) = (g.tick_at(last_x.min(x)), g.tick_at(last_x.max(x)));
        // The notes the cursor's path covers: those starting inside it, and the note already playing where the path
        // begins (the latest start at or before it; before the first note, the first one), so a click anywhere above
        // or below a note's line sets it. A selection limits this to the selected notes (FL's manual: select first to
        // reach one of several notes that start together).
        let cand = piano::targets(&self.state);
        let starts = || {
            cand.iter()
                .filter_map(|&i| piano::notes(&self.state.session).get(i))
                .map(|n| n.position)
        };
        let anchor = starts()
            .filter(|&p| p as f32 <= ta)
            .max()
            .or_else(|| starts().min());
        let hit: Vec<usize> = cand
            .iter()
            .copied()
            .filter(|&i| {
                piano::notes(&self.state.session).get(i).is_some_and(|n| {
                    Some(n.position) == anchor
                        || (n.position as f32 >= ta && n.position as f32 <= tb)
                })
            })
            .collect();
        let p = piano::pattern_mut(&mut self.state.session);
        let mut span: Option<(f32, f32)> = None;
        let mut edited = None;
        for (i, n) in p.notes.iter_mut().enumerate() {
            let nx = g.x_of(n.position as f32);
            if hit.contains(&i) {
                lane.set(n, v);
                edited = Some(*n);
                let end = g.x_of((n.position + n.length.max(g.step)) as f32);
                span = Some(span.map_or((nx, end), |(l, r)| (l.min(nx), r.max(end))));
            }
        }
        // The next notes placed take the edited note's controls.
        if edited.is_some() {
            self.state.piano.last_controls = edited;
        }
        // Only the panel columns of the changed lollipops (the hint is left alone: a damage
        // union with the hint panel would cover most of the window).
        if let Some((l, r)) = span {
            self.damage_rect(
                Rect::new(l - 6.0, panel.y, r - l + 12.0, panel.h).intersect(&panel.outset(1.0)),
            );
        }
    }
}
