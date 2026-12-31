// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The channel menu's Wrap in container (spec plugins/patcher/README.md §4.4): the channel's instrument goes into a
/// container on the channel, with its state, at wet and dry 100 %; the channel stays (its name, notes, mixer track),
/// the container's chain plays it and its window opens; one undo step brings the instrument back, a redo the
/// container. Add ▸ in its window offers instruments and effects; an instrument added layers over the first, an
/// effect works on both. A member's parameters and levels are the channel's parameters naming it; its undo steps
/// go by the channel's id. Saved to a .lemon file and opened again, the container comes back.
#[test]
fn wrap_a_channels_instrument() {
    use crate::typein::Target as T;
    use engine::Instrument;
    let mut a = App::new(None);
    a.state.session.plugins = crate::plugins::Plugins::default();
    a.state.session.plugins.available = crate::plugins::builtin();
    a.plugin_tick();
    let item = |a: &App| {
        crate::rack::channel_menu(&a.state, 0, 0.0, 0.0)
            .items
            .into_iter()
            .find(|i| i.label == WRAP)
            .expect("Wrap in container")
    };
    assert!(
        !item(&a).enabled,
        "a sampler channel's sample is the channel's"
    );
    let mut a = trio_channel();
    let before = a.state.session.project.channels[0].clone();
    let wrap = item(&a);
    assert!(wrap.enabled);
    crate::playlist::run(&mut a, wrap.cmd);
    ticks(&mut a);
    assert_eq!(a.state.session.history.newest_done(), Some(WRAP));
    let ch = &a.state.session.project.channels[0];
    assert!(is_container_channel(ch));
    assert_eq!(
        (&ch.name, ch.mixer_track, ch.volume),
        (&before.name, before.mixer_track, before.volume),
        "the channel stays"
    );
    let list = members(&a.state.session, 0, CHANNEL).unwrap();
    assert_eq!(list.len(), 1);
    let m = &list[0];
    assert_eq!(
        (m.id, m.instrument, m.name.as_str(), m.wet, m.dry),
        (1, true, crate::osc3::LEMON_TRIO, 1.0, 1.0)
    );
    assert!(!m.state.is_empty(), "with its state");
    assert!(
        !a.state.session.hosted_rows.contains(&0)
            && !a.state.session.plugins.hosted.contains_key(&0),
        "no instance under the row"
    );
    assert!(a.state.shown(Win::Container) && a.state.container.at == (0, CHANNEL));
    assert_eq!(
        title(&a.state.session, 0, CHANNEL),
        Some(format!(
            "Container ({})",
            place_name(&a.state.session, 0, CHANNEL)
        ))
    );
    assert!(
        !crate::rack::channel_menu(&a.state, 0, 0.0, 0.0)
            .items
            .iter()
            .any(|i| i.label == WRAP && i.enabled),
        "not twice"
    );
    // The chain plays the channel's notes.
    let live = &a.state.session.plugins.containers[&0];
    assert!(live.channel && live.keys[0].is_some_and(|k| k >= MEMBER_KEY));
    assert!(
        a.state
            .session
            .plugins
            .instruments()
            .iter()
            .any(|(r, i)| *r == 0 && Arc::ptr_eq(i, &(live.fx.clone() as engine::SharedInstrument)))
    );
    assert!(a.state.session.plugins.effects().is_empty(), "not a slot's");
    {
        let mut c = live.fx.lock().unwrap();
        c.note_on(0, 69, 0.8);
        let mut peak = 0.0f32;
        for _ in 0..8 {
            let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
            Instrument::process(&mut *c, 48000, &mut l, &mut r);
            peak = l.iter().chain(&r).fold(peak, |p, x| p.max(x.abs()));
        }
        assert!(
            peak > 0.01,
            "the instrument sounds through the chain: {peak}"
        );
        Instrument::reset(&mut *c);
    }

    // Undone: the channel and its instrument come back; redone, the container.
    let wrapped = a.state.session.project.channels[0].clone();
    assert_eq!(crate::history_ui::undo(&mut a.state).as_deref(), Some(WRAP));
    ticks(&mut a);
    assert_eq!(a.state.session.project.channels[0], before);
    assert!(
        a.state.session.plugins.containers.is_empty() && a.state.session.hosted_rows.contains(&0)
    );
    assert_eq!(
        a.state.session.plugins.descriptor(0).map(|d| d.name),
        Some(crate::osc3::LEMON_TRIO.to_string())
    );
    assert!(
        !a.state.shown(Win::Container),
        "the window goes with its container"
    );
    assert_eq!(crate::history_ui::redo(&mut a.state).as_deref(), Some(WRAP));
    ticks(&mut a);
    assert_eq!(a.state.session.project.channels[0], wrapped);
    assert!(
        a.state.session.plugins.containers.contains_key(&0)
            && !a.state.session.plugins.hosted.contains_key(&0)
    );

    // Add ▸: instruments and effects; an instrument at wet and dry 100 % (a layer), an effect wet only.
    a.open_channel_window(0);
    assert!(a.state.shown(Win::Container) && a.state.container.at == (0, CHANNEL));
    a.container_act(CAct::Add);
    let heads = crate::plugin_palette::rows(&a.state);
    let head = |label: &str| {
        heads.contains(&crate::plugin_palette::Row::Head {
            label: label.into(),
            major: true,
        })
    };
    assert!(head("Instruments") && head("Effects"));
    let lim = a
        .state
        .session
        .plugins
        .effects
        .iter()
        .find(|e| e.desc.name == "HazeComp")
        .unwrap()
        .desc
        .name
        .clone();
    let inst = crate::plugin_palette::cmd_of(&a.state, crate::osc3::LEMON_TRIO)
        .expect("the instruments to pick");
    assert!(
        matches!(&inst, Cmd::SlotWin(0, c) if matches!(**c, Cmd::Mixer(MCmd::MemberAddInst(CHANNEL, _))))
    );
    let fx = crate::plugin_palette::cmd_of(&a.state, &lim).expect("the effects to pick");
    assert!(
        matches!(&fx, Cmd::SlotWin(0, c) if matches!(**c, Cmd::Mixer(MCmd::MemberAdd(CHANNEL, _))))
    );
    crate::playlist::run(&mut a, inst);
    assert_eq!(a.state.session.history.newest_done(), Some(ADD_INSTRUMENT));
    crate::playlist::run(&mut a, fx);
    ticks(&mut a);
    let list = members(&a.state.session, 0, CHANNEL).unwrap();
    assert_eq!(
        list.iter()
            .map(|m| (m.id, m.instrument, m.wet, m.dry))
            .collect::<Vec<_>>(),
        [
            (1, true, 1.0, 1.0),
            (2, true, 1.0, 1.0),
            (3, false, 1.0, 0.0)
        ]
    );
    let live = &a.state.session.plugins.containers[&0];
    assert_eq!(live.fx.lock().unwrap().members.len(), 3);
    assert!(matches!(
        live.fx.lock().unwrap().members[1].node,
        chain::Node::Inst(_)
    ));

    // Parameters and levels: the channel's parameters naming the member.
    a.params_tick();
    let key = a.state.session.plugins.containers[&0].keys[0].unwrap();
    let index = a.state.session.project.channels[0].index;
    assert_eq!(
        a.state.session.plugin_members.get(&key),
        Some(&(0, CHANNEL, 1))
    );
    let tgt = target::channel_param(index, target::member_item(1, 0).unwrap());
    assert_eq!(
        crate::params::target_of(&a.state.session, key, 0),
        Some(tgt)
    );
    assert_eq!(
        crate::params::key_of(&a.state.session, target::decode(tgt)),
        Some((key, 0))
    );
    let level = level_target(&a.state.session, 0, CHANNEL, 2, false).unwrap();
    assert_eq!(
        level,
        target::channel_param(index, target::member_item(2, target::MEMBER_DRY).unwrap())
    );
    assert_eq!(
        level_of(&a.state.session, target::decode(level)),
        Some((0, CHANNEL, 2, false))
    );
    assert_eq!(
        crate::typein_ui::text(&a.state, T::Member(0, CHANNEL, 2, false), false),
        "100%"
    );
    assert!(
        crate::init_ui::name(&a.state, level).starts_with(&place_name(
            &a.state.session,
            0,
            CHANNEL
        ))
    );
    crate::typein_ui::accept(&mut a.state, T::Member(0, CHANNEL, 2, false), false, "25");
    assert_eq!(a.state.session.history.newest_done(), Some(LEVEL));
    ticks(&mut a);
    assert_eq!(
        a.state.session.plugins.containers[&0]
            .fx
            .lock()
            .unwrap()
            .members[1]
            .dry,
        0.25,
        "the chain plays the level"
    );
    // Undo steps of its own edits go by the channel's id.
    let owner =
        crate::control::command::member_owner(a.state.session.project.channels[0].id.0, 1).unwrap();
    assert_eq!(
        crate::control::command::key_owner(&a.state.session, key),
        Some(owner)
    );
    assert_eq!(
        crate::control::command::owner_key(&a.state.session, owner),
        Some(key)
    );
    assert_eq!(a.state.session.plugins.hosted[&key].owner.0, owner);
    // A member window's Replace opens the plugin palette listing instruments for an instrument.
    let mut m = crate::playlist::plugin_window_menu(key, false, 0.0, 0.0);
    crate::playlist::fill_plugin_window_menu(&a.state, key, &mut m);
    let replace = m
        .items
        .iter()
        .find(|i| i.label == "Replace")
        .unwrap()
        .clone();
    assert!(
        replace.children.is_empty()
            && replace.mark == crate::playlist::Mark::Icon(crate::icons::Icon::Search)
    );
    crate::playlist::run(&mut a, replace.cmd);
    let pick =
        crate::plugin_palette::cmd_of(&a.state, crate::osc3::LEMON_TRIO).expect("instruments");
    assert!(
        matches!(&pick, Cmd::SlotWin(0, c) if matches!(**c, Cmd::Mixer(MCmd::MemberReplaceInst(CHANNEL, 0, _))))
    );

    // Saved and opened again.
    let d = std::env::temp_dir().join(format!("lemon-container-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("Channel.hz");
    a.save_to(path.clone());
    let saved = members(&a.state.session, 0, CHANNEL).unwrap();
    let mut back = App::new(None);
    back.state.session.plugins = crate::plugins::Plugins::default();
    back.state.session.plugins.available = crate::plugins::builtin();
    back.state.session.plugins.effects = crate::plugins::builtin_effects();
    back.open(path);
    ticks(&mut back);
    assert_eq!(members(&back.state.session, 0, CHANNEL), Some(saved));
    assert_eq!(
        back.state.session.plugins.containers[&0]
            .fx
            .lock()
            .unwrap()
            .members
            .len(),
        3
    );
    assert!(
        back.state.session.plugins.containers[&0]
            .keys
            .iter()
            .all(Option::is_some)
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// An opened project's Patcher slot whose patch is a plain serial chain becomes a container in chain order: an FL
/// effect Haze recreates is that effect with its reader's state, a wrapped plugin the plugin found with its
/// own state, anything else kept with its stream and passed by. A patch with link levels, and a Patcher channel,
/// stay as they were; the hint names each.
#[test]
fn the_originals_serial_patches_open_as_containers() {
    crate::project_plugins::NATIVE_FIRST.with(|n| n.set(Some(false)));
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    a.reset_hosted();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    let effect = |a: &App, n: &str| {
        a.state
            .session
            .plugins
            .effects
            .iter()
            .position(|e| e.desc.name == n)
            .unwrap_or_else(|| panic!("{n}"))
    };
    let (lim, delay) = (effect(&a, "HazeComp"), effect(&a, "HazeLay"));
    // The wrapped effect must receive a valid state in its own format to be instantiated.
    let delay_state =
        crate::plugins::recreation_state_from_fl("HazeLay", &[]).expect("HazeLay state");
    let wrapped = model::plugin_state::wrapper::encode(
        None,
        &crate::project_plugins::plugin_ref(
            &a.state.session.plugins.effects[delay].desc,
            delay_state.clone(),
        ),
    );
    let fl_lim = [7u8; 169];
    let nodes: [(&str, &str, &[u8]); 3] = [
        ("Fruity Limiter", "Compressor", &fl_lim),
        ("Fruity Squeeze", "Fruity Squeeze", &[5, 5]),
        (model::plugin_state::wrapper::WRAPPER, "Echo", &wrapped),
    ];
    let serial = patcher_state(&nodes, &chain_links(3, 1.0));
    let leveled = patcher_state(&nodes[..1], &chain_links(1, 0.5));
    let patcher = |state: &[u8]| {
        Some(SlotPlugin {
            id: Id::NONE,
            name: model::plugin_state::patcher::PATCHER.into(),
            state: state.to_vec(),
        })
    };
    let t = crate::mixer::track_mut(&mut a.state.session, 2).unwrap();
    (t.slots[0], t.slots[1]) = (patcher(&serial), patcher(&leveled));
    a.state.session.project.project_mut_for_test().channels[0].plugin =
        Some(model::plugin_state::patcher::PATCHER.into());
    a.state.session.project.project_mut_for_test().channels[0].name = Some("Keys".into());
    let effects = a.state.session.plugins.effects.clone();
    let msg = open_patchers(&mut a.state.session, &effects).expect("a hint");
    let bus = crate::mixer::name(&a.state.session, 2);
    assert_eq!(
        msg,
        format!(
            "Patcher: {bus}, slot 1 opened as a container; left as they were: {bus}, slot 2 (link levels other than 1.0), Keys (an instrument patch)"
        )
    );
    let list = members(&a.state.session, 2, 0).expect("a container");
    let uid = |i: usize| a.state.session.plugins.effects[i].desc.uid();
    let shown: Vec<_> = list
        .iter()
        .map(|m| (m.id, m.uid.clone(), m.wet, m.dry, m.label.clone()))
        .collect();
    assert_eq!(
        shown,
        [
            (1, uid(lim), 1.0, 0.0, Some("Compressor".into())),
            (2, "native:Fruity Squeeze".into(), 1.0, 0.0, None),
            (3, uid(delay), 1.0, 0.0, Some("Echo".into()))
        ]
    );
    assert_eq!(
        list[0].state,
        crate::plugins::recreation_state_from_fl("HazeComp", &fl_lim).unwrap(),
        "the recreation's reader"
    );
    assert_eq!(
        (list[1].name.as_str(), list[1].state.as_slice()),
        ("Fruity Squeeze", &[5, 5][..]),
        "kept"
    );
    assert_eq!(list[2].state, delay_state, "the wrapped plugin's own state");
    let t = crate::mixer::track(&a.state.session, 2).unwrap();
    assert_eq!(t.slots[1], patcher(&leveled), "left as it was");
    assert_eq!(
        a.state.session.project.channels[0].plugin.as_deref(),
        Some(model::plugin_state::patcher::PATCHER)
    );
    // The chain plays the two plugins found and passes the other by; the hint says so after the opening's.
    a.state.message = Some(msg);
    a.sync_containers();
    let live = &a.state.session.plugins.containers[&fx_key(2, 0)];
    assert_eq!(
        live.keys.iter().map(Option::is_some).collect::<Vec<_>>(),
        [true, false, true]
    );
    let hint = a.state.message.clone().unwrap();
    assert!(
        hint.starts_with("Patcher: ")
            && hint.ends_with("Container: not found, left out of the chain: Fruity Squeeze"),
        "{hint}"
    );

    // Audio input straight to Audio output (an unlinked surface beside it) is an empty container; 16 effects are
    // more than a container holds.
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    let empty = patcher_state(&[("Control Surface", "Surface", &[])], &[(1001, 1000, 1.0)]);
    let many: Vec<(&str, &str, &[u8])> =
        vec![("Fruity Limiter", "Fruity Limiter", &[][..]); MAX_MEMBERS + 1];
    let many = patcher_state(&many, &chain_links(MAX_MEMBERS as u32 + 1, 1.0));
    let t = crate::mixer::track_mut(&mut a.state.session, 2).unwrap();
    (t.slots[0], t.slots[1]) = (patcher(&empty), patcher(&many));
    let msg = open_patchers(&mut a.state.session, &[]).unwrap();
    assert!(
        msg.ends_with(&format!("slot 2 (more than {MAX_MEMBERS} effects)")),
        "{msg}"
    );
    assert_eq!(members(&a.state.session, 2, 0), Some(vec![]));
    crate::project_plugins::NATIVE_FIRST.with(|n| n.set(None));
}

/// Wrap all in container: the track's two hosted effects become one container in the slot the command was used on,
/// with their levels; the other slot is emptied; the chain plays the slot; one undo puts both slots and their
/// instances back. Wrap in container on one slot does the same for that slot only.
#[test]
fn wrap_the_tracks_effects_in_a_container() {
    let (mut a, first, second) = two_effects();
    if let Some(m) = crate::mixer::track_mut(&mut a.state.session, 2) {
        m.slot_mix[1] = 0.5;
    }
    // The slot's name and colour go with the container; the emptied slot's go.
    crate::mixer::set_slot_label(&mut a.state.session, 2, 1, Some("Echo".into()));
    crate::mixer::set_slot_color(
        &mut a.state.session,
        2,
        0,
        Some(model::Rgb { r: 1, g: 2, b: 3 }),
    );
    let menu = crate::mixer::slot_menu(&a, 1, 0.0, 0.0);
    let item = |label: &str| {
        menu.items
            .iter()
            .find(|i| i.label == label)
            .unwrap()
            .clone()
    };
    assert!(item(WRAP).enabled && item(WRAP_ALL).enabled);
    assert_eq!(item(WRAP_ALL).cmd, Cmd::Mixer(MCmd::Wrap(1, true)));
    crate::playlist::run(&mut a, item(WRAP_ALL).cmd);
    tick(&mut a);
    let t = crate::mixer::track(&a.state.session, 2).unwrap();
    assert!(t.slots[0].is_none(), "the other slot is emptied");
    assert_eq!(
        t.slots[1].as_ref().map(|p| p.name.as_str()),
        Some(CONTAINER)
    );
    assert_eq!((t.slot_mix[1], t.slot_on[1]), (1.0, true));
    assert_eq!(
        crate::mixer::slot_names_of(&a.state.session.project)
            .get(&(2, 1))
            .map(String::as_str),
        Some("Echo")
    );
    assert!(crate::mixer::slot_colors_of(&a.state.session.project).is_empty());
    let list = members(&a.state.session, 2, 1).unwrap();
    assert_eq!(names(&a, 1), [first.clone(), second.clone()]);
    assert_eq!((list[0].id, list[1].id), (1, 2));
    assert_eq!((list[0].wet, list[0].dry), (1.0, 0.0));
    assert!((list[1].wet - 0.5).abs() < 1e-6 && (list[1].dry - 0.5).abs() < 1e-6);
    assert!(
        !a.state.session.plugins.hosted.contains_key(&fx_key(2, 0))
            && !a.state.session.plugins.hosted.contains_key(&fx_key(2, 1))
    );
    let live = &a.state.session.plugins.containers[&fx_key(2, 1)];
    assert_eq!(live.fx.lock().unwrap().members.len(), 2);
    assert!(
        live.keys.iter().all(|k| k
            .is_some_and(|k| k >= MEMBER_KEY && a.state.session.plugins.hosted.contains_key(&k))),
        "members hosted under their own keys"
    );
    assert_eq!(
        a.state
            .session
            .plugins
            .effects()
            .iter()
            .filter(|e| (e.0, e.1) == (2, 1))
            .count(),
        1,
        "the chain plays the slot"
    );
    assert_eq!(
        a.state.session.plugins.effects().len(),
        1,
        "the members are not slots"
    );
    // The slot menu lists the members.
    let menu = crate::mixer::slot_menu(&a, 1, 0.0, 0.0);
    let list = menu
        .items
        .iter()
        .find(|i| i.label == "Container")
        .expect("the list");
    assert_eq!(
        list.children[1].label,
        format!("2. {second} (wet 50%, dry 50%)")
    );

    // Undo: both slots and their instances come back; the members go.
    crate::history_ui::undo(&mut a.state);
    tick(&mut a);
    let t = crate::mixer::track(&a.state.session, 2).unwrap();
    assert!(t.slots[0].is_some() && t.slots[1].as_ref().is_some_and(|p| p.name != CONTAINER));
    assert_eq!(t.slot_mix[1], 0.5);
    assert!(a.state.session.plugins.containers.is_empty());
    assert!(
        a.state.session.plugins.hosted.contains_key(&fx_key(2, 0))
            && a.state.session.plugins.hosted.contains_key(&fx_key(2, 1))
    );
    assert!(
        a.state
            .session
            .plugins
            .hosted
            .range(MEMBER_KEY..)
            .next()
            .is_none()
    );

    // Wrap in container: that slot only.
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, false)));
    tick(&mut a);
    let t = crate::mixer::track(&a.state.session, 2).unwrap();
    assert_eq!(
        t.slots[0].as_ref().map(|p| p.name.as_str()),
        Some(CONTAINER)
    );
    assert!(t.slots[1].as_ref().is_some_and(|p| p.name != CONTAINER));
    assert_eq!(members(&a.state.session, 2, 0).map(|m| m.len()), Some(1));
    assert!(
        a.state.session.plugins.hosted.contains_key(&fx_key(2, 1))
            && a.state
                .session
                .plugins
                .containers
                .contains_key(&fx_key(2, 0))
    );
    // Wrap all then takes the container's member and the other effect.
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, true)));
    tick(&mut a);
    assert_eq!(names(&a, 0), [first, second]);
    assert!(crate::mixer::track(&a.state.session, 2).unwrap().slots[1].is_none());
}

