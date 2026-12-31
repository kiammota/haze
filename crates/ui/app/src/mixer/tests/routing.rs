// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// spec: ui/mixer.md §6.1 "Group, Layout and CPU entries": Separator toggles on the targets, one undo step; a group
/// runs from a separator to the next; Create group... names the track and puts separators around the selection;
/// Auto color group gives the group its first track's colour; Select ▸ Group selects it.
#[test]
fn group_entries_set_separators_and_act_on_the_group() {
    let mut a = app();
    assert_eq!(track_entry(&a, 3, "Separator"), (true, Cmd::Mixer(MCmd::Separator(3)), Mark::Check(false)));
    assert!(!track_entry(&a, 0, "Separator").0, "not on the master");
    assert!(!track_entry(&a, 3, "Auto color group").0, "no group yet");
    assert!(!track_entry(&a, 3, "Group").0, "Select ▸ Group: no group yet");
    assert_eq!(
        track_entry(&a, 3, "Compensate for master latency"),
        (false, Cmd::NotYet("Compensate for master latency"), Mark::Check(false))
    );
    let steps = a.state.session.history.at();
    run(&mut a, MCmd::Separator(3));
    assert!(track(&a.state.session, 3).unwrap().separator);
    assert_eq!(a.state.session.history.at(), steps + 1);
    assert_eq!(track_entry(&a, 3, "Separator").2, Mark::Check(true));
    assert_eq!(
        (group(&a.state.session, 2), group(&a.state.session, 3), group(&a.state.session, 16)),
        (None, Some(3..=16), Some(3..=16))
    );
    crate::history_ui::undo(&mut a.state);
    assert!(!track(&a.state.session, 3).unwrap().separator);

    // Create group... on 5 with 5 to 7 selected: the name box, then Enter.
    select(&mut a.state, 5, false);
    select(&mut a.state, 6, true);
    select(&mut a.state, 7, true);
    select(&mut a.state, 5, true);
    run(&mut a, MCmd::CreateGroup(5));
    let e = a.state.playlist.edit.as_ref().expect("the name box");
    assert_eq!((e.target, e.text.as_str()), (EditTarget::MixerGroup(5), ""));
    a.state.playlist.edit.as_mut().unwrap().text = "Drums".into();
    let steps = a.state.session.history.at();
    crate::playlist::commit_edit(&mut a.state);
    assert_eq!(name(&a.state.session, 5), "Drums");
    let seps: Vec<u16> =
        (1..=inserts(&a.state.session)).filter(|&t| track(&a.state.session, t).unwrap().separator).collect();
    assert_eq!(seps, vec![5, 8]);
    assert_eq!(group(&a.state.session, 6), Some(5..=7));
    assert_eq!(a.state.session.history.at(), steps + 1, "one step");

    // Auto color group: the first track's colour over the group; Select ▸ Group.
    let red = Rgb::new(200, 0, 0);
    track_mut(&mut a.state.session, 5).unwrap().color = Some(red);
    select(&mut a.state, 6, false);
    assert!(track_entry(&a, 6, "Auto color group").0);
    run(&mut a, MCmd::AutoColorGroup(6));
    let col = |a: &App, n: u16| track(&a.state.session, n).unwrap().color;
    assert_eq!((col(&a, 5), col(&a, 6), col(&a, 7), col(&a, 8)), (Some(red), Some(red), Some(red), None));
    assert_eq!(track_entry(&a, 6, "Group").1, Cmd::Mixer(MCmd::SelectGroup(6)));
    run(&mut a, MCmd::SelectGroup(6));
    assert_eq!((a.state.selected_mixer, a.state.mixer.sel.clone()), (6, vec![5, 6, 7]));
    // Esc in the name box changes nothing.
    run(&mut a, MCmd::CreateGroup(12));
    a.state.playlist.edit = None;
    assert!(!track(&a.state.session, 12).unwrap().separator);
}

