// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The effects inside a container automate and link as a slot's effect does (spec: plugins/patcher/README.md §4.2):
/// a member's parameter is a parameter of the container's slot naming the member and the index; the browser lists
/// the member with its parameters, whose menu makes a clip on that target, links it by place and id and enters its
/// value; the clip keeps naming the member when it moves; a controller drives it. Its levels have the parameter
/// menu too, their clip named as the value box names them; a controller on one is one undo step while it moves.
#[test]
fn members_automate_and_link() {
    use crate::remote::{Link, RCmd};
    use crate::typein::Target as T;
    use crate::views::browser::{rows, Item};
    let (mut a, _, second) = two_effects();
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, true)));
    tick(&mut a);
    a.params_tick();
    let key = a.state.session.plugins.containers[&fx_key(2, 0)].keys[1].unwrap();
    assert_eq!(a.state.session.plugin_members.get(&key), Some(&(2, 0, 2)));
    let tgt = target::slot_param(2, 0, target::member_item(2, 0).unwrap());
    assert_eq!(
        crate::params::target_of(&a.state.session, key, 0),
        Some(tgt)
    );
    assert_eq!(
        crate::params::key_of(&a.state.session, target::decode(tgt)),
        Some((key, 0))
    );
    assert_eq!(
        crate::params::target_of(&a.state.session, key, usize::from(MEMBER_WET)),
        None,
        "past the parameters' room"
    );
    let pname = crate::params_ui::param_name(&a.state, key, 0).unwrap();

    // Show all parameters: the member's node under Effects, after its container.
    assert_eq!(a.browse_params(key), None);
    let node = format!(
        "1:Current project/Effects/{second} in {}",
        crate::params::effect_label(&a.state.session, 2, 0).unwrap()
    );
    assert_eq!(a.state.browser_sel.as_deref(), Some(node.as_str()));
    let row = rows(&a.state)
        .iter()
        .position(|r| r.item == Item::Param(key, 0))
        .expect("the parameter row");
    assert!(a.params_browser_right(row, 0.0, 0.0));
    let menu = a.state.playlist.popup.take().unwrap();
    let Cmd::CreateAutomation(t, name, _) = cmd_of(&menu.items, "Create automation clip") else {
        panic!()
    };
    assert_eq!(t, tgt);
    assert_eq!(
        name,
        format!(
            "{second} in {} - {} - {pname}",
            crate::plugins::slot_label(&crate::mixer::slot_name(&a.state.session, 2, 0).unwrap()),
            crate::mixer::name(&a.state.session, 2)
        )
    );
    let link = T::MemberParam(2, 0, 2, 0);
    assert_eq!(
        cmd_of(&menu.items, "MIDI learn..."),
        Cmd::Remote(RCmd::Link(link))
    );
    assert_eq!(cmd_of(&menu.items, "Enter value..."), Cmd::TypeIn(link));
    assert_eq!(
        crate::typein_ui::get(&a.state, link),
        crate::params_ui::param_value(&a.state, key, 0)
    );
    crate::playlist::run(&mut a, Cmd::CreateAutomation(t, name.clone(), 0.5));
    assert_eq!(
        crate::params::driving_clip(&a.state.session, tgt),
        Some(a.state.session.project.channels.last().unwrap().index)
    );
    assert_eq!(
        crate::init_ui::name(&a.state, tgt),
        name,
        "the clip's name, from its target"
    );
    // Moved to the front of the list: the same member, the same target.
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Member(0, 1, Op::Up)));
    tick(&mut a);
    assert_eq!(
        a.state.session.plugins.containers[&fx_key(2, 0)].keys[0],
        Some(key)
    );
    assert_eq!(
        crate::params::key_of(&a.state.session, target::decode(tgt)),
        Some((key, 0))
    );
    assert_eq!(
        crate::params::target_of(&a.state.session, key, 0),
        Some(tgt)
    );

    // A controller on the parameter, kept by place and id.
    crate::remote::set_links(&crate::settings_file::store(), &[]);
    crate::remote::add(&crate::settings_file::store(), Link::new(0, 20, link), true);
    assert_eq!(
        crate::remote::links(&crate::settings_file::store())
            .iter()
            .map(|l| l.target)
            .collect::<Vec<_>>(),
        [link]
    );
    assert!(a.remote_cc("Test", 0, 20, 127));
    a.state.session.plugins.hosted[&key]
        .plugin
        .lock()
        .unwrap()
        .idle();
    assert!((crate::params_ui::param_value(&a.state, key, 0).unwrap() - 1.0).abs() < 1e-6);
    assert!(
        crate::remote_ui::label(
            &a.state,
            &crate::remote::links(&crate::settings_file::store())[0]
        )
        .starts_with(&format!("{second} in "))
    );

    // The levels: the parameter menu, a clip named as the value box names them, a controller.
    let ops = menu_of(&mut a, 0);
    let wet = &ops[1];
    assert_eq!(wet.label, "Wet: 100%");
    let level = level_target(&a.state.session, 2, 0, 2, true).unwrap();
    let caption = level_name(&a.state.session, 2, 0, 2, true);
    assert_eq!(
        cmd_of(&wet.children, "Create automation clip"),
        Cmd::CreateAutomation(level, caption.clone(), 1.0)
    );
    assert_eq!(
        cmd_of(&wet.children, "MIDI learn..."),
        Cmd::Remote(RCmd::Link(T::Member(2, 0, 2, true)))
    );
    assert_eq!(crate::init_ui::name(&a.state, level), caption);
    assert_eq!(
        level_of(&a.state.session, target::decode(level)),
        Some((2, 0, 2, true))
    );
    assert_eq!(
        crate::params::key_of(&a.state.session, target::decode(level)),
        None,
        "not a parameter of the effect"
    );
    crate::remote::add(
        &crate::settings_file::store(),
        Link::new(0, 21, T::Member(2, 0, 2, false)),
        true,
    );
    a.state.session.history.reset();
    assert!(a.remote_cc("Test", 0, 21, 64));
    assert!(a.remote_cc("Test", 0, 21, 127));
    assert_eq!(members(&a.state.session, 2, 0).unwrap()[0].dry, 1.0);
    assert_eq!(a.state.session.history.len(), 1, "one step while it moves");
    crate::remote::set_links(&crate::settings_file::store(), &[]);
}

