// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Opening the audio editor reuses the master instance; requesting a new one adds another.
#[test]
fn the_audio_editor_button_opens_tesla_on_the_master() {
    use crate::mixer::FxReq;
    use crate::edit::mixer::slot_name;
    use crate::plugins::HAZE_WAVE;
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(test_project());
    a.reset_hosted();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    let first = a.state.session.project.mixer[0]
        .slots
        .iter()
        .position(Option::is_none)
        .unwrap() as u8;
    a.audio_editor(0, false);
    assert_eq!(
        slot_name(&a.state.session, 0, first).as_deref(),
        Some(HAZE_WAVE)
    );
    assert!(
        a.state
            .session
            .fx_requests
            .iter()
            .any(|r| matches!(r, FxReq::Create { track: 0, slot, .. } if *slot == first))
    );
    a.state.session.fx_requests.clear();
    a.audio_editor(0, false);
    assert_eq!(
        a.state.session.fx_requests,
        vec![FxReq::Show {
            track: 0,
            slot: first
        }]
    );
    a.state.session.fx_requests.clear();
    a.audio_editor(0, true);
    let teslas = (0..10)
        .filter(|&k| slot_name(&a.state.session, 0, k).as_deref() == Some(HAZE_WAVE))
        .count();
    assert_eq!(teslas, 2);
}

/// A middle click on a browser sample selects its row and loads the sample into the selected channel, as "Send to
/// selected channel" does (spec: ui/browser.md Â§7); undo puts the old sample back.
#[test]
fn browser_middle_click_sends_a_sample() {
    use crate::views::browser::{rows, Item};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("os_middle_send_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("Grv Clap 03.wav");
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&p).unwrap(), 44100, &[0.0; 8])
        .unwrap();
    let path = p.to_string_lossy().into_owned();
    let mut app = App::new(None);
    app.state.browser_folders.push(dir.clone());
    app.state
        .browser_open
        .insert(crate::views::browser::disk_key(&dir));
    let r = (0..app.state.session.project.channels.len())
        .find(|&r| app.state.session.project.channels[r].kind.is_sampler())
        .unwrap();
    app.state.selected_channel = r;
    let before = app.state.session.project.channels[r].sample_path.clone();
    frame(&mut app, &mut c, None);
    let i = rows(&app.state)
        .iter()
        .position(|row| row.item == Item::Sample(path.clone()))
        .expect("sample row");
    let at = hit_rect(&app, &Action::BrowserRow(i));
    app.mouse_move(at.cx(), at.cy());
    app.mouse_down_middle();
    assert_eq!(
        app.state.session.project.channels[r].sample_path.as_deref(),
        Some(path.as_str())
    );
    assert_eq!(
        app.state.browser_sel.as_ref(),
        Some(&rows(&app.state)[i].key),
        "the row is selected"
    );
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    assert_eq!(
        app.state.session.project.channels[r].sample_path, before,
        "one undo step"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tempo_wheel_steps_and_clamps() {
    let mut canvas = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut canvas, None);
    let r = hit_rect(&app, &Action::Tempo);
    app.mouse_move(r.cx(), r.cy());
    app.set_tempo(120.5);
    app.wheel(0.0, 1.0, false, false);
    assert_eq!(app.state.tempo(), 121.5);
    app.wheel(0.0, -2.0, false, false);
    assert_eq!(app.state.tempo(), 119.5);
    for _ in 0..4 {
        app.wheel(0.0, 0.25, false, false);
    }
    assert_eq!(app.state.tempo(), 120.5);
    app.set_tempo(521.5);
    app.wheel(0.0, 2.0, false, false);
    assert_eq!(app.state.tempo(), 522.0);
    app.set_tempo(10.5);
    app.wheel(0.0, -2.0, false, false);
    assert_eq!(app.state.tempo(), 10.0);
}

#[test]
fn tempo_drag_locks_the_cursor() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut a, None);
    let r = hit_rect(&app, &Action::Tempo);
    let t0 = app.state.tempo();
    // On the whole number.
    let x = app.state.tempo_digits.get()[0] - 4.0;
    app.mouse_move(x, r.cy());
    frame(&mut app, &mut a, None);
    app.mouse_down();
    assert!(app.cursor_locked(), "tempo drags lock the cursor");
    app.mouse_move(x, r.cy() - 10.0);
    assert_eq!(app.state.tempo(), t0 + 10.0);
    app.mouse_up();
    assert!(!app.cursor_locked());
}

/// A right click on the tempo display opens its menu (spec: ui/tempo-menu.md Â§1), and its rows act.
#[test]
fn the_tempo_display_right_click_opens_its_menu() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Tempo);
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    app.mouse_up();
    let menu = app.state.playlist.popup.clone().expect("the tempo menu");
    assert!(menu.items.iter().any(|i| i.col), "two columns");
    let preset = menu
        .items
        .iter()
        .find(|i| i.label == "150 BPM")
        .expect("the presets");
    crate::playlist::run(&mut app, preset.cmd.clone());
    assert_eq!(app.state.tempo(), 150.0);
}

