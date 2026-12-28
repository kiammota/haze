// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Tiny windows (e.g. while restoring after Alt+Tab) must not panic in any view.
#[test]
fn tiny_windows_do_not_panic() {
    for (w, h) in [(1, 1), (120, 28), (400, 120), (800, 300), (1920, 140)] {
        let mut c = Canvas::new(w, h, 1.0).expect("create test canvas");
        for z in [vec![Win::Mixer, Win::ChannelRack], vec![Win::Playlist], vec![Win::PianoRoll, Win::Plugin]] {
            let mut app = App::new(None);
            app.state.z = z;
            frame(&mut app, &mut c, None);
            app.mouse_move(w as f32 / 2.0, h as f32 / 2.0);
            app.wheel(0.0, -1.0, false, false);
            frame(&mut app, &mut c, None);
        }
    }
}

/// The grid / event panel splitter (spec: ui/event-panel-splitter.md): drag with the minimums and collapsing,
/// double click to hide and bring back the panel, the vertical resize cursor.
#[test]
fn event_panel_splitter() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    frame(&mut app, &mut c, None);
    let band = hit_rect(&app, &Action::PianoSplitter);
    let (grid, panel) = (app.piano_grid.unwrap(), app.piano_panel.unwrap());
    assert_eq!((panel.h, band.y), (177.0, panel.y - 8.0), "the default layout");
    let h = panel.bottom() - grid.y - 8.0;
    app.mouse_move(band.cx(), band.y + 3.0);
    frame(&mut app, &mut c, None);
    assert_eq!(app.cursor(), Cursor::NsResize);

    // Dragging up 100 px gives the panel 100 px more, keeping the grab offset.
    app.mouse_down();
    app.mouse_move(band.cx(), band.y - 97.0);
    app.mouse_up();
    frame(&mut app, &mut c, None);
    assert_eq!(app.piano_panel.unwrap().h, 277.0);
    assert_eq!(app.piano_grid.unwrap().h + app.piano_panel.unwrap().h, h);
    // Down to 30 px of panel: held at 45; past half of that, collapsed.
    let drag_to = |app: &mut App, c: &mut Canvas, panel_h: f32| {
        let b = hit_rect(app, &Action::PianoSplitter);
        app.state.piano.split_click = None;
        app.mouse_move(b.cx(), b.y + 3.0);
        app.mouse_down();
        app.mouse_move(b.cx(), panel.bottom() - panel_h - 8.0 + 3.0);
        app.mouse_up();
        frame(app, c, None);
        app.piano_panel.unwrap().h
    };
    assert_eq!(drag_to(&mut app, &mut c, 30.0), 45.0);
    assert_eq!(drag_to(&mut app, &mut c, 20.0), 0.0);
    assert!(app.state.piano.split.panel_collapsed());
    assert_eq!(hit_rect(&app, &Action::PianoSplitter).bottom(), panel.bottom(), "the band at the bottom");
    // Open again at 200 px, then a double click collapses it and another brings back 200 px.
    assert_eq!(drag_to(&mut app, &mut c, 200.0), 200.0);
    let b = hit_rect(&app, &Action::PianoSplitter);
    app.state.piano.split_click = None;
    app.mouse_move(b.cx(), b.y + 3.0);
    for _ in 0..2 {
        app.mouse_down();
        app.mouse_up();
    }
    frame(&mut app, &mut c, None);
    assert_eq!(app.piano_panel.unwrap().h, 0.0);
    let b = hit_rect(&app, &Action::PianoSplitter);
    app.mouse_move(b.cx(), b.y + 3.0);
    for _ in 0..2 {
        app.mouse_down();
        app.mouse_up();
    }
    frame(&mut app, &mut c, None);
    assert_eq!(app.piano_panel.unwrap().h, 200.0);
    // Up to under the ruler: the grid collapses and the panel takes the whole height.
    assert_eq!(drag_to(&mut app, &mut c, h - 10.0), h);
    assert_eq!(app.piano_grid.unwrap().h, 0.0);
}

/// The browser's title-bar arrows (spec: ui/browser.md Â§4, "Title-bar icons"): Reread keeps open nodes,
/// Collapse closes them.
#[test]
fn browser_title_icons() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.browser_tab = 2;
    app.state.browser_open.insert("2:Plugin library/Effects".into());
    frame(&mut app, &mut c, None);
    let hint =
        |app: &App, a: Action| app.hits.iter().rev().find(|h| h.action == a).map(|h| h.hint.to_string()).unwrap();
    assert_eq!(hint(&app, Action::BrowserReread), "Reread structure (Ctrl+R)");
    assert_eq!(hint(&app, Action::BrowserCollapse), "Collapse structure (Ctrl+Up)");
    let r = hit_rect(&app, &Action::BrowserReread);
    click(&mut app, &mut c, r);
    assert!(app.state.browser_open.contains("2:Plugin library/Effects"), "Reread keeps open nodes");
    let r = hit_rect(&app, &Action::BrowserCollapse);
    click(&mut app, &mut c, r);
    assert!(!app.state.browser_open.iter().any(|k| k.starts_with("2:")), "Collapse closes the tab's nodes");
}

