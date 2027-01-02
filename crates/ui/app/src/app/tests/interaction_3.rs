// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Unsaved changes are asked about in a message box drawn in the window (spec: ui/dialogs.md Â§1f, Â§3): Cancel
/// stays, No goes on, Yes saves first (a project without a file through the save dialog) and then goes on; the
/// typing keyboard does not play while it is open; both designs paint it and its buttons take clicks and keys.
#[test]
fn unsaved_changes_are_asked_in_the_window() {
    use crate::dialog::{fake, DHit, Next};
    use crate::views::menus::FILE_NEW;
    use crate::keys::NamedKey;
    let mut c = Canvas::new(1280, 800, 1.0).expect("create test canvas");
    fake::live(true);
    // Saving a project never saved goes to the file dialog without Haze's Save as form (`crate::save_form`).
    crate::prefs::set_choice(&crate::prefs::ASK_DATA_FOLDER, crate::save_form::DONT_ASK);
    let dir = std::env::temp_dir().join(format!("os_dialog_unsaved_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let design = "citrus";
    let mut app = App::new(None);
    app.state.set_tempo(99.0);
    assert!(app.unsaved());
    app.menu_item(0, FILE_NEW);
    let (title, text) = app.top_message().expect("asked");
    assert_eq!(title, "Confirm");
    assert_eq!(
        text,
        "Save the changes to the new project before starting a new project?"
    );
    assert!(
        !app.typing_key(KeyCode::KeyQ, true, false, false),
        "the typing keyboard waits"
    );
    frame(&mut app, &mut c, None);
    // Cancel (a click) stays.
    let r = hit_rect(&app, &Action::Dlg(DHit::Button(2)));
    click(&mut app, &mut c, r);
    assert!(
        !app.modal_open() && app.unsaved() && app.state.tempo() == 99.0,
        "Cancel keeps the project"
    );
    // Clicks behind a dialog do nothing.
    app.menu_item(0, FILE_NEW);
    frame(&mut app, &mut c, None);
    app.mouse_move(5.0, 5.0);
    app.mouse_down();
    app.mouse_up();
    assert!(app.modal_open());
    // N (the accelerator) = No: the new project replaces the changes.
    typed(&mut app, "n");
    assert!(
        !app.modal_open() && !app.unsaved() && app.state.tempo() == 130.0,
        "No goes on"
    );
    // Yes on a project without a file: the save dialog, then the window may close.
    app.state.set_tempo(98.0);
    app.ask_discard("closing", Next::Close);
    frame(&mut app, &mut c, None);
    named(&mut app, NamedKey::Tab);
    named(&mut app, NamedKey::Tab);
    named(&mut app, NamedKey::Tab);
    named(&mut app, NamedKey::Enter);
    assert_eq!(app.state.dialogs.len(), 1, "Tab went round to Yes");
    let f = top_file(&app);
    assert_eq!(
        (f.mode, f.name.text.as_str(), f.name.all),
        (crate::filedlg::Mode::Save, "Untitled.hz", true)
    );
    frame(&mut app, &mut c, None);
    let target = dir.join(format!("Tune {design}"));
    typed(&mut app, &target.display().to_string());
    assert!(!app.want_exit);
    named(&mut app, NamedKey::Enter);
    let saved = dir.join(format!("Tune {design}.hz"));
    assert!(
        saved.exists() && !app.unsaved(),
        "saved with the type's extension: {:?}",
        app.state.message
    );
    assert!(app.want_exit && !app.modal_open(), "then the window closes");
    // Save as onto that file: the replace question starts on No; Yes replaces.
    app.want_exit = false;
    app.state.set_tempo(97.0);
    app.save(true);
    frame(&mut app, &mut c, None);
    assert_eq!(
        top_file(&app).dir,
        dir,
        "the dialog starts in the project's folder"
    );
    named(&mut app, NamedKey::Enter);
    assert_eq!(app.state.dialogs.len(), 2);
    assert_eq!(
        app.top_message().unwrap().1,
        format!("Tune {design}.hz already exists.\nDo you want to replace it?")
    );
    frame(&mut app, &mut c, None);
    named(&mut app, NamedKey::Enter);
    assert_eq!(app.state.dialogs.len(), 1, "No goes back to the dialog");
    assert!(app.unsaved());
    named(&mut app, NamedKey::Enter);
    typed(&mut app, "y");
    assert!(!app.modal_open() && !app.unsaved(), "replaced");
    fake::live(false);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The file dialog (spec: ui/dialogs.md Â§4): rows, double clicks, Up / Back, the type combo, the wheel, the caption
/// drag, typing a name, Esc; in both designs.
#[test]
fn file_dialog_browses_and_answers() {
    use crate::dialog::{fake, DHit};
    use crate::filedlg::{Mode, ROW_H};
    use crate::views::menus::FILE_OPEN;
    use crate::keys::NamedKey;
    let mut c = Canvas::new(1280, 800, 1.0).expect("create test canvas");
    fake::live(true);
    let dir = std::env::temp_dir().join(format!("os_dialog_browse_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Beats")).unwrap();
    std::fs::write(dir.join("Beats").join("Loop.flp"), b"not a project").unwrap();
    for i in 0..40 {
        std::fs::write(dir.join(format!("Song {i:02}.flp")), b"x").unwrap();
    }
    std::fs::write(dir.join("Zebra.txt"), b"x").unwrap();
    {
        let mut app = App::new(None);
        app.state.session.path = Some(dir.join("Song 00.flp"));
        app.menu_item(0, FILE_OPEN);
        frame(&mut app, &mut c, None);
        let f = top_file(&app);
        assert_eq!(
            (f.mode, &f.dir, f.entries.len()),
            (Mode::Open, &dir, 41),
            "FLP files and the folder"
        );
        assert_eq!(f.entries[0].name, "Beats");
        // The wheel scrolls the list; the caption drags the dialog.
        app.mouse_move(640.0, 400.0);
        app.wheel(0.0, -2.0, false, false);
        assert_eq!(top_file(&app).scroll, 6.0 * ROW_H);
        app.wheel(0.0, 10.0, false, false);
        assert_eq!(top_file(&app).scroll, 0.0);
        frame(&mut app, &mut c, None);
        let cap = hit_rect(&app, &Action::Dlg(DHit::Caption));
        let at = app.state.dialogs[0].rect.get();
        app.mouse_move(cap.x + 40.0, cap.cy());
        app.mouse_down();
        app.mouse_move(cap.x + 10.0, cap.cy() + 30.0);
        app.mouse_up();
        assert_eq!(app.state.dialogs[0].at, Some((at.x - 30.0, at.y + 30.0)));
        frame(&mut app, &mut c, None);
        // A double click opens the folder; Alt+Up goes back up with it selected.
        let row = hit_rect(&app, &Action::Dlg(DHit::Row(0)));
        click(&mut app, &mut c, row);
        click(&mut app, &mut c, row);
        assert_eq!(top_file(&app).dir, dir.join("Beats"));
        press(
            &mut app,
            crate::keys::Key::Named(NamedKey::ArrowUp),
            false,
            true,
        );
        assert_eq!(top_file(&app).dir, dir);
        assert_eq!(top_file(&app).sel, Some(0));
        // All files lists the text file too.
        frame(&mut app, &mut c, None);
        let r = hit_rect(&app, &Action::Dlg(DHit::Filter));
        click(&mut app, &mut c, r);
        assert!(top_file(&app).filter_open);
        let r = hit_rect(&app, &Action::Dlg(DHit::FilterItem(1)));
        click(&mut app, &mut c, r);
        assert_eq!(top_file(&app).entries.len(), 42);
        // Typing a name that is not there is refused in the status; Backspace edits.
        typed(&mut app, "Nothing.flp");
        named(&mut app, NamedKey::Enter);
        assert!(app.modal_open());
        assert_eq!(top_file(&app).status_text(), "Nothing.flp was not found");
        frame(&mut app, &mut c, None);
        for _ in 0.."Nothing.flp".len() {
            named(&mut app, NamedKey::Backspace);
        }
        assert_eq!(top_file(&app).name.text, "");
        // Down picks a row; the main button opens the file (not a real project: the hint bar says so).
        named(&mut app, NamedKey::ArrowDown);
        assert_eq!(top_file(&app).name.text, "Song 00.flp");
        let r = hit_rect(&app, &Action::Dlg(DHit::Accept));
        click(&mut app, &mut c, r);
        assert!(!app.modal_open());
        assert!(
            app.state
                .message
                .as_deref()
                .is_some_and(|m| m.starts_with("Could not open")),
            "{:?}",
            app.state.message
        );
        // Esc cancels.
        app.menu_item(0, FILE_OPEN);
        named(&mut app, NamedKey::Escape);
        assert!(!app.modal_open());
    }
    fake::live(false);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The wheel in an open menu (spec: ui/menus.md "The wheel in menus"): a notch lights the next row that can be
/// picked (past separators, headings and greyed-out rows, on into the next column, round at the ends) and puts the
/// cursor in its middle; the menu bar's dropdowns step the same way.
#[test]
fn wheel_steps_through_menu_rows() {
    use crate::playlist::{Cmd, PItem, Popup};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    let items = vec![
        PItem::new("A", Cmd::Nothing),
        PItem::sep(),
        PItem::new("Off", Cmd::Nothing).off(),
        PItem::head("Head"),
        PItem::new("B", Cmd::Nothing),
        PItem::col(),
        PItem::new("C", Cmd::Nothing),
    ];
    app.state.playlist.popup = Some(Popup {
        x: 300.0,
        y: 200.0,
        items,
        sub: None,
        scroll: [0; 2],
    });
    frame(&mut app, &mut c, None);
    let (a, b, cc) = (
        hit_rect(&app, &Action::PlPopup(0)),
        hit_rect(&app, &Action::PlPopup(4)),
        hit_rect(&app, &Action::PlPopup(6)),
    );
    let lit = |app: &App| {
        app.top_hit(app.mouse.0, app.mouse.1)
            .map(|h| h.action.clone())
    };
    // From off the menu: down lights the first row, three quarters across; the shell is asked to move the cursor.
    app.mouse_move(10.0, 10.0);
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(app.warp.take(), Some((a.x + a.w * 0.75, a.cy())));
    assert_eq!(lit(&app), Some(Action::PlPopup(0)));
    // Down skips the separator, the greyed-out row and the heading; x stays over the column.
    app.mouse_move(a.x + 5.0, a.cy());
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(app.mouse, (a.x + 5.0, b.cy()));
    // On into the next column, then round to the first row; up goes back round to the last.
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(
        (lit(&app), app.mouse),
        (Some(Action::PlPopup(6)), (cc.x + cc.w * 0.75, cc.cy()))
    );
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(lit(&app), Some(Action::PlPopup(0)));
    app.wheel(0.0, 1.0, false, false);
    assert_eq!(lit(&app), Some(Action::PlPopup(6)));
    // From off the menu, up lights the last row; part notches add up.
    app.mouse_move(10.0, 10.0);
    app.wheel(0.0, 0.5, false, false);
    assert_eq!(app.mouse, (10.0, 10.0));
    app.wheel(0.0, 0.5, false, false);
    assert_eq!(lit(&app), Some(Action::PlPopup(6)));
    // Nothing was picked and nothing behind the menu scrolled.
    assert!(app.state.playlist.popup.is_some());
    app.state.playlist.popup = None;
    // A menu bar dropdown.
    app.state.menu_open = Some(views::menus::PROJECT_MENU);
    frame(&mut app, &mut c, None);
    let first = app
        .hits
        .iter()
        .find(|h| h.menu == MENU_DROPDOWN)
        .map(|h| (h.rect, h.action.clone()))
        .expect("dropdown rows");
    app.mouse_move(10.0, 10.0);
    app.wheel(0.0, -1.0, false, false);
    assert_eq!((app.mouse.1, lit(&app)), (first.0.cy(), Some(first.1)));
    assert!(app.warp.take().is_some());
    // With no menu open the wheel does what it did.
    app.state.menu_open = None;
    frame(&mut app, &mut c, None);
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(app.warp, None);
}

/// A popup wider than the window (spec: ui/menus.md "Menus wider than the window"): the columns that fit and a scroll
/// bar; the wheel steps on into the columns out of view, scrolling them in, and round to either end; sideways or over
/// the bar it scrolls a column a notch; a press on the bar keeps the menu open; scrolling closes the open submenu. A
/// menu that fits has no bar.
#[test]
fn wide_menus_scroll_sideways() {
    use crate::playlist::{Cmd, PItem, Popup};
    let mut c = Canvas::new(800, 600, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    let mut items: Vec<PItem> = (0..300)
        .map(|i| PItem::new(format!("Entry {i}"), Cmd::Nothing))
        .collect();
    items[0] = PItem::sub("More", vec![PItem::new("Inner", Cmd::Nothing)]);
    app.state.playlist.popup = Some(Popup {
        x: 300.0,
        y: 200.0,
        items,
        sub: None,
        scroll: [0; 2],
    });
    frame(&mut app, &mut c, None);
    let max = app.bar(Scroll::Popup).expect("a scroll bar").max as usize;
    assert!(max > 0);
    // The rows that can be clicked are all in the window; the others are out of view.
    let shown = |app: &App| -> Vec<usize> {
        let rows = app.hits.iter().filter(|h| h.rect.h > 0.0);
        rows.filter_map(|h| match h.action {
            Action::PlPopup(i) => {
                assert!(
                    h.rect.x >= 0.0 && h.rect.right() <= 800.0 && h.rect.bottom() <= 600.0,
                    "row {i} in the window"
                );
                Some(i)
            }
            _ => None,
        })
        .collect()
    };
    let scroll = |app: &App| app.state.playlist.popup.as_ref().map(|p| p.scroll[0]);
    let k = *shown(&app).iter().max().unwrap();
    assert!(k < 299 && !shown(&app).contains(&299));
    // Down from the last row shown: one column on, the first row of the column that came into view under the cursor.
    let r = hit_rect(&app, &Action::PlPopup(k));
    app.mouse_move(r.cx(), r.cy());
    app.wheel(0.0, -1.0, false, false);
    let to = app.warp.take().expect("the cursor moves");
    assert_eq!(
        (scroll(&app), app.hover.clone()),
        (Some(1), Some(Action::PlPopup(k + 1)))
    );
    frame(&mut app, &mut c, None);
    assert_eq!(
        app.top_hit(to.0, to.1).map(|h| h.action.clone()),
        Some(Action::PlPopup(k + 1))
    );
    assert!(shown(&app).contains(&(k + 1)) && !shown(&app).contains(&1));
    // Back up to a row in view: no scroll.
    app.wheel(0.0, 1.0, false, false);
    assert_eq!(
        (scroll(&app), app.hover.clone()),
        (Some(1), Some(Action::PlPopup(k)))
    );
    // From off the menu, up lights the last row: scrolled to the end; down from it goes round to the start.
    app.mouse_move(10.0, 10.0);
    app.wheel(0.0, 1.0, false, false);
    assert_eq!(
        (scroll(&app), app.hover.clone()),
        (Some(max), Some(Action::PlPopup(299)))
    );
    frame(&mut app, &mut c, None);
    assert!(shown(&app).contains(&299));
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(
        (scroll(&app), app.hover.clone()),
        (Some(0), Some(Action::PlPopup(0)))
    );
    frame(&mut app, &mut c, None);
    // Shift+wheel, a sideways wheel, and the wheel over the bar scroll a column a notch; nothing lights.
    app.warp = None;
    app.wheel(0.0, -2.0, true, false);
    assert_eq!(scroll(&app), Some(2));
    app.wheel(1.0, 0.0, false, false);
    assert_eq!(scroll(&app), Some(1));
    frame(&mut app, &mut c, None);
    let track = app.bar(Scroll::Popup).unwrap().track;
    app.mouse_move(track.cx(), track.cy());
    app.wheel(0.0, -1.0, false, false);
    assert_eq!((scroll(&app), app.warp), (Some(2), None));
    // A press on the bar's track jumps there and keeps the menu open.
    frame(&mut app, &mut c, None);
    click(
        &mut app,
        &mut c,
        Rect::new(track.right() - 2.0, track.y, 1.0, track.h),
    );
    assert_eq!(scroll(&app), Some(max));
    click(&mut app, &mut c, Rect::new(track.x, track.y, 1.0, track.h));
    assert_eq!(scroll(&app), Some(0));
    // Scrolling closes the open submenu (it fits: no bar of its own).
    let more = hit_rect(&app, &Action::PlPopup(0));
    click(&mut app, &mut c, more);
    assert_eq!(
        app.state.playlist.popup.as_ref().and_then(|p| p.sub),
        Some(0)
    );
    assert!(app.bar(Scroll::PopupSub).is_none());
    app.mouse_move(more.cx(), more.cy());
    app.wheel(0.0, -1.0, true, false);
    assert_eq!(
        app.state.playlist.popup.as_ref().map(|p| (p.sub, p.scroll)),
        Some((None, [1, 0]))
    );
    // A menu that fits is drawn as before.
    app.state.playlist.popup = Some(Popup {
        x: 300.0,
        y: 200.0,
        items: vec![PItem::new("A", Cmd::Nothing)],
        sub: None,
        scroll: [0; 2],
    });
    frame(&mut app, &mut c, None);
    assert!(app.bar(Scroll::Popup).is_none());
    // A wide submenu scrolls on its own: the wheel steps on into its next column, and over its bar scrolls it.
    let inner = (0..300)
        .map(|i| PItem::new(format!("Inner {i}"), Cmd::Nothing))
        .collect();
    app.state.playlist.popup = Some(Popup {
        x: 0.0,
        y: 0.0,
        items: vec![PItem::sub("Big", inner)],
        sub: Some(0),
        scroll: [0; 2],
    });
    frame(&mut app, &mut c, None);
    assert!(app.bar(Scroll::Popup).is_none());
    let track = app
        .bar(Scroll::PopupSub)
        .expect("the submenu's own bar")
        .track;
    let k = (0..300)
        .rev()
        .find(|&i| {
            app.hits
                .iter()
                .any(|h| h.action == Action::PlPopupSub(i) && h.rect.h > 0.0)
        })
        .unwrap();
    let r = hit_rect(&app, &Action::PlPopupSub(k));
    app.mouse_move(r.cx(), r.cy());
    app.wheel(0.0, -1.0, false, false);
    let sub = |app: &App| app.state.playlist.popup.as_ref().map(|p| (p.sub, p.scroll));
    assert_eq!(
        (sub(&app), app.hover.clone()),
        (Some((Some(0), [0, 1])), Some(Action::PlPopupSub(k + 1)))
    );
    frame(&mut app, &mut c, None);
    app.mouse_move(track.cx(), track.cy());
    app.wheel(0.0, -1.0, false, false);
    assert_eq!(sub(&app), Some((Some(0), [0, 2])));
}

/// The automation point menu's Copy value / Paste value (spec: ui/playlist.md Â§8 "Point menu"): one clipboard with
/// the knobs and parameters, Paste value naming the copied value as a percentage and greyed out until something
/// was copied; a paste is one undo step.
#[test]
fn point_menu_copies_and_pastes_values() {
    use crate::playlist::{self as pl, Cmd};
    use crate::knobs::KnobId;
    let mut app = App::new(None);
    let ch = pl::create_automation(&mut app.state, 0, "Auto", 0.25);
    let s = &mut app.state;
    let labels = |s: &State| {
        pl::point_menu(s, ch, 1, 0.0, 0.0)
            .items
            .iter()
            .map(|it| (it.label.to_string(), it.enabled))
            .collect::<Vec<_>>()
    };
    let l = labels(s);
    let at = l
        .iter()
        .position(|(n, _)| n == "Copy value")
        .expect("Copy value");
    assert_eq!(
        l[at..],
        [
            ("Copy value".into(), true),
            ("Paste value".into(), false),
            ("Enter value...".into(), true)
        ]
    );
    // Copy a point, paste onto the main volume knob; its menu names the value.
    pl::run(&mut app, Cmd::PointCopy(ch, 1));
    assert_eq!(app.state.value_clip, Some(0.25));
    let knob_menu = crate::rack::knob_menu(&app.state, KnobId::MasterVol, None, 0.0, 0.0);
    assert!(
        knob_menu
            .items
            .iter()
            .any(|it| it.label == "Paste value (25%)" && it.enabled)
    );
    crate::rack::run(&mut app, crate::rack::RCmd::PasteValue(KnobId::MasterVol));
    assert!((app.state.knob(KnobId::MasterVol) - 0.25).abs() < 1e-3);
    // Copy a knob, paste onto the first point: it moves to that value and stays at its time; undo puts it back.
    app.state.set_knob(KnobId::MasterVol, 0.8);
    crate::rack::run(&mut app, crate::rack::RCmd::CopyValue(KnobId::MasterVol));
    assert_eq!(
        labels(&app.state)[at + 1],
        ("Paste value (80%)".into(), true)
    );
    pl::run(&mut app, Cmd::PointPaste(ch, 0));
    let p0 = app.state.session.project.automation(ch).unwrap().points[0];
    assert!((p0.value - 0.8).abs() < 1e-3 && p0.beat == 0.0, "{p0:?}");
    crate::history_ui::undo(&mut app.state);
    assert_eq!(
        app.state.session.project.automation(ch).unwrap().points[0].value,
        0.25
    );
}

/// Metronome (spec: ui/metronome.md Â§1-2): the toolbar button and OPTIONS > Metronome toggle the shared switch
/// (the button lit while on); right-click on the button lists the five sounds with the current one marked.
#[test]
fn metronome_button_menu_and_sound() {
    use engine::metronome::Sound;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    let was = crate::metronome::on();
    let r = hit_rect(&app, &Action::Metronome);
    let transport =
        views::panel_at(&app.state, crate::toolbar::Panel::Transport).expect("transport panel");
    assert_eq!(
        r,
        views::scale_rect(
            transport.r(Rect::new(575.0, 4.0, 30.0, 33.0)),
            views::band_k(&app.state)
        ),
        "the metronome hit follows the Transport panel's placement"
    );
    click(&mut app, &mut c, r);
    assert_eq!(crate::metronome::on(), !was);
    let opt = (0..60)
        .find(|&i| {
            views::menus::item_at(views::menus::EDIT_MENU, i)
                .is_some_and(|it| it.label == "Metronome")
        })
        .unwrap();
    app.menu_item(views::menus::EDIT_MENU, opt);
    assert_eq!(crate::metronome::on(), was);
    // The sound menu: a header, then the sounds; picking one keeps the switch.
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    frame(&mut app, &mut c, None);
    let labels: Vec<String> = app
        .state
        .playlist
        .popup
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|it| it.label.to_string())
        .collect();
    let volumes = [
        "Metronome volume",
        "-12 dB",
        "-6 dB",
        "0 dB",
        "+3 dB",
        "+6 dB",
        "+9 dB",
        "+12 dB",
    ];
    let sounds = [
        "Metronome sound",
        "Hi-hat",
        "Tick",
        "Beep",
        "Cowbell",
        "Pulse",
    ];
    assert_eq!(
        labels,
        [
            &sounds[..],
            &volumes[..],
            &["Count-in", "Off", "1 bar", "2 bars"][..]
        ]
        .concat()
    );
    let before = crate::metronome::sound();
    let i = labels.iter().position(|x| x == "Cowbell").unwrap();
    let item = hit_rect(&app, &Action::PlPopup(i));
    click(&mut app, &mut c, item);
    assert_eq!(
        (crate::metronome::sound(), crate::metronome::on()),
        (Sound::Cowbell, was)
    );
    crate::metronome::set_sound(before);
    // The volume (spec Â§2): 0 dB marked at first; a pick keeps the switch and the sound and says so.
    let marked = |app: &App| {
        app.state
            .playlist
            .popup
            .as_ref()
            .unwrap()
            .items
            .iter()
            .filter(|it| it.mark == crate::playlist::Mark::Radio(true))
            .map(|it| it.label.to_string())
            .collect::<Vec<_>>()
    };
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    frame(&mut app, &mut c, None);
    assert_eq!(marked(&app), [before.label(), "0 dB", "Off"]);
    let i = labels.iter().position(|x| x == "+6 dB").unwrap();
    let item = hit_rect(&app, &Action::PlPopup(i));
    click(&mut app, &mut c, item);
    assert_eq!(
        (
            crate::metronome::volume(),
            crate::metronome::sound(),
            crate::metronome::on()
        ),
        (6, before, was)
    );
    assert_eq!(
        app.state.message.as_deref(),
        Some("Metronome volume: +6 dB")
    );
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    frame(&mut app, &mut c, None);
    assert_eq!(marked(&app), [before.label(), "+6 dB", "Off"]);
    crate::metronome::set_volume(0);
}

/// Auto scrolling (spec: ui/auto-scrolling.md Â§1-2): the toolbar button and OPTIONS > Auto scrolling toggle the
/// switch (the button lit while on); right-click on the button toggles continuous scrolling.
#[test]
fn auto_scrolling_button_and_menu() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    assert!(!crate::autoscroll::on());
    let r = hit_rect(&app, &Action::AutoScroll);
    assert_eq!((r.x, r.y), (613.0, 45.0));
    click(&mut app, &mut c, r);
    assert!(crate::autoscroll::on());
    let opt = (0..60)
        .find(|&i| {
            views::menus::item_at(views::menus::EDIT_MENU, i)
                .is_some_and(|it| it.label == "Auto scrolling")
        })
        .unwrap();
    app.menu_item(views::menus::EDIT_MENU, opt);
    assert!(!crate::autoscroll::on());
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    frame(&mut app, &mut c, None);
    let labels: Vec<String> = app
        .state
        .playlist
        .popup
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|it| it.label.to_string())
        .collect();
    assert_eq!(labels, ["Continuous scrolling"]);
    let item = hit_rect(&app, &Action::PlPopup(0));
    click(&mut app, &mut c, item);
    assert_eq!(
        crate::autoscroll::get(),
        crate::autoscroll::Settings {
            on: false,
            continuous: false
        }
    );
}

/// Auto scrolling follows the playhead (spec: ui/auto-scrolling.md Â§5): the playlist in song mode, the piano roll in
/// pattern mode; continuous at a third of the width, paged by a quarter page at 7/8; not while paused or off. The
/// playlist's scroll is drawn by moving pixels: each frame must equal a full repaint.
#[test]
fn auto_scrolling_follows_the_playhead() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut b = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    crate::playlist::place(&mut app.state, 0, 0);
    crate::playlist::place(&mut app.state, 1, 1536);
    for w in [Win::Playlist, Win::PianoRoll] {
        let ws = &mut app.state.wins[w.slot().unwrap()];
        ws.maxed = false;
        ws.rect = Rect::new(220.0, 90.0, 1000.0, 480.0);
    }
    let play = |tick: f64, song: bool| Shown {
        playing: true,
        paused: false,
        tick,
        song,
        sounding: Vec::new(),
        tempo: None,
    };
    crate::autoscroll::toggle();

    // Song mode, playlist in front.
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut a, None);
    let g = app.pl_grid.expect("playlist shown");
    let ppt = |app: &App| {
        app.state.playlist_bar_w / (f32::from(app.state.session.project.ppq.max(4)) * 4.0)
    };
    let tick_at = |app: &App, x: f32| f64::from(x / ppt(app));
    app.show_playback(play(0.0, true));
    let d = app.take_damage();
    frame_damage(&mut app, &mut a, d);
    assert_eq!(app.state.playlist_scroll.0, 0.0);
    // Continuous: still up to a third, then held there.
    app.show_playback(play(tick_at(&app, g.w / 3.0 - 2.0), true));
    assert_eq!(app.state.playlist_scroll.0, 0.0);
    for k in [0.5, 0.52, 0.9] {
        let x = g.w * k;
        app.show_playback(play(tick_at(&app, x), true));
        assert!(
            (app.state.playlist_scroll.0 - (x - g.w / 3.0)).abs() <= 0.5,
            "continuous at {k}"
        );
        let d = app.take_damage();
        frame_damage(&mut app, &mut a, d);
        frame(&mut app, &mut b, None);
        assert_same(&a, &b, &format!("continuous at {k}"));
    }
    // Paged: nothing until 7/8 of the width, then a quarter page.
    crate::autoscroll::toggle_continuous();
    app.state.playlist_scroll.0 = 0.0;
    frame(&mut app, &mut a, None);
    app.show_playback(play(tick_at(&app, g.w * 0.8), true));
    assert_eq!(app.state.playlist_scroll.0, 0.0);
    app.show_playback(play(tick_at(&app, g.w * 0.9), true));
    assert!(
        (app.state.playlist_scroll.0 - g.w * 0.275).abs() <= 0.5,
        "paged: {}",
        app.state.playlist_scroll.0
    );
    let d = app.take_damage();
    frame_damage(&mut app, &mut a, d);
    frame(&mut app, &mut b, None);
    assert_same(&a, &b, "paged step");
    // Back to the start: the view goes with it.
    app.show_playback(play(0.0, true));
    assert_eq!(app.state.playlist_scroll.0, 0.0);
    // Paused: the view stays.
    app.show_playback(Shown {
        paused: true,
        ..play(tick_at(&app, g.w * 3.0), true)
    });
    assert_eq!(app.state.playlist_scroll.0, 0.0);
    // Off: the view stays.
    app.show_playback(play(0.0, true));
    crate::autoscroll::toggle();
    app.show_playback(play(tick_at(&app, g.w * 3.0), true));
    assert_eq!(app.state.playlist_scroll.0, 0.0);
    app.show_playback(Shown::default());

    // Pattern mode, piano roll in front: its own width and zoom.
    crate::autoscroll::toggle();
    app.state.z = vec![Win::PianoRoll];
    frame(&mut app, &mut a, None);
    let g = app.piano_grid.expect("piano roll shown");
    let ppq = f64::from(app.state.session.project.ppq.max(4));
    let tick = f64::from(g.w) * 0.9 / f64::from(app.state.piano.px_per_beat) * ppq;
    app.show_playback(play(0.0, false));
    app.show_playback(play(tick, false));
    assert!(
        (app.scroll_get(Scroll::PianoX) - g.w * 0.275).abs() <= 0.5,
        "piano roll paged: {}",
        app.scroll_get(Scroll::PianoX)
    );
    let d = app.take_damage();
    frame_damage(&mut app, &mut a, d);
    frame(&mut app, &mut b, None);
    assert_same(&a, &b, "piano roll step");
}

