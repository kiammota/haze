// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn allow_native_windows() -> crate::app::windows::policy::NativeAllowedOverride {
    crate::app::windows::policy::NativeAllowedOverride::force(true)
}

fn main_paint(app: &mut App) -> Option<Canvas> {
    let mut c = Canvas::new(1600, 900, 1.0).expect("create test canvas");
    app.invalidate();
    app.paint(&mut c, None);
    Some(c)
}

fn hit_of(hits: &[Hit], a: &Action) -> Option<Rect> {
    hits.iter().rev().find(|h| &h.action == a).map(|h| h.rect)
}

fn screen(app: &App, w: Win) -> &Screen {
    &app.screens
        .iter()
        .find(|d| d.0 == w)
        .expect("its surface")
        .1
}

/// The Mixer's Options â–¸ Detached works and is ticked while detached; unticked, the Mixer is back in the main window
/// where it was, as it was there.
#[test]
fn the_mixer_menu_detaches_and_reattaches() {
    let _native = allow_native_windows();
    let mut app = App::new(None);
    app.state.raise(Win::Mixer);
    let r = app.state.float_rect(Win::Mixer);
    let entry = |app: &App| {
        let m = crate::mixer::options_menu(&app.state, 0.0, 0.0);
        m.items
            .iter()
            .find(|i| i.label == "Detached")
            .map(|i| (i.enabled, i.mark, i.cmd.clone()))
            .expect("the entry")
    };
    let (enabled, mark, cmd) = entry(&app);
    assert_eq!((enabled, mark), (true, crate::playlist::Mark::Check(false)));
    assert_eq!(cmd, crate::playlist::Cmd::Detach(Win::Mixer, true));
    crate::playlist::run(&mut app, cmd);
    assert!(app.state.is_detached(Win::Mixer));
    assert_eq!(app.detached_windows(), vec![Win::Mixer]);
    assert_eq!(
        app.state.detached_size(Win::Mixer),
        Some((r.w, r.h)),
        "at the size it had"
    );
    assert_eq!(
        app.state.win_rect(Win::Mixer),
        Rect::new(0.0, 0.0, r.w, r.h),
        "its whole native window"
    );
    assert!(!app.state.is_max(Win::Mixer), "it floats in its own window");
    assert_eq!(
        app.state.z.last(),
        Some(&Win::Mixer),
        "brought to the front"
    );
    let (_, mark, cmd) = entry(&app);
    assert_eq!(
        (mark, cmd.clone()),
        (
            crate::playlist::Mark::Check(true),
            crate::playlist::Cmd::Detach(Win::Mixer, false)
        )
    );
    crate::playlist::run(&mut app, cmd);
    assert!(!app.state.is_detached(Win::Mixer) && app.detached_windows().is_empty());
    assert_eq!(app.state.win_rect(Win::Mixer), r, "back where it was");
}

/// Unticking Detached in the detached Mixer's own menu puts it back with the main window's mouse and hits intact.
#[test]
fn reattaching_from_its_own_window_keeps_the_main_surface() {
    let _native = allow_native_windows();
    let mut app = App::new(None);
    app.state.raise(Win::Mixer);
    app.set_detached(Win::Mixer, true);
    app.mouse_move(640.0, 480.0);
    app.hits.push(Hit {
        rect: Rect::new(1.0, 2.0, 3.0, 4.0),
        action: Action::Swallow,
        hint: "".into(),
        win: None,
        menu: 0,
        reveal: None,
    });
    let n = app.hits.len();
    app.on_surface(Win::Mixer, |a| {
        a.mouse_move(10.0, 10.0);
        crate::playlist::run(a, crate::playlist::Cmd::Detach(Win::Mixer, false));
    });
    assert!(!app.state.is_detached(Win::Mixer) && app.screens.is_empty());
    assert_eq!((app.mouse, app.hits.len()), ((640.0, 480.0), n));
}

