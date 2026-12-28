// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// The slot menu's Presets section works as in the plugin's window menu: the list, Browse presets and Save preset
/// as... on the slot's plugin (§7.2).
#[test]
fn slot_menu_presets_act_on_the_slot() {
    let mut app = App::new(None);
    app.state.selected_mixer = 2;
    let key = crate::plugins::fx_key(2, 3);
    let m = slot_menu(&app, 3, 0.0, 0.0);
    let cmd =
        |label: &str| m.items.iter().find(|i| i.label == label && !i.head).map(|i| (i.enabled, i.cmd.clone())).unwrap();
    assert_eq!(cmd("Browse presets"), (true, Cmd::Preset(crate::presets::PCmd::Browse(key))));
    assert_eq!(cmd("Save preset as..."), (true, Cmd::Preset(crate::presets::PCmd::SaveAs(key))));
    let p = m.items.iter().find(|i| i.label == "Presets" && !i.head).unwrap();
    assert!(p.enabled, "a submenu of the plugin's presets (empty here: no plugin is hosted)");
}

/// Auto select linked modules (spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default template and
/// Startup project"): a plugin window selects its channel's insert (scrolled into view) or its slot's track.
#[test]
fn plugin_windows_select_their_mixer_track() {
    use crate::app::{Scroll, Win};
    let mut a = app();
    assert!(crate::prefs::check(&crate::prefs::AUTO_SELECT_LINKED), "on by default");
    // Snare (channel 3) is on Insert 4, as in the test FL was checked with.
    select(&mut a.state, 2, true);
    a.select_window_track(3);
    assert_eq!((a.state.selected_mixer, a.state.mixer.sel.clone()), (4, vec![]), "as a plain click on the insert");
    a.state.session.project.project_mut_for_test().channels[0].mixer_track = 0;
    a.select_window_track(0);
    assert_eq!(a.state.selected_mixer, 0, "a channel on the master selects the master");
    a.select_window_track(crate::plugins::fx_key(5, 2));
    assert_eq!(a.state.selected_mixer, 5, "an effect selects its slot's track");
    a.state.session.project.project_mut_for_test().channels[1].mixer_track = 40;
    a.select_window_track(1);
    assert_eq!(a.state.selected_mixer, 5, "no such track: nothing changes");
    // Scrolled into the mixer's view.
    let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let ws = &mut a.state.wins[Win::Mixer.slot().unwrap()];
    (ws.maxed, ws.rect) = (false, ui::Rect::new(100.0, 100.0, 560.0, 400.0));
    a.state.z = vec![Win::Mixer];
    a.paint(&mut c, None);
    let view = a.bar(Scroll::MixerX).expect("mixer scroll bar").view;
    let w = crate::views::mixer::STRIP_W;
    assert!(view < 16.0 * w, "the mixer shows part of the inserts");
    a.state.session.project.project_mut_for_test().channels[4].mixer_track = 16;
    a.select_window_track(4);
    assert_eq!(a.state.selected_mixer, 16);
    assert!((a.state.mixer_scroll + view - 16.0 * w).abs() < 0.5, "Bus 16 at the right edge: {}", a.state.mixer_scroll);
    a.select_window_track(2);
    assert_eq!((a.state.selected_mixer, a.state.mixer_scroll), (3, 2.0 * w), "Bus 3 at the left edge");
    a.select_window_track(0);
    assert_eq!((a.state.selected_mixer, a.state.mixer_scroll), (0, 2.0 * w), "the master does not scroll");
    // Off: the selection is left alone.
    crate::prefs::set_check(&crate::prefs::AUTO_SELECT_LINKED, false);
    a.select_window_track(3);
    assert_eq!(a.state.selected_mixer, 0);
}

#[test]
fn undoing_a_track_delete_puts_back_its_slots_colours_and_icons() {
    use crate::playlist::IconOwner;
    let mut a = app();
    let red = Rgb { r: 200, g: 0, b: 0 };
    crate::edit::mixer::set_slot_color(&mut a.state.session, 3, 0, Some(red));
    crate::edit::playlist::put_icon(&mut a.state.session, IconOwner::Track(3), Some(crate::icons::Icon::Star));
    run(&mut a, MCmd::Delete(2));
    assert_eq!(
        crate::mixer::slot_colors_of(&a.state.session.project).get(&(2, 0)),
        Some(&red),
        "the colour follows its track left"
    );
    crate::history_ui::undo(&mut a.state);
    assert_eq!(crate::mixer::slot_colors_of(&a.state.session.project).get(&(3, 0)), Some(&red));
    assert_eq!(crate::mixer::slot_colors_of(&a.state.session.project).get(&(2, 0)), None);
    assert_eq!(
        crate::playlist::icons(&a.state.session.project).get(&IconOwner::Track(3)),
        Some(&crate::icons::Icon::Star)
    );
    assert_eq!(crate::playlist::icons(&a.state.session.project).get(&IconOwner::Track(2)), None);
}