/// VIEW > Close all windows / unfocused / plugin windows and F12, Ctrl+F12, Alt+F12 (spec: ui/close-windows.md):
/// the browser stays (and the Tempo tapper for Alt+F12); the focused window is the one in front, none after a
/// click on the empty workspace.
#[test]
fn close_all_windows() {
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    let all = vec![Win::Playlist, Win::Mixer, Win::Plugin, Win::ChannelRack, Win::Perf, Win::Tapper, Win::PianoRoll];
    let f12 = Key::Named(NamedKey::F12);
    let view = |label: &str| {
        (0..60).find(|&i| views::menus::item_at(views::menus::VIEW, i).is_some_and(|it| it.label == label)).unwrap()
    };
    for label in ["Close all windows", "Close all plugin windows", "Close all unfocused windows"] {
        let it = views::menus::item_at(views::menus::VIEW, view(label)).unwrap();
        assert!(views::menus::works(views::menus::VIEW, it), "{label} is not greyed out");
    }

    // F12 and the menu entry: everything but the browser.
    app.state.z = all.clone();
    app.key(&f12, false, false);
    assert!(app.state.z.is_empty());
    assert!(app.state.show_browser);
    app.state.z = all.clone();
    app.menu_item(views::menus::VIEW, view("Close all windows"));
    assert!(app.state.z.is_empty());

    // Alt+F12: only the channel settings window (and hosted plugin windows).
    app.state.z = all.clone();
    app.key(&f12, false, true);
    assert_eq!(
        app.state.z,
        vec![Win::Playlist, Win::Mixer, Win::ChannelRack, Win::Perf, Win::Tapper, Win::PianoRoll],
        "the Tempo tapper stays too"
    );
    app.state.z = all.clone();
    app.menu_item(views::menus::VIEW, view("Close all plugin windows"));
    assert!(!app.state.shown(Win::Plugin) && app.state.z.len() == all.len() - 1);

    // Ctrl+F12: all but the one in front (the last clicked).
    app.state.z = all.clone();
    app.state.raise(Win::Mixer);
    app.key(&f12, true, false);
    assert_eq!(app.state.z, vec![Win::Mixer]);
    app.state.z = all.clone();
    app.menu_item(views::menus::VIEW, view("Close all unfocused windows"));
    assert_eq!(app.state.z, vec![Win::PianoRoll]);
    // A click on the empty workspace leaves no window focused: Ctrl+F12 closes them all.
    app.state.z = vec![Win::ChannelRack];
    frame(&mut app, &mut c, None);
    let work = app.state.work_rect();
    app.mouse_move(work.right() - 20.0, work.bottom() - 20.0);
    app.mouse_down();
    app.mouse_up();
    assert!(app.state.no_focus);
    app.key(&f12, true, false);
    assert!(app.state.z.is_empty());
    // Opening or clicking a window focuses it again.
    app.state.raise(Win::Playlist);
    app.state.raise(Win::Mixer);
    assert!(!app.state.no_focus);
    app.key(&f12, true, false);
    assert_eq!(app.state.z, vec![Win::Mixer]);
    // Shift+F12 (Align all channel editors) is not available yet: nothing closes.
    app.shift = true;
    app.key(&f12, false, false);
    app.shift = false;
    assert_eq!(app.state.z, vec![Win::Mixer]);
}