/// Wrapping moves the wrapped effects' automation and links onto their members (spec §4.5): an automation clip, a
/// recorded pattern event, an internal controller link, an initial value and the remote control links on a slot's
/// effect's parameters name its member's afterwards and keep driving the same parameter; a parameter past a
/// member's room and the slot's own mix stay as they were. One undo puts all of them back, a redo moves them again.
/// A container wrapped again by Wrap all brings its members' clips and links, renumbered.
#[test]
fn wrapping_moves_automation_and_links() {
    use crate::remote::Link;
    use crate::typein::Target as T;
    let (mut a, _, _) = two_effects();
    a.params_tick();
    let (lim, del) = (fx_key(2, 0), fx_key(2, 1));
    // The delay's parameter 0 automated by a clip, its parameter 3 by pattern events; the limiter's parameter 1 by
    // a controller, its parameter 2 by an initial value; the delay's parameter 2046 (no member room); slot 2's mix.
    let clip = target::slot_param(2, 1, 0);
    crate::playlist::run(&mut a, Cmd::CreateAutomation(clip, "Delay".into(), 0.5));
    let ch = a.state.session.project.channels.last().unwrap().index;
    let mix = target::slot(2, 1, target::SLOT_MIX);
    crate::playlist::run(&mut a, Cmd::CreateAutomation(mix, "Mix".into(), 0.5));
    let p = a.state.session.project.project_mut_for_test();
    p.patterns[0].controls.push(model::ControlPoint {
        id: model::Id::NONE,
        position: 0,
        kind: target::slot_param(2, 1, 3),
        value: 9,
    });
    p.controller_links.push(model::ControllerLink::new(
        0x7000 + 3 * 64,
        0,
        target::slot_param(2, 0, 1),
    ));
    p.init_controls.push(model::InitControl {
        head: 0,
        target: target::slot_param(2, 0, 2),
        value: 7,
    });
    p.init_controls.push(model::InitControl {
        head: 0,
        target: target::slot_param(2, 1, 2046),
        value: 1,
    });
    let links = [
        Link::new(0, 20, T::Param(del, 0)),
        Link::new(0, 21, T::Param(lim, 5)),
        Link::new(0, 22, T::Knob(KnobId::SlotMix(2, 1))),
    ];
    crate::remote::set_links(&crate::settings_file::store(), &links);
    let before = a.state.session.project.clone();
    let targets = |a: &App| {
        let p = &a.state.session.project;
        (
            p.automations
                .iter()
                .flat_map(|x| x.targets.clone())
                .collect::<Vec<_>>(),
            p.patterns[0]
                .controls
                .iter()
                .map(|c| c.kind)
                .collect::<Vec<_>>(),
            p.controller_links
                .iter()
                .map(|l| l.target())
                .collect::<Vec<_>>(),
            p.init_controls.iter().map(|c| c.target).collect::<Vec<_>>(),
            crate::remote::links(&crate::settings_file::store())
                .iter()
                .map(|l| l.target)
                .collect::<Vec<_>>(),
        )
    };
    let was = targets(&a);

    // Wrap all on slot 1: the limiter is member 1, the delay member 2.
    let msg = crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, true)));
    assert!(
        msg.as_deref()
            .is_some_and(|m| m.ends_with("1 automation target past parameter 2046 left as it was")),
        "{msg:?}"
    );
    tick(&mut a);
    a.params_tick();
    let item = |id: u32, i: u16| target::slot_param(2, 0, target::member_item(id, i).unwrap());
    let moved = (
        vec![item(2, 0), mix],
        vec![item(2, 3)],
        vec![item(1, 1)],
        // (Creating the mix's clip gave the mix an initial value, which stays.)
        was.3
            .iter()
            .map(|&t| {
                if t == target::slot_param(2, 0, 2) {
                    item(1, 2)
                } else {
                    t
                }
            })
            .collect::<Vec<_>>(),
        vec![
            T::MemberParam(2, 0, 2, 0),
            T::MemberParam(2, 0, 1, 5),
            T::Knob(KnobId::SlotMix(2, 1)),
        ],
    );
    assert_eq!(targets(&a), moved);
    assert_eq!(
        a.state.session.history.newest_done(),
        Some(WRAP_ALL),
        "one step"
    );
    // The clip still drives the delay's parameter 0: its member's, found by its target.
    let key = a.state.session.plugins.containers[&fx_key(2, 0)].keys[1].unwrap();
    assert_eq!(
        crate::params::key_of(&a.state.session, target::decode(item(2, 0))),
        Some((key, 0))
    );
    assert_eq!(
        crate::params::driving_clip(&a.state.session, item(2, 0)),
        Some(ch)
    );
    // And the remote link drives it.
    assert!(a.remote_cc("Test", 0, 20, 127));
    a.state.session.plugins.hosted[&key]
        .plugin
        .lock()
        .unwrap()
        .idle();
    assert!((crate::params_ui::param_value(&a.state, key, 0).unwrap() - 1.0).abs() < 1e-6);

    // Undone: everything back on the slots; redone: on the members again.
    assert_eq!(
        crate::history_ui::undo(&mut a.state).as_deref(),
        Some(WRAP_ALL)
    );
    tick(&mut a);
    assert_eq!(targets(&a), was);
    assert_eq!(
        (
            &a.state.session.project.automations,
            &a.state.session.project.patterns
        ),
        (&before.automations, &before.patterns)
    );
    assert_eq!(
        crate::history_ui::redo(&mut a.state).as_deref(),
        Some(WRAP_ALL)
    );
    tick(&mut a);
    assert_eq!(targets(&a), moved);
    crate::history_ui::undo(&mut a.state);
    tick(&mut a);

    // The delay wrapped alone (member 1 of slot 2's container), then Wrap all on slot 1: its clip and link follow
    // it to member 2 of slot 1's container.
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(1, false)));
    tick(&mut a);
    let alone = target::slot_param(2, 1, target::member_item(1, 0).unwrap());
    assert_eq!(
        targets(&a).0,
        vec![alone, mix],
        "the slot's own mix stays the slot's"
    );
    assert_eq!(targets(&a).4[0], T::MemberParam(2, 1, 1, 0));
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, true)));
    tick(&mut a);
    assert_eq!(targets(&a).0, vec![item(2, 0), mix]);
    assert_eq!(targets(&a).4[0], T::MemberParam(2, 0, 2, 0));
    crate::remote::set_links(&crate::settings_file::store(), &[]);
}