#[test]
fn tempo_drag_steps_by_the_digit_it_starts_on() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut a, None);
    let y = hit_rect(&app, &Action::Tempo).cy();
    let d = app.state.tempo_digits.get();
    assert!(d[0] < d[1] && d[1] < d[2], "{d:?}");
    let whole = d[0] - 4.0;
    for (x, step) in [
        (whole, 1.0),
        ((d[0] + d[1]) / 2.0, 0.1),
        ((d[1] + d[2]) / 2.0, 0.01),
        (d[2] + 2.0, 0.001),
    ] {
        app.state.set_tempo(130.0);
        frame(&mut app, &mut a, None);
        app.mouse_move(x, y);
        app.mouse_down();
        app.mouse_move(x, y - 3.0);
        app.mouse_up();
        let want = 130.0 + 3.0 * step;
        assert!(
            (app.state.tempo() - want).abs() < 1e-9,
            "from x {x}: {} vs {want}",
            app.state.tempo()
        );
    }
}

/// Holding a toolbar window button shows the theme's active face; releasing restores it.
#[test]
fn pressed_button_look() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut a, None);
    // A window button whose press changes nothing in the toolbar (the plugin picker would cover the screen).
    let act = Action::ToggleWin(Win::Browser);
    let r = hit_rect(&app, &act);
    let px = |c: &Canvas| {
        let mut out = vec![0u32; 1920 * 1080];
        c.copy_to_xrgb(&mut out);
        out[(r.cy() as usize + 9) * 1920 + r.cx() as usize]
    };
    let idle = px(&a);
    app.mouse_move(r.cx(), r.cy());
    frame(&mut app, &mut a, None);
    app.mouse_down();
    frame(&mut app, &mut a, None);
    let held = px(&a);
    let face = app.theme.colors.button.mix(app.theme.colors.accent, 0.16);
    let expected = (u32::from(face.r) << 16) | (u32::from(face.g) << 8) | u32::from(face.b);
    assert_eq!(held, expected, "active theme face while held");
    assert_ne!(held, idle, "the held button differs from idle");
    app.mouse_up();
    app.mouse_move(900.0, 900.0);
    frame(&mut app, &mut a, None);
    assert_eq!(px(&a), idle, "back to idle after release and moving away");
}

#[test]
fn buttons_act_on_release() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    // A button: nothing on the press, its work on the release over it.
    let r = hit_rect(&app, &Action::ToggleWin(Win::Browser));
    let shown = app.state.show_browser;
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    assert_eq!(app.state.show_browser, shown, "the press does nothing yet");
    app.mouse_up();
    assert_ne!(
        app.state.show_browser, shown,
        "the release over the button toggles it"
    );
    frame(&mut app, &mut c, None);
    // Moving off before the release lets it go.
    let r = hit_rect(&app, &Action::ToggleWin(Win::Browser));
    let shown = app.state.show_browser;
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    app.mouse_move(900.0, 600.0);
    app.mouse_up();
    assert_eq!(
        app.state.show_browser, shown,
        "a release off the button does nothing"
    );
    frame(&mut app, &mut c, None);
    // A menu opens on the press; its entry acts on the release.
    let m = hit_rect(&app, &Action::Menu(0));
    app.mouse_move(m.cx(), m.cy());
    app.mouse_down();
    assert_eq!(app.state.menu_open, Some(0), "the menu opens on the press");
    app.mouse_up();
    frame(&mut app, &mut c, None);
    let item = app
        .hits
        .iter()
        .find(|h| matches!(h.action, Action::MenuItem(0, _)))
        .map(|h| (h.action.clone(), h.rect))
        .unwrap();
    app.mouse_move(item.1.cx(), item.1.cy());
    app.mouse_down();
    assert_eq!(
        app.state.menu_open,
        Some(0),
        "the entry's press keeps the menu"
    );
    app.mouse_up();
    assert_eq!(
        app.state.menu_open, None,
        "the entry's release runs it and closes the menu"
    );
}

/// Wheel scrolls and zooms, scroll-bar drags and clip drags repaint only their window, and match a full repaint.
#[test]
fn scroll_repaint_matches_full() {
    scroll_repaint_in();
}