#[test]
fn slot_commands_without_plugins() {
    let mut a = app();
    a.state.session.plugins.effects = vec![crate::plugin_db::fake("Test FX", host::Kind::Effect)];
    select(&mut a.state, 2, false);
    run(&mut a, MCmd::AddEffect(0, 0));
    assert_eq!(slot_name(&a.state.session, 2, 0).as_deref(), Some("Test FX"));
    run(&mut a, MCmd::SlotMove(0, 1));
    assert_eq!(slot_name(&a.state.session, 2, 1).as_deref(), Some("Test FX"));
    hit(&mut a, MHit::SlotLed(1));
    assert!(!track(&a.state.session, 2).unwrap().slot_on[1]);
    run(&mut a, MCmd::SlotDelete(1));
    assert_eq!(slot_name(&a.state.session, 2, 1), None);
    assert!(a.state.session.fx_requests.iter().any(|r| matches!(r, FxReq::Create { track: 2, slot: 0, index: 0, .. })));
}

/// spec: audio/automation.md "Targets follow moves": an automation clip, a recorded pattern event, an initial value,
/// a controller link (and its controller in a slot) and the remote control links on a slot's or a track's settings
/// follow the slot moved, the track moved, tracks inserted before it and a track deleted before it; the undo of each
/// puts them back, and redo moves them again. A deleted track's targets go.
#[test]
fn automation_follows_moved_slots_and_tracks() {
    use crate::remote::Link;
    use crate::typein::Target as T;
    use model::target::{self, MIXER_PAN, MIXER_VOLUME, SLOT_MIX};
    let mut a = app();
    a.state.session.plugins.effects = vec![crate::plugin_db::fake("Test FX", host::Kind::Effect)];
    select(&mut a.state, 3, false);
    run(&mut a, MCmd::AddEffect(0, 0));
    crate::playlist::automation_channel(&mut a.state, target::slot_param(3, 0, 5), "FX", Vec::new());
    let p = a.state.session.project.project_mut_for_test();
    p.automations.last_mut().unwrap().targets.push(target::mixer(4, MIXER_VOLUME));
    p.patterns[0].controls.push(model::ControlPoint {
        id: model::Id::NONE,
        position: 0,
        kind: target::send(4, 5),
        value: 0,
    });
    p.init_controls.push(model::InitControl { head: 0, target: target::slot(3, 0, SLOT_MIX), value: 1 });
    p.controller_links.push(model::ControllerLink::new(0x7000 + 3 * 64 + 1, 0, target::mixer(4, MIXER_PAN)));
    crate::remote::set_links(
        &crate::settings_file::store(),
        &[
            Link::new(0, 20, T::Param(crate::plugins::fx_key(3, 0), 5)),
            Link::new(0, 21, T::Fader(4)),
            Link::new(0, 22, T::Knob(KnobId::SlotMix(3, 1))),
            Link::new(0, 23, T::Knob(KnobId::Send(4, 5))),
        ],
    );
    a.state.session.history.reset();
    // (clip targets, pattern event, initial value, controller link's source and target, remote links' targets)
    type Places = (Vec<u32>, Vec<u32>, Vec<u32>, Vec<(u16, u32)>, Vec<T>);
    let places = |a: &App| -> Places {
        let p = &a.state.session.project;
        (
            p.automations.last().unwrap().targets.clone(),
            p.patterns[0].controls.iter().map(|c| c.kind).collect(),
            p.init_controls.iter().map(|c| c.target).collect(),
            p.controller_links.iter().map(|l| (l.source(), l.target())).collect(),
            crate::remote::links(&crate::settings_file::store()).iter().map(|l| l.target).collect(),
        )
    };
    // Where everything is with tracks 3 and 4 (and 5, the send's destination) at `t3`, `t4`, `t5`, and track 3's
    // slots 0 and 1 at `k0`, `k1`.
    let at = |t3: u16, t4: u16, t5: u16, k0: u8, k1: u8| -> Places {
        (
            vec![target::slot_param(t3, k0, 5), target::mixer(t4, MIXER_VOLUME)],
            vec![target::send(t4, t5)],
            vec![target::slot(t3, k0, SLOT_MIX)],
            vec![(0x7000 + t3 * 64 + u16::from(k1), target::mixer(t4, MIXER_PAN))],
            vec![
                T::Param(crate::plugins::fx_key(t3, k0), 5),
                T::Fader(t4),
                T::Knob(KnobId::SlotMix(t3, k1)),
                T::Knob(KnobId::Send(t4, t5)),
            ],
        )
    };
    let start = at(3, 4, 5, 0, 1);
    assert_eq!(places(&a), start);

    // Move effect: slots 0 and 1 of track 3 swap.
    run(&mut a, MCmd::SlotMove(0, 1));
    assert_eq!(slot_name(&a.state.session, 3, 1).as_deref(), Some("Test FX"));
    assert_eq!(places(&a), at(3, 4, 5, 1, 0));
    crate::history_ui::undo(&mut a.state);
    assert_eq!(places(&a), start, "undo puts them back");
    crate::history_ui::redo(&mut a.state);
    assert_eq!(places(&a), at(3, 4, 5, 1, 0), "redo moves them again");
    crate::history_ui::undo(&mut a.state);

    // Move right: tracks 3 and 4 swap.
    run(&mut a, MCmd::MoveRight(3));
    assert_eq!(places(&a), at(4, 3, 5, 0, 1));
    crate::history_ui::undo(&mut a.state);
    assert_eq!(places(&a), start);

    // Insert multiple... before track 2: three tracks, one step.
    insert_many(&mut a.state, 2, "3");
    assert_eq!(places(&a), at(6, 7, 8, 0, 1));
    crate::history_ui::undo(&mut a.state);
    assert_eq!(places(&a), start, "one step puts back three moves");

    // Delete track 2: the later ones move one left.
    run(&mut a, MCmd::Delete(2));
    assert_eq!(places(&a), at(2, 3, 4, 0, 1));
    crate::history_ui::undo(&mut a.state);
    assert_eq!(places(&a), start);

    // Delete track 4: its targets go; the clip stays with track 3's.
    run(&mut a, MCmd::Delete(4));
    let (clip, events, init, ctl, links) = places(&a);
    assert_eq!(clip, [target::slot_param(3, 0, 5)]);
    assert_eq!((events, init, ctl), (vec![], vec![target::slot(3, 0, SLOT_MIX)], vec![]));
    assert_eq!(links, [T::Param(crate::plugins::fx_key(3, 0), 5), T::Knob(KnobId::SlotMix(3, 1))]);
    crate::history_ui::undo(&mut a.state);
    let (clip, events, init, ctl, _) = places(&a);
    assert_eq!((clip, events, init, ctl), (start.0, start.1, start.2, start.3), "the project's come back");
    crate::remote::set_links(&crate::settings_file::store(), &[]);
}

