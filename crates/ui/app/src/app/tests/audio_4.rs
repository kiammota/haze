// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// ADD > Layer (spec: ui/add-clip-channels.md Â§4): a layer channel last in the rack whose children are the selected
/// channels; it is the only one selected after; saved as a layer and its children; one undo step.
#[test]
fn add_layer_channel_with_the_selected_channels_as_children() {
    use views::menus::{item_at, works, PLUGINS_MENU};
    let entry = |label: &str| {
        (0..)
            .find(|&i| item_at(PLUGINS_MENU, i).is_some_and(|it| it.label == label))
            .unwrap()
    };
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    assert!(works(
        PLUGINS_MENU,
        item_at(PLUGINS_MENU, entry("Layer")).unwrap()
    ));
    let n = app.state.session.project.channels.len();
    app.state.rack.select_only(1);
    app.state.rack.sel.insert(3);
    let wanted = vec![
        app.state.session.project.channels[1].index,
        app.state.session.project.channels[3].index,
    ];
    app.menu_item(PLUGINS_MENU, entry("Layer"));
    let s = &app.state;
    let ch = s.session.project.channels.last().unwrap();
    assert_eq!(
        (
            s.session.project.channels.len(),
            ch.kind,
            ch.name.as_deref(),
            ch.volume
        ),
        (n + 1, ChannelKind::Layer, Some("Layer"), 1.0)
    );
    assert_eq!(ch.layer_children, wanted);
    assert_eq!(
        (
            s.selected_channel,
            s.rack.sel.iter().copied().collect::<Vec<_>>()
        ),
        (n, vec![n])
    );
    // A second one is named apart; with nothing else selected it has the first layer as its only child.
    app.menu_item(PLUGINS_MENU, entry("Layer"));
    let ch = app.state.session.project.channels.last().unwrap();
    assert_eq!(
        (ch.name.as_deref(), ch.layer_children.clone()),
        (
            Some("Layer #2"),
            vec![app.state.session.project.channels[n].index]
        )
    );
    // The writer keeps it a layer with its children.
    let back = (hz::document::Document::from_project(&app.state.session.project))
        .project
        .clone();
    let saved = back
        .channels
        .iter()
        .find(|c| c.name.as_deref() == Some("Layer"))
        .unwrap();
    assert_eq!(
        (saved.kind, saved.layer_children.clone()),
        (ChannelKind::Layer, wanted)
    );
    let undo = |app: &mut App| crate::playlist::run(app, crate::playlist::Cmd::Undo);
    assert_eq!(undo(&mut app).as_deref(), Some("Undo: add layer"));
    undo(&mut app);
    assert_eq!(app.state.session.project.channels.len(), n);
}