/// Popup menus appear over time and their highlight bar glides (spec: ui/animations.md Â§4.2). On its first frame
/// an opening menu isn't there yet; the shell ticks at animation rate while it appears, and each tick's partial
/// repaint matches a whole one; 120 ms on, the frame is the open menu, as painted with motions settled. The bar sets
/// off from its row toward the one the mouse went to, and gets there. At Off the menu is there at once.
#[test]
fn popup_menus_appear_by_time() {
    use crate::playlist::{Cmd, PItem, Popup};
    let size = (1280, 800);
    let (mut c, mut whole, mut want) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    // At Playful its captions go on entering (`captions_enter_and_the_menu_behind_goes_see_through`).
    crate::anim::set_level(crate::anim::Level::Polished);
    let mut app = App::new(None);
    let items = (0..8)
        .map(|i| PItem::new(format!("Entry number {i}"), Cmd::Nothing))
        .collect::<Vec<_>>();
    app.mouse_move(5.0, 790.0);
    frame(&mut app, &mut c, None);
    let before = c.pixmap.clone();
    crate::anim::set_clock(true);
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
    let area = hit_rect(&app, &Action::PlPopup(0)).union(&hit_rect(&app, &Action::PlPopup(7)));
    let px = |c: &Canvas, x: f32, y: f32| {
        c.pixmap
            .pixel(x as u32, y as u32)
            .map(|p| (p.red(), p.green(), p.blue()))
    };
    assert_eq!(
        px(&c, area.cx(), area.cy()),
        before
            .pixel(area.cx() as u32, area.cy() as u32)
            .map(|p| (p.red(), p.green(), p.blue())),
        "not there at first"
    );
    assert!(app.animating(), "it appears frame by frame");
    let mut frames = 0;
    while app.animating() {
        crate::anim::advance(16);
        assert!(app.tick(), "each tick repaints it");
        let d = app.take_damage();
        frame_damage(&mut app, &mut c, d);
        frame(&mut app, &mut whole, None);
        assert_same(&c, &whole, "a partial repaint of a frame of it");
        frames += 1;
        assert!(frames < 20, "it settles");
    }
    assert!((7..=10).contains(&frames), "about 120 ms: {frames} frames");
    let t = crate::anim::now();
    crate::anim::set_clock(false);
    frame(&mut app, &mut want, None);
    assert_same(&c, &want, "open, it is the settled menu");
    // The bar: the mouse goes from the first row to the last.
    crate::anim::set_clock_at(t);
    let (a, b) = (
        hit_rect(&app, &Action::PlPopup(0)),
        hit_rect(&app, &Action::PlPopup(7)),
    );
    app.mouse_move(a.cx(), a.cy());
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    crate::anim::advance(16);
    app.mouse_move(b.cx(), b.cy());
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    assert!(app.animating(), "the bar glides");
    // A row is lit when its right end (no text there) isn't as it is with the mouse away.
    let open = want.pixmap.clone();
    let rgb =
        |p: Option<tiny_skia::PremultipliedColorU8>| p.map(|p| (p.red(), p.green(), p.blue()));
    let lit = |c: &Canvas, r: Rect| {
        px(c, r.right() - 6.0, r.cy()) != rgb(open.pixel((r.right() - 6.0) as u32, r.cy() as u32))
    };
    assert!(lit(&c, a) && !lit(&c, b), "it sets off from the first row");
    for _ in 0..12 {
        crate::anim::advance(16);
        app.tick();
        let d = app.take_damage();
        frame_damage(&mut app, &mut c, d);
    }
    assert!(
        !app.animating() && lit(&c, b) && !lit(&c, a),
        "and gets to the last"
    );
    // At Off: there at once, in the plain look.
    crate::anim::set_level(crate::anim::Level::Off);
    app.state.playlist.popup = None;
    app.tick();
    app.state.playlist.popup = Some(Popup {
        x: 420.0,
        y: 320.0,
        items: (0..3)
            .map(|i| PItem::new(format!("Other {i}"), Cmd::Nothing))
            .collect(),
        sub: None,
        scroll: [0; 2],
    });
    app.invalidate();
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    assert!(!app.animating());
    crate::anim::set_clock(false);
    frame(&mut app, &mut want, None);
    assert_same(&c, &want, "at Off");
    crate::anim::set_level(crate::anim::Level::Playful);
}

