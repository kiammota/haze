// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The event editor (Edit automation on a control's right-click menu): the current pattern's control points of one
//! control, drawn as its level over time, edited with the mouse, and turned into an automation clip. The editing is
//! here, free of any window; the window is `views/events.rs`.
// spec: ui/event-editor.md

use model::{AutoMode, AutoPoint};

use crate::app::{App, State, Win};
use crate::piano;
use crate::playlist::{Cmd, PItem, Popup};

mod clip;
mod interaction;
#[cfg(test)]
mod tests;
pub use clip::{clip_points, turn_into_clip};

/// The editing tools of the toolbar (§3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    /// Left drag draws the level freehand on the snap; right drag draws a straight line.
    #[default]
    Draw,
    /// Draw, ignoring the snap: an event on every tick.
    Paint,
    /// Left drag deletes the events it passes over.
    Erase,
    /// A drag gives the events under it the levels of a straight line (right drag: a smooth one).
    Interpolate,
    /// Left drag selects a stretch of time.
    Select,
    /// A click zooms in about it, a drag zooms on the stretch dragged over, a right click zooms out.
    Zoom,
}

/// The window's buttons and areas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvAct {
    /// The menu button: Edit's entries (§4).
    Menu,
    Tool(Tool),
    /// The ruler: a drag selects a stretch of time.
    Ruler,
    /// The level graph.
    Graph,
    /// The editor behind the one in front (Edit automation in a window): a click brings it in front.
    Front,
}

/// An entry of the editor's menu (§4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvCmd {
    /// The selection's events to the editor's clipboard; Cut deletes them too.
    Cut,
    Copy,
    /// The clipboard's events at the selection's start (or the pattern's), in place of those they cover.
    Paste,
    SelectAll,
    /// The selection's events, or every event of the control without one.
    Delete,
    /// An event with the control's value as it was when the editor opened, at the selection's start (or the
    /// pattern's).
    InsertValue,
    /// The selection's events copied right after it.
    Duplicate,
    /// Moves the events from the selection's start on later by its length, or pulls those after it back over it.
    InsertSpace,
    DeleteSpace,
    /// The selection moved back or on by its own length.
    SelectPrev,
    SelectNext,
    /// The Relocate events check: Paste inserts, and Cut and Delete close the gap.
    Relocate,
    /// Zoom in or out about the graph's middle, or to the selection.
    ZoomIn,
    ZoomOut,
    ZoomSelection,
    /// Tools ▸ Scale levels and LFO: the piano roll's dialogs on the control's events.
    ScaleLevels,
    Lfo,
    TurnIntoClip,
}

/// The editor's state: which control, the view, the tool and the selection.
#[derive(Debug, Clone, PartialEq)]
pub struct EventsUi {
    pub pos: (f32, f32),
    pub placed: bool,
    /// The control's target word (as automation links and control points name it), its name, and its value
    /// (0..1) when the editor opened.
    pub target: u32,
    pub name: String,
    pub value: f64,
    /// The stored values of levels 0 and 1 (`model::target::point_range`, or the plugin parameter's).
    pub range: (f64, f64),
    pub tool: Tool,
    /// The tick at the graph's left edge; pixels per beat.
    pub scroll: f64,
    pub px_per_beat: f32,
    /// A stretch of time, start and end ticks.
    pub sel: Option<(u32, u32)>,
    /// A right-button line being drawn: its start and its end (tick, level).
    pub line: Option<((u32, f64), (u32, f64))>,
    /// Cut or copied events: (ticks from the selection's start, level), and the selection's length.
    pub clipboard: Option<(Vec<(u32, f64)>, u32)>,
    /// Relocate events (§4): Paste makes room for what it pastes, Cut and Delete pull the later events back.
    pub relocate: bool,
}

impl Default for EventsUi {
    fn default() -> Self {
        EventsUi {
            pos: (0.0, 0.0),
            placed: false,
            target: 0,
            name: String::new(),
            value: 0.0,
            range: (0.0, 1.0),
            tool: Tool::Draw,
            scroll: 0.0,
            px_per_beat: 48.0,
            sel: None,
            line: None,
            clipboard: None,
            relocate: false,
        }
    }
}

/// The editor shows the control `target` named `name` at `value` (0..1); `range`: a plugin parameter's own (min,
/// max), else the target's (`None` when the control takes no control points: the editor does not open).
pub fn open(s: &mut State, target: u32, name: &str, value: f64, range: Option<(f64, f64)>) -> bool {
    open_in(&mut s.events, target, name, value, range)
}

