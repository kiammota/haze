// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[test]
fn menu_caret_stays_turned_until_escape_then_returns() {
    use crate::keys::{Key, NamedKey};

    crate::anim::set_clock(true);
    crate::anim::set_level(crate::anim::Level::Polished);
    let mut canvas = Canvas::new(1600, 900, 1.0).unwrap();
    let mut app = App::new(None);
    frame(&mut app, &mut canvas, None);
    let combo = hit_rect(&app, &Action::GlobalSnap);
    let pixels = |c: &Canvas| {
        let x = (combo.right() - 8.0) as u32;
        let y = combo.cy() as u32;
        (y - 5..y + 5)
            .flat_map(|py| (x - 5..x + 5).map(move |px| (px, py)))
            .filter_map(|(px, py)| c.pixmap.pixel(px, py))
            .map(|p| (p.red(), p.green(), p.blue()))
            .collect::<Vec<_>>()
    };
    let rest = pixels(&canvas);
    app.mouse_move(combo.cx(), combo.cy());
    app.act(Action::GlobalSnap);
    assert!(app.state.playlist.popup.is_some());
    frame(&mut app, &mut canvas, None);
    crate::anim::advance(1000);
    frame(&mut app, &mut canvas, None);
    let open = pixels(&canvas);
    assert_ne!(open, rest);
    app.mouse_move(700.0, 880.0);
    frame(&mut app, &mut canvas, None);
    assert_eq!(
        pixels(&canvas),
        open,
        "the open menu keeps its caret turned"
    );
    app.mouse_move(combo.cx(), combo.cy());
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(app.state.playlist.popup.is_none());
    frame(&mut app, &mut canvas, None);
    crate::anim::advance(1000);
    frame(&mut app, &mut canvas, None);
    assert_eq!(
        pixels(&canvas),
        rest,
        "Escape returns the caret even under the pointer"
    );
    crate::anim::set_level(crate::anim::Level::Playful);
    crate::anim::set_clock(false);
}

/// A browser drag lights where it would drop: a playlist track for a pattern, fading in and out as a hover helper
/// does, and nothing on a part of the window that takes nothing; dropping or Esc lets the glow go. An effect lights
/// the mixer slot under the mouse (spec: ui/animations.md Â§4.6). Each frame's partial repaint matches a whole one.
#[test]
fn a_browser_drag_lights_where_it_would_drop() {
    use crate::anim::Level;
    use crate::mixer::MHit;
    use crate::views::browser::{rows, Item};
    let size = (1600, 900);
    let (mut c, mut whole) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let r0 = hit_rect(&app, &Action::BrowserTab(1));
    click(&mut app, &mut c, r0);
    let pi = rows(&app.state)
        .iter()
        .position(|r| r.item == Item::Pattern(1))
        .expect("pattern row");
    let src = hit_rect(&app, &Action::BrowserRow(pi));
    let grid = app.pl_grid().expect("grid");
    crate::anim::set_clock(true);
    crate::anim::set_level(Level::Polished);
    fn settle(
        app: &mut App,
        c: &mut Canvas,
        whole: &mut Canvas,
        what: &str,
        mut each: impl FnMut(&Canvas),
    ) -> usize {
        let d = app.take_damage();
        frame_damage(app, c, d);
        let mut frames = 0;
        while app.state.motion.borrow().moving() {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(app, c, d);
            frame(app, whole, None);
            assert_same(c, whole, what);
            each(c);
            frames += 1;
            assert!(frames < 90, "{what} ends");
        }
        frames
    }
    settle(&mut app, &mut c, &mut whole, "before", |_| {});
    app.mouse_move(src.cx(), src.cy());
    app.mouse_down();
    app.mouse_move(src.cx() + 30.0, src.cy() + 10.0);
    settle(&mut app, &mut c, &mut whole, "the tag sets off", |_| {});
    assert!(app.state.drop_on.is_none(), "the browser takes nothing");
    let drop_x = grid.cx() + 200.0;
    app.mouse_move(drop_x, grid.y + 8.0);
    let target = app.state.drop_on.expect("over the playlist");
    assert_eq!(target.0, Win::Playlist);
    assert!(
        target.1.h < 120.0 && target.1.w < grid.w,
        "a clip preview rather than the full track: {:?}",
        target.1
    );
    let (spot_x, spot_y) = (target.1.x as u32 + 2, target.1.cy() as u32);
    let before = c.pixmap.pixel(spot_x, spot_y);
    let mut seen = 0;
    let frames = settle(&mut app, &mut c, &mut whole, "the preview fading in", |c| {
        seen += usize::from(c.pixmap.pixel(spot_x, spot_y) != before)
    });
    assert!(frames >= 3, "it fades in crisply: {frames} frames");
    assert!(seen > 1, "the preview shows: {seen}");
    let on = c.pixmap.pixel(spot_x, spot_y);
    assert_ne!(on, before, "the preview glows");
    // Off the playlist, nothing takes it: it fades out.
    app.mouse_move(src.cx() + 30.0, src.cy() + 10.0);
    assert!(app.state.drop_on.is_none());
    let frames = settle(
        &mut app,
        &mut c,
        &mut whole,
        "the preview fading out",
        |_| {},
    );
    assert!(frames >= 4, "it fades out crisply: {frames} frames");
    assert_eq!(c.pixmap.pixel(spot_x, spot_y), before, "and leaves nothing");
    // Released over the playlist, it goes too.
    app.mouse_move(drop_x, grid.y + 8.0);
    settle(&mut app, &mut c, &mut whole, "the glow again", |_| {});
    app.mouse_up();
    assert!(app.state.drop_on.is_none(), "dropped");
    settle(
        &mut app,
        &mut c,
        &mut whole,
        "the glow after the drop",
        |_| {},
    );
    // An effect lights the slot under the mouse in the mixer.
    crate::anim::set_level(Level::Off);
    app.state.z = vec![Win::Mixer];
    app.invalidate();
    settle(&mut app, &mut c, &mut whole, "the mixer", |_| {});
    let (name, arrow) = (
        hit_rect(&app, &Action::Mix(MHit::SlotName(2))),
        hit_rect(&app, &Action::Mix(MHit::SlotArrow(2))),
    );
    app.drag = Some(Drag::Transfer {
        item: Item::Effect(0),
        label: "Effect".into(),
        m0: (0.0, 0.0),
        started: true,
    });
    app.mouse_move(name.cx(), name.cy());
    assert_eq!(
        app.state.drop_on,
        Some((Win::Mixer, arrow.union(&name))),
        "the slot under the mouse"
    );
    app.drag = None;
    app.state.browser_drag = None;
    app.state.drop_on = None;
    crate::anim::set_level(Level::Polished);
    crate::anim::set_clock(false);
}