/// The browser drag card follows the cursor with responsive critically-damped smoothing and a subtle
/// velocity-driven tilt (without pendulum swingback or overshoot), returning cleanly to 0 rad when stopped,
/// while logical cursor/drop coordinates remain 1:1. Every frame's partial repaint matches a whole frame.
#[test]
fn the_drag_card_follows_cursor_directly_without_swing_or_lag() {
    use crate::views::browser::{rows, Item};
    let size = (1600, 900);
    let (mut c, mut whole) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.plugins.effects = vec![crate::plugin_db::fake(
        "A long effect name",
        host::Kind::Effect,
    )];
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.state.browser_tab = 2;
    app.state.browser_open.extend([
        "2:Plugin library/Effects".into(),
        "2:Plugin library/Effects/Other".into(),
    ]);
    frame(&mut app, &mut c, None);
    let i = rows(&app.state)
        .iter()
        .position(|r| r.item == Item::Effect(0))
        .expect("effect row");
    let src = hit_rect(&app, &Action::BrowserRow(i));
    crate::anim::set_clock(true);
    let step = |app: &mut App, c: &mut Canvas, whole: &mut Canvas, what: &str| {
        crate::anim::advance(16);
        app.tick();
        let d = app.take_damage();
        frame_damage(app, c, d);
        frame(app, whole, None);
        assert_same(c, whole, what);
    };
    // Capture clean background canvas before dragging so we can track the rendered drag card's
    // actual pixel centroid within the card band and frame-to-frame pixel updates over time.
    let base_px = c.pixmap.data().to_vec();
    let card_pixel_centroid_x = |px: &[u8], card_y: f32| -> Option<f32> {
        let w = size.0 as usize;
        let y_lo = (card_y - 60.0).max(0.0) as usize;
        let y_hi = (card_y + 100.0).min(size.1 as f32) as usize;
        let (mut sum_x, mut count) = (0.0f64, 0usize);
        for (idx, (a, b)) in px
            .as_chunks::<4>()
            .0
            .iter()
            .zip(base_px.as_chunks::<4>().0.iter())
            .enumerate()
        {
            let py = idx / w;
            let px_x = idx % w;
            if py >= y_lo && py <= y_hi && px_x >= 220 && a != b {
                sum_x += px_x as f64;
                count += 1;
            }
        }
        (count > 0).then_some((sum_x / count as f64) as f32)
    };

    // Validate across Subtle, Polished, and Playful with realistic tick-before-CursorMoved interleaving:
    // position smooths perceptibly behind cursor during sweep, tilt grows proportionally with intensity level,
    // runtime scheduling stays active throughout deceleration/release, rendered pixels evolve smoothly every frame,
    // and both settle smoothly to 0 rad / cursor target with zero pendulum oscillation.
    let mut prev_max_tilt = 0.0f32;
    let mut prev_max_lag = 0.0f32;
    for level in [
        crate::anim::Level::Subtle,
        crate::anim::Level::Polished,
        crate::anim::Level::Playful,
    ] {
        crate::anim::set_level(level);
        app.mouse_move(src.cx(), src.cy());
        app.mouse_down();
        let (mut x, y) = (src.cx() + 30.0, src.cy() + 200.0);
        app.mouse_move(x, y);
        step(&mut app, &mut c, &mut whole, "picked up");

        let mut max_tilt = 0.0f32;
        let mut max_lag = 0.0f32;
        for f in 0..8 {
            x += 28.0;
            // Realistic runtime ordering: a tick ran 1 ms before the pointer event.
            crate::anim::advance(1);
            app.mouse_move(x, y);
            let ghost = app.state.browser_drag.as_ref().expect("active drag card");
            assert_eq!(
                (ghost.x, ghost.y),
                (x, y),
                "logical drop cursor remains 1:1"
            );
            step(&mut app, &mut c, &mut whole, "moving frame");
            let tilt = app.state.motion.borrow().drag_angle();
            let pose = app.state.motion.borrow_mut().drag_pose(app.state.screen);
            let lag = x - pose.x;
            assert!(
                (0.0..=8.5_f32.to_radians()).contains(&tilt),
                "{level:?} subtle clockwise lean: {tilt}"
            );
            assert!(
                lag >= -0.05,
                "{level:?} critically damped follow must not overshoot cursor: {lag}"
            );
            max_tilt = max_tilt.max(tilt);
            max_lag = max_lag.max(lag);
            if level == crate::anim::Level::Playful
                && f == 7
                && let Ok(dir) = std::env::var("HAZE_DRAG_SEQ_DIR")
            {
                let _ = c.pixmap.save_png(format!("{dir}/drag_sweep_peak.png"));
            }
        }
        assert!(
            max_tilt > prev_max_tilt,
            "{level:?} tilt ({max_tilt}) scales cleanly above previous ({prev_max_tilt})"
        );
        assert!(
            max_lag > prev_max_lag && max_lag > 2.0,
            "{level:?} visible inertia ({max_lag} px)"
        );
        prev_max_tilt = max_tilt;
        prev_max_lag = max_lag;

        // Stopping keeps runtime scheduling active (`needs_schedule` && `animating`),
        // returns smoothly to 0 rad without negative pendulum oscillation, and updates rendered card pixels each frame.
        let mut frames = 0;
        let mut prev_x = app.state.motion.borrow_mut().drag_pose(app.state.screen).x;
        let mut prev_cx =
            card_pixel_centroid_x(c.pixmap.data(), y).expect("visible drag card pixels");
        let mut prev_px = c.pixmap.data().to_vec();
        let mut pixel_frames_changed = 0usize;
        while app.animating() {
            assert!(
                app.needs_schedule(),
                "{level:?} runtime schedule stays active while settling"
            );
            step(&mut app, &mut c, &mut whole, "settling to neutral");
            let tilt = app.state.motion.borrow().drag_angle();
            let curr_x = app.state.motion.borrow_mut().drag_pose(app.state.screen).x;
            assert!(
                tilt >= -1e-4,
                "{level:?} no negative pendulum swingback: {tilt}"
            );
            assert!(
                curr_x >= prev_x - 0.05 && curr_x <= x + 0.05,
                "{level:?} monotonic settle: {curr_x}"
            );
            if c.pixmap.data() != prev_px.as_slice() {
                pixel_frames_changed += 1;
            }
            if let Some(cx) = card_pixel_centroid_x(c.pixmap.data(), y) {
                assert!(
                    cx >= prev_cx - 0.5,
                    "{level:?} rendered card centroid moves toward cursor: {prev_cx} -> {cx}"
                );
                prev_cx = cx;
            }
            if level == crate::anim::Level::Playful
                && frames == 1
                && let Ok(dir) = std::env::var("HAZE_DRAG_SEQ_DIR")
            {
                let _ = c.pixmap.save_png(format!("{dir}/drag_decel_mid.png"));
            }
            prev_px = c.pixmap.data().to_vec();
            prev_x = curr_x;
            frames += 1;
            assert!(
                frames < 60,
                "{level:?} critically damped settle ends promptly ({frames})"
            );
        }
        assert!(
            pixel_frames_changed >= 2,
            "{level:?} deceleration changed rendered pixels across multiple frames ({pixel_frames_changed})"
        );
        assert!(app.state.motion.borrow().drag_angle().abs() < 0.002);
        if level == crate::anim::Level::Playful
            && let Ok(dir) = std::env::var("HAZE_DRAG_SEQ_DIR")
        {
            let _ = c.pixmap.save_png(format!("{dir}/drag_settled_neutral.png"));
        }
        app.mouse_up();
        assert!(app.state.browser_drag.is_none());
        let mut release_frames = 0usize;
        while app.animating() {
            assert!(
                app.needs_schedule(),
                "{level:?} runtime schedule stays active during release"
            );
            step(&mut app, &mut c, &mut whole, "release settle");
            release_frames += 1;
            assert!(
                release_frames < 30,
                "{level:?} release settle completes promptly"
            );
        }
        assert!(
            release_frames >= 1,
            "{level:?} natural release transition runs across frames"
        );
        // Other tests can emit events on the process-wide UI bus concurrently.
        // Once the drag settles, this app must have no remaining local work.
        assert!(
            !app.has_damage(),
            "{level:?} no pending damage after settling"
        );
        assert!(
            !app.state.session.plugins.has_pending_sampler_precompute(),
            "{level:?} no pending sample work after settling"
        );
    }
    crate::anim::set_level(crate::anim::Level::Playful);
    crate::anim::set_clock(false);
}

