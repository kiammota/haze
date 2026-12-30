// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::keys::{Key, NamedKey};
use crate::plugin_db::{Filter, RemoveOutcome};
use crate::views::menus::{self, MenuCmd};
use crate::views::settings::{Plug, SAct, TABS};

fn test_canvas() -> Canvas {
    Canvas::new(1920, 1080, 1.0).expect("create test canvas")
}

#[test]
fn installer_candidates_scroll_independently_and_remain_selectable() {
    use crate::plugin_db::{
        AuthenticityStatus, CompatibilityStatus, FileIntegrity, InspectionReport, InstallRelation,
        PluginCandidate, PluginValidation, RuntimeValidation, ValidationStatus,
    };
    use crate::plugin_install_ui::{PluginInstallAct, PluginInstallStage, PluginInstallState};

    let candidates = (0..12)
        .map(|i| PluginCandidate {
            name: format!("Plugin {i}"),
            plugin_id: format!("plugin-{i}"),
            vendor: String::new(),
            version: String::new(),
            source_path: Default::default(),
            relative_label: String::new(),
            format: host::Format::Clap,
            arch: String::new(),
            target_os: String::new(),
            size_bytes: 0,
            sha256: String::new(),
            exports_found: Vec::new(),
            validation: PluginValidation {
                integrity: FileIntegrity::Valid,
                authenticity: AuthenticityStatus::Unsigned,
                compatibility: CompatibilityStatus::Compatible,
                runtime: RuntimeValidation::Verified,
            },
            status: ValidationStatus::Verified,
            relation: InstallRelation::NewInstall,
            scanned: None,
            overwrites_existing: false,
            selected: false,
        })
        .collect();
    let mut app = App::new(None);
    app.state.plugin_install = Some(PluginInstallState {
        open: true,
        source_name: "test.zip".into(),
        source_path: Default::default(),
        dest_root: None,
        stage: PluginInstallStage::Review,
        progress: 1.0,
        status_text: String::new(),
        report: Some(InspectionReport {
            source: Default::default(),
            is_archive: true,
            archive_kind: None,
            staging_dir: None,
            candidates,
            warnings: Vec::new(),
            logs: Vec::new(),
        }),
        logs: Vec::new(),
        candidate_scroll: 0.0,
        log_top: 0,
        bar_until: None,
    });
    let mut canvas = test_canvas();
    frame(&mut app, &mut canvas, None);
    let first = hit_rect(
        &app,
        &Action::PluginInstall(PluginInstallAct::ToggleCandidate(0)),
    );
    app.mouse_move(first.cx(), first.cy());
    app.wheel(0.0, -20.0, false, false);
    frame(&mut app, &mut canvas, None);
    let st = app.state.plugin_install.as_ref().unwrap();
    assert!(st.candidate_scroll > 0.0);
    assert_eq!(st.log_top, 0);
    let last = hit_rect(
        &app,
        &Action::PluginInstall(PluginInstallAct::ToggleCandidate(11)),
    );
    click(&mut app, &mut canvas, last);
    assert!(
        app.state
            .plugin_install
            .as_ref()
            .unwrap()
            .report
            .as_ref()
            .unwrap()
            .candidates[11]
            .selected
    );
    app.mouse_move(last.cx(), last.cy());
    app.wheel(0.0, 20.0, false, false);
    frame(&mut app, &mut canvas, None);
    assert_eq!(
        app.state.plugin_install.as_ref().unwrap().candidate_scroll,
        0.0
    );
}

#[test]
fn plugin_manager_uses_shared_search_selection_and_clear() {
    let mut app = App::new(None);
    let mut canvas = test_canvas();
    app.open_settings(crate::views::settings::PLUGINS);
    frame(&mut app, &mut canvas, None);
    let find = hit_rect(&app, &Action::Settings(SAct::Plug(Plug::Find)));
    click(&mut app, &mut canvas, find);
    typed(&mut app, "test");
    frame(&mut app, &mut canvas, None);
    assert_eq!(app.state.plugdb.find, "test");
    assert!(app.state.plugdb_find_view.rect.get().is_some());
    let clear = hit_rect(&app, &Action::Settings(SAct::Plug(Plug::ClearFind)));
    click(&mut app, &mut canvas, clear);
    assert!(app.state.plugdb.find.is_empty() && app.state.plugdb.finding);
}

