// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[test]
fn hz_project_path_is_kept_for_save_and_open() {
    let dir = std::env::temp_dir().join(format!("haze-project-path-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("saved.hz");

    let mut app = App::new(None);
    app.save_to_for_test(path.clone());
    assert_eq!(app.state.session.path.as_deref(), Some(path.as_path()));

    app.save(false);
    assert_eq!(app.state.session.path.as_deref(), Some(path.as_path()));
    assert!(app.state.dialogs.is_empty());

    let mut reopened = App::new(Some(path.clone()));
    reopened.wait_for_project_open();
    assert_eq!(reopened.state.session.path.as_deref(), Some(path.as_path()));
    assert!(crate::recent::list().iter().any(|recent| recent == &path));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ctrl_s_first_save_creates_hz_and_second_save_reuses_it() {
    let dir = std::env::temp_dir().join(format!("haze-ctrl-s-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let chosen = dir.join("keyboard-save");

    crate::dialog::fake::answer(Some(chosen.clone()));
    let mut app = App::new(None);
    app.key(&crate::keys::Key::Character("s".into()), true, false);

    let hz = chosen.with_extension(crate::project_files::EXT);
    assert_eq!(app.state.session.path.as_deref(), Some(hz.as_path()));
    assert!(hz.is_file());

    let shown = crate::dialog::fake::shown();
    app.key(&crate::keys::Key::Character("s".into()), true, false);
    assert_eq!(crate::dialog::fake::shown(), shown);
    assert_eq!(app.state.session.path.as_deref(), Some(hz.as_path()));
    assert!(hz.is_file());

    let mut reopened = App::new(Some(hz.clone()));
    reopened.wait_for_project_open();
    let shown_after_open = crate::dialog::fake::shown();
    reopened.key(&crate::keys::Key::Character("s".into()), true, false);
    assert_eq!(crate::dialog::fake::shown(), shown_after_open);
    assert_eq!(reopened.state.session.path.as_deref(), Some(hz.as_path()));
    assert!(hz.is_file());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ctrl_s_cancel_keeps_project_unsaved_and_pathless() {
    crate::dialog::fake::answer(None);
    let mut app = App::new(None);
    app.state.set_tempo(123.0);
    app.key(&crate::keys::Key::Character("s".into()), true, false);
    assert!(app.state.session.path.is_none());
    assert!(app.unsaved());
}

#[test]
fn ctrl_s_still_reaches_save_while_message_dialog_is_open() {
    let dir = std::env::temp_dir().join(format!("haze-modal-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("modal-save.hz");
    crate::dialog::fake::answer(Some(target.clone()));
    let mut app = App::new(None);
    app.tell(
        crate::dialog::Kind::Warning,
        "Preset warning",
        crate::dialog::spans(&["A plugin preset could not be opened."]),
    );
    app.key(&crate::keys::Key::Character("s".into()), true, false);
    assert_eq!(app.state.session.path.as_deref(), Some(target.as_path()));
    assert!(target.is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project's Edison slots are opened as Tesla with their sample and recording settings, show Tesla's name and
/// keep the file's Edison, whose state Tesla writes back (spec: plugins/tesla/README.md "Opening Edison slots").
#[test]
fn edison_slots_open_as_tesla() {
    use crate::plugins::{fx_key, EDISON_FILE_NAME, HAZE_WAVE};
    use haze_wave::sample::{Format, Sample};
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(test_project());
    a.reset_hosted();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    let saved = haze_wave::state::Saved {
        sample: Sample::from_channels(
            44100,
            vec![vec![0.25; 4410], vec![-0.25; 4410]],
            Format::Int16,
        ),
        path: "take.wav".into(),
        rec: haze_wave::state::Rec {
            armed: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let fl = haze_wave::state::to_edison(&saved);
    a.state.session.project.project_mut_for_test().mixer[0].slots[3] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: EDISON_FILE_NAME.into(),
        state: fl,
    });
    a.sync_effects();
    let key = fx_key(0, 3);
    assert!(a.state.session.plugins.hosted.contains_key(&key));
    assert_eq!(
        crate::edit::mixer::slot_name(&a.state.session, 0, 3).as_deref(),
        Some(HAZE_WAVE)
    );
    let back = haze_wave::state::from_edison(
        &a.state
            .session
            .plugins
            .edison_file_state(key)
            .expect("an Edison state"),
    )
    .unwrap();
    assert_eq!(
        (
            back.sample.frames(),
            back.sample.channels(),
            back.path.as_str(),
            back.rec.armed
        ),
        (4410, 2, "take.wav", true)
    );
    a.store_builtin_states();
    let slot = a.state.session.project.mixer[0].slots[3].clone().unwrap();
    assert_eq!(slot.name, EDISON_FILE_NAME);
    assert_eq!(
        haze_wave::state::from_edison(&slot.state).map(|s| s.sample.frames()),
        Some(4410)
    );
    // A second pass changes nothing.
    let before = a.state.session.plugins.hosted.len();
    a.sync_effects();
    assert_eq!(a.state.session.plugins.hosted.len(), before);
}

/// A project's Fruity Peak Controller slot opens as Lemon Peak Controller with its state, and a save keeps the FL
/// effect with that state and the project's controller links.
// spec: plugins/lemon-peak-controller.md "Opened projects"
#[test]
fn fl_peak_controller_slots_open_as_lemon_peak_controller() {
    use crate::plugins::{fx_key, HAZE_PEAK};
    let mut fl = lemon_small_fx::params::default_state(lemon_small_fx::peak_controller::SPEC);
    lemon_small_fx::params::set_field(&mut fl, 3, 40);
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(test_project());
    a.state.session.file = None;
    a.state.session.path = None;
    a.reset_hosted();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    a.state.session.project.project_mut_for_test().mixer[1].slots[0] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: "Fruity Peak Controller".into(),
        state: fl.clone(),
    });
    let link = model::ControllerLink {
        formula: Some("1-Input".into()),
        ..model::ControllerLink::new(0x7000 + 64, 1, 0x40_0000)
    };
    a.state
        .session
        .project
        .project_mut_for_test()
        .controller_links = vec![link.clone()];
    a.sync_effects();
    let key = fx_key(1, 0);
    assert_eq!(
        a.state.session.plugins.descriptor(key).map(|d| d.name),
        Some(HAZE_PEAK.to_string())
    );
    assert_eq!(
        a.state
            .session
            .plugins
            .recreation_file_state(key, "Fruity Peak Controller")
            .as_ref(),
        Some(&fl),
        "the state as it was opened"
    );
    let path = std::env::temp_dir().join(format!(
        "lemon-fl-peak-controller-{}.hz",
        std::process::id()
    ));
    a.save_to(path.clone());
    assert!(
        a.state
            .message
            .as_deref()
            .is_some_and(|m| m.starts_with("Saved")),
        "{:?}",
        a.state.message
    );
    let saved = session::project_io::read(&path)
        .map(|(_, project, _)| project)
        .map_err(|(error, _)| error)
        .expect("read saved project");
    let _ = std::fs::remove_file(&path);
    let slot = saved.mixer[1].slots[0].clone().unwrap();
    assert_eq!(
        (slot.name.as_str(), &slot.state),
        ("Fruity Peak Controller", &fl)
    );
    assert_eq!(saved.controller_links, vec![link]);
}

#[test]
fn new_project_play_advances_without_edits() {
    let _exclusive = crate::app::SIM_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    struct Sim;
    impl Drop for Sim {
        fn drop(&mut self) {
            crate::device::sim::set(None);
        }
    }
    crate::device::sim::set(Some(crate::device::sim::Config {
        block: 256,
        rate: 48000,
    }));
    let _sim = Sim;
    let mut app = App::new(None);
    for song in [false, true] {
        app.empty_project();
        app.act(Action::PatSong(song));
        app.act(Action::Play);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while app.state.session.transport.seconds() <= 0.05 && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            app.state.session.transport.seconds() > 0.05,
            "empty project did not advance in song={song}"
        );
        assert!(app.state.session.transport.playing());
        app.act(Action::Stop);
    }
}

/// Knobs drag vertically (1/1024 per px), step with the wheel, and model-backed ones write the project.
/// A project that was never opened from a file saves as a new FLP that loads back (spec: flp/container.md).
#[test]
fn new_project_saves_and_reloads() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    app.state.set_tempo(111.0);
    app.state.session.project.project_mut_for_test().patterns[0]
        .notes
        .push(Note::step(2, 48));
    app.state
        .session
        .project
        .project_mut_for_test()
        .patterns
        .push(Pattern {
            number: 2,
            name: Some("Two".into()),
            notes: vec![Note::step(0, 0)],
            ..Pattern::default()
        });
    // A changed mixer is kept: the save gives the new file a playlist, which the mixer is stored after.
    app.state.session.project.project_mut_for_test().mixer[3].name = Some("Drums".into());
    app.state.session.project.project_mut_for_test().mixer[3].volume = Some(0.5);
    let path = std::env::temp_dir().join(format!("haze-new-{}.hz", std::process::id()));
    app.save_to_for_test(path.clone());
    assert!(
        app.state
            .message
            .as_deref()
            .is_some_and(|m| m.starts_with("Saved") && !m.contains("not stored")),
        "{:?}",
        app.state.message
    );
    let file = hz::decoder::decode(&hz::read_project(&path).unwrap()).unwrap();
    if let Some(keep) = std::env::var_os("OS_KEEP_FLP") {
        let _ = std::fs::write(keep, hz::read_project(&path).unwrap()); // for checking the file in FL by hand
    }
    let back = (file).project.clone();
    assert_eq!(back.tempo, Some(111.0));
    assert_eq!(back.channels.len(), 5);
    assert_eq!(back.patterns[0].notes.len(), 1);
    assert_eq!(back.patterns[1].name.as_deref(), Some("Two"));
    assert_eq!(back.mixer.len(), 18);
    assert_eq!(
        (back.mixer[3].name.as_deref(), back.mixer[3].volume),
        (Some("Drums"), Some(0.5))
    );
    // Saving again goes through apply on the same file.
    app.state.session.project.project_mut_for_test().patterns[0]
        .notes
        .push(Note::step(1, 96));
    app.save_to_for_test(path.clone());
    let back = (hz::decoder::decode(&hz::read_project(&path).unwrap()).unwrap())
        .project
        .clone();
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(path.with_extension("hz.bak"));
    assert_eq!(back.patterns[0].notes.len(), 2);
    assert_eq!(back.mixer[3].name.as_deref(), Some("Drums"));
}

#[test]
fn project_lifecycle_save_recent_reopen_and_flp_import() {
    use crate::keys::Key;
    use crate::views::menus::FILE_EXIT;

    let dir = std::env::temp_dir().join(format!("haze-project-lifecycle-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let ctrl_s = |app: &mut App| app.key(&Key::Character("s".into()), true, false);

    // New project: Save As establishes the HZ path, then Ctrl+S is silent and in place.
    let new_target = dir.join("new-project");
    crate::dialog::fake::answer(Some(new_target.clone()));
    let mut new_project = App::new(None);
    ctrl_s(&mut new_project);
    let new_hz = new_target.with_extension(crate::project_files::EXT);
    assert_eq!(
        new_project.state.session.path.as_deref(),
        Some(new_hz.as_path())
    );
    assert!(new_hz.is_file() && !new_project.unsaved());
    let dialogs_after_save_as = crate::dialog::fake::shown();
    ctrl_s(&mut new_project);
    assert_eq!(
        crate::dialog::fake::shown(),
        dialogs_after_save_as,
        "Ctrl+S after Save As is silent"
    );
    assert!(!new_project.unsaved());

    // Closing a clean project does not ask anything; reopening it through Recent projects is also clean.
    new_project.menu_item(0, FILE_EXIT);
    assert!(new_project.want_close);
    let mut reopened = App::new(None);
    let recent_index = crate::recent::list()
        .iter()
        .position(|p| p == &new_hz)
        .expect("saved project is recent");
    reopened.open_recent(recent_index);
    reopened.wait_for_project_open();
    assert_eq!(
        reopened.state.session.path.as_deref(),
        Some(new_hz.as_path())
    );
    assert!(!reopened.unsaved());
    let dialogs_before_reopened_save = crate::dialog::fake::shown();
    ctrl_s(&mut reopened);
    assert_eq!(
        crate::dialog::fake::shown(),
        dialogs_before_reopened_save,
        "Ctrl+S after Recent reopen is silent"
    );

    // Imported FLP: Ctrl+S asks for an HZ destination and never modifies the source bytes.
    let flp = dir.join("source.flp");
    std::fs::write(
        &flp,
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../project/session/tests/fixtures/supported.flp"
        )),
    )
    .unwrap();
    let original_flp = std::fs::read(&flp).unwrap();
    let mut imported = App::new(None);
    imported.open_for_test(flp.clone());
    assert_eq!(imported.state.session.path.as_deref(), Some(flp.as_path()));
    imported.state.set_tempo(123.0);
    let imported_target = dir.join("imported.hz");
    crate::dialog::fake::answer(Some(imported_target.clone()));
    let dialogs_before_import_save = crate::dialog::fake::shown();
    ctrl_s(&mut imported);
    assert_eq!(
        crate::dialog::fake::shown(),
        (
            dialogs_before_import_save.0,
            dialogs_before_import_save.1 + 1
        ),
        "FLP Ctrl+S asks for HZ"
    );
    assert!(imported_target.is_file() && !imported.unsaved());
    assert_eq!(
        std::fs::read(&flp).unwrap(),
        original_flp,
        "the imported FLP remains unchanged"
    );

    let mut imported_reopened = App::new(None);
    let recent_index = crate::recent::list()
        .iter()
        .position(|p| p == &imported_target)
        .expect("imported HZ is recent");
    imported_reopened.open_recent(recent_index);
    imported_reopened.wait_for_project_open();
    let dialogs_before_imported_reopen_save = crate::dialog::fake::shown();
    ctrl_s(&mut imported_reopened);
    assert_eq!(
        crate::dialog::fake::shown(),
        dialogs_before_imported_reopen_save
    );
    assert_eq!(
        imported_reopened.state.session.path.as_deref(),
        Some(imported_target.as_path())
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// A theme's workspace picture (spec: ui/flstheme.md Â§3, BackPicFilename): named relative to the theme file, it is
/// made absolute when the theme is taken in and covers the workspace right of the browser, without the watermark
/// or the version line; the solid colour mode (BackMode=1) leaves the plain workspace. A temp user folder, never
/// the real one.
#[test]
fn theme_picture_covers_the_workspace() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("lemon-theme-picture-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("pics")).unwrap();
    THEME_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    let mut pm = tiny_skia::Pixmap::new(4, 2).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(0x7a, 0x3c, 0x91, 0xff));
    std::fs::write(dir.join("pics").join("wall.png"), pm.encode_png().unwrap()).unwrap();
    let file = dir.join("Wall.flstheme");
    std::fs::write(
        &file,
        format!("{}BackPicFilename=pics\\wall.png\n", theme::fl::DARK_TEXT),
    )
    .unwrap();
    let mut app = App::new(None);
    // No windows: the whole workspace shows.
    app.state.z.clear();
    // The workspace's pixels, right of the browser and below the toolbar.
    let work = |app: &mut App, c: &mut Canvas| -> Vec<u32> {
        frame(app, c, None);
        let (left, top) = (
            views::browser_w(&app.state) as usize,
            views::work_y(&app.state) as usize,
        );
        let mut out = vec![0u32; 1920 * 1080];
        c.copy_to_xrgb(&mut out);
        (top..1080)
            .flat_map(|y| out[y * 1920 + left..(y + 1) * 1920].to_vec())
            .collect()
    };
    let plain = work(&mut app, &mut c);
    let ws = theme::Palette::default().workspace;
    let ws = u32::from(ws.r) << 16 | u32::from(ws.g) << 8 | u32::from(ws.b);
    assert!(
        plain.iter().any(|&p| p != ws),
        "the logo and the version line on the plain workspace"
    );
    app.load_theme_file_ex(&file, false);
    let kept = app
        .state
        .fl_text
        .as_deref()
        .and_then(|t| theme::fl::get_key(t, "BackPicFilename"))
        .map(std::path::PathBuf::from);
    assert_eq!(
        kept,
        Some(dir.join("pics").join("wall.png")),
        "made absolute against the theme file's folder"
    );
    let pic = work(&mut app, &mut c);
    let off = pic.iter().filter(|&&p| p != 0x7a3c91).count();
    assert_eq!(off, 0, "the picture everywhere, no logo or version line");
    // The solid colour mode: the plain workspace again.
    std::fs::write(
        &file,
        format!(
            "{}BackPicFilename=pics\\wall.png\nBackMode=1\n",
            theme::fl::DARK_TEXT
        ),
    )
    .unwrap();
    app.load_theme_file_ex(&file, false);
    assert!(work(&mut app, &mut c) == plain);
    THEME_DIR.with(|d| *d.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Theme â–¸ Options (spec: ui/settings-choices.md "Light mode and clip note colours"): the clip note colours check
/// shows the applied theme's value (the stock Dark theme's when none is applied); a click flips it in that theme,
/// keeps it as `current.flstheme` rewriting only its own key, and leaves the palette alone. There is no Light mode
/// check (removed 2026-10-18). A temp user folder, never the real one.
#[test]
fn theme_options_toggle_the_applied_theme() {
    use crate::views::settings::{SAct, NOTE_COLORS_CHECK, THEME};
    use theme::{FlTheme, Palette};
    let dir = std::env::temp_dir().join(format!("lemon-theme-options-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    THEME_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    let saved = || std::fs::read_to_string(dir.join("current.flstheme")).unwrap_or_default();
    let checks = |app: &App| -> Vec<(&'static str, bool)> {
        fn push(r: &views::settings::Row, out: &mut Vec<(&'static str, bool)>) {
            match r {
                views::settings::Row::Check(k, v) => out.push((k, *v)),
                views::settings::Row::Pair(a, b) => {
                    push(a, out);
                    push(b, out);
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for g in views::settings::page(THEME, &app.state) {
            for r in &g.rows {
                push(r, &mut out);
            }
        }
        out
    };
    let mut app = App::new(None);
    assert_eq!(app.state.fl_text.as_deref(), None);
    assert!(
        checks(&app).contains(&(NOTE_COLORS_CHECK, false)),
        "clip note colours off by default"
    );
    // Clip note colours: stored and saved; new clips' channels follow it (`App::clip_colors`); the palette stays.
    app.settings_act(SAct::Check(NOTE_COLORS_CHECK));
    assert!(app.state.fl_theme().override_clips && saved().contains("OverrideClips=1"));
    app.tick();
    assert!(app.clip_colors().note_colors && app.state.session.clip_colors.note_colors);
    assert!(checks(&app).contains(&(NOTE_COLORS_CHECK, true)));
    assert_eq!(app.theme.colors, Palette::default());
    app.settings_act(SAct::Check(NOTE_COLORS_CHECK));
    assert!(!app.state.fl_theme().override_clips && saved().contains("OverrideClips=0"));
    // An imported theme with Lightmode=0 (a BOM, CRLF lines) draws as with Light mode on; a click on the page
    // rewrites only its own key.
    let file = dir.join("Night.flstheme");
    let night = "\u{feff}Hue=-18\r\nSaturation=6\r\nLightness=-57\r\nContrast=40\r\nLightmode=0\r\nSelected=-4546441\r\n";
    std::fs::write(&file, night).unwrap();
    app.load_theme_file_ex(&file, false);
    let lit = night.replace("Lightmode=0", "Lightmode=1");
    assert_eq!(app.theme.base, theme::fl::palette(&FlTheme::parse(&lit)));
    {
        let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        app.open_settings(THEME);
        frame(&mut app, &mut c, None);
        assert!(
            !app.hits
                .iter()
                .any(|h| h.action == Action::Settings(SAct::Check("Light mode")))
        );
        let r = hit_rect(&app, &Action::Settings(SAct::Check(NOTE_COLORS_CHECK)));
        click(&mut app, &mut c, r);
    }
    let want = format!("{night}OverrideClips=1\r\n");
    assert_eq!(saved(), want);
    // The next start reads it back.
    assert_eq!(App::new(None).state.fl_text.as_deref(), Some(want.as_str()));
    THEME_DIR.with(|d| *d.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Settings > Theme's Themes (spec: ui/theme-presets.md "Settings"): Default gives Citrus's own colours; the
/// chosen tile follows; every tile has a preview. A temp user folder, never the real one.
#[test]
fn themes_are_chosen_apart() {
    use crate::views::settings::{SAct, THEME};
    use theme::{presets::PRESETS, FlTheme, Palette};
    let dir = std::env::temp_dir().join(format!("haze-themes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    THEME_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    let mut app = App::new(None);
    app.open_settings(THEME);
    let st = &app.state.settings;
    assert_eq!(st.theme_previews.len(), PRESETS.len());
    assert_eq!(
        st.themes
            .iter()
            .map(|(n, _)| n.as_str())
            .collect::<Vec<_>>(),
        ["Moos", "Citrus", "Salamander", "Cobalt", "Spearmint"]
    );
    assert_eq!(st.preset, 1, "Citrus is the default theme");
    let (_, text) = PRESETS[2];
    app.settings_act(SAct::Preset(2));
    assert_eq!(app.theme.colors, theme::fl::palette(&FlTheme::parse(text)));
    assert_eq!(
        std::fs::read_to_string(dir.join("current.flstheme")).unwrap(),
        text
    );
    app.settings_act(SAct::Preset(0));
    assert_eq!(app.state.settings.preset, 0);
    app.settings_act(SAct::Button("Reset"));
    assert_eq!(
        (&app.theme.colors, app.state.settings.preset),
        (&Palette::default(), 1)
    );
    assert!(app.state.fl_text.is_none() && !dir.join("current.flstheme").exists());
    // The page draws the theme tiles with their hits.
    {
        let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        frame(&mut app, &mut c, None);
        for a in [SAct::Preset(0), SAct::Preset(PRESETS.len() - 1)] {
            hit_rect(&app, &Action::Settings(a));
        }
    }
    THEME_DIR.with(|d| *d.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn retired_theme_preferences_fall_back_without_modifying_the_original() {
    use crate::views::settings::THEME;
    let dir = std::env::temp_dir().join(format!("haze-retired-theme-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    THEME_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    let old = format!("{}HazeColors=Lemon\n", theme::fl::DARK_TEXT);
    let current = dir.join("current.flstheme");
    std::fs::write(&current, &old).unwrap();
    assert!(super::super::core::theme::saved_fl_text().is_none());
    let mut app = App::new(None);
    app.open_settings(THEME);
    assert_eq!(app.state.settings.preset, 1);
    assert_eq!(app.theme.colors, theme::Palette::default());
    assert_eq!(std::fs::read_to_string(current).unwrap(), old);
    THEME_DIR.with(|d| *d.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(dir);
}

/// Save preset... writes the applied theme into the user `themes` folder under a typed name and frames its new tile;
/// a tile's right-click menu duplicates any theme, and renames or deletes the user's own (spec:
/// ui/theme-presets.md Â§D).
#[test]
fn user_themes_are_saved_renamed_and_deleted() {
    use crate::playlist::ThemeCmd;
    use crate::views::settings::{SAct, SAVE_PRESET, THEME};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("lemon-theme-library-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    THEME_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    let themes = dir.join("themes");
    let mut app = App::new(None);
    app.open_settings(THEME);
    app.settings_act(SAct::Preset(3));
    app.theme_knob_wheel(0, 2);
    frame(&mut app, &mut c, None);
    // The buttons are below the tiles: scroll to the end.
    let t0 = hit_rect(&app, &Action::Settings(SAct::Preset(0)));
    app.mouse_move(t0.cx(), t0.cy());
    app.wheel(0.0, -40.0, false, false);
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Settings(SAct::Button(SAVE_PRESET)));
    click(&mut app, &mut c, r);
    let name = |app: &App| {
        app.state
            .settings
            .name_edit
            .as_ref()
            .map(|e| e.text.text.clone())
    };
    assert_eq!(
        name(&app),
        Some(format!("{} custom", app.state.settings.themes[3].0))
    );
    // A built-in theme's name is refused; the panel stays.
    app.state
        .settings
        .name_edit
        .as_mut()
        .unwrap()
        .text
        .set("cobalt");
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert!(app.state.settings.name_edit.is_some() && !themes.exists());
    app.state
        .settings
        .name_edit
        .as_mut()
        .unwrap()
        .text
        .set("Mine");
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert!(app.state.settings.name_edit.is_none());
    assert_eq!(
        std::fs::read_to_string(themes.join("Mine.flstheme")).ok(),
        app.state.fl_text.clone()
    );
    let st = &app.state.settings;
    let mine = st
        .themes
        .iter()
        .position(|(n, _)| n == "Mine")
        .expect("its tile");
    assert_eq!(
        (st.user_from, st.preset),
        (mine, mine),
        "after the built-in tiles, and framed"
    );
    // The menu: Duplicate only on a built-in tile; all four on the user's.
    app.wheel(0.0, 40.0, false, false);
    frame(&mut app, &mut c, None);
    let t0 = hit_rect(&app, &Action::Settings(SAct::Preset(0)));
    app.mouse_move(t0.cx(), t0.cy());
    app.mouse_down_right();
    assert_eq!(
        app.state.playlist.popup.as_ref().map(|p| p.items.len()),
        Some(1)
    );
    app.state.playlist.popup = None;
    app.theme_menu(mine, 100.0, 100.0);
    assert_eq!(
        app.state.playlist.popup.as_ref().map(|p| p.items.len()),
        Some(4)
    );
    app.state.playlist.popup = None;
    // Duplicate, rename, delete.
    app.theme_cmd(ThemeCmd::Duplicate(0));
    assert_eq!(
        std::fs::read_to_string(themes.join("Moos copy.flstheme"))
            .ok()
            .as_deref(),
        Some(app.state.settings.themes[0].1.as_str())
    );
    let mine = app
        .state
        .settings
        .themes
        .iter()
        .position(|(n, _)| n == "Mine")
        .unwrap();
    app.theme_cmd(ThemeCmd::Rename(mine));
    assert_eq!(name(&app).as_deref(), Some("Mine"));
    app.state
        .settings
        .name_edit
        .as_mut()
        .unwrap()
        .text
        .set("Moos copy");
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert!(
        app.state.settings.name_edit.is_some(),
        "a clash with another of the user's themes is refused"
    );
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(
        app.state.settings.name_edit.is_none() && app.state.settings.open,
        "Esc closes the panel, not the window"
    );
    app.theme_cmd(ThemeCmd::Rename(mine));
    app.state
        .settings
        .name_edit
        .as_mut()
        .unwrap()
        .text
        .set("Ours");
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert!(themes.join("Ours.flstheme").exists() && !themes.join("Mine.flstheme").exists());
    let ours = app
        .state
        .settings
        .themes
        .iter()
        .position(|(n, _)| n == "Ours")
        .unwrap();
    assert_eq!(app.state.settings.preset, ours, "still framed");
    app.theme_cmd(ThemeCmd::Delete(ours));
    app.name_ok();
    assert!(!themes.join("Ours.flstheme").exists());
    assert!(app.state.settings.themes.iter().all(|(n, _)| n != "Ours"));
    THEME_DIR.with(|d| *d.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y on the Theme page step back and forward through theme changes; a run of wheel
/// notches on one knob is one step (spec: ui/theme-presets.md Â§D).
#[test]
fn theme_changes_undo_and_redo() {
    use crate::views::settings::{SAct, THEME};
    use crate::keys::Key;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("lemon-theme-undo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    THEME_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    let mut app = App::new(None);
    app.open_settings(THEME);
    let none = app.theme.colors.clone();
    app.settings_act(SAct::Preset(2));
    app.settings_act(SAct::Preset(4));
    let five = app.state.fl_text.clone();
    frame(&mut app, &mut c, None);
    let hue = hit_rect(&app, &Action::Settings(SAct::ThemeKnob(0)));
    app.mouse_move(hue.cx(), hue.cy());
    for _ in 0..3 {
        app.wheel(0.0, 1.0, false, false);
    }
    let wheeled = app.state.fl_text.clone();
    assert_ne!(wheeled, five);
    let z = Key::Character("z".into());
    app.key(&z, true, false);
    assert_eq!(app.state.fl_text, five, "the three notches are one step");
    assert_eq!(app.state.settings.preset, 4);
    app.key(&z, true, false);
    assert_eq!(app.state.settings.preset, 2);
    app.key(&z, true, false);
    assert!(app.state.fl_text.is_none() && !dir.join("current.flstheme").exists());
    assert_eq!(app.theme.colors, none, "the skin's own colours");
    app.shift = true;
    app.key(&z, true, false);
    app.shift = false;
    assert_eq!(app.state.settings.preset, 2);
    app.key(&Key::Character("y".into()), true, false);
    app.key(&Key::Character("y".into()), true, false);
    assert_eq!(app.state.fl_text, wheeled);
    assert_eq!(
        std::fs::read_to_string(dir.join("current.flstheme")).ok(),
        wheeled,
        "kept"
    );
    // A new change empties the redo list.
    app.key(&z, true, false);
    app.settings_act(SAct::Preset(3));
    app.key(&Key::Character("y".into()), true, false);
    assert_eq!(app.state.settings.preset, 3);
    THEME_DIR.with(|d| *d.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Theme â–¸ Adjustments (spec: ui/theme-presets.md Â§C): the knobs show the applied theme's values and edit them live
/// (drag, wheel, middle click back to the chosen theme's value), its tile stays framed, and the theme is kept for the
/// next start; a colour circle opens the picker, whose square sets the colour live, Revert goes back, Esc closes it
/// before the window, and a click elsewhere closes it.
#[test]
fn theme_adjustments_edit_the_applied_theme() {
    use crate::theme_adjust::{knob_value, KNOBS, METERS};
    use crate::views::settings::{SAct, THEME};
    use theme::{presets::PRESETS, FlTheme};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("lemon-theme-adjust-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    THEME_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    let mut app = App::new(None);
    app.open_settings(THEME);
    app.settings_act(SAct::Preset(2));
    let base = PRESETS[2].1;
    frame(&mut app, &mut c, None);
    // Brightness: dragged up 30 px = a tenth of its 510 range.
    let knob = hit_rect(&app, &Action::Settings(SAct::ThemeKnob(2)));
    let v0 = knob_value(&FlTheme::parse(base), 2);
    app.mouse_move(knob.cx(), knob.cy());
    app.mouse_down();
    app.mouse_move(knob.cx(), knob.cy() - 30.0);
    let v = knob_value(&app.state.fl_theme(), 2);
    assert_eq!(v, KNOBS[2].at(KNOBS[2].pos(v0) + 0.1));
    assert_eq!(
        app.theme.colors,
        theme::design::palette(Some(&app.state.fl_theme())),
        "live"
    );
    assert_eq!(
        app.state.settings.preset, 2,
        "the tile it came from stays framed"
    );
    app.mouse_up();
    assert_eq!(
        std::fs::read_to_string(dir.join("current.flstheme")).unwrap(),
        app.state.fl_text.clone().unwrap(),
        "kept"
    );
    // The wheel steps Hue by 5 degrees; a middle click restores the theme's value.
    frame(&mut app, &mut c, None);
    let hue = hit_rect(&app, &Action::Settings(SAct::ThemeKnob(0)));
    app.mouse_move(hue.cx(), hue.cy());
    app.wheel(0.0, 1.0, false, false);
    assert_eq!(
        app.state.fl_theme().surface.hue,
        knob_value(&FlTheme::parse(base), 0) + 5.0
    );
    app.mouse_down_middle();
    assert_eq!(
        app.state.fl_theme().surface.hue,
        knob_value(&FlTheme::parse(base), 0)
    );
    app.mouse_move(knob.cx(), knob.cy());
    app.mouse_down_middle();
    assert!(
        app.state.fl_theme().same_colours(&FlTheme::parse(base)),
        "back to the theme as chosen"
    );
    // Meters: the picker opens on its first colour; the square's top right corner is full saturation and brightness.
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Settings(SAct::Swatch(METERS as u8, 0)));
    click(&mut app, &mut c, r);
    assert_eq!(
        app.state
            .settings
            .picker
            .as_ref()
            .map(|p| (p.swatch, p.part)),
        Some((METERS, 0))
    );
    let r = hit_rect(&app, &Action::Settings(SAct::PickPart(2)));
    click(&mut app, &mut c, r);
    let sv = hit_rect(&app, &Action::Settings(SAct::PickSv));
    let h = app.state.settings.picker.as_ref().unwrap().hsv[0];
    app.mouse_move(sv.right() - 0.01, sv.y);
    app.mouse_down();
    app.mouse_up();
    assert_eq!(
        app.state.fl_theme().meters[2],
        crate::theme_adjust::from_hsv([h, 1.0, 1.0])
    );
    // Revert, then Esc closes the picker and leaves the window open.
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Settings(SAct::PickRevert));
    click(&mut app, &mut c, r);
    assert!(app.state.fl_theme().same_colours(&FlTheme::parse(base)));
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
        false,
        false,
    );
    assert!(app.state.settings.picker.is_none() && app.state.settings.open);
    // A click elsewhere on the page closes it too.
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Settings(SAct::Swatch(0, 0)));
    click(&mut app, &mut c, r);
    assert!(app.state.settings.picker.is_some());
    let r = hit_rect(&app, &Action::Settings(SAct::ThemeKnob(4)));
    click(&mut app, &mut c, r);
    assert!(app.state.settings.picker.is_none());
    THEME_DIR.with(|d| *d.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sample_colour_map_controls_edit_and_store_the_gradient() {
    use crate::views::settings::{self, SAct};
    crate::prefs::set_choice(&crate::prefs::COLORFUL_WAVEFORMS, 1);
    let dir = std::env::temp_dir().join(format!("haze-sample-colour-map-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    THEME_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    let mut app = App::new(None);
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    app.open_settings_group(settings::APPEARANCE, crate::editor_settings::SAMPLES);
    frame(&mut app, &mut canvas, None);

    let (handle, x, width) = app
        .hits
        .iter()
        .rev()
        .find_map(|hit| match hit.action {
            Action::Settings(SAct::WaveStop(2, x, width)) => Some((hit.rect, x, width)),
            _ => None,
        })
        .expect("sample colour-map handles are visible");
    app.mouse_move(handle.cx(), handle.cy());
    app.mouse_down();
    app.mouse_move(x + width * 0.42, handle.cy());
    app.mouse_up();
    let stops = crate::theme_adjust::wave_stops(&app.theme_text());
    assert!((stops[2].1 - 0.42).abs() < 0.001);

    frame(&mut app, &mut canvas, None);
    let swatch = hit_rect(
        &app,
        &Action::Settings(SAct::Swatch(crate::theme_adjust::WAVES as u8, 2)),
    );
    click(&mut app, &mut canvas, swatch);
    let square = hit_rect(&app, &Action::Settings(SAct::PickSv));
    app.mouse_move(square.right() - 0.01, square.y);
    app.mouse_down();
    app.mouse_up();
    assert_ne!(
        crate::theme_adjust::wave_stops(&app.theme_text())[2].2,
        stops[2].2
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("current.flstheme")).unwrap(),
        app.theme_text()
    );
    THEME_DIR.with(|d| *d.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(dir);
    crate::prefs::set_choice(&crate::prefs::COLORFUL_WAVEFORMS, 0);
}

#[test]
fn sample_appearance_shows_only_controls_for_the_selected_mode() {
    use crate::prefs::COLORFUL_WAVEFORMS;
    use crate::views::settings::{self, SAct};
    crate::prefs::set_choice(&COLORFUL_WAVEFORMS, 0);
    let mut app = App::new(None);
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    app.open_settings_group(settings::APPEARANCE, crate::editor_settings::SAMPLES);
    let has_swatches = |app: &App| {
        app.hits.iter().any(|h| matches!(h.action, Action::Settings(SAct::Swatch(i, _)) if usize::from(i) == crate::theme_adjust::WAVES))
    };
    frame(&mut app, &mut canvas, None);
    assert!(!has_swatches(&app));
    for mode in [1, 2, 0] {
        let combo = app
            .hits
            .iter()
            .find_map(|h| match h.action {
                Action::Settings(SAct::Combo(label, ..)) if label == COLORFUL_WAVEFORMS.label => {
                    Some(h.rect)
                }
                _ => None,
            })
            .expect("waveform mode remains available");
        click(&mut app, &mut canvas, combo);
        let option = hit_rect(&app, &Action::PlPopup(mode));
        click(&mut app, &mut canvas, option);
        frame(&mut app, &mut canvas, None);
        assert_eq!(crate::prefs::index(&COLORFUL_WAVEFORMS), mode);
        assert_eq!(has_swatches(&app), mode == 1);
    }
    assert_eq!(crate::theme_adjust::wave_frequency_label(0.0), "50 Hz");
    assert_eq!(crate::theme_adjust::wave_frequency_label(1.0), "10 kHz");
}
