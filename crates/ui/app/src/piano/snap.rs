// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The piano roll's snap (the toolbar's magnet button): the Snap menu and Stock note lengths, and where notes, the
//! play-start marker, time selections and event-panel points land.
// spec: ui/piano-snap.md

use crate::app::State;
use crate::piano::{self, Geom};
use crate::piano_tools::NCmd;
use crate::playlist::{Cmd, Mark, PItem, Popup, Snap};
use crate::snap::EditorSnap;

/// Events and Markers catch a target this close (§3).
const CATCH_PX: f32 = 5.0;

/// Adaptive snap follows the same zoom-dependent intervals as the Playlist, down to the MIDI tick.
pub fn line_unit(ppq: u32, px_per_beat: f32) -> u32 {
    let ppq = ppq.max(1);
    adaptive(
        ppq,
        ppq.saturating_mul(4),
        f64::from(px_per_beat) / f64::from(ppq),
    )
}

fn adaptive(beat: u32, bar: u32, ppt: f64) -> u32 {
    let beat = beat.max(1);
    let mut unit = [beat / 4, beat / 2, beat]
        .into_iter()
        .find(|&u| u > 0 && f64::from(u) * ppt >= 10.0)
        .unwrap_or(bar.max(1));
    while unit > 1 && f64::from(unit) * ppt > 24.0 {
        unit = (unit / 2).max(1);
    }
    unit
}

/// A setting's unit in ticks at a zoom, Main read as `global` (§3); None for (none), Events and Markers.
pub fn unit_of(snap: EditorSnap, global: Snap, ppq: u32, px_per_beat: f32) -> Option<u32> {
    match snap.grid(global)? {
        Snap::None => None,
        Snap::Line | Snap::Cell => Some(line_unit(ppq, px_per_beat)),
        sn => Some(sn.ticks(ppq, 0.0)),
    }
}

fn ppq(s: &State) -> u32 {
    u32::from(s.session.project.ppq.max(4))
}

/// The current setting's unit at the piano roll's zoom.
pub fn unit(s: &State) -> Option<u32> {
    let g = Geom::new(s, ui::Rect::default());
    interval(s, &g, 0).map(|u| u.round().max(1.0) as u32)
}

/// The active interval in the current signature bar. Piano notes have whole-tick positions.
pub fn interval(s: &State, g: &Geom, tick: u32) -> Option<f64> {
    let snap = s.piano.snap.grid(s.global_snap.now)?;
    if snap == Snap::None {
        return None;
    }
    let (start, end, beat) = g.bar_at(tick);
    if matches!(snap, Snap::Line | Snap::Cell) {
        return Some(f64::from(adaptive(beat, end - start, f64::from(g.ppt))));
    }
    Some(crate::playlist::grid_interval(snap, beat, end - start, f64::from(g.ppt)).max(1.0))
}

fn grid_position(s: &State, g: &Geom, tick: f32, floor: bool) -> u32 {
    let t = tick.max(0.0);
    let (start, end, _) = g.bar_at(t as u32);
    let Some(unit) = interval(s, g, start) else {
        return if floor {
            t.floor() as u32
        } else {
            t.round() as u32
        };
    };
    let n = (f64::from(t) - f64::from(start)).max(0.0) / unit;
    let cell = floor || s.piano.snap.grid(s.global_snap.now) == Some(Snap::Cell);
    // Fixed subdivisions can fall between MIDI ticks. Match the rounded line shown on screen.
    let n = if cell {
        ((f64::from(t.floor()) - f64::from(start) + 0.5).max(0.0) / unit).floor()
    } else {
        n.round()
    };
    let at = (f64::from(start) + n * unit).round().min(f64::from(end));
    if !cell && f64::from(end) - f64::from(t) < (at - f64::from(t)).abs() {
        end
    } else {
        at as u32
    }
}

/// Minimum logical pixel spacing between visual bar, beat, and subdivision lines.
const MIN_BAR_PX: f64 = 14.0;
const MIN_BEAT_PX: f64 = 16.0;
const MIN_DIV_PX: f64 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GridLine {
    Bar,
    Beat,
    Division,
}

fn bar_stride(g: &Geom) -> u32 {
    let bar_px = f64::from(g.bar.max(1)) * f64::from(g.ppt);
    let mut stride = 1u32;
    while bar_px * f64::from(stride) < MIN_BAR_PX {
        let next = stride.saturating_mul(2);
        if next == stride {
            break;
        }
        stride = next;
    }
    stride
}