#[test]
fn select_mute_solo() {
    let mut a = app();
    let n = inserts(&a.state.session);
    assert_eq!(n, 16, "default mixer shows Bus 1-16");
    hit(&mut a, MHit::Strip(3));
    assert_eq!(selected(&a.state), vec![3]);
    a.ctrl = true;
    hit(&mut a, MHit::Strip(5));
    a.ctrl = false;
    assert_eq!(selected(&a.state), vec![5, 3]);
    hit(&mut a, MHit::Strip(2));
    assert_eq!(selected(&a.state), vec![2]);
    hit(&mut a, MHit::Led(4));
    assert!(!track(&a.state.session, 4).unwrap().enabled);
    hit(&mut a, MHit::Led(4));
    assert!(track(&a.state.session, 4).unwrap().enabled);
    right(&mut a, MHit::Led(6));
    assert!(a.state.session.project.mixer.iter().all(|m| m.enabled == (m.index == 0 || m.index == 6)), "solo");
    right(&mut a, MHit::Led(6));
    assert!(a.state.session.project.mixer.iter().all(|m| m.enabled), "unsolo");
    a.shift = true;
    hit(&mut a, MHit::Strip(7));
    a.shift = false;
    assert_eq!(a.state.playlist.edit.as_ref().map(|e| e.target), None, "Shift+click does not open rename");
    assert_eq!(a.state.selected_mixer, 7);
    run(&mut a, MCmd::Rename(7));
    assert_eq!(a.state.playlist.edit.as_ref().map(|e| e.target), Some(EditTarget::MixerName(7)));
    a.state.playlist.edit.as_mut().unwrap().text = "Drums".into();
    crate::playlist::commit_edit(&mut a.state);
    assert_eq!(name(&a.state.session, 7), "Drums");
}

#[test]
fn routing() {
    let mut a = app();
    select(&mut a.state, 1, false);
    hit(&mut a, MHit::Route(5));
    assert_eq!(track(&a.state.session, 1).unwrap().routes, vec![0, 5]);
    assert_eq!(send(&a.state.session, 1, 5), Some(0.8));
    a.ctrl = true;
    hit(&mut a, MHit::Route(6));
    a.ctrl = false;
    assert_eq!(track(&a.state.session, 1).unwrap().routes, vec![6], "route only");
    a.shift = true;
    hit(&mut a, MHit::Route(7));
    a.shift = false;
    assert_eq!(send(&a.state.session, 1, 7), Some(0.0), "sidechain");
    hit(&mut a, MHit::Unroute(7));
    assert_eq!(send(&a.state.session, 1, 7), None);
    assert!(receives(&a.state.session, 6));
    // 6 -> 1 would loop.
    select(&mut a.state, 6, false);
    assert!(hit(&mut a, MHit::Route(1)).is_some_and(|m| m.contains("loop")));
    assert!(!track(&a.state.session, 6).unwrap().routes.contains(&1));
    assert_eq!(level_text("Volume", 0.8), "Volume: 100%  0.0dB  1.00");
    assert_eq!(level_text("To Bus 11", 0.0), "To Bus 11: 0%  -INFdB  0.00");
}