/// Esc during a browser drag cancels it: the release drops nothing, and the card fades out cleanly in place
/// over ~80 ms without falling (instant at Level::Off). Each partial frame matches a full repaint.
#[test]
fn escape_cancels_a_browser_drag() {
    use crate::anim::Level;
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
    let n0 = crate::edit::playlist::clips(&app.state.session).len();
    crate::anim::set_clock(true);
    let step = |app: &mut App, c: &mut Canvas, whole: &mut Canvas, what: &str| {
        crate::anim::advance(16);
        app.tick();
        let d = app.take_damage();
        frame_damage(app, c, d);
        frame(app, whole, None);
        assert_same(c, whole, what);
    };
    for (level, fades) in [(Level::Playful, 4..=10), (Level::Off, 1..=1)] {
        crate::anim::set_level(level);
        app.mouse_move(src.cx(), src.cy());
        app.mouse_down();
        app.mouse_move(src.cx() + 30.0, src.cy());
        for k in 1..=10 {
            app.mouse_move(grid.x + 30.0 * k as f32, grid.y + 40.0);
            step(&mut app, &mut c, &mut whole, "a frame of the drag");
        }
        assert!(app.state.browser_drag.is_some(), "dragging");
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert!(
            app.state.browser_drag.is_none() && app.drag.is_none(),
            "cancelled"
        );
        let mut frames = 0;
        loop {
            app.mouse_move(grid.x + 300.0, grid.y + 60.0);
            step(&mut app, &mut c, &mut whole, "a frame of the cancel fade");
            frames += 1;
            if !app.animating() {
                break;
            }
            assert!(frames < 30, "cancel fade ends promptly");
        }
        assert!(
            fades.contains(&frames),
            "{level:?}: cancel fades cleanly in {frames} frames"
        );
        app.mouse_up();
        assert_eq!(
            crate::edit::playlist::clips(&app.state.session).len(),
            n0,
            "{level:?}: nothing dropped"
        );
    }
    crate::anim::set_level(Level::Playful);
    crate::anim::set_clock(false);
}