/// The channel's Wrap in container moves the instrument's clips and links onto member 1 (spec §4.5); the channel's
/// own volume clip stays the channel's; one undo puts them back.
#[test]
fn wrapping_a_channel_moves_its_automation() {
    use crate::remote::Link;
    use crate::typein::Target as T;
    let mut a = trio_channel();
    a.params_tick();
    let index = a.state.session.project.channels[0].index;
    let param = target::channel_param(index, 3);
    let volume = target::channel(index, target::CHANNEL_VOLUME);
    crate::playlist::run(&mut a, Cmd::CreateAutomation(param, "Param".into(), 0.5));
    crate::playlist::run(&mut a, Cmd::CreateAutomation(volume, "Volume".into(), 0.5));
    crate::remote::set_links(
        &crate::settings_file::store(),
        &[
            Link::new(0, 30, T::Param(0, 3)),
            Link::new(0, 31, T::Knob(KnobId::ChanVol(0))),
        ],
    );
    let clips = |a: &App| {
        a.state
            .session
            .project
            .automations
            .iter()
            .flat_map(|x| x.targets.clone())
            .collect::<Vec<_>>()
    };
    let links = || {
        crate::remote::links(&crate::settings_file::store())
            .iter()
            .map(|l| l.target)
            .collect::<Vec<_>>()
    };
    let wrap = crate::rack::channel_menu(&a.state, 0, 0.0, 0.0)
        .items
        .into_iter()
        .find(|i| i.label == WRAP)
        .unwrap()
        .cmd;
    crate::playlist::run(&mut a, wrap);
    ticks(&mut a);
    a.params_tick();
    assert_eq!(a.state.session.project.channels[0].index, index);
    let moved = target::channel_param(index, target::member_item(1, 3).unwrap());
    assert_eq!(clips(&a), vec![moved, volume]);
    assert_eq!(
        links(),
        vec![
            T::MemberParam(0, CHANNEL, 1, 3),
            T::Knob(KnobId::ChanVol(0))
        ]
    );
    let key = a.state.session.plugins.containers[&0].keys[0].unwrap();
    assert_eq!(
        crate::params::key_of(&a.state.session, target::decode(moved)),
        Some((key, 3))
    );
    assert_eq!(crate::history_ui::undo(&mut a.state).as_deref(), Some(WRAP));
    ticks(&mut a);
    assert_eq!(clips(&a), vec![param, volume]);
    assert_eq!(links(), vec![T::Param(0, 3), T::Knob(KnobId::ChanVol(0))]);
    crate::remote::set_links(&crate::settings_file::store(), &[]);
}