/// The menu bar's ways into the browser (spec: ui/browser-commands.md): VIEW's Browser entries show the browser on
/// the Current project tab with only their section open, and selected; Plugin database (ADD > Browse plugin
/// database, Shift+F8) shows that tab as it was left; Browser find (Ctrl+F) focuses the search field as a click
/// does. Text fields keep their keys.
#[test]
fn browser_commands_jump_into_the_browser() {
    use crate::views::browser::{project_root, rows, section_key, PLUGIN_TAB, PROJECT_TAB};
    use views::menus::{item_at, works, MENUS, PLUGINS_MENU, VIEW};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let index = |m: usize, label: &str| {
        MENUS[m].cols.iter().flat_map(|(_, items)| items.iter()).position(|it| it.label == label).unwrap()
    };
    let (gens, pats, fx) =
        (section_key("Generators").unwrap(), section_key("Patterns").unwrap(), section_key("Effects").unwrap());
    let s = &mut app.state;
    s.show_browser = false;
    s.browser_tab = 0;
    s.browser_search = "kick".into();
    s.browser_open.insert(gens.clone());
    s.browser_open.remove(&project_root());
    app.menu_item(VIEW, index(VIEW, "Patterns"));
    let s = &app.state;
    assert!(s.show_browser && s.browser_tab == PROJECT_TAB && s.browser_search.is_empty());
    assert_eq!(s.browser_sel.as_ref(), Some(&pats));
    assert!(
        s.browser_open.contains(&project_root()) && s.browser_open.contains(&pats) && !s.browser_open.contains(&gens)
    );
    app.menu_item(VIEW, index(VIEW, "Effects in use"));
    let open: Vec<(String, Option<bool>)> =
        rows(&app.state).into_iter().filter(|r| r.depth == 1).map(|r| (r.label, r.open)).collect();
    assert_eq!(
        open,
        [
            ("History".into(), Some(false)),
            ("Patterns".into(), Some(false)),
            ("Effects".into(), Some(true)),
            ("Generators".into(), Some(false)),
            ("Remote control".into(), Some(false)),
            ("Samples".into(), Some(false))
        ]
    );
    assert_eq!(app.state.browser_sel.as_ref(), Some(&fx));
    app.menu_item(VIEW, index(VIEW, "Instruments in use"));
    assert_eq!(app.state.browser_sel.as_ref(), Some(&gens));
    // The Plugin database tab as it was left.
    let db_fx = format!("{PLUGIN_TAB}:Plugin library/Effects");
    app.state.browser_open.insert(db_fx.clone());
    app.state.show_browser = false;
    app.menu_item(VIEW, index(VIEW, "Plugin library"));
    let s = &app.state;
    assert!(
        s.show_browser
            && s.browser_tab == PLUGIN_TAB
            && s.browser_open.contains(&db_fx)
            && s.browser_open.contains(&gens)
    );
    app.state.browser_tab = 0;
    app.menu_item(PLUGINS_MENU, index(PLUGINS_MENU, "Browse plugin library"));
    assert_eq!(app.state.browser_tab, PLUGIN_TAB);
    // Shift+F8 (not the plugin menu F8 opens), but not while the search field has the keyboard.
    app.state.browser_tab = 0;
    app.shift = true;
    app.key(&Key::Named(NamedKey::F8), false, false);
    assert!(app.state.browser_tab == PLUGIN_TAB && app.state.playlist.popup.is_none());
    app.state.browser_tab = 0;
    app.state.browser_search_focus = true;
    app.key(&Key::Named(NamedKey::F8), false, false);
    assert_eq!(app.state.browser_tab, 0);
    app.shift = false;
    app.state.browser_search_focus = false;
    // Browser find, clicked in the dropdown with the browser hidden: typing then searches.
    app.state.show_browser = false;
    frame(&mut app, &mut c, None);
    let view = hit_rect(&app, &Action::Menu(VIEW));
    click(&mut app, &mut c, view);
    let find = hit_rect(&app, &Action::MenuItem(VIEW, index(VIEW, "Browser find...")));
    click(&mut app, &mut c, find);
    assert!(app.state.show_browser && app.state.browser_search_focus && app.state.menu_open.is_none());
    app.key(&Key::Character("k".into()), false, false);
    assert_eq!(app.state.browser_search, "k");
    // Ctrl+F does the same; a name box keeps the keys.
    app.key(&Key::Named(NamedKey::Escape), false, false);
    app.state.show_browser = false;
    app.key(&Key::Character("f".into()), true, false);
    assert!(app.state.show_browser && app.state.browser_search_focus);
    app.state.browser_search_focus = false;
    crate::patterns::run(&mut app.state, crate::patterns::Cmd::Rename, (0.0, 0.0));
    app.key(&Key::Character("f".into()), true, false);
    assert!(!app.state.browser_search_focus);
    // Undo history works: the tree lists History.
    assert!(works(VIEW, item_at(VIEW, index(VIEW, "Undo history")).unwrap()));
    // PLUGINS > Browse all installed plugins: the Plugin database's Installed opened and selected; Browse presets:
    // the All tab's Plugin presets.
    app.state.show_browser = false;
    app.menu_item(PLUGINS_MENU, index(PLUGINS_MENU, "Browse all installed plugins"));
    let installed = format!("{PLUGIN_TAB}:Plugin library/Installed");
    let s = &app.state;
    assert!(
        s.show_browser
            && s.browser_tab == PLUGIN_TAB
            && s.browser_open.contains(&installed)
            && s.browser_sel.as_ref() == Some(&installed)
    );
    app.menu_item(PLUGINS_MENU, index(PLUGINS_MENU, "Browse presets"));
    let presets = crate::views::browser::presets_key();
    let s = &app.state;
    assert!(s.browser_tab == 0 && s.browser_open.contains(&presets) && s.browser_sel.as_ref() == Some(&presets));
}

