// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Mouse moved during a playlist drag.
pub fn drag_move(app: &mut App, d: PlDrag, grid: Rect) {
    // Drags that only move, resize or select things inside the playlist repaint just the playlist.
    let inside = matches!(
        d,
        PlDrag::Move { .. }
            | PlDrag::ResizeL { .. }
            | PlDrag::ResizeR { .. }
            | PlDrag::Slip { .. }
            | PlDrag::Marquee { .. }
            | PlDrag::ZoomBox { .. }
            | PlDrag::TimeSel { .. }
            | PlDrag::Marker { .. }
            | PlDrag::Point { .. }
            | PlDrag::Tension { .. }
    );
    // Moving, resizing or slipping clips changes only those clips and the overview's miniature; an audio clip's fade,
    // tension or gain handle only that clip (and the hint bar). A stretch-mode resize changes every clip of the
    // stretched channels: the whole window.
    let stretching = !app.state.playlist.stretch_base.is_empty()
        && matches!(d, PlDrag::ResizeL { .. } | PlDrag::ResizeR { .. });
    let handle = matches!(
        d,
        PlDrag::Fade { .. }
            | PlDrag::FadeTension { .. }
            | PlDrag::Gain { .. }
            | PlDrag::Crossfade { .. }
    );
    let moved: Option<Vec<usize>> = match &d {
        _ if stretching => None,
        PlDrag::Move { orig, .. } | PlDrag::ResizeL { orig, .. } | PlDrag::ResizeR { orig, .. } => {
            Some(orig.iter().map(|&(i, _)| i).collect())
        }
        PlDrag::Slip { i, .. } => Some(vec![*i]),
        PlDrag::Fade { clip, .. }
        | PlDrag::FadeTension { clip, .. }
        | PlDrag::Gain { clip, .. } => Some(vec![*clip]),
        PlDrag::Crossfade { a, b, .. } => Some(vec![*a, *b]),
        _ => None,
    };
    let rects = |s: &State, idx: &[usize]| -> Vec<Rect> {
        let g = PGeom::new(s, grid);
        idx.iter()
            .filter_map(|&i| clips(&s.session).get(i).map(|c| display_clip(s, i, c)))
            .map(|c| g.clip_rect(c).outset(6.0).intersect(&grid))
            .collect()
    };
    let before = moved.as_deref().map(|idx| rects(&app.state, idx));
    let (x, y) = app.mouse;
    let alt = app.alt;
    let moving = matches!(&d, PlDrag::Move { .. });
    let over_grid = grid.contains(x, y)
        && app
            .top_hit(x, y)
            .is_none_or(|hit| hit.win == Some(crate::app::Win::Playlist));
    let free_move = alt || !over_grid;
    let shift = app.shift;
    let s = &mut app.state;
    let g = PGeom::new(s, grid);
    // Where what the magnet may move was: it is drawn on its way from there (spec: ui/animations.md §4.10).
    let glide_from: Vec<(usize, Rect)> = match &d {
        PlDrag::Move { .. } | PlDrag::ResizeL { .. } | PlDrag::ResizeR { .. } => moved
            .iter()
            .flatten()
            .filter_map(|&i| {
                clips(&s.session)
                    .get(i)
                    .map(|c| (i, g.clip_rect(display_clip(s, i, c))))
            })
            .collect(),
        _ => Vec::new(),
    };
    match d {
        PlDrag::Move { x0, y0, orig, .. } => {
            let skip: Vec<usize> = orig.iter().map(|&(i, _)| i).collect();
            let delta = f64::from(x - x0) / f64::from(g.ppt);
            let mut dt = orig.first().map_or(0.0, |(_, c)| {
                if source_kind(&s.session, c.source) == PickKind::Audio {
                    snap_edge_precise(s, &g, c.precise_range().0, delta, free_move, &skip)
                } else {
                    snap_edge(s, &g, c.position, delta as f32, free_move, &skip) as f64
                }
            });
            let min_pos = orig
                .iter()
                .map(|(_, c)| c.precise_range().0)
                .reduce(f64::min)
                .unwrap_or(0.0);
            dt = dt.max(-min_pos);
            let dk = i32::from(g.track_at(y)) - i32::from(g.track_at(y0));
            let lo = orig
                .iter()
                .map(|(_, c)| i32::from(c.track))
                .min()
                .unwrap_or(0);
            let hi = orig
                .iter()
                .map(|(_, c)| i32::from(c.track))
                .max()
                .unwrap_or(0);
            let dk = dk.clamp(-lo, i32::from(TRACKS) - 1 - hi);
            if !free_move
                && (delta.abs() * f64::from(g.ppt) >= 0.5 || dk != 0)
                && let Some(mag_dt) = magnet_move_delta(s, &g, &orig, dk, delta, &skip)
            {
                dt = mag_dt.max(-min_pos);
            }
            // A clip an instrument track can't take (an audio clip) stays on its own track (§6c).
            for (i, mut c) in orig {
                let t = (i32::from(c.track) + dk) as u16;
                if crate::track_links::fits(&s.session, c.source, t) {
                    c.track = t;
                }
                let (a, b) = c.precise_range();
                if source_kind(&s.session, c.source) == PickKind::Audio {
                    c.set_precise_range(a + dt, b + dt);
                } else {
                    c.position = (a + dt).round().max(0.0) as u32;
                }
                s.playlist.move_preview.insert(i, c);
            }
        }
        PlDrag::ResizeR { x0, orig } => {
            let skip: Vec<usize> = orig.iter().map(|&(i, _)| i).collect();
            let dt = orig.first().map_or(0, |(_, c)| {
                snap_edge(s, &g, c.end(), (x - x0) / g.ppt, alt, &skip)
            });
            let precise = orig.first().map_or(0.0, |(_, c)| {
                snap_edge_precise(
                    s,
                    &g,
                    c.precise_range().1,
                    f64::from(x - x0) / f64::from(g.ppt),
                    alt,
                    &skip,
                )
            });
            let min = if alt { 1 } else { snap_unit(s, g.bar_w) } as i64;
            if dt != 0 && !s.playlist.stretch_base.is_empty() && !prepare_stretch_variants(s, &orig)
            {
                return;
            }
            for &(i, o) in &orig {
                if source_kind(&s.session, o.source) == PickKind::Audio
                    && s.playlist.stretch_base.is_empty()
                {
                    resize_right_precise(&mut s.session, i, &o, o.precise_range().1 + precise);
                    continue;
                }
                let len = (i64::from(o.length) + dt).max(min) as u32;
                if !stretch_clip(s, i, &o, o.position, len) {
                    resize_right(&mut s.session, i, &o, len);
                }
            }
        }
        PlDrag::ResizeL { x0, orig } => {
            let skip: Vec<usize> = orig.iter().map(|&(i, _)| i).collect();
            let dt = orig.first().map_or(0, |(_, c)| {
                snap_edge(s, &g, c.position, (x - x0) / g.ppt, alt, &skip)
            });
            let precise = orig.first().map_or(0.0, |(_, c)| {
                snap_edge_precise(
                    s,
                    &g,
                    c.precise_range().0,
                    f64::from(x - x0) / f64::from(g.ppt),
                    alt,
                    &skip,
                )
            });
            if dt != 0 && !s.playlist.stretch_base.is_empty() && !prepare_stretch_variants(s, &orig)
            {
                return;
            }
            for &(i, o) in &orig {
                if source_kind(&s.session, o.source) == PickKind::Audio
                    && s.playlist.stretch_base.is_empty()
                {
                    resize_left_precise(&mut s.session, i, &o, o.precise_range().0 + precise);
                    continue;
                }
                let dt = dt.clamp(-i64::from(o.position), i64::from(o.length) - 1);
                let (pos, len) = (
                    (i64::from(o.position) + dt) as u32,
                    (i64::from(o.length) - dt) as u32,
                );
                if !stretch_clip(s, i, &o, pos, len) {
                    resize_left(&mut s.session, i, &o, dt);
                }
            }
        }
        PlDrag::Slip { x0, i, orig } => {
            let dt = snap_delta(s, &g, (x - x0) / g.ppt, alt);
            slip(&mut s.session, i, &orig, dt);
        }
        PlDrag::Erase { last } => {
            app.drag = Some(Drag::Pl(PlDrag::Erase { last: (x, y) }));
            return erase_to(app, grid, last);
        }
        PlDrag::Mute { on } => return mute_at(app, grid, on),
        PlDrag::Paint { last } => {
            let dx = x - last.0;
            let dy = y - last.1;
            let min_step_px = (f64::from(snap_unit(s, g.bar_w).max(1)) * f64::from(g.ppt))
                .clamp(4.0, 16.0) as f32;
            let row_step_px = (s.playlist.row_h * 0.5).clamp(4.0, 16.0);
            let steps = ((dx.abs() / min_step_px).ceil() as usize)
                .max((dy.abs() / row_step_px).ceil() as usize)
                .max(1);
            for step in 1..=steps {
                let frac = step as f32 / steps as f32;
                paint_at(s, &g, last.0 + dx * frac, last.1 + dy * frac, alt);
            }
            app.drag = Some(Drag::Pl(PlDrag::Paint { last: (x, y) }));
        }
        PlDrag::Marquee {
            anchor,
            base,
            toggle,
            ..
        } => {
            let selection =
                crate::timeline_selection::TimelineSelection::new(anchor, g.selection_point(x, y));
            s.playlist.overlay = Some(Overlay::Marquee(selection));
            let mut sel = base.clone();
            for i in clips_in_selection(s, selection) {
                match sel.iter().position(|&j| j == i) {
                    Some(k) if toggle && base.contains(&i) => {
                        sel.remove(k);
                    }
                    Some(_) => {}
                    None => sel.push(i),
                }
            }
            s.playlist.sel = sel;
        }
        PlDrag::Slice { y0 } => {
            let t = snap_round(s, &g, g.tick_at(x), alt);
            let (a, b) = (g.track_at(y0.min(y)), g.track_at(y0.max(y)));
            s.playlist.overlay = Some(Overlay::Slice {
                tick: t,
                t0: a,
                t1: b,
            });
        }
        PlDrag::RightPending { x0, y0 } => {
            if (x - x0).abs() > 4.0 || (y - y0).abs() > 4.0 {
                // From now on it is a slice line that follows the mouse.
                let t = snap_round(s, &g, g.tick_at(x), alt);
                let (a, b) = (g.track_at(y0.min(y)), g.track_at(y0.max(y)));
                s.playlist.overlay = Some(Overlay::Slice {
                    tick: t,
                    t0: a,
                    t1: b,
                });
                app.drag = Some(Drag::Pl(PlDrag::Slice { y0 }));
            }
        }
        PlDrag::ZoomBox { x0, y0 } => {
            s.playlist.overlay = Some(Overlay::ZoomBox(Rect::span(
                x0.min(x),
                x0.max(x),
                y0.min(y),
                y0.max(y),
            )));
        }
        PlDrag::Playback | PlDrag::Perform => {}
        PlDrag::SongPos => {
            s.session.song_pos = song_position_at(s, &g, x, alt);
            crate::init::apply(&mut s.session);
        }
        PlDrag::TimeSel { t0 } => {
            let t = snap_round(s, &g, g.tick_at(x), alt);
            s.playlist.range = (t != t0).then(|| (t0.min(t), t0.max(t)));
        }
        PlDrag::Marker { i, t0, .. } => {
            let t = snap_round(s, &g, g.tick_at(x), alt);
            let _ = t0;
            if let Some(m) = arr_mut(&mut s.session).markers.get_mut(i) {
                m.position = t;
            }
        }
        PlDrag::Point {
            ch,
            clip,
            i,
            x0,
            y0,
            beat0,
            v0,
            lock,
        } => {
            let Some(c) = clips(&s.session).get(clip).copied() else {
                return;
            };
            let body = g.body(&c);
            // Shift locks the axis that moved most first (owner, §8).
            let lock = if shift {
                lock.or_else(|| {
                    ((x - x0).abs() > 3.0 || (y - y0).abs() > 3.0)
                        .then(|| (x - x0).abs() >= (y - y0).abs())
                })
            } else {
                None
            };
            app.drag = Some(Drag::Pl(PlDrag::Point {
                ch,
                clip,
                i,
                x0,
                y0,
                beat0,
                v0,
                lock,
            }));
            let s = &mut app.state;
            let mut beat = beat0 + f64::from((x - x0) / g.ppt) / f64::from(g.ppq);
            if !alt {
                let u = f64::from(snap_unit(s, g.bar_w)) / f64::from(g.ppq);
                let (w0, _) = window(&s.session, &c);
                beat = w0 + ((beat - w0) / u).round() * u;
            }
            let mut v = v0 + f64::from((y0 - y) / (body.h - 4.0).max(1.0));
            match lock {
                Some(true) => v = v0,
                Some(false) => beat = beat0,
                None => {}
            }
            move_point(&mut s.session, ch, i, beat, v);
            let v = s
                .session
                .project
                .automation(ch)
                .and_then(|a| a.points.get(i))
                .map_or(v, |p| p.value);
            app.hint = Cow::Owned(value_text(&app.state, ch, v));
        }
        PlDrag::Tension { ch, i, y0, t0 } => {
            crate::edit::playlist::set_point_tension(&mut s.session, ch, i, t0 + (y0 - y) / 80.0);
        }
        PlDrag::Fade { clip, out } => {
            let Some(c) = clips(&s.session).get(clip).copied() else {
                return;
            };
            let body = g.body(&c);
            let (fx_in, fx_out) = fade_xs(&s.session, &g, &c);
            // A fade reaches at most to where the other one starts.
            let px = if out {
                (body.right() - x).clamp(0.0, body.right() - fx_in)
            } else {
                (x - body.x).clamp(0.0, fx_out - body.x)
            };
            let ms = (f64::from(px / g.ppt) * fade_ms_per_tick(&s.session)) as f32;
            let c = &mut arr_mut(&mut s.session).clips[clip];
            let on = (px >= 2.0).then_some(ms);
            // A fade set with its handle gets its bit (and leaves the automatic crossfades); dragged to nothing, the
            // edge is theirs again (spec: audio/audio-clips.md "Automatic crossfades").
            if out {
                let t = c.fade_out_tension();
                c.set_fade_out(on.map(|ms| (ms, t)));
            } else {
                let t = c.fade_in_tension();
                c.set_fade_in(on.map(|ms| (ms, t)));
            }
            let c = *c;
            app.hint = Cow::Owned(handle_hint(
                &c,
                if out { Handle::FadeOut } else { Handle::FadeIn },
            ));
            app.state.session.dirty = true;
        }
        PlDrag::FadeTension { clip, out, y0, t0 } => {
            let t = (t0 + (y0 - y) * TENSION_PER_PX).clamp(-40.0, 40.0);
            let c = &mut arr_mut(&mut s.session).clips[clip];
            // The tension alone: the length and the bit stay (a stored fade without its bit plays with the switch off).
            if out {
                if c.stored_fade_out().is_some() {
                    c.set_fade_out_tension(t);
                }
            } else if c.stored_fade_in().is_some() {
                c.set_fade_in_tension(t);
            }
            let c = *c;
            app.hint = Cow::Owned(handle_hint(
                &c,
                if out {
                    Handle::TensionOut
                } else {
                    Handle::TensionIn
                },
            ));
            app.state.session.dirty = true;
        }
        PlDrag::Gain { clip, y0, db0 } => {
            let db = (db0 + (y0 - y) * DB_PER_PX).clamp(-60.0, 36.0);
            let c = &mut arr_mut(&mut s.session).clips[clip];
            c.set_gain(10f32.powf(db / 20.0));
            let c = *c;
            app.hint = Cow::Owned(handle_hint(&c, Handle::Gain));
            app.state.session.dirty = true;
        }
        PlDrag::Crossfade { a, b, y0, m0 } => {
            // The later clip's gain at the middle moves 1/120 per logical pixel; its fade-in takes the tension that
            // gives it, the earlier clip's fade-out the negative (§9a).
            let t = model::crossfade::tension_for_mid(m0 + f64::from(y0 - y) / XFADE_PX) as f32;
            let arr = arr_mut(&mut s.session);
            if a < arr.clips.len() && b < arr.clips.len() {
                arr.clips[b].set_fade_in_tension(t);
                arr.clips[a].set_fade_out_tension(model::crossfade::opposite(t));
                let c = arr.clips[b];
                app.hint = Cow::Owned(handle_hint(&c, Handle::Crossfade));
                app.state.session.dirty = true;
            }
        }
    }
    let glide_free = if moving { free_move } else { alt };
    let glided = clips_jumped(&app.state, &g, grid, glide_free, glide_from);
    match (moved, before) {
        (Some(idx), Some(mut dirty)) => {
            dirty.extend(rects(&app.state, &idx));
            dirty.extend(glided);
            // The overview draws the live clip preview, so it must be repainted while dragging too.
            if !handle {
                dirty.push(crate::views::playlist::overview_rect(&app.state, grid).outset(1.0));
            }
            for r in dirty {
                app.damage_rect(r);
            }
            if handle {
                app.damage_band(crate::app::HINT_RECT);
            }
        }
        _ if inside || stretching => app.damage_win(crate::app::Win::Playlist),
        _ => app.invalidate(),
    }
}