/// Closing a detached window takes its native window away (it stays detached); showing it again brings it back.
#[test]
fn a_detached_window_follows_show_and_hide() {
    let _native = allow_native_windows();
    let mut app = App::new(None);
    app.state.raise(Win::Mixer);
    app.set_detached(Win::Mixer, true);
    app.act(Action::CloseWin(Win::Mixer));
    assert!(app.detached_windows().is_empty() && app.state.is_detached(Win::Mixer));
    app.state.raise(Win::Mixer);
    assert_eq!(app.detached_windows(), vec![Win::Mixer]);
}

/// Detached, the Mixer is painted in its own surface at (0, 0), not in the main window: its hits are that surface's,
/// and input given to that surface reaches them (its title bar asks the shell to move the native window), while the
/// main window's mouse stays where it was.
#[test]
fn a_detached_mixer_paints_and_takes_input_on_its_own_surface() {
    let _native = allow_native_windows();
    let mut app = App::new(None);
    app.state.raise(Win::Mixer);
    let Some(_) = main_paint(&mut app) else {
        return;
    };
    assert!(
        app.hits.iter().any(|h| h.win == Some(Win::Mixer)),
        "in the main window"
    );
    app.set_detached(Win::Mixer, true);
    main_paint(&mut app);
    assert!(
        !app.hits.iter().any(|h| h.win == Some(Win::Mixer)),
        "out of the main window"
    );
    assert!(
        app.detached_dirty(Win::Mixer),
        "its window has something to show"
    );

    let (w, h) = app.state.detached_size(Win::Mixer).unwrap();
    let mut c = Canvas::new(w as u32, h as u32, 1.0).unwrap();
    app.paint_detached(Win::Mixer, &mut c);
    assert!(!app.detached_dirty(Win::Mixer));
    let title = hit_of(&screen(&app, Win::Mixer).hits, &Action::WinDrag(Win::Mixer))
        .expect("the title bar");
    assert!(
        title.y < 30.0 && title.right() <= w,
        "at the window's top, inside it: {title:?}"
    );
    assert!(
        hit_of(&app.hits, &Action::WinDrag(Win::Mixer)).is_none(),
        "not among the main window's hits"
    );

    app.mouse_move(3.0, 3.0);
    let (x, y) = (title.cx(), title.cy());
    app.on_surface(Win::Mixer, |a| {
        a.mouse_move(x, y);
        a.mouse_down();
        assert_eq!(a.state.surface, Some(Win::Mixer));
    });
    assert_eq!(
        app.native,
        vec![(Win::Mixer, Native::Move)],
        "the window system moves it"
    );
    assert_eq!(app.mouse, (3.0, 3.0), "the main window's mouse is its own");
    assert_eq!(screen(&app, Win::Mixer).mouse, (x, y));
    assert_eq!(
        (app.state.surface, app.state.overlay_on),
        (None, Some(Win::Mixer))
    );
    assert!(
        app.detached_dirty(Win::Mixer),
        "input on it paints it again"
    );
    app.on_surface(Win::Mixer, App::mouse_up);
    app.native.clear();

    // Its frame's buttons work the native window.
    if let Some(m) = hit_of(&screen(&app, Win::Mixer).hits, &Action::MaxWin(Win::Mixer)) {
        app.on_surface(Win::Mixer, |a| {
            a.mouse_move(m.cx(), m.cy());
            a.mouse_down();
            a.mouse_up();
        });
        assert_eq!(app.native, vec![(Win::Mixer, Native::Maximize)]);
        assert!(!app.state.is_max(Win::Mixer));
    }
}