/// The container window follows its slot when its track moves, and so does the palette picking for it.
#[test]
fn the_container_window_follows_its_track() {
    let mut a = app();
    a.state.container.at = (3, 1);
    a.state.raise(crate::app::Win::Container);
    a.state.palette.track = Some(3);
    a.state.raise(crate::app::Win::PluginPalette);
    run(&mut a, MCmd::MoveLeft(3));
    assert_eq!((a.state.container.at, a.state.palette.track), ((2, 1), Some(2)));
    assert!(a.state.shown(crate::app::Win::Container) && a.state.shown(crate::app::Win::PluginPalette));
}

/// "Most recent" follows its effect's parameter when the effect's track moves.
#[test]
fn the_most_recent_parameter_follows_its_track() {
    use crate::params_ui::Tweak;
    let mut a = app();
    a.state.tweaks = vec![Tweak::Plugin { key: crate::plugins::fx_key(3, 1), index: 2 }];
    run(&mut a, MCmd::MoveLeft(3));
    a.mixer_requests();
    assert_eq!(a.state.tweaks, vec![Tweak::Plugin { key: crate::plugins::fx_key(2, 1), index: 2 }]);
}

/// Moved and deleted tracks take their effects to their new numbers through saves (spec: flp/events/mixer.md
/// "Removing tracks"): each slot's window record (event 212), marked here in the saved file with the track it was
/// saved on, follows its track, and the slots read back where the tracks went.
#[test]
fn moved_tracks_keep_their_effects_in_the_file() {
    use flp::{ChunkBody, Value};
    use model::SlotPlugin;
    let mut a = app();
    (a.state.session.file, a.state.session.path) = (None, None);
    let fx = |name: &str, s: u8| Some(SlotPlugin { id: model::Id::NONE, name: name.into(), state: vec![s; 4] });
    track_mut(&mut a.state.session, 2).unwrap().slots[0] = fx("Test FX", 2);
    track_mut(&mut a.state.session, 3).unwrap().slots[0] = fx("Test FX", 3);
    track_mut(&mut a.state.session, 4).unwrap().slots[1] = fx("Other FX", 4);
    let path = std::env::temp_dir().join(format!("lemon-mixer-moves-{}.hz", std::process::id()));
    let source = path.with_extension("flp");
    let saved = |a: &mut App| {
        a.save_to(path.clone());
        assert!(a.state.message.as_deref().is_some_and(|m| m.starts_with("Saved")), "{:?}", a.state.message);
    };
    // The mixer's slot records (after the first track record, event 236): track, slot and mark (byte 40, which
    // Haze does not read).
    let records = |path: &std::path::Path| {
        let file = session::project_io::read(path).unwrap().0;
        let ev = file.chunks.into_iter().find_map(|c| match c.body {
            ChunkBody::Events(e) => Some(e),
            _ => None,
        });
        let ev = ev.unwrap();
        let first = ev.iter().position(|e| e.id == 236).unwrap();
        let le = |d: &[u8], at: usize| u32::from_le_bytes(d[at..at + 4].try_into().unwrap());
        ev[first..]
            .iter()
            .filter(|e| e.id == 212)
            .filter_map(|e| e.data())
            .map(|d| (le(d, 0), le(d, 4), d[40]))
            .collect::<Vec<_>>()
    };
    saved(&mut a);
    let mut file = session::project_io::read(&path).unwrap().0;
    for c in &mut file.chunks {
        if let ChunkBody::Events(ev) = &mut c.body {
            for e in ev.iter_mut().filter(|e| e.id == 212) {
                if let Value::Var { data, .. } = &mut e.value {
                    data[40] = data[0];
                }
            }
        }
    }
    // Import a marked FLP fixture and save its edits to the HZ project.
    std::fs::write(&source, file.to_bytes().unwrap()).unwrap();
    assert_eq!(records(&source), vec![(2, 0, 2), (3, 0, 3), (4, 1, 4)]);
    let mut a = App::new(None);
    a.open_for_test(source.clone());
    run(&mut a, MCmd::MoveRight(2));
    saved(&mut a);
    assert_eq!(records(&path), vec![(2, 0, 3), (3, 0, 2), (4, 1, 4)], "2 and 3 swap places with their effects");
    // Saved over again (the file holds the tracks in their new order now): deleting 2 moves the later ones left.
    run(&mut a, MCmd::Delete(2));
    saved(&mut a);
    assert_eq!(records(&path), vec![(2, 0, 2), (3, 1, 4)]);
    let mut opened = App::new(None);
    opened.open_for_test(path.clone());
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&source);
    let slots = |t: u16| track(&opened.state.session, t).unwrap().slots.clone();
    assert_eq!((slots(2)[0].clone(), slots(3)[1].clone()), (fx("Test FX", 2), fx("Other FX", 4)));
    assert!(slots(4).iter().all(Option::is_none));
}