/// A drag moved the clips of `from` (each with where it was): those the magnet moved are drawn on their way. With no
/// magnet (Alt, or a step too small to see) a clip stays with the mouse sideways; a track is always a step. Returns
/// what to paint for their drawings.
pub(super) fn clips_jumped(
    s: &State,
    g: &PGeom,
    grid: Rect,
    alt: bool,
    from: Vec<(usize, Rect)>,
) -> Vec<Rect> {
    /// A magnet's step this small (px) is no step.
    const NO_STEP: f32 = 3.0;
    let unit = grid_interval(
        grid_snap(s),
        s.session.project.beat_ticks(),
        s.session.project.bar_ticks(),
        f64::from(g.ppt),
    );
    let stepped = !alt && unit * f64::from(g.ppt) >= f64::from(NO_STEP);
    let count = clips(&s.session).len();
    let mut dirty = Vec::new();
    for (i, r0) in from {
        let Some(c) = clips(&s.session).get(i).map(|c| display_clip(s, i, c)) else {
            continue;
        };
        let r1 = g.clip_rect(c);
        let (left, right, down) = (r0.x - r1.x, r0.right() - r1.right(), r0.y - r1.y);
        let (left, right) = if stepped { (left, right) } else { (0.0, 0.0) };
        if left == 0.0 && right == 0.0 && down == 0.0 {
            continue;
        }
        let far = s
            .motion
            .borrow_mut()
            .clip_jumped(glide_key(i, count), left, right, down);
        if let Some((l, r, d)) = far {
            let drawn = Rect::span(r1.x + l, r1.right() + r, r1.y + d, r1.bottom() + d);
            dirty.push(drawn.union(&r1).outset(6.0).intersect(&grid));
        }
    }
    dirty
}