/// Scroll bars: left-drag scrolls one axis, right-drag both (piano roll), middle-drag grabs.
#[test]
fn scrollbar_drags() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    frame(&mut app, &mut c, None);
    let v = app.bar(Scroll::PianoY).unwrap();
    let h = app.bar(Scroll::PianoX).unwrap();
    // Left-drag the vertical thumb down.
    let y0 = app.scroll_get(Scroll::PianoY);
    let thumb_y = v.track.y + y0 / v.max * (v.track.h - v.thumb) + v.thumb / 2.0;
    app.mouse_move(v.track.cx(), thumb_y);
    app.mouse_down();
    app.mouse_move(v.track.cx(), thumb_y + 50.0);
    app.mouse_up();
    assert!(app.scroll_get(Scroll::PianoY) > y0 + 100.0, "scrolled down");
    assert_eq!(app.scroll_get(Scroll::PianoX), 0.0);
    frame(&mut app, &mut c, None);
    // Right-drag the horizontal bar: sideways scrolls, upward zooms in; vertical scroll stays.
    let (x1, y1, z1) = (
        app.scroll_get(Scroll::PianoX),
        app.scroll_get(Scroll::PianoY),
        app.state.piano.px_per_beat,
    );
    app.mouse_move(h.track.x + 5.0, h.track.cy());
    app.mouse_down_right();
    app.mouse_move(h.track.x + 105.0, h.track.cy());
    app.mouse_up();
    assert!(app.scroll_get(Scroll::PianoX) > x1, "sideways scroll");
    assert_eq!(app.state.piano.px_per_beat, z1);
    frame(&mut app, &mut c, None);
    app.mouse_move(h.track.x + 5.0, h.track.cy());
    app.mouse_down_right();
    app.mouse_move(h.track.x + 5.0, h.track.cy() - 60.0);
    app.mouse_up();
    assert!(
        app.state.piano.px_per_beat > z1 * 1.5,
        "zoomed in: {}",
        app.state.piano.px_per_beat
    );
    assert_eq!(app.scroll_get(Scroll::PianoY), y1);
    frame(&mut app, &mut c, None);
    // Middle-drag the grid: the content follows the mouse.
    let (x2, y2) = (
        app.scroll_get(Scroll::PianoX),
        app.scroll_get(Scroll::PianoY),
    );
    let g = app.piano_grid.unwrap();
    app.mouse_move(g.cx(), g.cy());
    app.mouse_down_middle();
    app.mouse_move(g.cx() + 30.0, g.cy() + 36.0);
    app.mouse_up();
    assert!((app.scroll_get(Scroll::PianoX) - (x2 - 30.0)).abs() < 0.5);
    assert!((app.scroll_get(Scroll::PianoY) - (y2 - 36.0)).abs() < 0.5);
    frame(&mut app, &mut c, None);
    // Right-drag the vertical bar (spec: ui/scroll-bars.md): up/down scrolls with the cursor held, sideways
    // does not scroll.
    let (x3, y3, row) = (
        app.scroll_get(Scroll::PianoX),
        app.scroll_get(Scroll::PianoY),
        app.state.piano.row_h,
    );
    let thumb = |app: &App| {
        let v = app.bar(Scroll::PianoY).unwrap();
        (
            v.track.cx(),
            v.track.y
                + app.scroll_get(Scroll::PianoY) / v.max * (v.track.h - v.thumb)
                + v.thumb / 2.0,
        )
    };
    let (tx, ty) = thumb(&app);
    app.mouse_move(tx, ty);
    app.mouse_down_right();
    assert!(app.cursor_locked());
    app.mouse_move(tx, ty + 20.0);
    app.mouse_up();
    assert!(app.scroll_get(Scroll::PianoY) > y3 + 20.0, "down scrolls");
    assert_eq!(
        (app.scroll_get(Scroll::PianoX), app.state.piano.row_h),
        (x3, row)
    );
    frame(&mut app, &mut c, None);
    // Sideways resizes the key rows around the view centre: right = taller, left = shorter.
    let g = app.piano_geom().unwrap().grid;
    let centre_key = |app: &App| (g.cy() - g.y + app.state.piano.scroll_y) / app.state.piano.row_h;
    let k0 = centre_key(&app);
    let (tx, ty) = thumb(&app);
    app.mouse_move(tx, ty);
    app.mouse_down_right();
    for i in 1..=6 {
        app.mouse_move(tx + 4.0 * i as f32, ty);
    }
    app.mouse_up();
    assert_eq!(
        app.state.piano.row_h,
        (row * 1.15f32.powi(2)).round(),
        "24 px right = two steps taller"
    );
    assert!(
        (centre_key(&app) - k0).abs() < 0.5,
        "centre key kept: {} vs {k0}",
        centre_key(&app)
    );
    frame(&mut app, &mut c, None);
    let (tx, ty) = thumb(&app);
    app.mouse_move(tx, ty);
    app.mouse_down_right();
    app.mouse_move(tx - 400.0, ty);
    app.mouse_up();
    assert_eq!(app.state.piano.row_h, piano::MIN_ROW);
    // Playlist: the same drag sets the track height in 2 px steps between the limits.
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let v = app.bar(Scroll::PlaylistY).unwrap();
    let (tx, ty) = (v.track.cx(), v.track.y + v.thumb / 2.0);
    let h0 = app.state.playlist.row_h;
    app.mouse_move(tx, ty);
    app.mouse_down_right();
    app.mouse_move(tx + 12.0, ty);
    app.mouse_up();
    let h1 = app.state.playlist.row_h;
    assert!(
        h1 > h0 && h1 % 2.0 == 0.0,
        "taller in 2 px steps: {h0} -> {h1}"
    );
    for (dx, want) in [
        (1000.0, crate::playlist::ROW_MAX),
        (-1000.0, crate::playlist::ROW_MIN),
    ] {
        frame(&mut app, &mut c, None);
        app.mouse_move(tx, ty);
        app.mouse_down_right();
        app.mouse_move(tx + dx, ty);
        app.mouse_up();
        assert_eq!(app.state.playlist.row_h, want);
    }
    // Bars without rows (channel rack, picker) only scroll.
    assert_eq!(app.rows_get(Scroll::RackY), None);
}