/// spec: audio/sidechain.md "Hosted plugins' input buses": Sidechain input ▸ lists None and the tracks routed into
/// the track, in track order, and writes the pick into the slot's wrapper state as FL does; an effect that is not
/// a wrapped plugin says so.
#[test]
fn sidechain_input_submenu() {
    use model::plugin_state::wrapper;
    let mut a = app();
    select(&mut a.state, 1, false);
    track_mut(&mut a.state.session, 3).unwrap().routes = vec![1];
    track_mut(&mut a.state.session, 2).unwrap().routes = vec![1, 0];
    track_mut(&mut a.state.session, 2).unwrap().name = Some("Kick".into());
    assert_eq!(inputs(&a.state.session, 1), [2, 3]);
    let plugin = model::PluginRef {
        format: "clap".into(),
        name: "Comp".into(),
        path: "C:/Comp.clap".into(),
        ..Default::default()
    };
    track_mut(&mut a.state.session, 1).unwrap().slots[0] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: wrapper::WRAPPER.into(),
        state: wrapper::encode(None, &plugin),
    });
    let labels = |a: &App| {
        sidechain_items(&a.state, 0)
            .iter()
            .map(|i| (i.label.to_string(), i.mark == Mark::Radio(true)))
            .collect::<Vec<_>>()
    };
    assert_eq!(labels(&a), [("None".into(), true), ("1. Kick".into(), false), ("2. Bus 3".into(), false)]);
    assert_eq!(run(&mut a, MCmd::SlotSidechain(0, 2)), None);
    let state = |a: &App| track(&a.state.session, 1).unwrap().slots[0].as_ref().unwrap().state.clone();
    assert_eq!(wrapper::input_ports(&state(&a)), [0, 2]);
    assert_eq!(wrapper::decode(&state(&a)), Some(plugin));
    assert!(labels(&a)[2].1);
    assert_eq!(crate::effect_ports::slot_ports(&a.state.session.project, 1, 0), (0, 2));
    track_mut(&mut a.state.session, 1).unwrap().slots[1] =
        Some(model::SlotPlugin { id: model::Id::NONE, name: "Fruity Limiter".into(), state: vec![] });
    assert!(run(&mut a, MCmd::SlotSidechain(1, 1)).is_some());
}

// spec: ui/mixer-track-commands.md §1
#[test]
fn route_to_free_track() {
    let mut a = app();
    // Kick 1, Clap 2, Hat 3, Snare 4, Pluck 5; Snare joins Kick on 1, Pluck uses the master.
    a.state.session.project.project_mut_for_test().channels[3].mixer_track = 1;
    a.state.session.project.project_mut_for_test().channels[4].mixer_track = 0;
    a.state.session.project.project_mut_for_test().channels[2].color = Some(Rgb::new(10, 20, 30));
    crate::rack::run(&mut a, crate::rack::RCmd::AssignFree(2));
    assert_eq!(a.state.session.project.channels[2].mixer_track, 3, "alone on its track: stays");
    assert_eq!(name(&a.state.session, 3), "Hat");
    assert_eq!(track(&a.state.session, 3).unwrap().color, Some(Rgb::new(10, 20, 30)));
    assert_eq!(a.state.selected_mixer, 3);
    crate::rack::run(&mut a, crate::rack::RCmd::AssignFree(3));
    assert_eq!(a.state.session.project.channels[3].mixer_track, 4, "shared: the lowest free insert");
    assert_eq!(name(&a.state.session, 4), "Snare");
    crate::rack::run(&mut a, crate::rack::RCmd::AssignFree(4));
    assert_eq!(a.state.session.project.channels[4].mixer_track, 5, "on the master: a free insert");
    assert_eq!(a.state.selected_mixer, 5);
    // No free insert left: a new track at the end.
    for (i, c) in a.state.session.project.project_mut_for_test().channels.iter_mut().enumerate() {
        c.mixer_track = if i == 0 { 1 } else { 1 + i as u16 };
    }
    // Channels on every insert, one more sharing Insert 1.
    let more: Vec<_> = (6..=16)
        .chain([1])
        .map(|t| model::Channel { mixer_track: t, ..a.state.session.project.channels[0].clone() })
        .collect();
    a.state.session.project.project_mut_for_test().channels.extend(more);
    let len = a.state.session.project.mixer.len();
    crate::rack::run(&mut a, crate::rack::RCmd::AssignFree(16));
    assert_eq!(a.state.session.project.mixer.len(), len + 1);
    assert_eq!(a.state.session.project.channels[16].mixer_track, 17);
}

