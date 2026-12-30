// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Comprehensive regression tests for:
//! 1. Centralized focus hierarchy & event consumption (zero typing MIDI / Playlist / Piano Roll leaks).
//! 2. Automatic release of held typing-keyboard MIDI notes on focus transitions (zero stuck notes).
//! 3. Shared fuzzy finder ranking, aliases, diacritics, typos, MRU boost, and match highlights.
//! 4. Multi-frame clock-stepped live animations & localized damage equivalence across Off/Subtle/Polished/Playful.

use super::*;
use crate::anim::Level;
use crate::keys::{Key, KeyCode, NamedKey};

#[test]
fn pointer_leaves_browser_search_for_playlist_without_clicking() {
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    app.state.wins[0].maxed = false;
    app.state.wins[0].rect = Rect::new(230.0, 100.0, 1100.0, 650.0);
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);
    app.mouse_move(400.0, 350.0);
    assert!(app.pl_focus());

    app.key_on(None, &Key::Character("f".into()), true, false);
    app.key_on(None, &Key::Character("p".into()), false, false);
    app.key_on(None, &Key::Named(NamedKey::Space), false, false);
    assert_eq!(app.state.browser_search, "p ");
    assert!(!app.state.session.transport.playing());

    app.mouse_move(420.0, 350.0);
    assert!(!app.state.browser_search_focus);
    assert!(app.pl_focus());
    let transport = app.state.session.transport.watch();
    let generation = transport.generation();
    app.key_on(None, &Key::Named(NamedKey::Space), false, false);
    assert_eq!(
        transport.generation(),
        generation + 1,
        "Space requested playback from the playlist"
    );
    assert_eq!(app.state.browser_search, "p ");
}

#[test]
fn settings_search_releases_keyboard_to_visible_playlist() {
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist, Win::PianoRoll];
    app.state.wins[0].maxed = false;
    app.state.wins[0].rect = Rect::new(230.0, 100.0, 1100.0, 650.0);
    app.state.wins[2].maxed = false;
    app.state.wins[2].rect = Rect::new(1000.0, 400.0, 700.0, 500.0);
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);
    app.mouse_move(400.0, 350.0);
    assert!(
        app.pl_focus(),
        "the visible playlist receives focus even behind the piano roll"
    );

    app.open_settings(views::settings::GENERAL);
    assert!(!crate::focus::allows_typing_midi(&app));
    app.state.settings.at = Some((700.0, 70.0));
    app.state.settings.size = Some((600.0, 600.0));
    app.key_on(None, &Key::Character("f".into()), true, false);
    app.key_on(None, &Key::Character("x".into()), false, false);
    assert_eq!(app.state.settings.find, "x");
    frame(&mut app, &mut canvas, None);
    app.mouse_move(420.0, 350.0);
    assert!(app.state.settings.open);
    assert!(
        app.state.settings.finding,
        "hover preserves the search's keyboard focus"
    );
    app.mouse_move(400.0, 110.0);
    app.mouse_down();
    app.mouse_up();
    app.mouse_move(420.0, 350.0);
    assert!(!app.state.settings.finding);
    assert!(app.pl_focus());
    let transport = app.state.session.transport.watch();
    let generation = transport.generation();
    app.key_on(None, &Key::Named(NamedKey::Space), false, false);
    // A missing audio device can stop playback before the test reads the state.
    assert_eq!(
        transport.generation(),
        generation + 1,
        "Space requested playback from the playlist"
    );
    assert_eq!(app.state.settings.find, "x");
}

#[test]
fn settings_search_updates_without_restarting_the_pane_animation() {
    let level = crate::anim::level();
    crate::anim::set_clock(true);
    crate::anim::set_level(Level::Polished);
    let mut app = App::new(None);
    let mut canvas = Canvas::new(1280, 760, 1.0).expect("canvas");
    app.open_settings(views::settings::GENERAL);
    frame(&mut app, &mut canvas, None);
    crate::anim::advance(1000);
    frame(&mut app, &mut canvas, None);

    app.settings_find_key(&Key::Character("f".into()), true, false, false);
    for (i, letter) in ["a", "u", "d", "i", "o"].into_iter().enumerate() {
        app.settings_find_key(&Key::Character(letter.into()), false, false, false);
        frame(&mut app, &mut canvas, None);
        assert_eq!(app.state.settings.find, "audio"[..=i]);
        assert!(
            !app.state.motion.borrow().moving(),
            "typing {letter} must not animate the pane"
        );
        crate::anim::advance(16);
    }
    crate::anim::set_level(level);
    crate::anim::set_clock(false);
}

