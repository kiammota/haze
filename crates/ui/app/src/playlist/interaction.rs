// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Mouse press on the grid. `right` = the right button.
pub fn press_grid(app: &mut App, grid: Rect, right: bool) {
    let (x, y) = app.mouse;
    let s = &mut app.state;
    s.playlist.popup = None;
    let g = PGeom::new(s, grid);
    let track = g.track_at(y);
    let tick = g.tick_at(x).max(0.0);
    let hit = clip_at(&s.session, &g, x, y);
    let tool = s.playlist.tool;
    let alt = app.alt;

    // Performance mode: a click on a clip in the zone launches it, a right click stops its track (spec:
    // ui/performance-mode.md §3).
    if let Some((ci, (t, _))) =
        hit.and_then(|ci| crate::perform_ui::slot_of(s, ci).map(|slot| (ci, slot)))
    {
        let now = app
            .state
            .session
            .transport
            .playing()
            .then(|| app.state.session.transport.tick().max(0.0) as u32);
        let s = &mut app.state;
        if right {
            crate::perform_ui::stop(s, t, now, alt);
            s.message = Some(format!("{}: stopping", track_name(&s.session, t)));
        } else if app.ctrl {
            // Ctrl+click: the clip's clip group, track group or column as a scene (§3a).
            let plus = s.playlist.perf_plus_scene;
            s.message = crate::perform_ui::trigger_clip_scene(s, ci, now, alt, plus);
        } else {
            s.message = crate::perform_ui::trigger(s, ci, now, alt, app.shift);
            if s.session.perform.held.is_some() {
                app.drag = Some(Drag::Pl(PlDrag::Perform));
            }
        }
        return app.invalidate();
    }

    // Points have a larger hit area than the clip body, including at its first and last edges.
    if !app.ctrl && matches!(tool, PlTool::Draw | PlTool::Paint | PlTool::Select) {
        let point = clips(&s.session)
            .iter()
            .enumerate()
            .rev()
            .find_map(|(ci, c)| {
                let ClipSource::Channel(ch) = c.source else {
                    return None;
                };
                if !g.body(c).outset(11.0).contains(x, y) {
                    return None;
                }
                point_near(&s.session, &g, ci, x, y).map(|i| (ci, ch, i))
            });
        if let Some((ci, ch, i)) = point {
            if right {
                s.playlist.popup = Some(point_menu(s, ch, i, x, y));
                return;
            }
            let p = s.session.project.automation(ch).unwrap().points[i];
            auto_begin(s, ch, ARRANGER_EDIT);
            app.drag = Some(Drag::Pl(PlDrag::Point {
                ch,
                clip: ci,
                i,
                x0: x,
                y0: y,
                beat0: p.beat,
                v0: p.value,
                lock: None,
            }));
            app.hint = Cow::Owned(value_text(s, ch, p.value));
            return;
        }
    }

    // Audio clip handles: Alt+click resets one, a right click opens its menu (spec: ui/playlist-fades-gain.md §1, §2).
    if let Some((ci, h)) = hit.and_then(|ci| handle_at(s, &g, ci, x, y).map(|h| (ci, h))) {
        if right {
            s.playlist.popup = Some(crate::clip_handles::menu(s, ci, h, x, y));
            return;
        }
        if alt {
            crate::clip_handles::reset(s, ci, h);
            app.invalidate();
            return;
        }
    }
    // Audio clip handles: fades, fade tensions, gain (§9a).
    if let (Some(ci), false) = (hit, right)
        && !(s.playlist.sel.len() >= 2
            && s.playlist.sel.contains(&ci)
            && g.clip_rect(&clips(&s.session)[ci]).w < 32.0)
        && let Some(h) = handle_at(s, &g, ci, x, y)
    {
        arr_begin(s, ARRANGER_EDIT);
        let c = clips(&s.session)[ci];
        app.drag = Some(Drag::Pl(match h {
            Handle::FadeIn => PlDrag::Fade {
                clip: ci,
                out: false,
            },
            Handle::FadeOut => PlDrag::Fade {
                clip: ci,
                out: true,
            },
            Handle::TensionIn => PlDrag::FadeTension {
                clip: ci,
                out: false,
                y0: y,
                t0: c.fade_in_tension(),
            },
            Handle::TensionOut => PlDrag::FadeTension {
                clip: ci,
                out: true,
                y0: y,
                t0: c.fade_out_tension(),
            },
            Handle::Gain => PlDrag::Gain {
                clip: ci,
                y0: y,
                db0: 20.0 * c.gain().log10(),
            },
            Handle::Crossfade => {
                let a = crossfade(&s.session, &g, ci).map_or(ci, |xf| xf.a);
                PlDrag::Crossfade {
                    a,
                    b: ci,
                    y0: y,
                    m0: model::fade_curve(0.5, f64::from(c.fade_in_tension())),
                }
            }
        }));
        app.hint = Cow::Owned(handle_hint(&c, h));
        app.invalidate();
        return;
    }

    // Automation points: drag, add, menu (Draw / Paint / Select tools) (§8).
    if let Some(ci) = hit {
        let c = clips(&s.session)[ci];
        // Double-clicking an audio clip opens its channel's sampler and selects that channel in the rack (§9); a
        // pattern clip makes its pattern the current one and opens the piano roll (§2b, as FL does). Which modifier
        // opens what on an audio clip is General ▸ Input ▸ Manage shortcuts' (`crate::shortcuts::clip_double_click`):
        // Show clip properties does nothing yet (no clip properties window); with neither row's modifier (a row set to
        // "(disabled)"), the second click is a plain one.
        if !right && matches!(tool, PlTool::Draw | PlTool::Paint | PlTool::Select) {
            let audio = audio_clip_row(&s.session, &c);
            // An automation clip opens its settings, unless the press is on one of its points (spec:
            // ui/automation-targets.md §2).
            let auto = match c.source {
                ClipSource::Channel(ch)
                    if s.session.project.automation(ch).is_some()
                        && point_near(&s.session, &g, ci, x, y).is_none() =>
                {
                    s.session
                        .project
                        .channels
                        .iter()
                        .position(|k| k.index == ch)
                }
                _ => None,
            };
            if audio.is_some() || auto.is_some() || matches!(c.source, ClipSource::Pattern(_)) {
                let now = crate::anim::now();
                let double = s
                    .playlist
                    .last_clip
                    .is_some_and(|(i, t)| i == ci && now.duration_since(t).as_millis() < 450);
                s.playlist.last_clip = (!double).then_some((ci, now));
                let opens = audio.map(|_| crate::shortcuts::clip_double_click(alt));
                if double && opens != Some(None) {
                    clip_ids(s);
                    let clicked = clips(&s.session)[ci];
                    if let Some(key) =
                        clip_flash_key(s.session.project.current_arrangement, &clicked)
                    {
                        s.motion.get_mut().flash(key);
                    }
                    if let Some(row) = audio {
                        if opens == Some(Some(crate::shortcuts::ClipOpen::Channel)) {
                            s.rack.select_only(row);
                            app.focus_channel(row);
                            app.open_channel_window(row);
                        }
                    } else if let Some(row) = auto {
                        // Not a hosted plugin: its window is the channel window, opened now.
                        s.rack.select_only(row);
                        app.focus_channel(row);
                        app.open_channel_window(row);
                    } else {
                        run(app, Cmd::ClipEditSource(ci));
                    }
                    app.invalidate();
                    return;
                }
            }
        }
        let auto_clip = matches!(c.source, ClipSource::Channel(ch) if s.session.project.automation(ch).is_some());
        if auto_clip
            && matches!(tool, PlTool::Draw | PlTool::Paint | PlTool::Select)
            && !app.ctrl
            && g.body(&c).contains(x, y)
        {
            let ClipSource::Channel(ch) = c.source else {
                return;
            };
            if !right && let Some(i) = handle_near(&s.session, &g, ci, x, y) {
                auto_begin(s, ch, ARRANGER_EDIT);
                let t0 = s
                    .session
                    .project
                    .automation(ch)
                    .map_or(0.0, |a| a.points[i].tension);
                app.drag = Some(Drag::Pl(PlDrag::Tension { ch, i, y0: y, t0 }));
                return;
            }
            if edge(g.clip_rect(&c), x) == 0
                && curve_dist(&s.session, &g, ci, x, y).is_some_and(|d| d <= 6.0)
            {
                // Left-click on the curve adds a point (owner); FL's right-click adds one too.
                auto_begin(s, ch, ARRANGER_EDIT);
                let beat = beat_at(&s.session, &g, &c, x);
                let v = value_at_y(g.body(&c), y);
                if let Some(i) = add_point(&mut s.session, ch, beat, v) {
                    app.drag = Some(Drag::Pl(PlDrag::Point {
                        ch,
                        clip: ci,
                        i,
                        x0: x,
                        y0: y,
                        beat0: beat,
                        v0: v,
                        lock: None,
                    }));
                    app.hint = Cow::Owned(value_text(s, ch, v));
                }
                app.invalidate();
                return;
            }
        }
        // The title strip's icon opens the clip menu (§10).
        let r = g.clip_rect(&c);
        if !right && x < r.x + 14.0 && y < r.y + TITLE_H && r.w > 20.0 {
            s.playlist.popup = Some(clip_menu(&s.session, ci, r.x, r.y + TITLE_H));
            return;
        }
    }

    // Ctrl+drag selects in any tool; Ctrl+click toggles a clip (§3).
    if app.ctrl && !right {
        match hit {
            Some(i) => {
                // A grouped clip toggles with its group.
                let group = with_groups(&s.session, vec![i]);
                if s.playlist.sel.contains(&i) {
                    s.playlist.sel.retain(|j| !group.contains(j));
                } else {
                    s.playlist.sel.extend(
                        group
                            .into_iter()
                            .filter(|j| !s.playlist.sel.contains(j))
                            .collect::<Vec<_>>(),
                    );
                }
            }
            None => {
                let base = s.playlist.sel.clone();
                let original = base.clone();
                app.drag = Some(Drag::Pl(PlDrag::Marquee {
                    anchor: g.selection_point(x, y),
                    base,
                    toggle: false,
                    original,
                }));
            }
        }
        app.invalidate();
        return;
    }

    // A right click on empty grid clears the selection, in any tool (as FL's).
    if right && hit.is_none() && !app.state.playlist.sel.is_empty() {
        app.state.playlist.sel.clear();
        app.invalidate();
    }
    let s = &mut app.state;
    if right {
        match tool {
            // Alt+right plays the clip as its menu's Preview does, in any tool that deletes with this button.
            _ if alt && hit.is_some() && !matches!(tool, PlTool::Select | PlTool::Zoom) => {
                if let Some(c) = hit.and_then(|ci| clips(&s.session).get(ci).copied()) {
                    app.preview_clip(&c);
                }
                return;
            }
            PlTool::Select => return,
            PlTool::Zoom => {
                zoom_toggle(app);
                return;
            }
            // The Slice tool's right button on empty grid still draws a slice line.
            PlTool::Slice if hit.is_none() => {
                app.drag = Some(Drag::Pl(PlDrag::RightPending { x0: x, y0: y }));
                return;
            }
            // Any other tool: the right button is the Delete tool while held (also starting on empty grid).
            _ => {
                arr_begin(s, "Arranger delete clip");
                app.drag = Some(Drag::Pl(PlDrag::Erase { last: (x, y) }));
                erase_at(app, grid);
                return;
            }
        }
    }

    match tool {
        PlTool::Delete => {
            arr_begin(s, "Arranger delete clip");
            app.drag = Some(Drag::Pl(PlDrag::Erase { last: (x, y) }));
            erase_at(app, grid);
        }
        PlTool::Mute => {
            let Some(i) = hit else { return };
            arr_begin(s, ARRANGER_EDIT);
            let on = !clips(&s.session)[i].muted;
            app.drag = Some(Drag::Pl(PlDrag::Mute { on }));
            mute_at(app, grid, on);
        }
        PlTool::Slip => {
            let Some(i) = hit else { return };
            arr_begin(s, ARRANGER_EDIT);
            let orig = clips(&s.session)[i];
            app.drag = Some(Drag::Pl(PlDrag::Slip { x0: x, i, orig }));
        }
        PlTool::Slice => {
            app.drag = Some(Drag::Pl(PlDrag::Slice { y0: y }));
            let t = snap_round(s, &g, tick, alt);
            s.playlist.overlay = Some(Overlay::Slice {
                tick: t,
                t0: track,
                t1: track,
            });
        }
        PlTool::Zoom => app.drag = Some(Drag::Pl(PlDrag::ZoomBox { x0: x, y0: y })),
        PlTool::Playback => {
            let t = snap_down(s, &g, tick, true);
            s.session.song_pos = t;
            app.drag = Some(Drag::Pl(PlDrag::Playback));
            app.play_song_from(t);
        }
        // The Select tool's drag is a box wherever it starts, on a clip too (it moves nothing, as FL's): plain, the box
        // is the selection; with Shift, the clips it touches change from selected to not and back.
        PlTool::Select => {
            let toggle = app.shift;
            let original = s.playlist.sel.clone();
            let base = if toggle {
                s.playlist.sel.clone()
            } else {
                Vec::new()
            };
            let under = hit
                .map(|i| with_groups(&s.session, vec![i]))
                .unwrap_or_default();
            s.playlist.sel = base.clone();
            for i in under {
                match s.playlist.sel.iter().position(|&j| j == i) {
                    Some(k) if toggle => {
                        s.playlist.sel.remove(k);
                    }
                    Some(_) => {}
                    None => s.playlist.sel.push(i),
                }
            }
            app.drag = Some(Drag::Pl(PlDrag::Marquee {
                anchor: g.selection_point(x, y),
                base,
                toggle,
                original,
            }));
        }
        PlTool::Draw | PlTool::Paint => match hit {
            // Right-Shift+drag on empty grid with Draw / Paint: a quick slice line, as the Slice tool (§3).
            None if app.rshift => {
                app.drag = Some(Drag::Pl(PlDrag::Slice { y0: y }));
                let t = snap_round(s, &g, tick, alt);
                s.playlist.overlay = Some(Overlay::Slice {
                    tick: t,
                    t0: track,
                    t1: track,
                });
            }
            // Clicking anywhere inside a multi-clip selection's bounding box (including gaps between
            // zoomed-out clips) grabs and moves/duplicates the whole selection instead of requiring a
            // pixel-perfect hit on an individual clip.
            None if !app.ctrl && selection_bounds(s, &g).is_some_and(|b| b.contains(x, y)) => {
                arr_begin(s, ARRANGER_EDIT);
                let mut group = with_groups(&s.session, s.playlist.sel.clone());
                if let Some(&anchor) = group.iter().min_by(|&&a, &&b| {
                    let list = clips(&s.session);
                    let ka = list
                        .get(a)
                        .map_or((f64::MAX, u16::MAX), |c| (c.precise_range().0, c.track));
                    let kb = list
                        .get(b)
                        .map_or((f64::MAX, u16::MAX), |c| (c.precise_range().0, c.track));
                    ka.0.total_cmp(&kb.0).then_with(|| ka.1.cmp(&kb.1))
                }) {
                    group.retain(|&j| j != anchor);
                    group.insert(0, anchor);
                }
                if app.shift {
                    let arr = arr_mut(&mut s.session);
                    let first = arr.clips.len();
                    let copies: Vec<Clip> = group
                        .iter()
                        .filter_map(|&j| arr.clips.get(j).copied())
                        .collect();
                    for mut cp in copies {
                        cp.set_id(0);
                        arr.clips.push(cp);
                    }
                    group = (first..arr.clips.len()).collect();
                    regroup_copies(&mut s.session, first);
                    s.playlist.sel = group.clone();
                    s.session.dirty = true;
                }
                let orig: Vec<(usize, Clip)> = group
                    .iter()
                    .filter_map(|&j| clips(&s.session).get(j).map(|c| (j, *c)))
                    .collect();
                app.drag = Some(Drag::Pl(PlDrag::Move {
                    x0: x,
                    y0: y,
                    anchor_tick: g.tick_at64(x),
                    orig,
                    fresh: app.shift,
                }));
                if !app.shift {
                    app.hold_start(crate::hold::Kind::Clips);
                }
            }
            // An instrument track takes no audio clips (§6c).
            None if !crate::track_links::fits(&s.session, source_for(s, track), track) => {
                s.message = Some(crate::track_links::NOT_FOR_AUDIO.into());
            }
            None => {
                // FL's name for placing the current source's clip (spec: ui/settings-choices.md "Undo history").
                arr_begin(s, "Arranger fill paint clip");
                s.playlist.sel.clear();
                if tool == PlTool::Paint {
                    s.playlist.paint_placed.clear();
                    paint_at(s, &g, x, y, alt);
                    app.drag = Some(Drag::Pl(PlDrag::Paint { last: (x, y) }));
                } else if let Some(i) = place_at(s, &g, x, y, alt) {
                    let c = clips(&s.session)[i];
                    app.drag = Some(Drag::Pl(PlDrag::Move {
                        x0: x,
                        y0: y,
                        anchor_tick: g.tick_at64(x),
                        orig: vec![(i, c)],
                        fresh: true,
                    }));
                }
            }
            Some(i) => {
                // Stretch mode: a resize also changes the clip's channel (its stretch), which the whole playlist's
                // snapshot holds.
                if s.playlist.stretch {
                    snapshot(&mut s.session);
                } else {
                    arr_begin(s, ARRANGER_EDIT);
                }
                let c = clips(&s.session)[i];
                // Clicking a clip makes its source current (§3).
                s.playlist.source = Some(c.source);
                if let ClipSource::Pattern(n) = c.source {
                    s.set_pattern(n);
                }
                s.playlist.picker = source_kind(&s.session, c.source);
                // The clicked clip is the brush the next clips of its source copy (issue #381).
                set_brush(s, c);
                // Grouped clips go along (§3a); clicking one selects its whole group.
                let grouped = clips(&s.session)[i].group() != 0;
                let mut group = with_groups(
                    &s.session,
                    if s.playlist.sel.contains(&i) {
                        s.playlist.sel.clone()
                    } else {
                        vec![i]
                    },
                );
                if !s.playlist.sel.contains(&i) {
                    s.playlist.sel = if grouped { group.clone() } else { Vec::new() };
                }
                // The clicked clip first.
                group.retain(|&j| j != i);
                group.insert(0, i);
                let r = g.clip_rect(&c);
                // When zoomed out on a multi-clip selection of narrow clips, prefer moving the selection
                // over accidentally hitting a 2px resize edge.
                let e = if s.playlist.sel.len() >= 2 && s.playlist.sel.contains(&i) && r.w < 32.0 {
                    0
                } else {
                    edge(r, x)
                };
                if app.shift && e == 0 {
                    // Shift+drag copies: the copies move, the originals stay.
                    let arr = arr_mut(&mut s.session);
                    let first = arr.clips.len();
                    let copies: Vec<Clip> = group
                        .iter()
                        .filter_map(|&j| arr.clips.get(j).copied())
                        .collect();
                    for mut cp in copies {
                        cp.set_id(0);
                        arr.clips.push(cp);
                    }
                    group = (first..arr.clips.len()).collect();
                    regroup_copies(&mut s.session, first);
                    s.session.dirty = true;
                }
                let orig: Vec<(usize, Clip)> = group
                    .iter()
                    .filter_map(|&j| clips(&s.session).get(j).map(|c| (j, *c)))
                    .collect();
                s.playlist.stretch_prepared = false;
                s.playlist.stretch_base = if s.playlist.stretch && e != 0 {
                    orig.iter()
                        .filter_map(|(_, c)| match c.source {
                            ClipSource::Channel(ch)
                                if source_kind(&s.session, c.source) == PickKind::Audio =>
                            {
                                // The whole sample's length in beats as the clip shows it (unknown until its waveform is
                                // in): its stretched length, and the channel's pitch where that applies (OS: the clip then
                                // stays under the mouse).
                                let x = channel_of(&s.session, ch)?;
                                let secs = sample_secs(&s.session, x);
                                let k = to_src(&s.session, c.source, 1.0);
                                (secs > 0.0 && k > 0.0)
                                    .then(|| (ch, secs * 1000.0 / k / f64::from(ppq(&s.session))))
                            }
                            _ => None,
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                app.drag = Some(Drag::Pl(match e {
                    -1 => PlDrag::ResizeL { x0: x, orig },
                    1 => PlDrag::ResizeR { x0: x, orig },
                    _ => PlDrag::Move {
                        x0: x,
                        y0: y,
                        anchor_tick: g.tick_at64(x),
                        orig,
                        fresh: app.shift,
                    },
                }));
                // Held without a move, the clips are cloned (Click-and-hold & special gesture functions).
                if e == 0 && !app.shift {
                    app.hold_start(crate::hold::Kind::Clips);
                }
            }
        },
    }
    app.invalidate();
}

/// Round a tick to the nearest snap line (Slice tool).
pub(super) fn snap_round(s: &State, g: &PGeom, tick: f32, alt: bool) -> u32 {
    snap_place(s, g, tick, alt)
}

/// Whether the pointer segment crosses a clip. The endpoints are in screen coordinates.
fn crosses(r: Rect, a: (f32, f32), b: (f32, f32)) -> bool {
    let (mut enter, mut leave) = (0.0_f32, 1.0_f32);
    for (start, delta, lo, hi) in [
        (a.0, b.0 - a.0, r.x, r.right()),
        (a.1, b.1 - a.1, r.y, r.bottom()),
    ] {
        if delta.abs() < f32::EPSILON {
            if start < lo || start > hi {
                return false;
            }
        } else {
            let (u, v) = ((lo - start) / delta, (hi - start) / delta);
            enter = enter.max(u.min(v));
            leave = leave.min(u.max(v));
            if enter > leave {
                return false;
            }
        }
    }
    true
}

/// Erase the top clip on press, or all clips crossed during a drag, even between mouse events.
pub(super) fn erase_to(app: &mut App, grid: Rect, from: (f32, f32)) {
    let to = app.mouse;
    let g = PGeom::new(&app.state, grid);
    let idx: Vec<usize> = if from == to {
        clip_at(&app.state.session, &g, to.0, to.1)
            .into_iter()
            .collect()
    } else {
        clips(&app.state.session)
            .iter()
            .enumerate()
            .filter(|(_, c)| crosses(g.clip_rect(c), from, to))
            .map(|(i, _)| i)
            .collect()
    };
    if !idx.is_empty() {
        delete(&mut app.state, idx);
        app.invalidate();
    }
}

pub(super) fn erase_at(app: &mut App, grid: Rect) {
    erase_to(app, grid, app.mouse);
}

pub(super) fn mute_at(app: &mut App, grid: Rect, on: bool) {
    let (x, y) = app.mouse;
    let g = PGeom::new(&app.state, grid);
    if let Some(i) = clip_at(&app.state.session, &g, x, y) {
        let s = &mut app.state;
        if let Some(c) = arr_mut(&mut s.session).clips.get_mut(i)
            && c.muted != on
        {
            c.muted = on;
            s.session.dirty = true;
            app.invalidate();
        }
    }
}

/// Zoom tool / Ctrl+right-drag: zoom the time axis to the dragged box (a click zooms in 2x).
pub(super) fn zoom_to(app: &mut App, grid: Rect, x0: f32, y0: f32) {
    let (x1, y1) = app.mouse;
    let s = &mut app.state;
    let g = PGeom::new(s, grid);
    s.playlist.zoom_back = Some((s.playlist_bar_w, s.playlist_scroll.0, s.playlist_scroll.1));
    let bar = (g.ppq * 4) as f32;
    if (x1 - x0).abs() < 4.0 {
        let t = g.tick_at(x1);
        s.playlist_bar_w = (s.playlist_bar_w * 2.0).min(super::MAX_BAR_W);
        s.playlist_scroll.0 = (t / bar * s.playlist_bar_w - (x1 - grid.x)).max(0.0);
    } else {
        let (t0, t1) = (
            g.tick_at(x0.min(x1)).max(0.0),
            g.tick_at(x0.max(x1)).max(0.0),
        );
        s.playlist_bar_w =
            (grid.w / ((t1 - t0).max(1.0) / bar)).clamp(super::MIN_BAR_W, super::MAX_BAR_W);
        s.playlist_scroll.0 = t0 / bar * s.playlist_bar_w;
        s.playlist_scroll.1 = (s.playlist_scroll.1 + y0.min(y1) - grid.y).max(0.0);
    }
}

/// Zoom tool right-click: the default zoom <-> the last zoom.
pub(super) fn zoom_toggle(app: &mut App) {
    let s = &mut app.state;
    let normal = crate::views::playlist::BAR_W;
    if (s.playlist_bar_w - normal).abs() > 0.01 {
        s.playlist.zoom_back = Some((s.playlist_bar_w, s.playlist_scroll.0, s.playlist_scroll.1));
        s.playlist_bar_w = normal;
        s.playlist_scroll.0 = 0.0;
    } else if let Some((z, sx, sy)) = s.playlist.zoom_back {
        s.playlist.zoom_back = Some((s.playlist_bar_w, s.playlist_scroll.0, s.playlist_scroll.1));
        s.playlist_bar_w = z;
        s.playlist_scroll = (sx, sy);
    }
    app.invalidate();
}

/// Zoom so the clips `idx` (or all) fill the view (Shift+Z, "Zoom on selection").
pub fn zoom_on(s: &mut State, grid: (f32, f32), idx: &[usize]) {
    let cs: Vec<Clip> = idx
        .iter()
        .filter_map(|&i| clips(&s.session).get(i).copied())
        .collect();
    let (Some(a), Some(b)) = (
        cs.iter().map(|c| c.position).min(),
        cs.iter().map(|c| c.end()).max(),
    ) else {
        return;
    };
    let bar = ref_bar(&s.session) as f32;
    let span = ((b - a) as f32 / bar).max(1.0);
    s.playlist_bar_w = (grid.0 / span).clamp(super::MIN_BAR_W, super::MAX_BAR_W);
    s.playlist_scroll.0 = a as f32 / bar * s.playlist_bar_w;
    let top = cs.iter().map(|c| c.track).min().unwrap_or(0);
    // The selected tracks fill the view's height, on FL's 2 px height steps (§5; FL measured only at the maximum).
    let n = f32::from(cs.iter().map(|c| c.track).max().unwrap_or(0) - top + 1);
    let fit = ROW_MIN + ((grid.1 / n - ROW_MIN) / 2.0).floor() * 2.0;
    s.playlist.row_h = fit.clamp(ROW_MIN, ROW_MAX);
    s.playlist_scroll.1 = Rows::new(s).top(top);
}

pub(super) fn cmd_is_clone(c: &Cmd) -> bool {
    matches!(c, Cmd::ArrClone)
}

/// Shows arrangement number `n` (event 100, spec: flp/events/playlist.md): selection and undo belong to the one
/// left; a playing song continues with the new one.
pub fn show_arrangement(s: &mut State, n: u16) {
    let changed = s.session.project.current_arrangement != Some(n);
    crate::edit::playlist::show_arrangement_in(&mut s.session, n);
    s.playlist.sel.clear();
    s.playlist.hover_clip = None;
    s.playlist.hover_handle = None;
    if changed {
        s.motion.borrow_mut().ripples_over();
    }
    crate::history::forget_playlist(&mut s.session);
    s.session.dirty = true;
}

/// The arrangement menu of the playlist title (§12, as FL 26 shows it): the arrangements (the current one ticked),
/// then Clone, Rename, Delete, Merge with, Add one.
pub fn arrangement_menu(s: &State, x: f32, y: f32) -> Popup {
    let cur = s.session.project.arrangement().map(|a| a.number);
    let mut items = vec![PItem::head("Arrangements")];
    for a in &s.session.project.arrangements {
        let name = a.name.clone().unwrap_or_else(|| "Arrangement".into());
        items.push(
            PItem::new(name, Cmd::ArrSelect(a.number)).mark(Mark::Radio(Some(a.number) == cur)),
        );
    }
    let others: Vec<PItem> = s
        .session
        .project
        .arrangements
        .iter()
        .filter(|a| Some(a.number) != cur)
        .map(|a| {
            PItem::new(
                a.name.clone().unwrap_or_else(|| "Arrangement".into()),
                Cmd::ArrMerge(a.number),
            )
        })
        .collect();
    items.push(PItem::head("Current Arrangement"));
    items.push(PItem::new("Clone...", Cmd::ArrClone));
    items.push(PItem::new("Rename...", Cmd::ArrRename));
    let delete = PItem::new("Delete", Cmd::ArrDelete);
    items.push(if s.session.project.arrangements.len() > 1 {
        delete
    } else {
        delete.off()
    });
    items.push(if others.is_empty() {
        PItem::new("Merge with...", Cmd::Nothing).off()
    } else {
        PItem::sub("Merge with...", others)
    });
    items.push(PItem::sep());
    items.push(PItem::new("Add one...", Cmd::ArrAdd));
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}
