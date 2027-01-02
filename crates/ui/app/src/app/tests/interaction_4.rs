// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Tempo tapper (spec: ui/tempo-tapper.md): VIEW > Tempo tapper opens it centred over the main window, ticked in
/// the menu; clicks on the pad set the project tempo (whole BPM, clamped to the tempo box) while Apply tempo is on,
/// only show it while off, and turning it on applies the shown tempo; a long pause starts a new count; MIDI keys
/// tap (a chord once); the title bar moves it, Ctrl+F5 and its close button close it, and it reopens where it was.
#[test]
fn tempo_tapper_window() {
    use crate::tapper::TapAct;
    use views::menus::{bar_model, Mark, VIEW};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    let view = hit_rect(&app, &Action::Menu(VIEW));
    click(&mut app, &mut c, view);
    let item = hit_rect(&app, &Action::ToggleWin(Win::Tapper));
    click(&mut app, &mut c, item);
    assert!(app.state.shown(Win::Tapper) && app.state.in_front(Win::Tapper));
    assert_eq!(
        views::tapper::rect(&app.state),
        Rect::new(882.0, 393.0, 156.0, 294.0),
        "156 x 294, centred over the main window"
    );
    let row = bar_model(&app.state)[VIEW]
        .rows
        .iter()
        .find(|r| r.label == "Tap tempo")
        .cloned()
        .unwrap();
    assert_eq!(
        (row.enabled, row.mark, row.shortcut.as_str()),
        (true, Mark::Check(true), "Ctrl+F5")
    );
    // The hints; the controls that do nothing yet only say so.
    let hint = |app: &App, a: &Action| {
        app.hits
            .iter()
            .rev()
            .find(|h| &h.action == a)
            .map(|h| h.hint.to_string())
            .unwrap()
    };
    assert_eq!(
        hint(&app, &Action::Tapper(TapAct::Pad)),
        "Tap me, or press any key on your MIDI keyboard"
    );
    assert_eq!(
        hint(&app, &Action::Tapper(TapAct::Nudge(-1))),
        "Nudge tempo to align time (Left / pitch bend)"
    );
    assert_eq!(
        hint(&app, &Action::Tapper(TapAct::Nudge(1))),
        "Nudge tempo to align time (Right / pitch bend)"
    );
    // A nudge is held while playing only, and any release lets it go (spec Â§6).
    app.act(Action::Tapper(TapAct::Nudge(1)));
    assert_eq!(crate::tapper::nudging(), 0, "stopped: nothing");
    app.state.session.transport.pretend_at(0.0, false);
    app.act(Action::Tapper(TapAct::Nudge(-1)));
    assert_eq!(crate::tapper::nudging(), -1);
    app.release();
    assert_eq!(crate::tapper::nudging(), 0);
    app.state.session.transport.stop();
    for name in [
        "Resynchronize to taps",
        "Mute all audio during first taps (during playback)",
        "Mute now, for a few bars (during playback)",
    ] {
        assert_eq!(
            hint(&app, &Action::Placeholder(name)),
            format!("{name}: not available yet")
        );
    }

    // Apply tempo on (the default): from the second tap, every tempo is the project's.
    let pad = hit_rect(&app, &Action::Tapper(TapAct::Pad));
    let tap = |app: &mut App, c: &mut Canvas, t: f64| {
        app.state.tapper.test_time = Some(t);
        click(app, c, pad);
    };
    assert!(crate::tapper::get().apply);
    assert_eq!(app.state.tempo(), 130.0);
    let steps = app.state.session.history.at();
    tap(&mut app, &mut c, 10.0);
    assert_eq!(
        (app.state.tapper.count.tempo(), app.state.tempo()),
        (None, 130.0),
        "one tap: TAP stays"
    );
    assert!(
        app.state.tapper.flash == 1.0 && app.animating(),
        "a tap lights the pad, which then fades"
    );
    tap(&mut app, &mut c, 10.5);
    assert_eq!(app.state.tempo(), 120.0);
    tap(&mut app, &mut c, 11.0);
    tap(&mut app, &mut c, 11.4);
    assert_eq!(
        app.state.tempo(),
        129.0,
        "the average of every interval, rounded (128.57)"
    );
    assert!(app.unsaved(), "a tapped tempo is a change to the project");
    assert_eq!(
        app.state.session.history.at(),
        steps + 1,
        "a count's taps are one undo step"
    );
    // Off: the pad shows the tempo, the project keeps its own; turning it on applies the pad's.
    let apply = hit_rect(&app, &Action::Tapper(TapAct::Apply));
    click(&mut app, &mut c, apply);
    assert!(!crate::tapper::get().apply);
    tap(&mut app, &mut c, 11.8);
    assert_eq!(
        (app.state.tapper.count.tempo(), app.state.tempo()),
        (Some(133.0), 129.0)
    );
    click(&mut app, &mut c, apply);
    assert!(crate::tapper::get().apply);
    assert_eq!(app.state.tempo(), 133.0);
    // A long pause starts a new count (the tempo stays); the project tempo stays in 10-522.
    tap(&mut app, &mut c, 20.0);
    assert_eq!(
        (app.state.tapper.count.tempo(), app.state.tempo()),
        (None, 133.0)
    );
    tap(&mut app, &mut c, 20.05);
    assert_eq!(
        (app.state.tapper.count.tempo(), app.state.tempo()),
        (Some(1200.0), 522.0)
    );
    // Steps: the first count, turning Apply tempo on, the new count; each undoes to the tempo before it.
    assert_eq!(app.state.session.history.at(), steps + 3);
    for want in [133.0, 129.0, 130.0] {
        assert_eq!(
            crate::history_ui::undo(&mut app.state).as_deref(),
            Some(crate::control::command::TEMPO)
        );
        assert_eq!(app.state.tempo(), want);
    }
    for want in [129.0, 133.0, 522.0] {
        crate::history_ui::redo(&mut app.state);
        assert_eq!(app.state.tempo(), want);
    }
    // MIDI keys tap while the window is open; a chord's keys are one tap.
    for t in [30.0, 30.03, 30.5] {
        app.state.tapper.test_time = Some(t);
        app.key_tap();
    }
    assert_eq!(app.state.tempo(), 120.0);
    // Every tap clicked, accented on the first of each four of a count (Â§8); the chord's second key did not.
    let (t, f) = (true, false);
    assert_eq!(app.state.tapper.test_clicks, [t, f, f, f, t, t, f, t, f]);
    frame(&mut app, &mut c, None);

    // The title bar moves it; Ctrl+F5 closes it while it is in front and reopens it where it was left.
    let title = hit_rect(&app, &Action::WinDrag(Win::Tapper));
    app.mouse_move(title.x + 40.0, title.cy());
    app.mouse_down();
    app.mouse_move(title.x + 40.0 - 300.0, title.cy() + 100.0);
    app.mouse_up();
    frame(&mut app, &mut c, None);
    assert_eq!(app.state.tapper.pos, (582.0, 493.0));
    app.key(&Key::Named(NamedKey::F5), true, false);
    assert!(!app.state.shown(Win::Tapper));
    assert!(app.state.shown(Win::Playlist), "Ctrl+F5 is not F5");
    app.key(&Key::Named(NamedKey::F5), true, false);
    assert!(app.state.shown(Win::Tapper) && app.state.tapper.pos == (582.0, 493.0));
    assert_eq!(
        app.state.tapper.count.tempo(),
        Some(120.0),
        "the last tempo stays on the pad"
    );
    frame(&mut app, &mut c, None);
    let x = hit_rect(&app, &Action::CloseWin(Win::Tapper));
    click(&mut app, &mut c, x);
    assert!(!app.state.shown(Win::Tapper));
    let row = bar_model(&app.state)[VIEW]
        .rows
        .iter()
        .find(|r| r.label == "Tap tempo")
        .cloned()
        .unwrap();
    assert_eq!(row.mark, Mark::Check(false));
    // The toolbar's kick drum button (the 8th window button) opens and closes it too.
    let b = hit_rect(&app, &Action::ToggleWin(Win::Tapper));
    assert_eq!(
        (b.x, hint(&app, &Action::ToggleWin(Win::Tapper)).as_str()),
        (973.0 + 33.0 * 7.0, "Tap tempo (Ctrl+F5)")
    );
    click(&mut app, &mut c, b);
    assert!(app.state.shown(Win::Tapper) && app.state.in_front(Win::Tapper));
    click(&mut app, &mut c, b);
    assert!(!app.state.shown(Win::Tapper));
}