#[test]
fn native_plugin_entry_releases_browser_search_without_raising_windows() {
    let mut app = App::new(None);
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);
    app.mouse_move(40.0, 250.0);
    app.browser_jump(crate::browser::Jump::Find);
    let order = app.state.z.clone();
    app.set_pointer_focus(crate::focus::PointerFocus::Window(Win::Hosted(0)));
    assert!(!app.state.browser_search_focus);
    assert!(!app.browser_takes_typing());
    assert_eq!(app.keyboard_window(), Some(Win::Hosted(0)));
    assert_eq!(app.state.z, order);
    app.mouse_move(50.0, 250.0);
    assert_eq!(app.keyboard_window(), Some(Win::Browser));
}

#[test]
fn leaving_a_name_box_finishes_the_edit() {
    let mut app = App::new(None);
    crate::patterns::open_name_box(
        &mut app.state,
        crate::patterns::BoxTarget::Name(1),
        (100.0, 100.0),
    );
    app.state.pat_ui.name_box.as_mut().unwrap().text = "New pattern".into();
    app.set_pointer_focus(crate::focus::PointerFocus::Window(Win::Playlist));
    assert!(app.state.pat_ui.name_box.is_none());
    assert_eq!(app.keyboard_window(), Some(Win::Playlist));
}

#[test]
fn pointer_outline_is_drawn_only_for_windows() {
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    app.state.wins[0].maxed = false;
    app.state.wins[0].rect = Rect::new(230.0, 100.0, 1100.0, 650.0);
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    frame(&mut app, &mut canvas, None);
    let original = canvas.pixmap.clone();

    app.state.pointer_focus = Some(crate::focus::PointerFocus::Window(Win::Playlist));
    frame(&mut app, &mut canvas, None);
    assert_ne!(canvas.pixmap.pixel(231, 200), original.pixel(231, 200));
    assert_eq!(canvas.pixmap.pixel(100, 200), original.pixel(100, 200));

    app.state.pointer_focus = Some(crate::focus::PointerFocus::Window(Win::Browser));
    frame(&mut app, &mut canvas, None);
    assert_eq!(canvas.pixmap.pixel(231, 200), original.pixel(231, 200));
}

fn setup_daw_app() -> App {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    for name in ["HazeSynth Pro", "Vintage Piano", "FabFilter Pro-Q 3"] {
        app.state
            .session
            .plugins
            .available
            .push(crate::plugin_db::fake(name, host::Kind::Instrument));
    }
    for name in ["Space Reverb", "Hazeum", "Tape Delay"] {
        app.state
            .session
            .plugins
            .effects
            .push(crate::plugin_db::fake(name, host::Kind::Effect));
    }
    app.state.plugdb.rebuild(&app.state.session.plugins);
    // Ensure typing-to-piano keyboard is active and Playlist/PianoRoll/Rack/Mixer are all shown.
    if !app.typing_on() {
        app.toggle_typing();
    }
    for w in [Win::Playlist, Win::PianoRoll, Win::ChannelRack, Win::Mixer] {
        app.state.raise(w);
    }
    app
}

fn simulate_runtime_press(
    app: &mut App,
    code: KeyCode,
    key: Key,
    ctrl: bool,
    alt: bool,
    repeat: bool,
) {
    app.ctrl = ctrl;
    app.alt = alt;
    app.repeat = repeat;
    app.code = Some(code);
    if app.typing_key(code, true, ctrl, alt) {
        app.repeat = false;
        app.code = None;
        return;
    }
    app.key_on(app.state.surface, &key, ctrl, alt);
    app.repeat = false;
    app.code = None;
}