// spec: ui/mixer-track-commands.md §2
#[test]
fn channel_routing() {
    let mut a = app();
    a.state.rack.sel = [0, 2].into_iter().collect();
    run(&mut a, MCmd::RouteChannels { dst: 14, spread: false });
    assert_eq!(a.state.session.project.channels[0].mixer_track, 14);
    assert_eq!(a.state.session.project.channels[2].mixer_track, 14);
    assert_eq!(name(&a.state.session, 14), "Kick", "named after the first channel");
    assert_eq!(name(&a.state.session, 3), "Bus 3", "the track left keeps its name");
    assert_eq!(a.state.selected_mixer, 14);
    a.state.rack.sel = [1, 3, 4].into_iter().collect();
    run(&mut a, MCmd::RouteChannels { dst: 15, spread: true });
    let tracks: Vec<u16> = a.state.session.project.channels.iter().map(|c| c.mixer_track).collect();
    assert_eq!(tracks, vec![14, 15, 14, 16, 5], "past the last insert the channel stays");
    assert_eq!((name(&a.state.session, 15), name(&a.state.session, 16)), ("Clap".to_string(), "Snare".to_string()));
    // Nothing selected in the rack: the piano roll's channel.
    a.state.rack.sel.clear();
    a.state.selected_channel = 4;
    run(&mut a, MCmd::RouteChannels { dst: 7, spread: false });
    assert_eq!(a.state.session.project.channels[4].mixer_track, 7);
}

// spec: ui/mixer-track-commands.md §3
#[test]
fn select_by_routing() {
    let mut a = app();
    a.state.session.project.project_mut_for_test().channels[3].mixer_track = 2;
    run(&mut a, MCmd::SelectChannels(2));
    assert_eq!(a.state.rack.sel.iter().copied().collect::<Vec<_>>(), vec![1, 3]);
    track_mut(&mut a.state.session, 5).unwrap().routes = vec![3];
    track_mut(&mut a.state.session, 6).unwrap().routes = vec![3];
    run(&mut a, MCmd::SelectSources(3));
    assert_eq!(a.state.mixer.sel, vec![5, 6]);
    assert_eq!(a.state.selected_mixer, 5);
    run(&mut a, MCmd::SelectDest(15));
    assert_eq!(a.state.mixer.sel, vec![0]);
    assert!(run(&mut a, MCmd::SelectSources(9)).is_some_and(|m| m.contains("No tracks")));
    run(&mut a, MCmd::SelectAll);
    assert_eq!(a.state.mixer.sel, (0..=16).collect::<Vec<u16>>());
}

// spec: ui/mixer-track-commands.md §5
#[test]
fn solo_and_alt_solo() {
    let mut a = app();
    track_mut(&mut a.state.session, 5).unwrap().routes = vec![3];
    let on = |a: &App| a.state.session.project.mixer.iter().filter(|m| m.enabled).map(|m| m.index).collect::<Vec<_>>();
    run(&mut a, MCmd::Solo(3));
    assert_eq!(on(&a), vec![0, 3, 5], "Solo keeps the track sending into 3");
    run(&mut a, MCmd::Solo(3));
    assert_eq!(on(&a).len(), a.state.session.project.mixer.len());
    run(&mut a, MCmd::AltSolo(3));
    assert_eq!(on(&a), vec![0, 3, 5]);
    run(&mut a, MCmd::AltSolo(3));
    assert_eq!(on(&a).len(), a.state.session.project.mixer.len());
    run(&mut a, MCmd::Solo(5));
    assert_eq!(on(&a), vec![0, 3, 5], "Solo keeps where 5 sends");
}

