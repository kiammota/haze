// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

#[test]
fn activity_identifies_only_the_auditioned_sample() {
    let play = super::Play {
        path: "kick.wav".into(),
        since: std::time::Instant::now(),
        secs: 1.0,
        file_secs: 1.0,
        full: false,
        level: 0.0,
        level_at: std::time::Instant::now(),
    };
    assert!(play.is_sample("kick.wav"));
    assert!(!play.is_sample("snare.wav"));
    assert!(
        play.at(play.since + std::time::Duration::from_secs(1))
            .is_none()
    );
}

#[test]
fn activity_fades_smoothly_after_the_signal_ends() {
    let now = std::time::Instant::now();
    let mut play = super::Play {
        path: "kick.wav".into(),
        since: now,
        secs: 1.0,
        file_secs: 1.0,
        full: false,
        level: 0.0,
        level_at: now,
    };
    play.update_level(now, 0.8);
    play.level = 0.8;
    play.update_level(now + std::time::Duration::from_millis(90), 0.0);
    assert!((play.level - 0.8 * (-1.8f32).exp()).abs() < 0.001);
    play.update_level(now + std::time::Duration::from_secs(1), 0.0);
    assert_eq!(play.level, 0.0);
}
use super::*;

use crate::app::{Action, App};
use ui::Canvas;

#[test]
fn browsing_and_explicit_play_have_distinct_end_times() {
    let path =
        std::env::temp_dir().join(format!("haze-browser-preview-{}.wav", std::process::id()));
    let samples = vec![0.1f32; 48_000 * 2 * 8];
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &samples)
        .unwrap();
    let mut app = App::new(None);
    app.state.browser_opts.remove(view::OPT_PREVIEW);
    let path_text = path.to_string_lossy();
    app.preview_sample(&path_text);
    let short = app.state.browser_play.as_ref().unwrap();
    assert!(!short.full);
    assert_eq!(short.secs, PREVIEW_LIMIT.as_secs_f32());
    app.act(Action::Stop);
    assert!(app.state.browser_play.is_none());

    app.preview_sample_full(&path_text);
    let full = app.state.browser_play.as_ref().unwrap();
    assert!(full.full);
    assert!((full.secs - 8.0).abs() < 0.001);
    app.stop_browser_preview();
    assert!(app.state.browser_play.is_none());
    let _ = std::fs::remove_file(path);
}

/// Options > Show icons and text on tabs ▸ (spec §4): Auto is icons at the default width (the names don't fit),
/// Text gives each tab a quarter of the strip, Icons uses the compact tabs again; one mode is marked.
#[test]
fn tabs_show_icons_or_names() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    let tab_w = |app: &mut App, c: &mut Canvas| {
        app.paint(c, None);
        app.hits
            .iter()
            .find(|h| h.action == Action::BrowserTab(1))
            .map(|h| h.rect.w)
            .unwrap()
    };
    let marks = |app: &App| -> Vec<Mark> {
        options_menu(&app.state)
            .into_iter()
            .find(|i| i.label == "Show icons and text on tabs")
            .unwrap()
            .children
            .iter()
            .map(|i| i.mark)
            .collect()
    };
    assert_eq!(
        marks(&app),
        [Mark::Radio(true), Mark::Radio(false), Mark::Radio(false)]
    );
    assert_eq!(
        tab_w(&mut app, &mut c),
        40.0,
        "Auto at the default width: icons"
    );
    crate::playlist::run(&mut app, Cmd::Browser(BCmd::Tabs(2)));
    assert_eq!(
        marks(&app),
        [Mark::Radio(false), Mark::Radio(false), Mark::Radio(true)]
    );
    let strip_width = crate::views::browser_w(&app.state) - 8.0 - 1.0;
    let padded_width = strip_width - 8.0;
    assert_eq!(
        tab_w(&mut app, &mut c),
        padded_width / 4.0 - 2.0,
        "Text: the tabs share the strip"
    );
    crate::playlist::run(&mut app, Cmd::Browser(BCmd::Tabs(1)));
    assert_eq!(tab_w(&mut app, &mut c), 40.0);
    crate::playlist::run(&mut app, Cmd::Browser(BCmd::Tabs(0)));
    app.state.browser_w = 700.0;
    assert!(
        tab_w(&mut app, &mut c) > 100.0,
        "Auto on a wide browser: names"
    );
}