/// A toolbar button's hover look fades in over 145 ms and out over 340 ms and a mixer slot's arrow turns in and back
/// in those times, each after any time at rest (spec: ui/animations.md Â§4.6). At Off they switch at once.
#[test]
fn toolbar_buttons_and_slot_arrows_fade() {
    use crate::anim::Level;
    use crate::mixer::MHit;
    let size = (1600, 900);
    let (mut c, mut whole) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.z = vec![Win::Mixer];
    frame(&mut app, &mut c, None);
    let button = hit_rect(&app, &Action::Metronome);
    let arrow = hit_rect(&app, &Action::Mix(MHit::SlotArrow(0)));
    let arrow_ink = |c: &Canvas| {
        (0..arrow.w as u32)
            .flat_map(|x| (0..arrow.h as u32).map(move |y| (x, y)))
            .filter_map(|(x, y)| c.pixmap.pixel(arrow.x as u32 + x, arrow.y as u32 + y))
            .map(|p| (p.red(), p.green(), p.blue()))
            .collect::<Vec<_>>()
    };
    crate::anim::set_clock(true);
    // Goes to (`x`, `y`) and paints until nothing moves; how many frames that took.
    let mut go = |app: &mut App, c: &mut Canvas, x: f32, y: f32, what: &str| {
        app.mouse_move(x, y);
        let d = app.take_damage();
        frame_damage(app, c, d);
        let mut frames = 0;
        while app.state.motion.borrow().moving() {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(app, c, d);
            frame(app, &mut whole, None);
            assert_same(c, &whole, what);
            frames += 1;
            assert!(frames < 60, "{what} ends");
        }
        frames
    };
    let away = (700.0, 880.0);
    crate::anim::set_level(Level::Polished);
    go(&mut app, &mut c, away.0, away.1, "away");
    let frames = go(
        &mut app,
        &mut c,
        button.cx(),
        button.cy(),
        "a button lighting",
    );
    assert!((8..=11).contains(&frames), "about 145 ms: {frames} frames");
    // Past a long rest it still fades out.
    crate::anim::advance(5000);
    let frames = go(&mut app, &mut c, away.0, away.1, "a button going out");
    assert!((20..=23).contains(&frames), "about 340 ms: {frames} frames");
    // So do the toolbar's other kinds of button.
    for action in [
        Action::ToggleWin(Win::ChannelRack),
        Action::Play,
        Action::Stop,
        Action::Record,
    ] {
        let r = hit_rect(&app, &action);
        let frames = go(&mut app, &mut c, r.cx(), r.cy(), "a button lighting");
        assert!(
            (8..=11).contains(&frames),
            "{action:?}, about 145 ms: {frames} frames"
        );
        let frames = go(&mut app, &mut c, away.0, away.1, "a button going out");
        assert!(
            (20..=23).contains(&frames),
            "{action:?}, about 340 ms: {frames} frames"
        );
    }
    // An empty slot's arrow turns a quarter of the way round, and back.
    let rest = arrow_ink(&c);
    let frames = go(
        &mut app,
        &mut c,
        arrow.cx(),
        arrow.cy(),
        "a slot's arrow turning",
    );
    assert!((8..=11).contains(&frames), "about 145 ms: {frames} frames");
    assert_ne!(arrow_ink(&c), rest, "it points down");
    let frames = go(
        &mut app,
        &mut c,
        away.0,
        away.1,
        "a slot's arrow turning back",
    );
    assert!((20..=23).contains(&frames), "about 340 ms: {frames} frames");
    assert_eq!(arrow_ink(&c), rest, "and is as it was");
    crate::anim::set_level(Level::Off);
    assert_eq!(go(&mut app, &mut c, button.cx(), button.cy(), "at Off"), 0);
    assert_eq!(go(&mut app, &mut c, away.0, away.1, "at Off"), 0);
    crate::anim::set_level(Level::Polished);
    crate::anim::set_clock(false);
}

