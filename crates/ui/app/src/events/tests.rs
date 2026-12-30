// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::app::{test_project, Action};
use crate::knobs::KnobId;
use ui::{Canvas, Rect};

fn hit_rect(app: &App, a: &Action) -> Rect {
    app.hits
        .iter()
        .rev()
        .find(|h| &h.action == a)
        .map(|h| h.rect)
        .unwrap_or_else(|| panic!("no hit for {a:?}"))
}

/// A stroke puts an event on every snap unit between the mouse positions, on the straight line through them, in
/// place of the control's events there; Erase and Delete take them away (§3, §4).
#[test]
fn draw_erase_and_delete() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let s = &mut app.state;
    assert!(open(
        s,
        model::target::channel(0, 0),
        "Kick - Volume",
        0.5,
        None
    ));
    draw(s, (0, 0.0), (96, 1.0), 24);
    assert_eq!(
        points(s),
        vec![(0, 0), (24, 3200), (48, 6400), (72, 9600), (96, 12800)]
    );
    draw(s, (30, 0.5), (30, 0.5), 24);
    assert_eq!(point(s, 24), Some(6400), "on the snap");
    assert_eq!(erase(s, 40, 80), 2);
    s.events.sel = Some((0, 30));
    assert_eq!(delete(s), 2);
    assert_eq!(points(s), vec![(96, 12800)]);
    s.events.sel = None;
    insert_value(s);
    assert_eq!(
        point(s, 0),
        Some(6400),
        "the value it had when the editor opened"
    );
    // Copy and paste: the selection's events from its start, pasted over the stretch they cover.
    draw(s, (24, 0.25), (48, 0.5), 24);
    s.events.sel = Some((24, 72));
    assert!(copy(s));
    s.events.sel = Some((192, 200));
    piano::set_control(&mut s.session, 0, 0, 200, 1);
    assert!(paste(s));
    assert_eq!(
        points(s)
            .iter()
            .filter(|p| p.0 >= 192)
            .copied()
            .collect::<Vec<_>>(),
        vec![(192, 3200), (216, 6400)]
    );
    assert_eq!(s.events.sel, Some((192, 240)));
    s.events.sel = None;
    assert_eq!(delete(s), 6, "every event without a selection");
    // Another control's events stay.
    piano::set_control(&mut s.session, 1, 0, 0, 100);
    assert_eq!(delete(s), 0);
    assert_eq!(piano::controls(&s.session).len(), 1);
    // A mixer track's pan keeps its own unit.
    assert!(open(
        s,
        model::target::mixer(1, model::target::MIXER_PAN),
        "Insert 1 - Pan",
        0.5,
        None
    ));
    draw(s, (0, 0.0), (0, 0.0), 24);
    assert_eq!(points(s), vec![(0, -6400)]);
    assert!(
        !open(s, 0x4000_0000, "Main volume", 0.5, None),
        "no events for it"
    );
}

/// Interpolate, Duplicate, Insert and Delete space (spec §1, §4).
#[test]
fn interpolate_duplicate_and_space() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let s = &mut app.state;
    assert!(open(
        s,
        model::target::channel(0, 0),
        "Kick - Volume",
        0.5,
        None
    ));
    for t in [0, 24, 48, 72, 96] {
        set(s, t, 0.25);
    }
    assert_eq!(interpolate(s, (0, 0.0), (96, 1.0), false), 5);
    assert_eq!(
        points(s),
        vec![(0, 0), (24, 3200), (48, 6400), (72, 9600), (96, 12800)]
    );
    assert_eq!(interpolate(s, (0, 0.0), (96, 1.0), true), 5);
    assert_eq!(point(s, 48), Some(6400), "smooth: the middle is the same");
    assert_eq!(point(s, 24), Some(1875), "smooth: a slower start");
    assert_eq!(
        interpolate(s, (200, 0.0), (300, 1.0), false),
        0,
        "no events under it"
    );

    s.events.sel = Some((0, 48));
    assert!(duplicate(s));
    assert_eq!(
        points(s),
        vec![(0, 0), (24, 1875), (48, 0), (72, 1875), (96, 12800)]
    );
    assert_eq!(s.events.sel, Some((48, 96)));
    assert!(space(s, true), "insert space");
    assert_eq!(
        points(s),
        vec![(0, 0), (24, 1875), (96, 0), (120, 1875), (144, 12800)]
    );
    s.events.sel = Some((0, 96));
    assert!(space(s, false), "delete space");
    assert_eq!(points(s), vec![(0, 0), (24, 1875), (48, 12800)]);
    s.events.sel = None;
    assert!(!space(s, true), "needs a selection");
}