/// Open audio editor and record: a Tesla set up as an audio logger (On play, 5 minutes, Append, slaved, armed). An
/// empty Tesla on the track is used; one holding a sample is left alone for a new one (spec:
/// plugins/tesla/README.md "Recording into Tesla from Haze").
#[test]
fn open_audio_editor_and_record_sets_up_a_logger() {
    use haze_wave::state::{from_plugin_state, plugin_state, Saved, WHEN_ON_PLAY};
    let mut a = app();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    let logger =
        |b: &[u8]| from_plugin_state(b).map(|s| (s.rec.when, s.rec.max, s.rec.append, s.rec.slave, s.rec.armed));
    let want = Some((WHEN_ON_PLAY, 3, true, true, true));
    assert!(track_items(&a.state, 2).iter().any(|i| i.label == "Open audio editor and record" && i.enabled));
    run(&mut a, MCmd::AudioEditorRecord(2));
    let Some(FxReq::Create { track: 2, slot: 0, index, state: Some(st) }) =
        a.state.session.fx_requests.first().cloned()
    else {
        panic!("{:?}", a.state.session.fx_requests)
    };
    assert_eq!(logger(&st), want);
    // An empty Tesla already there (hosted with its defaults) is set up in place and shown.
    a.state.session.fx_requests.clear();
    a.state.session.plugins.create_effect(2, 0, index, None).unwrap();
    let key = crate::plugins::fx_key(2, 0);
    assert_eq!(logger(&a.state.session.plugins.state(key).unwrap()).map(|r| r.4), Some(false));
    run(&mut a, MCmd::AudioEditorRecord(2));
    assert_eq!(a.state.session.fx_requests, vec![FxReq::Show { track: 2, slot: 0 }]);
    assert_eq!(logger(&a.state.session.plugins.state(key).unwrap()), want);
    // One holding a sample: a new Tesla in the next free slot.
    a.state.session.fx_requests.clear();
    let sample =
        haze_wave::sample::Sample::from_channels(44100, vec![vec![0.5; 100]], haze_wave::sample::Format::Int16);
    assert!(a.state.session.plugins.set_state(key, &plugin_state(&Saved { sample, ..Saved::default() })));
    run(&mut a, MCmd::AudioEditorRecord(2));
    assert!(matches!(
        a.state.session.fx_requests.as_slice(),
        [FxReq::Create { track: 2, slot: 1, state: Some(_), .. }]
    ));
    assert_eq!(
        from_plugin_state(&a.state.session.plugins.state(key).unwrap()).map(|s| s.sample.frames()),
        Some(100),
        "left alone"
    );
}