/// A popup opened from the detached Mixer is painted there, not in the main window; one opened from the main window
/// stays in the main window.
#[test]
fn popups_go_to_the_surface_they_were_opened_from() {
    let _native = allow_native_windows();
    let mut app = App::new(None);
    app.state.raise(Win::Mixer);
    app.set_detached(Win::Mixer, true);
    let (w, h) = app.state.detached_size(Win::Mixer).unwrap();
    let mut c = Canvas::new(w as u32, h as u32, 1.0).expect("create test canvas");
    app.paint_detached(Win::Mixer, &mut c);
    app.on_surface(Win::Mixer, |a| {
        a.mouse_move(w / 2.0, h / 2.0);
        a.mouse_down_right();
        a.mouse_up();
        a.state.playlist.popup = Some(crate::mixer::options_menu(&a.state, 20.0, 30.0));
    });
    main_paint(&mut app);
    assert!(app.overlays.is_empty(), "not in the main window");
    app.paint_detached(Win::Mixer, &mut c);
    assert!(
        !screen(&app, Win::Mixer).overlays.is_empty(),
        "in the Mixer's window"
    );

    app.state.playlist.popup = None;
    app.mouse_move(800.0, 600.0);
    app.mouse_down();
    app.mouse_up();
    assert_eq!(app.state.overlay_on, None);
    app.state.playlist.popup = Some(crate::mixer::options_menu(&app.state, 800.0, 600.0));
    main_paint(&mut app);
    assert!(!app.overlays.is_empty(), "in the main window");
}

/// The Channel rack detaches the same way: its window is the size of what it paints, it is laid out at that window's
/// top-left while painted or clicked there (and back at its place afterwards), and its resize edges and title bar
/// work the native window. The native window's size becomes the rack's.
#[test]
fn the_channel_rack_detaches_too() {
    let _native = allow_native_windows();
    let mut app = App::new(None);
    app.state.raise(Win::ChannelRack);
    let pos = (app.state.wins[3].rect.x, app.state.wins[3].rect.y);
    app.set_detached(Win::ChannelRack, true);
    let (w, h) = app.state.detached_size(Win::ChannelRack).unwrap();
    let area = views::rack::paint_area(&app.state);
    assert_eq!((w, h), (area.w, area.h));
    assert_eq!(
        app.detached_origin(Win::ChannelRack).map(|r| (r.x, r.y)),
        Some((area.x, area.y))
    );
    let mut c = Canvas::new(w as u32, h as u32, 1.0).expect("create test canvas");
    app.paint_detached(Win::ChannelRack, &mut c);
    assert_eq!(
        (app.state.wins[3].rect.x, app.state.wins[3].rect.y),
        pos,
        "its place in the main window is kept"
    );
    let sc = screen(&app, Win::ChannelRack);
    let title = hit_of(&sc.hits, &Action::WinDrag(Win::ChannelRack)).expect("the title bar");
    assert!(title.x < 40.0 && title.y < 30.0, "{title:?}");
    let corner = hit_of(
        &sc.hits,
        &Action::WinResize(Win::ChannelRack, EDGE_R | EDGE_B),
    )
    .expect("the corner");
    app.on_surface(Win::ChannelRack, |a| {
        a.mouse_move(corner.cx(), corner.cy());
        a.mouse_down();
    });
    assert_eq!(
        app.native,
        vec![(Win::ChannelRack, Native::Resize(EDGE_R | EDGE_B))]
    );
    assert!(app.drag.is_none(), "the window system resizes it");
    app.on_surface(Win::ChannelRack, App::mouse_up);
    main_paint(&mut app);
    assert!(
        !app.hits.iter().any(|h| h.win == Some(Win::ChannelRack)),
        "out of the main window"
    );

    app.set_detached_size(Win::ChannelRack, (w + 96.0, h + 40.0));
    assert_eq!(
        app.state.detached_size(Win::ChannelRack),
        Some((w + 96.0, h + 40.0)),
        "the rack takes its window's size"
    );
    app.set_detached(Win::ChannelRack, false);
    assert_eq!((app.state.wins[3].rect.x, app.state.wins[3].rect.y), pos);
}

