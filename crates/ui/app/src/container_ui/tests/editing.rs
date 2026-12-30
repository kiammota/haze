// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The container's list: moving a member keeps its instance; removing one drops it; Add effect ▸ adds the effect
/// at the end from its defaults; each is one undo step, and an undo of a removal brings the member back with the
/// state its instance had.
#[test]
fn edit_the_containers_list() {
    let (mut a, first, second) = two_effects();
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, true)));
    tick(&mut a);
    let keys = |a: &App| {
        a.state.session.plugins.containers[&fx_key(2, 0)]
            .keys
            .clone()
    };
    let before = keys(&a);
    assert_eq!(
        label(1, &members(&a.state.session, 2, 0).unwrap()[1]),
        format!("2. {second} (wet 100%, dry 0%)")
    );
    let ops = &menu_of(&mut a, 1);
    assert_eq!(
        ops.iter().map(|i| i.label.as_ref()).collect::<Vec<_>>(),
        [
            "Open editor",
            "Wet: 100%",
            "Dry: 0%",
            "Move up",
            "Move down",
            "Remove"
        ]
    );
    assert!(
        ops[3].enabled && !ops[4].enabled,
        "the last one moves up only"
    );
    // Move up.
    crate::playlist::run(&mut a, ops[3].cmd.clone());
    tick(&mut a);
    assert_eq!(names(&a, 0), [second.clone(), first.clone()]);
    assert_eq!(
        keys(&a),
        vec![before[1], before[0]],
        "the instances are kept"
    );
    assert_eq!(crate::history_ui::undo(&mut a.state).as_deref(), Some(MOVE));
    assert_eq!(crate::history_ui::redo(&mut a.state).as_deref(), Some(MOVE));
    tick(&mut a);
    assert_eq!(
        keys(&a),
        vec![before[1], before[0]],
        "and kept through an undo and a redo"
    );
    // A member's state, as its window would leave it, then Remove.
    let k = before[1].unwrap();
    let state = a.state.session.plugins.hosted[&k]
        .plugin
        .lock()
        .unwrap()
        .save_state()
        .unwrap();
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Member(0, 0, Op::Remove)));
    tick(&mut a);
    assert_eq!(names(&a, 0).as_slice(), std::slice::from_ref(&first));
    assert!(
        !a.state.session.plugins.hosted.contains_key(&k),
        "its instance goes"
    );
    assert_eq!(
        a.state.session.plugins.containers[&fx_key(2, 0)]
            .fx
            .lock()
            .unwrap()
            .members
            .len(),
        1
    );
    crate::history_ui::undo(&mut a.state);
    tick(&mut a);
    assert_eq!(names(&a, 0), [second.clone(), first.clone()]);
    assert_eq!(members(&a.state.session, 2, 0).unwrap()[0].state, state);
    // Add effect: the plugin palette of an empty slot, adding at the end.
    a.container_act(CAct::Add);
    let lim = crate::plugin_palette::cmd_of(&a.state, &first).expect("the limiter in the palette");
    assert!(matches!(&lim, Cmd::SlotWin(2, c) if matches!(**c, Cmd::Mixer(MCmd::MemberAdd(0, _)))));
    crate::playlist::run(&mut a, lim);
    tick(&mut a);
    assert_eq!(names(&a, 0), [second, first.clone(), first]);
    assert_eq!(members(&a.state.session, 2, 0).unwrap()[2].id, 3);
    // The smallest free id: a removed member's comes back to the next one added.
    let with = |ids: &[u32]| -> Vec<Member> {
        ids.iter()
            .map(|&id| Member {
                id,
                ..members(&a.state.session, 2, 0).unwrap()[0].clone()
            })
            .collect()
    };
    assert_eq!(free_id(&with(&[2, 3])), Some(1));
    assert_eq!(free_id(&with(&[1, 2, 4])), Some(3));
    assert_eq!(
        free_id(&with(&(1..=MEMBER_IDS).collect::<Vec<_>>())),
        None,
        "at most 15"
    );
    assert_eq!(
        a.state.session.plugins.containers[&fx_key(2, 0)]
            .fx
            .lock()
            .unwrap()
            .members
            .len(),
        3
    );
    assert_eq!(crate::history_ui::undo(&mut a.state).as_deref(), Some(ADD));
    assert_eq!(crate::history_ui::redo(&mut a.state).as_deref(), Some(ADD));
    tick(&mut a);
    // A save stores the members' states.
    let mut proj = a.state.session.project.clone();
    crate::project_plugins::store_hosted(&mut proj, &a.state.session.plugins);
    let saved = proj.mixer.iter().find(|m| m.index == 2).unwrap().slots[0]
        .as_ref()
        .map(|p| decode(&p.state).unwrap())
        .unwrap();
    assert!(saved.iter().all(|m| !m.state.is_empty()));
    // Every member window has a title.
    #[cfg(plugin_windows)]
    assert_eq!(a.member_infos().len(), 3);
}