fn show_beats(g: &Geom, beat: u32, stride: u32) -> bool {
    stride == 1 && f64::from(beat) * f64::from(g.ppt) >= MIN_BEAT_PX
}

/// Visual subdivision spacing in ticks for a bar, coarsened by powers of two until at least
/// `MIN_DIV_PX` apart. Returns `None` when subdivisions would be denser than `MIN_DIV_PX` or do
/// not evenly divide the beat.
fn division_step(unit: f64, beat: u32, ppt: f64) -> Option<f64> {
    if unit <= 0.0 || ppt <= 0.0 {
        return None;
    }
    let beat_f = f64::from(beat.max(1));
    let mut step = unit;
    while step * ppt < MIN_DIV_PX {
        step *= 2.0;
        if step >= beat_f - 1e-6 {
            return None;
        }
    }
    if step >= beat_f - 1e-6 {
        return None;
    }
    let ratio = beat_f / step;
    ((ratio - ratio.round()).abs() < 1e-4).then_some(step)
}

/// FL Studio 4-bar phrase shading intervals `[start, end)` overlapping `[left, right]`
/// (bars 1–4 normal, 5–8 subtly darker, 9–12 normal, scaling up when zoomed far out).
pub fn checker_spans(g: &Geom, left: f32, right: f32) -> Vec<(u32, u32)> {
    let lo = g.tick_at(left - 1.0).max(0.0) as u32;
    let hi = g.tick_at(right).max(0.0).ceil() as u32;
    let mut at = g.bar_at(lo).0;
    let group = bar_stride(g).max(4);
    let mut out = Vec::new();
    while at <= hi {
        let (_, end, _) = g.bar_at(at);
        let idx = g.bar_index(at);
        if (idx / group) % 2 == 1 && end > lo {
            out.push((at, end));
        }
        if end <= at {
            break;
        }
        at = end;
    }
    out
}

/// Whether `tick` falls inside an alternating 4-bar shaded phrase column.
pub fn is_alt_tick(g: &Geom, tick: u32) -> bool {
    let (at, _, _) = g.bar_at(tick);
    let group = bar_stride(g).max(4);
    (g.bar_index(at) / group) % 2 == 1
}

/// Visible grid lines, using the same bar-local intervals as note placement.
/// Lines that would overcrowd at the current zoom are coarsened or hidden cleanly.
pub fn lines(s: &State, g: &Geom, left: f32, right: f32, _scale: f32) -> Vec<(u32, GridLine)> {
    let lo = g.tick_at(left - 1.0).max(0.0) as u32;
    let hi = g.tick_at(right).max(0.0).ceil() as u32;
    let mut at = g.bar_at(lo).0;
    let stride = bar_stride(g);
    let mut out = Vec::new();
    while at <= hi {
        let (_, end, beat) = g.bar_at(at);
        let idx = g.bar_index(at);
        if idx.is_multiple_of(stride) && at >= lo {
            out.push((at, GridLine::Bar));
        }
        if show_beats(g, beat, stride) {
            let mut b = at.saturating_add(beat);
            while b < end && b <= hi {
                if b >= lo {
                    out.push((b, GridLine::Beat));
                }
                b = b.saturating_add(beat);
            }
            if let Some(step) =
                interval(s, g, at).and_then(|u| division_step(u, beat, f64::from(g.ppt)))
            {
                let first = ((f64::from(lo.saturating_sub(at)) / step).ceil() * step).max(step);
                let mut rel = first;
                while f64::from(at) + rel < f64::from(end)
                    && f64::from(at) + rel <= f64::from(hi) + 0.5
                {
                    let tick = (f64::from(at) + rel).round() as u32;
                    if tick > at && tick >= lo && !(tick - at).is_multiple_of(beat) {
                        out.push((tick, GridLine::Division));
                    }
                    let next = rel + step;
                    if next <= rel {
                        break;
                    }
                    rel = next;
                }
            }
        }
        if end <= at {
            break;
        }
        at = end;
    }
    out
}