/// A shortcut pressed while the detached Mixer's window has the keyboard acts there, and the box it opens (F2's
/// rename) is painted in that window, though the last click was in the main window. Pressed while the main window
/// has the keyboard, the box is the main window's.
#[test]
fn keyboard_popups_go_to_the_window_with_the_keyboard() {
    let _native = allow_native_windows();
    use crate::keys::{Key, NamedKey};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.raise(Win::Mixer);
    app.set_detached(Win::Mixer, true);
    let (w, h) = app.state.detached_size(Win::Mixer).unwrap();
    let mut c = Canvas::new(w as u32, h as u32, 1.0).expect("create test canvas");
    app.paint_detached(Win::Mixer, &mut c);
    assert_eq!(app.state.overlay_on, None, "no click in it yet");
    app.key_on(Some(Win::Mixer), &Key::Named(NamedKey::F2), false, false);
    assert!(
        app.state.playlist.edit.is_some(),
        "F2 renames the mixer track"
    );
    assert_eq!(app.state.overlay_on, Some(Win::Mixer));
    main_paint(&mut app);
    assert!(app.overlays.is_empty(), "not in the main window");
    app.paint_detached(Win::Mixer, &mut c);
    assert!(
        !screen(&app, Win::Mixer).overlays.is_empty(),
        "in the Mixer's window"
    );

    app.key_on(
        Some(Win::Mixer),
        &Key::Named(NamedKey::Escape),
        false,
        false,
    );
    assert!(app.state.playlist.edit.is_none());
    app.key_on(None, &Key::Named(NamedKey::F2), false, false);
    assert!(app.state.playlist.edit.is_some());
    assert_eq!(
        app.state.overlay_on, None,
        "opened with the main window's keyboard"
    );
}

/// A browser effect dragged out of the main window over the detached Mixer's window moves there (its ghost with it)
/// and drops into the slot under the cursor, though the main window, which the drag started in, gets the release.
#[test]
fn a_browser_effect_drops_into_a_detached_mixer() {
    let _native = allow_native_windows();
    use crate::views::browser::{rows, Item};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.plugins.effects = vec![crate::plugin_db::fake("Test FX", host::Kind::Effect)];
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.state.browser_tab = 2;
    app.state.browser_open.extend([
        "2:Plugin library/Effects".into(),
        "2:Plugin library/Effects/Other".into(),
    ]);
    app.state.raise(Win::Mixer);
    app.set_detached(Win::Mixer, true);
    let Some(_) = main_paint(&mut app) else {
        return;
    };
    let (w, h) = app.state.detached_size(Win::Mixer).unwrap();
    let mut c = Canvas::new(w as u32, h as u32, 1.0).unwrap();
    app.paint_detached(Win::Mixer, &mut c);
    let i = rows(&app.state)
        .iter()
        .position(|r| r.item == Item::Effect(0))
        .expect("effect row");
    let src = hit_of(&app.hits, &Action::BrowserRow(i)).expect("the browser row");
    let dst = hit_of(&screen(&app, Win::Mixer).hits, &Action::MixerArea).expect("the mixer");
    app.mouse_move(src.cx(), src.cy());
    app.mouse_down();
    app.mouse_move(src.cx() + 30.0, src.cy());
    assert!(app.cross_drag());
    assert_eq!(app.state.drag_on, None, "over the main window");
    app.on_surface(Win::Mixer, |a| a.mouse_move(dst.cx(), dst.cy()));
    assert_eq!(
        app.state.drag_on,
        Some(Win::Mixer),
        "over the Mixer's window"
    );
    assert!(app.detached_dirty(Win::Mixer), "its ghost is drawn there");
    app.paint_detached(Win::Mixer, &mut c);
    app.mouse_up_from(None);
    assert!(app.drag.is_none() && app.state.drag_on.is_none());
    let t = app.state.selected_mixer;
    assert_eq!(
        crate::edit::mixer::slot_name(&app.state.session, t, 0).as_deref(),
        Some("Test FX")
    );
}