/// Tools ▸ Scale levels and LFO: the piano roll's dialogs preview on the control's events, Accept is one undo step
/// and × puts them back (§4).
#[test]
fn scale_levels_and_lfo() {
    use crate::piano_dlg::{self as dlg, Tool as DTool};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let s = &mut app.state;
    assert!(open(
        s,
        model::target::channel(0, 0),
        "Kick - Volume",
        0.5,
        None
    ));
    for t in [0, 24, 48] {
        set(s, t, 0.5);
    }
    set(s, 400, 0.25);
    let before = points(s);
    app.events_cmd(EvCmd::ScaleLevels);
    let s = &mut app.state;
    assert!(s.shown(Win::PianoDlg) && s.piano_dlg.on_events);
    assert_eq!(s.piano_dlg.tool.events_title(), "Events - level scaling");
    assert_eq!(points(s), before, "the settings kept: nothing changes yet");
    s.piano_dlg.levels.mult = 0.5;
    dlg::preview(s);
    assert_eq!(point(s, 24), Some(3200), "half of 50 %");
    assert_eq!(point(s, 400), Some(1600));
    assert_eq!(dlg::accept(s), "Event editor: levels scaled");
    assert!(piano::undo(s));
    assert_eq!(points(s), before, "one undo step");

    // LFO over the selection; × puts the events back.
    s.events.sel = Some((0, 96));
    app.events_cmd(EvCmd::Lfo);
    let s = &mut app.state;
    assert_eq!(s.piano_dlg.tool, DTool::Lfo);
    let lfo: Vec<(u32, i32)> = points(s).into_iter().filter(|p| p.0 < 96).collect();
    assert!(
        lfo.len() > 10 && lfo.windows(2).all(|w| w[0].1 != w[1].1),
        "an event wherever the value changes"
    );
    assert_eq!(point(s, 400), Some(3200), "outside the selection: kept");
    app.act(crate::app::Action::CloseWin(Win::PianoDlg));
    assert_eq!(points(&app.state), before);
    // Without a selection: the first bar.
    app.state.events.sel = None;
    app.events_cmd(EvCmd::Lfo);
    let s = &mut app.state;
    let bar = 4 * u32::from(s.session.project.ppq);
    assert!(points(s).iter().filter(|p| p.0 < bar).count() > 10);
    assert_eq!(
        point(s, 400.max(bar)),
        if bar > 400 { None } else { Some(3200) }
    );
    dlg::accept(s);
    assert!(!s.piano_dlg.session_open());
}

