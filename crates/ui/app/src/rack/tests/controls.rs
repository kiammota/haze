// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// A knob's Edit automation clip... is greyed until a clip drives the control, then shows that clip (§19, as on a
/// plugin parameter).
#[test]
fn knob_menu_edit_automation_clip_follows_a_clip() {
    let mut app = App::new(None);
    let knob = crate::knobs::KnobId::ChanVol(0);
    let auto = app.automation_target(&crate::app::Action::Knob(knob));
    let edit = |app: &App| {
        let m = knob_menu(&app.state, knob, app.automation_target(&crate::app::Action::Knob(knob)), 0.0, 0.0);
        m.items.iter().find(|i| i.label == "Edit automation clip...").map(|i| (i.enabled, i.cmd.clone())).unwrap()
    };
    assert_eq!(edit(&app), (false, Cmd::Nothing));
    let (tgt, name, v) = auto.expect("the volume knob is automatable");
    crate::playlist::run(&mut app, Cmd::CreateAutomation(tgt, name, v));
    let ch = app.state.session.project.channels.last().unwrap().index;
    assert_eq!(edit(&app), (true, Cmd::Param(crate::params::PCmd::EditClip(ch))));
}

/// A knob's Set... lists the default and five fixed positions with the knob's text; one sets the knob as one undo
/// step, and the radio mark follows the value.
#[test]
fn knob_menu_set_values() {
    let mut app = App::new(None);
    let knob = crate::knobs::KnobId::ChanPan(0);
    let set = |app: &App| {
        let m = knob_menu(&app.state, knob, None, 0.0, 0.0);
        m.items.iter().find(|i| i.label == "Set...").map(|i| i.children.clone()).unwrap()
    };
    let items = set(&app);
    let labels: Vec<_> = items.iter().map(|i| i.label.to_string()).collect();
    assert_eq!(labels[0], "Default (Centered)", "{labels:?}");
    assert_eq!(
        &labels[2..],
        ["Minimum (100% left)", "25% (50% left)", "50% (Centered)", "75% (50% right)", "Maximum (100% right)"]
    );
    assert_eq!(items.iter().filter(|i| i.mark == Mark::Radio(true)).count(), 2, "Default and 50% both match");
    let Cmd::Rack(c) = items[6].cmd.clone() else { panic!("{:?}", items[6].cmd) };
    run(&mut app, c);
    assert_eq!(app.state.knob(knob), 1.0);
    assert_eq!(set(&app).iter().position(|i| i.mark == Mark::Radio(true)), Some(6));
    crate::history_ui::undo(&mut app.state);
    assert_eq!(app.state.knob(knob), 0.5, "one undo step");
}

/// The mixer box's and the LED's Type in value... open the value box on them (Haze's design): a track number
/// or "Master", "On" or "Off", each one undo step; text it cannot read leaves the value.
#[test]
fn mixer_box_and_led_type_in_value() {
    use crate::typein::Target;
    use crate::typein_ui::text;
    use crate::typein_ui::accept;
    use crate::typein_ui::caption;
    let mut app = App::new(None);
    let type_in =
        |m: Popup| m.items.iter().find(|i| i.label == "Enter value...").map(|i| (i.enabled, i.cmd.clone())).unwrap();
    assert_eq!(type_in(mixer_menu(&app.state, 0, None, 0.0, 0.0)), (true, Cmd::TypeIn(Target::RackTrack(0))));
    assert_eq!(type_in(led_menu(&app.state, 1, None, 0.0, 0.0)), (true, Cmd::TypeIn(Target::RackLed(1))));

    let (box_, led) = (Target::RackTrack(0), Target::RackLed(1));
    let track = |app: &App| app.state.session.project.channels[0].mixer_track;
    assert_eq!(caption(&app.state, box_), "Value for Target mixer track");
    assert_eq!(text(&app.state, box_, false), format!("Bus {}", track(&app)));
    let before = track(&app);
    accept(&mut app.state, box_, false, "Bus 3");
    assert_eq!(track(&app), 3);
    accept(&mut app.state, box_, false, "master");
    assert_eq!((track(&app), text(&app.state, box_, false).as_str()), (0, "Master"));
    accept(&mut app.state, box_, false, "7");
    accept(&mut app.state, box_, false, "abc");
    assert_eq!(track(&app), 7, "unreadable text leaves it");
    accept(&mut app.state, box_, false, "100000");
    assert_eq!(track(&app), crate::mixer::max_insert(&app.state.session.project), "clamped to the last insert");
    crate::history_ui::undo(&mut app.state);
    assert_eq!(track(&app), 7, "one undo step each");
    for _ in 0..3 {
        crate::history_ui::undo(&mut app.state);
    }
    assert_eq!(track(&app), before);

    let on = |app: &App| app.state.session.project.channels[1].enabled;
    assert_eq!((on(&app), text(&app.state, led, false).as_str()), (true, "On"));
    accept(&mut app.state, led, false, "off");
    assert!(!on(&app));
    accept(&mut app.state, led, false, "1");
    assert!(on(&app));
    accept(&mut app.state, led, false, "muted");
    assert_eq!((on(&app), text(&app.state, led, false).as_str()), (false, "Off"));
    crate::history_ui::undo(&mut app.state);
    assert!(on(&app));
}