/// Toolbar utility and window buttons (spec: ui/toolbar-buttons.md Â§2): "left / right" hints with the key; Undo,
/// Save as..., About on Help's right click, Save new version on Save's; the playlist and piano roll shown maximized
/// and the plugin picker on a right click, which acts on the release over the same button.
#[test]
fn toolbar_buttons_left_and_right() {
    fn right(app: &mut App, c: &mut Canvas, r: Rect, release: (f32, f32)) {
        app.mouse_move(r.cx(), r.cy());
        app.mouse_down_right();
        app.mouse_move(release.0, release.1);
        app.mouse_up();
        frame(app, c, None);
    }
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    frame(&mut app, &mut c, None);
    let hint =
        |app: &App, a: &Action| app.hits.iter().rev().find(|h| &h.action == a).map(|h| h.hint.to_string()).unwrap();
    for (a, h) in [
        (Action::Util(Util::Undo), "Undo / Undo history (Ctrl+Z)"),
        (Action::Util(Util::Help), "Help index / About..."),
        (Action::Util(Util::Save), "Save as... / Save new version (Shift+Ctrl+S)"),
        (Action::MenuItem(0, views::menus::FILE_EXPORT), "Export audio... (Ctrl+R)"),
        (Action::MenuItem(views::menus::PROJECT_MENU, views::menus::PROJECT_INFO), "Project info (F11)"),
        (Action::ToggleWin(Win::Playlist), "Arranger / Maximize arranger (F5)"),
        (Action::ToggleWin(Win::PianoRoll), "Piano roll / Maximize Piano roll (F7)"),
        (Action::ToggleWin(Win::Browser), "Browser / Plugin palette (Alt+F8)"),
        (Action::PickerOpen, "Plugin palette (F8)"),
        (Action::ProjectPicker, "Clip palette / Plugin palette (Ctrl+F8)"),
        (Action::ToggleWin(Win::Touch), "Touch controller (Alt+F7)"),
    ] {
        assert_eq!(hint(&app, &a), h);
    }
    assert_eq!(hint(&app, &Action::Util(Util::AudioEditor)), "Open audio editor / New audio editor");
    // Hidden until it has a shop icon of its own.
    assert!(!app.hits.iter().any(|h| h.action == Action::Placeholder("Plugin repository")));
    // Help: the left click opens the help index; the right click is About, on the release over the button only.
    let help = hit_rect(&app, &Action::Util(Util::Help));
    click(&mut app, &mut c, help);
    assert_eq!(app.state.message, Some(format!("Opening {}", crate::help_links::HELP_INDEX_URL)));
    assert!(app.state.dialogs.is_empty());
    right(&mut app, &mut c, help, (help.cx() + 40.0, help.cy()));
    assert!(!app.state.settings.open);
    right(&mut app, &mut c, help, (help.cx(), help.cy()));
    assert_eq!((app.state.settings.open, app.state.settings.tab), (true, views::settings::ABOUT));
    app.state.settings.open = false;
    frame(&mut app, &mut c, None);
    // Undo: EDIT > Undo; its right click does nothing yet.
    let undo = hit_rect(&app, &Action::Util(Util::Undo));
    app.state.message = None;
    right(&mut app, &mut c, undo, (undo.cx(), undo.cy()));
    assert!(app.state.message.is_none() && app.state.playlist.popup.is_none());
    click(&mut app, &mut c, undo);
    assert_eq!(app.state.message.as_deref(), Some("Nothing to undo"));
    // Save: Save as... (the save dialog even with a file), Save new version on the right.
    let path = std::env::temp_dir().join(format!("os_toolbar_save_{}_song.lemon", std::process::id()));
    let next = path.with_file_name(format!("os_toolbar_save_{}_song_2.hz", std::process::id()));
    let _ = std::fs::remove_file(&next);
    app.save_to(path.clone());
    let save = hit_rect(&app, &Action::Util(Util::Save));
    let saves = crate::dialog::fake::shown().1;
    crate::dialog::fake::answer(None);
    click(&mut app, &mut c, save);
    assert_eq!(crate::dialog::fake::shown().1, saves + 1);
    assert!(!next.exists());
    right(&mut app, &mut c, save, (save.cx(), save.cy()));
    assert!(next.exists(), "{:?}", app.state.message);
    let _ = (std::fs::remove_file(&path), std::fs::remove_file(&next));
    // Playlist and piano roll: shown maximized and in front; a second right click leaves them maximized.
    for w in [Win::Playlist, Win::PianoRoll] {
        app.state.hide(w);
        let slot = w.slot().unwrap();
        app.state.wins[slot].maxed = false;
        frame(&mut app, &mut c, None);
        let b = hit_rect(&app, &Action::ToggleWin(w));
        for _ in 0..2 {
            right(&mut app, &mut c, b, (b.cx(), b.cy()));
            assert!(
                app.state.shown(w) && app.state.in_front(w) && app.state.wins[slot].maxed && !app.state.wins[slot].mini,
                "{w:?}"
            );
        }
    }
    // Browser: the plugin picker, the browser itself left as it is.
    let shown = app.state.show_browser;
    let b = hit_rect(&app, &Action::ToggleWin(Win::Browser));
    right(&mut app, &mut c, b, (b.cx(), b.cy()));
    assert!(crate::plugin_palette::is_open(&app.state) && app.state.show_browser == shown);
}

/// Every drop-down entry fits its row in this font: the label is not clipped and stops before its shortcut or its
/// â–¸ (the columns are FL's widths, widened where an entry needs it; macOS test of #61: TOOLS > Change declicking
/// for selected channels to â–¸ was cut at "channels t").
#[test]
fn menu_entries_fit_their_columns() {
    use views::menus::{label_now, shortcut_now, Kind, MENUS};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.rack.sel = [0, 1].into();
    let f = ui::Font::new(14);
    for (menu, m) in MENUS.iter().enumerate() {
        app.state.menu_open = Some(menu);
        frame(&mut app, &mut c, None);
        for it in m.cols.iter().flat_map(|(_, items)| items.iter()).filter(|it| matches!(it.kind, Kind::Item)) {
            let Some(h) =
                app.hits.iter().rev().find(|h| h.hint == it.label || h.action == Action::Placeholder(it.label))
            else {
                continue;
            };
            let label = c.text_width(f, &label_now(&app.state, menu, it));
            let key = if it.shortcut.is_empty() { 0.0 } else { c.text_width(f.italic(), shortcut_now(it)) + 4.0 };
            let end = h.rect.right() - if it.sub { 13.0 } else { 8.0 } - key;
            assert!(
                h.rect.x + 20.0 + label <= end,
                "{}: {:?} ends at {} past {end}",
                m.title,
                it.label,
                h.rect.x + 20.0 + label
            );
        }
    }
}