/// Open audio editor adds a Tesla as one step that undo takes away, as FL's adds Edison ("insert effect plugin",
/// measured on FL 24.1.1); showing the track's Tesla again is no step.
#[test]
fn an_added_audio_editor_is_an_undo_step() {
    let mut a = app();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    let steps = a.state.session.history.at();
    run(&mut a, MCmd::AudioEditor(2));
    assert_eq!(teslas(&a.state.session), [(2, 0)]);
    assert_eq!(a.state.session.history.at(), steps + 1);
    run(&mut a, MCmd::AudioEditor(2));
    assert_eq!(a.state.session.history.at(), steps + 1, "shown again: no step");
    run(&mut a, MCmd::AudioEditorRecord(3));
    assert_eq!(a.state.session.history.at(), steps + 2);
    crate::history_ui::undo(&mut a.state);
    crate::history_ui::undo(&mut a.state);
    assert!(teslas(&a.state.session).is_empty());
}

/// Remove all (audio editor) instances, in Mixer options and TOOLS > Macros: every Tesla (a project's Edison slots
/// too) goes after a question; with none, a message (spec: plugins/tesla/README.md "Recording into Tesla from
/// Haze").
#[test]
fn remove_all_audio_editors_asks_first() {
    let mut a = app();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    let label = "Remove all audio editor instances";
    assert!(options_menu(&a.state, 0.0, 0.0).items.iter().any(|i| i.label == label && i.enabled));
    assert_eq!(run(&mut a, MCmd::RemoveTeslas).as_deref(), Some("No audio editors in the mixer"));
    a.audio_editor(0, false);
    a.audio_editor(3, false);
    track_mut(&mut a.state.session, 4).unwrap().slots[2] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: crate::plugins::EDISON_FILE_NAME.into(),
        state: Vec::new(),
    });
    a.state.session.fx_requests.clear();
    assert_eq!(run(&mut a, MCmd::RemoveTeslas), None);
    let Some(Popup { items, .. }) = a.state.playlist.popup.clone() else { panic!("no question") };
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_ref()).collect();
    assert_eq!(labels, ["Remove 3 audio editors? Their audio is lost.", "Remove", "Cancel"]);
    assert_eq!(teslas(&a.state.session).len(), 3, "nothing goes before the answer");
    assert_eq!(run(&mut a, MCmd::RemoveTeslasNow).as_deref(), Some("Removed 3 audio editors"));
    assert!(teslas(&a.state.session).is_empty());
    assert_eq!(a.state.session.fx_requests.iter().filter(|r| matches!(r, FxReq::Delete { .. })).count(), 3);
    use crate::views::menus::{item_at, PROJECT_MENU, REMOVE_HAZE_WAVES_LABEL};
    let i = (0..200)
        .find(|&i| item_at(PROJECT_MENU, i).is_some_and(|it| it.label == REMOVE_HAZE_WAVES_LABEL))
        .expect("in PROJECT");
    a.menu_item(PROJECT_MENU, i);
    assert_eq!(a.state.message.as_deref(), Some("No audio editors in the mixer"));
}