/// The container's window (spec plugins/patcher/README.md §4.3): opening the slot shows it; each member has wet and
/// dry knobs, a drag on one is one undo step on the list's level and the chain follows; a level the chain plays
/// (automation) turns its knob without touching the list; a right click on a knob gives Reset and its level's
/// parameter menu, on a name the member's menu; the window closes when its container goes. Painted, its controls
/// are there.
#[test]
fn the_containers_window() {
    use crate::app::Action;
    use crate::typein::Target as T;
    let (mut a, _, second) = two_effects();
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, true)));
    tick(&mut a);
    crate::mixer::select(&mut a.state, 1, false);
    a.open_fx(2, 0);
    assert!(a.state.shown(Win::Container) && a.state.container.at == (2, 0));
    assert_eq!(member_count(&a.state.session, 2, 0), Some(2));
    tick(&mut a);
    assert_eq!(
        a.state.container.live.get(&2),
        Some(&(1.0, 0.0)),
        "the chain's levels"
    );
    let (wet, dry) = (
        KnobId::Member(2, 0, 2, true),
        KnobId::Member(2, 0, 2, false),
    );
    assert_eq!(a.state.knob_text(wet), format!("{second} wet: 100%"));
    assert_eq!(
        (wet.target(), dry.default_value()),
        (T::Member(2, 0, 2, true), 0.0)
    );

    // A drag: the list's level, one step; the chain plays it.
    a.state.session.history.reset();
    a.mouse = (500.0, 500.0);
    a.act(Action::Knob(wet));
    a.mouse_move(500.0, 600.0);
    a.mouse_move(500.0, 756.0);
    a.mouse_up();
    tick(&mut a);
    let want = 1.0 - 256.0 / 1024.0;
    assert!((members(&a.state.session, 2, 0).unwrap()[1].wet - want).abs() < 1e-5);
    assert_eq!(a.state.session.history.len(), 1, "one step for the drag");
    assert!(
        (a.state.session.plugins.containers[&fx_key(2, 0)]
            .fx
            .lock()
            .unwrap()
            .members[1]
            .wet
            - want)
            .abs()
            < 1e-5
    );
    assert!((a.state.knob(wet) - want).abs() < 1e-5);
    assert_eq!(
        crate::history_ui::undo(&mut a.state).as_deref(),
        Some(LEVEL)
    );
    tick(&mut a);
    assert_eq!(members(&a.state.session, 2, 0).unwrap()[1].wet, 1.0);
    assert_eq!(
        a.state.session.plugins.containers[&fx_key(2, 0)]
            .fx
            .lock()
            .unwrap()
            .members[1]
            .wet,
        1.0
    );

    // A level the chain plays (as automation sets it) turns the knob; the list keeps its own.
    a.state.session.plugins.containers[&fx_key(2, 0)]
        .fx
        .lock()
        .unwrap()
        .set_levels(1, 0.3, 0.7);
    tick(&mut a);
    assert!((a.state.knob(wet) - 0.3).abs() < 1e-6 && (a.state.knob(dry) - 0.7).abs() < 1e-6);
    assert_eq!(members(&a.state.session, 2, 0).unwrap()[1].wet, 1.0);

    // Right clicks: a knob's menu, a name's menu.
    assert!(a.container_right(&Action::Knob(dry)));
    let menu = a.state.playlist.popup.take().unwrap().items;
    assert_eq!(menu[0].label, "Reset");
    assert_eq!(
        cmd_of(&menu, "Enter value..."),
        Cmd::TypeIn(T::Member(2, 0, 2, false))
    );
    assert_eq!(
        cmd_of(&menu, "Create automation clip"),
        Cmd::CreateAutomation(
            level_target(&a.state.session, 2, 0, 2, false).unwrap(),
            level_name(&a.state.session, 2, 0, 2, false),
            0.0
        )
    );
    a.state.set_knob(dry, 0.4);
    a.state.session.history.reset();
    crate::playlist::run(&mut a, menu[0].cmd.clone());
    assert_eq!(
        members(&a.state.session, 2, 0).unwrap()[1].dry,
        0.0,
        "Reset: back to dry 0"
    );
    assert_eq!(a.state.session.history.newest_done(), Some(LEVEL));
    assert!(a.container_right(&Action::Container(CAct::Open(0))));
    let ops = a.state.playlist.popup.take().unwrap().items;
    assert_eq!(
        ops.iter().map(|i| i.label.as_ref()).collect::<Vec<_>>(),
        [
            "Open editor",
            "Wet: 100%",
            "Dry: 0%",
            "Move up",
            "Move down",
            "Remove"
        ]
    );
    assert_eq!(
        ops[4].cmd,
        Cmd::SlotWin(2, Box::new(Cmd::Mixer(MCmd::Member(0, 0, Op::Down)))),
        "on the container's track"
    );

    // Painted: the knobs, the menu buttons and Add effect are in the window.
    {
        let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        a.state.raise(Win::Container);
        a.paint(&mut c, None);
        let win = crate::views::container::rect(&a.state);
        for act in [
            Action::Knob(wet),
            Action::Knob(dry),
            Action::Container(CAct::Menu(1)),
            Action::Container(CAct::Open(0)),
            Action::Container(CAct::Add),
        ] {
            let r = a
                .hits
                .iter()
                .rev()
                .find(|h| h.action == act)
                .unwrap_or_else(|| panic!("no hit for {act:?}"))
                .rect;
            assert!(win.contains(r.cx(), r.cy()), "{act:?} in the window");
        }
    }

    // The container gone, the window goes.
    crate::playlist::run(
        &mut a,
        Cmd::SlotWin(2, Box::new(Cmd::Mixer(MCmd::SlotDelete(0)))),
    );
    tick(&mut a);
    assert!(!a.state.shown(Win::Container));
}