/// Options > Auto-hide (spec §4): the browser goes once the mouse is well right of it, the workspace taking its
/// place, and comes back at the window's left edge; off, it stays.
#[test]
fn auto_hide_puts_the_browser_away_and_brings_it_back() {
    let mut app = App::new(None);
    let (bw, top) = (
        crate::views::browser_w(&app.state),
        crate::views::work_y(&app.state),
    );
    let auto = options_menu(&app.state)
        .into_iter()
        .find(|i| i.label == "Auto-hide")
        .unwrap();
    assert_eq!((auto.enabled, auto.mark), (true, Mark::Check(false)));
    app.mouse_move(bw + 200.0, top + 100.0);
    assert!(app.state.browser_shown(), "off: the browser stays");
    crate::playlist::run(&mut app, auto.cmd);
    app.state.browser_opts.insert(view::OPT_AUTOHIDE);
    assert!(
        app.state.browser_shown(),
        "it stays until the mouse leaves it"
    );
    app.mouse_move(bw + 10.0, top + 100.0);
    assert!(app.state.browser_shown(), "just past its edge: still there");
    app.mouse_move(bw + 200.0, top + 100.0);
    assert!(!app.state.browser_shown() && app.state.show_browser);
    assert_eq!(
        app.state.work_rect().x,
        0.0,
        "the workspace takes its place"
    );
    app.mouse_move(40.0, top + 100.0);
    assert!(!app.state.browser_shown(), "only the edge brings it back");
    app.mouse_move(0.0, top + 100.0);
    assert!(app.state.browser_shown());
    assert_eq!(app.state.work_rect().x, bw);
    app.state.browser_opts.remove(view::OPT_AUTOHIDE);
}

/// A temporary folder holding `files` (paths relative to it; audio files get a short WAV, others nothing).
fn folder(name: &str, files: &[&str]) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("os_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for f in files {
        let p = dir.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        if f.ends_with(".wav") {
            engine::wav::write_f32_stereo(
                &mut std::fs::File::create(&p).unwrap(),
                44100,
                &[0.0; 8],
            )
            .unwrap();
        } else {
            std::fs::write(&p, b"").unwrap();
        }
    }
    dir
}

/// Right-clicks the first row `find` accepts, as the mouse does; the menu it opens.
fn right(app: &mut App, c: &mut Canvas, find: impl Fn(&view::Row) -> bool) -> Vec<PItem> {
    app.paint(c, None);
    let i = view::rows(&app.state)
        .iter()
        .position(find)
        .expect("the row");
    let r = app
        .hits
        .iter()
        .rev()
        .find(|h| h.action == Action::BrowserRow(i))
        .expect("row on screen")
        .rect;
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    app.state.playlist.popup.take().expect("a menu").items
}

fn labels(app: &App) -> Vec<String> {
    view::rows(&app.state)
        .into_iter()
        .map(|r| r.label)
        .collect()
}