/// The settings window moves by its title bar (issue #481), so what is behind it can be seen while a theme is
/// tried: the close button and the tabs still take their clicks, and dragged far off, a piece of its title bar stays
/// on the screen.
#[test]
fn the_settings_window_moves_by_its_title_bar() {
    use views::settings::SAct;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.settings.open = true;
    frame(&mut app, &mut c, None);
    let r0 = views::settings::rect(&app.state);
    let drag = |app: &mut App, c: &mut Canvas, from: (f32, f32), to: (f32, f32)| {
        app.mouse_move(from.0, from.1);
        app.mouse_down();
        app.mouse_move(to.0, to.1);
        app.mouse_up();
        frame(app, c, None);
    };
    let grip = (r0.x + 80.0, r0.y + 16.0);
    assert_eq!(app.top_hit(grip.0, grip.1).map(|h| &h.action), Some(&Action::Settings(SAct::Caption)));
    drag(&mut app, &mut c, grip, (grip.0 - 500.0, grip.1 + 100.0));
    let r = views::settings::rect(&app.state);
    assert_eq!((r.x, r.y), (r0.x - 500.0, r0.y + 100.0), "the window followed the title bar");
    for a in [Action::Settings(SAct::Close), Action::Settings(SAct::Tab(views::settings::THEME))] {
        let h = hit_rect(&app, &a);
        assert!(r.contains(h.cx(), h.cy()), "{a:?} moved with the window");
        assert_eq!(app.top_hit(h.cx(), h.cy()).map(|h| &h.action), Some(&a));
    }
    // Dragged far off to the top-left: its title bar's top stays on the screen with a piece of it to take hold of.
    drag(&mut app, &mut c, (r.x + 80.0, r.y + 16.0), (-5000.0, -5000.0));
    let r = views::settings::rect(&app.state);
    assert_eq!((r.right(), r.y), (120.0, 0.0));
}