#[test]
fn typing_in_all_search_fields_during_playback_blocks_midi_and_workspace_shortcuts() {
    let mut app = setup_daw_app();
    let mut c = Canvas::new(1280, 760, 1.0).expect("canvas");
    frame(&mut app, &mut c, None);

    // Put Playlist & Piano Roll behind and simulate playback. A real Play can
    // stop asynchronously when the CI runner has no audio device.
    app.state.raise(Win::PianoRoll);
    app.state.raise(Win::Playlist);
    app.state
        .session
        .transport
        .pretend_at(0.0, app.state.song_mode());
    assert!(
        app.state.session.transport.playing(),
        "playback started cleanly"
    );

    let initial_song_mode = app.state.song_mode();
    let initial_notes = crate::piano::notes(&app.state.session).len();
    let initial_rec = app.state.toggles.contains(&"record");
    let initial_tool = app.state.piano.tool;
    let initial_pl_scroll = app.state.playlist_scroll;

    let type_attack_keys = |app: &mut App| {
        // Every musical/shortcut key: note letters (z/c/v/q/e/r/l/b/p), Space, ArrowLeft/Right, Backspace, Tab.
        simulate_runtime_press(
            app,
            KeyCode::KeyZ,
            Key::Character("z".into()),
            false,
            false,
            false,
        );
        simulate_runtime_press(
            app,
            KeyCode::KeyC,
            Key::Character("c".into()),
            false,
            false,
            false,
        );
        simulate_runtime_press(
            app,
            KeyCode::KeyL,
            Key::Character("l".into()),
            false,
            false,
            false,
        );
        simulate_runtime_press(
            app,
            KeyCode::KeyR,
            Key::Character("r".into()),
            false,
            false,
            false,
        );
        simulate_runtime_press(
            app,
            KeyCode::KeyB,
            Key::Character("b".into()),
            false,
            false,
            false,
        );
        simulate_runtime_press(
            app,
            KeyCode::Space,
            Key::Named(NamedKey::Space),
            false,
            false,
            false,
        );
        simulate_runtime_press(
            app,
            KeyCode::KeyP,
            Key::Character("p".into()),
            false,
            false,
            false,
        );
        simulate_runtime_press(
            app,
            KeyCode::KeyL,
            Key::Character("l".into()),
            false,
            false,
            false,
        );
        simulate_runtime_press(
            app,
            KeyCode::ArrowLeft,
            Key::Named(NamedKey::ArrowLeft),
            false,
            false,
            false,
        );
        simulate_runtime_press(
            app,
            KeyCode::ArrowRight,
            Key::Named(NamedKey::ArrowRight),
            false,
            false,
            false,
        );
        simulate_runtime_press(
            app,
            KeyCode::Tab,
            Key::Named(NamedKey::Tab),
            false,
            false,
            false,
        );
    };

    // 1. Browser search focused: click / focus Browser Search during playback.
    let br_search = hit_rect(&app, &Action::BrowserSearch);
    click(&mut app, &mut c, br_search);
    assert_eq!(
        crate::focus::active_text_focus(&app),
        Some(crate::focus::TextFocus::BrowserSearch)
    );
    type_attack_keys(&mut app);
    // Repeat Backspace removes trailing 'l' and leaves "zclrb p".
    simulate_runtime_press(
        &mut app,
        KeyCode::Backspace,
        Key::Named(NamedKey::Backspace),
        false,
        false,
        true,
    );
    assert_eq!(app.state.browser_search, "zclrb p");
    assert!(
        app.typing_held.is_empty() && app.state.piano.typed.is_empty(),
        "Browser Search blocked MIDI"
    );
    assert!(
        app.state.session.transport.playing(),
        "Space in Browser Search did NOT stop playback"
    );
    assert_eq!(
        app.state.song_mode(),
        initial_song_mode,
        "L in Browser Search did NOT flip PAT/SONG"
    );
    assert_eq!(
        app.state.toggles.contains(&"record"),
        initial_rec,
        "R in Browser Search did NOT toggle record"
    );
    assert_eq!(
        app.state.piano.tool, initial_tool,
        "B/P in Browser Search did NOT switch Piano Roll tool"
    );
    assert_eq!(crate::piano::notes(&app.state.session).len(), initial_notes);
    assert_eq!(app.state.playlist_scroll, initial_pl_scroll);
    // IME composition into Browser Search works safely.
    assert!(app.ime_commit(None, " café"));
    assert_eq!(app.state.browser_search, "zclrb p café");

    // 2. Unified Settings Search (Ctrl+, then Ctrl+F).
    app.key_on(None, &Key::Character(",".into()), true, false);
    assert!(app.state.settings.open);
    app.key_on(None, &Key::Character("f".into()), true, false);
    assert_eq!(
        crate::focus::active_text_focus(&app),
        Some(crate::focus::TextFocus::SettingsFind)
    );
    assert!(
        !app.state.browser_search_focus,
        "browser search lost focus when Settings opened"
    );
    type_attack_keys(&mut app);
    simulate_runtime_press(
        &mut app,
        KeyCode::Backspace,
        Key::Named(NamedKey::Backspace),
        false,
        false,
        true,
    );
    assert_eq!(app.state.settings.find, "zclrb p");
    assert!(app.typing_held.is_empty() && app.state.session.transport.playing());
    assert_eq!(app.state.song_mode(), initial_song_mode);

    // 3. Plugin Manager Find box (Settings > Plugins > Find).
    app.settings_act(views::settings::SAct::Tab(views::settings::PLUGINS));
    app.plugin_act(views::settings::Plug::Find);
    assert_eq!(
        crate::focus::active_text_focus(&app),
        Some(crate::focus::TextFocus::PluginManagerFind)
    );
    type_attack_keys(&mut app);
    simulate_runtime_press(
        &mut app,
        KeyCode::Backspace,
        Key::Named(NamedKey::Backspace),
        false,
        false,
        true,
    );
    assert_eq!(app.state.plugdb.find, "zclrb p");
    assert!(app.typing_held.is_empty() && app.state.session.transport.playing());
    assert_eq!(app.state.song_mode(), initial_song_mode);

    // 4. Command Palette (Ctrl+Shift+P).
    app.shift = true;
    app.key_on(None, &Key::Character("p".into()), true, false);
    app.shift = false;
    assert_eq!(
        crate::focus::active_text_focus(&app),
        Some(crate::focus::TextFocus::CommandPalette)
    );
    assert!(!app.state.plugdb.finding);
    type_attack_keys(&mut app);
    simulate_runtime_press(
        &mut app,
        KeyCode::Backspace,
        Key::Named(NamedKey::Backspace),
        false,
        false,
        true,
    );
    assert_eq!(app.state.cmd_palette.query, "zclrb p");
    assert!(app.typing_held.is_empty() && app.state.session.transport.playing());
    assert_eq!(app.state.song_mode(), initial_song_mode);
    app.close_command_palette();

    // 5. Plugin Palette (F8).
    app.open_plugin_palette(crate::plugin_menu::Target::All, (100.0, 100.0), None);
    assert_eq!(
        crate::focus::active_text_focus(&app),
        Some(crate::focus::TextFocus::PluginPalette)
    );
    type_attack_keys(&mut app);
    simulate_runtime_press(
        &mut app,
        KeyCode::Backspace,
        Key::Named(NamedKey::Backspace),
        false,
        false,
        true,
    );
    assert_eq!(app.state.palette.query, "zclrb p");
    assert!(app.typing_held.is_empty() && app.state.session.transport.playing());
    assert_eq!(app.state.song_mode(), initial_song_mode);
}