/// A drag in the channel rack's graph editor is one undo step, "Graph editor change velocity" on the velocity tab;
/// a press that changes nothing leaves none (spec: ui/undo-steps.md; FL parity audit 2026-11-08 found it missing).
#[test]
fn a_graph_editor_drag_is_one_undo_step() {
    let mut app = App::new(None);
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    app.state.raise(Win::ChannelRack);
    app.state.rack.graph_open = true;
    app.state.selected_channel = 0;
    let ch = app.state.session.project.channels[0].index;
    let n = app.state.pattern().max(1);
    crate::edit::patterns::pat_mut(&mut app.state.session, n)
        .notes
        .push(model::Note::step(ch, 0));
    frame(&mut app, &mut c, None);
    let area = hit_rect(&app, &Action::RackGraphArea);
    let x = hit_rect(&app, &Action::Step(0, 0)).cx();
    let vel = |app: &App| {
        app.state
            .session
            .project
            .pattern(n)
            .map(|p| p.notes[0].velocity)
    };
    let (before, steps) = (vel(&app), app.state.session.history.done());
    app.mouse_move(x, area.y + area.h * 0.9);
    app.mouse_down();
    app.mouse_move(x, area.y + area.h * 0.6);
    app.mouse_move(x, area.y + area.h * 0.4);
    app.mouse_up();
    assert_ne!(vel(&app), before);
    assert_eq!(
        (
            app.state.session.history.done(),
            app.state.session.history.newest_done()
        ),
        (steps + 1, Some("Graph editor change velocity"))
    );
    assert!(crate::history_ui::undo(&mut app.state).is_some());
    assert_eq!(vel(&app), before, "one step takes the whole drag back");
    app.state.set_pattern(n + 1);
    frame(&mut app, &mut c, None);
    let steps = app.state.session.history.done();
    app.mouse_move(x, area.y + area.h * 0.5);
    app.mouse_down();
    app.mouse_up();
    assert_eq!(
        (app.state.session.history.done(), vel(&app)),
        (steps, before),
        "a press in a pattern without steps changes nothing"
    );
}