/// The Toolbars menu (spec: ui/toolbar-menu.md Â§8): on the hint panel, on bare toolbar background and as VIEW >
/// Toolbars â–¸; Separators (on), Flat buttons, Hint bar (off) and Hide (Ctrl+F11) work, the rest stays greyed with
/// our layout checked. Separators off: no lines, row 1 one pixel down and row 2 one up, also after a partial
/// repaint. Flat: no face on an unlit button. Hint bar: the floating panel, repainted with the hint panel. Hide:
/// no toolbar, the browser, workspace and floating windows up by its height; Ctrl+F11 brings them back.
#[test]
fn toolbars_menu() {
    use crate::playlist::Mark;
    use crate::views::toolbar::{band, hint_bar_rect, Opts};
    use views::menus::{item_at, submenu, toolbar_items, works, MENUS, VIEW};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    frame(&mut app, &mut c, None);
    assert_eq!(
        app.state.toolbar,
        Opts { separators: true, flat: false, hint_bar: false, hidden: false, chords: false }
    );
    // The menu, from the hint panel and from bare background.
    let open = |app: &mut App, c: &mut Canvas, (x, y): (f32, f32)| {
        app.mouse_move(x, y);
        app.mouse_down_right();
        app.mouse_up();
        frame(app, c, None);
        app.state.playlist.popup.clone().expect("the Toolbars menu")
    };
    let bare = (1490.0, 20.0);
    assert_eq!(app.top_hit(bare.0, bare.1).map(|h| h.action.clone()), Some(Action::DragWindow));
    for at in [(200.0, 20.0), bare] {
        let p = open(&mut app, &mut c, at);
        assert_eq!(p.items, toolbar_items(&app.state));
        app.key(&Key::Named(NamedKey::Escape), false, false);
    }
    let items = toolbar_items(&app.state);
    let row = |label: &str| items.iter().find(|i| i.label == label).unwrap_or_else(|| panic!("{label}"));
    for (label, enabled, mark) in [
        ("Edit", true, Mark::Check(false)),
        ("Separators", true, Mark::Check(true)),
        ("Flat buttons", true, Mark::Check(false)),
        ("Show detected MIDI chords near the status bar", true, Mark::Check(false)),
        ("Status bar", true, Mark::Check(false)),
        ("Hide", true, Mark::Check(false)),
    ] {
        assert_eq!((row(label).enabled, row(label).mark), (enabled, mark), "{label}");
    }
    assert_eq!(row("Hide").key, "Ctrl+F11");
    // The factory presets (no user ones here), the classic layout's checked.
    let presets: Vec<_> = items.iter().skip_while(|i| i.label != "Presets").skip(1).collect();
    assert!(presets.len() == crate::toolbar::PRESETS.len() && presets.iter().all(|i| i.enabled));
    assert_eq!(
        presets.iter().filter(|i| i.mark == Mark::Radio(true)).map(|i| i.label.as_ref()).collect::<Vec<&str>>(),
        ["Classic"]
    );
    // VIEW > Toolbars â–¸ is the same menu.
    let entry =
        MENUS[VIEW].cols.iter().flat_map(|(_, items)| items.iter()).position(|it| it.label == "Toolbars").unwrap();
    assert!(works(VIEW, item_at(VIEW, entry).unwrap()));
    assert_eq!(submenu(VIEW, "Toolbars").unwrap()(&app.state), items);
    let pick = |app: &mut App, c: &mut Canvas, label: &str| {
        let p = open(app, c, (200.0, 20.0));
        let i = p.items.iter().position(|it| it.label == label).unwrap();
        let r = hit_rect(app, &Action::PlPopup(i));
        click(app, c, r);
        app.mouse_move(1300.0, 600.0);
        frame(app, c, None);
    };
    let px = |c: &Canvas, x: u32, y: u32| c.pixmap.pixel(x, y).unwrap();
    // Toolbar panel contents are measured in home coordinates, but the active preset can move each panel.
    // Sample pixels through the same home-to-current transform used by painting and hit testing.
    // Pass the state explicitly so these helpers do not keep an immutable borrow of `app`
    // alive across menu actions and repaint operations that need `&mut app`.
    let band_point = |state: &State, x: f32, y: f32| {
        let r = views::band_rect(state, Rect::new(x, y, 1.0, 1.0));
        (r.x.round() as u32, r.y.round() as u32)
    };
    let column = |state: &State, c: &Canvas, home_x: f32| {
        let (x, y) = band_point(state, home_x, 0.0);
        (0..83).map(|dy| px(c, x, y + dy)).collect::<Vec<_>>()
    };
    // The Recording panel can move with the selected toolbar preset; sample the same home-coordinate buttons.
    let (metro_x, metro_y) = band_point(&app.state, 582.0, 20.0);
    let (adjacent_x, adjacent_y) = band_point(&app.state, 611.0, 20.0);
    // Separators off: the lines go, row 1 moves down a pixel, row 2 up one.
    let (r1, r2) = (column(&app.state, &c, 595.0), column(&app.state, &c, 990.0));
    // The separator is only 1â€“2 band px wide. Compare a small area around its transformed edge so
    // fractional toolbar scaling and rasterization at the edge cannot make the pixel sample miss it.
    let separator_area = |c: &Canvas, x: u32, y: u32| {
        (0..5).flat_map(|dx| (0..40).map(move |dy| px(c, x + dx, y + dy))).collect::<Vec<_>>()
    };
    let (line_x, line_y) = band_point(&app.state, 379.0, 2.0);
    let line = separator_area(&c, line_x.saturating_sub(2), line_y);
    pick(&mut app, &mut c, "Separators");
    assert!(!app.state.toolbar.separators);
    assert_ne!(separator_area(&c, line_x.saturating_sub(2), line_y), line);
    let (s1, s2) = (column(&app.state, &c, 595.0), column(&app.state, &c, 990.0));
    // Row 41 (the old line) holds row 2's top pixel: the rows close over it.
    assert_eq!(s1[1..=40], r1[0..=39]);
    assert_eq!(s2[41..80], r2[42..81]);
    // A partial repaint of the toolbar repaints it whole, so the pixels move once.
    app.damage = Damage::None;
    app.damage_band(CPU_RECT);
    let (d, b) = (app.take_damage(), band(&app.state, 1920.0));
    assert!(
        matches!(&d, Some(Some(v)) if v.iter().any(|r| r.contains(b.x, b.y) && r.contains(b.right() - 1.0, b.bottom() - 1.0))),
        "{d:?}"
    );
    frame_damage(&mut app, &mut c, d);
    assert_eq!((column(&app.state, &c, 595.0), column(&app.state, &c, 990.0)), (s1, s2));
    pick(&mut app, &mut c, "Separators");
    assert!(app.state.toolbar.separators && column(&app.state, &c, 595.0) == r1);
    // Flat buttons: an unlit button is just its icon on the toolbar background.
    assert_ne!(px(&c, metro_x, metro_y), px(&c, adjacent_x, adjacent_y));
    pick(&mut app, &mut c, "Flat buttons");
    assert!(app.state.toolbar.flat);
    assert_eq!(px(&c, metro_x, metro_y), px(&c, adjacent_x, adjacent_y));
    pick(&mut app, &mut c, "Flat buttons");
    // Hint bar: the floating panel at the bottom-left, over the windows; it repaints with the hint panel.
    pick(&mut app, &mut c, "Status bar");
    let hb = hint_bar_rect(&app.state);
    assert_eq!(hb, Rect::new(0.0, 1080.0 - 84.0, 400.0, 82.0));
    assert_eq!(app.top_hit(hb.cx(), hb.cy()).map(|h| h.action.clone()), Some(Action::Swallow));
    let p = px(&c, 2, hb.y as u32 + 2);
    assert!(p.red() < 0x20 && p.green() < 0x20 && p.blue() < 0x20, "{p:?}");
    app.damage = Damage::None;
    app.damage_band(HINT_RECT);
    assert!(
        matches!(app.take_damage(), Some(Some(v)) if v.iter().any(|r| r.contains(hb.x, hb.y) && r.contains(hb.right() - 1.0, hb.bottom() - 1.0)))
    );
    pick(&mut app, &mut c, "Status bar");
    assert!(!app.state.toolbar.hint_bar);
    // Hide (Ctrl+F11): no toolbar; the browser and the workspace from the top, the floating playlist up with them.
    app.state.show_browser = true;
    app.state.wins[0].maxed = false;
    app.state.wins[0].rect = Rect::new(400.0, 200.0, 900.0, 500.0);
    app.state.raise(Win::Playlist);
    frame(&mut app, &mut c, None);
    let tab = hit_rect(&app, &Action::BrowserTab(1));
    app.key(&Key::Named(NamedKey::F11), true, false);
    frame(&mut app, &mut c, None);
    assert!(app.state.toolbar.hidden && !app.state.settings.open);
    assert_eq!(app.state.work_rect().y, 0.0);
    assert!(!app.hits.iter().any(|h| h.action == Action::Clock || h.action == Action::DragWindow));
    assert_eq!(hit_rect(&app, &Action::BrowserTab(1)).y, tab.y - views::WORK_Y);
    assert_eq!(app.state.win_rect(Win::Playlist).y, 200.0 - views::WORK_Y);
    // Ctrl+F11 again: everything as it was.
    app.key(&Key::Named(NamedKey::F11), true, false);
    frame(&mut app, &mut c, None);
    assert!(!app.state.toolbar.hidden && app.hits.iter().any(|h| h.action == Action::Clock));
    assert_eq!((app.state.work_rect().y, app.state.win_rect(Win::Playlist).y), (views::WORK_Y, 200.0));
    assert_eq!(hit_rect(&app, &Action::BrowserTab(1)), tab);
    // From the menu too; F11 alone is still Project info.
    pick(&mut app, &mut c, "Hide");
    assert!(app.state.toolbar.hidden);
    app.key(&Key::Named(NamedKey::F11), true, false);
    app.key(&Key::Named(NamedKey::F11), false, false);
    assert!(!app.state.toolbar.hidden && app.state.settings.open);
}