/// A dropdown from the menu bar, its bar on a row, settles on what is painted with no motion: its rows' text doesn't
/// depend on the bar having moved (spec: ui/animations.md Â§4.2). Each frame's partial repaint matches a whole one.
#[test]
fn a_dropdown_settles_on_what_no_motion_paints() {
    use crate::anim::Level;
    let size = (1280, 800);
    let (mut c, mut whole, mut still) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    app.mouse_move(1200.0, 790.0);
    frame(&mut app, &mut c, None);
    crate::anim::set_clock(true);
    for level in [Level::Polished, Level::Playful] {
        crate::anim::set_level(level);
        app.state.menu_open = Some(0);
        app.invalidate();
        let d = app.take_damage();
        frame_damage(&mut app, &mut c, d);
        let row = app
            .hits
            .iter()
            .find(|h| matches!(h.action, Action::MenuItem(0, _)) && h.rect.h > 0.0)
            .map(|h| h.rect)
            .expect("a row");
        app.mouse_move(row.cx(), row.cy());
        let mut frames = 0;
        while {
            let d = app.take_damage();
            frame_damage(&mut app, &mut c, d);
            app.state.motion.borrow().moving()
        } {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(&mut app, &mut c, d);
            frame(&mut app, &mut whole, None);
            assert_same(&c, &whole, "a dropdown opening");
            frames += 1;
            assert!(frames < 60, "it ends");
        }
        let at = crate::anim::now();
        crate::anim::set_clock(false);
        frame(&mut app, &mut still, None);
        assert_same(&c, &still, "settled, it is what no motion paints");
        crate::anim::set_clock_at(at);
        app.state.menu_open = None;
        app.invalidate();
        let d = app.take_damage();
        frame_damage(&mut app, &mut c, d);
        app.mouse_move(1200.0, 790.0);
        while {
            let d = app.take_damage();
            frame_damage(&mut app, &mut c, d);
            app.state.motion.borrow().moving()
        } {
            crate::anim::advance(16);
            app.tick();
        }
    }
    crate::anim::set_level(Level::Playful);
    crate::anim::set_clock(false);
}