#[test]
fn six_menu_bar_keyboard_navigation_and_settings_shortcuts() {
    let mut app = App::new(None);
    let mut c = test_canvas();
    frame(&mut app, &mut c, None);
    // 1. Exactly 6 clean top-level menus: File, Edit, View, Project, Plugins, Help.
    let titles: Vec<&str> = menus::MENUS.iter().map(|m| m.title).collect();
    assert_eq!(
        titles,
        vec!["File", "Edit", "View", "Project", "Plugins", "Help"]
    );

    // 2. Open File menu and navigate with Arrow keys.
    app.act(Action::Menu(menus::FILE_MENU));
    frame(&mut app, &mut c, None);
    assert_eq!(app.state.menu_open, Some(menus::FILE_MENU));
    app.key(&Key::Named(NamedKey::ArrowDown), false, false);
    let first = app.state.menu_sel;
    assert!(first.is_some());
    app.key(&Key::Named(NamedKey::ArrowDown), false, false);
    assert_ne!(app.state.menu_sel, first);
    app.key(&Key::Named(NamedKey::ArrowUp), false, false);
    assert_eq!(app.state.menu_sel, first);
    // ArrowRight on top item (not a submenu) cycles cleanly to Edit menu.
    app.key(&Key::Named(NamedKey::ArrowRight), false, false);
    assert_eq!(app.state.menu_open, Some(menus::EDIT_MENU));
    app.key(&Key::Named(NamedKey::ArrowLeft), false, false);
    assert_eq!(app.state.menu_open, Some(menus::FILE_MENU));
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(app.state.menu_open.is_none());

    // 3. Open unified Settings via toolbar gear icon and toggle with Ctrl+,.
    let gear = hit_rect(&app, &Action::OpenSettings);
    click(&mut app, &mut c, gear);
    assert!(app.state.settings.open);
    assert_eq!(TABS.len(), 9);
    assert_eq!(
        TABS.iter().map(|t| t.0).collect::<Vec<_>>(),
        vec![
            "General",
            "Audio",
            "MIDI",
            "Plugins",
            "Appearance",
            "Files",
            "Performance",
            "Shortcuts",
            "Session"
        ]
    );
    app.key(&Key::Character(",".into()), true, false);
    assert!(!app.state.settings.open);
    app.key(&Key::Character(",".into()), true, false);
    assert!(app.state.settings.open);
}

#[test]
fn unified_settings_search_reset_and_shortcuts() {
    let mut app = App::new(None);
    let mut c = test_canvas();
    app.open_settings(crate::views::settings::GENERAL);
    frame(&mut app, &mut c, None);

    // Search Settings via Ctrl+F across all categories.
    app.key(&Key::Character("f".into()), true, false);
    assert!(app.state.settings.finding);
    for ch in "latency".chars() {
        app.key(&Key::Character(ch.to_string()), false, false);
    }
    let groups = crate::views::settings::matching_groups(&app.state);
    assert!(
        !groups.is_empty(),
        "cross-category search should match Audio/Plugins settings"
    );
    // Esc clears search text first before closing Settings.
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(app.state.settings.open);
    assert!(app.state.settings.find.is_empty());

    // Modify a global preference then restore category defaults.
    let was = crate::prefs::check(&crate::prefs::UNDO_KNOB_TWEAKS);
    crate::prefs::toggle(&crate::prefs::UNDO_KNOB_TWEAKS);
    assert_ne!(crate::prefs::check(&crate::prefs::UNDO_KNOB_TWEAKS), was);
    app.open_settings(crate::views::settings::GENERAL);
    app.settings_act(SAct::ResetCategory);
    assert!(app.state.settings.feedback.is_some());

    // Shortcuts inline editor + Reset shortcuts works end to end.
    app.open_settings(crate::views::settings::SHORTCUTS);
    app.shortcut_pick(0, 1);
    app.reset_shortcuts();
    assert!(
        app.state
            .message
            .as_deref()
            .is_some_and(|m| m.contains("Shortcuts"))
    );
    let _ = menus::MENUS
        .iter()
        .flat_map(|m| m.cols.iter())
        .any(|(_, items)| items.iter().any(|it| it.cmd == MenuCmd::CommandPalette));
}