/// The toolbar editor (spec: ui/toolbar-menu.md Â§8): Toolbars â–¸ Edit puts grips and the palette up; a panel dragged
/// onto the palette comes off the toolbar, its tile dragged back puts it on again, a row's grip swaps the rows, the
/// palette's rows switch makes one row of two (the workspace and its windows move up with the band), Done ends it.
/// The layout is kept in settings.txt.
#[test]
fn toolbar_editor_moves_panels() {
    use crate::toolbar::{BarHit, Layout, Panel, Tile};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.wins[0].maxed = false;
    app.state.wins[0].rect = Rect::new(400.0, 300.0, 900.0, 500.0);
    app.state.raise(Win::Playlist);
    frame(&mut app, &mut c, None);
    toolbars_pick(&mut app, &mut c, "Edit");
    assert!(app.state.bar.editing);
    let pal = views::palette_rect(&app.state).expect("the palette");
    assert_eq!((pal.x, pal.y, pal.w), (0.0, 83.0, 1920.0));
    assert_eq!(app.top_hit(600.0, pal.y + 2.0).map(|h| h.action.clone()), Some(Action::Bar(BarHit::Palette)));
    // A panel's controls give way to the panel itself: no Play hit, the hint panel one thing to drag.
    assert!(!app.hits.iter().any(|h| h.action == Action::Play));
    let hint = hit_rect(&app, &Action::Bar(BarHit::Item(0, 0)));
    assert_eq!(
        app.top_hit(hint.cx(), hint.cy()).map(|h| h.hint.to_string()).as_deref(),
        Some("Hint panel - drag to move it, onto the palette to take it off")
    );
    // Dragged onto the palette: off the toolbar, which keeps the layout in settings.txt.
    drag_to(&mut app, &mut c, (hint.cx(), hint.cy()), (600.0, pal.y + 40.0));
    assert!(!app.state.bar.layout.has(Panel::Hint));
    assert!(!crate::settings_file::get("toolbar_layout").expect("kept").contains("hint"));
    // Its tile, bright again, back at row 1's start; a tile of a panel on the toolbar is dimmed and does not drag.
    let tile = hit_rect(&app, &Action::Bar(BarHit::Tile(Tile::Panel(Panel::Hint))));
    drag_to(&mut app, &mut c, (tile.x + 5.0, tile.cy()), (14.0, 20.0));
    assert_eq!(app.state.bar.layout.rows[0][0], Panel::Hint);
    assert!(!app.hits.iter().any(|h| h.action == Action::Bar(BarHit::Tile(Tile::Panel(Panel::Hint)))));
    // Row 1's grip dropped on row 2: the rows swap.
    let top = app.state.bar.layout.rows[0].clone();
    let grip = hit_rect(&app, &Action::Bar(BarHit::Grip(0)));
    drag_to(&mut app, &mut c, (grip.cx(), grip.cy()), (grip.cx(), 60.0));
    assert_eq!(app.state.bar.layout.rows[1], top);
    // One row: the band 42 px tall, the workspace, the palette and the floating playlist 41 px up.
    let r = hit_rect(&app, &Action::Bar(BarHit::Rows(1)));
    click(&mut app, &mut c, r);
    assert_eq!(app.state.bar.layout.rows.len(), 1);
    assert_eq!(
        (views::band_h(&app.state), app.state.work_rect().y, app.state.win_rect(Win::Playlist).y),
        (42.0, 42.0, 259.0)
    );
    assert_eq!(views::palette_rect(&app.state).map(|p| p.y), Some(42.0));
    // Done: the controls answer again; the layout is the one the next start loads.
    let r = hit_rect(&app, &Action::Bar(BarHit::Done));
    click(&mut app, &mut c, r);
    assert!(!app.state.bar.editing && views::palette_rect(&app.state).is_none());
    assert!(app.hits.iter().any(|h| h.action == Action::Play));
    assert_eq!(Layout::load(), app.state.bar.layout);
}