/// Button released.
pub fn drag_end(app: &mut App, d: PlDrag, grid: Rect) {
    let s = &mut app.state;
    if matches!(d, PlDrag::Move { .. }) {
        let preview = std::mem::take(&mut s.playlist.move_preview);
        if !preview.is_empty() {
            let a = arr_mut(&mut s.session);
            for (i, c) in preview {
                if let Some(dst) = a.clips.get_mut(i) {
                    *dst = c;
                }
            }
        }
    }
    let g = PGeom::new(s, grid);
    let overlay = s.playlist.overlay.take();
    // A resized, slipped, or handle-edited clip, as it is now, is the brush the next clips of its source copy.
    let edited_clip = match &d {
        PlDrag::ResizeL { orig, .. } | PlDrag::ResizeR { orig, .. } => {
            orig.first().map(|&(i, _)| i)
        }
        PlDrag::Slip { i, .. }
        | PlDrag::Fade { clip: i, .. }
        | PlDrag::FadeTension { clip: i, .. }
        | PlDrag::Gain { clip: i, .. } => Some(*i),
        _ => None,
    };
    if let Some(&c) = edited_clip.and_then(|i| clips(&s.session).get(i)) {
        s.playlist.source = Some(c.source);
        s.playlist.picker = source_kind(&s.session, c.source);
        set_brush(s, c);
    }
    // Audio clips that land on an audio track play through its mixer track (§6c), in the drag's step.
    let mut extra = Vec::new();
    if let PlDrag::Move { orig, .. } = &d {
        let idx: Vec<usize> = orig.iter().map(|&(i, _)| i).collect();
        crate::mixer::track_ids(s);
        for (ch, m) in crate::track_links::route_moves(&s.session, &idx) {
            let id = s
                .session
                .project
                .channels
                .iter()
                .find(|c| c.index == ch)
                .map(|c| c.id.0);
            let track = s
                .session
                .project
                .mixer
                .iter()
                .find(|x| x.index == m)
                .map(|x| x.id.0);
            if let (Some(id), Some(track)) = (id, track) {
                let mut c = Command::set_channel(id);
                if let Command::SetChannel { track: t, .. } = &mut c {
                    *t = Some(track);
                }
                extra.push(c);
            }
        }
    }
    // A drag of automation points (`auto_begin` at the press) as one step.
    auto_commit(s);
    // The drag's edit of the clips (`arr_begin` at the press) as one step; a click that changed nothing makes none.
    let begun = s.playlist.arr_before.is_some();
    if !begun && let PlDrag::Move { orig, .. } = &d {
        let idx: Vec<usize> = orig.iter().map(|&(i, _)| i).collect();
        crate::track_links::route_clips(&mut s.session, &idx);
    }
    arr_commit(s, extra);
    match d {
        PlDrag::Paint { .. } => {
            s.playlist.paint_placed.clear();
        }
        PlDrag::Perform => {
            let now = app
                .state
                .session
                .transport
                .playing()
                .then(|| app.state.session.transport.tick().max(0.0) as u32);
            crate::perform_ui::release(&mut app.state, now);
        }
        PlDrag::Slice { .. } => {
            // Nothing sliced: no step.
            if let Some(Overlay::Slice { tick, t0, t1 }) = overlay {
                let before_len = clips(&s.session).len();
                if arr_edit(s, ARRANGER_EDIT, |s| slice(&mut s.session, tick, t0, t1)) == 0 {
                    crate::history::unrecord(&mut s.session);
                } else {
                    let all = clips(&s.session);
                    if let Some(&right) = all.get(before_len) {
                        let preferred = all[before_len..]
                            .iter()
                            .copied()
                            .find(|c| s.playlist.source == Some(c.source))
                            .unwrap_or(right);
                        let chosen = all[..before_len]
                            .iter()
                            .copied()
                            .find(|c| {
                                c.track == preferred.track
                                    && c.source == preferred.source
                                    && c.end() == tick
                            })
                            .unwrap_or(preferred);
                        s.playlist.source = Some(chosen.source);
                        s.playlist.picker = source_kind(&s.session, chosen.source);
                        set_brush(s, chosen);
                    }
                }
            }
        }
        PlDrag::ZoomBox { x0, y0 } => zoom_to(app, grid, x0, y0),
        PlDrag::Playback => app.state.session.transport.stop(),
        PlDrag::SongPos => {
            // The song jumps to the new position; a running pattern goes on as the song from there, a paused one
            // stops, as with the PAT / SONG switch (§7, audio/transport.md).
            if app.state.session.transport.playing() {
                if app.state.session.transport.song() || !app.state.session.transport.paused() {
                    let p = app.state.session.song_pos;
                    app.play_song_from(p);
                } else {
                    app.state.session.transport.stop();
                }
            }
        }
        PlDrag::ResizeL { orig, .. } | PlDrag::ResizeR { orig, .. }
            if !s.playlist.stretch_base.is_empty() =>
        {
            // Stretched channels: their Lemon Sampler takes the new stretch settings (§9b).
            let mut channels: Vec<_> = orig
                .iter()
                .filter_map(|(index, _)| match clips(&s.session).get(*index)?.source {
                    ClipSource::Channel(channel) => Some(channel),
                    _ => None,
                })
                .collect();
            channels.sort_unstable();
            channels.dedup();
            s.playlist.stretch_base.clear();
            s.playlist.stretch_prepared = false;
            for ch in channels {
                let Some(row) = s
                    .session
                    .project
                    .channels
                    .iter()
                    .position(|c| c.index == ch)
                else {
                    continue;
                };
                s.session
                    .plugins
                    .set_sampler_stretch(row, &s.session.project.channels[row].sound);
            }
        }
        // A drag on the snapshot (stretch mode): a click that changed nothing leaves no undo step.
        PlDrag::Move {
            orig, fresh: false, ..
        }
        | PlDrag::ResizeL { orig, .. }
        | PlDrag::ResizeR { orig, .. }
            if !begun =>
        {
            let same = orig
                .iter()
                .all(|(i, o)| clips(&s.session).get(*i) == Some(o));
            if same && !app.shift {
                crate::history::unrecord(&mut s.session);
            }
        }
        // A drag on the snapshot (stretch mode): a click that changed nothing leaves no undo step.
        PlDrag::Move {
            orig, fresh: false, ..
        }
        | PlDrag::ResizeL { orig, .. }
        | PlDrag::ResizeR { orig, .. }
            if !begun =>
        {
            let same = orig
                .iter()
                .all(|(i, o)| clips(&s.session).get(*i) == Some(o));
            if same && !app.shift {
                crate::history::unrecord(&mut s.session);
            }
        }
        // A moved marker went back in position order with its step (`set_markers`, above).
        PlDrag::Marker { .. }
            if app.state.session.transport.playing()
                && (app.state.session.transport.song()
                    || !app.state.session.transport.paused()) =>
        {
            // The song position went to the marker: playback follows, as from the ruler (§7a).
            let p = app.state.session.song_pos;
            app.play_song_from(p);
        }
        _ => {}
    }
    let _ = g;
    app.invalidate();
}