/// [`open`] on editor `e`.
fn open_in(
    e: &mut EventsUi,
    target: u32,
    name: &str,
    value: f64,
    range: Option<(f64, f64)>,
) -> bool {
    use model::target;
    let range = match range {
        Some((min, max)) => (
            f64::from(target::plugin_point_value(min, max, 0.0)),
            f64::from(target::plugin_point_value(min, max, 1.0)),
        ),
        None => match target::point_range(target::decode(target)) {
            Some(r) => r,
            None => return false,
        },
    };
    if e.target != target {
        e.scroll = 0.0;
    }
    e.target = target;
    e.name = name.to_string();
    e.value = value.clamp(0.0, 1.0);
    e.range = range;
    e.sel = None;
    e.line = None;
    true
}

/// Edit automation on a control's menu (`auto`: its target, name and value 0..1; `range`: a plugin parameter's own):
/// it opens the editor on the controls whose events the editor can show, those the engine plays (§1).
pub fn menu_item(auto: Option<&(u32, String, f64)>, range: Option<(f64, f64)>) -> PItem {
    use model::target;
    match auto {
        Some((t, name, v))
            if range.is_some() || target::point_range(target::decode(*t)).is_some() =>
        {
            PItem::new(
                "Edit automation",
                Cmd::EditEvents(*t, name.clone(), *v, range),
            )
        }
        _ => PItem::not_yet("Edit automation"),
    }
}

/// Edit automation in a window (§3a), on the menus that have Edit automation: enabled where Edit automation is.
pub fn window_item(auto: Option<&(u32, String, f64)>, range: Option<(f64, f64)>) -> PItem {
    let mut item = menu_item(auto, range);
    item.label = "Edit automation in a window".into();
    if let Cmd::EditEvents(t, name, v, range) = item.cmd {
        item.cmd = Cmd::EditEventsWindow(t, name, v, range);
    }
    item
}

/// Closes the editor in front (§3a): the one behind it, if any, comes in front and keeps the clipboard; else the
/// window closes.
pub fn close(s: &mut State) {
    match s.events_back.take() {
        Some(mut back) => {
            back.clipboard = s.events.clipboard.take();
            s.events = back;
        }
        None => s.hide(Win::Events),
    }
}

/// The level (0..1) of stored `value` in `range`.
pub fn level(range: (f64, f64), value: i32) -> f64 {
    let (lo, hi) = range;
    if hi == lo {
        0.0
    } else {
        ((f64::from(value) - lo) / (hi - lo)).clamp(0.0, 1.0)
    }
}

/// The stored value of `level` in `range`.
pub fn value(range: (f64, f64), level: f64) -> i32 {
    let (lo, hi) = range;
    (lo + level.clamp(0.0, 1.0) * (hi - lo)).round() as i32
}

/// The control's events in the current pattern: (tick, stored value), in time order.
pub fn points(s: &State) -> Vec<(u32, i32)> {
    points_of(s, s.events.target)
}

/// Control `target`'s events in the current pattern.
pub fn points_of(s: &State, target: u32) -> Vec<(u32, i32)> {
    let kind = target;
    piano::controls(&s.session)
        .iter()
        .filter(|c| c.kind == kind)
        .map(|c| (c.position, c.value))
        .collect()
}

fn set(s: &mut State, tick: u32, level: f64) {
    let v = value(s.events.range, level);
    set_value(s, tick, v);
}

fn set_value(s: &mut State, tick: u32, v: i32) {
    let kind = s.events.target;
    piano::set_control(&mut s.session, (kind >> 16) as u16, kind as u16, tick, v);
}

/// What Copy and Duplicate take without a selection: the pattern's length, or to the last event when that lies later.
fn whole(s: &State) -> (u32, u32) {
    (
        0,
        s.session
            .project
            .pattern_length(s.pattern())
            .max(points(s).last().map_or(0, |p| p.0 + 1))
            .max(1),
    )
}

/// Deletes the control's events from `from` to `to` (both included); returns how many went.
pub fn erase(s: &mut State, from: u32, to: u32) -> usize {
    let kind = s.events.target;
    piano::erase_controls(
        &mut s.session,
        (kind >> 16) as u16,
        kind as u16,
        from.min(to),
        from.max(to),
    )
}