/// The slot menu's Change color... and Random color (Haze's design): the slot gets a colour (Default clears
/// it), which moves with the slot and goes with its plugin.
#[test]
fn slot_colors_follow_the_slot() {
    let mut a = app();
    a.state.session.plugins.effects = vec![crate::plugin_db::fake("Test FX", host::Kind::Effect)];
    select(&mut a.state, 2, false);
    run(&mut a, MCmd::AddEffect(0, 0));
    let m = slot_menu(&a, 0, 0.0, 0.0);
    let entry = |label: &str| m.items.iter().find(|i| i.label == label).unwrap().clone();
    let change = entry("Change color...");
    assert!(change.enabled && entry("Random color").enabled);
    assert_eq!(change.children[0].cmd, Cmd::Mixer(MCmd::SlotColor(0, None)));
    let red = Rgb::new(0xc8, 0x50, 0x4a);
    assert_eq!(
        (change.children[1].label.as_ref(), &change.children[1].cmd),
        ("Red", &Cmd::Mixer(MCmd::SlotColor(0, Some(red))))
    );
    run(&mut a, MCmd::SlotColor(0, Some(red)));
    assert_eq!(slot_color(&a.state.session, 2, 0), Some(red));
    run(&mut a, MCmd::SlotMove(0, 1));
    assert_eq!(
        (slot_color(&a.state.session, 2, 0), slot_color(&a.state.session, 2, 1)),
        (None, Some(red)),
        "moves with the slot"
    );
    run(&mut a, MCmd::MoveRight(2));
    assert_eq!(slot_color(&a.state.session, 3, 1), Some(red), "and with its track");
    select(&mut a.state, 3, false);
    run(&mut a, MCmd::SlotColor(1, None));
    assert_eq!(slot_color(&a.state.session, 3, 1), None, "Default");
    run(&mut a, MCmd::SlotRandomColor(1));
    assert!(slot_color(&a.state.session, 3, 1).is_some());
    run(&mut a, MCmd::SlotDelete(1));
    assert_eq!(slot_color(&a.state.session, 3, 1), None, "goes with the plugin");
    assert!(crate::mixer::slot_colors_of(&a.state.session.project).is_empty());
}

/// Change icon... on the track menu and the slot menu (Haze's design, session only): the icon moves with its
/// track and slot and goes with a deleted track; the slot menu's Link all parameters... opens the link box.
#[test]
fn icons_follow_tracks_and_slots() {
    use crate::icons::Icon;
    use crate::playlist::TRACK_ICON_KEY;
    let mut a = app();
    a.state.session.plugins.effects = vec![crate::plugin_db::fake("Test FX", host::Kind::Effect)];
    select(&mut a.state, 2, false);
    run(&mut a, MCmd::AddEffect(0, 0));
    let pick = |m: &Popup, label: &str| {
        let e = m.items.iter().find(|i| i.label == "Change icon...").unwrap();
        assert!(e.enabled);
        e.children.iter().find(|i| i.label == label).unwrap().cmd.clone()
    };
    let icon = |a: &App, key: usize| crate::playlist::window_icon(&a.state.session.project, key);
    let star = pick(&track_menu(&a.state, 2, 0.0, 0.0), "Star");
    crate::playlist::run(&mut a, star);
    let keys = pick(&slot_menu(&a, 0, 0.0, 0.0), "Keys");
    crate::playlist::run(&mut a, keys);
    assert_eq!(
        (icon(&a, TRACK_ICON_KEY + 2), icon(&a, crate::plugins::fx_key(2, 0))),
        (Some(Icon::Star), Some(Icon::PianoRoll))
    );
    let link = slot_menu(&a, 0, 0.0, 0.0).items.into_iter().find(|i| i.label == "Link all parameters...").unwrap();
    assert_eq!(
        (link.enabled, link.cmd),
        (true, Cmd::Remote(crate::remote::RCmd::LinkAll(crate::plugins::fx_key(2, 0))))
    );
    run(&mut a, MCmd::SlotMove(0, 1));
    assert_eq!(
        (icon(&a, crate::plugins::fx_key(2, 0)), icon(&a, crate::plugins::fx_key(2, 1))),
        (None, Some(Icon::PianoRoll)),
        "moves with the slot"
    );
    run(&mut a, MCmd::MoveRight(2));
    assert_eq!(
        (icon(&a, TRACK_ICON_KEY + 2), icon(&a, TRACK_ICON_KEY + 3)),
        (None, Some(Icon::Star)),
        "and with its track"
    );
    assert_eq!(icon(&a, crate::plugins::fx_key(3, 1)), Some(Icon::PianoRoll));
    run(&mut a, MCmd::Delete(3));
    assert!(crate::playlist::icons(&a.state.session.project).is_empty(), "a deleted track takes its icons");
}