/// The Zoom tool (§3): a click zooms in about it, a drag on the stretch, a right click out; Z picks it.
#[test]
fn zoom_tool() {
    use crate::app::Drag;
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    assert!(open(
        &mut app.state,
        model::target::channel(0, 0),
        "Kick - Volume",
        0.5,
        None
    ));
    app.state.z.push(Win::Events);
    assert!(app.events_key(&crate::keys::Key::Character("z".into()), false, false));
    assert_eq!(app.state.events.tool, Tool::Zoom);
    let g = crate::views::events::graph(&app.state);
    let ppq = f64::from(app.state.session.project.ppq);
    app.state.events.sel = Some((0, 10));
    // A click: in, the tick under it stays.
    app.mouse = (g.x + 200.0, g.y + 20.0);
    let (px, at) = (
        app.state.events.px_per_beat,
        crate::views::events::tick_at(&app.state, g.x + 200.0),
    );
    app.events_press(false, false);
    let Some(Drag::Events(st)) = app.drag.take() else {
        panic!("a zoom stroke")
    };
    app.events_release(st);
    assert_eq!(app.state.events.px_per_beat, px * ZOOM_STEP);
    assert!((crate::views::events::tick_at(&app.state, g.x + 200.0) - at).abs() < 1e-6);
    assert_eq!(app.state.events.sel, Some((0, 10)), "the selection stays");
    // A drag: on its stretch.
    app.state.events.scroll = 0.0;
    app.mouse = (g.x + 10.0, g.y + 20.0);
    app.events_press(false, false);
    let Some(Drag::Events(st)) = app.drag.take() else {
        panic!()
    };
    let to = crate::views::events::x_of(&app.state, 8.0 * ppq);
    let from = crate::views::events::tick_at(&app.state, g.x + 10.0).floor();
    app.events_drag(st, to, g.y + 20.0);
    let Some(Drag::Events(st)) = app.drag.take() else {
        panic!()
    };
    app.events_release(st);
    assert!((app.state.events.scroll - from).abs() < 1.0);
    assert!(
        (crate::views::events::x_of(&app.state, 8.0 * ppq) - (g.x + g.w)).abs() < 1.0,
        "the stretch fills the graph"
    );
    assert_eq!(app.state.events.sel, Some((0, 10)));
    // A right click: out.
    let px = app.state.events.px_per_beat;
    app.events_press(true, false);
    assert!(app.drag.is_none());
    assert!((app.state.events.px_per_beat - px / ZOOM_STEP).abs() < 1e-3);
}

/// Select previous / next, Relocate events and the zoom (§4).
#[test]
fn select_step_relocate_and_zoom() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let s = &mut app.state;
    assert!(open(
        s,
        model::target::channel(0, 0),
        "Kick - Volume",
        0.5,
        None
    ));
    assert!(!select_step(s, true), "needs a selection");
    s.events.sel = Some((96, 144));
    assert!(select_step(s, true));
    assert_eq!(s.events.sel, Some((144, 192)));
    assert!(select_step(s, false) && select_step(s, false));
    assert_eq!(s.events.sel, Some((48, 96)));
    assert!(select_step(s, false));
    assert_eq!(s.events.sel, Some((0, 48)), "stops at the start");
    assert!(!select_step(s, false));

    for t in [0, 24, 48, 72] {
        set(s, t, 0.25);
    }
    s.events.relocate = true;
    s.events.sel = Some((0, 48));
    assert!(copy(s));
    assert_eq!(delete(s), 2);
    assert_eq!(
        points(s),
        vec![(0, 3200), (24, 3200)],
        "the later events move back"
    );
    s.events.sel = Some((24, 30));
    assert!(paste(s));
    assert_eq!(
        points(s),
        vec![(0, 3200), (24, 3200), (48, 3200), (72, 3200)],
        "pasted in, the event at 24 moved on"
    );
    assert_eq!(s.events.sel, Some((24, 72)));

    let px = s.events.px_per_beat;
    zoom(s, 2.0);
    assert_eq!(s.events.px_per_beat, px * 2.0);
    let end = 96 + 8 * u32::from(s.session.project.ppq);
    s.events.sel = Some((96, end));
    assert!(zoom_selection(s));
    assert_eq!(s.events.scroll, 96.0);
    let g = crate::views::events::graph(s);
    assert!(
        (crate::views::events::x_of(s, f64::from(end)) - (g.x + g.w)).abs() < 0.01,
        "the selection fills the graph"
    );

    // The keys.
    s.events.sel = Some((0, 48));
    app.state.z.push(Win::Events);
    assert!(app.events_key(
        &crate::keys::Key::Named(crate::keys::NamedKey::ArrowRight),
        true,
        false
    ));
    assert_eq!(app.state.events.sel, Some((48, 96)));
    assert_eq!(
        app.events_cmd(EvCmd::Relocate).as_deref(),
        Some("Relocate events off")
    );
}