/// At Playful a menu's captions enter one after another, and at the end it is the settled menu. With Transparent
/// menus on, a menu goes see-through behind its open submenu and comes back when that closes; with it off, it
/// doesn't (spec: ui/animations.md Â§4.2). Each frame's partial repaint matches a whole one.
#[test]
fn captions_enter_and_the_menu_behind_goes_see_through() {
    use crate::anim::Level;
    use crate::motion::Slot;
    use crate::playlist::{Cmd, PItem, Popup};
    let size = (1280, 800);
    let (mut c, mut whole, mut want) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    app.mouse_move(5.0, 790.0);
    frame(&mut app, &mut c, None);
    let inner = vec![PItem::new("Inner", Cmd::Nothing)];
    let mut items: Vec<PItem> = (0..8)
        .map(|i| PItem::new(format!("Entry number {i}"), Cmd::Nothing))
        .collect();
    items.push(PItem::sub("More", inner));
    crate::anim::set_clock(true);
    crate::anim::set_level(Level::Playful);
    app.state.playlist.popup = Some(Popup {
        x: 400.0,
        y: 300.0,
        items,
        sub: None,
        scroll: [0; 2],
    });
    app.invalidate();
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    fn settle(
        app: &mut App,
        c: &mut Canvas,
        whole: &mut Canvas,
        what: &str,
        mut each: impl FnMut(&App),
    ) -> usize {
        let mut frames = 0;
        while app.state.motion.borrow().moving() {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(app, c, d);
            frame(app, whole, None);
            assert_same(c, whole, what);
            each(app);
            frames += 1;
            assert!(frames < 60, "{what} ends");
        }
        frames
    }
    let mut order = false;
    let frames = settle(&mut app, &mut c, &mut whole, "captions entering", |app| {
        let m = app.state.motion.borrow();
        let (first, last) = (m.caption(Slot::Popup, 0), m.caption(Slot::Popup, 8));
        order |= last.0 > first.0 && last.1 < first.1 && first.1 > 0.0;
    });
    assert!(order, "the last caption comes after the first");
    assert!((26..=29).contains(&frames), "about 440 ms: {frames} frames");
    let t = crate::anim::now();
    crate::anim::set_clock(false);
    frame(&mut app, &mut want, None);
    assert_same(&c, &want, "entered, it is the settled menu");
    crate::anim::set_clock_at(t);
    // Its submenu opens: it goes see-through, where the submenu doesn't cover it (no captions to wait for here).
    crate::anim::set_level(Level::Polished);
    let row = hit_rect(&app, &Action::PlPopup(0));
    let spot = (row.x as u32 + 4, row.cy() as u32);
    let open = c.pixmap.pixel(spot.0, spot.1);
    let popup = app.state.playlist.popup.as_mut().expect("open");
    popup.sub = Some(8);
    app.invalidate();
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    let advance_fade = |app: &mut App, c: &mut Canvas| {
        for _ in 0..8 {
            crate::anim::advance(16);
            app.tick();
            let damage = app.take_damage();
            frame_damage(app, c, damage);
        }
    };
    advance_fade(&mut app, &mut c);
    let faded = c.pixmap.pixel(spot.0, spot.1);
    settle(
        &mut app,
        &mut c,
        &mut whole,
        "the menu fading behind its submenu",
        |_| {},
    );
    assert_eq!(
        c.pixmap.pixel(spot.0, spot.1),
        faded,
        "fade finishes within 128 ms"
    );
    assert_ne!(c.pixmap.pixel(spot.0, spot.1), open, "see-through");
    // It closes: back.
    app.state.playlist.popup.as_mut().expect("open").sub = None;
    app.invalidate();
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    advance_fade(&mut app, &mut c);
    let restored = c.pixmap.pixel(spot.0, spot.1);
    settle(&mut app, &mut c, &mut whole, "the menu coming back", |_| {});
    assert_eq!(
        c.pixmap.pixel(spot.0, spot.1),
        restored,
        "return finishes within 128 ms"
    );
    assert_eq!(c.pixmap.pixel(spot.0, spot.1), open, "opaque again");
    // Transparent menus off: it stays.
    crate::prefs::set_check(&crate::prefs::TRANSPARENT_MENUS, false);
    app.state.playlist.popup.as_mut().expect("open").sub = Some(8);
    app.invalidate();
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    for _ in 0..8 {
        crate::anim::advance(16);
        app.tick();
        let damage = app.take_damage();
        frame_damage(&mut app, &mut c, damage);
        assert_eq!(
            c.pixmap.pixel(spot.0, spot.1),
            open,
            "opaque throughout submenu opening"
        );
    }
    settle(&mut app, &mut c, &mut whole, "no see-through", |_| {});
    assert_eq!(c.pixmap.pixel(spot.0, spot.1), open, "opaque");
    crate::prefs::set_check(&crate::prefs::TRANSPARENT_MENUS, true);
    app.state.playlist.popup = None;
    crate::anim::set_level(Level::Playful);
    crate::anim::set_clock(false);
}