/// Wrap in container on a slot whose own mix a clip drives keeps the slot's switch and mix (the clip goes on
/// blending the effect), the effect starting at wet 100 %, dry 0 %; without one, the mix moves into the member.
#[test]
fn a_driven_slot_mix_stays_on_the_slot() {
    let (mut a, _, _) = two_effects();
    if let Some(m) = crate::mixer::track_mut(&mut a.state.session, 2) {
        (m.slot_mix[0], m.slot_mix[1]) = (0.5, 0.5);
    }
    crate::playlist::run(
        &mut a,
        Cmd::CreateAutomation(target::slot(2, 1, target::SLOT_MIX), "Mix".into(), 0.5),
    );
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(1, false)));
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, false)));
    tick(&mut a);
    let t = crate::mixer::track(&a.state.session, 2).unwrap();
    assert_eq!((t.slot_mix[1], t.slot_mix[0]), (0.5, 1.0));
    assert_eq!(
        members(&a.state.session, 2, 1).map(|l| (l[0].wet, l[0].dry)),
        Some((1.0, 0.0))
    );
    assert!(
        members(&a.state.session, 2, 0)
            .is_some_and(|l| (l[0].wet - 0.5).abs() < 1e-6 && (l[0].dry - 0.5).abs() < 1e-6)
    );
}