/// The mixer box's and the LED's Copy value, Paste value and Set... (Haze's design): the position over the
/// inserts or the LED's 0 / 1 is copied, pasted onto another row, and Set... lists the default and fixed values.
#[test]
fn mixer_box_and_led_copy_paste_set() {
    use crate::typein::Target;
    let mut app = App::new(None);
    let find = |m: &Popup, label: &str| m.items.iter().find(|i| i.label.starts_with(label)).cloned().unwrap();
    let cmd = |i: &PItem| match i.cmd.clone() {
        Cmd::Rack(c) => c,
        c => panic!("{c:?}"),
    };
    app.state.session.project.project_mut_for_test().channels[0].mixer_track = 4;
    let m = mixer_menu(&app.state, 0, None, 0.0, 0.0);
    assert!(find(&m, "Copy value").enabled && !find(&m, "Paste value").enabled);
    run(&mut app, cmd(&find(&m, "Copy value")));
    let m = mixer_menu(&app.state, 2, None, 0.0, 0.0);
    run(&mut app, cmd(&find(&m, "Paste value")));
    assert_eq!(app.state.session.project.channels[2].mixer_track, 4);

    let set = find(&mixer_menu(&app.state, 2, None, 0.0, 0.0), "Set...").children;
    let labels: Vec<_> = set.iter().map(|i| i.label.to_string()).collect();
    let max = crate::mixer::max_insert(&app.state.session.project);
    let default = (app.state.session.project.channels[2].index + 1).min(max);
    assert_eq!(labels[0], format!("Default (Bus {default})"));
    assert_eq!(labels[2], "Minimum (Master)");
    assert_eq!(labels[6], format!("Maximum (Bus {max})"));
    run(&mut app, cmd(&set[2]));
    assert_eq!(app.state.session.project.channels[2].mixer_track, 0);
    let set = find(&mixer_menu(&app.state, 2, None, 0.0, 0.0), "Set...").children;
    assert_eq!(set.iter().position(|i| i.mark == Mark::Radio(true)), Some(2));
    crate::history_ui::undo(&mut app.state);
    assert_eq!(app.state.session.project.channels[2].mixer_track, 4, "one undo step");

    // The LED: Set... ▸ Off mutes; a copied off pastes as off.
    let set = find(&led_menu(&app.state, 1, None, 0.0, 0.0), "Set...").children;
    let labels: Vec<_> = set.iter().map(|i| i.label.to_string()).collect();
    assert_eq!(labels, ["Default (On)", "", "Off", "On"]);
    run(&mut app, cmd(&set[2]));
    assert!(!app.state.session.project.channels[1].enabled);
    run(&mut app, RCmd::CopyBox(Target::RackLed(1)));
    assert_eq!(app.state.value_clip, Some(0.0));
    run(&mut app, RCmd::PasteBox(Target::RackLed(3)));
    assert!(!app.state.session.project.channels[3].enabled);
}

/// Multilink's controls waiting for their controller follow their channel or mixer track when it moves.
#[test]
fn multilink_waiting_controls_follow_their_place() {
    use crate::typein::Target as T;
    let mut app = App::new(None);
    app.state.multilink.queue = [T::Knob(KnobId::ChanVol(2)), T::Fader(3)].into();
    app.state.rack.select_only(2);
    move_selected(&mut app, -1);
    crate::mixer::run(&mut app, crate::mixer::MCmd::MoveLeft(3));
    assert_eq!(app.state.multilink.queue, [T::Knob(KnobId::ChanVol(1)), T::Fader(2)]);
}