/// What Events and Markers catch (§3): the starts and ends of the pattern's notes (the other channels' too while
/// ghost channels show), or its time markers. `skip`: notes being dragged.
fn targets(s: &State, skip: &[usize]) -> Vec<u32> {
    match s.piano.snap {
        EditorSnap::Events => {
            let ch = piano::channel(s);
            piano::notes(&s.session)
                .iter()
                .enumerate()
                .filter(|&(i, n)| !skip.contains(&i) && (s.piano.ghosts || Some(n.channel) == ch))
                .flat_map(|(_, n)| [n.position, n.position + piano::shown_len(&s.session, n)])
                .collect()
        }
        EditorSnap::Markers => s
            .session
            .project
            .pattern(s.pattern())
            .map_or(Vec::new(), |p| {
                p.markers.iter().map(|m| m.position).collect()
            }),
        _ => Vec::new(),
    }
}

/// The target nearest `tick` within 5 px.
fn catch(targets: &[u32], tick: f32, ppt: f32) -> Option<u32> {
    targets
        .iter()
        .map(|&t| (t, (t as f32 - tick).abs() * ppt))
        .filter(|&(_, px)| px <= CATCH_PX)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(t, _)| t)
}

/// Where a click at `tick` lands (§5): the nearest unit (Cell: the start of the unit it is in), the tick under the
/// pointer without a unit, a note edge or marker within 5 px for Events and Markers. Alt: no snapping.
pub fn place(s: &State, g: &Geom, tick: f32, alt: bool) -> u32 {
    let t = tick.max(0.0);
    if alt {
        return t.round() as u32;
    }
    if let Some(c) = catch(&targets(s, &[]), t, g.ppt) {
        return c;
    }
    grid_position(s, g, t, false)
}

/// A move's or resize's distance (§5, §8): rounded to the unit, whole ticks without one; for Events and Markers
/// the dragged edge (at `from`) goes to a target within 5 px. Alt: no snapping. `skip`: the dragged notes.
pub fn delta(s: &State, g: &Geom, from: u32, dt: f32, alt: bool, skip: &[usize]) -> i64 {
    if dt == 0.0 {
        return 0;
    }
    if alt {
        return dt.round() as i64;
    }
    if let Some(c) = catch(&targets(s, skip), from as f32 + dt, g.ppt) {
        return i64::from(c) - i64::from(from);
    }
    i64::from(grid_position(s, g, from as f32 + dt, false)) - i64::from(from)
}

/// The start of the unit `tick` is in (the tick itself without a unit): the event panel's channel lanes set a
/// point in every unit the pointer crosses (§8).
pub fn cell(s: &State, tick: f32) -> u32 {
    let g = Geom::new(s, ui::Rect::default());
    grid_position(s, &g, tick, true)
}