/// The clip follows the events: a ramp recorded every 4 ticks becomes one straight line ending on the last event
/// (§5, §6).
#[test]
fn clip_points_follow_the_events() {
    let pts: Vec<(u32, i32)> = (0..=24).map(|k| (k * 4, k as i32 * 400)).collect();
    let c = clip_points(&pts, (0.0, 9600.0), 96, 0.5, CLIP_TOLERANCE);
    let at: Vec<(f64, f64)> = c.iter().map(|p| (p.beat, p.value)).collect();
    assert_eq!(at, vec![(0.0, 0.0), (1.0, 1.0)]);
    // A late first event: the control's level until a tick before it.
    let c = clip_points(
        &[(96, 0), (192, 9600)],
        (0.0, 9600.0),
        96,
        0.5,
        CLIP_TOLERANCE,
    );
    let at: Vec<(f64, f64)> = c.iter().map(|p| (p.beat, p.value)).collect();
    assert_eq!(
        at,
        vec![(0.0, 0.5), (95.0 / 96.0, 0.5), (1.0, 0.0), (2.0, 1.0)]
    );
    assert!(clip_points(&[], (0.0, 1.0), 96, 0.5, CLIP_TOLERANCE).is_empty());
}

/// Edit automation on a channel knob's menu opens the editor on that control; a drag draws; Turn into automation clip
/// makes an automation clip channel linked to the control, one undo step (§1, §3, §5).
#[test]
fn edit_events_draw_and_turn_into_clip() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let knob = Action::Knob(KnobId::ChanVol(0));
    let auto = app.automation_target(&knob);
    let menu = crate::rack::knob_menu(&app.state, KnobId::ChanVol(0), auto, 0.0, 0.0);
    let item = menu
        .items
        .iter()
        .find(|i| i.label == "Edit automation")
        .expect("Edit automation");
    assert!(item.enabled && item.cmd != Cmd::Nothing);
    crate::playlist::run(&mut app, item.cmd.clone());
    assert!(app.state.shown(Win::Events) && app.state.in_front(Win::Events));
    assert_eq!(app.state.events.target, model::target::channel(0, 0));
    app.paint(&mut c, None);

    let g = hit_rect(&app, &Action::Events(EvAct::Graph));
    app.mouse_move(g.x + 2.0, g.bottom() - 2.0);
    app.mouse_down();
    app.mouse_move(g.x + 2.0 + app.state.events.px_per_beat * 2.0, g.y + 2.0);
    app.mouse_up();
    let pts = points(&app.state);
    assert!(pts.len() >= 3, "{pts:?}");
    assert!(pts[0].1 < 200 && pts.last().unwrap().1 > 12600, "{pts:?}");

    let rows = app.state.session.project.channels.len();
    let m = app.events_cmd(EvCmd::TurnIntoClip);
    assert_eq!(
        m.as_deref(),
        Some("Created automation clip \"Kick - Channel volume\""),
        "{m:?}"
    );
    let ch = app
        .state
        .session
        .project
        .channels
        .last()
        .expect("clip channel");
    assert_eq!(
        (app.state.session.project.channels.len(), ch.kind),
        (rows + 1, model::ChannelKind::Automation)
    );
    let a = app
        .state
        .session
        .project
        .automation(ch.index)
        .expect("clip");
    assert_eq!(a.targets, vec![model::target::channel(0, 0)]);
    assert!(a.points.len() >= 2 && a.points[0].value < 0.02);
    assert!(
        points(&app.state).is_empty(),
        "the events leave the pattern"
    );
    assert!(!app.state.shown(Win::Events));
    crate::history_ui::undo(&mut app.state);
    assert_eq!(app.state.session.project.channels.len(), rows);
    assert_eq!(points(&app.state), pts, "undo brings the events back");
}