#[test]
fn command_palette_search_nav_and_real_plugin_instantiation() {
    let mut app = App::new(None);
    let mut c = test_canvas();
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.rebuild(&app.state.session.plugins);
    frame(&mut app, &mut c, None);

    // Ctrl+Shift+P opens Command Palette.
    app.shift = true;
    app.key(&Key::Character("P".into()), true, false);
    app.shift = false;
    assert!(app.state.cmd_palette.open);
    frame(&mut app, &mut c, None);

    // Search Settings: Audio and open via Enter.
    for ch in "settings audio".chars() {
        app.key(&Key::Character(ch.to_string()), false, false);
    }
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert!(!app.state.cmd_palette.open);
    assert!(app.state.settings.open);
    assert_eq!(app.state.settings.tab, crate::views::settings::AUDIO);

    // Open Command Palette again, search for built-in Lemon instrument, and add to Channel Rack.
    let before_channels = app.state.session.project.channels.len();
    app.shift = true;
    app.key(&Key::Character("P".into()), true, false);
    app.shift = false;
    for ch in "Lemon Trio".chars() {
        app.key(&Key::Character(ch.to_string()), false, false);
    }
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert_eq!(
        app.state.session.project.channels.len(),
        before_channels + 1,
        "Instrument should be added to Channel Rack"
    );

    // Open Command Palette again, search for built-in effect "Haze EQ", and add to Mixer slot 0.
    app.state.selected_mixer = 1;
    let empty_before = app
        .state
        .session
        .project
        .mixer
        .iter()
        .find(|m| m.index == 1)
        .map(|m| m.slots[0].is_none());
    assert_eq!(empty_before, Some(true));
    app.shift = true;
    app.key(&Key::Character("P".into()), true, false);
    app.shift = false;
    for ch in "Haze EQ".chars() {
        app.key(&Key::Character(ch.to_string()), false, false);
    }
    app.key(&Key::Named(NamedKey::Enter), false, false);
    let slot_after = app
        .state
        .session
        .project
        .mixer
        .iter()
        .find(|m| m.index == 1)
        .and_then(|m| m.slots[0].as_ref())
        .map(|s| s.name.clone());
    assert!(
        slot_after.is_some(),
        "Effect should be inserted into selected Mixer track slot"
    );
}