/// With Transparent windows on, a window that isn't the active one goes see-through over 150 ms and comes back when
/// it is raised; with it off, windows stay opaque (spec: ui/animations.md Â§4.9). A partial repaint of each frame
/// matches a whole one, also where a repaint of what is behind shows through.
#[test]
fn inactive_windows_go_see_through() {
    use crate::anim::Level;
    use crate::prefs::TRANSPARENT_WINDOWS;
    let size = (1600, 900);
    let (mut c, mut whole) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    // A floating mixer over the playlist, and the palette over both: it is the active one.
    let slot = Win::Mixer.slot().expect("a slot");
    app.state.wins[slot].maxed = false;
    app.state.z = vec![Win::Playlist, Win::Mixer];
    app.mouse_move(5.0, 890.0);
    frame(&mut app, &mut c, None);
    crate::anim::set_clock(true);
    crate::anim::set_level(Level::Polished);
    fn settle(app: &mut App, c: &mut Canvas, whole: &mut Canvas, what: &str) -> usize {
        let d = app.take_damage();
        frame_damage(app, c, d);
        let mut frames = 0;
        while app.state.motion.borrow().moving() {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(app, c, d);
            frame(app, whole, None);
            assert_same(c, whole, what);
            frames += 1;
            assert!(frames < 40, "{what} ends");
        }
        frames
    }
    app.open_plugin_palette(crate::plugin_menu::Target::All, (1100.0, 400.0), None);
    settle(&mut app, &mut c, &mut whole, "off");
    // A spot of the mixer that the palette doesn't cover.
    let mixer = app.state.win_rect(Win::Mixer);
    let spot = (mixer.x as u32 + 40, mixer.y as u32 + 8);
    assert!(
        !crate::views::plugin_palette::rect(&app.state).contains(spot.0 as f32, spot.1 as f32),
        "the mixer shows"
    );
    let opaque = c.pixmap.pixel(spot.0, spot.1);
    crate::prefs::set_choice(&TRANSPARENT_WINDOWS, 1);
    app.invalidate();
    let frames = settle(&mut app, &mut c, &mut whole, "the mixer going see-through");
    assert!((9..=11).contains(&frames), "about 150 ms: {frames} frames");
    let see = c.pixmap.pixel(spot.0, spot.1);
    assert_ne!(see, opaque, "see-through");
    // Raised, it comes back and the rack goes.
    app.state.z = vec![Win::Playlist, Win::PluginPalette, Win::Mixer];
    app.invalidate();
    let frames = settle(&mut app, &mut c, &mut whole, "the mixer coming back");
    assert!((9..=11).contains(&frames), "about 150 ms: {frames} frames");
    assert_eq!(c.pixmap.pixel(spot.0, spot.1), opaque, "opaque again");
    crate::prefs::set_choice(&TRANSPARENT_WINDOWS, 0);
    app.invalidate();
    settle(&mut app, &mut c, &mut whole, "off again");
    crate::anim::set_level(Level::Playful);
    crate::anim::set_clock(false);
}

/// A detached window's fade asks for frames until it is done, past the paints between them (spec:
/// ui/animations.md Â§4.9).
#[test]
fn a_detached_windows_fade_goes_on_past_its_paints() {
    let _native = crate::app::NativeAllowedOverride::force(true);
    use crate::prefs::TRANSPARENT_WINDOWS;
    let mut app = App::new(None);
    app.set_detached(Win::Mixer, true);
    let (w, h) = app.state.detached_size(Win::Mixer).expect("a size");
    let mut c = Canvas::new(w as u32, h as u32, 1.0).expect("create test canvas");
    app.state.z = vec![Win::Playlist];
    crate::prefs::set_choice(&TRANSPARENT_WINDOWS, 1);
    crate::anim::set_clock(true);
    assert_eq!(app.detached_opacity(Win::Mixer), 1.0, "it sets off");
    let mut last = 1.0;
    let mut frames = 0;
    loop {
        crate::anim::advance(16);
        let shown = app.detached_opacity(Win::Mixer);
        assert!(shown < last, "{shown} after {last}");
        last = shown;
        app.paint_detached(Win::Mixer, &mut c);
        frames += 1;
        assert!(frames < 20, "it ends");
        if !app.state.motion.borrow().moving() {
            break;
        }
    }
    assert!((last - 0.85).abs() < 0.001, "it ends see-through: {last}");
    assert!((9..=11).contains(&frames), "about 150 ms: {frames} frames");
    crate::prefs::set_choice(&TRANSPARENT_WINDOWS, 0);
    crate::anim::set_clock(false);
}