/// A member's own name, colour, icon and CPU switches (spec §4.5): the member window's entries set them, one undo
/// step each; the name shows in the container's list, the window's title and clip names; Auto-bypass when silent
/// reaches the chain without rebuilding it; Wrap all gives an emptied slot's name, colour, icon and switches to its
/// member; all of it is saved with the container (state version 4) and opened again from a .lemon file. A version 3
/// state opens with the defaults.
#[test]
fn a_members_own_name_colour_icon_and_cpu() {
    use crate::playlist::{fill_plugin_window_menu, plugin_window_menu};
    let (mut a, first, second) = two_effects();
    let red = model::Rgb::new(0xc8, 0x50, 0x4a);
    crate::mixer::set_slot_label(&mut a.state.session, 2, 0, Some("Glue".into()));
    crate::mixer::set_slot_color(&mut a.state.session, 2, 0, Some(red));
    if let Some(m) = crate::mixer::track_mut(&mut a.state.session, 2) {
        m.slot_cpu[0].smart_disable = true;
    }
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(1, true)));
    tick(&mut a);
    let list = members(&a.state.session, 2, 1).unwrap();
    assert_eq!(
        (
            list[0].label.as_deref(),
            list[0].color,
            list[0].cpu.smart_disable
        ),
        (Some("Glue"), Some(red), true),
        "the emptied slot's go with its effect"
    );
    assert_eq!(
        (list[1].label.as_deref(), list[1].cpu.smart_disable),
        (None, false)
    );
    assert_eq!(
        (list[0].shown(), list[1].shown()),
        ("Glue", second.as_str())
    );
    assert!(
        a.state.session.plugins.containers[&fx_key(2, 1)]
            .fx
            .lock()
            .unwrap()
            .members[0]
            .smart,
        "the chain plays the switch"
    );
    let key = a.state.session.plugins.containers[&fx_key(2, 1)].keys[1].unwrap();
    crate::mixer::select(&mut a.state, 1, false);
    let menu = |a: &App| {
        let mut m = plugin_window_menu(key, false, 0.0, 0.0);
        fill_plugin_window_menu(&a.state, key, &mut m);
        m.items
    };
    let entry = |items: &[PItem], label: &str| {
        items
            .iter()
            .find(|i| i.label == label && !i.head)
            .unwrap_or_else(|| panic!("{label}"))
            .clone()
    };
    let items = menu(&a);
    for label in [
        "Rename, color and icon...",
        "Change color...",
        "Random color",
        "Change icon...",
        "Allow threaded processing",
        "Auto-bypass when silent",
    ] {
        assert!(entry(&items, label).enabled, "{label} works");
    }

    // Rename: the inline box, one step; shown in the list and the window's title, and in clip names.
    let rename = entry(&items, "Rename, color and icon...").cmd;
    assert_eq!(
        rename,
        Cmd::SlotWin(2, Box::new(Cmd::Mixer(MCmd::MemberRename(1, 1))))
    );
    crate::playlist::run(&mut a, rename);
    let e = a.state.playlist.edit.as_ref().unwrap();
    assert_eq!(
        (e.target, e.text.as_str()),
        (
            crate::playlist::EditTarget::MemberName(2, 1, 2),
            second.as_str()
        )
    );
    a.state.playlist.edit.as_mut().unwrap().text = "Echo".into();
    crate::playlist::commit_edit(&mut a.state);
    assert_eq!(a.state.session.history.newest_done(), Some(NAME));
    assert_eq!(
        label(1, &members(&a.state.session, 2, 1).unwrap()[1]),
        "2. Echo (wet 100%, dry 0%)"
    );
    assert!(crate::params::owner_name(&a.state.session, key).starts_with("Echo in "));
    #[cfg(plugin_windows)]
    assert!(a.member_infos()[&key].name.starts_with("Echo ("));
    crate::history_ui::undo(&mut a.state);
    assert_eq!(members(&a.state.session, 2, 1).unwrap()[1].label, None);
    crate::history_ui::redo(&mut a.state);

    // Change color... ▸ and Random color, Change icon... ▸: one step each.
    let colors = entry(&menu(&a), "Change color...");
    crate::playlist::run(&mut a, colors.children[1].cmd.clone());
    assert_eq!(
        (
            members(&a.state.session, 2, 1).unwrap()[1].color,
            a.state.session.history.newest_done()
        ),
        (Some(red), Some(COLOR))
    );
    let random = entry(&menu(&a), "Random color").cmd;
    crate::playlist::run(&mut a, random);
    assert!(members(&a.state.session, 2, 1).unwrap()[1].color.is_some());
    let icons = entry(&menu(&a), "Change icon...");
    let (name, icon) = crate::playlist::ICONS[2];
    let pick = icons
        .children
        .iter()
        .find(|i| i.label == name)
        .unwrap()
        .cmd
        .clone();
    crate::playlist::run(&mut a, pick);
    assert_eq!(
        (
            members(&a.state.session, 2, 1).unwrap()[1].icon,
            a.state.session.history.newest_done()
        ),
        (Some(icon), Some(ICON))
    );
    assert_eq!(
        entry(&menu(&a), "Change icon...")
            .children
            .iter()
            .find(|i| i.label == name)
            .unwrap()
            .mark,
        crate::playlist::Mark::Check(true)
    );
    crate::history_ui::undo(&mut a.state);
    assert_eq!(members(&a.state.session, 2, 1).unwrap()[1].icon, None);
    crate::history_ui::redo(&mut a.state);

    // The CPU switches: one step each; Auto-bypass reaches the chain, keeping its instances.
    let keys = a.state.session.plugins.containers[&fx_key(2, 1)]
        .keys
        .clone();
    let smart = entry(&menu(&a), "Auto-bypass when silent");
    assert_eq!(
        (smart.cmd.clone(), smart.mark),
        (
            Cmd::PluginCpu(key, true),
            crate::playlist::Mark::Check(false)
        )
    );
    crate::playlist::run(&mut a, smart.cmd);
    crate::playlist::run(&mut a, Cmd::PluginCpu(key, false));
    tick(&mut a);
    assert_eq!(
        members(&a.state.session, 2, 1).unwrap()[1].cpu,
        model::PluginCpu {
            threaded: false,
            smart_disable: true
        }
    );
    assert!(
        a.state.session.plugins.containers[&fx_key(2, 1)]
            .fx
            .lock()
            .unwrap()
            .members[1]
            .smart
    );
    assert_eq!(a.state.session.plugins.containers[&fx_key(2, 1)].keys, keys);
    assert_eq!(
        entry(&menu(&a), "Allow threaded processing").mark,
        crate::playlist::Mark::Check(false)
    );
    assert_eq!(
        crate::history_ui::undo(&mut a.state).as_deref(),
        Some("Threaded processing")
    );
    assert_eq!(
        crate::history_ui::undo(&mut a.state).as_deref(),
        Some("Auto-bypass when silent")
    );
    tick(&mut a);
    assert!(
        !a.state.session.plugins.containers[&fx_key(2, 1)]
            .fx
            .lock()
            .unwrap()
            .members[1]
            .smart
    );
    crate::history_ui::redo(&mut a.state);
    crate::history_ui::redo(&mut a.state);
    tick(&mut a);
    // Switch auto-bypass for all plugins switches the members' too (all on, then all off), one step.
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::AutoBypassAll));
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::AutoBypassAll));
    assert!(
        members(&a.state.session, 2, 1)
            .unwrap()
            .iter()
            .all(|m| !m.cpu.smart_disable)
    );
    crate::history_ui::undo(&mut a.state);
    assert!(
        members(&a.state.session, 2, 1)
            .unwrap()
            .iter()
            .all(|m| m.cpu.smart_disable)
    );
    tick(&mut a);

    // Replace ▸ starts the new effect afresh: no name, colour or icon, a new plugin's switches.
    let saved = members(&a.state.session, 2, 1).unwrap();
    let lim = a
        .state
        .session
        .plugins
        .effects
        .iter()
        .position(|e| e.desc.name == first)
        .unwrap();
    crate::playlist::run(
        &mut a,
        Cmd::SlotWin(2, Box::new(Cmd::Mixer(MCmd::MemberReplace(1, 0, lim)))),
    );
    let m = &members(&a.state.session, 2, 1).unwrap()[0];
    assert_eq!(
        (m.label.as_ref(), m.color, m.icon, m.cpu),
        (None, None, None, model::PluginCpu::default())
    );
    crate::history_ui::undo(&mut a.state);
    tick(&mut a);
    assert_eq!(members(&a.state.session, 2, 1).unwrap(), saved);

    // Saved in a .lemon file and opened again.
    let d = std::env::temp_dir().join(format!("lemon-container-own-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let path = d.join("Own.lemon");
    a.save_to(path.clone());
    let saved = members(&a.state.session, 2, 1).unwrap();
    let mut back = App::new(None);
    back.state.session.plugins = crate::plugins::Plugins::default();
    back.state.session.plugins.effects = crate::plugins::builtin_effects();
    back.open(path);
    tick(&mut back);
    let opened = members(&back.state.session, 2, 1).unwrap();
    assert_eq!(opened, saved);
    assert_eq!(
        (
            opened[1].label.as_deref(),
            opened[1].icon,
            opened[1].cpu.smart_disable
        ),
        (Some("Echo"), Some(icon), true)
    );
    let _ = std::fs::remove_dir_all(&d);

    // A version 3 state: the members' defaults.
    let mut v3 = encode(&[Member {
        id: 1,
        uid: "clap:a".into(),
        name: "A".into(),
        wet: 1.0,
        ..Member::default()
    }]);
    v3[4..8].copy_from_slice(&3u32.to_le_bytes());
    v3.truncate(v3.len() - 16);
    let m = &decode(&v3).unwrap()[0];
    assert_eq!(
        (m.cpu, m.label.as_ref(), m.color, m.icon),
        (model::PluginCpu::default(), None, None, None)
    );
}

/// A member's wet and dry: the list's Wet: …% ▸ and Dry: …% ▸ Enter value... open the value box in percent; each
/// typed value is one undo step; the chain takes the levels and keeps its instances.
#[test]
fn a_members_wet_and_dry() {
    use crate::typein::Target;
    use crate::typein_ui::accept;
    use crate::typein_ui::text;
    let (mut a, _, second) = two_effects();
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, true)));
    tick(&mut a);
    let keys = a.state.session.plugins.containers[&fx_key(2, 0)]
        .keys
        .clone();
    let ops = &menu_of(&mut a, 1);
    let (wet, dry) = (
        Target::Member(2, 0, 2, true),
        Target::Member(2, 0, 2, false),
    );
    assert_eq!(
        (
            ops[1].label.as_ref(),
            cmd_of(&ops[1].children, "Enter value...")
        ),
        ("Wet: 100%", Cmd::TypeIn(wet))
    );
    assert_eq!(
        (
            ops[2].label.as_ref(),
            cmd_of(&ops[2].children, "Enter value...")
        ),
        ("Dry: 0%", Cmd::TypeIn(dry))
    );
    assert_eq!(text(&a.state, wet, false), "100%");
    assert_eq!(
        crate::typein_ui::caption(&a.state, dry),
        format!(
            "Value for {} - {second} dry",
            crate::mixer::name(&a.state.session, 2)
        )
    );
    accept(&mut a.state, wet, false, "60");
    accept(&mut a.state, dry, false, "40%");
    tick(&mut a);
    let m = &members(&a.state.session, 2, 0).unwrap()[1];
    assert!((m.wet - 0.6).abs() < 1e-6 && (m.dry - 0.4).abs() < 1e-6);
    let live = &a.state.session.plugins.containers[&fx_key(2, 0)];
    assert_eq!(live.keys, keys, "the instances are kept");
    let c = live.fx.lock().unwrap();
    assert!(
        (c.members[1].wet - 0.6).abs() < 1e-6 && (c.members[1].dry - 0.4).abs() < 1e-6,
        "the chain plays the levels"
    );
    drop(c);
    assert_eq!(
        crate::history_ui::undo(&mut a.state).as_deref(),
        Some(LEVEL)
    );
    tick(&mut a);
    assert_eq!(members(&a.state.session, 2, 0).unwrap()[1].dry, 0.0);
    assert_eq!(
        a.state.session.plugins.containers[&fx_key(2, 0)]
            .fx
            .lock()
            .unwrap()
            .members[1]
            .dry,
        0.0
    );
    assert_eq!(a.state.session.plugins.containers[&fx_key(2, 0)].keys, keys);
}