/// PATTERNS > Split by channel (spec: ui/split-by-channel.md Â§2): rack order; the pattern keeps the first
/// channel's notes under its name, the others get patterns of their own right after it (later ones move up with
/// their clips) with the original's colour, markers and settings; each clip of the original gets one clip per new
/// pattern at its place, under it, unselected. One channel: a rename; no notes: nothing. One undo step.
#[test]
fn split_by_channel() {
    use crate::patterns::Cmd as PCmd;
    use crate::playlist::{self as pl, Cmd};
    use model::{Clip, ClipSource, ControlPoint, TimeMarker};
    use views::menus::{item_at, pattern_popup, works, MENUS, PROJECT_MENU};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    // Rack order Kick, Snare, Hat, Clap, Pluck (channel indices 0, 3, 2, 1, 4).
    app.state
        .session
        .project
        .project_mut_for_test()
        .channels
        .swap(1, 3);
    let step = |ch: u16, k: u32| Note::step(ch, k * 24);
    let sig = TimeMarker {
        kind: TimeMarker::SIGNATURE,
        numerator: 3,
        denominator: 4,
        ..TimeMarker::new(0, "3/4")
    };
    let color = Some(model::Rgb::new(0x45, 0x94, 0x6a));
    let p1 = Pattern {
        number: 1,
        color,
        notes: vec![step(1, 0), step(0, 1), step(3, 2), step(0, 3), step(1, 4)],
        controls: vec![ControlPoint::new(0, 0, ControlPoint::VOLUME, 9000)],
        loops: vec![(0, 8)],
        markers: vec![sig.clone()],
        ..Pattern::default()
    };
    let p2 = Pattern {
        number: 2,
        name: Some("Verse".into()),
        notes: vec![step(2, 0)],
        ..Pattern::default()
    };
    let p3 = Pattern {
        number: 3,
        notes: vec![step(2, 0), step(2, 4)],
        ..Pattern::default()
    };
    app.state.session.project.project_mut_for_test().patterns = vec![p1.clone(), p2, p3];
    let mut cut = Clip::new(1536, 192, 2, ClipSource::Pattern(1));
    cut.window = Some((96.0, 288.0));
    let clips = vec![
        Clip::new(192, 384, 0, ClipSource::Pattern(1)),
        Clip::new(768, 384, 1, ClipSource::Pattern(2)),
        cut,
    ];
    pl::arr_mut(&mut app.state.session).clips = clips.clone();
    app.state.playlist.sel = vec![1];
    let before = (app.state.session.project.patterns.clone(), clips.clone());
    app.state.set_pattern(1);
    let entry = MENUS[PROJECT_MENU]
        .cols
        .iter()
        .flat_map(|(_, items)| items.iter())
        .position(|it| it.label == "Split by instrument")
        .unwrap();
    assert!(works(PROJECT_MENU, item_at(PROJECT_MENU, entry).unwrap()));
    let popup = pattern_popup(0.0, 0.0);
    let it = popup
        .items
        .iter()
        .find(|i| i.label == "Split by instrument")
        .unwrap();
    assert!(
        it.enabled && it.cmd == Cmd::Pattern(PCmd::SplitByChannel),
        "also in the pattern menu"
    );
    app.menu_item(PROJECT_MENU, entry);
    let s = &app.state;
    let pat = |n: u16| s.session.project.pattern(n).unwrap();
    let summary = |n: u16| {
        (
            pat(n).name.clone().unwrap_or_default(),
            pat(n)
                .notes
                .iter()
                .map(|x| (x.channel, x.position))
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(summary(1), ("Kick".into(), vec![(0, 24), (0, 72)]));
    assert_eq!(summary(2), ("Snare".into(), vec![(3, 48)]));
    assert_eq!(summary(3), ("Clap".into(), vec![(1, 0), (1, 96)]));
    assert_eq!(
        summary(4),
        ("Verse".into(), vec![(2, 0)]),
        "later patterns move up"
    );
    assert_eq!(pat(5).notes.len(), 2);
    for n in 2..=3 {
        let p = pat(n);
        assert_eq!(
            (
                p.color,
                &p.markers,
                &p.loops,
                p.length,
                p.controls.is_empty()
            ),
            (color, &p1.markers, &p1.loops, None, true),
            "pattern {n}"
        );
    }
    assert_eq!(
        (pat(1).color, &pat(1).controls, &pat(1).markers),
        (color, &p1.controls, &p1.markers)
    );
    assert_eq!(s.pattern(), 1, "the first stays current");
    // The playlist: one clip per new pattern at each clip of the original, just before it (the original on top).
    let at = |c: &Clip| (c.source, c.position, c.length, c.track, c.window);
    let want: Vec<_> = [(2, 0), (3, 0), (1, 0), (4, 1), (2, 2), (3, 2), (1, 2)]
        .into_iter()
        .map(|(p, k)| {
            at(&Clip {
                source: ClipSource::Pattern(p),
                ..clips[k]
            })
        })
        .collect();
    assert_eq!(
        pl::clips(&s.session).iter().map(at).collect::<Vec<_>>(),
        want
    );
    assert!(s.playlist.sel.is_empty(), "nothing selected");
    assert!(app.unsaved());
    // One undo step.
    assert_eq!(
        pl::run(&mut app, Cmd::Undo).as_deref(),
        Some("Undo: split by instrument")
    );
    assert_eq!(
        (
            app.state.session.project.patterns.clone(),
            pl::clips(&app.state.session).to_vec()
        ),
        before
    );
    // A pattern with one channel's notes is only renamed; one without notes stays as it is.
    app.state.set_pattern(3);
    let n = app.state.session.history.at();
    app.pattern_cmd(PCmd::SplitByChannel);
    let s = &app.state;
    assert_eq!(
        (
            s.session.project.patterns.len(),
            s.session.project.pattern(3).unwrap().name.as_deref(),
            pl::clips(&s.session).len()
        ),
        (3, Some("Hat"), 3)
    );
    assert_eq!(s.session.history.at(), n + 1);
    app.state.set_pattern(7);
    app.pattern_cmd(PCmd::SplitByChannel);
    assert_eq!(
        (
            app.state.session.project.patterns.len(),
            app.state.session.history.at()
        ),
        (3, n + 1)
    );
}

/// Settings > Plugins (spec: ui/plugin-manager.md Â§2, Â§4): Add folder... keeps the folder and scans it in the
/// background; a file that is no plugin shows in the table as an error; â˜… and Show change the menus; the Find box
/// filters; a folder switches off and goes.
#[test]
fn plugin_manager_folders_scan_and_table() {
    use crate::views::settings::{Plug, SAct, COMBINE_CHECK, PLUGINS};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.open_settings(PLUGINS);
    frame(&mut app, &mut c, None);
    let finish = |app: &mut App| {
        let t0 = std::time::Instant::now();
        while app.sweep.is_some() && t0.elapsed() < std::time::Duration::from_secs(20) {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.scan_tick();
        }
        assert!(app.sweep.is_none(), "the scan ends");
    };
    let dir = std::env::temp_dir().join(format!("os_plugin_folder_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub").join("Broken.clap"), b"not a plugin").unwrap();
    crate::dialog::fake::answer(Some(dir.clone()));
    let r = hit_rect(&app, &Action::Settings(SAct::Button("Add folder...")));
    click(&mut app, &mut c, r);
    assert!(
        app.state
            .plugdb
            .prefs
            .folders
            .iter()
            .any(|f| std::path::Path::new(&f.path) == dir),
        "the folder is kept"
    );
    assert!(app.sweep.is_some(), "adding a folder scans");
    finish(&mut app);
    frame(&mut app, &mut c, None);
    let row = app
        .state
        .plugdb
        .rows
        .iter()
        .find(|r| r.file == "Broken.clap")
        .expect("the failed file has a row");
    assert_eq!(row.status, "error");
    assert!(!row.toggles);
    assert!(
        app.state
            .message
            .as_deref()
            .is_some_and(|m| m.contains("1 file with errors")),
        "{:?}",
        app.state.message
    );
    // Star, then hide, an effect (one no scan found: as if listed before the scan).
    app.state
        .session
        .plugins
        .effects
        .push(crate::plugin_db::fake("Test FX", host::Kind::Effect));
    app.state.plugdb.rebuild(&app.state.session.plugins);
    let row_of = |app: &App| {
        app.state
            .plugdb
            .rows
            .iter()
            .position(|r| r.name == "Test FX")
            .unwrap()
    };
    // Scrolled to its row: the built-in plugins alone can fill the table.
    app.state.plugdb.top = row_of(&app);
    frame(&mut app, &mut c, None);
    let r = hit_rect(
        &app,
        &Action::Settings(SAct::Plug(Plug::Star(row_of(&app)))),
    );
    click(&mut app, &mut c, r);
    assert!(
        app.state
            .plugdb
            .lists
            .fx
            .iter()
            .any(|e| e.name == "Test FX" && e.favorite),
        "starred"
    );
    let r = hit_rect(
        &app,
        &Action::Settings(SAct::Plug(Plug::Show(row_of(&app)))),
    );
    click(&mut app, &mut c, r);
    assert!(
        !app.state
            .plugdb
            .lists
            .fx
            .iter()
            .any(|e| e.name == "Test FX"),
        "hidden plugins leave the menus"
    );
    // Combining formats switches off.
    let r = hit_rect(&app, &Action::Settings(SAct::Check(COMBINE_CHECK)));
    click(&mut app, &mut c, r);
    assert!(!app.state.plugdb.prefs.combine);
    // The Find box: typing filters, Esc clears it and keeps the window open.
    let r = hit_rect(&app, &Action::Settings(SAct::Plug(Plug::Find)));
    click(&mut app, &mut c, r);
    for ch in ["b", "R", "o"] {
        app.key(&Key::Character(ch.into()), false, false);
    }
    assert_eq!(app.state.plugdb.rows.len(), 1, "only Broken.clap matches");
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(
        app.state.plugdb.find.is_empty() && !app.state.plugdb.finding && app.state.settings.open
    );
    assert!(app.state.plugdb.rows.len() > 1);
    // The folder: off (scans again), then removed.
    frame(&mut app, &mut c, None);
    let k = crate::plugin_db::search_dirs(&app.state.plugdb.prefs)
        .iter()
        .position(|d| d.path == dir)
        .unwrap();
    let r = hit_rect(&app, &Action::Settings(SAct::Plug(Plug::Folder(k))));
    click(&mut app, &mut c, r);
    assert!(app.state.plugdb.prefs.folders.iter().all(|f| !f.on));
    finish(&mut app);
    assert!(
        !app.state
            .plugdb
            .cache
            .files
            .iter()
            .any(|f| f.path.ends_with("Broken.clap")),
        "a skipped folder's files drop out"
    );
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Settings(SAct::Plug(Plug::Remove(k))));
    click(&mut app, &mut c, r);
    assert!(app.state.plugdb.prefs.folders.is_empty());
    finish(&mut app);
    let _ = std::fs::remove_dir_all(&dir);
}

/// VST2 plugins through the app's own paths, with real plugins: `OS_VST2_DIR` is a folder of the DPF-Plugins
/// release (Kars and 3BandEQ, each also there as VST3 and CLAP), `OS_VST2_DIR32` (optional) the release's 32-bit
/// folder, `OS_SHOT_DIR` (optional) gets pictures of Settings > Plugins, `OS_VST2_KEEP` (optional) a copy of the saved
/// project (for opening in other software).
/// - Settings > Plugins (spec: ui/plugin-manager.md Â§2, Â§4): both folders added with Add folder... and scanned, the
///   32-bit VST2 plugins listed as failed with that reason, VST2 picked as the preferred format.
/// - Kars added from the rack's Add one â–¸ menu, 3BandEQ from its insert's slot menu, an automation clip made on the
///   EQ's master gain and drawn rising: a song export of eight C5 notes has each note at its beat, at its pitch and
///   louder than the one before. Played live (with an audio device), then stopped: silent at once.
/// - Saved, reopened (both found as VST2 with their state, the clip kept) and exported again; then opened with only
///   the VST3 and CLAP copies listed: those copies play them, from their own defaults, and the hint bar says so.
///   Saved so, the file keeps both VST2 plugins byte for byte, also after an export that played the copies and
///   automated the EQ's; once the user edits Kars' copy (the parameter menu's Paste value), it is saved as that copy.
///
/// Loads the plugins in this process, so ignored:
/// `OS_VST2_DIR=<dir> cargo test -p app --lib vst2_plugins_through_the_app -- --ignored --nocapture`
#[test]
#[ignore]
fn vst2_plugins_through_the_app() {
    use crate::playlist::{self as pl, Cmd};
    use crate::plugin_menu::PlugCmd;
    use crate::plugins::fx_key;
    use crate::views::settings::{Plug, SAct, PLUGINS};
    use host::Format;
    use std::time::Duration;
    use crate::keys::{Key, NamedKey};
    let Some(dir) = std::env::var_os("OS_VST2_DIR").map(PathBuf::from) else {
        return;
    };
    let dir32 = std::env::var_os("OS_VST2_DIR32").map(PathBuf::from);
    let shots = std::env::var_os("OS_SHOT_DIR").map(PathBuf::from);
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(test_project());
    a.state.session.plugins = crate::plugins::Plugins::builtins();
    let rate = crate::transport::Transport::device_rate().unwrap_or(48000);
    a.state.plugdb.rebuild(&a.state.session.plugins);
    // Only the added folders are scanned: the standard ones hold the user's own plugins.
    a.state.plugdb.prefs.standard_off = crate::plugin_db::search_dirs(&a.state.plugdb.prefs)
        .iter()
        .map(|d| d.path.display().to_string())
        .collect();
    a.open_settings(PLUGINS);
    frame(&mut a, &mut c, None);
    let finish = |a: &mut App| {
        let t0 = std::time::Instant::now();
        while a.sweep.is_some() && t0.elapsed() < std::time::Duration::from_secs(120) {
            std::thread::sleep(std::time::Duration::from_millis(5));
            a.scan_tick();
        }
        assert!(a.sweep.is_none(), "the scan ends");
    };
    for d in std::iter::once(&dir).chain(&dir32) {
        crate::dialog::fake::answer(Some(d.clone()));
        let r = hit_rect(&a, &Action::Settings(SAct::Button("Add folder...")));
        click(&mut a, &mut c, r);
        finish(&mut a);
    }
    println!("scan: {:?}", a.state.message);
    let r = hit_rect(
        &a,
        &Action::Settings(SAct::Plug(Plug::Prefer(crate::plugin_db::Prefer::Vst2))),
    );
    click(&mut a, &mut c, r);
    assert_eq!(a.state.plugdb.prefs.prefer, crate::plugin_db::Prefer::Vst2);
    let vst2: Vec<&crate::plugin_db::TableRow> = a
        .state
        .plugdb
        .all_rows
        .iter()
        .filter(|r| r.format == "VST2" || r.file.ends_with("-vst.dll"))
        .collect();
    for r in &vst2 {
        println!(
            "  {:22} {:5} {:10} {:8} {:30} {}",
            r.name, r.format, r.kind, r.status, r.file, r.note
        );
    }
    let ok = |name: &str| {
        vst2.iter()
            .any(|r| r.name.replace(' ', "") == name && r.format == "VST2" && r.status == "ok")
    };
    assert!(
        ok("Kars") && ok("3BandEQ"),
        "Kars and 3BandEQ listed as VST2"
    );
    if dir32.is_some() {
        let unsupported = crate::plugin_db::Status::Unsupported.text();
        assert!(
            vst2.iter()
                .any(|r| r.status == unsupported && r.note.contains("32-bit")),
            "32-bit plugins listed as not supported, with the reason"
        );
        assert!(
            !vst2
                .iter()
                .any(|r| r.status == "error" && r.note.contains("32-bit")),
            "and not as errors"
        );
    }
    if let Some(d) = &shots {
        frame(&mut a, &mut c, None);
        c.pixmap
            .save_png(d.join("vst2_settings_plugins.png"))
            .unwrap();
        let r = hit_rect(&a, &Action::Settings(SAct::Plug(Plug::Find)));
        click(&mut a, &mut c, r);
        for ch in "-vst".chars() {
            a.key(&Key::Character(ch.to_string()), false, false);
        }
        frame(&mut a, &mut c, None);
        c.pixmap
            .save_png(d.join("vst2_settings_plugins_vst.png"))
            .unwrap();
        a.key(&Key::Named(NamedKey::Escape), false, false);
    }
    a.state.settings.open = false;

    // Kars from the rack's Add one â–¸ menu: with VST2 preferred, its one entry is the VST2 copy.
    let add = crate::rack::add_one_items(&a.state)
        .into_iter()
        .find(|it| it.label == "Kars")
        .expect("Add one lists Kars");
    let row = a.state.session.project.channels.len();
    pl::run(&mut a, add.cmd);
    for _ in 0..200 {
        a.tick();
        if a.state.session.pending_plugin.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        a.state.session.hosted_rows.contains(&row),
        "Kars hosted: {:?}",
        a.state.message
    );
    assert_eq!(
        a.state.session.plugins.descriptor(row).map(|d| d.format),
        Some(Format::Vst2)
    );
    // 3BandEQ in the first slot of Kars' insert, from the slot's menu.
    let track = a.state.session.project.channels[row].mixer_track;
    crate::mixer::select(&mut a.state, track, false);
    let eq = a
        .state
        .session
        .plugins
        .effects
        .iter()
        .position(|e| e.desc.format == Format::Vst2 && e.desc.name.replace(' ', "") == "3BandEQ")
        .expect("3BandEQ");
    let menu = crate::plugin_menu::items(&a.state, crate::plugin_menu::Target::Fx(Some(0)), true);
    let cmd = Cmd::Plugin(PlugCmd::Effect {
        index: eq,
        slot: Some(0),
    });
    assert!(
        menu.iter().any(|it| it.cmd == cmd),
        "the slot's list has the VST2 copy"
    );
    pl::run(&mut a, cmd);
    let key = fx_key(track, 0);
    for _ in 0..200 {
        a.tick();
        if a.state.session.plugins.hosted.contains_key(&key) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        a.state.session.plugins.descriptor(key).map(|d| d.format),
        Some(Format::Vst2),
        "the EQ is hosted: {:?}",
        a.state.message
    );
    // Eight C5 notes, a beat each, on the pattern placed at the song's start.
    let ch = a.state.session.project.channels[row].index;
    let ppq = u32::from(a.state.session.project.ppq);
    a.state.session.project.project_mut_for_test().patterns[0].notes = (0..8)
        .map(|i| model::Note {
            length: ppq,
            key: 60,
            ..model::Note::step(ch, i * ppq)
        })
        .collect();
    a.state.playlist.reset();
    a.state.session.song_pos = 0;
    pl::arr_mut(&mut a.state.session)
        .clips
        .push(model::Clip::new(
            0,
            8 * ppq,
            0,
            model::ClipSource::Pattern(1),
        ));
    // The EQ's master gain automated from its lowest to its highest over the eight beats.
    a.params_tick();
    let master = a.state.session.params.lists[&key]
        .params
        .iter()
        .position(|p| p.name == "Master")
        .expect("a Master parameter");
    println!("automate: {:?}", a.params_automate(key, master));
    let auto = a.state.session.project.channels.last().unwrap().index;
    {
        let x = a
            .state
            .session
            .project
            .project_mut_for_test()
            .automation_mut(auto)
            .unwrap();
        assert_eq!(x.points.len(), 2);
        x.points[0].value = 0.0;
        x.points[1].value = 1.0;
    }
    let tempo = a.state.tempo();
    let export = |a: &mut App, tag: &str| -> Vec<f32> {
        let path =
            std::env::temp_dir().join(format!("lemon-vst2-{tag}-{}.wav", std::process::id()));
        a.state.session.transport.export(
            &a.state.session.project,
            engine::PlayMode::Song,
            rate,
            crate::export::Job::wav(&path),
        );
        let t0 = std::time::Instant::now();
        let _secs = loop {
            match a.state.session.transport.export_status() {
                crate::transport::Export::Done(r) => break r.expect("export").0,
                _ if t0.elapsed() > Duration::from_secs(60) => panic!("export did not finish"),
                _ => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        let bytes = std::fs::read(&path).expect("file written");
        let _ = std::fs::remove_file(&path);
        bytes[44..]
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    };
    // Per note: (frames from its beat to where it first reaches half its peak, peak, pitch in Hz by autocorrelation).
    let beat = f64::from(rate) * 60.0 / tempo;
    let notes = |left: &[f32]| -> Vec<(i64, f32, f64)> {
        (0..8)
            .map(|i| {
                let s = (i as f64 * beat).round() as usize;
                let w = &left[s..(s + beat as usize).min(left.len())];
                let peak = w.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                let from = s.saturating_sub(512);
                let onset = left[from..]
                    .iter()
                    .position(|v| v.abs() > 0.5 * peak)
                    .map_or(i64::MAX, |k| (from + k) as i64 - s as i64);
                let x = &w[2400..2400 + 4096];
                let corr = |lag: usize| x.iter().zip(&x[lag..]).map(|(p, q)| p * q).sum::<f32>();
                let best = (80..480).map(corr).fold(f32::MIN, f32::max);
                let lag = (80..480)
                    .find(|&l| {
                        corr(l) > 0.9 * best && corr(l) >= corr(l - 1) && corr(l) >= corr(l + 1)
                    })
                    .unwrap_or(0);
                (onset, peak, f64::from(rate) / lag.max(1) as f64)
            })
            .collect()
    };
    let check = |label: &str, n: &[(i64, f32, f64)]| {
        println!(
            "{label}: {:?}",
            n.iter()
                .map(|(o, p, f)| format!("{o:+} fr, {p:.3}, {f:.0} Hz"))
                .collect::<Vec<_>>()
        );
        for (i, &(onset, peak, hz)) in n.iter().enumerate() {
            assert!(
                onset.abs() <= 64,
                "{label}: note {i} starts {onset} frames from its beat"
            );
            assert!(
                (hz / 261.63).log2().abs() < 1.0 / 12.0,
                "{label}: note {i} at {hz:.0} Hz, not C5"
            );
            if i > 0 {
                assert!(
                    peak > n[i - 1].1 * 1.2,
                    "{label}: note {i} is not louder than the one before"
                );
            }
        }
    };
    a.tick();
    let first = notes(&export(&mut a, "first"));
    check("export", &first);

    // Live: the pattern plays on the device, Stop silences it. The export left the EQ's Master at the top of its
    // clip, far too loud for the speakers, so it plays at Master's default (pattern playback leaves it there).
    if crate::transport::Transport::device_rate().is_some() {
        {
            let mut p = a.state.session.plugins.hosted[&key].plugin.lock().unwrap();
            let info = p.param_info(master).unwrap();
            assert!(p.set_param(info.id, info.default));
        }
        a.state.session.transport.take_peaks();
        a.state
            .session
            .transport
            .play(&a.state.session.project, engine::PlayMode::Pattern(1), 0.0);
        std::thread::sleep(Duration::from_millis(1200));
        let heard = a.state.session.transport.take_peaks();
        let tick = a.state.session.transport.tick();
        a.state.session.transport.stop();
        std::thread::sleep(Duration::from_millis(100));
        a.state.session.transport.take_peaks();
        std::thread::sleep(Duration::from_millis(200));
        let after = a.state.session.transport.take_peaks();
        println!(
            "live: peaks {heard:?} while playing (at tick {tick:.0}), {after:?} from 100 ms after Stop"
        );
        assert!(heard.0 > 0.01, "heard while playing");
        assert!(
            heard.0 < 1.0,
            "played at a level the speakers take, not clipped ({:.2})",
            heard.0
        );
        assert_eq!(after, (0.0, 0.0), "silent after Stop");
    }

    // Saved: both plugins stored as wrapped VST2 plugins with their state, the clip aimed at the EQ. Kars' last
    // parameter is first moved off its default, so the state that comes back is known not to be the default one.
    let path = std::env::temp_dir().join(format!("lemon-vst2-{}.hz", std::process::id()));
    let moved = {
        let mut p = a.state.session.plugins.hosted[&row].plugin.lock().unwrap();
        let info = p.param_info(p.param_count() - 1).unwrap();
        let v = if p.param_value(info.id).is_some_and(|v| v > 0.5) {
            0.25
        } else {
            0.75
        };
        assert!(p.set_param(info.id, v));
        p.idle();
        println!(
            "Kars {} set to {v} ({:?})",
            info.name,
            p.param_text(info.id, v)
        );
        (info.id, v)
    };
    let (ch_state, fx_state) = (
        a.state.session.plugins.state(row).unwrap(),
        a.state.session.plugins.state(key).unwrap(),
    );
    a.save_to(path.clone());
    if let Some(keep) = std::env::var_os("OS_VST2_KEEP") {
        std::fs::copy(&path, &keep).unwrap();
    }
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
    let r =
        crate::project_plugins::wrapped_channel(&saved.channels[row]).expect("a wrapped channel");
    assert_eq!(
        (r.format.as_str(), r.id.as_str(), r.name.as_str()),
        (
            "vst2",
            a.state.session.plugins.descriptor(row).unwrap().id.as_str(),
            "Kars"
        )
    );
    assert_eq!(r.state, ch_state);
    let slot = saved
        .mixer
        .iter()
        .find(|m| m.index == track)
        .and_then(|m| m.slots[0].as_ref());
    let s = slot
        .and_then(crate::project_plugins::wrapped_slot)
        .expect("a wrapped slot");
    assert_eq!((s.format.as_str(), s.state == fx_state), ("vst2", true));
    let target = a.state.session.project.automations.last().unwrap().target();
    assert!(
        saved.automations.iter().any(|x| x.target() == target),
        "the clip is saved"
    );
    println!(
        "saved: Kars state {} bytes ({:?}...), 3BandEQ state {} bytes",
        ch_state.len(),
        &ch_state[..ch_state.len().min(25)],
        fx_state.len()
    );

    // Reopened: found as VST2 again, with the saved state, and sounding the same.
    let lists = |keep: &dyn Fn(Format) -> bool| {
        let mut p = crate::plugins::Plugins::builtins();
        p.available = a
            .state
            .session
            .plugins
            .available
            .iter()
            .filter(|x| keep(x.desc.format))
            .cloned()
            .collect();
        p.effects = a
            .state
            .session
            .plugins
            .effects
            .iter()
            .filter(|x| keep(x.desc.format))
            .cloned()
            .collect();
        p
    };
    let mut b = App::new(None);
    b.state.session.plugins = lists(&|_| true);
    b.open(path.clone());
    b.sync_wrapped();
    assert!(
        b.state.session.hosted_rows.contains(&row),
        "{:?}",
        b.state.message
    );
    assert_eq!(
        b.state.session.plugins.descriptor(row).map(|d| d.format),
        Some(Format::Vst2)
    );
    assert_eq!(
        b.state.session.plugins.descriptor(key).map(|d| d.format),
        Some(Format::Vst2)
    );
    assert_eq!(
        b.state.session.plugins.state(row).as_deref(),
        Some(&ch_state[..])
    );
    assert_eq!(
        b.state.session.plugins.state(key).as_deref(),
        Some(&fx_state[..])
    );
    let back = b.state.session.plugins.hosted[&row]
        .plugin
        .lock()
        .unwrap()
        .param_value(moved.0);
    assert!(
        back.is_some_and(|v| (v - moved.1).abs() < 1e-6),
        "Kars' moved parameter came back as {back:?}"
    );
    b.tick();
    check("reopened", &notes(&export(&mut b, "reopened")));

    // With no VST2 copy listed, the project's VST2 plugins are played by their copies in another format, from those
    // copies' defaults (the saved state is the VST2 plugin's), and the hint bar names them.
    let mut v = App::new(None);
    v.state.session.plugins = lists(&|f| f != Format::Vst2);
    v.open(path.clone());
    v.sync_wrapped();
    let _ = std::fs::remove_file(&path);
    for k in [row, key] {
        assert!(
            v.state
                .session
                .plugins
                .descriptor(k)
                .is_some_and(|d| d.format != Format::Vst2),
            "{k} played by a copy: {:?}",
            v.state.message
        );
    }
    let msg = v.state.message.clone().unwrap_or_default();
    assert!(
        msg.contains("from its default settings")
            && msg.contains("Kars (VST2 as")
            && msg.contains("3 Band EQ (VST2 as"),
        "{msg}"
    );
    let fresh = {
        let mut f = lists(&|f| f != Format::Vst2);
        let i = v
            .state
            .session
            .plugins
            .available
            .iter()
            .position(|x| Some(&x.desc) == v.state.session.plugins.descriptor(row).as_ref())
            .unwrap();
        f.create_with(row, i, None).unwrap();
        f.state(row)
    };
    assert_eq!(
        v.state.session.plugins.state(row),
        fresh,
        "Kars' copy starts from its defaults"
    );
    // Saved untouched: the copies leave both wrappers as the file had them, so the VST2 plugins and their settings
    // stay in the project (spec: flp/events/plugins.md Â§4).
    let path2 = std::env::temp_dir().join(format!("lemon-vst2-copies-{}.hz", std::process::id()));
    let reread = |p: &std::path::Path| {
        session::project_io::read(p)
            .map(|(_, project, _)| project)
            .map_err(|(error, _)| error)
            .expect("read saved project")
    };
    let wrappers = |p: &model::Project| {
        let slot = p
            .mixer
            .iter()
            .find(|m| m.index == track)
            .and_then(|m| m.slots[0].clone());
        (
            (
                p.channels[row].plugin.clone(),
                p.channels[row].plugin_state.clone(),
            ),
            slot,
        )
    };
    v.save_to(path2.clone());
    assert!(
        v.state
            .message
            .as_deref()
            .is_some_and(|m| m.starts_with("Saved")),
        "{:?}",
        v.state.message
    );
    assert!(
        wrappers(&reread(&path2)) == wrappers(&saved),
        "untouched copies keep the VST2 plugins byte for byte"
    );
    // Played (a song export): playing is not the user's edit, nor is the automation clip moving the EQ copy's
    // Master, so both copies still keep the VST2 plugins.
    v.tick();
    let n = notes(&export(&mut v, "substituted"));
    println!(
        "substituted: {:?}",
        n.iter()
            .map(|(o, p, f)| format!("{o:+} fr, {p:.3}, {f:.0} Hz"))
            .collect::<Vec<_>>()
    );
    v.params_tick();
    v.save_to(path2.clone());
    assert!(
        wrappers(&reread(&path2)) == wrappers(&saved),
        "played and automated copies keep the VST2 plugins"
    );
    // Kars' copy edited by the user (Paste value onto its last parameter, Volume, in the parameter menu): saved as
    // that copy with its state.
    assert_eq!(v.browse_params(row), None);
    let last = v.state.session.params.lists[&row].params.len() - 1;
    let id = v.state.session.params.lists[&row].params[last].id;
    let x = v.state.session.plugins.hosted[&row]
        .plugin
        .lock()
        .unwrap()
        .param_value(id)
        .unwrap();
    v.state.value_clip = Some(if x > 0.5 { 0.25 } else { 0.75 });
    assert_eq!(
        crate::playlist::run(
            &mut v,
            crate::playlist::Cmd::Param(crate::params::PCmd::Paste(row, last))
        ),
        None
    );
    v.state.session.plugins.hosted[&row]
        .plugin
        .lock()
        .unwrap()
        .idle();
    let kars = v.state.session.plugins.state(row).unwrap();
    assert_ne!(Some(&kars), fresh.as_ref(), "Kars' copy changed");
    v.save_to(path2.clone());
    let again = reread(&path2);
    let _ = std::fs::remove_file(&path2);
    let r =
        crate::project_plugins::wrapped_channel(&again.channels[row]).expect("a wrapped channel");
    let d = v.state.session.plugins.descriptor(row).unwrap();
    assert_eq!(
        (r.format.as_str(), r.name.as_str(), r.state == kars),
        (d.format.as_str(), d.name.as_str(), true)
    );
    println!(
        "Kars' changed copy saved as {} ({} bytes of state)",
        r.format,
        kars.len()
    );
}

/// Show ASIO panel works while an ASIO driver is open; the buffer length combo stays.
#[test]
fn show_asio_panel_works_while_a_driver_is_open() {
    use crate::audio_cfg::{AudioCfg, Set};
    use crate::views::settings::{SAct, AUDIO, BUFFER_LENGTH, SHOW_ASIO_PANEL};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.open_settings(AUDIO);
    let shown = |app: &App| {
        let combo = app
            .hits
            .iter()
            .any(|h| matches!(h.action, Action::Settings(SAct::Combo(BUFFER_LENGTH, ..))));
        (
            combo,
            app.hits
                .iter()
                .any(|h| h.action == Action::Settings(SAct::Button(SHOW_ASIO_PANEL))),
        )
    };
    frame(&mut app, &mut c, None);
    assert_eq!(shown(&app), (true, false), "a Windows device");
    // Only the page's copy of the settings: no driver is opened.
    app.state.settings.audio = AudioCfg::default().with(Set::Asio("Some ASIO".into()));
    app.invalidate();
    frame(&mut app, &mut c, None);
    assert_eq!(shown(&app), (true, false), "an ASIO driver, not open");
    app.state.settings.asio_open = true;
    app.invalidate();
    frame(&mut app, &mut c, None);
    assert_eq!(shown(&app), (true, cfg!(windows)), "an ASIO driver, open");
}

/// The Windows build names ASIO on the Audio and About pages, so both show the ASIO logo with Steinberg's notice
/// (the ASIO SDK's usage guidelines); the other builds have no ASIO and show neither.
#[test]
fn the_asio_logo_goes_where_asio_is_named() {
    use crate::views::settings::{page, Row, ABOUT, AUDIO};
    let app = App::new(None);
    let logo = |r: &Row| matches!(r, Row::AsioLogo);
    let shows = |tab| {
        page(tab, &app.state)
            .iter()
            .flat_map(|g| &g.rows)
            .any(|r| logo(r) || matches!(r, Row::Pair(_, b) if logo(b)))
    };
    assert_eq!(shows(AUDIO), cfg!(windows), "Audio");
    assert_eq!(shows(ABOUT), cfg!(windows), "About");
    assert_eq!(
        crate::views::settings::asio_logo().map(|l| (l.0, l.1)),
        cfg!(windows).then_some((474, 443)),
        "the logo decodes"
    );
}

/// With no ASIO driver installed, the Audio page says to install one (Windows only); with one, it doesn't.
#[test]
fn no_asio_driver_says_to_install_one() {
    use crate::views::settings::{page, Row, AUDIO, NO_ASIO_DRIVER};
    let mut app = App::new(None);
    let says = |app: &App| {
        page(AUDIO, &app.state)
            .iter()
            .flat_map(|g| &g.rows)
            .any(|r| matches!(r, Row::Text(t, _) if t == NO_ASIO_DRIVER))
    };
    app.state.settings.asio_drivers = Vec::new();
    assert_eq!(says(&app), cfg!(windows), "none installed");
    app.state.settings.asio_drivers = vec!["ASIO4ALL v2".into()];
    assert!(!says(&app), "one installed");
}

/// The Audio page with an ASIO driver chosen (the first installed one), and its Output device menu, as pictures,
/// for looking (not an assertion): `OS_AUDIO_SHOT=<folder>`. Windows, with a driver installed.
#[test]
fn audio_shot() {
    use crate::audio_cfg::{AudioCfg, Set};
    use crate::views::settings::{SAct, AUDIO, BUFFER_LENGTH, MODE, OUTPUT_DEVICE};
    let Some(out) = std::env::var_os("OS_AUDIO_SHOT") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    let Some(driver) = crate::device::asio_drivers().into_iter().next() else {
        return;
    };
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    AudioCfg::default().with(Set::Asio(driver)).apply();
    let mut app = App::new(None);
    // The driver opens with the audio thread; the page then shows its buffer length.
    let t = std::time::Instant::now();
    while crate::device::opens() == 0 && t.elapsed() < std::time::Duration::from_secs(3) {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.open_settings(AUDIO);
    app.audio_status();
    app.invalidate();
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(out.join("01_audio_asio.png")).unwrap();
    let r = app
        .hits
        .iter()
        .find(|h| matches!(h.action, Action::Settings(SAct::Combo(OUTPUT_DEVICE, ..))))
        .map(|h| h.rect)
        .unwrap();
    click(&mut app, &mut c, r);
    c.pixmap
        .save_png(out.join("02_output_device_menu.png"))
        .unwrap();
    app.state.playlist.popup = None;
    frame(&mut app, &mut c, None);
    let r = app
        .hits
        .iter()
        .find(|h| matches!(h.action, Action::Settings(SAct::Combo(BUFFER_LENGTH, ..))))
        .map(|h| h.rect)
        .unwrap();
    click(&mut app, &mut c, r);
    c.pixmap
        .save_png(out.join("03_buffer_length_menu.png"))
        .unwrap();
    app.state.playlist.popup = None;
    app.open_settings(crate::views::settings::TABS.len() - 1);
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(out.join("04_about.png")).unwrap();
    AudioCfg::default().apply();
    // As a PC without an ASIO driver has it.
    app.open_settings(AUDIO);
    app.state.settings.asio_drivers.clear();
    app.invalidate();
    frame(&mut app, &mut c, None);
    c.pixmap
        .save_png(out.join("05_audio_no_asio_driver.png"))
        .unwrap();
    // The default Windows device: the Mode menu, then exclusive mode's page and buffer lengths.
    let combo = |app: &App, label: &str| {
        app.hits
            .iter()
            .find(|h| matches!(&h.action, Action::Settings(SAct::Combo(l, ..)) if *l == label))
            .map(|h| h.rect)
            .unwrap()
    };
    let r = combo(&app, MODE);
    click(&mut app, &mut c, r);
    c.pixmap.save_png(out.join("06_mode_menu.png")).unwrap();
    app.state.playlist.popup = None;
    // As picked on the page: the driver is let go of, and the device opens in exclusive mode with the first note.
    app.set_audio(Set::Mode(true));
    let t = std::time::Instant::now();
    while app.state.session.transport.opened().is_some()
        && t.elapsed() < std::time::Duration::from_secs(3)
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.open_settings(AUDIO);
    app.audio_status();
    app.invalidate();
    frame(&mut app, &mut c, None);
    c.pixmap
        .save_png(out.join("07_audio_exclusive.png"))
        .unwrap();
    let r = combo(&app, BUFFER_LENGTH);
    click(&mut app, &mut c, r);
    c.pixmap
        .save_png(out.join("08_exclusive_buffer_length_menu.png"))
        .unwrap();
    app.state.playlist.popup = None;
    AudioCfg::default().apply();
    app.open_settings(AUDIO);
    frame(&mut app, &mut c, None);
    let r = combo(&app, BUFFER_LENGTH);
    click(&mut app, &mut c, r);
    c.pixmap
        .save_png(out.join("09_shared_buffer_length_menu.png"))
        .unwrap();
}