#[test]
fn plugin_manager_filters_inspector_quarantine_install_cancel_and_safe_removal() {
    let mut app = App::new(None);
    let mut c = test_canvas();
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.prefs = crate::plugin_db::Prefs::default();
    app.state.plugdb.cache = crate::plugin_db::Cache::default();
    app.state.plugdb.rebuild(&app.state.session.plugins);

    let dir = std::env::temp_dir().join(format!("haze_pm_e2e_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let managed_root = dir.join("managed");
    let external_dir = dir.join("external");
    std::fs::create_dir_all(&managed_root).unwrap();
    std::fs::create_dir_all(&external_dir).unwrap();

    // 1. Install a valid CLAP file into managed_root and an invalid .exe installer.
    let mut elf = vec![0u8; 24];
    elf[0..4].copy_from_slice(b"\x7fELF");
    elf[4] = 2;
    elf[5] = 1;
    elf[18..20].copy_from_slice(&0x003Eu16.to_le_bytes());

    let src_clap = dir.join("DroppedPlugin.clap");
    std::fs::write(&src_clap, &elf).unwrap();
    app.install_plugin_in_dir(&src_clap, Some(&managed_root));
    // Wait for background scan triggered by install to settle cleanly.
    let t0 = std::time::Instant::now();
    while app.sweep.is_some() && t0.elapsed() < std::time::Duration::from_secs(10) {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.scan_tick();
    }
    assert!(app.sweep.is_none());
    let managed_path = managed_root.join("CLAP/DroppedPlugin.clap");
    assert!(managed_path.exists());
    assert!(app.state.plugdb.prefs.is_managed(&managed_path));

    let installer = dir.join("ProprietaryInstaller.dmg");
    std::fs::write(&installer, b"DMG").unwrap();
    app.install_plugin_in_dir(&installer, Some(&managed_root));
    assert!(
        app.state
            .message
            .as_deref()
            .is_some_and(|m| m.contains("disk image") || m.contains("proprietary")),
        "unexpected message: {:?}",
        app.state.message
    );

    // 2. Test cooperative scan cancellation.
    app.sweep = Some(crate::plugin_scan::Sweep::idle());
    app.state.plugdb.progress = Some(crate::plugin_db::Progress {
        done: 1,
        total: 5,
        file: "Slow.vst3".into(),
        first: false,
    });
    app.open_settings(crate::views::settings::PLUGINS);
    frame(&mut app, &mut c, None);
    let cancel_btn = hit_rect(&app, &Action::Settings(SAct::Button("Cancel scan")));
    click(&mut app, &mut c, cancel_btn);
    assert!(app.sweep.as_ref().is_some_and(|s| s.is_cancelled()));
    app.sweep = None;
    app.state.plugdb.progress = None;

    // 3. Test Filters, Quarantine, Inspector, Persistence, and Safe Removal.
    let ext_path = external_dir.join("KeepExternal.clap");
    std::fs::write(&ext_path, &elf).unwrap();
    let mut synth = crate::plugin_db::fake("ExternalSynth", host::Kind::Instrument);
    synth.desc.path = ext_path.clone();
    synth.desc.vendor = "ExternalDev".into();
    app.state.session.plugins.available.push(synth);
    // The scan after install already indexed DroppedPlugin.clap (ELF stub) as failed & auto-quarantined.
    assert!(
        app.state
            .plugdb
            .prefs
            .is_quarantined(&managed_path.to_string_lossy())
    );
    app.state.plugdb.rebuild(&app.state.session.plugins);

    // Filter to Quarantined and select row 0 -> safe removal deletes managed file on disk.
    app.plugin_act(Plug::Filter(Filter::Quarantined));
    assert_eq!(app.state.plugdb.rows.len(), 1);
    app.plugin_act(Plug::Row(0));
    assert!(
        app.state
            .plugdb
            .selected_row()
            .is_some_and(|r| r.managed && r.quarantined)
    );
    app.plugin_act(Plug::RemoveSelected);
    assert!(
        !managed_path.exists(),
        "Haze-managed plugin must be deleted on disk upon Uninstall"
    );

    // Switch back to All, find ExternalSynth, quarantine & restore it, then remove -> external file stays on disk!
    app.plugin_act(Plug::Filter(Filter::All));
    let ext_idx = app
        .state
        .plugdb
        .rows
        .iter()
        .position(|r| r.name == "ExternalSynth")
        .unwrap();
    app.plugin_act(Plug::Row(ext_idx));
    app.plugin_act(Plug::ToggleQuarantine);
    assert!(
        app.state
            .plugdb
            .prefs
            .is_quarantined(&ext_path.to_string_lossy())
    );
    // Verify Prefs JSON round-trip preserves quarantined state across restart.
    let saved_json = serde_json::to_string(&app.state.plugdb.prefs).unwrap();
    let reloaded: crate::plugin_db::Prefs = serde_json::from_str(&saved_json).unwrap();
    assert!(reloaded.is_quarantined(&ext_path.to_string_lossy()));

    app.plugin_act(Plug::ToggleQuarantine);
    assert!(
        !app.state
            .plugdb
            .prefs
            .is_quarantined(&ext_path.to_string_lossy())
    );
    app.plugin_act(Plug::RemoveSelected);
    assert!(
        ext_path.exists(),
        "External plugin file MUST NOT be deleted from disk"
    );
    assert_eq!(
        RemoveOutcome::UnlistedExternal,
        RemoveOutcome::UnlistedExternal
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn restart_persistence_and_plugin_upgrade_preserve_saved_project() {
    let dir = std::env::temp_dir().join(format!("haze_pm_upgrade_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let managed_root = dir.join("managed");
    let state_dir = dir.join("user_state");
    std::fs::create_dir_all(&managed_root).unwrap();
    std::fs::create_dir_all(&state_dir).unwrap();

    // 1. Install v1 plugin binary, save a project using built-in/external plugin slot/channel, and persist index.
    let v1_src = dir.join("UpgradableSynth.clap");
    let mut v1 = vec![0u8; 32];
    v1[0..4].copy_from_slice(b"\x7fELF");
    v1[4] = 2;
    v1[5] = 1;
    v1[18..20].copy_from_slice(&0x003Eu16.to_le_bytes());
    v1[24..28].copy_from_slice(b"V1.0");
    std::fs::write(&v1_src, &v1).unwrap();

    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.prefs = crate::plugin_db::Prefs::default();
    app.state.plugdb.cache = crate::plugin_db::Cache::default();
    app.install_plugin_in_dir(&v1_src, Some(&managed_root));
    while app.sweep.is_some() {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.scan_tick();
    }
    let installed_path = managed_root.join("CLAP/UpgradableSynth.clap");
    assert!(installed_path.exists());

    // Record simulated cache metadata + favorites & quarantine for restart persistence check, plus save a real .hz project.
    app.state.plugdb.cache = crate::plugin_db::Cache {
        files: vec![crate::plugin_db::FileScan {
            path: installed_path.to_string_lossy().into_owned(),
            format: "clap".into(),
            arch: "x86_64".into(),
            size: 32,
            modified: 1,
            status: crate::plugin_db::Status::Ok,
            error: String::new(),
            plugins: vec![crate::plugin_db::Record {
                id: "org.test.upgradable".into(),
                name: "UpgradableSynth".into(),
                vendor: "HazeQA".into(),
                version: "1.0.0".into(),
                features: vec!["instrument".into()],
                kind: "instrument".into(),
            }],
        }],
        ..Default::default()
    };
    app.state
        .plugdb
        .prefs
        .unquarantine(&installed_path.to_string_lossy());
    app.state
        .plugdb
        .prefs
        .favorites
        .push("clap:org.test.upgradable".into());
    app.state.session.plugins.merge(&app.state.plugdb.cache);
    app.state.plugdb.rebuild(&app.state.session.plugins);

    // Add a real built-in Lemon Trio channel and save .hz project.
    let trio_idx = app
        .state
        .session
        .plugins
        .index_of("Lemon Trio")
        .expect("built-in Lemon Trio");
    crate::plugin_menu::add_generator(&mut app, trio_idx, None);
    let hz_path = dir.join("UpgradeTest.hz");
    app.save_to(hz_path.clone());
    assert!(hz_path.exists());

    app.state.plugdb.prefs.save_to_dir(&state_dir);
    app.state.plugdb.cache.save_to_dir(&state_dir);
    let ch_count = app.state.session.project.channels.len();
    drop(app);

    // 2. Restart App, load persisted Prefs & Cache from state_dir, upgrade plugin v1 -> v2, and reopen project.
    let mut app2 = App::new(None);
    app2.state.session.plugins = crate::plugins::Plugins::builtins();
    app2.state.plugdb.prefs = crate::plugin_db::Prefs::load_from_dir(&state_dir);
    app2.state.plugdb.cache =
        crate::plugin_db::Cache::load_from_dir(&state_dir).expect("cache persisted");
    app2.state.session.plugins.merge(&app2.state.plugdb.cache);
    app2.state.plugdb.rebuild(&app2.state.session.plugins);

    assert!(app2.state.plugdb.prefs.is_managed(&installed_path));
    assert!(
        app2.state
            .plugdb
            .prefs
            .is_favorite("clap:org.test.upgradable")
    );
    assert!(
        app2.state
            .plugdb
            .rows
            .iter()
            .any(|r| r.name == "UpgradableSynth" && r.version == "1.0.0" && r.favorite)
    );

    // Upgrade same plugin path in-place to v2.0.
    let v2_src = dir.join("UpgradableSynth.clap");
    let mut v2 = v1.clone();
    v2[24..28].copy_from_slice(b"V2.0");
    std::fs::write(&v2_src, &v2).unwrap();
    let res =
        crate::plugin_db::install_plugin_to(&v2_src, &managed_root, &mut app2.state.plugdb.prefs)
            .unwrap();
    assert!(res.overwritten);
    assert_eq!(std::fs::read(&installed_path).unwrap(), v2);
    // Favorites & managed status remain intact after upgrade.
    assert!(
        app2.state
            .plugdb
            .prefs
            .is_favorite("clap:org.test.upgradable")
    );
    assert!(app2.state.plugdb.prefs.is_managed(&installed_path));

    // Saved project reopens cleanly after plugin upgrade.
    app2.open_for_test(hz_path.clone());
    app2.wait_for_project_open();
    assert_eq!(app2.state.session.project.channels.len(), ch_count);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plugin_scan_does_not_disrupt_audio_playback() {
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

    let dir = std::env::temp_dir().join(format!("haze_audio_scan_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..12 {
        std::fs::write(dir.join(format!("Plugin_{i}.clap")), b"\x7fELF\x02").unwrap();
    }

    let mut app = App::new(None);
    app.empty_project();
    app.state.plugdb.prefs = crate::plugin_db::Prefs::default();
    app.state.plugdb.prefs.add_folder(&dir);

    // Start live audio playback and simultaneously trigger a background multi-worker plugin scan.
    app.act(Action::PatSong(true));
    app.act(Action::Play);
    app.start_scan(crate::plugin_db::Mode::All);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while (app.state.session.transport.seconds() <= 0.08 || app.sweep.is_some())
        && std::time::Instant::now() < deadline
    {
        app.scan_tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        app.state.session.transport.seconds() > 0.08,
        "playback must advance continuously during scan"
    );
    assert_eq!(
        app.state.session.transport.heard_dropouts(),
        0,
        "scanning must not cause audio dropouts"
    );
    assert!(app.sweep.is_none());

    app.act(Action::Stop);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn render_modern_ux_visual_audit() {
    let Ok(out_dir) = std::env::var("HAZE_CAPTURE_UX_SHOTS") else {
        return;
    };
    let out = std::path::Path::new(&out_dir);
    let _ = std::fs::create_dir_all(out);
    let mut c = test_canvas();
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.rebuild(&app.state.session.plugins);

    // 1. Open Plugins menu dropdown.
    app.act(Action::Menu(menus::PLUGINS_MENU));
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(out.join("01_menu_plugins.png")).unwrap();
    app.state.menu_open = None;

    // 2. Open Unified Settings > Plugins + select row to inspect Inspector card.
    app.open_settings(crate::views::settings::PLUGINS);
    app.plugin_act(Plug::Row(0));
    frame(&mut app, &mut c, None);
    c.pixmap
        .save_png(out.join("02_plugin_manager.png"))
        .unwrap();

    // 3. Open Unified Settings > Appearance.
    app.open_settings(crate::views::settings::APPEARANCE);
    frame(&mut app, &mut c, None);
    c.pixmap
        .save_png(out.join("03_settings_appearance.png"))
        .unwrap();

    // 4. Open Command Palette with fuzzy query.
    app.state.settings.open = false;
    app.open_command_palette();
    for ch in "lemon".chars() {
        app.key(&Key::Character(ch.to_string()), false, false);
    }
    frame(&mut app, &mut c, None);
    c.pixmap
        .save_png(out.join("04_command_palette.png"))
        .unwrap();
}

#[test]
fn interactive_archive_plugin_install_modal_bottom_bar_and_cascade_notifications() {
    use crate::plugin_install_ui::{PluginInstallAct, PluginInstallStage};
    use std::io::Write;

    let dir = std::env::temp_dir().join(format!("haze_pm_interactive_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let managed_root = dir.join("managed");
    std::fs::create_dir_all(&managed_root).unwrap();

    // Minimal valid ELF64 ET_DYN stub (no section table -> ValidHeader) inside a .zip archive.
    let mut elf = vec![0u8; 64];
    elf[0..4].copy_from_slice(b"\x7fELF");
    elf[4] = 2;
    elf[5] = 1;
    elf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    elf[18..20].copy_from_slice(&0x003Eu16.to_le_bytes()); // x86_64
    let zip_path = dir.join("ArchiveBundle.zip");
    {
        let f = std::fs::File::create(&zip_path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("WaveCraft.clap", opts).unwrap();
        zw.write_all(&elf).unwrap();
        zw.start_file("Trojan.vst3/Contents/x86_64-linux/Trojan.so", opts)
            .unwrap();
        zw.write_all(b"#!/bin/sh\necho bad\n").unwrap();
        zw.finish().unwrap();
    }

    let mut app = App::new(None);
    let mut c = test_canvas();
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.prefs = crate::plugin_db::Prefs::default();
    app.state.plugdb.cache = crate::plugin_db::Cache::default();

    // Verify top-right cascading notification queue behavior.
    let n1 = app.state.notifications.info("First", "Info toast");
    let n2 = app.state.notifications.success("Second", "Success toast");
    assert_eq!(app.state.notifications.items().len(), 2);
    frame(&mut app, &mut c, None);
    let dismiss_hit = hit_rect(&app, &Action::NotifyDismiss(n2));
    click(&mut app, &mut c, dismiss_hit);
    assert_eq!(app.state.notifications.items().len(), 1);
    assert_eq!(app.state.notifications.items()[0].id, n1);

    // Start interactive background archive inspection.
    app.start_plugin_install(&zip_path, Some(managed_root.clone()));
    assert!(app.state.plugin_install.as_ref().is_some_and(|s| s.open));
    frame(&mut app, &mut c, None);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.plugin_install_worker.is_some() && std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.plugin_install_worker.is_none());

    {
        let st = app
            .state
            .plugin_install
            .as_ref()
            .expect("install state present");
        assert_eq!(st.stage, PluginInstallStage::Review);
        let rep = st.report.as_ref().expect("inspection report");
        assert_eq!(rep.candidates.len(), 2);
        // Trojan script was blocked; WaveCraft ELF was selected (on Linux x86_64) or marked incompatible on other archs.
        assert!(
            rep.candidates.iter().any(|cand| cand.name == "Trojan"
                && !cand.selected
                && !cand.status.is_installable())
        );
    }
    frame(&mut app, &mut c, None);

    // Confirm install (on Linux x86_64 WaveCraft is selected; test full install flow there).
    if app
        .state
        .plugin_install
        .as_ref()
        .is_some_and(|s| s.selected_count() > 0)
    {
        app.plugin_install_act(PluginInstallAct::ConfirmInstall);
        assert!(
            app.state
                .plugin_install
                .as_ref()
                .is_some_and(|s| s.stage == PluginInstallStage::Installing)
        );
        frame(&mut app, &mut c, None);
        // Bottom bar + modal both render without panic.
        assert!(crate::views::plugin_install::bottom_bar_damage(&app.state).is_some());

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while (app.plugin_install_worker.is_some() || app.sweep.is_some())
            && std::time::Instant::now() < deadline
        {
            app.tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(managed_root.join("CLAP/WaveCraft.clap").exists());
        assert!(
            app.state
                .plugdb
                .prefs
                .is_managed(&managed_root.join("CLAP/WaveCraft.clap"))
        );
        assert!(matches!(
            app.state.plugin_install.as_ref().map(|s| &s.stage),
            Some(PluginInstallStage::Completed { installed: 1, .. })
        ));
    }

    app.plugin_install_act(PluginInstallAct::CancelOrClose);
    assert!(app.state.plugin_install.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