/// A menu goes at once when a row is chosen, and the row stays a moment, fading with FL's time constant; Esc fades
/// the whole menu in 70 ms; the plugin palette opens over 180 ms (its rows after it at Playful) and closes in 120 ms
/// (spec: ui/animations.md Â§4.2, Â§4.3). Each frame's partial repaint matches a whole one, and the frame ends as it
/// was before. At Off all of it happens at once.
#[test]
fn closing_menus_and_the_palette_fade() {
    use crate::anim::Level;
    use crate::playlist::{self as pl, PItem, Popup};
    use crate::keys::{Key, NamedKey};
    let size = (1280, 800);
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
    app.mouse_move(5.0, 700.0);
    crate::anim::set_clock(true);
    // Paints until nothing moves, showing each frame to `each`; how many frames that took.
    fn settle(
        app: &mut App,
        c: &mut Canvas,
        whole: &mut Canvas,
        what: &str,
        mut each: impl FnMut(&Canvas),
    ) -> usize {
        let d = app.take_damage();
        frame_damage(app, c, d);
        each(c);
        let mut frames = 0;
        while app.animating() {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(app, c, d);
            frame(app, whole, None);
            assert_same(c, whole, what);
            each(c);
            frames += 1;
            assert!(frames < 60, "{what} ends");
        }
        frames
    }
    let open_menu = |app: &mut App| {
        let items = (0..8)
            .map(|i| PItem::new(format!("Item {i}"), pl::Cmd::Nothing))
            .collect();
        app.state.playlist.popup = Some(Popup {
            x: 400.0,
            y: 300.0,
            items,
            sub: None,
            scroll: [0; 2],
        });
        app.invalidate();
    };
    let sum = |p: Option<tiny_skia::PremultipliedColorU8>| {
        p.map_or(0, |p| {
            i32::from(p.red()) + i32::from(p.green()) + i32::from(p.blue())
        })
    };
    for (level, row_frames, esc_frames, pal_open, pal_close) in [
        (Level::Playful, 33..=38, 3..=6, 12..=17, 6..=9),
        (Level::Off, 0..=0, 0..=0, 0..=0, 0..=0),
    ] {
        crate::anim::set_level(level);
        app.invalidate();
        settle(&mut app, &mut c, &mut whole, "before", |_| {});
        let before = c.pixmap.clone();
        // Pixels of `r` not as they are in `b` (the hint line changes with the mouse, elsewhere).
        fn differs(c: &Canvas, b: &tiny_skia::Pixmap, r: Rect) -> usize {
            let (x0, y0, x1, y1) = (r.x as u32, r.y as u32, r.right() as u32, r.bottom() as u32);
            (y0..y1)
                .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                .filter(|&(x, y)| c.pixmap.pixel(x, y) != b.pixel(x, y))
                .count()
        }

        // Choosing a row.
        open_menu(&mut app);
        settle(&mut app, &mut c, &mut whole, "opening", |_| {});
        let (row, other) = (
            hit_rect(&app, &Action::PlPopup(2)),
            hit_rect(&app, &Action::PlPopup(6)),
        );
        app.mouse_move(row.right() - 6.0, row.cy());
        settle(&mut app, &mut c, &mut whole, "the bar moving", |_| {});
        let spot = ((row.right() - 6.0) as u32, row.cy() as u32);
        let far = ((other.right() - 6.0) as u32, other.cy() as u32);
        let lit = sum(c.pixmap.pixel(spot.0, spot.1));
        let base = sum(before.pixel(spot.0, spot.1));
        assert_ne!(lit, base, "the row is lit");
        app.mouse_down();
        app.mouse_up();
        assert!(
            app.state.playlist.popup.is_none(),
            "choosing closes the menu at once"
        );
        let mut seen = Vec::new();
        let mut rest = Vec::new();
        let frames = settle(&mut app, &mut c, &mut whole, "the chosen row fading", |c| {
            seen.push((sum(c.pixmap.pixel(spot.0, spot.1)) - base) as f32 / (lit - base) as f32);
            rest.push(sum(c.pixmap.pixel(far.0, far.1)));
        });
        assert!(
            row_frames.contains(&frames),
            "the ghost's length at {level:?}: {frames} frames"
        );
        let far_base = sum(before.pixel(far.0, far.1));
        assert!(
            rest.iter().all(|&v| v == far_base),
            "the rest of the menu goes at once: {rest:?}"
        );
        if level == Level::Playful {
            assert!(
                seen[0] > 0.9,
                "the row is there on the first frame: {seen:?}"
            );
            assert!(
                (0.5..0.72).contains(&seen[4]),
                "about 60 % at 64 ms: {seen:?}"
            );
            assert!(
                (0.13..0.3).contains(&seen[14]),
                "about 20 % at 224 ms: {seen:?}"
            );
            assert!(
                seen.windows(2).all(|w| w[1] <= w[0] + 0.01),
                "it only fades: {seen:?}"
            );
        }
        assert_eq!(
            differs(&c, &before, row.union(&other)),
            0,
            "the ghost leaves nothing behind"
        );

        // Sent away with Esc.
        open_menu(&mut app);
        settle(&mut app, &mut c, &mut whole, "opening", |_| {});
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert!(app.state.playlist.popup.is_none(), "Esc closes the menu");
        let frames = settle(&mut app, &mut c, &mut whole, "a menu fading away", |_| {});
        assert!(
            esc_frames.contains(&frames),
            "the fade's length at {level:?}: {frames} frames"
        );
        assert_eq!(
            differs(&c, &before, row.union(&other)),
            0,
            "the closed menu leaves nothing behind"
        );

        // The palette.
        app.mouse_move(300.0, 200.0);
        settle(&mut app, &mut c, &mut whole, "the mouse", |_| {});
        let before = c.pixmap.clone();
        app.toggle_plugin_palette();
        let frames = settle(&mut app, &mut c, &mut whole, "the palette opening", |_| {});
        assert!(
            pal_open.contains(&frames),
            "the palette's opening at {level:?}: {frames} frames"
        );
        let pal_rect = crate::views::plugin_palette::bounds(&app.state);
        assert!(
            hit_rect(&app, &Action::CloseWin(Win::PluginPalette)).w > 0.0,
            "it is there"
        );
        app.toggle_plugin_palette();
        assert!(!app.state.shown(Win::PluginPalette), "it closes at once");
        let frames = settle(&mut app, &mut c, &mut whole, "the palette closing", |_| {});
        assert!(
            pal_close.contains(&frames),
            "the palette's closing at {level:?}: {frames} frames"
        );
        let n = differs(&c, &before, pal_rect);
        assert_eq!(n, 0, "the closed palette leaves nothing behind");
    }
    crate::anim::set_level(Level::Polished);
    crate::anim::set_clock(false);
}