/// Toolbar presets (spec: ui/toolbar-menu.md Â§8): a factory one from the Toolbars menu lays the toolbar out at once
/// (One row: the menu bar in the one row, its menus opening under it); the editor's Save preset as... writes the
/// layout to the user folder's Toolbar presets, where the menus list it under "User presets", checked; Delete
/// preset asks, then removes the file.
#[test]
fn toolbar_presets() {
    use crate::dialog::DHit;
    use crate::playlist::Mark;
    use crate::toolbar::{BarHit, Layout, Panel, PRESETS};
    use views::menus::{pick, FILE_SAVE};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let dir = std::env::temp_dir().join(format!("lemon-toolbar-presets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    THEME_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Menu(0));
    click(&mut app, &mut c, r);
    let save = hit_rect(&app, &pick(0, FILE_SAVE));
    app.state.menu_open = None;
    // One row, from the Toolbars menu: the menu bar 41 px up, FILE opening 41 px higher.
    toolbars_pick(&mut app, &mut c, "One row");
    let one = PRESETS.iter().position(|p| p.name == "One row").unwrap();
    assert_eq!(app.state.bar.layout, PRESETS[one].layout());
    assert_eq!((views::band_h(&app.state), app.state.work_rect().y), (42.0, 42.0));
    let file = hit_rect(&app, &Action::Menu(0));
    assert!(file.bottom() <= 40.0, "{file:?}");
    click(&mut app, &mut c, file);
    assert_eq!(hit_rect(&app, &pick(0, FILE_SAVE)), Rect { y: save.y - 41.0, ..save });
    app.state.menu_open = None;
    frame(&mut app, &mut c, None);

    // A layout of one's own, saved from the editor.
    let mut mine = PRESETS[one].layout();
    mine.rows[0].retain(|&p| p != Panel::Snap);
    app.set_toolbar_layout(mine.clone());
    app.toolbar_edit(true);
    frame(&mut app, &mut c, None);
    let path = dir.join("Toolbar presets").join("Mine.lstoolbar");
    crate::dialog::fake::answer(Some(path.clone()));
    let editor_pick = |app: &mut App, c: &mut Canvas, label: &str| {
        click(app, c, hit_rect(app, &Action::Bar(BarHit::Presets)));
        let items = app.state.playlist.popup.as_ref().expect("the preset menu").items.clone();
        let i = items.iter().position(|it| it.label == label).unwrap_or_else(|| panic!("{label}"));
        assert!(items[i].enabled, "{label}");
        click(app, c, hit_rect(app, &Action::PlPopup(i)));
    };
    editor_pick(&mut app, &mut c, "Save preset as...");
    assert_eq!(std::fs::read_to_string(&path).ok().and_then(|t| Layout::parse(&t)), Some(mine.clone()));
    assert_eq!(app.state.bar.name(), "Mine");
    let items = views::menus::toolbar_items(&app.state);
    let user: Vec<_> =
        items.iter().skip_while(|i| i.label != "User presets").skip(1).map(|i| (i.label.to_string(), i.mark)).collect();
    assert_eq!(user, [("Mine".to_string(), Mark::Radio(true))]);
    assert!(items.iter().filter(|i| i.mark == Mark::Radio(true)).count() == 1);
    // Classic, then Mine again from its menu entry.
    editor_pick(&mut app, &mut c, "Classic");
    assert_eq!((app.state.bar.layout.clone(), views::band_h(&app.state)), (Layout::classic(), 83.0));
    let r = hit_rect(&app, &Action::Bar(BarHit::Presets));
    click(&mut app, &mut c, r);
    assert!(
        !app.state.playlist.popup.as_ref().unwrap().items.iter().any(|i| i.label == "Delete preset" && i.enabled),
        "a factory preset stays"
    );
    app.state.playlist.popup = None;
    editor_pick(&mut app, &mut c, "Mine");
    assert_eq!(app.state.bar.layout, mine);
    // Delete preset: asked first; Yes removes the file, the layout stays.
    editor_pick(&mut app, &mut c, "Delete preset");
    assert!(app.modal_open() && path.exists());
    let r = hit_rect(&app, &Action::Dlg(DHit::Button(0)));
    click(&mut app, &mut c, r);
    assert!(!path.exists() && app.state.bar.user.is_empty());
    assert_eq!((app.state.bar.layout.clone(), app.state.bar.name()), (mine, "Custom".to_string()));
    THEME_DIR.with(|d| *d.borrow_mut() = None);
    let _ = std::fs::remove_dir_all(&dir);
}