/// The knob, mixer box and LED menus' Automation and Remote control groups (§19, Haze's design): Edit
/// automation in piano roll opens the piano roll on the knob's channel lane, its event panel brought back; the swing
/// knob takes a song start value (the main swing, 0..128); the mixer box and the LED link to a controller, which
/// moves the box over Master..last insert and switches the channel at its middle. What stays greyed is listed.
#[test]
fn automation_and_remote_groups_of_the_rack_menus() {
    use crate::app::Action;
    use crate::typein::Target;
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    app.state.session.control.settle(app.state.session.project.project_mut_for_test());
    let menu = |app: &App, which: u8| match which {
        0 => knob_menu(
            &app.state,
            KnobId::ChanVol(1),
            app.automation_target(&Action::Knob(KnobId::ChanVol(1))),
            0.0,
            0.0,
        ),
        1 => knob_menu(
            &app.state,
            KnobId::ChanPan(1),
            app.automation_target(&Action::Knob(KnobId::ChanPan(1))),
            0.0,
            0.0,
        ),
        2 => knob_menu(&app.state, KnobId::Swing, app.automation_target(&Action::Knob(KnobId::Swing)), 0.0, 0.0),
        3 => mixer_menu(&app.state, 1, app.automation_target(&Action::RackMixer(1)), 0.0, 0.0),
        _ => led_menu(&app.state, 1, app.automation_target(&Action::ChannelEnable(1)), 0.0, 0.0),
    };
    let entry = |app: &App, which: u8, label: &str| {
        menu(app, which).items.into_iter().find(|i| i.label == label).unwrap_or_else(|| panic!("{label}"))
    };

    // Edit automation in piano roll: the channel's lane, a collapsed event panel opened again.
    app.state.piano.split = app.state.piano.split.toggled();
    assert!(app.state.piano.split.panel_collapsed());
    for (which, lane) in [(0, crate::piano::Lane::ChanVolume), (1, crate::piano::Lane::ChanPan)] {
        let item = entry(&app, which, "Edit automation in piano roll");
        assert!(item.enabled);
        crate::playlist::run(&mut app, item.cmd);
        assert!(app.state.shown(Win::PianoRoll));
        assert_eq!((app.state.selected_channel, app.state.piano.lane), (1, lane));
        assert!(!app.state.piano.split.panel_collapsed());
    }

    // The swing knob's start value: the project's main swing, one undo step; Remove start value takes it out.
    app.state.session.project.project_mut_for_test().swing = Some(32);
    let init = entry(&app, 2, crate::init::INIT_LABEL);
    assert!(init.enabled && init.mark == Mark::Check(false));
    crate::playlist::run(&mut app, init.cmd);
    assert_eq!(crate::init::entry(&app.state.session, target::MAIN_SWING).map(|c| c.value), Some(32));
    assert_eq!(entry(&app, 2, crate::init::INIT_LABEL).mark, Mark::Check(true));
    app.state.session.project.project_mut_for_test().swing = Some(100);
    app.state.set_song_mode(true);
    assert!(crate::init::apply(&mut app.state.session));
    assert_eq!(app.state.session.project.swing, Some(32), "the song starts with it");
    let delete = entry(&app, 2, crate::init::DELETE_LABEL);
    assert!(delete.enabled);
    crate::playlist::run(&mut app, delete.cmd);
    assert!(!crate::init::listed(&app.state.session, target::MAIN_SWING));

    // MIDI learn... on the mixer box and the LED: the link box, then the controller drives them.
    crate::remote::set_links(&crate::settings_file::store(), &[]);
    for (which, t) in [(3, Target::RackTrack(1)), (4, Target::RackLed(1))] {
        let learn = entry(&app, which, "MIDI learn...");
        assert!(learn.enabled);
        crate::playlist::run(&mut app, learn.cmd);
        assert_eq!(app.state.link_box.as_ref().map(|b| b.target), Some(t));
        app.state.link_box = None;
    }
    crate::remote::add(&crate::settings_file::store(), crate::remote::Link::new(0, 20, Target::RackTrack(1)), true);
    crate::remote::add(&crate::settings_file::store(), crate::remote::Link::new(0, 21, Target::RackLed(1)), true);
    let last = crate::mixer::max_insert(&app.state.session.project);
    assert!(app.remote_cc("Test", 0, 20, 127));
    assert_eq!(app.state.session.project.channels[1].mixer_track, last);
    assert!(app.remote_cc("Test", 0, 20, 0));
    assert_eq!(app.state.session.project.channels[1].mixer_track, 0);
    assert!(app.remote_cc("Test", 0, 21, 10));
    assert!(!app.state.session.project.channels[1].enabled);
    assert!(app.remote_cc("Test", 0, 21, 100));
    assert!(app.state.session.project.channels[1].enabled);
    // Linked: Remove link follows, and the links read back from the settings.
    assert!(menu(&app, 4).items.iter().any(|i| i.label == "Remove link" && i.enabled));
    assert_eq!(
        crate::remote::links(&crate::settings_file::store()).iter().map(|l| l.target).collect::<Vec<_>>(),
        [Target::RackTrack(1), Target::RackLed(1)]
    );

    // What stays greyed whatever the state (§19 lists the reasons): 1 on the volume and panning knobs, 2 on the
    // swing knob, the mixer box and the LED (no piano roll lane for them; one kind of link).
    let greyed = |which: u8| -> Vec<String> {
        let state_bound = ["Remove start value", "Edit automation clip...", "Paste value"];
        menu(&app, which)
            .items
            .iter()
            .filter(|i| !i.enabled && !i.label.is_empty() && !state_bound.contains(&i.label.as_ref()))
            .map(|i| i.label.to_string())
            .collect()
    };
    assert_eq!(greyed(0), ["Override global mapping..."]);
    assert_eq!(greyed(1), greyed(0));
    for which in 2..=4 {
        assert_eq!(greyed(which), ["Edit automation in piano roll", "Override global mapping..."], "menu {which}");
    }
}