/// CPU panel (spec: ui/main-window.md Â§13): the menu's View FPS / Misc / Refresh change what it shows; a double
/// click opens the Plugin performance monitor (spec: ui/plugin-performance.md), which lists the hosted
/// instruments, sorts, finds and closes from the VIEW menu.
#[test]
fn cpu_panel_menu_and_performance_monitor() {
    use crate::cpu::{CpuCmd, Refresh};
    use crate::perf::{Col, PerfAct};
    use std::time::{Duration, Instant};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::CpuPanel);
    // The menu: Refresh radio items in a submenu, the view pair, Misc.
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    frame(&mut app, &mut c, None);
    let labels: Vec<String> = app
        .state
        .playlist
        .popup
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|it| it.label.to_string())
        .collect();
    for l in [
        "Refresh",
        "View voice count",
        "View FPS",
        "Misc",
        "Plugin performance monitor",
        "Audio settings",
    ] {
        assert!(labels.iter().any(|x| x == l), "{l} in {labels:?}");
    }
    let i = labels.iter().position(|x| x == "View FPS").unwrap();
    let item = hit_rect(&app, &Action::PlPopup(i));
    click(&mut app, &mut c, item);
    assert!(app.state.cpu.fps_view);
    app.state.cpu.frame();
    app.state.cpu.frame();
    let t0 = Instant::now();
    assert!(app.state.cpu.update(t0, None, 4, 0, 0));
    assert!(
        app.state.cpu.hint().contains("frames per second"),
        "{}",
        app.state.cpu.hint()
    );
    app.cpu_cmd(CpuCmd::Fps(false));
    app.cpu_cmd(CpuCmd::Misc);
    assert!(
        app.state.cpu.update(t0, None, 4, 0, 0),
        "a reading comes at once after a change"
    );
    let m = app.state.cpu.now.misc.expect("Misc reads the counts");
    assert!(m.threads > 0 && m.fonts > 0, "{m:?}");
    #[cfg(windows)]
    assert!(m.handles > 0);
    assert!(
        app.state.cpu.hint().contains("4 voices") && app.state.cpu.hint().contains(" threads"),
        "{}",
        app.state.cpu.hint()
    );
    frame(&mut app, &mut c, None);
    app.cpu_cmd(CpuCmd::Misc);
    app.cpu_cmd(CpuCmd::Refresh(Refresh::Slow));
    assert!(app.state.cpu.update(t0, None, 0, 0, 0));
    assert!(
        !app.state.cpu.due(t0 + Duration::from_millis(500))
            && app.state.cpu.due(t0 + Duration::from_millis(1000))
    );
    // Double click: the monitor, with a row for each hosted instance.
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    let osc = app
        .state
        .session
        .plugins
        .index_of(crate::osc3::LEMON_TRIO)
        .unwrap();
    app.state.session.plugins.create_with(0, osc, None).unwrap();
    click(&mut app, &mut c, r);
    assert!(!app.state.shown(Win::Perf), "one click does nothing");
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    app.mouse_up();
    frame(&mut app, &mut c, None);
    assert!(app.state.shown(Win::Perf) && app.state.in_front(Win::Perf));
    let p = &app.state.perf;
    assert_eq!(p.rows.len(), 1);
    assert_eq!(
        (p.rows[0].name.as_str(), p.rows[0].synth, p.rows[0].voices),
        ("Lemon Trio", true, Some(0))
    );
    assert!(
        app.hits
            .iter()
            .any(|h| h.action == Action::Perf(PerfAct::Row(0)))
    );
    // Sorting by a header; a second click reverses.
    let h = hit_rect(&app, &Action::Perf(PerfAct::Sort(Col::Plugin)));
    click(&mut app, &mut c, h);
    assert_eq!(
        (app.state.perf.sort, app.state.perf.desc),
        (Col::Plugin, false)
    );
    click(&mut app, &mut c, h);
    assert!(app.state.perf.desc);
    // Find takes the typing (the typing keyboard does not play), Esc clears it.
    let f = hit_rect(&app, &Action::Perf(PerfAct::Find));
    click(&mut app, &mut c, f);
    assert!(app.state.perf.finding);
    for ch in ["z", "z"] {
        app.key(&Key::Character(String::from(ch)), false, false);
    }
    assert_eq!(app.state.perf.find, "zz");
    assert!(app.state.perf.shown().is_empty());
    frame(&mut app, &mut c, None);
    app.key(&Key::Named(NamedKey::Backspace), false, false);
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(app.state.perf.find.is_empty() && !app.state.perf.finding);
    // Reset on transport and Freeze are toggles.
    let t = hit_rect(&app, &Action::Perf(PerfAct::Freeze));
    click(&mut app, &mut c, t);
    assert!(app.state.perf.freeze);
    // VIEW > Plugin performance monitor closes it while it is in front; closing resets the readings.
    app.act(Action::ToggleWin(Win::Perf));
    assert!(!app.state.shown(Win::Perf) && app.state.perf.rows.is_empty());
    app.act(Action::ToggleWin(Win::Perf));
    assert!(app.state.shown(Win::Perf));
    frame(&mut app, &mut c, None);
    let x = hit_rect(&app, &Action::CloseWin(Win::Perf));
    click(&mut app, &mut c, x);
    assert!(!app.state.shown(Win::Perf));
}