/// A soloed track that moves keeps its solo: unsolo there puts back the states from before it ("Restore previous
/// state after solo"), not all tracks on.
#[test]
fn a_moved_solo_restores_the_states_from_before() {
    crate::prefs::set_check(&crate::prefs::RESTORE_AFTER_SOLO, true);
    let mut a = app();
    session::edit::mixer::track_mut(&mut a.state.session, 4).unwrap().enabled = false;
    let off =
        |a: &App| a.state.session.project.mixer.iter().filter(|m| !m.enabled).map(|m| m.index).collect::<Vec<_>>();
    run(&mut a, MCmd::Solo(3));
    run(&mut a, MCmd::MoveLeft(3));
    assert!(
        session::edit::mixer::track(&a.state.session, 2).unwrap().enabled
            && !session::edit::mixer::track(&a.state.session, 3).unwrap().enabled,
        "the soloed track moved to 2"
    );
    run(&mut a, MCmd::Solo(2));
    assert_eq!(off(&a), vec![4], "the states from before the solo");
}

/// FL's measured group drags, in the percentages its hint shows (spec: ui/mixer.md §4): `kept` levels, the pressed
/// one's kept level and where it went, and where the others landed. The hint's whole percents go in, so 1 % either
/// way is as near as they say.
#[test]
fn group_fader_lands_where_fl_does() {
    for (kept, level, to, want) in [
        // Same dB each: Inserts 3 to 7, 3 down 40 px.
        (&[85.0, 70.0, 58.0, 40.0][..], 100.0, 94.0, &[79, 65, 53, 36][..]),
        // Each stops at the top on its own.
        (&[94.0, 65.0, 53.0, 36.0], 79.0, 125.0, &[125, 108, 94, 71]),
        // Three more drags from the same kept levels: the one at the top stays until the others have come down.
        (&[89.0, 60.0], 74.0, 125.0, &[125, 108]),
        (&[89.0, 60.0], 74.0, 116.0, &[125, 100]),
        (&[89.0, 60.0], 74.0, 108.0, &[123, 91]),
        (&[89.0, 60.0], 74.0, 100.0, &[115, 84]),
        // A group at -INF comes back from its kept levels.
        (&[116.0, 116.0], 11.0, 9.0, &[107, 107]),
        // Pressed at -INF and moved up: the others go to the top, and one at -INF stays.
        (&[94.0, 79.0, 65.0, 0.0], 0.0, 14.0, &[125, 125, 125, 0]),
    ] {
        let got: Vec<i64> =
            kept.iter().map(|&k| (group_fader(k * 0.008, level * 0.008, to * 0.008) * 125.0).round() as i64).collect();
        let near = got.iter().zip(want).all(|(g, w)| (g - w).abs() <= 1 && (*w > 0 || *g == 0));
        assert!(near, "{kept:?} with the pressed one from {level} to {to}: {got:?}, FL {want:?}");
    }
    assert_eq!(group_fader(0.5, 0.6, 0.0), 0.0, "the pressed one at -INF takes them there");
    assert_eq!(group_fader(0.5, 0.6, 0.6), 0.5, "back at the press point, exactly");
}