/// Browser (spec: ui/browser.md): tabs, opening nodes, dragging a pattern and a generator onto the playlist.
#[test]
fn browser_tree_and_drag() {
    use crate::views::browser::{rows, Item};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    // The all tab lists the roots with content, the preset store, the channel states and the user's projects, all
    // closed.
    let labels: Vec<String> = rows(&app.state).into_iter().map(|r| r.label).collect();
    assert_eq!(
        labels,
        [
            "Current project",
            "Plugin library",
            "Plugin presets",
            "Channel presets",
            "My projects",
            "Haze Kits Essentials"
        ]
    );
    // Project tab: Current project opened with its patterns (default like the screenshot), History above them.
    let r0 = hit_rect(&app, &Action::BrowserTab(1));
    click(&mut app, &mut c, r0);
    let r = rows(&app.state);
    assert_eq!(r[0].label, "Current project");
    assert_eq!((r[1].label.as_str(), r[1].open), ("History", Some(false)));
    assert_eq!(r[2].label, "Patterns");
    let pi = r
        .iter()
        .position(|r| r.item == Item::Pattern(1))
        .expect("pattern row");
    // Drag pattern 1 onto the playlist grid: a pattern clip appears.
    let n0 = crate::edit::playlist::clips(&app.state.session).len();
    let src = hit_rect(&app, &Action::BrowserRow(pi));
    let grid = app.pl_grid().expect("grid");
    app.mouse_move(src.cx(), src.cy());
    app.mouse_down();
    app.mouse_move(src.cx() + 30.0, src.cy());
    assert!(app.state.browser_drag.is_some(), "drag label shown");
    app.mouse_move(grid.x + 100.0, grid.y + 10.0);
    app.mouse_up();
    assert!(app.state.browser_drag.is_none());
    let clips = crate::edit::playlist::clips(&app.state.session);
    assert_eq!(clips.len(), n0 + 1);
    assert_eq!(clips.last().unwrap().source, model::ClipSource::Pattern(1));
    frame(&mut app, &mut c, None);
    // Collapsing Patterns hides its rows; a plain click is not a drop.
    let pat_hdr = rows(&app.state)
        .iter()
        .position(|r| r.label == "Patterns")
        .unwrap();
    let r0 = hit_rect(&app, &Action::BrowserRow(pat_hdr));
    click(&mut app, &mut c, r0);
    assert!(rows(&app.state).iter().all(|r| r.item != Item::Pattern(1)));
    assert_eq!(
        crate::edit::playlist::clips(&app.state.session).len(),
        n0 + 1
    );
    // Plugin database tab: open Generators and its Sampler category, drag Lemon Sampler onto the playlist -> a new
    // channel.
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.rebuild(&app.state.session.plugins);
    let r0 = hit_rect(&app, &Action::BrowserTab(2));
    click(&mut app, &mut c, r0);
    for label in ["Generators", "Sampler"] {
        let gi = rows(&app.state)
            .iter()
            .position(|r| r.label == label)
            .unwrap();
        let r0 = hit_rect(&app, &Action::BrowserRow(gi));
        click(&mut app, &mut c, r0);
    }
    let si = rows(&app.state)
        .iter()
        .position(|r| r.item == Item::Generator(0))
        .expect("sampler row");
    let ch0 = app.state.session.project.channels.len();
    let src = hit_rect(&app, &Action::BrowserRow(si));
    app.mouse_move(src.cx(), src.cy());
    app.mouse_down();
    app.mouse_move(grid.x + 200.0, grid.y + 60.0);
    app.mouse_move(grid.x + 210.0, grid.y + 60.0);
    app.mouse_up();
    assert_eq!(app.state.session.project.channels.len(), ch0 + 1);
    // The favorites tab works (spec Â§10), empty without favorites; wheel never scrolls past the content. There is no
    // online content tab.
    assert!(app.hits.iter().any(|h| h.action == Action::BrowserTab(3)));
    assert!(!app.hits.iter().any(|h| matches!(
        h.action,
        Action::Placeholder("Favorites" | "Online content")
    )));
    app.act(Action::BrowserTab(3));
    assert!(rows(&app.state).is_empty());
    let r0 = hit_rect(&app, &Action::BrowserTab(0));
    click(&mut app, &mut c, r0);
    app.mouse_move(100.0, 300.0);
    app.wheel(0.0, -5.0, false, false);
    assert_eq!(app.state.browser_scroll, 0.0);
}

