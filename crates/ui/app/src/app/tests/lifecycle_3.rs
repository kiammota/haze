// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Opening, loading and saving leave no unsaved changes; an edit does; "Save new version" numbers the file.
#[test]
fn unsaved_changes_and_new_versions() {
    let dir = std::env::temp_dir().join(format!("os_versions_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(None);
    assert!(!app.unsaved(), "a fresh project");
    app.save_to_for_test(dir.join("Song.hz"));
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    app.open_for_test(dir.join("Song.hz"));
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    app.wait_for_project_loading();
    for _ in 0..5 {
        app.tick();
        app.paint(&mut canvas, None);
    }
    assert!(!app.unsaved(), "opening and loading change nothing");
    app.state.set_tempo(99.0);
    assert!(app.unsaved(), "an edit is unsaved");
    app.act(Action::MenuItem(0, views::menus::FILE_SAVE));
    assert!(!app.unsaved(), "saved");
    app.act(Action::MenuItem(0, views::menus::FILE_SAVE_VERSION));
    assert_eq!(
        app.state.session.path.as_deref(),
        Some(dir.join("Song_2.hz").as_path())
    );
    app.act(Action::MenuItem(0, views::menus::FILE_SAVE_VERSION));
    assert_eq!(
        app.state.session.path.as_deref(),
        Some(dir.join("Song_3.hz").as_path())
    );
    assert!(dir.join("Song_2.hz").exists() && dir.join("Song_3.hz").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Saving an imported FLP creates a separate HZ project and preserves the source.
#[test]
fn flps_migrate_to_hz_files() {
    use crate::dialog::fake;
    let dir = std::env::temp_dir().join(format!("os_lemon_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(None);
    app.state.set_tempo(123.0);
    let flp = dir.join("Old.flp");
    app.save_to(flp.clone());
    let plain = flp::FlpFile::parse(&std::fs::read(&flp).unwrap()).unwrap();
    assert!(
        !flp::lemon::is_lemon(&plain),
        "a target named .flp is still written as an FLP"
    );
    let before = std::fs::read(&flp).unwrap();
    let mut app = App::new(None);
    app.open_for_test(flp.clone());
    assert_eq!(app.state.tempo(), 123.0);
    app.state.set_tempo(124.0);
    let lemon = dir.join("Old.hz");
    let asked = fake::shown().1;
    fake::answer(None);
    app.act(Action::MenuItem(0, views::menus::FILE_SAVE));
    assert_eq!(fake::shown().1, asked + 1, "Save on an FLP asks for a name");
    assert!(!lemon.exists(), "cancelled: nothing written");
    assert_eq!(
        std::fs::read(&flp).unwrap(),
        before,
        "the FLP is not written"
    );
    assert!(app.unsaved());
    fake::answer(Some(lemon.clone()));
    app.act(Action::MenuItem(0, views::menus::FILE_SAVE));
    assert_eq!(
        app.state.session.path.as_deref(),
        Some(lemon.as_path()),
        "the project now lives in the .hz file"
    );
    assert!(!app.unsaved());
    assert_eq!(
        std::fs::read(&flp).unwrap(),
        before,
        "the FLP is still not written"
    );
    let mut saved = App::new(None);
    saved.open_for_test(lemon.clone());
    let file = saved
        .state
        .session
        .file
        .as_ref()
        .expect("embedded project in HZ");
    assert_eq!(flp::lemon::version(file), Some(flp::lemon::VERSION));
    assert_eq!(
        flp::lemon::saved_by_text(file),
        Some(format!("Haze {}", crate::version::VERSION))
    );
    // Save again: in place, no dialog.
    app.state.set_tempo(125.0);
    app.act(Action::MenuItem(0, views::menus::FILE_SAVE));
    assert_eq!(fake::shown().1, asked + 2);
    let mut back = App::new(None);
    back.open_for_test(lemon.clone());
    assert_eq!(
        (back.state.tempo(), back.state.session.path.as_deref()),
        (125.0, Some(lemon.as_path()))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Playback tool holds the notes under its line, at their velocities, until they are left or the button goes up;
/// moving up or down starts nothing new (issues #349, #305).
#[test]
fn the_playback_tool_holds_what_its_line_is_on() {
    let (mut app, mut c) = piano_with_note(37);
    let n = piano::notes(&app.state.session)[0];
    let mut other = n;
    other.key += 3;
    other.velocity = 90;
    piano::pattern_mut(&mut app.state.session).notes.push(other);
    app.state.piano.tool = Tool::Playback;
    frame(&mut app, &mut c, None);
    let r = app.piano_geom().unwrap().note_rect(&n).unwrap();
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    let mut held: Vec<(u16, u8)> = app.scrub_notes.iter().map(|&(_, k, v)| (k, v)).collect();
    held.sort_unstable();
    assert_eq!(
        held,
        [(n.key, 37), (other.key, 90)],
        "the whole chord sounds, each at its velocity"
    );
    app.mouse_move(r.cx(), r.cy() - 100.0);
    assert_eq!(app.scrub_notes.len(), 2, "moving up keeps them held");
    app.mouse_move(r.right() + 200.0, r.cy());
    assert!(app.scrub_notes.is_empty(), "the line left them");
    app.mouse_move(r.cx(), r.cy());
    assert_eq!(app.scrub_notes.len(), 2, "back on them");
    app.mouse_up();
    assert!(app.scrub_notes.is_empty(), "they stop with the button");
}

/// Shift+Ctrl+S is Save as: it asks where and leaves the open file as it was. Ctrl+S saves in place without asking.
/// Shift+Ctrl+O / R / N have no command: they neither open, export nor write a new version.
#[test]
fn shift_ctrl_s_is_save_as() {
    use crate::dialog::fake;
    use crate::keys::Key;
    let dir = std::env::temp_dir().join(format!("os_save_as_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    // Something to export, so Ctrl+R gets as far as its file dialog.
    app.state.session.project.project_mut_for_test().patterns[0]
        .notes
        .push(Note::step(0, 0));
    let song = dir.join("Song.hz");
    app.save_to_for_test(song.clone());
    let before = std::fs::read(&song).unwrap();
    let key = |app: &mut App, k: &str, shift: bool| {
        app.shift = shift;
        app.key(&Key::Character(k.into()), true, false);
        app.shift = false;
    };

    app.state.set_tempo(99.0);
    key(&mut app, "S", true);
    assert_eq!(fake::shown(), (0, 1), "Save as asks where");
    assert_eq!(
        std::fs::read(&song).unwrap(),
        before,
        "cancelled: the open file is not written"
    );
    assert!(app.unsaved());
    let other = dir.join("Other.hz");
    fake::answer(Some(other.clone()));
    key(&mut app, "S", true);
    assert_eq!(app.state.session.path.as_deref(), Some(other.as_path()));
    assert!(other.exists() && !app.unsaved(), "saved to the chosen file");
    assert_eq!(
        std::fs::read(&song).unwrap(),
        before,
        "the old file is left as it was"
    );

    let export_form = |app: &App| {
        matches!(
            app.state.dialogs.last().map(|d| &d.body),
            Some(crate::dialog::Body::Project(
                crate::project_forms::Form::Export(_)
            ))
        )
    };
    let escape = |app: &mut App| app.key(&Key::Named(crate::keys::NamedKey::Escape), false, false);
    for k in ["O", "N"] {
        key(&mut app, k, true);
    }
    key(&mut app, "R", true);
    assert!(
        export_form(&app),
        "Shift+Ctrl+R opens the Export form (MP3)"
    );
    escape(&mut app);
    assert_eq!(fake::shown(), (0, 2), "no open or file dialog");
    assert!(app.state.session.export.is_none());
    assert!(!dir.join("Other_2.hz").exists(), "no new version");

    app.state.set_tempo(100.0);
    key(&mut app, "s", false);
    assert_eq!(fake::shown(), (0, 2), "Ctrl+S does not ask");
    assert!(!app.unsaved(), "Ctrl+S saved in place");
    key(&mut app, "n", false);
    assert!(
        dir.join("Other_2.hz").exists(),
        "Ctrl+N still saves a new version"
    );
    key(&mut app, "o", false);
    assert_eq!(fake::shown(), (1, 2), "Ctrl+O still asks for a file");
    key(&mut app, "r", false);
    assert!(export_form(&app), "Ctrl+R opens the Export form");
    escape(&mut app);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Play / pause / stop and the PAT / SONG switch drive one consistent state: the playheads follow the playing
/// mode and tick, pause holds the tick, stop rewinds (needs an audio device).
#[test]
#[ignore]
fn transport_states_and_modes() {
    use crate::transport::State as T;
    let step = || std::thread::sleep(std::time::Duration::from_millis(250));
    let mut app = App::new(None);
    let ch = app.state.session.project.channels[0].index;
    app.state.session.project.project_mut_for_test().patterns = vec![Pattern {
        number: 1,
        notes: (0..8)
            .map(|i| Note {
                length: 24,
                key: 60,
                ..Note::step(ch, i * 48)
            })
            .collect(),
        ..Pattern::default()
    }];
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements = vec![model::Arrangement {
        number: 1,
        name: None,
        clips: vec![model::Clip::new(
            0,
            384 * 4,
            0,
            model::ClipSource::Pattern(1),
        )],
        ..Default::default()
    }];
    // Song mode. A device opening for the first time may take a while.
    app.act(Action::PatSong(true));
    app.act(Action::Play);
    let start = std::time::Instant::now();
    while app.state.session.transport.tick() <= 10.0
        && start.elapsed() < std::time::Duration::from_secs(3)
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(app.state.session.transport.state(), T::Playing);
    assert!(
        app.state.session.transport.song() && app.state.session.transport.tick() > 10.0,
        "song tick {}",
        app.state.session.transport.tick()
    );
    // Pause holds the tick in place; Play resumes from it (no restart).
    app.act(Action::Play);
    step();
    let held = app.state.session.transport.tick();
    assert_eq!(app.state.session.transport.state(), T::Paused);
    step();
    assert_eq!(
        app.state.session.transport.tick(),
        held,
        "paused tick holds"
    );
    app.act(Action::Play);
    step();
    assert!(
        app.state.session.transport.tick() > held,
        "resumed from {held}: {}",
        app.state.session.transport.tick()
    );
    // Switching to PAT restarts in pattern mode, which loops inside one bar.
    app.act(Action::PatSong(false));
    step();
    assert!(app.state.session.transport.playing() && !app.state.session.transport.song());
    assert!(app.state.session.transport.tick() < 384.0 + 1.0);
    // Stop rewinds and stays stopped.
    app.act(Action::Stop);
    step();
    assert_eq!(
        (
            app.state.session.transport.state(),
            app.state.session.transport.tick()
        ),
        (T::Stopped, 0.0)
    );
    // An empty playlist still runs the transport in SONG mode.
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements
        .clear();
    app.act(Action::PatSong(true));
    app.act(Action::Play);
    step();
    assert_eq!(app.state.session.transport.state(), T::Playing);
}

/// The time display's right-click menu (spec: ui/time-display.md Â§1, Â§3): every mode and middle unit works, one
/// dot each; a left click goes between Bar and M:S:CS, and from SMPTE to Bar.
#[test]
fn time_display_modes() {
    use crate::clock::{Mode, RATES};
    use crate::playlist::Mark;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    frame(&mut app, &mut c, None);
    let clock = hit_rect(&app, &Action::Clock);
    let pick = |app: &mut App, c: &mut Canvas, label: &str| {
        app.mouse_move(clock.cx(), clock.cy());
        app.mouse_down_right();
        app.mouse_up();
        frame(app, c, None);
        let items = &app
            .state
            .playlist
            .popup
            .as_ref()
            .expect("the clock menu")
            .items;
        assert!(
            items
                .iter()
                .filter(|it| it.label != "Mode" && it.label != "Middle unit")
                .all(|it| it.enabled)
        );
        let i = items.iter().position(|it| it.label == label).unwrap();
        let r = hit_rect(app, &Action::PlPopup(i));
        click(app, c, r);
        assert!(app.state.playlist.popup.is_none());
    };
    let dots = |app: &App| {
        let p = views::menus::clock_popup(&app.state, 0.0, 0.0);
        p.items
            .into_iter()
            .filter(|it| it.mark == Mark::Radio(true))
            .map(|it| it.label)
            .collect::<Vec<_>>()
    };
    assert_eq!(dots(&app), ["Bar : Beat/Step : Tick", "Step"]);
    assert_eq!(
        views::menus::clock_popup(&app.state, 0.0, 0.0).items.len(),
        2 + 2 + RATES.len() + 2
    );
    pick(&mut app, &mut c, "SMPTE 29.97 fps (drop)");
    assert_eq!(app.state.clock.mode, Mode::Smpte(3));
    assert_eq!(dots(&app), ["SMPTE 29.97 fps (drop)", "Step"]);
    assert_eq!(
        app.hits
            .iter()
            .find(|h| h.action == Action::Clock)
            .unwrap()
            .hint,
        "Song position (minute:second:frame)"
    );
    // A left click from SMPTE: Bar; then M:S:CS and back.
    click(&mut app, &mut c, clock);
    assert_eq!(app.state.clock.mode, Mode::Bar);
    click(&mut app, &mut c, clock);
    assert_eq!(app.state.clock.mode, Mode::Msc);
    click(&mut app, &mut c, clock);
    pick(&mut app, &mut c, "Beat");
    assert_eq!(dots(&app), ["Bar : Beat/Step : Tick", "Beat"]);
    assert_eq!(
        app.hits
            .iter()
            .find(|h| h.action == Action::Clock)
            .unwrap()
            .hint,
        "Song position (bar:beat:tick)"
    );
    pick(&mut app, &mut c, "Minute : Second : Centisecond");
    assert!(app.state.clock.mode == Mode::Msc && app.state.clock.beat);
    // Kept for the next start (settings.txt).
    assert_eq!(App::new(None).state.clock, app.state.clock);
}

/// The Toolbars switches but Hide, and the time display's mode, are found again at the next start (settings.txt;
/// spec: ui/toolbar-menu.md Â§8, ui/time-display.md Â§3).
#[test]
fn header_settings_are_kept() {
    use views::toolbar::{Opts, Switch};
    let mut app = App::new(None);
    assert_eq!(
        (app.state.toolbar, app.state.clock),
        (Opts::default(), crate::clock::Clock::default())
    );
    for sw in [
        Switch::Separators,
        Switch::Flat,
        Switch::HintBar,
        Switch::Hide,
    ] {
        app.toolbar_switch(sw);
    }
    app.act(Action::Clock);
    let next = App::new(None);
    assert_eq!(
        next.state.toolbar,
        Opts {
            separators: false,
            flat: true,
            hint_bar: true,
            hidden: false,
            chords: false
        }
    );
    assert_eq!(next.state.clock.mode, crate::clock::Mode::Msc);
}