#[test]
fn held_typing_notes_survive_internal_focus_changes_and_release_on_key_up() {
    let mut app = setup_daw_app();
    let mut canvas = Canvas::new(1280, 760, 1.0).expect("canvas");
    app.state.settings.open = false;
    app.state.cmd_palette.open = false;
    app.state.menu_open = None;
    frame(&mut app, &mut canvas, None);

    for code in [KeyCode::KeyZ, KeyCode::KeyX, KeyCode::KeyC] {
        assert!(app.typing_key(code, true, false, false));
    }
    let search = hit_rect(&app, &Action::BrowserSearch);
    click(&mut app, &mut canvas, search);
    assert_eq!(
        app.typing_held.len(),
        3,
        "clicking a text field keeps held notes sounding"
    );
    app.key_on(None, &Key::Character(",".into()), true, false);
    assert_eq!(
        app.typing_held.len(),
        3,
        "opening settings keeps held notes sounding"
    );
    for code in [KeyCode::KeyZ, KeyCode::KeyX, KeyCode::KeyC] {
        assert!(app.typing_key(code, false, false, false));
    }
    assert!(app.typing_held.is_empty() && app.state.piano.typed.is_empty());
}

#[test]
fn fuzzy_finder_integration_handles_aliases_highlights_mru_and_keyboard_navigation() {
    let mut app = setup_daw_app();

    // Verify all prompt fuzzy queries rank the expected top entries in Command Palette.
    for (query, expected_substr) in [
        ("plg mgr", "Plugin"),
        ("inst vst", "Install"),
        ("aud buf", "Buffer"),
        ("exp wav", "Export"),
        ("pno rl", "Piano roll"),
        ("hzum", "Hazeum"),
    ] {
        let entries = crate::command_palette::collect_entries(&app.state, query);
        assert!(
            !entries.is_empty(),
            "Command Palette should match `{query}`"
        );
        let top_labels: Vec<&str> = entries.iter().take(6).map(|e| e.label.as_str()).collect();
        assert!(
            top_labels
                .iter()
                .any(|l| l.to_lowercase().contains(&expected_substr.to_lowercase())),
            "query `{query}` expected `{expected_substr}` in top 6 results, got {top_labels:?}"
        );
        // Verify matched highlight indices exist on top result.
        assert!(
            !entries[0].label_indices.is_empty() || !entries[0].sub_indices.is_empty(),
            "top match for `{query}` should produce highlight indices"
        );
    }

    // MRU / usage boost: executing an effect promotes it in subsequent short searches without breaking relevance.
    app.open_command_palette();
    for ch in "Tape Delay".chars() {
        app.key_on(None, &Key::Character(ch.to_string()), false, false);
    }
    app.key_on(None, &Key::Named(NamedKey::Enter), false, false);
    assert!(!app.state.cmd_palette.open);
    let tape_boost = app.state.cmd_palette.history.boost("fx:Tape Delay");
    assert!(tape_boost > 0 && tape_boost <= 140);

    // Keyboard-only navigation across Command Palette (Esc clears query first, then Up/Down/Esc closes).
    app.open_command_palette();
    if !app.state.cmd_palette.query.is_empty() {
        app.key_on(None, &Key::Named(NamedKey::Escape), false, false);
        assert!(app.state.cmd_palette.open && app.state.cmd_palette.query.is_empty());
    }
    app.key_on(None, &Key::Named(NamedKey::ArrowDown), false, false);
    app.key_on(None, &Key::Named(NamedKey::ArrowDown), false, false);
    assert_eq!(app.state.cmd_palette.selected, 2);
    app.key_on(None, &Key::Named(NamedKey::ArrowUp), false, false);
    assert_eq!(app.state.cmd_palette.selected, 1);
    app.key_on(None, &Key::Named(NamedKey::Escape), false, false);
    assert!(!app.state.cmd_palette.open);
}