/// The container dropped on a slot with Shift wraps its effect, the same one undo step as the slot menu's Wrap in
/// container; dropped without Shift (or with Shift on an empty slot) it is an empty container in that slot, else in
/// the first free one, one step "Add effect".
#[test]
fn a_shift_drop_on_a_slot_wraps_its_effect() {
    let (mut a, first, second) = two_effects();
    assert_eq!(
        a.drop_container_on_slot(Some(0), true).as_deref(),
        Some("1 effect in a container")
    );
    tick(&mut a);
    assert_eq!(a.state.session.history.newest_done(), Some(WRAP));
    assert_eq!(names(&a, 0).as_slice(), std::slice::from_ref(&first));
    assert_eq!(
        crate::mixer::slot_name(&a.state.session, 2, 1).as_deref(),
        Some(second.as_str()),
        "the next slot stays as it is"
    );
    assert_eq!(crate::history_ui::undo(&mut a.state).as_deref(), Some(WRAP));
    tick(&mut a);
    assert!(members(&a.state.session, 2, 0).is_none());
    assert_eq!(
        crate::mixer::slot_name(&a.state.session, 2, 0).as_deref(),
        Some(first.as_str())
    );

    // Without Shift: an empty container in place of the delay.
    a.drop_container_on_slot(Some(1), false);
    tick(&mut a);
    assert_eq!(a.state.session.history.newest_done(), Some("Add effect"));
    assert_eq!(members(&a.state.session, 2, 1), Some(vec![]));
    assert!(
        a.state
            .session
            .plugins
            .containers
            .contains_key(&fx_key(2, 1))
            && !a.state.session.plugins.hosted.contains_key(&fx_key(2, 1))
    );
    assert_eq!(
        crate::history_ui::undo(&mut a.state).as_deref(),
        Some("Add effect")
    );
    tick(&mut a);
    assert_eq!(
        crate::mixer::slot_name(&a.state.session, 2, 1).as_deref(),
        Some(second.as_str())
    );
    // Beside the slots, and with Shift on an empty slot: the first free slot, the slot itself.
    a.drop_container_on_slot(None, true);
    a.drop_container_on_slot(Some(5), true);
    assert!(members(&a.state.session, 2, 2).is_some() && members(&a.state.session, 2, 5).is_some());
}