#[test]
fn shift_drag_selection_collective_move_and_reset_to_default() {
    let mut a = app();
    a.hits = (0..=8u16)
        .map(|n| crate::app::Hit {
            rect: ui::Rect::new(f32::from(n) * 40.0, 0.0, 40.0, 200.0),
            action: crate::app::Action::Mix(MHit::Strip(n)),
            hint: std::borrow::Cow::Borrowed(""),
            win: Some(crate::app::Win::Mixer),
            menu: 0,
            reveal: None,
        })
        .collect();

    // Shift + click on track 4 selects it without opening rename, and starts MixSweep.
    a.shift = true;
    a.mouse = (4.0 * 40.0 + 10.0, 50.0);
    a.act(crate::app::Action::Mix(MHit::Strip(4)));
    assert_eq!(a.state.playlist.edit.as_ref().map(|e| e.target), None);
    assert!(matches!(a.drag, Some(crate::app::Drag::MixSweep { from: 4 })));

    // Sweep right to track 6, then sweep left to track 2 (both directions).
    a.mouse_move(6.0 * 40.0 + 10.0, 50.0);
    a.mouse_move(2.0 * 40.0 + 10.0, 50.0);
    a.mouse_up();
    a.shift = false;
    let mut sel = selected(&a.state);
    sel.sort_unstable();
    assert_eq!(sel, vec![2, 3, 4, 5, 6], "selection preserved after release");

    // Set up properties, routing, and channel links on tracks 2 and 3, then select [2, 3] and move them right via Shift+Right.
    select(&mut a.state, 2, false);
    select(&mut a.state, 3, true);
    {
        let m2 = track_mut(&mut a.state.session, 2).unwrap();
        m2.name = Some("Kick".into());
        m2.color = Some(Rgb::new(0xa0, 0x40, 0x40));
        m2.volume = Some(0.5);
        m2.pan = Some(-0.25);
        m2.polarity = true;
        m2.eq[0][0] = 300;
        let m3 = track_mut(&mut a.state.session, 3).unwrap();
        m3.name = Some("Snare".into());
        m3.color = Some(Rgb::new(0x48, 0x6c, 0xa4));
        m3.volume = Some(0.6);
        m3.stereo_separation = Some(0.5);
        m3.swap = true;
        m3.routes = vec![0, 5];
        a.state.session.project.project_mut_for_test().channels[0].mixer_track = 2;
        crate::edit::playlist::put_icon(&mut a.state.session, crate::edit::playlist::IconOwner::Track(2), Some(crate::icon::Icon::Kick));
    }

    a.shift = true;
    assert!(key(&mut a, &crate::keys::Key::Named(crate::keys::NamedKey::ArrowRight), false, false));
    a.shift = false;
    assert_eq!((name(&a.state.session, 3), name(&a.state.session, 4)), ("Kick".into(), "Snare".into()));
    assert_eq!(a.state.session.project.channels[0].mixer_track, 3);
    let mut moved_sel = selected(&a.state);
    moved_sel.sort_unstable();
    assert_eq!(moved_sel, vec![3, 4], "selection follows moved tracks");

    // Undo collective move in one step.
    crate::history_ui::undo(&mut a.state);
    assert_eq!((name(&a.state.session, 2), name(&a.state.session, 3)), ("Kick".into(), "Snare".into()));
    assert_eq!(a.state.session.project.channels[0].mixer_track, 2);

    // Collective Reset selected track(s) to default on [2, 3].
    select(&mut a.state, 2, false);
    select(&mut a.state, 3, true);
    let steps = a.state.session.history.at();
    run(&mut a, MCmd::Reset(2));
    assert_eq!(a.state.session.history.at(), steps + 1, "one undo step for collective reset");
    for t in [2u16, 3u16] {
        let m = track(&a.state.session, t).unwrap();
        assert_eq!(m.name, None);
        assert_eq!(m.color, None);
        assert_eq!(m.volume, Some(0.8));
        assert_eq!(m.pan, Some(0.0));
        assert_eq!(m.stereo_separation, Some(0.0));
        assert!(!m.polarity && !m.swap);
        assert_eq!(m.routes, vec![0]);
        assert_eq!(m.eq, model::EQ_DEFAULT);
    }
    assert!(!crate::playlist::icons(&a.state.session.project).contains_key(&crate::edit::playlist::IconOwner::Track(2)));
    assert_eq!(a.state.session.project.channels[0].mixer_track, 2, "channel reference preserved");

    // Undo restores both tracks in one step; Redo resets them again.
    crate::history_ui::undo(&mut a.state);
    assert_eq!((name(&a.state.session, 2), name(&a.state.session, 3)), ("Kick".into(), "Snare".into()));
    crate::history_ui::redo(&mut a.state);
    assert_eq!((track(&a.state.session, 2).unwrap().name.as_deref(), track(&a.state.session, 3).unwrap().name.as_deref()), (None, None));

    // Single-track Reset to default.
    track_mut(&mut a.state.session, 5).unwrap().name = Some("Vox".into());
    select(&mut a.state, 5, false);
    run(&mut a, MCmd::Reset(5));
    assert_eq!(track(&a.state.session, 5).unwrap().name, None);
}