/// The swing knob's, mixer box's and LED's Automation groups (§19; measured 2026-11-02): Create automation clip makes
/// "Main swing", "<channel> - Target mixer track" and "<channel> - Mute / solo" on targets 0x4000_0001,
/// `channel << 16 | 8` and `channel << 16 | 7` at the control's value (the track over 500, 1 = on), with the start
/// value in the control's own unit; Edit automation clip... then shows it. Edit automation and Edit automation in a
/// window open the event editor on the control's own units; Set as song start value and Remove start value work on
/// the box and the LED, and the song start sets them.
#[test]
fn swing_mixer_box_and_led_automation_entries() {
    use crate::app::Action;
    use crate::playlist::{self as pl, Cmd};
    use model::target;
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    app.state.session.control.settle(app.state.session.project.project_mut_for_test());
    let (row, ch) = (1, app.state.session.project.channels[1].index);
    app.state.session.project.project_mut_for_test().channels[row].mixer_track = 2;
    app.state.session.project.project_mut_for_test().swing = Some(64);
    let name = app.state.session.project.channels[row].name.clone().unwrap();
    let actions = [Action::Knob(KnobId::Swing), Action::RackMixer(row), Action::ChannelEnable(row)];
    let menu = |app: &App, a: &Action| {
        let auto = app.automation_target(a);
        match *a {
            Action::RackMixer(r) => mixer_menu(&app.state, r, auto, 0.0, 0.0),
            Action::ChannelEnable(r) => led_menu(&app.state, r, auto, 0.0, 0.0),
            _ => knob_menu(&app.state, KnobId::Swing, auto, 0.0, 0.0),
        }
    };
    let entry = |app: &App, a: &Action, label: &str| {
        menu(app, a).items.into_iter().find(|i| i.label == label).unwrap_or_else(|| panic!("{label}"))
    };
    let want = [
        (target::MAIN_SWING, "Main swing".to_string(), 0.5, 64, (0.0, 128.0)),
        (
            target::channel(ch, target::CHANNEL_MIXER_TRACK),
            format!("{name} - Target mixer track"),
            0.004,
            2,
            (0.0, 500.0),
        ),
        (target::channel(ch, target::CHANNEL_ON), format!("{name} - Mute / solo"), 1.0, 1, (0.0, 1.0)),
    ];
    for (a, (tgt, clip, v, stored, range)) in actions.iter().zip(want) {
        assert_eq!(entry(&app, a, "Create automation clip").cmd, Cmd::CreateAutomation(tgt, clip.clone(), v), "{a:?}");
        assert!(!entry(&app, a, "Edit automation clip...").enabled);
        // The event editor, in the control's own units.
        let edit = entry(&app, a, "Edit automation");
        assert_eq!(edit.cmd, Cmd::EditEvents(tgt, clip.clone(), v, None));
        assert!(matches!(entry(&app, a, "Edit automation in a window").cmd, Cmd::EditEventsWindow(t, ..) if t == tgt));
        pl::run(&mut app, edit.cmd);
        assert_eq!((app.state.events.target, app.state.events.range), (tgt, range));
        // The clip and, with "Initialize controls automatically" on, the start value in the control's unit.
        let made = pl::create_automation(&mut app.state, tgt, &clip, v);
        assert_eq!(
            app.state.session.project.channels.iter().find(|c| c.index == made).and_then(|c| c.name.clone()),
            Some(clip.clone())
        );
        assert_eq!(
            app.state.session.project.automation(made).map(|x| (x.target(), x.points[0].value)),
            Some((Some(tgt), v))
        );
        assert_eq!(crate::init::entry(&app.state.session, tgt).map(|c| c.value), Some(stored), "{clip}");
        assert_eq!(crate::init_ui::name(&app.state, tgt), clip);
        assert_eq!(entry(&app, a, "Edit automation clip...").cmd, Cmd::Param(crate::params::PCmd::EditClip(made)));
    }
    // The values as the playlist shows them.
    let shown = |app: &App, tgt: u32, v: f64| {
        let c = app.state.session.project.automations.iter().find(|x| x.target() == Some(tgt)).unwrap().channel;
        pl::value_text(&app.state, c, v)
    };
    assert_eq!(shown(&app, want_target(0, ch), 0.25), "25%");
    assert_eq!(shown(&app, want_target(1, ch), 0.004), "Bus 2");
    assert_eq!(shown(&app, want_target(1, ch), 0.0), "Master");
    assert_eq!(shown(&app, want_target(2, ch), 0.4999), "Off");
    assert_eq!(shown(&app, want_target(2, ch), 0.5), "On");

    // Set as song start value and Remove start value on the box and the LED; the song start sets them.
    app.state.session.project.project_mut_for_test().init_controls.clear();
    for a in &actions[1..] {
        let init = entry(&app, a, crate::init::INIT_LABEL);
        assert!(init.enabled && init.mark == Mark::Check(false), "{a:?}");
        pl::run(&mut app, init.cmd);
        assert_eq!(entry(&app, a, crate::init::INIT_LABEL).mark, Mark::Check(true));
    }
    assert_eq!(app.state.session.project.init_controls.iter().map(|c| c.value).collect::<Vec<_>>(), [2, 1]);
    app.state.session.project.project_mut_for_test().channels[row].mixer_track = 5;
    app.state.session.project.project_mut_for_test().channels[row].enabled = false;
    app.state.set_song_mode(true);
    assert!(crate::init::apply(&mut app.state.session));
    assert_eq!(
        (app.state.session.project.channels[row].mixer_track, app.state.session.project.channels[row].enabled),
        (2, true)
    );
    for a in &actions[1..] {
        let delete = entry(&app, a, crate::init::DELETE_LABEL);
        assert!(delete.enabled);
        pl::run(&mut app, delete.cmd);
    }
    assert!(app.state.session.project.init_controls.is_empty());
}

