// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Mouse moved; returns whether a repaint is needed.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> bool {
        let previous_mouse = self.mouse;
        self.mouse = (x, y);
        if self.drag.is_none()
            && self.hold.is_none()
            && (previous_mouse != (x, y) || self.state.pointer_focus.is_none())
        {
            self.follow_pointer_focus(x, y);
        }
        if self
            .state
            .mixer
            .wheel_grab
            .is_some_and(|(_, _, m)| m != (x, y))
        {
            self.state.mixer.wheel_grab = None;
            self.damage_win(Win::Mixer);
        }
        let save_hover_changed = self.state.surface.is_none()
            && self.project_save_cancel_rect().is_some_and(|button| {
                button.contains(previous_mouse.0, previous_mouse.1) != button.contains(x, y)
            });
        if save_hover_changed && let Some(button) = self.project_save_cancel_rect() {
            self.damage_rect(button);
        }
        if self.drag.is_none() {
            self.inline_hover(previous_mouse);
        }
        self.refresh_external_drop_preview();
        self.hold_moved(x, y);
        if self.drag.is_none() && crate::browser::autohide_move(&mut self.state, x, y) {
            self.invalidate();
        }
        // A drag between windows came onto another surface: its ghost leaves the one it was drawn on.
        if self.cross_drag() && self.state.drag_on != self.state.surface {
            self.state.drag_on = self.state.surface;
            self.invalidate();
            self.mark_detached(None);
        }
        if self.drag.is_none() && crate::mixer::slot_drag::arm_move(self, self.armed.clone()) {
            self.armed = None;
        }
        if let Some(d) = self.drag.clone() {
            match d {
                Drag::InlinePlugin { row, last } => {
                    self.inline_input(row, InlineInput::Move(x - last.0, y - last.1));
                    if self.drag.is_some() {
                        self.drag = Some(Drag::InlinePlugin { row, last: (x, y) });
                    }
                }
                Drag::Transfer {
                    item,
                    label,
                    m0,
                    started,
                } => self.browser_drag_move(label, m0, started, item),
                Drag::SlotCopy { .. } => self.invalidate(),
                Drag::Pl(d) => {
                    if let Some(g) = self.pl_grid {
                        if matches!(d, crate::playlist::PlDrag::Gain { .. }) {
                            self.damage_rect(crate::playlist::gain_tooltip_rect(previous_mouse, g));
                            self.damage_rect(crate::playlist::gain_tooltip_rect(self.mouse, g));
                        }
                        crate::playlist::drag_move(self, d, g);
                    }
                    self.record_playlist_drag_motion();
                    self.update_playlist_drag_scroll();
                }
                Drag::BarZoom {
                    t,
                    m0,
                    p0,
                    ratio,
                    z0,
                    center,
                    view,
                } => {
                    let z = z0 * 1.012f32.powf(m0.1 - y);
                    self.zoom_set(t, z);
                    let k = self.zoom_get(t).map_or(1.0, |z| z / z0);
                    // Keep the content that was centred in view, then add the horizontal drag.
                    self.scroll_set(t, (center * k - view / 2.0) + (x - m0.0) * ratio * k);
                    let _ = p0;
                    self.damage_scroll(t);
                }
                Drag::BarEdge {
                    t,
                    right,
                    fixed,
                    units,
                    grab,
                } => {
                    if let Some(b) = self.bar(t) {
                        let along = if b.vertical {
                            y - b.track.y
                        } else {
                            x - b.track.x
                        };
                        let at = ((along - grab) / b.len() * units).clamp(0.0, units);
                        let span = if right { at - fixed } else { fixed - at };
                        self.zoom_set(t, b.view / span.max(f32::MIN_POSITIVE));
                        let z = self.zoom_get(t).unwrap_or(1.0);
                        // The scroll range at the new zoom: the bar itself is only repainted with it next frame.
                        if let Some(bar) = self.bars.iter_mut().find(|bar| bar.target == t) {
                            bar.max = (units * z - bar.view).max(0.0);
                        }
                        self.scroll_set(t, if right { fixed * z } else { fixed * z - b.view });
                        self.damage_scroll(t);
                    }
                }
                Drag::BarRows { t, last, row } => {
                    // The picker's bar resizes its previews either way, down / right = taller, as FL's resizes them
                    // (spec: ui/scroll-bars.md §3); the others scroll up/down.
                    let picker = t == Scroll::PlPick;
                    // Only when it moved up/down: the clamp uses last frame's bar, stale once the rows were resized.
                    if let Some(b) = self.bar(t).filter(|_| y != last.1 && !picker) {
                        self.scroll_set(t, self.scroll_get(t) + (y - last.1) * b.ratio());
                    }
                    let moved = if picker {
                        x - last.0 + y - last.1
                    } else {
                        x - last.0
                    };
                    let row = row.map(|r| {
                        let r = r * BAR_ROW_STEP.powf(moved / BAR_ROW_PX);
                        self.set_rows(t, r);
                        r
                    });
                    self.drag = Some(Drag::BarRows {
                        t,
                        last: (x, y),
                        row,
                    });
                    self.damage_scroll(t);
                }
                Drag::PianoRowZoom { y0, row0, anchor_y } => {
                    let row = row0 * piano::ROW_ZOOM_STEP.powf((y0 - y) / piano::ROW_ZOOM_PX);
                    self.smooth_row_zoom(crate::smooth::TimeZoom::Piano, anchor_y, row);
                }
                Drag::PlaylistRowZoom { y0, row0, anchor_y } => {
                    let row = row0 * piano::ROW_ZOOM_STEP.powf((y0 - y) / piano::ROW_ZOOM_PX);
                    self.smooth_row_zoom(crate::smooth::TimeZoom::Playlist, anchor_y, row);
                }
                Drag::PlTrackResize { row, y0, h0, moved } => {
                    let dy = y - y0;
                    let moved = moved || dy.abs() >= 3.0;
                    if moved {
                        let base = self
                            .state
                            .playlist
                            .row_h
                            .clamp(crate::playlist::TRACK_MIN_H, crate::playlist::ROW_MAX);
                        let target =
                            (h0 + dy).clamp(crate::playlist::TRACK_MIN_H, crate::playlist::ROW_MAX);
                        let scale = (target / base).clamp(
                            crate::playlist::TRACK_MIN_H / base,
                            crate::playlist::ROW_MAX / base,
                        );
                        if (scale - 1.0).abs() < 0.02 {
                            self.state.playlist.track_scales.remove(&row);
                        } else {
                            self.state.playlist.track_scales.insert(row, scale);
                        }
                        self.damage_win(Win::Playlist);
                    }
                    self.drag = Some(Drag::PlTrackResize { row, y0, h0, moved });
                }
                Drag::Scroll { m0, axes } => {
                    for (t, vertical, p0, ratio) in axes {
                        let d = if vertical { y - m0.1 } else { x - m0.0 };
                        let v = p0 + d * ratio;
                        if matches!(t, Scroll::PlaylistX | Scroll::PlaylistY) {
                            // In whole steps the drawn pixels can move by (`playlist_scrolled`).
                            let before = self.state.playlist_scroll;
                            let cur = self.scroll_get(t);
                            let v = blit_step(self.px_scale)
                                .map_or(v, |q| cur + ((v - cur) / q).round() * q);
                            self.scroll_set(t, v);
                            self.playlist_scrolled(before);
                        } else {
                            self.scroll_set(t, v);
                            self.damage_scroll(t);
                        }
                    }
                }
                Drag::NoteMove { x0, y0, orig } => {
                    self.record_playlist_drag_motion();
                    self.update_playlist_drag_scroll();
                    if std::mem::take(&mut self.shift_clone) {
                        self.pick_up_notes(false);
                    } else {
                        self.drag_notes(x0, y0, &orig, None);
                    }
                    self.state.session.dirty = true;
                }
                Drag::NoteResize { x0, left, orig } => {
                    self.record_playlist_drag_motion();
                    self.update_playlist_drag_scroll();
                    let edge = if left {
                        piano::NoteEdge::Left
                    } else {
                        piano::NoteEdge::Right
                    };
                    self.drag_notes(x0, 0.0, &orig, Some(edge));
                    self.state.session.dirty = true;
                }
                Drag::NoteErase => self.erase_at(x, y),
                Drag::NoteMute { on } => self.mute_at(x, y, on),
                Drag::NotePaint { key, start, len } => self.paint_notes(key, start, len),
                Drag::Marquee { anchor, base, .. } => {
                    if let Some(g) = self.piano_geom() {
                        let selection = crate::timeline_selection::TimelineSelection::new(
                            anchor,
                            g.selection_point(x, y),
                        );
                        let s = &mut self.state;
                        s.piano.overlay = Some(Overlay::Marquee(selection));
                        let mut sel = base.clone();
                        sel.extend(
                            piano::notes_in_selection(s, &g, selection)
                                .into_iter()
                                .filter(|i| !base.contains(i)),
                        );
                        if let Some(ch) = piano::channel(s) {
                            s.piano.select(s.pattern(), ch, sel);
                        }
                    }
                    self.damage_piano();
                }
                Drag::Slice { y0 } => {
                    if let Some(g) = self.piano_geom() {
                        let t = crate::piano_snap::place(&self.state, &g, g.tick_at(x), self.alt);
                        let k0 = g.key_at(y0).clamp(0, crate::piano::TOP_KEY);
                        let k1 = g.key_at(y).clamp(0, crate::piano::TOP_KEY);
                        self.state.piano.overlay = Some(Overlay::Slice { tick: t, k0, k1 });
                    }
                    self.damage_piano();
                }
                Drag::ZoomBox { x0, y0 } => {
                    self.state.piano.overlay = Some(Overlay::ZoomBox(Rect::span(
                        x0.min(x),
                        x0.max(x),
                        y0.min(y),
                        y0.max(y),
                    )));
                    self.damage_piano();
                }
                Drag::Marker => {
                    if let Some(g) = self.piano_geom() {
                        self.state.session.pat_pos =
                            crate::piano_snap::place(&self.state, &g, g.tick_at(x), self.alt);
                        self.state.piano.marker_placed = true;
                    }
                    self.damage_piano();
                }
                Drag::SongRuler => {
                    if let Some(g) = self.piano_geom() {
                        let t = crate::piano_snap::place(&self.state, &g, g.tick_at(x), self.alt);
                        self.piano_song_seek(t, false);
                    }
                    self.damage_piano();
                }
                Drag::TimeSel { t0 } => {
                    if let Some(g) = self.piano_geom() {
                        let t = crate::piano_snap::place(&self.state, &g, g.tick_at(x), self.alt);
                        piano::select_range(&mut self.state, t0.min(t), t0.max(t));
                    }
                    self.damage_piano();
                }
                Drag::Scrub { tick } => {
                    if let Some(g) = self.piano_geom() {
                        let t = g.tick_at(x).max(0.0);
                        self.scrub(tick, t);
                        self.drag = Some(Drag::Scrub { tick: t });
                        self.state.piano.overlay = Some(Overlay::Scrub(t));
                    }
                    self.damage_piano();
                }
                Drag::Velocity { last_x, last_y } => {
                    self.state.session.dirty = true;
                    self.paint_velocity(last_x, last_y, x, y);
                    self.drag = Some(Drag::Velocity {
                        last_x: x,
                        last_y: y,
                    });
                }
                Drag::ControlErase { last_x } => {
                    self.erase_control_points(last_x, x);
                    self.drag = Some(Drag::ControlErase { last_x: x });
                }
                Drag::Touch => self.touch_drag(x, y),
                Drag::Events(st) => self.events_drag(st, x, y),
                Drag::PianoKeys { key } => {
                    if let Some(g) = self.piano_geom() {
                        let k = g.keyboard_key_at(x, y);
                        if k != key {
                            self.drag = Some(Drag::PianoKeys { key: k });
                            self.key_velocity = self.key_click_velocity(x, k);
                            self.hold_key(Some(k), true);
                        }
                    }
                }
                Drag::Bar(_) => self.invalidate(),
                Drag::Panel { .. } => self.damage_layout(),
                Drag::BrowserFloatResize {
                    start,
                    original,
                    edges,
                } => {
                    let mut r = original;
                    let work = self.state.dock_workspace();
                    let max_width = work.w.max(180.0);
                    let max_height = work.h.max(160.0);
                    if edges & EDGE_L != 0 {
                        r.w = (original.w - (x - start.0)).clamp(180.0, max_width);
                        r.x = original.right() - r.w;
                    }
                    if edges & EDGE_R != 0 {
                        r.w = (original.w + x - start.0).clamp(180.0, max_width);
                    }
                    if edges & EDGE_T != 0 {
                        r.h = (original.h - (y - start.1)).clamp(160.0, max_height);
                        r.y = original.bottom() - r.h;
                    }
                    if edges & EDGE_B != 0 {
                        r.h = (original.h + y - start.1).clamp(160.0, max_height);
                    }
                    r.y = r.y.max(work.y);
                    self.state.browser_float = Some(r);
                    self.damage_layout();
                }
                Drag::DockDivider {
                    path,
                    axis,
                    parent,
                    grab_offset,
                } => {
                    let (x, y) = match axis {
                        crate::dock::Axis::Horizontal => (x - grab_offset, y),
                        crate::dock::Axis::Vertical => (x, y - grab_offset),
                    };
                    if let Some(position) = self.dock_resize(&path, axis, parent, x, y)
                        && let Some(Drag::DockDivider { grab_offset, .. }) = self.drag.as_mut()
                    {
                        // At a size limit, reverse immediately instead of
                        // requiring the pointer to cross the excess travel.
                        *grab_offset = match axis {
                            crate::dock::Axis::Horizontal => self.mouse.0 - position,
                            crate::dock::Axis::Vertical => self.mouse.1 - position,
                        };
                    }
                }
                Drag::Window { win, dx, dy } => {
                    let old = self.win_bounds(win);
                    // The window keeps its part in the workspace, whatever "Don't limit windows to screen" says.
                    crate::win_clamp::drag_to(&mut self.state, win, (x - dx, y - dy));
                    let new = self.win_bounds(win);
                    let mut dmg = old.union(&new);
                    // Keep an anchored plugin palette moving in lockstep with its summoning window.
                    if win != Win::PluginPalette
                        && self.state.shown(Win::PluginPalette)
                        && !self.state.palette.expanded
                        && self.state.palette.anchor_win == Some(win)
                    {
                        let (move_dx, move_dy) = (new.x - old.x, new.y - old.y);
                        if move_dx != 0.0 || move_dy != 0.0 {
                            let pal_old = self.win_bounds(Win::PluginPalette);
                            let pos = self.state.palette.pos;
                            crate::win_clamp::drag_to(
                                &mut self.state,
                                Win::PluginPalette,
                                (pos.0 + move_dx, pos.1 + move_dy),
                            );
                            let pal_new = self.win_bounds(Win::PluginPalette);
                            dmg = dmg.union(&pal_old).union(&pal_new);
                        }
                    }
                    self.damage_rect(dmg);
                }
                Drag::WinResize { win, edges, m0, r0 } => {
                    let old = self.win_bounds(win);
                    let (dx, dy) = (x - m0.0, y - m0.1);
                    let (mw, mh) = self.state.window_min_size(win);
                    let mut r = r0;
                    if edges & EDGE_L != 0 {
                        r.w = (r0.w - dx).max(mw);
                        r.x = r0.right() - r.w;
                    }
                    if edges & EDGE_R != 0 {
                        r.w = (r0.w + dx).max(mw);
                    }
                    if edges & EDGE_T != 0 {
                        r.h = (r0.h - dy)
                            .max(mh)
                            .min((r0.bottom() - views::work_y(&self.state)).max(mh));
                        r.y = r0.bottom() - r.h;
                    }
                    if edges & EDGE_B != 0 {
                        r.h = (r0.h + dy).max(mh);
                    }
                    let (w, h) = self.state.constrain_window_size(win, (r.w, r.h), edges);
                    r.w = w;
                    r.h = h;
                    if self.state.window_aspect_ratio(win).is_some() {
                        let horizontal = edges & (EDGE_L | EDGE_R) != 0;
                        let vertical = edges & (EDGE_T | EDGE_B) != 0;
                        if horizontal && !vertical {
                            r.y = r0.cy() - h * 0.5;
                        } else if vertical && !horizontal {
                            r.x = r0.cx() - w * 0.5;
                        }
                    }
                    if edges & EDGE_L != 0 {
                        r.x = r0.right() - r.w;
                    }
                    if edges & EDGE_T != 0 {
                        r.y = r0.bottom() - r.h;
                    }
                    if let Some((accepted_w, accepted_h)) = self.state.resize_hosted_editor(
                        win,
                        (
                            (r.w - 14.0).round().max(1.0) as u32,
                            (r.h - 35.0).round().max(1.0) as u32,
                        ),
                    ) {
                        r.w = accepted_w as f32 + 14.0;
                        r.h = accepted_h as f32 + 35.0;
                        if edges & EDGE_L != 0 {
                            r.x = r0.right() - r.w;
                        }
                        if edges & EDGE_T != 0 {
                            r.y = r0.bottom() - r.h;
                        }
                    }
                    // On whole px, as a dragged window's place (`win_clamp::set_pos`).
                    let r = Rect::new(r.x.round(), r.y.round(), r.w.round(), r.h.round());
                    self.state.update_window(win, |ws| ws.rect = r);
                    let new = self.win_bounds(win);
                    self.damage_rect(old.union(&new));
                }
                Drag::RackMixer { ch, y0, v0 } => {
                    // One insert per 10 px, up = higher (spec: ui/channel-rack.md §12).
                    let v = (i32::from(v0) + ((y0 - y) / crate::rack::MIXER_DRAG).round() as i32)
                        .clamp(
                            0,
                            i32::from(crate::mixer::max_insert(&self.state.session.project)),
                        ) as u16;
                    if self
                        .state
                        .session
                        .project
                        .channels
                        .get(ch)
                        .is_some_and(|c| c.mixer_track != v)
                    {
                        self.channel_control(ch, ChannelControl::Track, |c| c.mixer_track = v);
                        self.state.session.dirty = true;
                    }
                    self.hint = Cow::Owned(format!(
                        "Target mixer track: {}",
                        views::rack::insert_name(v)
                    ));
                    let r = self
                        .hits
                        .iter()
                        .rev()
                        .find(|h| matches!(h.action, Action::RackMixer(i) | Action::SamplerRoute(i) if i == ch))
                        .map(|h| h.rect);
                    match r {
                        Some(r) => self.damage_rect(r.outset(2.0)),
                        None => self.invalidate(),
                    }
                    self.damage_band(HINT_RECT);
                }
                Drag::SamplerPitch { row, y0, v0 } => {
                    if let Some(c) = self.state.session.project.channels.get(row) {
                        let range = i32::from(c.misc.pitch_range.max(1)) * 100;
                        let v = (v0 + ((y0 - y) * (2 * range) as f32 / 1024.0).round() as i32)
                            .clamp(-range, range);
                        if c.pitch_cents != v {
                            self.channel_control(row, ChannelControl::Pitch, |c| c.pitch_cents = v);
                        }
                        self.hint = Cow::Owned(format!("Channel pitch: {v:+} cents"));
                        self.damage_rect(self.state.win_area(Win::Hosted(row)));
                        self.damage_band(HINT_RECT);
                    }
                }
                Drag::RackPaint { row, on, last } => {
                    if let Some(k) = views::rack::step_at(&self.state, x)
                        && k != last
                    {
                        for j in last.min(k)..=last.max(k) {
                            crate::rack::set_step(&mut self.state, row, j, on);
                        }
                        self.drag = Some(Drag::RackPaint { row, on, last: k });
                        self.invalidate();
                    }
                }
                Drag::RackSel { from } => {
                    if let Some(r) = views::rack::row_at(&self.state, y) {
                        let shown = crate::edit::rack::shown(&self.state.session);
                        if let (Some(a), Some(b)) = (
                            shown.iter().position(|&x| x == from),
                            shown.iter().position(|&x| x == r),
                        ) {
                            self.state.rack.sel =
                                shown[a.min(b)..=a.max(b)].iter().copied().collect();
                        }
                    }
                    self.invalidate();
                }
                Drag::RackChannel {
                    from,
                    start,
                    started,
                } => {
                    let started = started || (x - start.0).hypot(y - start.1) >= 4.0;
                    self.drag = Some(Drag::RackChannel {
                        from,
                        start,
                        started,
                    });
                    let next = (started
                        && self.top_hit(x, y).and_then(|h| h.win) == Some(Win::ChannelRack))
                    .then(|| views::rack::insertion::at(&self.state, x, y, false))
                    .flatten()
                    .and_then(|t| views::rack::insertion::indicator(&self.state, t))
                    .map(|r| (Win::ChannelRack, r));
                    if self.state.drop_on != next {
                        self.state.drop_on = next;
                        self.state.drop_status = if next.is_some() {
                            crate::views::drag_preview::DropStatus::Valid
                        } else {
                            Default::default()
                        };
                        self.damage_win(Win::ChannelRack);
                    }
                }
                Drag::RackDots { x0, p0 } => {
                    let w = p0 as f32 / 100.0 * crate::rack::NAME_W + (x - x0);
                    let pct = (w / crate::rack::NAME_W * 100.0).round().clamp(
                        crate::rack::NAME_PCT_MIN as f32,
                        crate::rack::NAME_PCT_MAX as f32,
                    ) as u32;
                    crate::rack::relayout(&mut self.state, |s| s.rack.name_pct = pct);
                    self.hint = Cow::Owned(format!("Channel button width: {pct}%"));
                    self.invalidate();
                }
                Drag::RackLen { y0, v0 } => {
                    let v = (v0 as i32 + ((y0 - y) / crate::rack::LEN_DRAG).round() as i32)
                        .clamp(0, crate::edit::rack::max_steps(&self.state.session) as i32)
                        as u32;
                    crate::rack::set_length(&mut self.state, (v > 0).then_some(v));
                    self.hint = Cow::Owned(if v == 0 {
                        "Pattern length: Auto".into()
                    } else {
                        format!("Pattern length: {v} steps")
                    });
                    self.invalidate();
                }
                Drag::RackLoopLen { row, y0, v0 } => {
                    let hint = crate::rack::loop_box(
                        &mut self.state,
                        row,
                        v0 + ((y0 - y) / crate::rack::LEN_DRAG).round() as i32,
                        true,
                    );
                    self.hint = Cow::Owned(hint);
                    self.invalidate();
                }
                Drag::RackGraph => self.rack_graph_at((x, y)),
                Drag::Dialog { dx, dy } => self.dialog_drag(x - dx, y - dy),
                Drag::Settings { dx, dy } => {
                    self.state.settings.at = Some((x - dx, y - dy));
                    self.invalidate();
                }
                Drag::SettingsResize { edges, m0, r0 } => {
                    let (sw, sh) = self.state.screen;
                    let max_w = (sw - 16.0).max(320.0);
                    let max_h = (sh - 20.0).max(200.0);
                    let min_w = views::settings::MIN_W.min(max_w);
                    let min_h = views::settings::MIN_H.min(max_h);
                    let (dx, dy) = (x - m0.0, y - m0.1);
                    let (mut nx, mut ny, mut nw, mut nh) = (r0.x, r0.y, r0.w, r0.h);
                    if edges & EDGE_L != 0 {
                        nw = (r0.w - dx).clamp(min_w, max_w);
                        nx = r0.right() - nw;
                    } else if edges & EDGE_R != 0 {
                        nw = (r0.w + dx).clamp(min_w, max_w);
                    }
                    if edges & EDGE_T != 0 {
                        nh = (r0.h - dy).clamp(min_h, max_h);
                        ny = r0.bottom() - nh;
                    } else if edges & EDGE_B != 0 {
                        nh = (r0.h + dy).clamp(min_h, max_h);
                    }
                    self.state.settings.at = Some((nx.round(), ny.round()));
                    self.state.settings.size = Some((nw.round(), nh.round()));
                    self.invalidate();
                }
                Drag::DialogBar { y0, s0, ratio } => self.dialog_scroll(s0 + (y - y0) * ratio),
                Drag::PatternBox { y0, p0 } => {
                    let (y0, p0): (f32, u16) = (y0.to_owned(), p0.to_owned());
                    let steps = ((y0 - y) / crate::patterns::DRAG_STEP).trunc() as i32;
                    let n =
                        (i32::from(p0) + steps).clamp(1, i32::from(crate::patterns::MAX)) as u16;
                    crate::patterns::select(&mut self.state, n);
                    self.invalidate();
                }
                Drag::MixSweep { from } => {
                    let under = self.hits.iter().rev().find_map(|h| match h.action {
                        Action::Mix(crate::mixer::MHit::Strip(n))
                            if x >= h.rect.x && x < h.rect.right() =>
                        {
                            Some(n)
                        }
                        _ => None,
                    });
                    if let Some(n) = under.filter(|&n| n != self.state.selected_mixer) {
                        for k in from.min(n)..=from.max(n) {
                            crate::mixer::select(&mut self.state, k, true);
                        }
                        crate::mixer::select(&mut self.state, n, true);
                        self.damage_win(Win::Mixer);
                    }
                }
                Drag::MixSelect => {
                    // The strip whose column the cursor is in, whatever its height.
                    let under = self.hits.iter().rev().find_map(|h| match h.action {
                        Action::Mix(crate::mixer::MHit::Strip(n))
                            if x >= h.rect.x && x < h.rect.right() =>
                        {
                            Some(n)
                        }
                        _ => None,
                    });
                    if let Some(n) = under.filter(|&n| n != self.state.selected_mixer) {
                        crate::mixer::select(&mut self.state, n, false);
                        self.damage_win(Win::Mixer);
                    }
                }
                Drag::Fader {
                    track,
                    y0,
                    v0,
                    level,
                    others,
                    rate,
                    same,
                    detent,
                } => {
                    let raw = views::mixer::fader_drag_value(&self.state, v0, y - y0, rate);
                    let mut latched = detent;
                    let v = if y == y0 {
                        v0
                    } else {
                        views::mixer::fader_detent(raw, &mut latched)
                    };
                    self.drag = Some(Drag::Fader {
                        track,
                        y0,
                        v0,
                        level,
                        others: others.clone(),
                        rate,
                        same,
                        detent: latched,
                    });
                    let levels =
                        std::iter::once((track, v)).chain(others.iter().map(|&(t, other)| {
                            (
                                t,
                                if y == y0 {
                                    other
                                } else if same {
                                    v
                                } else {
                                    crate::mixer::group_fader(other, level, v)
                                },
                            )
                        }));
                    for (t, value) in levels {
                        let Some(m) = crate::edit::mixer::track(&self.state.session, t) else {
                            continue;
                        };
                        if m.volume.unwrap_or(0.8) == value {
                            continue;
                        }
                        let id = m.id.0;
                        match crate::control::command::set_track_volume_live(
                            &mut self.state.session,
                            id,
                            value,
                        ) {
                            Ok(()) => self.state.session.dirty = true,
                            Err(error) => self.state.message = Some(error),
                        }
                    }
                    self.record_control(&Action::Fader(track));
                    for &(t, _) in &others {
                        self.record_control(&Action::Fader(t));
                    }
                    if !others.is_empty() {
                        self.state.mixer.faders.moved_to(track, v, same);
                    }
                    self.hint = Cow::Owned(crate::mixer::level_text("Volume", v));
                    let col = self
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.action == Action::Fader(track))
                        .map(|h| h.rect);
                    match col {
                        _ if !others.is_empty() => self.damage_win(Win::Mixer),
                        Some(r) => {
                            self.damage_rect(views::mixer::control_damage(&Action::Fader(track), r))
                        }
                        None => self.invalidate(),
                    }
                    self.damage_band(HINT_RECT);
                }
                Drag::Knob {
                    id,
                    mut y0,
                    mut v0,
                    fine,
                } => {
                    let was_fine = fine;
                    let fine = self.ctrl && matches!(id, crate::knobs::KnobId::MixPan(_));
                    if fine != was_fine {
                        // Rebase at the last position so switching precision never jumps the value.
                        y0 = previous_mouse.1;
                        v0 = self.state.knob(id);
                        self.drag = Some(Drag::Knob { id, y0, v0, fine });
                    }
                    let delta = -(y - y0) * id.drag_rate() * if fine { 0.25 } else { 1.0 };
                    let value = if id == crate::knobs::KnobId::MasterPitch {
                        0.5 + ui::magnetic_pitch((v0 - 0.5) * 2400.0, delta * 2400.0, 1200.0)
                            / 2400.0
                    } else if let Some((anchor, hold, edge)) = id.detent().filter(|_| !fine) {
                        ui::magnetic_detent(v0, delta, anchor, hold, edge)
                    } else {
                        v0 + delta
                    };
                    self.state.set_knob(id, value);
                    self.record_knob(id);
                    self.multilink_knob(id.target());
                    self.hint = Cow::Owned(self.state.knob_text(id));
                    match self
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.action == Action::Knob(id))
                        .map(|h| h.rect)
                    {
                        Some(r) => {
                            self.damage_rect(views::mixer::control_damage(&Action::Knob(id), r))
                        }
                        None => self.invalidate(),
                    }
                    if let crate::knobs::KnobId::Eq(..) = id {
                        self.damage_eq();
                    }
                    self.damage_band(HINT_RECT);
                }
                Drag::LimitKeys => {
                    let k = views::piano_dlg::kb_key(&self.state, x, y, false);
                    crate::piano_dlg::set_green(&mut self.state, k);
                    self.invalidate();
                }
                Drag::LimitEnd { high } => {
                    let k = views::piano_dlg::kb_key(&self.state, x, y, true);
                    crate::piano_dlg::set_end(&mut self.state, high, k);
                    self.invalidate();
                }
                Drag::LimitScroll { dx } => self.limit_scroll_handle(x - dx),
                Drag::EqGraph { track, band, g } => {
                    crate::mixer::eq_graph_drag(&mut self.state, track, band, g, (x, y));
                    self.hint = Cow::Owned(crate::mixer::eq_graph_hint(&self.state, g, x));
                    self.damage_eq();
                    self.damage_band(HINT_RECT);
                }
                Drag::MonParam(i) => {
                    self.set_mon_param(i, x);
                    return true;
                }
                Drag::MidiCurve(i) => {
                    self.midi_curve_drag(i, y);
                    return true;
                }
                Drag::MidiBox { part, y0, steps } => {
                    let now = ((y0 - y) / 8.0) as i32;
                    if now != steps {
                        self.drag = Some(Drag::MidiBox {
                            part,
                            y0,
                            steps: now,
                        });
                        self.midi_page_wheel(part, now - steps);
                    }
                    return true;
                }
                Drag::LinkBox { part, y0, steps } => {
                    let now = ((y0 - y) / 8.0) as i32;
                    if now != steps {
                        self.drag = Some(Drag::LinkBox {
                            part,
                            y0,
                            steps: now,
                        });
                        self.link_box_step(part, now - steps);
                    }
                    return true;
                }
                Drag::CableParam(i) => {
                    self.set_cable_param(i, x);
                    return true;
                }
                Drag::SongPos { dx } => self.song_pos_drag(dx),
                Drag::PianoSplit { dy, top, h } => {
                    let split = self.state.piano.split.dragged(y - dy - top, h);
                    if split != self.state.piano.split {
                        self.state.piano.split = split;
                        self.damage_piano();
                    }
                }
                Drag::BrowserSplit { dx } => self.browser_split_drag(x - dx),
                Drag::SearchSelect { field, anchor } => self.search_drag(field, anchor, x),
                Drag::SongPosHold { .. } => {}
                Drag::PrefSlider { label, x: x0, w } => self.pref_slider_drag(label, x0, w),
                Drag::MotionSlider { idx, x: x0, w } => self.motion_slider_drag(idx, x0, w),
                Drag::Ppi { x0, n0 } => {
                    self.ppi_set(crate::ppi::dragged(n0, x - x0, self.px_scale))
                }
                Drag::ThemeKnob { i, y0, p0 } => self.theme_knob_drag(i, y0, p0, y),
                Drag::PickSv(r) => self.picker_sv(r, x, y),
                Drag::PickHue(r) => self.picker_hue(r, y),
                Drag::WaveStop { i, track } => self.wave_stop_drag(i, track, x),
                Drag::ColorSv(r) => crate::patterns::drag_color(&mut self.state, r, x, y, false),
                Drag::ColorHue(r) => crate::patterns::drag_color(&mut self.state, r, x, y, true),
                Drag::Tempo { y0, t0, step } => {
                    if !self.state.playlist.tempo_grid {
                        return true;
                    }
                    // Rounded to the box's thousandths, so repeated steps don't drift.
                    let t = self.set_tempo(
                        ((t0 + f64::from(y0 - y).round() * step) * 1000.0).round() / 1000.0,
                    );
                    self.record_control(&Action::Tempo);
                    self.hint = Cow::Owned(format!("Tempo {t:.3} BPM"));
                    self.damage_band(TEMPO_RECT);
                    self.damage_band(HINT_RECT);
                }
            }
            return true;
        }
        let (hover, mut hint, rect) = match self.top_hit(x, y) {
            Some(h) => (Some(h.action.clone()), h.hint.clone(), Some(h.rect)),
            None => (None, Cow::Borrowed(""), None),
        };
        if hover == Some(Action::Monitor) {
            // Reading under the cursor: frequency and level of the analyzer column.
            let x = self.panel_mouse(crate::toolbar::Panel::Monitor).0;
            hint = Cow::Owned(
                self.state
                    .monitor
                    .hint((x - MONITOR_RECT.x - 1.0).max(0.0) as usize),
            );
        }
        if hover == Some(Action::CpuPanel) {
            hint = Cow::Owned(self.state.cpu.hint());
        }
        let new_hover_key = if let (Some(Action::PianoKeys), Some(g)) = (&hover, self.piano_geom())
        {
            let k = g.keyboard_key_at(x, y);
            // The key under the cursor: "C5 / 60" (spec: ui/settings-choices.md "Note names and Black notes").
            hint = Cow::Owned(crate::note_names::key_hint(&self.state.session.settings, k));
            Some(k)
        } else {
            None
        };
        if let (Some(Action::Mix(crate::mixer::MHit::EqGraph)), Some(g)) = (&hover, rect) {
            hint = Cow::Owned(crate::mixer::eq_graph_hint(&self.state, g, x));
        }
        let can_resize = matches!(
            self.state.piano.tool,
            Tool::Draw | Tool::Paint | Tool::Select
        );
        let note_edge = if let (Some(Action::PianoNote(i)), Some(r)) = (&hover, rect) {
            let edge = can_resize
                .then(|| note_resize_edge(&self.state, r, x))
                .flatten();
            Some((*i, edge))
        } else {
            None
        };
        if self.state.piano.hover_note != note_edge || self.state.piano.hover_key != new_hover_key {
            self.state.piano.hover_note = note_edge;
            self.state.piano.hover_key = new_hover_key;
            self.damage_piano();
        }
        let resize = matches!(note_edge, Some((_, Some(_))));
        // Playlist: the clip under the mouse (automation clips show their points) and the resize cursor on clip edges.
        let mut resize = resize;
        // The ends of the Playlist's and Piano roll's horizontal thumbs zoom (spec: ui/scroll-bars.md §4).
        if let Some(b) = hover.as_ref().and_then(|a| {
            if let Action::Scrollbar(t) = a {
                self.bar(*t)
            } else {
                None
            }
        }) {
            let along = if b.vertical {
                y - b.track.y
            } else {
                x - b.track.x
            };
            if b.edge_at(self.scroll_get(b.target), along).is_some() {
                resize = true;
                hint = Cow::Borrowed(BAR_EDGE_HINT);
            }
        }
        self.state.playlist.cursor_clip = None;
        if hover == Some(Action::PlaylistArea) {
            if let Some(g) = self.pl_grid {
                let s = &self.state;
                let pg = crate::playlist::PGeom::new(s, g);
                let hit = crate::playlist::clip_at(&s.session, &pg, x, y);
                // Automation clips show their points while hovered, audio clips their fade and gain handles (§9a).
                let auto = hit.filter(|&i| {
                    let c = &crate::edit::playlist::clips(&s.session)[i];
                    matches!(c.source, model::ClipSource::Channel(ch) if s.session.project.automation(ch).is_some())
                        || crate::playlist::is_audio_clip(&s.session, &pg, c)
                });
                let in_sel_box = !self.ctrl
                    && crate::playlist::selection_bounds(s, &pg).is_some_and(|b| b.contains(x, y));
                let narrow_selected = hit.is_some_and(|i| {
                    s.playlist.sel.len() >= 2
                        && s.playlist.sel.contains(&i)
                        && pg.clip_rect(&crate::edit::playlist::clips(&s.session)[i]).w < 32.0
                });
                let handle = hit
                    .filter(|_| !narrow_selected)
                    .and_then(|i| crate::playlist::handle_at(s, &pg, i, x, y));
                self.state.playlist.cursor_clip =
                    hit.or_else(|| in_sel_box.then(|| s.playlist.sel[0]));
                if auto != self.state.playlist.hover_clip
                    || handle != self.state.playlist.hover_handle
                {
                    // Repaint only the clips that lost and gained them (or whose lit handle changed).
                    for i in [self.state.playlist.hover_clip, auto].into_iter().flatten() {
                        match crate::edit::playlist::clips(&self.state.session).get(i) {
                            Some(c) => self.damage_rect(pg.clip_rect(c).outset(6.0)),
                            None => self.invalidate(),
                        }
                    }
                    self.state.playlist.hover_clip = auto;
                    self.state.playlist.hover_handle = handle;
                }
                if let (Some(i), Some(h)) = (hit, handle) {
                    hint = Cow::Owned(crate::playlist::handle_hint(
                        &crate::edit::playlist::clips(&self.state.session)[i],
                        h,
                    ));
                } else if let Some(i) = hit {
                    let r = pg.clip_rect(&crate::edit::playlist::clips(&self.state.session)[i]);
                    let z = crate::playlist::EDGE.min(r.w / 4.0);
                    let tool_resizes = matches!(
                        self.state.playlist.tool,
                        crate::playlist::PlTool::Draw | crate::playlist::PlTool::Paint
                    );
                    resize |=
                        tool_resizes && !narrow_selected && (x <= r.x + z || x >= r.right() - z);
                    if hint.is_empty() || hint == "Arranger" {
                        hint = Cow::Owned(crate::edit::playlist::source_name(
                            &self.state.session,
                            crate::edit::playlist::clips(&self.state.session)[i].source,
                        ));
                    }
                }
            }
        } else if let Some(i) = self.state.playlist.hover_clip.take() {
            self.state.playlist.hover_handle = None;
            let r = self
                .pl_grid
                .zip(crate::edit::playlist::clips(&self.state.session).get(i))
                .map(|(g, c)| crate::playlist::PGeom::new(&self.state, g).clip_rect(c));
            match r {
                Some(r) => self.damage_rect(r.outset(6.0)),
                None => self.invalidate(),
            }
        }
        let changed = hover != self.hover || hint != self.hint || resize != self.resize_cursor;
        self.resize_cursor = resize;
        if changed {
            // Repaint the controls that lost / gained hover and the hint panel; large background
            // regions have no hover look.
            let mut dirty = Vec::new();
            for (a, r) in [(&self.hover, self.hover_rect), (&hover, rect)] {
                if let (Some(a), Some(r)) = (a, r)
                    && hover_is_visible(a)
                {
                    dirty.push(r.outset(3.0));
                }
            }
            for r in dirty {
                self.damage_rect(r);
            }
            if hint != self.hint {
                self.damage_band(HINT_RECT);
            }
        }
        self.hover = hover;
        self.hover_rect = rect;
        self.hint = hint;
        changed || save_hover_changed
    }
}