/// Draws from `a` to `b` (tick, level): an event on every multiple of `unit` between them (both ends included) at
/// the level of the straight line through them, the control's other events between them gone. A freehand stroke
/// is a run of these from one mouse position to the next.
pub fn draw(s: &mut State, a: (u32, f64), b: (u32, f64), unit: u32) {
    let ((t0, l0), (t1, l1)) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    let unit = unit.max(1);
    let (first, last) = (t0 / unit * unit, t1 / unit * unit);
    let kind = s.events.target;
    let p = piano::pattern_mut(&mut s.session);
    p.controls
        .retain(|c| !(c.kind == kind && (first..=last).contains(&c.position)));
    let mut t = first;
    while t <= last {
        let level = if t1 == t0 {
            l1
        } else {
            l0 + (l1 - l0) * (f64::from(t.clamp(t0, t1) - t0) / f64::from(t1 - t0))
        };
        set(s, t, level);
        t += unit;
    }
    s.session.dirty = true;
}

/// The Interpolate tool (spec §1): the control's events from `a` to `b` (tick, level) keep their times and take the
/// levels of the straight line between them, or with `smooth` of a half cosine from one to the other. Returns how many
/// there were.
pub fn interpolate(s: &mut State, a: (u32, f64), b: (u32, f64), smooth: bool) -> usize {
    let ((t0, l0), (t1, l1)) = if a.0 <= b.0 { (a, b) } else { (b, a) };
    let under: Vec<u32> = points(s)
        .into_iter()
        .map(|p| p.0)
        .filter(|t| (t0..=t1).contains(t))
        .collect();
    for &t in &under {
        let k = if t1 == t0 {
            1.0
        } else {
            f64::from(t - t0) / f64::from(t1 - t0)
        };
        let k = if smooth {
            (1.0 - (k * std::f64::consts::PI).cos()) / 2.0
        } else {
            k
        };
        set(s, t, l0 + (l1 - l0) * k);
    }
    s.session.dirty = true;
    under.len()
}

/// Edit ▸ Duplicate (Ctrl+B): the selection's events (all of them without one) copied right after it, in place of the
/// control's events there; the copy becomes the selection.
pub fn duplicate(s: &mut State) -> bool {
    let (a, b) = s.events.sel.unwrap_or_else(|| whole(s));
    let len = (b - a).max(1);
    let events: Vec<(u32, i32)> = points(s)
        .into_iter()
        .filter(|p| (a..b).contains(&p.0))
        .collect();
    if events.is_empty() {
        return false;
    }
    erase(s, a + len, a + 2 * len - 1);
    for (t, v) in events {
        set_value(s, t + len, v);
    }
    s.events.sel = Some((a + len, a + 2 * len));
    true
}

/// Edit ▸ Insert space (Ctrl+Ins): the events from the selection's start on move later by its length. Delete space
/// (Ctrl+Del): the selection's events go and the later ones move back by its length. Both need a selection.
pub fn space(s: &mut State, insert: bool) -> bool {
    let Some((a, b)) = s.events.sel.filter(|(a, b)| b > a) else {
        return false;
    };
    let len = b - a;
    let from = if insert { a } else { b };
    let moved: Vec<(u32, i32)> = points(s).into_iter().filter(|p| p.0 >= from).collect();
    erase(s, a, u32::MAX);
    for (t, v) in moved {
        set_value(s, if insert { t + len } else { t - len }, v);
    }
    true
}

/// The control's events from `from` up to `to` give way to `points` (tick, stored value).
pub fn replace(s: &mut State, from: u32, to: u32, points: &[(u32, i32)]) {
    erase(s, from, to.saturating_sub(1).max(from));
    for &(t, v) in points {
        set_value(s, t, v);
    }
    s.session.dirty = true;
}

/// Edit ▸ Select previous (Ctrl+Left) / Select next (Ctrl+Right): the selection moves back or on by its length (the
/// original's manual); back stops at the pattern's start. Returns whether it moved.
pub fn select_step(s: &mut State, next: bool) -> bool {
    let Some((a, b)) = s.events.sel.filter(|(a, b)| b > a) else {
        return false;
    };
    let len = b - a;
    let at = if next { b } else { a.saturating_sub(len) };
    if at == a {
        return false;
    }
    s.events.sel = Some((at, at + len));
    true
}