/// spec: audio/automation.md "Targets follow moves": an automation clip, an initial value, a controller link (and a
/// controller that is a channel) and the remote control links on a channel follow it when the rows move; the undo
/// puts them back, and a deleted channel's go.
#[test]
fn automation_follows_moved_channels() {
    use crate::remote::Link;
    use crate::typein::Target as T;
    use model::target::{self, CHANNEL_VOLUME};
    let mut app = lock_app();
    crate::playlist::automation_channel(&mut app.state, target::channel(1, CHANNEL_VOLUME), "Vol", Vec::new());
    let p = app.state.session.project.project_mut_for_test();
    p.init_controls.push(model::InitControl { head: 0, target: target::channel(1, CHANNEL_VOLUME), value: 1 });
    p.controller_links.push(model::ControllerLink::new(2, 0, target::channel(1, CHANNEL_VOLUME)));
    crate::remote::set_links(
        &crate::settings_file::store(),
        &[
            Link::new(0, 20, T::Knob(KnobId::ChanVol(1))),
            Link::new(0, 21, T::Param(1, 3)),
            Link::new(0, 22, T::RackLed(2)),
        ],
    );
    app.state.session.history.reset();
    type Places = (Vec<u32>, Vec<u32>, Vec<(u16, u32)>, Vec<T>);
    let places = |app: &App| -> Places {
        let p = &app.state.session.project;
        (
            p.automations.last().unwrap().targets.clone(),
            p.init_controls.iter().map(|c| c.target).collect(),
            p.controller_links.iter().map(|l| (l.source(), l.target())).collect(),
            crate::remote::links(&crate::settings_file::store()).iter().map(|l| l.target).collect(),
        )
    };
    // Channel 1 on row `a`, channel 2 on row `b`.
    let at = |a: u16, b: u16| -> Places {
        (
            vec![target::channel(a, CHANNEL_VOLUME)],
            vec![target::channel(a, CHANNEL_VOLUME)],
            vec![(b, target::channel(a, CHANNEL_VOLUME))],
            vec![T::Knob(KnobId::ChanVol(usize::from(a))), T::Param(usize::from(a), 3), T::RackLed(usize::from(b))],
        )
    };
    assert_eq!(places(&app), at(1, 2));
    app.state.rack.select_only(1);
    run(&mut app, RCmd::MoveSel(1));
    assert_eq!(places(&app), at(2, 1));
    crate::history_ui::undo(&mut app.state);
    assert_eq!(places(&app), at(1, 2), "undo puts them back");

    // Deleting the channel the clip drives: its targets and links go (the clip stays).
    delete_step(&mut app, &[1]);
    let (clip, init, ctl, links) = places(&app);
    assert_eq!((clip, init, ctl), (vec![], vec![], vec![]));
    assert_eq!(links, [T::RackLed(1)], "channel 2 is on row 1 now");
    crate::remote::set_links(&crate::settings_file::store(), &[]);
}