/// The container dropped on a channel with Shift wraps its instrument as the channel menu's Wrap in container; a
/// plain drop on the rack adds a channel holding an empty container.
#[test]
fn a_shift_drop_on_a_channel_wraps_its_instrument() {
    let mut a = trio_channel();
    let rows = a.state.session.project.channels.len();
    a.drop_container_on_rack(Some(0), true);
    ticks(&mut a);
    assert_eq!(a.state.session.history.newest_done(), Some(WRAP));
    assert!(is_container_channel(&a.state.session.project.channels[0]));
    assert_eq!(
        members(&a.state.session, 0, CHANNEL).unwrap()[0].name,
        crate::osc3::LEMON_TRIO
    );
    assert_eq!(a.state.session.project.channels.len(), rows);
    a.drop_container_on_rack(Some(0), false);
    ticks(&mut a);
    assert_eq!(
        a.state.session.history.newest_done(),
        Some(crate::history::ADD_CHANNEL)
    );
    assert_eq!(a.state.session.project.channels.len(), rows + 1);
    assert!(
        is_container_channel(&a.state.session.project.channels[rows])
            && members(&a.state.session, rows as u16, CHANNEL) == Some(vec![])
    );
    assert_eq!(a.state.selected_channel, rows);
    assert_eq!(
        crate::history_ui::undo(&mut a.state).as_deref(),
        Some(crate::history::ADD_CHANNEL)
    );
    assert_eq!(a.state.session.project.channels.len(), rows);
}