/// Zoom in or out (`factor` times the pixels a beat) about the graph's middle.
pub fn zoom(s: &mut State, factor: f32) {
    let g = crate::views::events::graph(s);
    zoom_about(s, factor, g.x + g.w / 2.0);
}

/// Zoom in or out about `x`: the tick there stays there.
pub fn zoom_about(s: &mut State, factor: f32, x: f32) {
    let at = crate::views::events::tick_at(s, x);
    s.events.px_per_beat = (s.events.px_per_beat * factor).clamp(ZOOM.0, ZOOM.1);
    let back = crate::views::events::tick_at(s, x) - s.events.scroll;
    s.events.scroll = (at - back).max(0.0);
}

/// The Zoom tool's and the menu's zoom step.
pub const ZOOM_STEP: f32 = 1.5;

/// Zoom ▸ on selection: the selection fills the graph's width.
pub fn zoom_selection(s: &mut State) -> bool {
    let Some((a, b)) = s.events.sel.filter(|(a, b)| b > a) else {
        return false;
    };
    let w = crate::views::events::graph(s).w;
    let ppq = f32::from(s.session.project.ppq.max(4));
    s.events.px_per_beat = (w * ppq / (b - a) as f32).clamp(ZOOM.0, ZOOM.1);
    s.events.scroll = f64::from(a);
    true
}

/// The zoom's limits, pixels a beat.
pub const ZOOM: (f32, f32) = (4.0, 600.0);

/// Edit ▸ Delete: the selection's events, or all of them. With Relocate events on, the later events move back over a
/// selection's place.
pub fn delete(s: &mut State) -> usize {
    if s.events.relocate && s.events.sel.is_some_and(|(a, b)| b > a) {
        let n = points(s)
            .iter()
            .filter(|p| s.events.sel.is_some_and(|(a, b)| (a..b).contains(&p.0)))
            .count();
        space(s, false);
        return n;
    }
    match s.events.sel {
        Some((a, b)) => erase(s, a, b.saturating_sub(1).max(a)),
        None => erase(s, 0, u32::MAX),
    }
}

/// Edit ▸ Select all: the pattern's whole length, or to the last event when that lies later.
pub fn select_all(s: &mut State) {
    let end = s
        .session
        .project
        .pattern_length(s.pattern())
        .max(points(s).last().map_or(0, |p| p.0 + 1));
    s.events.sel = Some((0, end.max(1)));
}

/// Edit ▸ Copy: the selection's events (all of them without one) as levels, from the selection's start.
pub fn copy(s: &mut State) -> bool {
    let range = s.events.range;
    let (a, b) = s.events.sel.unwrap_or_else(|| whole(s));
    let events: Vec<(u32, f64)> = points(s)
        .into_iter()
        .filter(|p| (a..b).contains(&p.0))
        .map(|(t, v)| (t - a, level(range, v)))
        .collect();
    if events.is_empty() {
        return false;
    }
    s.events.clipboard = Some((events, b - a));
    true
}

/// Edit ▸ Paste: the clipboard at the selection's start (the pattern's without one), the control's events in the
/// stretch it covers replaced; the stretch becomes the selection. With Relocate events on, the events from there on
/// move later by its length first, so none is replaced.
pub fn paste(s: &mut State) -> bool {
    let Some((events, len)) = s.events.clipboard.clone() else {
        return false;
    };
    let at = s.events.sel.map_or(0, |(a, _)| a);
    if s.events.relocate {
        s.events.sel = Some((at, at + len.max(1)));
        space(s, true);
    }
    erase(s, at, at + len.max(1) - 1);
    for (t, l) in events {
        set(s, at + t, l);
    }
    s.events.sel = Some((at, at + len.max(1)));
    true
}

/// Edit ▸ Insert current controller value.
pub fn insert_value(s: &mut State) {
    let at = s.events.sel.map_or(0, |(a, _)| a);
    let level = s.events.value;
    set(s, at, level);
}

/// How far (in level) a clip made of the events may stray from them: Turn into automation clip keeps the fewest
/// points that stay this close (a Haze choice; spec §5).
pub const CLIP_TOLERANCE: f64 = 0.01;