/// Nothing of the drag tag shows above its card: its text stays on the card (spec: ui/animations.md Â§3.3).
#[test]
fn nothing_of_the_drag_tag_shows_above_its_card() {
    use crate::anim::Level;
    use crate::views::browser::{rows, Item};
    use crate::views::drag_preview::CARD_PIN;
    let mut c = Canvas::new(1600, 900, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let r0 = hit_rect(&app, &Action::BrowserTab(1));
    click(&mut app, &mut c, r0);
    let pi = rows(&app.state)
        .iter()
        .position(|r| r.item == Item::Pattern(1))
        .expect("pattern row");
    let src = hit_rect(&app, &Action::BrowserRow(pi));
    let grid = app.pl_grid().expect("grid");
    crate::anim::set_level(Level::Off);
    app.mouse_move(src.cx(), src.cy());
    app.mouse_down();
    app.mouse_move(src.cx() + 30.0, src.cy());
    let (x, y) = (grid.x + 200.0, grid.y + 40.0);
    let top = (y + CARD_PIN.1).round() as u32 - 1;
    let above = |c: &Canvas| {
        (x as u32 - 60..x as u32 + 60)
            .map(|x| {
                c.pixmap
                    .pixel(x, top)
                    .map(|p| (p.red(), p.green(), p.blue()))
            })
            .collect::<Vec<_>>()
    };
    app.mouse_move(x, y);
    frame(&mut app, &mut c, None);
    assert!(app.state.browser_drag.is_some(), "dragging");
    let with = above(&c);
    // Further along the same track, the same glow and the tag well away.
    app.mouse_move(x + 500.0, y);
    frame(&mut app, &mut c, None);
    assert_eq!(with, above(&c), "the row above the card");
    app.mouse_up();
    crate::anim::set_level(Level::Playful);
}

/// A scroll under something fading away over the playlist repaints, rather than move its pixels with the rest.
#[test]
fn a_scroll_under_a_falling_tag_leaves_nothing_behind() {
    use crate::views::browser::{rows, Item};
    use crate::keys::{Key, NamedKey};
    let size = (1600, 900);
    let (mut c, mut whole) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let r0 = hit_rect(&app, &Action::BrowserTab(1));
    click(&mut app, &mut c, r0);
    let pi = rows(&app.state)
        .iter()
        .position(|r| r.item == Item::Pattern(1))
        .expect("pattern row");
    let src = hit_rect(&app, &Action::BrowserRow(pi));
    let grid = app.pl_grid().expect("grid");
    crate::anim::set_clock(true);
    crate::anim::set_level(crate::anim::Level::Playful);
    let step = |app: &mut App, c: &mut Canvas, whole: &mut Canvas, what: &str| {
        crate::anim::advance(16);
        app.tick();
        let d = app.take_damage();
        frame_damage(app, c, d);
        frame(app, whole, None);
        assert_same(c, whole, what);
    };
    app.mouse_move(src.cx(), src.cy());
    app.mouse_down();
    app.mouse_move(src.cx() + 30.0, src.cy());
    for k in 1..=6 {
        app.mouse_move(grid.x + 60.0 * k as f32, grid.y + 40.0);
        step(&mut app, &mut c, &mut whole, "a frame of the drag");
    }
    app.key(&Key::Named(NamedKey::Escape), false, false);
    app.mouse_up();
    step(&mut app, &mut c, &mut whole, "the fall");
    step(&mut app, &mut c, &mut whole, "the fall");
    // Scrolls and paints, and says whether pixels moved.
    let scroll = |app: &mut App, c: &mut Canvas, whole: &mut Canvas, what: &str| {
        let before = app.state.playlist_scroll;
        app.state.playlist_scroll.0 += 64.0;
        app.playlist_scrolled(before);
        crate::anim::advance(16);
        app.tick();
        let d = app.take_damage();
        frame_damage(app, c, d);
        let moved = !app.take_moved().is_empty();
        frame(app, whole, None);
        assert_same(c, whole, what);
        moved
    };
    assert!(
        !scroll(&mut app, &mut c, &mut whole, "the scroll during the fall"),
        "repainted"
    );
    let mut frames = 0;
    while app.animating() {
        step(&mut app, &mut c, &mut whole, "the rest of the fall");
        frames += 1;
        assert!(frames < 100, "it ends");
    }
    assert!(
        scroll(&mut app, &mut c, &mut whole, "the scroll after the fall"),
        "with nothing over the frame, pixels move"
    );
    crate::anim::set_clock(false);
}

#[test]
fn scrolling_under_a_save_toast_matches_a_full_repaint() {
    let (mut partial, mut whole) = (
        Canvas::new(1200, 800, 1.0).expect("create test canvas"),
        Canvas::new(1200, 800, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::Playlist];
    app.state.wins[Win::Playlist.slot().unwrap()].maxed = true;
    app.project_save_status = ProjectSaveStatus::Preparing;
    frame(&mut app, &mut partial, None);
    let _ = app.take_damage();
    for (dx, dy) in [(0.0, 32.0), (0.0, 32.0), (64.0, 0.0), (0.0, -32.0)] {
        let before = app.state.playlist_scroll;
        app.state.playlist_scroll.0 += dx;
        app.state.playlist_scroll.1 += dy;
        app.playlist_scrolled(before);
        let damage = app.take_damage();
        frame_damage(&mut app, &mut partial, damage);
        frame(&mut app, &mut whole, None);
        assert_same(&partial, &whole, "scrolling with a save toast");
    }
}

/// Settings window (spec: ui/settings.md): OPTIONS entries open their tab, tabs switch, checks and
/// group folds toggle, the General page scrolls, Esc closes; every tab paints.
/// Every scroll bar drags (spec: ui/scroll-bars.md): the settings page's and the Plugins table's too, by the thumb
/// or by a press on the track, which jumps the thumb there first.
#[test]
fn settings_scroll_bars_drag() {
    use crate::views::settings::{GENERAL, PLUGINS};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    let drag = |app: &mut App, c: &mut Canvas, t: Scroll, dy: f32| {
        frame(app, c, None);
        let b = app.bar(t).unwrap_or_else(|| panic!("{t:?} has a bar"));
        let (x, y) = (b.track.cx(), b.track.y + b.thumb / 2.0);
        app.mouse_move(x, y);
        app.mouse_down();
        app.mouse_move(x, y + dy);
        app.mouse_up();
        frame(app, c, None);
    };
    app.open_settings(GENERAL);
    drag(&mut app, &mut c, Scroll::Settings, 60.0);
    let after = app.state.settings.scroll;
    assert!(after > 0.0, "the page scrolled");
    drag(&mut app, &mut c, Scroll::Settings, -1000.0);
    assert_eq!(
        app.state.settings.scroll, 0.0,
        "back to the top, no further"
    );
    // A press low on the track jumps there.
    let b = app.bar(Scroll::Settings).unwrap();
    click(
        &mut app,
        &mut c,
        Rect::new(b.track.x, b.track.bottom() - 4.0, b.track.w, 1.0),
    );
    assert!(app.state.settings.scroll > after);

    app.open_settings(PLUGINS);
    let row = |i: usize| crate::plugin_db::TableRow {
        uid: format!("u{i}"),
        name: format!("Plugin {i}"),
        format: "CLAP",
        kind: "Effect",
        vendor: String::new(),
        status: String::new(),
        file: String::new(),
        path: String::new(),
        note: String::new(),
        favorite: false,
        shown: true,
        dim: false,
        toggles: true,
        ..Default::default()
    };
    app.state.plugdb.rows = (0..80).map(row).collect();
    app.state.plugdb.all_rows = app.state.plugdb.rows.clone();
    drag(&mut app, &mut c, Scroll::PlugTable, 40.0);
    let top = app.state.plugdb.top;
    assert!(top > 0, "the table scrolled by whole rows");
    assert!(top + crate::views::settings::TABLE_ROWS <= 80);
    drag(&mut app, &mut c, Scroll::PlugTable, 2000.0);
    assert_eq!(
        app.state.plugdb.top,
        80 - crate::views::settings::TABLE_ROWS,
        "to the last row, no further"
    );
}

/// The system's close shortcut closes the settings window, then the tool window in front, one per press; a
/// workspace window in front (the mixer) leaves the shortcut to the app, which then closes.
#[test]
fn close_shortcut_closes_dialog_windows_first() {
    let mut app = App::new(None);
    app.state.raise(Win::Mixer);
    app.state.raise(Win::Tapper);
    app.open_settings(0);
    app.close_requested();
    assert!(
        !app.state.settings.open && app.state.z.contains(&Win::Tapper) && !app.want_exit,
        "only the settings window closed"
    );
    app.close_requested();
    assert!(
        !app.state.z.contains(&Win::Tapper) && !app.want_exit,
        "then the tapper"
    );
    assert_eq!(app.state.z.last(), Some(&Win::Mixer));
    app.close_requested();
    assert!(app.want_exit, "then the app");
}

#[test]
fn settings_window() {
    use crate::views::menus::{item_at, FILE_MENU};
    use crate::views::settings::{SAct, FILE, MIDI, NATIVE_HOST_CHECK, PLUGINS, PROJECT, TABS, THEME};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    let audio = (0..40)
        .find(|&i| item_at(FILE_MENU, i).is_some_and(|it| it.label == "Audio settings..."))
        .unwrap();
    app.menu_item(FILE_MENU, audio);
    assert!(app.state.settings.open);
    assert_eq!(app.state.settings.tab, 1);
    for i in 0..TABS.len() {
        frame(&mut app, &mut c, None);
        let r = hit_rect(&app, &Action::Settings(SAct::Tab(i)));
        click(&mut app, &mut c, r);
        assert_eq!(app.state.settings.tab, i);
    }
    let r = hit_rect(&app, &Action::Settings(SAct::Tab(MIDI)));
    click(&mut app, &mut c, r);
    // The MIDI page works (spec: ui/midi-settings.md Â§1): its checks toggle; what Haze has no use for is
    // greyed with its reason.
    let r = hit_rect(&app, &Action::Settings(SAct::Check("Soft takeover")));
    click(&mut app, &mut c, r);
    assert_eq!(app.state.message.as_deref(), Some("Soft takeover: on"));
    assert!(
        app.hits
            .iter()
            .any(|h| h.action == Action::Settings(SAct::Body)
                && h.hint == "Haze has no MIDI scripts")
    );
    assert!(
        app.hits
            .iter()
            .any(|h| h.action == Action::Settings(SAct::Number("Performance mode MIDI channel")))
    );
    let r = hit_rect(&app, &Action::Settings(SAct::Tab(FILE)));
    click(&mut app, &mut c, r);
    assert!(
        app.hits.iter().any(|h| matches!(
            h.action,
            Action::Settings(SAct::Combo("Ask for data folder", ..))
        )),
        "Ask for data folder works"
    );
    let r = hit_rect(&app, &Action::Settings(SAct::Tab(PROJECT)));
    click(&mut app, &mut c, r);
    app.state.settings.folded.extend([
        "System",
        "Language",
        "Undo history",
        "Hints and warnings",
        "Updates",
        "Miscellaneous",
    ]);
    frame(&mut app, &mut c, None);
    assert!(
        app.hits.iter().any(|h| matches!(
            h.action,
            Action::Settings(SAct::Combo("Timebase (PPQ)", ..))
        )),
        "the PPQ combo works"
    );
    app.state.settings.scroll = crate::views::settings::scroll_to_group(&app.state, "Advanced");
    frame(&mut app, &mut c, None);
    let adv = Action::Settings(SAct::Group("Advanced"));
    let r = hit_rect(&app, &adv);
    click(&mut app, &mut c, r);
    assert!(
        app.hits
            .iter()
            .any(|h| h.action == Action::Placeholder("Fast fade for choke groups")),
        "Advanced unfolded"
    );
    // The native host toggle shows only with `HAZE_NATIVE_SETTINGS` (`SettingsUi::native`); the
    // real-native-plugins toggle only while the native host is on too (off in tests).
    let shown = |app: &App, k| {
        app.hits
            .iter()
            .any(|h| h.action == Action::Settings(SAct::Check(k)))
    };
    let r = hit_rect(&app, &Action::Settings(SAct::Tab(PLUGINS)));
    for native in [false, true] {
        app.state.settings.native = native;
        click(&mut app, &mut c, r);
        assert_eq!(
            shown(&app, NATIVE_HOST_CHECK),
            native,
            "native host toggle shown: {native}"
        );
        if !session::native::enabled() {
            assert!(
                !shown(&app, crate::views::settings::NATIVE_FIRST_CHECK),
                "hidden"
            );
        }
    }
    // The working controls keep their actions.
    for (tab, live) in [
        (FILE, SAct::Button("Manage plugins")),
        (PLUGINS, SAct::Button("Add folder...")),
        (PLUGINS, SAct::Button("Scan for new plugins")),
        (PLUGINS, SAct::Check(crate::views::settings::COMBINE_CHECK)),
        (THEME, SAct::Preset(0)),
        (THEME, SAct::Button("Load theme...")),
        (THEME, SAct::Button("Reset")),
        (THEME, SAct::Button(crate::views::settings::SAVE_PRESET)),
        (THEME, SAct::Button(crate::views::settings::THEME_UNDO)),
        (THEME, SAct::Button(crate::views::settings::THEME_REDO)),
    ] {
        let r = hit_rect(&app, &Action::Settings(SAct::Tab(tab)));
        click(&mut app, &mut c, r);
        if !app
            .hits
            .iter()
            .any(|h| h.action == Action::Settings(live.clone()))
        {
            // Below the fold (the Theme page's tiles fill more than a 1080 px window): scroll to the end.
            app.wheel(0.0, -40.0, false, false);
            frame(&mut app, &mut c, None);
        }
        assert!(
            app.hits
                .iter()
                .any(|h| h.action == Action::Settings(live.clone())),
            "{live:?} works"
        );
    }
    let r = hit_rect(
        &app,
        &Action::Settings(SAct::Tab(crate::views::settings::SESSION)),
    );
    click(&mut app, &mut c, r);
    app.wheel(0.0, -3.0, false, false);
    assert!(app.state.settings.scroll > 0.0);
    frame(&mut app, &mut c, None);
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
        false,
        false,
    );
    assert!(!app.state.settings.open);
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::F10),
        false,
        false,
    );
    assert!(app.state.settings.open && app.state.settings.tab == MIDI);
}