#[test]
fn menu_command_palette_and_settings_animations_progress_over_frames_and_respect_levels() {
    crate::anim::set_clock(true);
    let mut app = setup_daw_app();
    let mut c = Canvas::new(1280, 760, 1.0).expect("canvas");
    let mut whole = Canvas::new(1280, 760, 1.0).expect("canvas");

    let run_sequence =
        |app: &mut App, c: &mut Canvas, whole: &mut Canvas, what: &str| -> (usize, Vec<Vec<u8>>) {
            frame(app, c, None);
            frame(app, whole, None);
            let _ = app.take_damage();
            let mut snaps = vec![c.pixmap.data().to_vec()];
            let mut frames = 0usize;
            while app.state.motion.borrow().moving() && frames < 45 {
                crate::anim::advance(16);
                app.tick();
                let d = app.take_damage();
                frame_damage(app, c, d);
                frame(app, whole, None);
                assert_same(c, whole, what);
                snaps.push(c.pixmap.data().to_vec());
                frames += 1;
            }
            (frames, snaps)
        };

    // 1. Level::Off -> completes immediately in 0 animation frames.
    crate::anim::set_level(Level::Off);
    app.open_command_palette();
    let (off_frames, _) = run_sequence(&mut app, &mut c, &mut whole, "palette Off");
    assert_eq!(off_frames, 0, "Level::Off completes instantaneously");
    app.close_command_palette();
    frame(&mut app, &mut c, None);

    // 2. Subtle, Polished, Playful -> all animate multi-frame sequences and produce evolving pixels!
    for level in [Level::Subtle, Level::Polished, Level::Playful] {
        crate::anim::set_level(level);
        // Settled baseline first.
        app.state.settings.open = false;
        app.state.cmd_palette.open = false;
        app.state.menu_open = None;
        frame(&mut app, &mut c, None);
        let _ = app.take_damage();

        // A. Command Palette open -> query update -> close ghost fade.
        app.open_command_palette();
        let (open_frames, open_snaps) =
            run_sequence(&mut app, &mut c, &mut whole, "Command Palette open");
        assert!(
            open_frames >= 4,
            "{level:?} Command Palette open animated over {open_frames} frames"
        );
        assert_ne!(
            open_snaps[0],
            *open_snaps.last().unwrap(),
            "{level:?} Command Palette pixels evolve"
        );

        app.key_on(None, &Key::Character("p".into()), false, false);
        app.key_on(None, &Key::Named(NamedKey::ArrowDown), false, false);
        let (nav_frames, nav_snaps) =
            run_sequence(&mut app, &mut c, &mut whole, "Command Palette update");
        assert!(
            nav_frames >= 3,
            "{level:?} query/selection transition animated ({nav_frames} frames)"
        );
        assert_ne!(nav_snaps[0], *nav_snaps.last().unwrap());

        app.close_command_palette();
        let (close_frames, close_snaps) =
            run_sequence(&mut app, &mut c, &mut whole, "Command Palette close");
        assert!(
            close_frames >= 3,
            "{level:?} Command Palette close ghost animated ({close_frames} frames)"
        );
        assert_ne!(close_snaps[0], *close_snaps.last().unwrap());

        // B. Menu Bar open -> horizontal switch File (0) -> Edit (1) -> close.
        app.act(Action::Menu(0));
        let (m_open, _) = run_sequence(&mut app, &mut c, &mut whole, "Menu File open");
        assert!(
            m_open >= 3,
            "{level:?} menu open animated ({m_open} frames)"
        );
        app.key_on(None, &Key::Named(NamedKey::ArrowRight), false, false);
        assert_eq!(app.state.menu_open, Some(1));
        let (m_switch, switch_snaps) =
            run_sequence(&mut app, &mut c, &mut whole, "Menu switch File->Edit");
        assert!(
            m_switch >= 3,
            "{level:?} menu category transition animated ({m_switch} frames)"
        );
        assert_ne!(switch_snaps[0], *switch_snaps.last().unwrap());
        app.key_on(None, &Key::Named(NamedKey::Escape), false, false);
        let (m_close, _) = run_sequence(&mut app, &mut c, &mut whole, "Menu close");
        assert!(
            m_close >= 2,
            "{level:?} menu close ghost animated ({m_close} frames)"
        );

        // C. Settings open -> category switch General -> Plugins -> close.
        app.open_settings(views::settings::GENERAL);
        let (s_open, _) = run_sequence(&mut app, &mut c, &mut whole, "Settings open");
        assert!(
            s_open >= 4,
            "{level:?} Settings open animated ({s_open} frames)"
        );
        app.settings_act(views::settings::SAct::Tab(views::settings::PLUGINS));
        let (s_tab, tab_snaps) =
            run_sequence(&mut app, &mut c, &mut whole, "Settings tab transition");
        assert!(
            s_tab >= 3,
            "{level:?} Settings category transition animated ({s_tab} frames)"
        );
        assert_ne!(tab_snaps[0], *tab_snaps.last().unwrap());
        app.settings_act(views::settings::SAct::Close);
        let (s_close, _) = run_sequence(&mut app, &mut c, &mut whole, "Settings close");
        assert!(
            s_close >= 3,
            "{level:?} Settings close ghost animated ({s_close} frames)"
        );
    }

    crate::anim::set_level(Level::Playful);
    crate::anim::set_clock(false);
}
