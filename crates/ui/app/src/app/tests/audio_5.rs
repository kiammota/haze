// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Settings > MIDI with this PC's devices, its curve window, the OPTIONS menu and the Remote control box, as
/// pictures, for looking (not an assertion): `OS_MIDI_SHOT=<folder>`.
#[test]
fn midi_shot() {
    use crate::views::midi_page::MAct;
    use crate::views::settings::{SAct, MIDI};
    let Some(out) = std::env::var_os("OS_MIDI_SHOT") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.midi = crate::midi_in::MidiIn::open(&crate::settings_file::store(), || {});
    app.open_settings(MIDI);
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(out.join("01_midi_page.png")).unwrap();
    if let Some(r) = app
        .hits
        .iter()
        .find(|h| matches!(h.action, Action::Settings(SAct::Midi(MAct::Input(0)))))
        .map(|h| h.rect)
    {
        click(&mut app, &mut c, r);
        c.pixmap
            .save_png(out.join("02_input_selected.png"))
            .unwrap();
    }
    if let Some(r) = app
        .hits
        .iter()
        .find(|h| matches!(h.action, Action::Settings(SAct::Midi(MAct::Curve(_)))))
        .map(|h| h.rect)
    {
        click(&mut app, &mut c, r);
        c.pixmap.save_png(out.join("03_curve.png")).unwrap();
    }
    app.state.settings.open = false;
    app.state.midi.curve = None;
    app.invalidate();
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Menu(crate::views::menus::PROJECT_MENU));
    click(&mut app, &mut c, r);
    c.pixmap.save_png(out.join("04_options_menu.png")).unwrap();
    app.state.menu_open = None;
    app.remote_cmd(crate::remote::RCmd::Link(crate::typein::Target::Knob(
        crate::knobs::KnobId::ChanVol(0),
    )));
    app.invalidate();
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(out.join("05_link_box.png")).unwrap();
}

// spec: ui/playlist.md Â§10a
#[test]
fn picker_audio_and_automation_items_have_their_channel_menu() {
    use crate::playlist::{self as pl, Cmd, PickCmd};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let auto = pl::create_automation(&mut app.state, model::target::TEMPO, "Tempo", 0.5);
    pl::add_point(&mut app.state.session, auto, 2.0, 0.9);
    let labels = |p: &pl::Popup| {
        p.items
            .iter()
            .filter(|i| !i.sep)
            .map(|i| i.label.to_string())
            .collect::<Vec<_>>()
    };
    let menu = pl::pick_menu(&app.state.session, auto, 0.0, 0.0);
    let want = [
        "Select in arranger",
        "Group selected...",
        "Rename, color and icon...",
        "Change color...",
        "Random color",
        "Change icon...",
        "Chokes itself",
        "Clone",
        "Clone with links",
        "Delete...",
    ];
    assert_eq!(labels(&menu), want);
    app.state.session.project.project_mut_for_test().channels[0].kind = ChannelKind::AudioClip;
    let audio = app.state.session.project.channels[0].index;
    let want = [
        "Preview",
        "Select in arranger",
        "Group selected...",
        "Rename, color and icon...",
        "Change color...",
        "Random color",
        "Change icon...",
        "Load sample...",
        "Edit sample...",
        "Chokes itself",
        "Clone",
        "Delete...",
    ];
    assert_eq!(
        labels(&pl::pick_menu(&app.state.session, audio, 0.0, 0.0)),
        want
    );
    // Select in playlist: every clip of the source.
    app.state.playlist.sel.clear();
    pl::run(&mut app, Cmd::Pick(PickCmd::SelectInPlaylist, auto));
    let of_auto: Vec<usize> = pl::clips(&app.state.session)
        .iter()
        .enumerate()
        .filter(|(_, c)| c.source == model::ClipSource::Channel(auto))
        .map(|(i, _)| i)
        .collect();
    assert!(!of_auto.is_empty());
    assert_eq!(app.state.playlist.sel, of_auto);
    // Clone: a channel "<name> #2" whose clip has the same curve and targets.
    let n = app.state.session.project.channels.len();
    let name = app
        .state
        .session
        .project
        .channel(auto)
        .and_then(|c| c.name.clone())
        .unwrap();
    pl::run(&mut app, Cmd::Pick(PickCmd::Clone, auto));
    assert_eq!(app.state.session.project.channels.len(), n + 1);
    let copy = app
        .state
        .session
        .project
        .channels
        .iter()
        .find(|c| c.name.as_deref() == Some(&format!("{name} #2")))
        .expect("the clone")
        .index;
    let (a, b) = (
        app.state.session.project.automation(auto).unwrap(),
        app.state.session.project.automation(copy).unwrap(),
    );
    assert_eq!((&a.points, &a.targets), (&b.points, &b.targets));
    // Delete asks first.
    pl::run(&mut app, Cmd::Pick(PickCmd::Delete, copy));
    assert!(app.state.rack.pending_delete.is_some() || app.state.rack.delete_now.is_some());
}

/// The channel window opens next to the rack until it is moved by hand, and where it was moved after that (spec:
/// ui/channel-rack.md "Left click").
#[test]
fn channel_window_reopens_where_it_was_moved() {
    let mut app = App::new(None);
    app.add_clip_channel(ChannelKind::Automation);
    let row = app.state.session.project.channels.len() - 1;
    assert!(
        app.state.shown(Win::Plugin),
        "an automation clip's channel window opens"
    );
    let beside = app.state.plugin_pos;
    app.state.hide(Win::Plugin);
    app.state.plugin_moved = true;
    app.state.plugin_pos = (beside.0 + 120.0, beside.1 + 40.0);
    app.open_channel_window(row);
    assert_eq!(
        app.state.plugin_pos,
        (beside.0 + 120.0, beside.1 + 40.0),
        "the channel window reopens where it was moved"
    );
}
