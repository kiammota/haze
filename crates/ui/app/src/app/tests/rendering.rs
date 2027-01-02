// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The whole window at one scale, for looking at text: `OS_TEXT_SHOT=<file.png> OS_TEXT_SHOT_SCALE=1.25`.
#[test]
fn text_shot() {
    let Some(out) = std::env::var_os("OS_TEXT_SHOT") else {
        return;
    };
    let scale: f32 = std::env::var("OS_TEXT_SHOT_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    let mut c = Canvas::new((1600.0 * scale) as u32, (900.0 * scale) as u32, scale)
        .expect("create test canvas");
    let mut app = App::new(None);
    app.invalidate();
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(std::path::Path::new(&out)).unwrap();
}

#[test]
fn monitor_shot() {
    let Some(out) = std::env::var_os("OS_MONITOR_SHOT") else {
        return;
    };
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    for mode in [crate::monitor::Mode::Spectrum, crate::monitor::Mode::Scope] {
        app.state.monitor = crate::monitor::Monitor::default();
        app.state.monitor.mode = mode;
        app.state.monitor.debug = true;
        let mut seed = 12345u32;
        let mut phase = 0.0f32;
        app.state.monitor.update(
            std::time::Instant::now(),
            48000,
            || (0.5, 0.42),
            |b| {
                for v in b.iter_mut() {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let noise = (seed >> 8) as f32 / 8388608.0 - 1.0;
                    phase += 0.05;
                    *v = 0.25 * phase.sin() + 0.1 * (phase * 7.3).sin() + 0.05 * noise;
                }
                9 + mode as u64
            },
        );
        app.invalidate();
        frame(&mut app, &mut c, None);
        let path = std::path::Path::new(&out).join(format!("{mode:?}.png"));
        c.pixmap.save_png(path).unwrap();
    }
}

/// A theme whose text is too faint on its surfaces gets a warning on the Theme page; Fix text changes only its text
/// colour so the text reads (spec: ui/theme-presets.md Â§D).
#[test]
fn faint_text_is_warned_and_fixed() {
    use crate::views::settings::{SAct, FIX_TEXT, THEME};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("lemon-theme-faint-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    THEME_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    let mut app = App::new(None);
    app.open_settings(THEME);
    app.settings_act(SAct::Preset(3));
    assert!(app.state.settings.unreadable.is_none());
    // Text the grey of the surfaces (with no Text adjustment moving it).
    let faint = theme::fl::set_key(
        theme::fl::DARK_TEXT,
        "TextColor",
        &theme::fl::colour_value("TextColor", theme::Color::rgb(0x2a2e30)).to_string(),
    );
    app.theme_edit(faint.clone());
    assert!(app.state.settings.unreadable.is_some());
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Settings(SAct::Button(FIX_TEXT)));
    click(&mut app, &mut c, r);
    assert!(app.state.settings.unreadable.is_none());
    let now = app.state.fl_text.clone().unwrap();
    assert_eq!(
        theme::fl::remove_key(&now, "TextColor"),
        theme::fl::remove_key(&faint, "TextColor")
    );
    frame(&mut app, &mut c, None);
    assert!(
        !app.hits
            .iter()
            .any(|h| h.action == Action::Settings(SAct::Button(FIX_TEXT))),
        "the warning is gone"
    );
    THEME_DIR.with(|d| *d.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// General settings â–¸ Animations (spec: ui/animations.md "Levels"): four levels, highest first, the current one
/// marked; a pick sets the level every animation reads, and the mixer's cables swing from Polished up.
#[test]
fn animations_combo_picks_a_level() {
    use crate::anim::Level;
    use crate::playlist::Mark;
    use crate::views::settings::{ANIMATIONS, APPEARANCE, SAct};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.open_settings(APPEARANCE);
    frame(&mut app, &mut c, None);
    assert_eq!(crate::anim::level(), Level::Playful, "the default");
    for (choice, want, swing) in [
        ("Subtle", Level::Subtle, false),
        ("Off", Level::Off, false),
        ("Polished", Level::Polished, true),
        ("Playful", Level::Playful, true),
    ] {
        let r = app
            .hits
            .iter()
            .rev()
            .find(|h| matches!(&h.action, Action::Settings(SAct::Combo(l, ..)) if *l == ANIMATIONS))
            .map(|h| h.rect)
            .expect("Animations works");
        click(&mut app, &mut c, r);
        let p = app.state.playlist.popup.as_ref().expect("a menu");
        assert_eq!(
            p.items.iter().map(|it| &*it.label).collect::<Vec<&str>>(),
            ["Playful", "Polished", "Subtle", "Off"]
        );
        let now = crate::anim::level().name();
        assert!(
            p.items
                .iter()
                .all(|it| it.mark == Mark::Radio(it.label == now)),
            "{now} is marked"
        );
        let i = p.items.iter().position(|it| it.label == choice).unwrap();
        let r = hit_rect(&app, &Action::PlPopup(i));
        click(&mut app, &mut c, r);
        assert_eq!(crate::anim::level(), want);
        assert_eq!(
            app.state.cables.borrow().animations(),
            swing,
            "{choice}: cables"
        );
        frame(&mut app, &mut c, None);
    }
}

/// A damage-region repaint must give the pixels of a full repaint (anti-aliased edges cut by
/// the damage rect may round by a level or two in tiny-skia's masked pipeline).
#[test]
fn partial_repaint_matches_full() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut b = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    app.state.z = vec![Win::Mixer, Win::ChannelRack];
    frame(&mut app, &mut a, None);

    // Move the rack and fade a fader, repainting only the damaged regions.
    let old = views::rack::bounds(&app.state);
    (app.state.wins[3].rect.x, app.state.wins[3].rect.y) = (700.0, 400.0);
    let new = views::rack::bounds(&app.state);
    if let Some(t) = app
        .state
        .session
        .project
        .project_mut_for_test()
        .mixer
        .iter_mut()
        .find(|t| t.index == 3)
    {
        t.volume = Some(0.35);
    }
    let col = app
        .hits
        .iter()
        .find(|h| h.action == Action::Fader(3))
        .map(|h| h.rect)
        .unwrap();
    frame(
        &mut app,
        &mut a,
        Some(old.union(&new).union(&col.outset(10.0))),
    );

    frame(&mut app, &mut b, None);
    let diffs: Vec<usize> = a
        .pixmap
        .data()
        .iter()
        .zip(b.pixmap.data())
        .enumerate()
        .filter(|(_, (x, y))| x.abs_diff(**y) > 3)
        .map(|(i, _)| i / 4)
        .collect();
    let w = 1920;
    let bbox = diffs.iter().fold((usize::MAX, usize::MAX, 0, 0), |m, &i| {
        (
            m.0.min(i % w),
            m.1.min(i / w),
            m.2.max(i % w),
            m.3.max(i / w),
        )
    });
    if !diffs.is_empty() {
        dump(&a, &b);
    }
    assert!(
        diffs.is_empty(),
        "{} differing pixels in x {}..{} y {}..{}",
        diffs.len(),
        bbox.0,
        bbox.2,
        bbox.1,
        bbox.3
    );
}

/// The ends of the Playlist's and Piano roll's horizontal thumbs zoom (spec: ui/scroll-bars.md Â§4): the dragged end
/// follows the mouse, the other end keeps its time, and the ends show the resize cursor.
#[test]
fn bar_ends_zoom() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let t = Scroll::PlaylistX;
    let ends = |app: &App, t: Scroll| {
        let b = app.bar(t).unwrap();
        let a = b.track.x + b.thumb_at(app.scroll_get(t));
        (a, a + b.thumb)
    };
    // Right end: dragged right it zooms out; the left end stays at the start.
    let (a0, b0) = ends(&app, t);
    let (cy, z0) = (app.bar(t).unwrap().track.cy(), app.state.playlist_bar_w);
    app.mouse_move((a0 + b0) / 2.0, cy);
    assert_eq!(
        app.cursor(),
        Cursor::Default,
        "the middle of the thumb scrolls"
    );
    app.mouse_move(b0 - 1.0, cy);
    assert_eq!(app.cursor(), Cursor::EwResize);
    assert_eq!(app.hint, BAR_EDGE_HINT);
    app.mouse_down();
    app.mouse_move(b0 + 59.0, cy);
    assert_eq!(app.cursor(), Cursor::EwResize, "kept while dragging");
    app.mouse_up();
    frame(&mut app, &mut c, None);
    let (a1, b1) = ends(&app, t);
    assert!(
        app.state.playlist_bar_w < z0,
        "zoomed out: {} -> {}",
        z0,
        app.state.playlist_bar_w
    );
    assert_eq!(app.scroll_get(t), 0.0);
    assert!(
        (a1 - a0).abs() < 0.5 && (b1 - (b0 + 60.0)).abs() < 1.0,
        "{a0}..{b0} -> {a1}..{b1}"
    );
    // Left end, scrolled to the middle: dragged right it zooms in; the right end keeps its time.
    let b = app.bar(t).unwrap();
    app.scroll_set(t, b.max / 2.0);
    frame(&mut app, &mut c, None);
    let (z1, (a2, b2)) = (app.state.playlist_bar_w, ends(&app, t));
    let stop = (app.scroll_get(t) + b.view) / z1;
    app.mouse_move(a2 + 1.0, cy);
    app.mouse_down();
    app.mouse_move(a2 + 41.0, cy);
    app.mouse_up();
    frame(&mut app, &mut c, None);
    let z2 = app.state.playlist_bar_w;
    let (a3, b3) = ends(&app, t);
    assert!(z2 > z1, "zoomed in: {z1} -> {z2}");
    assert!(
        ((app.scroll_get(t) + b.view) / z2 - stop).abs() < 0.01,
        "the right end keeps its time"
    );
    assert!(
        (a3 - (a2 + 40.0)).abs() < 1.0 && (b3 - b2).abs() < 1.0,
        "{a2}..{b2} -> {a3}..{b3}"
    );
    // The Piano roll's bar: while an end is dragged it keeps its length, so the end follows the mouse (with the
    // pattern inside the view the thumb is two thirds of the bar again after the release).
    app.state.z = vec![Win::PianoRoll];
    frame(&mut app, &mut c, None);
    let t = Scroll::PianoX;
    let (a4, b4) = ends(&app, t);
    let cy = app.bar(t).unwrap().track.cy();
    let z4 = app.state.piano.px_per_beat;
    app.mouse_move(b4 - 1.0, cy);
    assert_eq!(app.cursor(), Cursor::EwResize);
    app.mouse_down();
    app.mouse_move(b4 - 41.0, cy);
    frame(&mut app, &mut c, None);
    let (a5, b5) = ends(&app, t);
    assert!(
        (a5 - a4).abs() < 0.5 && (b5 - (b4 - 40.0)).abs() < 1.0,
        "{a4}..{b4} -> {a5}..{b5}"
    );
    app.mouse_up();
    assert_eq!(app.state.piano.bar_span, None);
    frame(&mut app, &mut c, None);
    assert!(
        app.state.piano.px_per_beat > z4,
        "zoomed in: {z4} -> {}",
        app.state.piano.px_per_beat
    );
    assert_eq!(app.scroll_get(t), 0.0, "the start stays");
    // Its left end, scrolled in: the end of the view keeps its time.
    let b = app.bar(t).unwrap();
    app.scroll_set(t, b.max / 2.0);
    frame(&mut app, &mut c, None);
    let ppb = |app: &App| app.state.piano.px_per_beat;
    let (z6, (a6, _)) = (ppb(&app), ends(&app, t));
    let stop = (app.scroll_get(t) + b.view) / z6;
    app.mouse_move(a6 + 1.0, cy);
    app.mouse_down();
    app.mouse_move(a6 - 29.0, cy);
    app.mouse_up();
    frame(&mut app, &mut c, None);
    assert!(ppb(&app) < z6, "zoomed out: {z6} -> {}", ppb(&app));
    assert!(
        ((app.scroll_get(t) + b.view) / ppb(&app) - stop).abs() < 0.01,
        "the right end keeps its time"
    );
}

/// A paint for an input can come before the next tick (Windows paints it at once). What is moving elsewhere paints
/// with it and goes on, rather than stop half way.
#[test]
fn a_paint_before_the_tick_keeps_what_moves() {
    let size = (1600, 900);
    let (mut c, mut whole) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    let button = hit_rect(&app, &Action::Metronome);
    crate::anim::set_clock(true);
    crate::anim::set_level(crate::anim::Level::Playful);
    app.mouse_move(button.cx(), button.cy());
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    crate::anim::advance(16);
    assert!(app.state.motion.borrow().moving(), "the button lights");
    // No tick: only a far corner is new.
    app.damage_rect(Rect::new(1500.0, 850.0, 10.0, 10.0));
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    assert!(app.state.motion.borrow().moving(), "it goes on");
    let mut frames = 0;
    while app.state.motion.borrow().moving() {
        crate::anim::advance(16);
        app.tick();
        let d = app.take_damage();
        frame_damage(&mut app, &mut c, d);
        frames += 1;
        assert!(frames < 60, "it ends");
    }
    frame(&mut app, &mut whole, None);
    assert_same(&c, &whole, "the button, lit");
    crate::anim::set_clock(false);
}

/// Look check for the dialogs in both designs: `OS_SHOT_DIR=dir cargo test -p app dialog_shots -- --ignored`.
#[test]
#[ignore]
fn dialog_shots() {
    use crate::dialog::{fake, spans, Answer, Kind, Msg, Then};
    let Some(out) = std::env::var_os("OS_SHOT_DIR") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    let mut c = Canvas::new(1280, 800, 1.0).expect("create test canvas");
    fake::live(true);
    let dir = std::env::temp_dir().join(format!("os_dialog_shots_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Drums")).unwrap();
    std::fs::create_dir_all(dir.join("Vocals")).unwrap();
    for (n, len) in [
        ("Club mix.flp", 48_213),
        ("Demo.flp", 9_120),
        ("Night drive.flp", 131_072),
        ("Sketch 3.flp", 2_048),
    ] {
        std::fs::write(dir.join(n), vec![0u8; len]).unwrap();
    }
    for name in ["citrus"] {
        let mut app = App::new(None);
        app.state.session.path = Some(dir.join("Demo.flp"));
        for (kind, title, text, buttons, tag) in [
            (
                Kind::Question,
                "Confirm",
                spans(&["Save the changes to ", "Demo.flp", " before closing?"]),
                &[Answer::Yes, Answer::No, Answer::Cancel][..],
                "question",
            ),
            (
                Kind::Warning,
                "Confirm save as",
                spans(&[
                    "",
                    "Demo.flp",
                    " already exists.\nDo you want to replace it?",
                ]),
                &[Answer::Yes, Answer::No][..],
                "warning",
            ),
            (
                Kind::Error,
                "Error",
                spans(&["The file doesn't exist or has been moved."]),
                &[Answer::Ok][..],
                "error",
            ),
            (
                Kind::Info,
                "Project not supported",
                spans(&[
                    "Haze cannot open ",
                    "Old.flp",
                    ".\n\nIt was saved by version 12.3, in an older file layout that Haze could not convert.",
                ]),
                &[Answer::Ok][..],
                "info",
            ),
        ] {
            let mut m = Msg::new(kind, title, text, buttons, Then::Nothing);
            // As in the app, the replace question starts on No.
            m.focus = usize::from(tag == "warning");
            app.show_msg(m);
            frame(&mut app, &mut c, None);
            app.mouse_move(-1.0, -1.0);
            frame(&mut app, &mut c, None);
            c.pixmap
                .save_png(out.join(format!("dialog_{name}_{tag}.png")))
                .unwrap();
            app.state.dialogs.clear();
            app.modal_changed();
        }
        app.save(true);
        frame(&mut app, &mut c, None);
        let row = hit_rect(&app, &Action::Dlg(crate::dialog::DHit::Row(3)));
        app.mouse_move(row.cx(), row.cy());
        frame(&mut app, &mut c, None);
        c.pixmap
            .save_png(out.join(format!("dialog_{name}_save.png")))
            .unwrap();
        app.state.dialogs.clear();
        app.file_dialog(
            crate::filedlg::FileDlg::new(
                crate::filedlg::Mode::Folder,
                "Add a plugin folder",
                "plugins",
                Then::PluginFolder,
            )
            .start(Some(&dir)),
        );
        frame(&mut app, &mut c, None);
        c.pixmap
            .save_png(out.join(format!("dialog_{name}_folder.png")))
            .unwrap();
        app.state.dialogs.clear();
        app.modal_changed();
    }
    fake::live(false);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The floating hint bar wraps a hint too long for a line instead of cutting it (macOS test of #61: "...right-click:
/// channel mer").
#[test]
fn hint_bar_wraps_long_hints() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.toolbar.hint_bar = true;
    // The hint bar's second line, with `text` as the message (the mouse over the bar, which has no hint).
    let second = |app: &mut App, c: &mut Canvas, text: &str| {
        app.state.message = Some(text.into());
        let r = views::toolbar::hint_bar_rect(&app.state);
        app.mouse_move(r.cx(), r.bottom() - 4.0);
        frame(app, c, None);
        let y0 = (r.y + 5.0 + c.line_height(ui::Font::new(14))) as u32;
        (r.x as u32 + 7..r.x as u32 + 300)
            .flat_map(|x| (y0 + 3..y0 + 12).map(move |y| (x, y)))
            .map(|(x, y)| c.pixmap.pixel(x, y).unwrap())
            .collect::<Vec<_>>()
    };
    let empty = second(&mut app, &mut c, "Short");
    let long = "Click: plugin window, Shift+click: rename, right-click: channel menu, drag: move the channel to another row";
    assert_ne!(
        second(&mut app, &mut c, long),
        empty,
        "the rest goes on the second line"
    );
}

/// A toolbar panel paints the same wherever the layout puts it in its row (spec: ui/toolbar-menu.md Â§8): the
/// transport moved from x 379 to the row's start is the same pixels, and its controls answer there, the tempo's
/// digits too.
#[test]
fn moved_panels_paint_the_same() {
    use crate::toolbar::{Layout, Panel};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.mouse_move(1300.0, 600.0);
    frame(&mut app, &mut c, None);
    let block = |c: &Canvas, x0: u32| {
        (0..40)
            .flat_map(|y| (0..192).map(move |x| (x, y)))
            .map(|(x, y)| c.pixmap.pixel(x0 + x, y).unwrap())
            .collect::<Vec<_>>()
    };
    let home = block(&c, 315);
    let (play, tempo) = (
        hit_rect(&app, &Action::Play),
        hit_rect(&app, &Action::Tempo),
    );
    let digits = app.state.tempo_digits.get();
    let mut l = Layout::classic();
    l.rows[0].retain(|&p| p != Panel::Transport);
    l.rows[0].insert(0, Panel::Transport);
    l.rows[0].retain(|&p| p != Panel::Bpm);
    l.rows[0].insert(1, Panel::Bpm);
    app.set_toolbar_layout(l);
    frame(&mut app, &mut c, None);
    assert!(block(&c, 4) == home, "the transport's pixels moved with it");
    assert_eq!(
        hit_rect(&app, &Action::Play),
        Rect {
            x: play.x - 311.0,
            ..play
        }
    );
    assert_eq!(
        hit_rect(&app, &Action::Tempo),
        Rect {
            x: tempo.x - 311.0,
            ..tempo
        }
    );
    assert_eq!(app.state.tempo_digits.get(), digits.map(|d| d - 311.0));
    // The hint moves from after Caption to after Transport and repaints at its new position.
    let _ = app.take_damage();
    app.damage_band(HINT_RECT);
    let panel = views::band_rect(&app.state, HINT_RECT);
    assert_eq!(
        panel,
        Rect {
            x: HINT_RECT.x + Panel::Transport.width() + Panel::Bpm.width() - Panel::Caption.width(),
            ..HINT_RECT
        }
    );
    let damage = app.take_damage().flatten().expect("rects");
    assert!(
        damage.iter().any(|r| r.contains(panel.x, panel.y)
            && r.contains(panel.right() - 1.0, panel.bottom() - 1.0)),
        "{damage:?}"
    );
}

/// The header's menus and switches as pictures, for looking (not an assertion): `OS_HEADER_SHOT=<folder>`.
#[test]
fn header_shot() {
    use crate::views::toolbar::Switch;
    use views::menus::{MENUS, PLUGINS_MENU, PROJECT_MENU, VIEW};
    let Some(out) = std::env::var_os("OS_HEADER_SHOT") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.set_pattern(1);
    // Kick on every beat, a clap on 2 and 4; two clips of the pattern.
    let note = |ch: u16, at: u32| Note {
        length: 48,
        ..Note::step(ch, at)
    };
    app.state.session.project.project_mut_for_test().patterns[0].notes = vec![
        note(0, 0),
        note(1, 96),
        note(0, 192),
        note(1, 288),
        note(0, 384),
        note(1, 480),
    ];
    crate::edit::playlist::arr_mut(&mut app.state.session).clips = vec![
        model::Clip::new(0, 768, 0, model::ClipSource::Pattern(1)),
        model::Clip::new(1536, 768, 2, model::ClipSource::Pattern(1)),
    ];
    let save = |app: &mut App, c: &mut Canvas, name: &str| {
        app.invalidate();
        frame(app, c, None);
        c.pixmap.save_png(out.join(format!("{name}.png"))).unwrap();
    };
    let entry = |m: usize, label: &str| {
        MENUS[m]
            .cols
            .iter()
            .flat_map(|(_, items)| items.iter())
            .position(|it| it.label == label)
            .unwrap()
    };
    save(&mut app, &mut c, "01_default");
    // The Toolbars menu on the hint panel.
    app.mouse_move(200.0, 20.0);
    app.mouse_down_right();
    app.mouse_up();
    save(&mut app, &mut c, "02_toolbars_menu");
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
        false,
        false,
    );
    // VIEW > Toolbars â–¸.
    frame(&mut app, &mut c, None);
    let view = hit_rect(&app, &Action::Menu(VIEW));
    click(&mut app, &mut c, view);
    let row = hit_rect(&app, &Action::MenuSub(VIEW, entry(VIEW, "Toolbars")));
    click(&mut app, &mut c, row);
    save(&mut app, &mut c, "03_view_toolbars");
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
        false,
        false,
    );
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
        false,
        false,
    );
    // Flat buttons, no separators, the hint bar, a button hovered.
    app.toolbar_switch(Switch::Flat);
    app.toolbar_switch(Switch::Separators);
    app.toolbar_switch(Switch::HintBar);
    frame(&mut app, &mut c, None);
    let save_btn = app
        .hits
        .iter()
        .find(|h| h.hint.starts_with("Save"))
        .map(|h| h.rect)
        .unwrap();
    app.mouse_move(save_btn.cx(), save_btn.cy());
    save(&mut app, &mut c, "04_flat_noseps_hintbar");
    app.toolbar_switch(Switch::Flat);
    app.toolbar_switch(Switch::Separators);
    app.toolbar_switch(Switch::HintBar);
    app.toolbar_switch(Switch::Hide);
    save(&mut app, &mut c, "05_hidden");
    app.toolbar_switch(Switch::Hide);
    // The clock in SMPTE and in B:B:T, a second and a half in.
    app.state.clock.mode = crate::clock::Mode::Smpte(4);
    save(&mut app, &mut c, "06_clock_smpte");
    app.state.clock.mode = crate::clock::Mode::Bar;
    app.state.clock.beat = true;
    let clock = hit_rect(&app, &Action::Clock);
    app.mouse_move(clock.cx(), clock.cy());
    app.mouse_down_right();
    app.mouse_up();
    save(&mut app, &mut c, "07_clock_menu");
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
        false,
        false,
    );
    app.state.clock = Default::default();
    // PLUGINS and PROJECT menus.
    frame(&mut app, &mut c, None);
    let add = hit_rect(&app, &Action::Menu(PLUGINS_MENU));
    click(&mut app, &mut c, add);
    save(&mut app, &mut c, "08_add_menu");
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
        false,
        false,
    );
    frame(&mut app, &mut c, None);
    let pats = hit_rect(&app, &Action::Menu(PROJECT_MENU));
    click(&mut app, &mut c, pats);
    save(&mut app, &mut c, "09_patterns_menu");
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
        false,
        false,
    );
    // The time signature dialog, then 3/8 in the piano roll.
    app.menu_item(PROJECT_MENU, entry(PROJECT_MENU, "Set time signature..."));
    save(&mut app, &mut c, "10_timesig_dialog");
    app.state.dialogs.clear();
    crate::timesig::set_start(&mut app.state, 1, 3, 8);
    app.act(Action::ShowMax(Win::PianoRoll));
    save(&mut app, &mut c, "11_piano_3_8");
    app.act(Action::ShowMax(Win::Playlist));
    save(&mut app, &mut c, "11b_playlist_3_8");
    // Split by channel, then the playlist.
    app.menu_item(PROJECT_MENU, entry(PROJECT_MENU, "Split by instrument"));
    save(&mut app, &mut c, "12_split_playlist");
    // PLUGINS > Automation clip and Audio clip.
    app.menu_item(PLUGINS_MENU, entry(PLUGINS_MENU, "Automation clip"));
    save(&mut app, &mut c, "13_automation_clip");
    app.menu_item(PLUGINS_MENU, entry(PLUGINS_MENU, "Audio clip"));
    save(&mut app, &mut c, "14_audio_clip");
    // The channel rack with pattern 1 in 3/8 (ui/channel-rack.md Â§23): lit to its length, grouped by the project's
    // beat; its mini roll over the pattern's bars; then the same in a 6/8 project.
    app.state.set_pattern(1);
    let sig = model::TimeMarker {
        kind: model::TimeMarker::SIGNATURE,
        numerator: 3,
        denominator: 8,
        ..model::TimeMarker::new(0, "3/8")
    };
    app.state.session.project.project_mut_for_test().patterns[0].markers = vec![sig];
    app.state.session.project.project_mut_for_test().patterns[0].length = None;
    crate::rack::run(
        &mut app,
        crate::rack::RCmd::SetFilter(crate::rack::Filter::All),
    );
    app.state.wins[3].rect.w = views::rack::DEFAULT_SIZE.0 + 320.0;
    app.state.raise(Win::ChannelRack);
    save(&mut app, &mut c, "15_rack_38");
    app.state.rack_roll_view = true;
    save(&mut app, &mut c, "16_rack_mini_38");
    app.state.rack_roll_view = false;
    app.state.session.project.project_mut_for_test().bar = Some((6, 2));
    save(&mut app, &mut c, "17_rack_project_68");
}