/// Browser options menu and search (spec: ui/browser.md Â§4, Â§5).
/// A clicked browser sample plays from its file (the 5 s cut-off is the transport's job).
#[test]
fn browser_sample_preview_project() {
    let path = std::env::temp_dir().join(format!("os_preview_test_{}.wav", std::process::id()));
    let (rate, n) = (44100u32, 44100usize);
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend(&(36 + n as u32 * 2).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(&16u32.to_le_bytes());
    wav.extend(&1u16.to_le_bytes());
    wav.extend(&1u16.to_le_bytes());
    wav.extend(&rate.to_le_bytes());
    wav.extend(&(rate * 2).to_le_bytes());
    wav.extend(&2u16.to_le_bytes());
    wav.extend(&16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(&(n as u32 * 2).to_le_bytes());
    for i in 0..n {
        let v = ((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 16000.0) as i16;
        wav.extend(&v.to_le_bytes());
    }
    std::fs::write(&path, wav).unwrap();
    let p = preview_project(&crate::settings_file::store(), &path.to_string_lossy());
    let mut library = engine::SampleLibrary::default();
    let mut e = engine::Engine::new(&p, &mut library, 48000, engine::PlayMode::Pattern(1));
    let mut buf = vec![0.0f32; 48000];
    e.process(&mut buf);
    let _ = std::fs::remove_file(&path);
    assert!(buf.iter().any(|v| v.abs() > 0.05), "preview is silent");
}

// spec: plugins/patcher/README.md "3.3 Patcherize (slot menu, channel menu)" (Shift+drop)
/// The browser's container entry Shift+dragged onto a mixer slot wraps the slot's effect, one undo step as the slot
/// menu's Wrap in container; dragged without Shift onto another slot it puts an empty container there.
#[test]
fn browser_container_shift_drops_onto_a_slot() {
    use crate::mixer::{run, MCmd, MHit};
    use crate::views::browser::{rows, Item};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.reset_hosted();
    app.state.session.plugins.effects = crate::plugins::builtin_effects();
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.state.z = vec![Win::Mixer];
    let lim = app
        .state
        .session
        .plugins
        .effects
        .iter()
        .position(|e| e.desc.name == "HazeComp")
        .unwrap();
    run(&mut app, MCmd::AddEffect(0, lim));
    app.state
        .session
        .control
        .settle(app.state.session.project.project_mut_for_test());
    app.mixer_tick();
    app.follow_ids(false, true);
    app.state.browser_tab = 2;
    app.state
        .browser_open
        .insert("2:Plugin library/Effects".into());
    let t = app.state.selected_mixer;
    let drop = |app: &mut App, c: &mut Canvas, slot: u8, shift: bool| {
        frame(app, c, None);
        let i = rows(&app.state)
            .iter()
            .position(|r| r.item == Item::Container)
            .expect("the container's row");
        let src = hit_rect(app, &Action::BrowserRow(i));
        let dst = hit_rect(app, &Action::Mix(MHit::SlotName(slot)));
        app.mouse_move(src.cx(), src.cy());
        app.mouse_down();
        app.mouse_move(src.cx() + 30.0, src.cy());
        app.mouse_move(dst.cx(), dst.cy());
        app.shift = shift;
        app.mouse_up();
        app.shift = false;
    };
    drop(&mut app, &mut c, 0, true);
    assert_eq!(
        app.state.session.history.newest_done(),
        Some(crate::container::WRAP)
    );
    let list = crate::edit::container::members(&app.state.session, t, 0).expect("a container");
    assert_eq!(
        list.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["HazeComp"]
    );
    drop(&mut app, &mut c, 3, false);
    assert_eq!(app.state.session.history.newest_done(), Some("Add effect"));
    assert_eq!(
        crate::edit::container::members(&app.state.session, t, 3),
        Some(vec![])
    );
}

#[test]
fn browser_dropped_folder() {
    use crate::views::browser::{rows, Item};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("os_browser_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Kicks")).unwrap();
    std::fs::write(dir.join("Kicks").join("Kick 01.wav"), b"x").unwrap();
    std::fs::write(dir.join("readme.mid"), b"music").unwrap();
    std::fs::write(dir.join("readme.txt"), b"hello").unwrap();
    std::fs::write(dir.join(".hidden"), b"").unwrap();
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    app.drop_file(dir.clone());
    let r = rows(&app.state);
    let i = r
        .iter()
        .position(|r| r.path.as_deref() == Some(dir.as_path()))
        .expect("root row");
    assert_eq!(r[i].open, Some(true));
    // Folders first, then files; hidden files left out.
    assert_eq!(r[i + 1].label, "Kicks");
    assert_eq!(r[i + 2].label, "readme.mid");
    assert!(matches!(r[i + 2].item, Item::File(_)));
    assert_eq!(r.len(), i + 3, "the dropped folder is the last root");
    // Open the subfolder: the sample shows without extension and drags as a sample.
    frame(&mut app, &mut c, None);
    let sub = hit_rect(&app, &Action::BrowserRow(i + 1));
    click(&mut app, &mut c, sub);
    let r = rows(&app.state);
    assert_eq!(r[i + 2].label, "Kick 01");
    assert!(matches!(r[i + 2].item, Item::Sample(_)));
    assert_eq!(r[i + 2].depth, 2);
    // The root's right-click menu removes it (Â§8).
    frame(&mut app, &mut c, None);
    let root = hit_rect(&app, &Action::BrowserRow(i));
    app.mouse_move(root.cx(), root.cy());
    app.mouse_down_right();
    pick(&mut app, &mut c, "Remove from browser");
    assert!(app.state.browser_folders.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The arrows over the browser walk the tree (issue #169): Up / Down a row, Right opens a node and steps into it,
/// Left closes it and goes to the parent. Held, Up / Down repeat; with a modifier or away from the browser the
/// arrows are not the browser's.
#[test]
fn browser_arrow_keys_walk_the_tree() {
    use crate::views::browser::{rows, Item};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("os_browser_arrows_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Kicks")).unwrap();
    std::fs::write(dir.join("Kicks").join("Kick 01.wav"), b"x").unwrap();
    std::fs::write(dir.join("Kicks").join("Kick 02.wav"), b"x").unwrap();
    std::fs::write(dir.join("readme.mid"), b"hello").unwrap();
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    app.drop_file(dir.clone());
    frame(&mut app, &mut c, None);
    let i = rows(&app.state)
        .iter()
        .position(|r| r.path.as_deref() == Some(dir.as_path()))
        .expect("root row");
    let over = hit_rect(&app, &Action::BrowserRow(0));
    app.mouse_move(over.cx(), over.cy());
    assert!(app.over_browser());
    let arrow = |app: &mut App, k: NamedKey| app.key(&Key::Named(k), false, false);
    let sel = |app: &App| {
        let r = rows(&app.state);
        let k = r
            .iter()
            .position(|r| Some(&r.key) == app.state.browser_sel.as_ref())
            .expect("a row selected");
        (k, r[k].label.clone())
    };
    // Nothing selected: Up selects the last row.
    app.state.browser_sel = None;
    arrow(&mut app, NamedKey::ArrowUp);
    assert_eq!(sel(&app), (i + 2, "readme.mid".to_string()));
    arrow(&mut app, NamedKey::ArrowUp);
    assert_eq!(sel(&app), (i + 1, "Kicks".to_string()));
    // Right opens the closed folder (the selection stays), then steps onto its first row.
    arrow(&mut app, NamedKey::ArrowRight);
    assert_eq!(rows(&app.state)[i + 1].open, Some(true));
    assert_eq!(sel(&app).0, i + 1);
    arrow(&mut app, NamedKey::ArrowRight);
    assert_eq!(sel(&app), (i + 2, "Kick 01".to_string()));
    assert!(matches!(rows(&app.state)[i + 2].item, Item::Sample(_)));
    arrow(&mut app, NamedKey::ArrowDown);
    assert_eq!(sel(&app), (i + 3, "Kick 02".to_string()));
    // Held, Down repeats.
    app.repeat = true;
    arrow(&mut app, NamedKey::ArrowDown);
    app.repeat = false;
    assert_eq!(sel(&app), (i + 4, "readme.mid".to_string()));
    // The last row stays selected.
    arrow(&mut app, NamedKey::ArrowDown);
    assert_eq!(sel(&app).0, i + 4);
    // Left on a file goes to its parent; on an open node it closes it.
    arrow(&mut app, NamedKey::ArrowLeft);
    assert_eq!(sel(&app).0, i);
    arrow(&mut app, NamedKey::ArrowLeft);
    assert_eq!(rows(&app.state).len(), i + 1, "the root closed");
    assert_eq!(sel(&app).0, i);
    // Opened again, Kicks is still open.
    arrow(&mut app, NamedKey::ArrowRight);
    assert_eq!(rows(&app.state)[i + 1].open, Some(true));
    // A modifier keeps the arrows' other meanings: Ctrl+Up collapses the structure.
    app.key(&Key::Named(NamedKey::ArrowUp), true, false);
    assert!(
        app.state
            .browser_open
            .iter()
            .all(|k| !k.starts_with(&format!("{}:", app.state.browser_tab)))
    );
    // Away from the browser the arrows leave it alone.
    let before = app.state.browser_sel.clone();
    app.mouse_move(1500.0, 600.0);
    assert!(!app.over_browser());
    arrow(&mut app, NamedKey::ArrowUp);
    assert_eq!(app.state.browser_sel, before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A right click on a browser row selects it and opens its menu (spec: ui/browser.md Â§8): Open / Close for a node,
/// what the row's kind offers, the file manager for disk entries, the structure commands last.
#[test]
fn browser_row_menu() {
    use crate::views::browser::{disk_key, rows, Item, Row};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("os_browser_menu_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(dir.join("Snare 01.wav")).unwrap(),
        44100,
        &[0.0; 8],
    )
    .unwrap();
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state
        .session
        .project
        .project_mut_for_test()
        .patterns
        .push(model::Pattern {
            number: 2,
            name: Some("Verse".into()),
            ..Default::default()
        });
    app.state.z = vec![Win::Playlist];
    app.state.browser_folders.push(dir.clone());
    app.state.browser_open.insert(disk_key(&dir));
    /// Right-clicks the first row `find` accepts: the row is selected; the menu's labels.
    fn right(app: &mut App, c: &mut Canvas, find: impl Fn(&Row) -> bool) -> Vec<String> {
        frame(app, c, None);
        let i = rows(&app.state).iter().position(find).expect("the row");
        let r = hit_rect(app, &Action::BrowserRow(i));
        app.mouse_move(r.cx(), r.cy());
        app.mouse_down_right();
        assert_eq!(
            app.state.browser_sel.as_ref(),
            Some(&rows(&app.state)[i].key),
            "the right click selects the row"
        );
        app.state
            .playlist
            .popup
            .as_ref()
            .expect("a menu")
            .items
            .iter()
            .map(|i| i.label.to_string())
            .collect()
    }
    // A sample in a dropped folder: preview, send, a new channel, its folder; the structure commands last.
    let labels = right(&mut app, &mut c, |r| r.label == "Snare 01");
    assert_eq!(
        labels[..3],
        ["Preview", "Send to selected channel", "Add to channel rack"]
    );
    assert!(labels.iter().any(|l| l.starts_with("Show in ")));
    assert_eq!(
        labels[labels.len() - 2..],
        ["Collapse structure", "Reread structure"]
    );
    let n = app.state.session.project.channels.len();
    pick(&mut app, &mut c, "Add to channel rack");
    assert_eq!(app.state.session.project.channels.len(), n + 1);
    assert_eq!(
        app.state.session.project.channels[app.state.selected_channel]
            .name
            .as_deref(),
        Some("Snare 01")
    );
    // The dropped root: Close / Open, then Remove from browser.
    let labels = right(&mut app, &mut c, |r| r.key == disk_key(&dir));
    assert_eq!(labels[0], "Close");
    assert!(
        labels.iter().any(|l| l == "Rename...") && labels.iter().any(|l| l.starts_with("Open in "))
    );
    pick(&mut app, &mut c, "Close");
    assert!(!app.state.browser_open.contains(&disk_key(&dir)));
    assert_eq!(
        right(&mut app, &mut c, |r| r.key == disk_key(&dir))[0],
        "Open"
    );
    pick(&mut app, &mut c, "Remove from browser");
    assert!(app.state.browser_folders.is_empty());
    // A pattern: its commands act on that pattern.
    app.state.browser_tab = crate::views::browser::PROJECT_TAB;
    let labels = right(&mut app, &mut c, |r| r.item == Item::Pattern(2));
    assert!(labels.iter().any(|l| l == "Rename and colour..."));
    pick(&mut app, &mut c, "Select pattern");
    assert_eq!(app.state.pattern(), 2);
    app.state.set_pattern(1);
    let n = app.state.session.project.patterns.len();
    right(&mut app, &mut c, |r| r.item == Item::Pattern(2));
    pick(&mut app, &mut c, "Clone");
    assert_eq!(app.state.session.project.patterns.len(), n + 1);
    let copy = app
        .state
        .session
        .project
        .pattern(3)
        .and_then(|p| p.name.clone())
        .unwrap_or_default();
    assert!(
        app.state.pattern() == 3 && copy.starts_with("Verse"),
        "pattern 2 cloned, not the current one: {copy}"
    );
    // A channel under Generators: selected from its menu.
    app.state
        .browser_open
        .insert(crate::views::browser::section_key("Generators").unwrap());
    right(&mut app, &mut c, |r| r.item == Item::Channel(1));
    pick(&mut app, &mut c, "Select channel");
    assert_eq!(app.state.selected_channel, 1);
    // Collapse structure closes every node of the tab.
    right(&mut app, &mut c, |r| r.item == Item::Channel(1));
    pick(&mut app, &mut c, "Collapse structure");
    assert!(!app.state.browser_open.iter().any(|k| k.starts_with("1:")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The browser's splitter (spec: ui/browser.md Â§9): a drag widens the browser and the workspace starts right of it,
/// from the default width to half the window; a double click gives the default width back.
#[test]
fn browser_splitter_resizes_the_browser() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    let split = hit_rect(&app, &Action::BrowserSplitter);
    assert_eq!(
        (split.x, split.right()),
        (201.0, 209.0),
        "the measured splitter"
    );
    let drag = |app: &mut App, c: &mut Canvas, dx: f32| {
        let s = hit_rect(app, &Action::BrowserSplitter);
        app.mouse_move(s.cx(), s.cy());
        assert_eq!(app.cursor(), Cursor::EwResize);
        app.mouse_down();
        app.mouse_move(s.cx() + dx, s.cy());
        app.mouse_up();
        frame(app, c, None);
    };
    drag(&mut app, &mut c, 150.0);
    assert_eq!(app.state.browser_w, 359.0);
    assert_eq!(app.state.work_rect().x, 359.0);
    assert_eq!(hit_rect(&app, &Action::BrowserSplitter).x, 351.0);
    assert_eq!(
        hit_rect(&app, &Action::BrowserRow(0)).right(),
        351.0,
        "rows span the wider list"
    );
    drag(&mut app, &mut c, -500.0);
    assert_eq!(app.state.browser_w, 209.0, "not narrower than the default");
    drag(&mut app, &mut c, 2000.0);
    assert_eq!(app.state.browser_w, 960.0, "at most half the window");
    let s = hit_rect(&app, &Action::BrowserSplitter);
    app.mouse_move(s.cx(), s.cy());
    for _ in 0..2 {
        app.mouse_down();
        app.mouse_up();
    }
    assert_eq!(
        app.state.browser_w, 209.0,
        "a double click: the default width"
    );
}

/// A selected sample shows its waveform panel above the footer in place of the info panel (spec: ui/browser.md
/// Â§7b): its place, the loop's tint, the button that plays and stops, the cursor while it sounds, the rate and bit
/// depth; a folder still shows the info panel.
#[test]
fn browser_sample_shows_its_waveform_panel() {
    use crate::views::browser::{disk_key, rows};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("os_browser_wave_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Sub")).unwrap();
    // One second of a decaying 16-bit tone, with a loop over its second half.
    let rate = 44_100u32;
    let pcm: Vec<u8> = (0..rate)
        .flat_map(|i| {
            let t = i as f32 / rate as f32;
            (((t * 440.0 * std::f32::consts::TAU).sin() * (-4.0 * t).exp() * 30_000.0) as i16)
                .to_le_bytes()
        })
        .collect();
    let mut fmt = Vec::new();
    for v in [1u16, 1] {
        fmt.extend(v.to_le_bytes());
    }
    fmt.extend(rate.to_le_bytes());
    fmt.extend((rate * 2).to_le_bytes());
    fmt.extend(2u16.to_le_bytes());
    fmt.extend(16u16.to_le_bytes());
    let mut smpl = vec![0u8; 36];
    smpl[28..32].copy_from_slice(&1u32.to_le_bytes());
    let mut lp = vec![0u8; 24];
    lp[8..12].copy_from_slice(&(rate / 2).to_le_bytes());
    lp[12..16].copy_from_slice(&(rate - 1).to_le_bytes());
    smpl.extend(lp);
    let mut body = b"WAVE".to_vec();
    for (id, b) in [(b"fmt ", &fmt), (b"smpl", &smpl), (b"data", &pcm)] {
        body.extend(id);
        body.extend((b.len() as u32).to_le_bytes());
        body.extend(b.iter());
    }
    let mut wav = b"RIFF".to_vec();
    wav.extend((body.len() as u32).to_le_bytes());
    wav.extend(body);
    std::fs::write(dir.join("Tone.wav"), &wav).unwrap();
    let mut app = App::new(None);
    app.state.browser_folders.push(dir.clone());
    app.state.browser_open.insert(disk_key(&dir));
    frame(&mut app, &mut c, None);
    let row = |app: &App, label: &str| {
        rows(&app.state)
            .iter()
            .position(|r| r.label == label)
            .expect("the row")
    };
    let i = row(&app, "Tone");
    app.act(Action::BrowserRow(i));
    // Keep the preview cursor at the first frame while checking panel pixels.
    app.state
        .browser_play
        .as_mut()
        .expect("preview starts")
        .since = std::time::Instant::now() + std::time::Duration::from_secs(60);
    frame(&mut app, &mut c, None);
    let sample_path = dir.join("Tone.wav").to_string_lossy().into_owned();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while app
        .state
        .session
        .samples
        .display_wave(&app.state.session.settings, &sample_path)
        .is_none()
    {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for Tone.wav display wave"
        );
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    frame(&mut app, &mut c, None);
    assert!(
        app.state
            .browser_play
            .as_ref()
            .is_some_and(|p| (p.file_secs - 1.0).abs() < 1e-3 && (p.secs - 1.0).abs() < 1e-3)
    );
    let wave = hit_rect(&app, &Action::BrowserWave);
    // Inside a 1 px border, with the search field at the top and bottom padding below the panel.
    assert_eq!((wave.x, wave.h, wave.bottom()), (14.0, 99.0, 1072.0));
    let px = |c: &Canvas, x: f32, y: f32| {
        c.pixmap
            .pixel(x as u32, y as u32)
            .map(|p| u32::from_be_bytes([0, p.red(), p.green(), p.blue()]))
    };
    assert_eq!(
        px(&c, wave.x - 1.0, wave.cy()),
        Some(0x0b1419),
        "the border"
    );
    assert_eq!(
        px(&c, wave.x + 5.0, wave.y + 5.0),
        Some(0x261c21),
        "a file with a loop tints the panel"
    );
    assert_eq!(
        px(&c, wave.x + wave.w / 2.0, wave.y + 30.0),
        Some(0xed1313),
        "the loop starts half way"
    );
    let button = hit_rect(&app, &Action::BrowserWavePlay);
    assert_eq!((button.x, button.w, button.h), (17.0, 24.0, 14.0));
    assert_eq!(
        px(&c, button.x + 3.0, button.y + 3.0),
        Some(0x878787),
        "the button offers full playback during a short audition"
    );
    assert!(app.animating());
    // Explicit Play starts the full sample; a second click stops it.
    app.act(Action::BrowserWavePlay);
    assert!(app.state.browser_play.as_ref().is_some_and(|p| p.full));
    frame(&mut app, &mut c, None);
    assert_eq!(
        px(&c, button.x + 3.0, button.y + 3.0),
        Some(0xda833a),
        "orange during full playback"
    );
    app.act(Action::BrowserWavePlay);
    assert!(app.state.browser_play.is_none());
    frame(&mut app, &mut c, None);
    assert_eq!(
        px(&c, button.x + 3.0, button.y + 3.0),
        Some(0x878787),
        "grey when stopped"
    );
    app.act(Action::BrowserWavePlay);
    assert!(app.state.browser_play.is_some());
    // When the preview's time is up, the tick ends it.
    app.state.browser_play.as_mut().unwrap().since =
        std::time::Instant::now() - std::time::Duration::from_secs(2);
    app.browser_play_tick(crate::anim::now());
    assert!(app.state.browser_play.is_none());
    // A click on the waveform plays it again.
    app.act(Action::BrowserWave);
    assert!(app.state.browser_play.is_some());
    // A folder shows the info panel instead and stops any active audition.
    let i = row(&app, "Sub");
    app.act(Action::BrowserRow(i));
    frame(&mut app, &mut c, None);
    assert!(app.state.browser_play.is_none());
    assert!(!app.hits.iter().any(|h| h.action == Action::BrowserWave));
    // Closing the browser also stops any active audition.
    let i = row(&app, "Tone");
    app.act(Action::BrowserRow(i));
    assert!(app.state.browser_play.is_some());
    app.act(Action::ToggleWin(Win::Browser));
    assert!(!app.state.show_browser && app.state.browser_play.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn browser_selection_highlights_only_the_selected_row() {
    use crate::views::browser::{disk_key, rows};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("haze-browser-arrow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Alpha.mid"), b"alpha").unwrap();
    std::fs::write(dir.join("Beta.mid"), b"beta").unwrap();
    let mut app = App::new(None);
    app.state.show_browser = true;
    app.state.browser_folders.push(dir.clone());
    app.state.browser_open.insert(disk_key(&dir));
    frame(&mut app, &mut c, None);
    let index = |app: &App, name: &str| {
        rows(&app.state)
            .iter()
            .position(|row| {
                row.path.as_deref().and_then(|p| p.file_name()) == Some(std::ffi::OsStr::new(name))
            })
            .expect("the leaf row remains in the same place when selected")
    };
    let px = |c: &Canvas, x: f32, y: f32| {
        c.pixmap
            .pixel(x as u32, y as u32)
            .map(|p| u32::from_be_bytes([0, p.red(), p.green(), p.blue()]))
    };
    let first = index(&app, "Alpha.mid");
    app.act(Action::BrowserRow(first));
    frame(&mut app, &mut c, None);
    let first_rect = hit_rect(&app, &Action::BrowserRow(first));
    let second = index(&app, "Beta.mid");
    let second_rect = hit_rect(&app, &Action::BrowserRow(second));
    let selected_bg = px(&c, first_rect.right() - 30.0, first_rect.cy());
    let normal_bg = px(&c, second_rect.right() - 30.0, second_rect.cy());
    assert_ne!(
        selected_bg, normal_bg,
        "selected row has a subtle background"
    );
    assert_eq!(
        app.state.browser_sel.as_ref(),
        Some(&rows(&app.state)[first].key)
    );
    app.act(Action::BrowserRow(second));
    frame(&mut app, &mut c, None);
    let first_rect = hit_rect(&app, &Action::BrowserRow(first));
    let second_rect = hit_rect(&app, &Action::BrowserRow(second));
    assert_eq!(
        px(&c, first_rect.right() - 30.0, first_rect.cy()),
        normal_bg,
        "previous row clears selection"
    );
    assert_eq!(
        px(&c, second_rect.right() - 30.0, second_rect.cy()),
        selected_bg,
        "new row shows selection"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A hovered row whose label does not fit scrolls it (spec: ui/browser.md Â§9): still at first, then moving while the
/// mouse stays; a label that fits does not.
#[test]
fn browser_long_labels_scroll_while_hovered() {
    use crate::views::browser::{disk_key, rows};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("os_browser_marquee_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("A very long file name that does not fit in the browser.mid"),
        b"x",
    )
    .unwrap();
    std::fs::write(dir.join("Short.mid"), b"x").unwrap();
    let mut app = App::new(None);
    app.state.browser_folders.push(dir.clone());
    app.state.browser_open.insert(disk_key(&dir));
    frame(&mut app, &mut c, None);
    let at = |app: &App, label: &str| {
        let i = rows(&app.state)
            .iter()
            .position(|r| r.label.starts_with(label))
            .expect("the row");
        hit_rect(app, &Action::BrowserRow(i))
    };
    let long = at(&app, "A very long");
    app.mouse_move(long.cx(), long.cy());
    frame(&mut app, &mut c, None);
    let m = app
        .state
        .browser_marquee
        .borrow()
        .clone()
        .expect("scrolling");
    assert!(m.over > 0.0 && m.off == 0.0, "still at first: {m:?}");
    assert!(app.animating());
    // Two seconds on, its rect is repainted and the label has moved.
    app.state.browser_marquee.get_mut().as_mut().unwrap().since -=
        std::time::Duration::from_secs(2);
    app.take_damage();
    app.marquee_tick(std::time::Instant::now());
    assert!(app.has_damage());
    frame(&mut app, &mut c, None);
    assert!(app.state.browser_marquee.borrow().as_ref().unwrap().off > 0.0);
    let short = at(&app, "Short");
    app.mouse_move(short.cx(), short.cy());
    frame(&mut app, &mut c, None);
    assert!(app.state.browser_marquee.borrow().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn browser_menu_and_search() {
    use crate::views::browser::{rows, Item};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state
        .session
        .project
        .project_mut_for_test()
        .patterns
        .push(model::Pattern {
            number: 2,
            name: Some("Kick + Clap".into()),
            ..Default::default()
        });
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    // The â–¸ opens the menu; its items follow the screenshot.
    let r0 = hit_rect(&app, &Action::BrowserMenu);
    click(&mut app, &mut c, r0);
    let labels: Vec<String> = app
        .state
        .playlist
        .popup
        .as_ref()
        .expect("menu")
        .items
        .iter()
        .map(|i| i.label.to_string())
        .collect();
    assert_eq!(labels[0], "Search");
    assert!(labels.iter().any(|l| l == "Rescan plugins (fast)"));
    // Toggle "Show parent folders in search results".
    let i = labels
        .iter()
        .position(|l| l == "Show parent folders in search results")
        .unwrap();
    let r0 = hit_rect(&app, &Action::PlPopup(i));
    click(&mut app, &mut c, r0);
    assert!(app.state.playlist.popup.is_none());
    assert!(crate::views::browser::opt(&app.state, "parents"));
    // Click the search box and type: the whole tree is searched, closed nodes included.
    let r0 = hit_rect(&app, &Action::BrowserSearch);
    click(&mut app, &mut c, r0);
    assert!(app.state.browser_search_focus);
    for ch in ["k", "i", "c", "k"] {
        app.key(&Key::Character(String::from(ch)), false, false);
    }
    assert_eq!(app.state.browser_search, "kick");
    let r = rows(&app.state);
    // Parents kept: Current project > Patterns > Kick + Clap, and Generators > Kick.
    assert_eq!(r[0].label, "Current project");
    assert!(r.iter().any(|r| r.item == Item::Pattern(2)));
    assert!(r.iter().any(|r| r.label == "Kick" && r.depth == 2));
    // Find next selects the first match, then the second.
    app.key(&Key::Named(NamedKey::F3), false, false);
    let first = app.state.browser_sel.clone().unwrap();
    app.key(&Key::Named(NamedKey::F3), false, false);
    let second = app.state.browser_sel.clone().unwrap();
    assert_ne!(second, first);
    app.key(&Key::Named(NamedKey::F2), false, false);
    assert_eq!(app.state.browser_sel.clone().unwrap(), first);
    // Parents off: matches listed flat.
    app.state.browser_opts.remove("parents");
    assert!(
        rows(&app.state)
            .iter()
            .all(|r| r.depth == 0 && crate::browser::matches(&app.state, r, "kick"))
    );
    // Navigation history: back = the second match (first, second, first), forward = first again.
    app.browser_cmd(crate::browser::BCmd::History(-1));
    assert_eq!(app.state.browser_sel.clone().unwrap(), second);
    app.browser_cmd(crate::browser::BCmd::History(1));
    assert_eq!(app.state.browser_sel.clone().unwrap(), first);
    // Esc clears the search and leaves the box.
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(app.state.browser_search.is_empty() && !app.state.browser_search_focus);
    assert_eq!(rows(&app.state).len(), 6);
    // The search field stays below the tabs.
    assert!(crate::views::browser::list_top(&app.state) > 170.0);
    frame(&mut app, &mut c, None);
    assert!(
        app.hits
            .iter()
            .any(|h| h.action == Action::BrowserSearch && h.rect.y < 200.0)
    );
}

/// Playlist / Mixer / Piano roll windows: drag the title bar, resize from the edges (down to the
/// minimum size), minimize and maximize; damage repaints match full frames.
#[test]
fn window_move_resize_min_max() {
    window_move_resize_in();
}