/// The slot menu's CPU entries are the plugin's switches, as in its window menu, one undo step each (spec:
/// audio/auto-bypass.md); Switch auto-bypass for all plugins (Options, TOOLS, the instrument rack's options menu)
/// turns every plugin's Auto-bypass when silent on when one is off, and all of them off when all are on.
#[test]
fn auto_bypass_switches_per_slot_and_for_all() {
    let mut a = app();
    a.state.session.plugins.effects = vec![crate::plugin_db::fake("Test FX", host::Kind::Effect)];
    select(&mut a.state, 2, false);
    run(&mut a, MCmd::AddEffect(0, 0));
    run(&mut a, MCmd::AddEffect(1, 0));
    let key = crate::plugins::fx_key(2, 0);
    let entry = |a: &App, label: &str| {
        let m = slot_menu(a, 0, 0.0, 0.0);
        m.items
            .iter()
            .find(|i| i.label == label && !i.head)
            .map(|i| (i.enabled, i.mark, i.cmd.clone()))
            .unwrap()
    };
    assert_eq!(
        entry(&a, "Auto-bypass when silent"),
        (true, Mark::Check(false), Cmd::PluginCpu(key, true)),
        "new slots start off"
    );
    assert_eq!(entry(&a, "Allow threaded processing"), (true, Mark::Check(true), Cmd::PluginCpu(key, false)));
    crate::playlist::run(&mut a, Cmd::PluginCpu(key, true));
    assert_eq!(entry(&a, "Auto-bypass when silent").1, Mark::Check(true));
    let smart = |a: &App, k: usize| track(&a.state.session, 2).unwrap().slot_cpu[k].smart_disable;
    assert!(smart(&a, 0) && !smart(&a, 1), "only that slot");
    crate::history_ui::undo(&mut a.state);
    assert!(!smart(&a, 0), "one undo step");
    crate::playlist::run(&mut a, Cmd::PluginCpu(key, false));
    assert_eq!(entry(&a, "Allow threaded processing").1, Mark::Check(false));
    // Options > Switch auto-bypass for all plugins: the slots and the plugin channels.
    let find = |m: Popup| {
        m.items.iter().find(|i| i.label == AUTO_BYPASS_ALL_LABEL).map(|i| (i.enabled, i.cmd.clone())).unwrap()
    };
    assert_eq!(find(options_menu(&a.state, 0.0, 0.0)), (true, Cmd::Mixer(MCmd::AutoBypassAll)));
    a.state.session.project.project_mut_for_test().channels[0].kind = model::ChannelKind::Plugin;
    crate::playlist::run(&mut a, Cmd::PluginCpu(key, true));
    run(&mut a, MCmd::AutoBypassAll);
    assert!(
        smart(&a, 0) && smart(&a, 1) && a.state.session.project.channels[0].misc.cpu.smart_disable,
        "one off: all on"
    );
    assert!(!track(&a.state.session, 2).unwrap().slot_cpu[2].smart_disable, "an empty slot stays as it is");
    run(&mut a, MCmd::AutoBypassAll);
    assert!(
        !smart(&a, 0) && !smart(&a, 1) && !a.state.session.project.channels[0].misc.cpu.smart_disable,
        "all on: all off"
    );
    crate::history_ui::undo(&mut a.state);
    assert!(smart(&a, 0) && smart(&a, 1), "one undo step");
    // The instrument rack's options menu runs the same command.
    assert_eq!(find(crate::rack::options_menu(&a.state, 0.0, 0.0)), (true, Cmd::Mixer(MCmd::AutoBypassAll)));
    // TOOLS > Switch auto-bypass for all plugins.
    use crate::views::menus::{self, MENUS, PROJECT_MENU};
    let items: Vec<_> = MENUS[PROJECT_MENU].cols.iter().flat_map(|(_, items)| items.iter()).collect();
    let i = items.iter().position(|it| it.label == AUTO_BYPASS_ALL_LABEL).unwrap();
    assert!(menus::works(PROJECT_MENU, items[i]));
    a.menu_item(PROJECT_MENU, i);
    assert!(!smart(&a, 0) && !smart(&a, 1), "TOOLS: all on, so all off");
}

/// The slot menu's Help (Haze's design): a retained Haze effect opens its wiki page, as does a container; a plugin
/// naming no page says so.
#[test]
fn slot_help_opens_the_plugins_page() {
    let mut a = app();
    a.state.session.plugins.effects = vec![crate::plugin_db::fake("Test FX", host::Kind::Effect)];
    select(&mut a.state, 2, false);
    run(&mut a, MCmd::AddEffect(0, 0));
    track_mut(&mut a.state.session, 2).unwrap().slots[1] = Some(crate::plugins::new_slot(crate::plugins::HAZE_COMP));
    let help = slot_menu(&a, 0, 0.0, 0.0)
        .items
        .iter()
        .find(|i| i.label == "Help")
        .map(|i| (i.enabled, i.cmd.clone()))
        .unwrap();
    assert_eq!(help, (true, Cmd::Mixer(MCmd::SlotHelp(0))));
    assert_eq!(run(&mut a, MCmd::SlotHelp(0)).as_deref(), Some("Test FX has no help page"));
    assert_eq!(
        run(&mut a, MCmd::SlotHelp(1)),
        Some(format!("Opening {}", crate::help_links::plugin_page(crate::plugins::HAZE_COMP)))
    );
    track_mut(&mut a.state.session, 2).unwrap().slots[1] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: crate::container::CONTAINER.into(),
        state: crate::container::encode(&[]),
    });
    assert_eq!(
        run(&mut a, MCmd::SlotHelp(1)),
        Some(format!("Opening {}", crate::help_links::plugin_page(crate::container::CONTAINER)))
    );
}