/// Favorites (spec: ui/browser.md §10): a file's and a plugin's row menu tick Favorite; the Favorites tab lists the
/// favorite plugins, then the files, and drops a row whose Favorite is unticked; folders cannot be favorites; the
/// plugin windows' and mixer slots' "Add to plugin database (flag as favorite)" star the plugin.
#[test]
fn favorites() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = folder("browser_favs", &["Kick 01.wav", "readme.txt"]);
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.state.browser_folders.push(dir.clone());
    app.state.browser_open.insert(view::disk_key(&dir));
    let fav = |items: &[PItem]| items.iter().find(|i| i.label == "Favorite").map(|i| i.mark);
    assert_eq!(
        fav(&right(&mut app, &mut c, |r| r.label == "Kick 01")),
        Some(Mark::Check(false))
    );
    app.browser_cmd(BCmd::Row(RowCmd::Favorite));
    let kick = dir.join("Kick 01.wav").to_string_lossy().into_owned();
    assert_eq!(
        app.state.browser_favs,
        [Fav {
            path: kick.clone(),
            label: "Kick 01".into()
        }]
    );
    assert_eq!(
        fav(&right(&mut app, &mut c, |r| r.label == "Kick 01")),
        Some(Mark::Check(true))
    );
    assert_eq!(
        fav(&right(&mut app, &mut c, |r| r.key == view::disk_key(&dir))),
        None,
        "a folder is no favorite"
    );
    // Haze Sampler in the Plugin database: its star.
    app.state.browser_tab = view::PLUGIN_TAB;
    app.state.browser_open.extend([
        "2:Plugin library/Generators".into(),
        "2:Plugin library/Generators/Sampler".into(),
    ]);
    assert_eq!(
        fav(&right(&mut app, &mut c, |r| r.item == Item::Generator(0))),
        Some(Mark::Check(false))
    );
    app.browser_cmd(BCmd::Row(RowCmd::Favorite));
    let uid = app.state.session.plugins.available[0].desc.uid();
    assert!(
        app.state.plugdb.prefs.is_favorite(&uid)
            && app
                .state
                .plugdb
                .lists
                .gens
                .iter()
                .any(|e| e.index == 0 && e.favorite)
    );
    // The Favorites tab: the plugin, then the file, each starred; the file row shows its info.
    app.act(Action::BrowserTab(view::FAV_TAB));
    assert_eq!(labels(&app), [crate::plugins::HAZE_SAMPLER, "Kick 01"]);
    let rows = view::rows(&app.state);
    assert!(rows.iter().all(|r| view::is_favorite(&app.state, r)));
    assert_eq!(rows[1].item, Item::Sample(kick.clone()));
    assert_eq!(
        rows[1].path.as_deref(),
        Some(dir.join("Kick 01.wav").as_path())
    );
    // A favorite dragged from the tab is the sample it stands for (as in any tab).
    app.paint(&mut c, None);
    assert!(app.hits.iter().any(|h| h.action == Action::BrowserRow(1)));
    // Unticked in the tab, the row goes.
    right(&mut app, &mut c, |r| r.label == "Kick 01");
    app.browser_cmd(BCmd::Row(RowCmd::Favorite));
    assert_eq!(labels(&app), [crate::plugins::HAZE_SAMPLER]);
    assert!(app.state.browser_favs.is_empty());
    // "Add to plugin database (flag as favorite)" of a hosted plugin toggles the same star.
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    let row = 0;
    app.state
        .session
        .plugins
        .create(row, 0)
        .expect("Haze Sampler hosted");
    assert!(
        app.browser_cmd(BCmd::Star(row))
            .is_some_and(|m| m.contains("no longer"))
    );
    assert!(!app.state.plugdb.prefs.is_favorite(&uid));
    assert_eq!(labels(&app), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Search with the folder index (spec §5, §11): files in folders nobody opened are found, flat or under their
/// folders; Expand folders lists a found folder's contents; without indexing only opened folders are searched;
/// Reread structure reads the index again; the cross clears the search.
#[test]
fn search_finds_files_in_closed_folders() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = folder(
        "browser_find",
        &[
            "A/Bzz/Qzx Kick.wav",
            "A/Bzz/notes.mid",
            "A/Bzz/notes.txt",
            "Other/Snare.wav",
        ],
    );
    let mut app = App::new(None);
    app.state.browser_folders.push(dir.clone());
    app.state.browser_search = "qzx".into();
    assert!(view::rows(&app.state).is_empty(), "no index yet");
    app.browser_index_tick();
    assert_eq!(labels(&app), ["Qzx Kick"]);
    let root = view::root_label(&app.state, &dir);
    app.browser_cmd(BCmd::Toggle(view::OPT_PARENTS));
    assert_eq!(labels(&app), [root.as_str(), "A", "Bzz", "Qzx Kick"]);
    let depths: Vec<u8> = view::rows(&app.state).iter().map(|r| r.depth).collect();
    assert_eq!(depths, [0, 1, 2, 3]);
    app.browser_cmd(BCmd::Toggle(view::OPT_PARENTS));
    // Find next selects the match; a click on it is a sample row (preview, drag).
    assert_eq!(app.browser_cmd(BCmd::Find(1)), None);
    assert_eq!(
        app.state.browser_sel.as_ref(),
        Some(&view::rows(&app.state)[0].key)
    );
    // Expand folders: the found folder with what it holds.
    app.state.browser_search = "bzz".into();
    assert_eq!(labels(&app), ["Bzz"]);
    app.browser_cmd(BCmd::Toggle(view::OPT_EXPAND));
    assert_eq!(labels(&app), ["Bzz", "notes.mid", "Qzx Kick"]);
    assert_eq!(view::rows(&app.state)[1].depth, 1);
    app.browser_cmd(BCmd::Toggle(view::OPT_EXPAND));
    // Indexing off: closed folders are not searched.
    app.state.browser_search = "qzx".into();
    app.browser_cmd(BCmd::Toggle(view::OPT_INDEX));
    assert!(view::rows(&app.state).is_empty());
    app.browser_cmd(BCmd::Toggle(view::OPT_INDEX));
    // Reread structure forgets the index; the tick reads the folders again (a file added meanwhile is found).
    std::fs::write(dir.join("Other").join("Qzx Snare.wav"), b"").unwrap();
    app.browser_cmd(BCmd::Reread);
    assert!(view::rows(&app.state).is_empty());
    app.browser_index_tick();
    assert_eq!(labels(&app), ["Qzx Kick", "Qzx Snare"]);
    // The cross right of the field clears the search.
    app.paint(&mut c, None);
    assert!(
        !app.hits
            .iter()
            .any(|h| h.action == Action::BrowserSearch && h.rect.w < 30.0),
        "the magnifier gave way"
    );
    app.act(Action::BrowserClear);
    assert!(app.state.browser_search.is_empty());
    app.paint(&mut c, None);
    assert!(!app.hits.iter().any(|h| h.action == Action::BrowserClear));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Several selected samples dropped on the playlist: a clip each, down from the track under the mouse, all one undo
/// step that takes them all back.
#[test]
fn several_samples_drop_as_one_undo_step() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = folder("browser_drop_many", &["A.wav", "B.wav", "C.wav"]);
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    app.state.browser_folders.push(dir.clone());
    app.state.browser_open.insert(view::disk_key(&dir));
    app.paint(&mut c, None);
    let grid = app.pl_grid().expect("the playlist on screen");
    let key = |app: &App, label: &str| {
        view::rows(&app.state)
            .into_iter()
            .find(|r| r.label == label)
            .expect(label)
            .key
    };
    app.state.browser_sel = Some(key(&app, "A"));
    app.state.browser_pick.more = vec![key(&app, "B"), key(&app, "C")];
    app.mouse = (grid.x + 60.0, grid.y + 30.0);
    let count = |app: &App| {
        (
            crate::edit::playlist::clips(&app.state.session).len(),
            app.state.session.project.channels.len(),
        )
    };
    let (before, steps) = (count(&app), app.state.session.history.done());
    let a = dir.join("A.wav").to_string_lossy().into_owned();
    app.browser_drop(Item::Sample(a), true);
    assert_eq!(
        count(&app),
        (before.0 + 3, before.1 + 3),
        "{:?}",
        app.state.message
    );
    assert_eq!(app.state.session.history.done(), steps + 1, "one undo step");
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    assert_eq!(count(&app), before, "undo takes all three back");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ctrl and Shift clicks select as `browser_pick::click` says and still do the row's own action: a folder opens, a
/// sample sounds.
#[test]
fn ctrl_and_shift_clicks_keep_the_rows_action() {
    let dir = folder("browser_ctrl_rows", &["Kicks/Kick.wav", "Snare.wav"]);
    let mut app = App::new(None);
    app.state.browser_folders.push(dir.clone());
    app.state.browser_open.insert(view::disk_key(&dir));
    let at = |app: &App, label: &str| {
        view::rows(&app.state)
            .iter()
            .position(|r| r.label == label)
            .expect(label)
    };
    let key = |app: &App, label: &str| view::rows(&app.state)[at(app, label)].key.clone();
    let kicks = at(&app, "Kicks");
    app.ctrl = true;
    app.browser_act(&Action::BrowserRow(kicks));
    app.ctrl = false;
    assert!(
        app.state.browser_open.contains(&key(&app, "Kicks")),
        "Ctrl opens the folder"
    );
    assert_eq!(app.state.browser_sel, Some(key(&app, "Kicks")));
    app.shift = true;
    app.browser_act(&Action::BrowserRow(at(&app, "Snare")));
    app.shift = false;
    assert!(
        app.state
            .browser_play
            .as_ref()
            .is_some_and(|p| p.path.ends_with("Snare.wav")),
        "Shift sounds the sample"
    );
    assert_eq!(app.state.browser_sel, Some(key(&app, "Snare")));
    assert!(
        app.state.browser_pick.more.contains(&key(&app, "Kicks")),
        "Shift selects from the last clicked row"
    );
    assert!(app.state.browser_pick.more.contains(&key(&app, "Kick")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Enter with the playlist's value box or the rack's fill box open goes to the box, not to the browser row under
/// the mouse (a selected MIDI file is not opened).
#[test]
fn enter_belongs_to_an_open_box() {
    use crate::keys::{Key, NamedKey};
    let dir = folder("browser_enter_box", &["song.mid"]);
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    app.state.show_browser = true;
    app.state.browser_folders.push(dir.clone());
    app.state.browser_open.insert(view::disk_key(&dir));
    let row = view::rows(&app.state)
        .into_iter()
        .find(|r| crate::browser_pick::openable(r).is_some())
        .expect("the MIDI row");
    app.state.browser_sel = Some(row.key);
    app.mouse = (10.0, crate::views::work_y(&app.state) + 40.0);
    assert!(app.over_browser());
    let enter = |app: &mut App| app.key(&Key::Named(NamedKey::Enter), false, false);
    crate::playlist::start_edit(
        &mut app.state,
        crate::playlist::EditTarget::PatternName(0),
        (300.0, 300.0),
    );
    enter(&mut app);
    assert!(
        app.state.playlist.edit.is_none(),
        "the value box took Enter"
    );
    assert!(app.state.dialogs.is_empty(), "the MIDI file was not opened");
    crate::rack::open_fill(&mut app.state, 0);
    enter(&mut app);
    assert!(app.state.rack.fill.is_none(), "the fill box took Enter");
    assert!(app.state.dialogs.is_empty(), "the MIDI file was not opened");
    // With no box open, Enter is the browser's.
    enter(&mut app);
    assert!(!app.state.dialogs.is_empty(), "the MIDI file opens");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The browser's new pages to look at: `OS_SHOT_DIR=dir cargo test -p app browser_shots` writes the window with
/// the Plugin database opened, the Favorites tab and an indexed search.
#[test]
fn browser_shots() {
    let Some(out) = std::env::var_os("OS_SHOT_DIR").map(std::path::PathBuf::from) else {
        return;
    };
    let mut c = Canvas::new(1280, 900, 1.0).expect("create test canvas");
    let dir = folder(
        "browser_shots",
        &[
            "Drums/Kicks/Big Kick.wav",
            "Drums/Kicks/Kick Tail.wav",
            "Drums/Snares/Kick Snare Combo.wav",
            "readme.txt",
        ],
    );
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.state.browser_folders.push(dir.clone());
    let mut shot = |app: &mut App, name: &str| {
        app.paint(&mut c, None);
        c.pixmap
            .save_png(out.join(format!("browser_{name}.png")))
            .unwrap();
    };
    app.state.browser_tab = view::PLUGIN_TAB;
    let root = "2:Plugin library";
    app.state.browser_open.extend([
        format!("{root}/Effects"),
        format!("{root}/Effects/Dynamics"),
        format!("{root}/{}", view::INSTALLED),
        format!("{root}/{}/Generators", view::INSTALLED),
        format!("{root}/{}/Generators/{}", view::INSTALLED, view::BUILT_IN),
    ]);
    let star = view::rows(&app.state)
        .iter()
        .position(|r| r.depth == 3)
        .unwrap();
    app.state.browser_sel = Some(view::rows(&app.state)[star].key.clone());
    app.browser_cmd(BCmd::Row(RowCmd::Favorite));
    shot(&mut app, "plugin_database");
    app.state.browser_favs.push(Fav {
        path: dir
            .join("Drums/Kicks/Big Kick.wav")
            .to_string_lossy()
            .into_owned(),
        label: "Big Kick".into(),
    });
    app.act(Action::BrowserTab(view::FAV_TAB));
    shot(&mut app, "favorites");
    app.act(Action::BrowserTab(0));
    app.state.browser_search = "kick".into();
    app.browser_cmd(BCmd::Toggle(view::OPT_PARENTS));
    app.browser_index_tick();
    shot(&mut app, "search");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The Plugin database (spec §2): Generators and Effects by category, Installed by format; the mixer effect list's
/// Plugin database entry opens its Effects, and Configure extra folders opens File ▸ Browser extra search folders.
#[test]
fn plugin_database_by_category_and_format() {
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.state.browser_tab = view::PLUGIN_TAB;
    let root = "2:Plugin library";
    app.state.browser_open.extend([
        format!("{root}/Generators"),
        format!("{root}/{}", view::INSTALLED),
        format!("{root}/{}/Generators", view::INSTALLED),
    ]);
    let rows = view::rows(&app.state);
    let at = |depth: u8| {
        rows.iter()
            .filter(|r| r.depth == depth)
            .map(|r| r.label.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(at(1), ["Generators", "Effects", view::INSTALLED]);
    assert!(at(2).starts_with(&["Sampler", "Synth"]), "{:?}", at(2));
    // The container after the categories (spec: plugins/patcher/README.md §3.3 "Shift+drop").
    assert!(rows.iter().any(|r| r.depth == 2
        && r.item == view::Item::Container
        && r.label == crate::container::CONTAINER));
    assert!(at(3).contains(&view::BUILT_IN));
    app.state.browser_open.insert(format!(
        "{root}/{}/Generators/{}",
        view::INSTALLED,
        view::BUILT_IN
    ));
    let built_in: Vec<String> = view::rows(&app.state)
        .into_iter()
        .filter(|r| r.depth == 4)
        .map(|r| r.label)
        .collect();
    assert!(
        built_in.iter().any(|l| l == crate::plugins::HAZE_SAMPLER),
        "{built_in:?}"
    );
    // An empty mixer slot's plugin palette: its Plugin library button opens the Effects section.
    app.state.browser_tab = 0;
    app.open_plugin_palette(crate::plugin_menu::Target::Fx(Some(0)), (0.0, 0.0), None);
    app.palette_act(crate::plugin_palette::PalAct::Library);
    let fx = format!("{root}/Effects");
    assert!(
        app.state.browser_tab == view::PLUGIN_TAB
            && app.state.browser_open.contains(&fx)
            && app.state.browser_sel.as_ref() == Some(&fx)
    );
    // The options menu: Expand folders and the indexing options work; tags stay greyed out.
    let opts = options_menu(&app.state);
    let on = |l: &str| opts.iter().find(|i| i.label == l).unwrap().enabled;
    assert!(
        on("Expand folders")
            && on("Enable indexing")
            && on("Re-index changed folders on startup")
            && on("Configure extra folders")
    );
    assert!(!on("Load plugin tags"));
    app.browser_cmd(BCmd::Configure);
    assert!(app.state.settings.open);
}

/// `browser.txt` (spec: ui/browser.md §9): the dragged width, never below the default; anything else is the default.
#[test]
fn kept_width() {
    assert_eq!(parse_width("width=359\n"), 359.0);
    assert_eq!(parse_width("width=120"), crate::views::BROWSER_W);
    assert_eq!(parse_width("width=wide\n"), crate::views::BROWSER_W);
    assert_eq!(parse_width(""), crate::views::BROWSER_W);
    assert_eq!(parse_width("options=top\nwidth=300\n"), 300.0);
}

/// The options are kept in `browser.txt` beside the width (spec §4): missing = the defaults, unknown names dropped.
#[test]
fn kept_options() {
    assert_eq!(
        parse_opts("width=300\n"),
        view::DEFAULT_OPTS.iter().copied().collect()
    );
    assert_eq!(
        parse_opts("options=top, expand,nonsense\n"),
        [view::OPT_EXPAND].into_iter().collect()
    );
    assert!(parse_opts("options=\n").is_empty());
    let text = with_value("width=300\noptions=top\n", "options", "expand");
    assert_eq!(text, "width=300\noptions=expand\n");
    assert_eq!(parse_width(&with_value(&text, "width", "250")), 250.0);
}

/// `browser_favorites.txt` (spec §10): path and label per line; a line without a label shows the file's name.
#[test]
fn kept_favorites() {
    let favs = vec![
        Fav {
            path: "C:\\Kits\\Kick.wav".into(),
            label: "Kick".into(),
        },
        Fav {
            path: "/x/y.fxp".into(),
            label: "y".into(),
        },
    ];
    assert_eq!(parse_favs(&favs_text(&favs)), favs);
    assert_eq!(parse_favs("C:\\Kits\\Snare.wav\n\n")[0].label, "Snare.wav");
}

#[test]
fn search_editing_navigation_selection_and_unicode() {
    use crate::keys::{Key, NamedKey};
    let mut app = App::new(None);
    app.state.browser_search_focus = true;

    // Typing ASCII, numbers, special chars, spaces, and accented Unicode characters.
    for ch in [
        "c", "a", "f", "é", " ", "1", "2", "3", "_", "k", "i", "c", "k",
    ] {
        assert!(app.browser_key(&Key::Character(ch.into()), false, false));
    }
    assert_eq!(app.state.browser_search, "café 123_kick");
    assert_eq!(app.state.browser_search_cursor, 13);

    // Home, arrow right, insert in the middle.
    assert!(app.browser_key(&Key::Named(NamedKey::Home), false, false));
    assert_eq!(app.state.browser_search_cursor, 0);
    assert!(app.browser_key(&Key::Named(NamedKey::ArrowRight), false, false));
    assert!(app.browser_key(&Key::Character("X".into()), false, false));
    assert_eq!(app.state.browser_search, "cXafé 123_kick");
    assert!(app.browser_key(&Key::Named(NamedKey::Backspace), false, false));
    assert_eq!(app.state.browser_search, "café 123_kick");

    // End, Ctrl+Left, Ctrl+Right word navigation.
    assert!(app.browser_key(&Key::Named(NamedKey::End), false, false));
    assert_eq!(app.state.browser_search_cursor, 13);
    assert!(app.browser_key(&Key::Named(NamedKey::ArrowLeft), true, false));
    assert_eq!(app.state.browser_search_cursor, 5);
    assert!(app.browser_key(&Key::Named(NamedKey::ArrowRight), true, false));
    assert_eq!(app.state.browser_search_cursor, 13);

    // Ctrl+Backspace deletes previous word, Ctrl+Delete deletes next word.
    assert!(app.browser_key(&Key::Named(NamedKey::Backspace), true, false));
    assert_eq!(app.state.browser_search, "café ");
    assert!(app.browser_key(&Key::Named(NamedKey::Home), false, false));
    assert!(app.browser_key(&Key::Named(NamedKey::Delete), true, false));
    assert_eq!(app.state.browser_search, "");
}

#[test]
fn search_editing_selection_clipboard_and_focus_priority() {
    use crate::keys::{Key, NamedKey};
    let mut app = App::new(None);
    app.state.browser_search_focus = true;
    app.state.browser_search = "alpha beta".into();
    app.state.browser_search_cursor = 10;

    // Shift+Ctrl+Left selects "beta", Ctrl+C copies it, typing replaces it.
    app.shift = true;
    assert!(app.browser_key(&Key::Named(NamedKey::ArrowLeft), true, false));
    app.shift = false;
    assert_eq!(
        search_selection(
            &app.state.browser_search,
            app.state.browser_search_cursor,
            app.state.browser_search_anchor
        ),
        Some((6, 10))
    );
    assert!(app.browser_key(&Key::Character("c".into()), true, false));
    assert_eq!(crate::text_clipboard::get().as_deref(), Some("beta"));
    assert!(app.browser_key(&Key::Character("g".into()), false, false));
    assert_eq!(app.state.browser_search, "alpha g");

    // Ctrl+A selects all, Ctrl+X cuts it, Ctrl+V pastes it back.
    assert!(app.browser_key(&Key::Character("a".into()), true, false));
    assert_eq!(
        search_selection(
            &app.state.browser_search,
            app.state.browser_search_cursor,
            app.state.browser_search_anchor
        ),
        Some((0, 7))
    );
    assert!(app.browser_key(&Key::Character("x".into()), true, false));
    assert_eq!(app.state.browser_search, "");
    assert_eq!(crate::text_clipboard::get().as_deref(), Some("alpha g"));
    assert!(app.browser_key(&Key::Character("v".into()), true, false));
    assert_eq!(app.state.browser_search, "alpha g");

    // Shift+Home / Shift+End selection.
    app.shift = true;
    assert!(app.browser_key(&Key::Named(NamedKey::Home), false, false));
    assert_eq!(
        search_selection(
            &app.state.browser_search,
            app.state.browser_search_cursor,
            app.state.browser_search_anchor
        ),
        Some((0, 7))
    );
    app.shift = false;
    assert!(app.browser_key(&Key::Named(NamedKey::Delete), false, false));
    assert_eq!(app.state.browser_search, "");

    // Unfocused: editing keys are not consumed so global shortcuts resume.
    app.state.browser_search_focus = false;
    assert!(!app.browser_key(&Key::Character("a".into()), true, false));
    assert!(!app.browser_key(&Key::Character("c".into()), true, false));
    assert!(!app.browser_key(&Key::Named(NamedKey::Backspace), false, false));
}

#[test]
fn search_hit_testing_and_word_bounds() {
    let mut app = App::new(None);
    app.state.browser_search = "kick_01 snare".into();
    app.state
        .browser_search_view
        .rect
        .set(Some(Rect::new(15.0, 20.0, 120.0, 20.0)));
    app.state.browser_search_view.scroll.set(0.0);
    // 13 chars -> 14 offsets, 10px each.
    *app.state.browser_search_view.xs.borrow_mut() = (0..=13).map(|i| i as f32 * 10.0).collect();
    assert_eq!(search_hit_char(&app.state, 15.0), 0);
    assert_eq!(search_hit_char(&app.state, 36.0), 2);
    assert_eq!(search_hit_char(&app.state, 200.0), 13);
    assert_eq!(word_bounds(&app.state.browser_search, 2), (0, 7));
    assert_eq!(word_bounds(&app.state.browser_search, 9), (8, 13));
}

#[test]
fn playlist_drop_preview_reflects_real_duration_and_snapping() {
    let app = App::new(None);
    let grid = Rect::new(100.0, 50.0, 900.0, 400.0);
    let g = pl::PGeom::new(&app.state, grid);
    let ppq = u32::from(app.state.session.project.ppq.max(1));
    // A multi-bar sample (4 bars at current zoom) renders at its exact clip width, not clipped to 160 px.
    let four_bars = ppq * 4 * 4;
    let four_bar_r =
        playlist_drop_rect_geom(&g, grid, 1, 0, Some(four_bars)).expect("4-bar preview");
    let expected_w = (g.x64(f64::from(four_bars)) as f32 - g.x64(0.0) as f32).min(grid.w);
    assert!((four_bar_r.w - expected_w).abs() < 0.01 && four_bar_r.w > DROP_PREVIEW_MAX_W);
    // Unknown length before async decode uses the placeholder width.
    let ext_r = playlist_drop_rect_geom(&g, grid, 1, 0, None).expect("external preview");
    assert_eq!(ext_r.w, DROP_PREVIEW_MAX_W);
    // Very short one-shot still respects DROP_PREVIEW_MIN_W.
    let short_r = playlist_drop_rect_geom(&g, grid, 1, 0, Some(1)).expect("short preview");
    assert!(short_r.w >= DROP_PREVIEW_MIN_W && short_r.w <= DROP_PREVIEW_MAX_W);
}