/// A browser generator dragged onto the detached Channel rack's window adds a channel; dragged back over the main
/// window before the release, it drops there instead.
#[test]
fn a_browser_generator_drops_into_a_detached_rack() {
    let _native = allow_native_windows();
    use crate::views::browser::{rows, Item};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state
        .session
        .plugins
        .available
        .push(crate::plugin_db::fake("Test Synth", host::Kind::Instrument));
    let synth = app.state.session.plugins.available.len() - 1;
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.state.browser_tab = 2;
    app.state.browser_open.extend([
        "2:Plugin library/Generators".into(),
        "2:Plugin library/Generators/Other".into(),
    ]);
    app.state.raise(Win::ChannelRack);
    app.set_detached(Win::ChannelRack, true);
    let Some(_) = main_paint(&mut app) else {
        return;
    };
    let (w, h) = app.state.detached_size(Win::ChannelRack).unwrap();
    let mut c = Canvas::new(w as u32, h as u32, 1.0).unwrap();
    app.paint_detached(Win::ChannelRack, &mut c);
    let Some(i) = rows(&app.state)
        .iter()
        .position(|r| r.item == Item::Generator(synth))
    else {
        panic!("generator row")
    };
    let src = hit_of(&app.hits, &Action::BrowserRow(i)).expect("the browser row");
    let n = app.state.session.project.channels.len();
    let drag = |app: &mut App, back: bool| {
        app.mouse_move(src.cx(), src.cy());
        app.mouse_down();
        app.mouse_move(src.cx() + 30.0, src.cy());
        app.on_surface(Win::ChannelRack, |a| a.mouse_move(w / 2.0, h / 2.0));
        if back {
            app.mouse_move(src.cx() + 30.0, src.cy());
        }
        app.mouse_up_from(None);
    };
    drag(&mut app, true);
    assert_eq!(
        app.state.session.project.channels.len(),
        n,
        "dropped back on the browser"
    );
    drag(&mut app, false);
    assert_eq!(
        app.state.session.project.channels.len(),
        n + 1,
        "a new channel"
    );
}

/// A scroll-bar right-drag in the detached Mixer holds the cursor as in the main window: the moves the shell gives
/// that surface (`App::on`) scroll it, the main window's mouse stays put, and the release ends it.
#[test]
fn a_scroll_bar_holds_the_cursor_in_a_detached_window() {
    let _native = allow_native_windows();
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.raise(Win::Mixer);
    app.set_detached(Win::Mixer, true);
    app.set_detached_size(Win::Mixer, (500.0, 400.0));
    let mut c = Canvas::new(500, 400, 1.0).expect("create test canvas");
    app.paint_detached(Win::Mixer, &mut c);
    let Some(bar) = screen(&app, Win::Mixer).bars.first().cloned() else {
        panic!("the mixer's scroll bar")
    };
    app.mouse_move(3.0, 3.0);
    let (x, y) = (bar.track.cx(), bar.track.cy());
    app.on(Some(Win::Mixer), |a| {
        a.mouse_move(x, y);
        a.mouse_down_right();
    });
    assert!(app.cursor_locked(), "held");
    let probe = |a: &App| {
        format!(
            "{:?}",
            (
                a.scroll_get(bar.target),
                a.zoom_get(bar.target),
                a.rows_get(bar.target)
            )
        )
    };
    let before = probe(&app);
    for k in 1..=10 {
        let d = k as f32 * 8.0;
        app.on(Some(Win::Mixer), |a| a.mouse_move(x + d, y + d));
    }
    assert_eq!(app.mouse, (3.0, 3.0), "the main window's mouse is its own");
    assert_ne!(probe(&app), before, "it scrolled");
    app.mouse_up_from(Some(Win::Mixer));
    assert!(!app.cursor_locked());
}