/// A member window's menu has a slot effect's entries (no Piano roll, no channel column): Replace ▸ puts another
/// effect in the member's place, keeping its id and levels (one undo step); Delete... removes it from the container.
#[test]
fn a_member_windows_menu() {
    let (mut a, first, second) = two_effects();
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, true)));
    tick(&mut a);
    a.state.set_knob(KnobId::Member(2, 0, 2, false), 0.25);
    tick(&mut a);
    crate::mixer::select(&mut a.state, 1, false);
    let key = a.state.session.plugins.containers[&fx_key(2, 0)].keys[1].unwrap();
    let mut m = crate::playlist::plugin_window_menu(key, false, 0.0, 0.0);
    crate::playlist::fill_plugin_window_menu(&a.state, key, &mut m);
    assert!(
        !m.items
            .iter()
            .any(|i| i.col || i.label == "Piano roll" || i.label == "Route to free mixer track"),
        "a slot's set"
    );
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
    let lim = crate::plugin_palette::cmd_of(&a.state, &first).expect("the effects to pick");
    assert!(
        matches!(&lim, Cmd::SlotWin(2, c) if matches!(**c, Cmd::Mixer(MCmd::MemberReplace(0, 1, _))))
    );
    crate::playlist::run(&mut a, lim);
    tick(&mut a);
    assert_eq!(names(&a, 0), [first.clone(), first.clone()]);
    let m2 = members(&a.state.session, 2, 0).unwrap()[1].clone();
    assert_eq!(
        (m2.id, m2.wet, m2.dry),
        (2, 1.0, 0.25),
        "its id and levels stay"
    );
    assert_ne!(
        a.state.session.plugins.containers[&fx_key(2, 0)].keys[1],
        Some(key),
        "a new instance"
    );
    assert_eq!(
        crate::history_ui::undo(&mut a.state).as_deref(),
        Some(REPLACE)
    );
    tick(&mut a);
    assert_eq!(names(&a, 0), [first.clone(), second]);
    // Delete...: out of the container.
    let key = a.state.session.plugins.containers[&fx_key(2, 0)].keys[1].unwrap();
    let mut m = crate::playlist::plugin_window_menu(key, false, 0.0, 0.0);
    crate::playlist::fill_plugin_window_menu(&a.state, key, &mut m);
    let del = m
        .items
        .iter()
        .find(|i| i.label == "Delete...")
        .unwrap()
        .clone();
    assert_eq!(
        del.cmd,
        Cmd::SlotWin(2, Box::new(Cmd::Mixer(MCmd::Member(0, 1, Op::Remove))))
    );
    crate::playlist::run(&mut a, del.cmd);
    tick(&mut a);
    assert_eq!(names(&a, 0), [first]);
}