/// The Snap menu (§2). The caller opens it 11 px left of and below the button's centre (§1).
pub fn snap_menu(s: &State, x: f32, y: f32) -> Popup {
    let now = s.piano.snap;
    let radio = |p: EditorSnap| {
        PItem::new(p.label(), Cmd::Piano(NCmd::Snap(p))).mark(Mark::Radio(now == p))
    };
    let mut items = vec![
        radio(EditorSnap::Main),
        PItem::sep(),
        radio(EditorSnap::Grid(Snap::Line)),
        radio(EditorSnap::Grid(Snap::Cell)),
        PItem::sep(),
    ];
    items.extend(
        Snap::MENU
            .iter()
            .filter(|sn| !matches!(sn, Snap::Line | Snap::Cell))
            .map(|&sn| radio(EditorSnap::Grid(sn))),
    );
    items.extend([
        PItem::sep(),
        radio(EditorSnap::Events),
        radio(EditorSnap::Markers),
    ]);
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// The right-click menu (§7): the length of the next notes drawn.
pub fn lengths_menu(x: f32, y: f32) -> Popup {
    let mut items = vec![PItem::head("Stock note lengths")];
    items.extend(
        Snap::MENU
            .iter()
            .filter(|sn| !matches!(sn, Snap::Line | Snap::Cell | Snap::None))
            .map(|&sn| PItem::new(sn.label(), Cmd::Piano(NCmd::StockLength(sn)))),
    );
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Pick a Snap menu entry (kept in the user folder, §8).
pub fn set(s: &mut State, p: EditorSnap) -> String {
    s.piano.snap = p;
    crate::snap::save(s);
    format!("Piano roll snap: {}", p.label())
}

/// Pick a stock note length: the next notes drawn get it, the snap is unchanged (§7).
pub fn set_length(s: &mut State, sn: Snap) -> String {
    s.piano.last_len = sn.ticks(ppq(s), 0.0);
    format!("New notes: {}", sn.label())
}

/// The button's hint (§8).
pub fn hint(s: &State) -> String {
    format!(
        "Snap to grid: {} (right-click: stock note lengths)",
        s.piano.snap.label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::TimeMarker;

    #[test]
    fn line_follows_the_zoom() {
        // Subdivisions refine beyond a step as zoom increases.
        assert_eq!(line_unit(96, 768.0), 3);
        assert_eq!(line_unit(96, 1600.0), 1);
        assert_eq!(line_unit(96, 747.8), 3);
        assert_eq!(line_unit(96, 96.0), 24);
        assert_eq!(line_unit(96, 40.0), 24);
        assert_eq!(line_unit(96, 39.0), 48);
        assert_eq!(line_unit(96, 20.0), 48);
        assert_eq!(line_unit(96, 19.0), 96);
        assert_eq!(line_unit(96, 10.0), 96);
        assert_eq!(line_unit(96, 6.0), 384);
        // The fixed units at PPQ 96 and the settings without one.
        let u = |p: EditorSnap| unit_of(p, Snap::Line, 96, 96.0);
        assert_eq!(u(EditorSnap::Main), Some(24));
        assert_eq!(u(EditorSnap::Grid(Snap::Cell)), Some(24));
        assert_eq!(u(EditorSnap::Grid(Snap::SixthStep)), Some(4));
        assert_eq!(u(EditorSnap::Grid(Snap::ThirdStep)), Some(8));
        assert_eq!(u(EditorSnap::Grid(Snap::ThirdBeat)), Some(32));
        assert_eq!(u(EditorSnap::Grid(Snap::Bar)), Some(384));
        assert_eq!(u(EditorSnap::Grid(Snap::None)), None);
        assert_eq!(u(EditorSnap::Events), None);
        assert_eq!(u(EditorSnap::Markers), None);
        // Main reads the global snap with the piano roll's rules.
        assert_eq!(unit_of(EditorSnap::Main, Snap::Beat, 96, 96.0), Some(96));
        assert_eq!(unit_of(EditorSnap::Main, Snap::Cell, 96, 20.0), Some(48));
        assert_eq!(unit_of(EditorSnap::Main, Snap::None, 96, 96.0), None);
    }

    #[test]
    fn placement_and_grid_follow_signature_zoom_and_fixed_settings() {
        let mut app = crate::app::App::new(None);
        let s = &mut app.state;
        s.session.project.project_mut_for_test().ppq = 96;
        let sig = |at, numerator, denominator| TimeMarker {
            kind: TimeMarker::SIGNATURE,
            numerator,
            denominator,
            ..TimeMarker::new(at, "")
        };
        piano::pattern_mut(&mut s.session).markers = vec![sig(0, 3, 8), sig(192, 5, 4)];
        s.piano.snap = EditorSnap::Grid(Snap::HalfBeat);
        s.piano.px_per_beat = 96.0;
        let rect = ui::Rect::new(0.0, 0.0, 1000.0, 400.0);
        let g = Geom::new(s, rect);
        assert_eq!(g.bar_at(0), (0, 144, 48));
        assert_eq!(g.bar_at(160), (144, 192, 48));
        assert_eq!(g.bar_at(192), (192, 672, 96));
        assert_eq!(interval(s, &g, 0), Some(24.0));
        assert_eq!(interval(s, &g, 192), Some(48.0));
        let grid = lines(s, &g, rect.x, rect.right(), 1.0);
        assert!(grid.contains(&(0, GridLine::Bar)));
        assert!(grid.contains(&(24, GridLine::Division)));
        assert!(grid.contains(&(48, GridLine::Beat)));
        assert!(grid.contains(&(144, GridLine::Bar)));
        assert!(grid.contains(&(192, GridLine::Bar)));
        for &(tick, _) in &grid {
            assert_eq!(
                place(s, &g, tick as f32, false),
                tick,
                "visible snap line at {tick}"
            );
        }
        assert_eq!(place(s, &g, 35.0, false), 24);
        assert_eq!(place(s, &g, 35.0, true), 35);
        assert_eq!(delta(s, &g, 7, 18.0, false, &[]), 17);
        assert_eq!(delta(s, &g, 7, 18.0, true, &[]), 18);

        for bpm in [60.0, 120.0, 220.0] {
            s.session.project.project_mut_for_test().tempo = Some(bpm);
            for zoom in [6.0, 24.0, 96.0, 384.0, 1600.0] {
                s.piano.px_per_beat = zoom;
                let g = Geom::new(s, rect);
                s.piano.snap = EditorSnap::Grid(Snap::HalfBeat);
                assert_eq!(
                    interval(s, &g, 0),
                    Some(24.0),
                    "fixed at {bpm} BPM, {zoom} px"
                );
                s.piano.snap = EditorSnap::Grid(Snap::Line);
                let adaptive = interval(s, &g, 0).unwrap();
                assert!((1.0..=144.0).contains(&adaptive));
                assert_eq!(place(s, &g, 35.0, true), 35);
            }
        }
        s.piano.snap = EditorSnap::Grid(Snap::None);
        let g = Geom::new(s, rect);
        assert_eq!(place(s, &g, 35.0, false), 35);
    }

    #[test]
    fn drag_selection_and_resize_leave_ghosts_untouched_and_undo() {
        let mut app = crate::app::App::new(None);
        app.state.z = vec![crate::app::Win::PianoRoll];
        app.state.selected_channel = 0;
        app.state.piano.snap = EditorSnap::Grid(Snap::Step);
        let ch = piano::channel(&app.state).unwrap();
        let other = app
            .state
            .session
            .project
            .channels
            .iter()
            .find(|c| c.index != ch)
            .unwrap()
            .index;
        let first = model::Note {
            length: 24,
            key: 60,
            ..model::Note::step(ch, 24)
        };
        let second = model::Note {
            length: 12,
            key: 64,
            ..model::Note::step(ch, 72)
        };
        let ghost = model::Note {
            length: 24,
            key: 67,
            ..model::Note::step(other, 96)
        };
        piano::pattern_mut(&mut app.state.session).notes = vec![first, second, ghost];
        app.state.piano.select(app.state.pattern(), ch, vec![0, 1]);
        let mut canvas = ui::Canvas::new(1920, 1080, 1.0).expect("canvas");
        app.paint(&mut canvas, None);
        let g = app.piano_geom().expect("piano grid");
        let x = g.x_of(24.0);
        let y = g.y_of(60) + 4.0;
        app.state.piano.held = Some(60);
        piano::snapshot(&mut app.state.session);
        app.mouse = (x + 18.0 * g.ppt, y);
        app.drag_notes(x, y, &[(0, first), (1, second)], None);
        let notes = piano::notes(&app.state.session);
        assert_eq!(
            (notes[0].position, notes[1].position, notes[2]),
            (48, 96, ghost)
        );
        assert_eq!(
            app.state.piano.selection(app.state.pattern(), Some(ch)),
            [0, 1]
        );
        piano::finish_edit(&mut app.state);
        assert!(crate::history_ui::undo(&mut app.state).is_some());
        assert_eq!(piano::notes(&app.state.session), [first, second, ghost]);
        assert!(crate::history_ui::redo(&mut app.state).is_some());
        assert_eq!(piano::notes(&app.state.session)[0].position, 48);
        assert!(crate::history_ui::undo(&mut app.state).is_some());

        piano::snapshot(&mut app.state.session);
        app.mouse = (x - 36.0 * g.ppt, y);
        app.drag_notes(
            x,
            y,
            &[(0, first), (1, second)],
            Some(crate::piano::NoteEdge::Right),
        );
        let notes = piano::notes(&app.state.session);
        assert_eq!((notes[0].length, notes[1].length, notes[2]), (13, 1, ghost));
        assert!(crate::history_ui::undo(&mut app.state).is_some());
        assert_eq!(piano::notes(&app.state.session), [first, second, ghost]);
    }

    #[test]
    fn zoom_changes_snap_without_moving_notes() {
        let mut app = crate::app::App::new(None);
        let s = &mut app.state;
        let ch = piano::channel(s).unwrap();
        let note = model::Note {
            length: 37,
            key: 60,
            ..model::Note::step(ch, 53)
        };
        piano::pattern_mut(&mut s.session).notes = vec![note];
        s.piano.snap = EditorSnap::Grid(Snap::Line);
        s.piano.scroll_x = 20.0;
        let rect = ui::Rect::new(100.0, 0.0, 800.0, 400.0);
        let g = Geom::new(s, rect);
        let pointer = 400.0;
        let anchor = g.tick_at(pointer);
        let old_interval = interval(s, &g, 0).unwrap();
        piano::zoom_time(s, &g, pointer, 96.0, 10.0);
        let zoomed = Geom::new(s, rect);
        assert!((zoomed.tick_at(pointer) - anchor).abs() < 0.01);
        assert!(interval(s, &zoomed, 0).unwrap() < old_interval);
        assert_eq!(piano::notes(&s.session), [note]);
    }

    #[test]
    fn menus_match_the_spec() {
        let app = crate::app::App::new(None);
        let s = &app.state;
        let labels = |p: &Popup| {
            p.items
                .iter()
                .map(|i| {
                    if i.sep {
                        "-".to_string()
                    } else {
                        i.label.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(",")
        };
        assert_eq!(
            labels(&snap_menu(s, 0.0, 0.0)),
            "Main,-,Line,Cell,-,(none),1/6 step,1/4 step,1/3 step,1/2 step,Step,1/6 beat,1/4 beat,1/3 beat,1/2 beat,Beat,Bar,-,Events,Markers"
        );
        let l = labels(&lengths_menu(0.0, 0.0));
        assert_eq!(
            l,
            "Stock note lengths,1/6 step,1/4 step,1/3 step,1/2 step,Step,1/6 beat,1/4 beat,1/3 beat,1/2 beat,Beat,Bar"
        );
    }

    #[test]
    fn grid_lines_and_checker_adapt_to_zoom_without_overcrowding() {
        let mut app = crate::app::App::new(None);
        let s = &mut app.state;
        s.session.project.project_mut_for_test().ppq = 96;
        let ch = piano::channel(s).unwrap();
        let placed = [
            model::Note {
                length: 37,
                key: 60,
                ..model::Note::step(ch, 53)
            },
            model::Note {
                length: 71,
                key: 64,
                ..model::Note::step(ch, 199)
            },
        ];
        piano::pattern_mut(&mut s.session).notes = placed.to_vec();
        let rect = ui::Rect::new(0.0, 0.0, 1200.0, 400.0);

        for snap in [
            Snap::Line,
            Snap::Step,
            Snap::SixthStep,
            Snap::QuarterStep,
            Snap::ThirdBeat,
            Snap::HalfBeat,
        ] {
            s.piano.snap = EditorSnap::Grid(snap);
            for zoom in [6.0, 12.0, 16.0, 24.0, 48.0, 96.0, 192.0, 384.0, 768.0] {
                s.piano.px_per_beat = zoom;
                let g = Geom::new(s, rect);
                let out = lines(s, &g, rect.x, rect.right(), 1.0);
                // Consecutive lines of any kind never crowd below the minimum logical spacing.
                let mut sorted = out.clone();
                sorted.sort_by_key(|&(t, _)| t);
                for w in sorted.windows(2) {
                    let dx = (w[1].0 - w[0].0) as f64 * f64::from(g.ppt);
                    let min_gap = match (w[0].1, w[1].1) {
                        (GridLine::Bar, GridLine::Bar) => MIN_BAR_PX,
                        (GridLine::Beat | GridLine::Bar, GridLine::Beat | GridLine::Bar) => {
                            MIN_BEAT_PX
                        }
                        _ => MIN_DIV_PX,
                    };
                    assert!(
                        dx + 1e-3 >= min_gap,
                        "{snap:?} at zoom {zoom}: lines {:?} and {:?} only {dx:.2}px apart (< {min_gap})",
                        w[0],
                        w[1]
                    );
                }
                if zoom < 16.0 {
                    assert!(
                        out.iter().all(|&(_, k)| k == GridLine::Bar),
                        "{snap:?} at zoom {zoom}: beat/division lines must be hidden"
                    );
                } else {
                    assert!(
                        out.iter().any(|&(_, k)| k == GridLine::Beat),
                        "{snap:?} at zoom {zoom}: beats visible"
                    );
                }
                // Phrase-shading columns stay aligned to 4-bar (or coarser at low zoom) boundaries.
                let spans = checker_spans(&g, rect.x, rect.right());
                for (a, b) in spans {
                    assert_eq!(a % g.bar, 0, "bar-aligned phrase shade start at {zoom}");
                    assert_eq!(b - a, g.bar, "bar-aligned phrase shade width at {zoom}");
                }
                // Zoom never changes internal note positions or lengths.
                assert_eq!(piano::notes(&s.session), &placed);
            }
        }
    }
}