#[test]
fn extensible_slots_independent_per_track_scroll_add_and_undo() {
    use crate::app::{Action, Scroll, Win};
    let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut a = app();
    a.state.session.plugins.effects = vec![
        crate::plugin_db::fake("Comp A", host::Kind::Effect),
        crate::plugin_db::fake("Comp B", host::Kind::Effect),
    ];
    a.state.z = vec![Win::Mixer];
    select(&mut a.state, 0, false);
    a.invalidate();
    a.paint(&mut c, None);

    // 30 initial slots with preserved height/pitch; 10 visible in the viewport initially.
    let rect_of = |a: &App, act: &Action| -> Option<ui::Rect> {
        a.hits.iter().rev().find(|h| &h.action == act).map(|h| h.rect)
    };
    assert_eq!(track(&a.state.session, 0).unwrap().slots.len(), 30);
    let r0 = rect_of(&a, &Action::Mix(MHit::SlotName(0))).expect("slot 0 visible");
    let r1 = rect_of(&a, &Action::Mix(MHit::SlotName(1))).expect("slot 1 visible");
    assert!((r0.h - 28.0).abs() < 0.01 && ((r1.y - r0.y) - 33.0).abs() < 0.01, "slot dimensions preserved");
    assert!(rect_of(&a, &Action::Mix(MHit::SlotName(29))).is_none(), "slot 30 is scrolled out initially");

    // Mouse wheel over an empty slot scrolls vertically without moving effects.
    a.mouse_move(r0.cx(), r0.cy());
    a.wheel(0.0, -2.0, false, false);
    assert!(a.state.mixer.slot_scroll(0) > 0.0, "wheel over empty slot scrolls down");

    // Scroll track 0 down to the end: '+' button becomes visible and adds slots beyond 30.
    let bar = a.bar(Scroll::MixerSlots).expect("mixer slots scrollbar");
    a.scroll_set(Scroll::MixerSlots, bar.max);
    a.invalidate();
    a.paint(&mut c, None);
    let add_r = rect_of(&a, &Action::Mix(MHit::AddSlot)).expect("add slot button visible at bottom");
    assert!(rect_of(&a, &Action::Mix(MHit::SlotName(29))).is_some(), "slot 30 visible near bottom");
    a.mouse_move(add_r.cx(), add_r.cy());
    a.mouse_down();
    a.mouse_up();
    assert_eq!(a.state.session.history.newest_done(), Some("Add effect slot"));
    assert_eq!(track(&a.state.session, 0).unwrap().slots.len(), 31, "clicked '+' added slot 31");
    assert_eq!(track(&a.state.session, 1).unwrap().slots.len(), 30, "other tracks keep independent slot count");

    // Switch to track 1: independent scroll position stays at 0 while track 0 remains scrolled.
    select(&mut a.state, 1, false);
    assert_eq!(a.state.mixer.slot_scroll(1), 0.0);
    assert!(a.state.mixer.slot_scroll(0) > 0.0);
    a.invalidate();
    a.paint(&mut c, None);
    assert!(rect_of(&a, &Action::Mix(MHit::SlotName(0))).is_some(), "track 1 starts at slot 1");

    // Switch back to track 0, add & move & toggle & delete an effect in slot 30, and test Undo/Redo.
    select(&mut a.state, 0, false);
    a.invalidate();
    a.paint(&mut c, None);
    run(&mut a, MCmd::AddEffect(30, 0));
    assert_eq!(slot_name(&a.state.session, 0, 30).as_deref(), Some("Comp A"));
    run(&mut a, MCmd::SlotMove(30, -1));
    assert_eq!(slot_name(&a.state.session, 0, 29).as_deref(), Some("Comp A"));
    hit(&mut a, MHit::SlotLed(29));
    assert!(!track(&a.state.session, 0).unwrap().slot_on(29));
    run(&mut a, MCmd::AddEffect(29, 1));
    assert_eq!(slot_name(&a.state.session, 0, 29).as_deref(), Some("Comp B"));
    run(&mut a, MCmd::SlotDelete(29));
    assert_eq!(slot_name(&a.state.session, 0, 29), None);

    // Undo back to clean 30-slot state, then Redo back to 31 slots.
    while crate::history_ui::undo(&mut a.state).is_some() {}
    assert_eq!(track(&a.state.session, 0).unwrap().slots.len(), 30);
    crate::history_ui::redo(&mut a.state);
    assert_eq!(track(&a.state.session, 0).unwrap().slots.len(), 31);
}