/// A member's window edits and presets are undo steps (spec §4.3): its instance's owner is the id made of its
/// container's slot's and its own, which finds it again after the list is reordered; a parameter's undo and a
/// state's undo reach it by that id.
#[test]
fn member_edits_and_presets_undo() {
    use crate::control::command::{
        key_owner, member_owner, owner_key, PluginSide, PLUGIN_PARAMETER, PLUGIN_PRESET,
    };
    let (mut a, _, _) = two_effects();
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Wrap(0, true)));
    tick(&mut a);
    a.params_tick();
    let key = a.state.session.plugins.containers[&fx_key(2, 0)].keys[1].unwrap();
    let slot = crate::mixer::track(&a.state.session, 2).unwrap().slots[0]
        .as_ref()
        .unwrap()
        .id
        .0;
    let owner = member_owner(slot, 2).unwrap();
    assert_eq!(
        a.state.session.plugins.hosted[&key].owner.0, owner,
        "hosted under its owner id"
    );
    assert_eq!(
        (
            owner_key(&a.state.session, owner),
            key_owner(&a.state.session, key)
        ),
        (Some(key), Some(owner))
    );
    assert_eq!(member_owner(slot, 16), None);
    // Moved to the front: the same owner finds it.
    crate::playlist::run(&mut a, Cmd::Mixer(MCmd::Member(0, 1, Op::Up)));
    tick(&mut a);
    assert_eq!(owner_key(&a.state.session, owner), Some(key));

    // A value typed in (or a window's gesture: the same step by owner): one step, undone on the instance.
    let id = a.state.session.plugins.param_infos(key)[0].id;
    let before = a.state.session.plugins.param_value(key, id).unwrap();
    let to = if before > 0.5 { 0.1 } else { 0.9 };
    assert!(
        a.state.session.plugins.hosted[&key]
            .plugin
            .lock()
            .unwrap()
            .set_param(id, to)
    );
    a.state.session.history.reset();
    crate::control_ui::param_set(&mut a.state, key, 0, Some(before), to);
    assert_eq!(
        a.state.session.history.newest_done(),
        Some(PLUGIN_PARAMETER)
    );
    crate::history_ui::undo(&mut a.state);
    a.host_commands();
    assert!(
        (a.state.session.plugins.param_value(key, id).unwrap() - before).abs() < 1e-6,
        "undone on the member"
    );
    crate::history_ui::redo(&mut a.state);
    a.host_commands();
    assert!((a.state.session.plugins.param_value(key, id).unwrap() - to).abs() < 1e-6);

    // A preset: the state and the preset shown before it come back on the member (its window's Presets box names
    // the preset); no name is touched.
    let shown = std::path::PathBuf::from("C:/x/Before.fst");
    let side = PluginSide {
        state: a.state.session.plugins.state(key).unwrap(),
        preset: Some(shown.clone()),
        name: None,
        fill: 0,
    };
    let names = crate::mixer::slot_names_of(&a.state.session.project).clone();
    crate::control::state_edit(&mut a.state.session, key, PLUGIN_PRESET, side);
    assert_eq!(a.state.session.history.newest_done(), Some(PLUGIN_PRESET));
    assert_eq!(a.state.session.plugins.presets.get(&key), None);
    crate::history_ui::undo(&mut a.state);
    a.host_commands();
    assert_eq!(
        a.state.session.plugins.presets.get(&key),
        Some(&shown),
        "the state went back into the member"
    );
    crate::history_ui::redo(&mut a.state);
    a.host_commands();
    assert_eq!(
        a.state.session.plugins.presets.get(&key),
        None,
        "and the redo takes the preset away again"
    );
    assert_eq!(crate::mixer::slot_names_of(&a.state.session.project), names);
}