/// What a press on the graph or the ruler started.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stroke {
    /// Drawing freehand; the previous mouse position (tick, level).
    Draw((u32, f64)),
    /// Erasing; the previous mouse tick.
    Erase(u32),
    /// Selecting time from the anchor tick.
    Select(u32),
    /// A straight line from where the right button went down (`EventsUi::line`).
    Line,
    /// The Interpolate tool's line (`EventsUi::line`), smooth with the right button: made on release.
    Interpolate(bool),
    /// The Zoom tool's drag from the anchor tick; the selection it hides while the stretch shows.
    Zoom(u32, Option<(u32, u32)>),
}

/// The snap's unit in ticks at the editor's zoom: the global snap (none with Alt held).
pub fn unit(s: &State, alt: bool) -> u32 {
    if alt {
        return 1;
    }
    let ppq = u32::from(s.session.project.ppq.max(4));
    crate::piano_snap::unit_of(
        crate::snap::EditorSnap::Main,
        s.global_snap.now,
        ppq,
        s.events.px_per_beat,
    )
    .unwrap_or(1)
    .max(1)
}

/// `tick` on the snap.
fn snapped(s: &State, tick: f64, alt: bool) -> u32 {
    let u = f64::from(unit(s, alt));
    ((tick.max(0.0) / u).floor() * u) as u32
}

/// The editor's menu (§4).
pub fn menu(s: &State, x: f32, y: f32) -> Popup {
    let any = !points(s).is_empty();
    let turn = PItem::new(
        "Turn into automation clip",
        Cmd::Events(EvCmd::TurnIntoClip),
    );
    let on_sel = |p: PItem| if s.events.sel.is_some() { p } else { p.off() };
    let items = vec![
        PItem::head("Edit"),
        PItem::new("Cut", Cmd::Events(EvCmd::Cut)).key("Ctrl+X"),
        PItem::new("Copy", Cmd::Events(EvCmd::Copy)).key("Ctrl+C"),
        {
            let p = PItem::new("Paste", Cmd::Events(EvCmd::Paste)).key("Ctrl+V");
            if s.events.clipboard.is_some() {
                p
            } else {
                p.off()
            }
        },
        PItem::new("Select all", Cmd::Events(EvCmd::SelectAll)).key("Ctrl+A"),
        on_sel(PItem::new("Select previous", Cmd::Events(EvCmd::SelectPrev)).key("Ctrl+Left")),
        on_sel(PItem::new("Select next", Cmd::Events(EvCmd::SelectNext)).key("Ctrl+Right")),
        PItem::new("Delete", Cmd::Events(EvCmd::Delete)).key("Del"),
        PItem::new("Duplicate", Cmd::Events(EvCmd::Duplicate)).key("Ctrl+B"),
        PItem::sep(),
        on_sel(PItem::new("Insert space", Cmd::Events(EvCmd::InsertSpace)).key("Ctrl+Ins")),
        on_sel(PItem::new("Delete space", Cmd::Events(EvCmd::DeleteSpace)).key("Ctrl+Del")),
        PItem::sep(),
        PItem::new(
            "Insert current controller value",
            Cmd::Events(EvCmd::InsertValue),
        )
        .key("Ctrl+I"),
        PItem::sep(),
        if any { turn } else { turn.off() },
        PItem::head("Tools"),
        {
            let p = PItem::new("Scale levels...", Cmd::Events(EvCmd::ScaleLevels));
            if any { p } else { p.off() }
        },
        PItem::new("LFO...", Cmd::Events(EvCmd::Lfo)).key("Ctrl+L"),
        PItem::head("Zoom"),
        PItem::new("Zoom in", Cmd::Events(EvCmd::ZoomIn)).key("PgUp"),
        PItem::new("Zoom out", Cmd::Events(EvCmd::ZoomOut)).key("PgDn"),
        on_sel(PItem::new("Zoom on selection", Cmd::Events(EvCmd::ZoomSelection)).key("Shift+5")),
        PItem::sep(),
        PItem::new("Relocate events", Cmd::Events(EvCmd::Relocate))
            .mark(crate::playlist::Mark::Check(s.events.relocate)),
    ];
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// The undo steps of an edit in the editor and of Turn into automation clip (as the browser's History lists them).
pub const EDIT: &str = "Event editor edit";
pub const TURN_INTO_CLIP: &str = "Turn into automation clip";

/// A control point of the control at `tick`, for tests.
#[cfg(test)]
pub fn point(s: &State, tick: u32) -> Option<i32> {
    points(s).into_iter().find(|p| p.0 == tick).map(|p| p.1)
}
