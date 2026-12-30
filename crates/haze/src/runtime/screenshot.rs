// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Offscreen `--screenshot` and `OS_BENCH` CLI mode, isolated from the interactive event loop.

use std::time::Instant;

use ::app::app::App;
use ::app::*;
use ui::Canvas;

/// `haze --screenshot out.png [--view playlist|mixer|piano|none] [--pattern N] [--channel I] [--no-rack] [--browser-tab N] [--browser-width PX] [--browser-menu] [--browser-search TEXT] [--browser-folder DIR[|SUB]] [project.flp]`:
/// paint one 1920×1080 frame offscreen (used to compare with reference measurements, and for the README's screenshots
/// with `--float`, `--rack-pos`, `--rack-all`, `--rack-scroll` and `--insert`).
pub(crate) fn run(args: &[String]) {
    let mut out = None;
    let mut view = "playlist".to_string();
    let mut rack = true;
    let mut browser = true;
    let mut rack_w: Option<f32> = None;
    let mut rack_roll = false;
    let mut browser_tab: Option<usize> = None;
    let mut browser_w: Option<f32> = None;
    let mut browser_menu = false;
    let mut browser_search: Option<String> = None;
    let mut browser_folder: Option<String> = None;
    let mut menu: Option<usize> = None;
    let mut plugin_menu: Option<plugin_menu::Target> = None;
    let mut import_midi: Option<(String, bool)> = None;
    let mut settings: Option<usize> = None;
    let mut info_edit: Option<usize> = None;
    let mut clicks: Vec<(f32, f32, bool, [bool; 3])> = Vec::new();
    let mut wheels: Vec<(f32, f32, f32)> = Vec::new();
    let mut lane: Option<usize> = None;
    let mut lane_menu = false;
    let mut pans: Option<Vec<f32>> = None;
    let mut path = None;
    let mut mouse: Option<(f32, f32)> = None;
    let mut pattern = None;
    let mut channel = None;
    let mut win_rect: Option<ui::Rect> = None;
    let mut theme: Option<std::path::PathBuf> = None;
    let mut scale = 1.0f32;
    let mut size: Option<(u32, u32)> = None;
    let mut bar_w: Option<f32> = None;
    let mut wait = false;
    let mut perf = false;
    let mut cpu_view: Option<String> = None;
    let mut floats: Vec<(::app::app::Win, ui::Rect)> = Vec::new();
    let mut rack_pos: Option<(f32, f32)> = None;
    let mut insert: Option<u16> = None;
    let mut rack_h: Option<f32> = None;
    let mut rack_scroll: Option<f32> = None;
    let mut rack_all = false;

    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--screenshot" => out = it.next().cloned(),
            "--theme" => theme = it.next().map(std::path::PathBuf::from),
            "--scale" => {
                scale = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .filter(|s: &f32| *s >= 0.5 && *s <= 4.0)
                    .unwrap_or(1.0)
            }
            "--view" => view = it.next().cloned().unwrap_or_default(),
            "--no-rack" => rack = false,
            "--no-browser" => browser = false,
            "--rack-roll" => rack_roll = true,
            "--browser-menu" => browser_menu = true,
            "--browser-search" => browser_search = it.next().cloned(),
            "--browser-folder" => browser_folder = it.next().cloned(),
            "--browser-tab" => browser_tab = it.next().and_then(|v| v.parse().ok()),
            "--browser-width" => browser_w = it.next().and_then(|v| v.parse().ok()),
            "--plugin-menu" => {
                plugin_menu = Some(match it.next().map(String::as_str) {
                    Some("gen") => plugin_menu::Target::Gen(None),
                    Some("fx") => plugin_menu::Target::Fx(None),
                    _ => plugin_menu::Target::All,
                })
            }
            a @ ("--import-midi" | "--import-midi-piano") => {
                import_midi = it.next().map(|p| (p.clone(), a == "--import-midi-piano"))
            }
            "--mouse" => {
                let v: Vec<f32> = it
                    .next()
                    .map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect())
                    .unwrap_or_default();
                if let [x, y] = v[..] {
                    mouse = Some((x, y));
                }
            }
            a @ ("--click" | "--rclick") => {
                let right = a == "--rclick";
                let arg = it.next().cloned().unwrap_or_default();
                let v: Vec<f32> = arg.split(',').filter_map(|n| n.parse().ok()).collect();
                let held = |k: &str| {
                    arg.split(',')
                        .nth(2)
                        .is_some_and(|m| m.split('+').any(|p| p == k))
                };
                if let [x, y] = v[..] {
                    clicks.push((x, y, right, [held("ctrl"), held("shift"), held("alt")]));
                }
            }
            "--wheel" => {
                let v: Vec<f32> = it
                    .next()
                    .map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect())
                    .unwrap_or_default();
                if let [x, y, dy] = v[..] {
                    wheels.push((x, y, dy));
                }
            }
            "--lane" => lane = it.next().and_then(|v| v.parse().ok()),
            "--pans" => {
                pans = it
                    .next()
                    .map(|v| v.split(',').filter_map(|p| p.parse().ok()).collect())
            }
            "--settings" => settings = it.next().and_then(|v| v.parse().ok()),
            "--info-edit" => info_edit = it.next().and_then(|v| v.parse().ok()),
            "--lane-menu" => lane_menu = true,
            "--menu" => menu = it.next().and_then(|v| v.parse().ok()),
            "--rack-width" => rack_w = it.next().and_then(|v| v.parse().ok()),
            "--pattern" => pattern = it.next().and_then(|v| v.parse().ok()),
            "--channel" => channel = it.next().and_then(|v| v.parse().ok()),
            "--size" => {
                if let Some((w, h)) = it.next().and_then(|v| v.split_once('x')) {
                    size = w.parse().ok().zip(h.parse().ok());
                }
            }
            "--bar-w" => bar_w = it.next().and_then(|v| v.parse().ok()),
            "--wait" => wait = true,
            "--perf" => perf = true,
            "--cpu" => cpu_view = it.next().cloned(),
            "--win" => {
                let v: Vec<f32> = it
                    .next()
                    .map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect())
                    .unwrap_or_default();
                if let [x, y, w, h] = v[..] {
                    win_rect = Some(ui::Rect::new(x, y, w, h));
                }
            }
            "--float" => {
                if let Some((name, r)) = it.next().and_then(|v| v.split_once(':')) {
                    let win = match name {
                        "playlist" => Some(::app::app::Win::Playlist),
                        "mixer" => Some(::app::app::Win::Mixer),
                        "piano" => Some(::app::app::Win::PianoRoll),
                        _ => None,
                    };
                    let v: Vec<f32> = r.split(',').filter_map(|n| n.parse().ok()).collect();
                    if let (Some(win), [x, y, w, h]) = (win, &v[..]) {
                        floats.push((win, ui::Rect::new(*x, *y, *w, *h)));
                    }
                }
            }
            "--rack-pos" => {
                let v: Vec<f32> = it
                    .next()
                    .map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect())
                    .unwrap_or_default();
                if let [x, y, ..] = v[..] {
                    rack_pos = Some((x, y));
                }
                if let [_, _, w, h] = v[..] {
                    rack_w = Some(w);
                    rack_h = Some(h);
                }
            }
            "--rack-all" => rack_all = true,
            "--rack-scroll" => rack_scroll = it.next().and_then(|v| v.parse().ok()),
            "--insert" => insert = it.next().and_then(|v| v.parse().ok()),
            other => path = Some(std::path::PathBuf::from(other)),
        }
    }

    let mut app = App::new(path);
    let rack_slot = ::app::app::Win::ChannelRack
        .slot()
        .expect("the channel rack has a window slot");
    if let Some(i) = insert {
        app.state.selected_mixer = i;
        app.state.mixer_scroll = (f32::from(i.saturating_sub(18)) * views::mixer::STRIP_W).max(0.0);
    }
    match theme {
        Some(t) if t.as_os_str() == "default" => {
            app.theme = theme::Theme::default();
            theme::set_current(&app.theme.colors);
        }
        Some(t) => app.load_theme_file_ex(&t, false),
        None => {}
    }
    if let Some(p) = pattern {
        app.state.set_pattern(p);
    }
    if let Some(c) = channel {
        app.state.selected_channel = c;
    }
    app.state.show_browser = browser;
    if let Some(t) = browser_tab {
        app.state.browser_tab = t.min(3);
    }
    if let Some(w) = browser_w {
        app.state.browser_w = w;
    }
    if let Some(f) = browser_folder {
        let (dir, sub) = f.split_once('|').unwrap_or((&f, ""));
        let dir = std::path::PathBuf::from(dir);
        let mut key = views::browser::disk_key(&dir);
        app.state.browser_open.insert(key.clone());
        for part in sub.split('/').filter(|p| !p.is_empty()) {
            key = format!("{key}/{part}");
            app.state.browser_open.insert(key.clone());
        }
        app.state.browser_sel = Some(key);
        app.state.browser_folders.push(dir);
    }
    if let Some(q) = browser_search {
        app.state.browser_search = q;
        app.state.browser_search_focus = true;
    }
    if browser_menu {
        app.act(::app::app::Action::BrowserMenu);
    }
    app.state.z = match view.as_str() {
        "mixer" => vec![::app::app::Win::Mixer],
        "piano" => vec![::app::app::Win::PianoRoll],
        "none" => vec![],
        _ => vec![::app::app::Win::Playlist],
    };
    for (w, _) in &floats {
        if !app.state.z.contains(w) {
            app.state.z.push(*w);
        }
    }
    if let Some(p) = rack_pos {
        let rect = &mut app.state.wins[rack_slot].rect;
        (rect.x, rect.y) = p;
    }
    if rack {
        app.state.z.push(::app::app::Win::ChannelRack);
    }
    app.state.rack_roll_view = rack_roll;
    app.state.menu_open = menu;
    app.load_plugins();
    if let Some(t) = settings {
        app.open_settings(t);
    }
    if let Some(i) = info_edit {
        use views::settings::InfoField as F;
        app.info_act([F::Title, F::Author, F::Genre, F::Comments, F::Url][i.min(4)]);
    }
    app.state.lane_menu = lane_menu;
    for (i, v) in pans.iter().flatten().enumerate() {
        app.state.set_knob(knobs::KnobId::MixPan(i as u16 + 1), *v);
    }
    if let Some(i) = lane {
        app.state.piano.lane = piano::Lane::ALL[i.min(piano::Lane::ALL.len() - 1)];
    }
    if let Some(target) = plugin_menu {
        let (w, h) = app.state.screen;
        app.open_plugin_palette(
            target,
            (
                (w / 2.0 - ::app::plugin_palette::W / 2.0).round(),
                (h / 4.0).round(),
            ),
            None,
        );
    }
    if let Some((p, piano)) = import_midi {
        app.alt = true;
        app.midi_file_chosen(p.into(), piano);
        app.alt = false;
    }
    if let Some(w) = rack_w {
        app.state.wins[rack_slot].rect.w = w;
    }
    if let Some(h) = rack_h {
        app.state.wins[rack_slot].rect.h = h;
    }
    if rack_all {
        rack::set_filter(&mut app.state.session, rack::Filter::All);
    }
    if let Some(r) = rack_scroll {
        app.state.rack_scroll = r * views::rack::ROW_H;
    }
    if let Some(w) = app
        .state
        .z
        .first()
        .copied()
        .filter(|w| w.slot().is_some() && *w != ::app::app::Win::ChannelRack)
    {
        let ws = &mut app.state.wins[w.slot().unwrap_or(0)];
        match win_rect {
            Some(r) => {
                ws.rect = r;
                ws.maxed = false;
            }
            None => ws.maxed = true,
        }
    }
    let mut keys_h = 744.0;
    for (w, r) in &floats {
        if let Some(slot) = w.slot() {
            let ws = &mut app.state.wins[slot];
            ws.rect = *r;
            ws.maxed = false;
            ws.mini = false;
        }
        if *w == ::app::app::Win::PianoRoll {
            keys_h = (r.h - 280.0).max(100.0);
        }
    }
    if app.state.shown(::app::app::Win::PianoRoll) {
        piano::center_keys(&mut app.state, keys_h);
    }
    if let Some(w) = bar_w {
        app.state.playlist_bar_w = w;
    }
    let started = Instant::now();
    while wait && app.loading() && started.elapsed().as_secs() < 120 {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if perf {
        app.act(::app::app::Action::ToggleWin(::app::app::Win::Perf));
    }
    if let Some(v) = cpu_view {
        app.state.cpu.fps_view = v == "fps";
        app.state.cpu.misc = v == "misc";
        app.state.cpu.update(Instant::now(), None, 0, 0, 0);
    }
    app.state.message = None;
    let (w, h) = size.unwrap_or((
        (1920.0 * scale).round() as u32,
        (1080.0 * scale).round() as u32,
    ));
    ::app::anim::set_level(::app::anim::Level::Off);
    let mut canvas = Canvas::new(w, h, scale).expect("canvas");
    app.paint(&mut canvas, None);
    for (x, y, dy) in wheels {
        app.mouse_move(x, y);
        app.wheel(0.0, dy, false, false);
        app.paint(&mut canvas, None);
    }
    for (x, y, right, [ctrl, shift, alt]) in clicks {
        (app.ctrl, app.shift, app.alt) = (ctrl, shift, alt);
        app.mouse_move(x, y);
        if right {
            app.mouse_down_right();
        } else {
            app.mouse_down();
        }
        app.mouse_up();
        app.paint(&mut canvas, None);
    }
    if let Some((x, y)) = mouse {
        app.mouse_move(x, y);
        app.paint(&mut canvas, None);
    }
    if std::env::var_os("OS_BENCH").is_some() {
        run_benchmarks(&mut app, &mut canvas);
    }
    canvas
        .pixmap
        .save_png(out.expect("--screenshot needs a path"))
        .expect("write png");
    drop(app);
    plugins::sweep_retired();
}