/// Edit automation in a window (§3a): with no editor showing it is Edit automation; with one, a second editor on the
/// panning knob comes in front, 30 px off the first, which keeps the volume knob behind it; both are drawn; a click
/// on the one behind brings it in front, the clipboard staying in front; closing the front one brings the other
/// back, and closing that one closes the window.
#[test]
fn edit_automation_in_a_window() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut d = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let item = |app: &App, k: KnobId| {
        let auto = app.automation_target(&Action::Knob(k));
        crate::rack::knob_menu(&app.state, k, auto, 0.0, 0.0)
            .items
            .into_iter()
            .find(|i| i.label == "Edit automation in a window")
            .expect("the entry")
    };
    let target = |app: &App, k: KnobId| {
        app.automation_target(&Action::Knob(k))
            .expect("automated")
            .0
    };
    let (vol, pan) = (
        target(&app, KnobId::ChanVol(0)),
        target(&app, KnobId::ChanPan(0)),
    );

    let w = item(&app, KnobId::ChanVol(0));
    assert!(w.enabled);
    crate::playlist::run(&mut app, w.cmd);
    assert!(
        app.state.shown(Win::Events)
            && app.state.in_front(Win::Events)
            && app.state.events_back.is_none()
    );
    assert_eq!(app.state.events.target, vol);
    let first = crate::views::events::rect(&app.state);
    // The editor is drawn (its paint area is the window's).
    app.paint(&mut c, None);
    app.state.z.retain(|w| *w != Win::Events);
    app.paint(&mut d, None);
    app.state.z.push(Win::Events);
    let px = |c: &Canvas, x: f32, y: f32| {
        c.pixmap
            .pixel(x as u32, y as u32)
            .map(|p| (p.red(), p.green(), p.blue()))
    };
    assert_ne!(
        px(&c, first.cx(), first.y + 4.0),
        px(&d, first.cx(), first.y + 4.0),
        "the editor is drawn"
    );

    set(&mut app.state, 24, 0.75);
    app.state.events.sel = Some((0, 48));
    app.events_cmd(EvCmd::Copy);
    assert!(app.state.events.clipboard.is_some());
    let cmd = item(&app, KnobId::ChanPan(0)).cmd;
    crate::playlist::run(&mut app, cmd);
    assert_eq!(app.state.events.target, pan);
    assert_eq!(app.state.events_back.as_ref().map(|b| b.target), Some(vol));
    let second = crate::views::events::rect(&app.state);
    assert_eq!((second.x - first.x, second.y - first.y), (30.0, 30.0));
    assert!(
        app.state.events.clipboard.is_some(),
        "the clipboard is in front"
    );

    // Both are drawn: the first's title, left of the second, is the first's title.
    app.paint(&mut c, None);
    let back = app.state.events_back.take();
    app.paint(&mut d, None);
    app.state.events_back = back;
    let (x, y) = (first.x + 12.0, first.y + 14.0);
    assert!(!second.contains(x, y));
    assert_ne!(px(&c, x, y), px(&d, x, y), "the editor behind is drawn");

    // A click on the one behind brings it in front.
    app.paint(&mut c, None);
    app.mouse_move(first.x + 200.0, first.y + 10.0);
    app.mouse_down();
    app.mouse_up();
    assert_eq!(app.state.events.target, vol);
    assert_eq!(app.state.events_back.as_ref().map(|b| b.target), Some(pan));
    assert_eq!(crate::views::events::rect(&app.state), first);
    assert!(
        app.state.events.clipboard.is_some()
            && app.state.events_back.as_ref().unwrap().clipboard.is_none()
    );

    app.act(Action::CloseWin(Win::Events));
    assert!(app.state.shown(Win::Events) && app.state.events_back.is_none());
    assert_eq!(app.state.events.target, pan);
    assert!(app.state.events.clipboard.is_some());
    app.act(Action::CloseWin(Win::Events));
    assert!(!app.state.shown(Win::Events));
    // Opened again later: one window.
    let cmd = item(&app, KnobId::ChanVol(0)).cmd;
    crate::playlist::run(&mut app, cmd);
    assert!(app.state.shown(Win::Events) && app.state.events_back.is_none());
}