/// Outputs ▸ lists each extra output by its name with None and the tracks after the channel's own; picking one
/// saves its port in the channel's wrapper state, one undo step.
#[test]
fn outputs_menu_routes_an_extra_output() {
    let mut app = multi_app();
    let menu = outputs_menu(&app, 0).expect("an Outputs menu");
    assert_eq!(menu.label, "Outputs");
    let labels: Vec<&str> = menu.children.iter().map(|i| &*i.label).collect();
    assert_eq!(labels[0], "Auto map outputs");
    assert_eq!(&labels[2..], ["2. Kick", "3. Snare", "4. Hats"]);
    let snare: Vec<&str> = menu.children[3].children.iter().map(|i| &*i.label).collect();
    assert_eq!(snare, ["None", "15. Bus 15", "16. Bus 16"]);
    assert_eq!(menu.children[3].children[0].mark, Mark::Radio(true));

    run(&mut app, RCmd::Output(0, 1, 2));
    let ch = &app.state.session.project.channels[0];
    assert_eq!(ch.plugin.as_deref(), Some(model::plugin_state::wrapper::WRAPPER), "saved as a wrapper");
    assert_eq!(crate::effect_ports::channel_outputs(ch), [0, 2]);
    assert_eq!(outputs_menu(&app, 0).unwrap().children[3].children[2].mark, Mark::Radio(true), "Snare on track 16");
    crate::history_ui::undo(&mut app.state);
    assert!(crate::effect_ports::channel_outputs(&app.state.session.project.channels[0]).is_empty());
}

/// Auto map outputs sends each extra output to the next track, as far as there are tracks, and names the unnamed
/// ones after it.
#[test]
fn auto_map_outputs_fills_the_tracks_after_the_channel() {
    let mut app = multi_app();
    session::edit::mixer::track_mut(&mut app.state.session, 16).unwrap().name = Some("Mine".into());
    let msg = run(&mut app, RCmd::AutoMapOutputs(0));
    assert_eq!(msg.as_deref(), Some("Mapped 2 of 3 outputs: no more tracks after this channel's"));
    assert_eq!(crate::effect_ports::channel_outputs(&app.state.session.project.channels[0]), [1, 2]);
    assert_eq!(session::edit::mixer::name(&app.state.session, 15), "Kick");
    assert_eq!(session::edit::mixer::name(&app.state.session, 16), "Mine", "a named track keeps its name");
    crate::history_ui::undo(&mut app.state);
    assert!(crate::effect_ports::channel_outputs(&app.state.session.project.channels[0]).is_empty());
    assert_eq!(session::edit::mixer::name(&app.state.session, 15), "Bus 15");
}

/// A channel whose plugin has one output gets no Outputs menu.
#[test]
fn no_outputs_menu_without_extra_outputs() {
    let mut app = multi_app();
    app.state.session.plugins.hosted.clear();
    assert!(outputs_menu(&app, 0).is_none());
    assert!(run(&mut app, RCmd::AutoMapOutputs(0)).is_some());
}