fn run_benchmarks(app: &mut App, canvas: &mut Canvas) {
    let t0 = Instant::now();
    for _ in 0..20 {
        app.paint(canvas, None);
    }
    eprintln!("paint: {:.2} ms/frame", t0.elapsed().as_secs_f64() * 50.0);
    let (cw, ch) = (
        canvas.pixmap.width() as usize,
        canvas.pixmap.height() as usize,
    );
    let mut buf = vec![0u32; cw * ch];
    let tc = Instant::now();
    for _ in 0..20 {
        canvas.copy_region_to_xrgb(&mut buf, (0, 0, cw, ch));
    }
    eprintln!(
        "  full present copy: {:.2} ms/frame",
        tc.elapsed().as_secs_f64() * 50.0
    );
    for (name, r) in [
        (
            "rack-sized damage",
            ui::Rect::new(317.0, 195.0, 510.0, 260.0),
        ),
        (
            "fader-column damage",
            ui::Rect::new(317.0, 500.0, 50.0, 500.0),
        ),
        (
            "hover-button damage",
            ui::Rect::new(975.0, 45.0, 36.0, 36.0),
        ),
    ] {
        let t1 = Instant::now();
        for _ in 0..20 {
            app.paint(canvas, Some(r));
        }
        eprintln!(
            "  {name}: {:.2} ms/frame",
            t1.elapsed().as_secs_f64() * 50.0
        );
    }
    for song in [false, true] {
        let shown = |tick: f64, sounding: Vec<(u16, u16)>| ::app::app::Shown {
            playing: true,
            paused: false,
            tick,
            song,
            sounding,
            tempo: None,
        };
        app.show_playback(shown(0.0, Vec::new()));
        let d = app.take_damage();
        app.paint_region(canvas, d.flatten().as_deref());
        let n = 120;
        let t2 = Instant::now();
        for i in 1..=n {
            let sounding = if (i / 6) % 2 == 0 {
                vec![(0, 60)]
            } else {
                Vec::new()
            };
            app.show_playback(shown(f64::from(i) * 4.0, sounding));
            if let Some(d) = app.take_damage() {
                app.paint_region(canvas, d.as_deref());
            }
        }
        eprintln!(
            "  playing ({}): {:.2} ms/frame",
            if song { "song" } else { "pattern" },
            t2.elapsed().as_secs_f64() * 1000.0 / f64::from(n)
        );
    }
    app.show_playback(::app::app::Shown::default());
    app.paint(canvas, None);
    if app.state.shown(::app::app::Win::Playlist) {
        let row = app.state.playlist.row_h;
        for (name, step) in [("sideways", (60.0, 0.0)), ("down", (0.0, row))] {
            for moved in [false, true] {
                let (mut paint, mut copy) = (0.0, 0.0);
                for i in 0..20 {
                    let before = app.state.playlist_scroll;
                    let k = if i < 10 { 1.0 } else { -1.0 };
                    app.state.playlist_scroll.0 += k * step.0;
                    app.state.playlist_scroll.1 += k * step.1;
                    if moved {
                        app.playlist_scrolled(before);
                    } else {
                        app.damage_win(::app::app::Win::Playlist);
                    }
                    let t3 = Instant::now();
                    let Some(d) = app.take_damage() else { continue };
                    app.paint_region(canvas, d.as_deref());
                    let t4 = Instant::now();
                    for m in app.take_moved() {
                        let size = (cw as u32, ch as u32);
                        let keep: Vec<_> = m
                            .keep
                            .iter()
                            .map(|k| ui::keep_area(*k, canvas.scale, size))
                            .collect();
                        ui::shift_pixels(
                            &mut buf[..],
                            cw,
                            ui::shift_area(m.area, canvas.scale, size),
                            m.dx,
                            m.dy,
                            &keep,
                        );
                    }
                    for r in d.into_iter().flatten() {
                        canvas.copy_region_to_xrgb(&mut buf, canvas.device_rect(r));
                    }
                    paint += t4.duration_since(t3).as_secs_f64();
                    copy += t4.elapsed().as_secs_f64();
                }
                let how = if moved { "moved" } else { "repainted" };
                eprintln!(
                    "  playlist scroll {name} ({how}): paint {:.2} + copy {:.2} ms/frame",
                    paint * 50.0,
                    copy * 50.0
                );
            }
        }
        app.state.playlist_scroll = (0.0, 0.0);
        app.paint(canvas, None);
    }
}
