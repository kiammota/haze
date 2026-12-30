// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The plugin window's ▸ menu (spec: ui/plugin-window.md "Docking and the window menu"): FL's entries; Detached and
/// Browse parameters work here, `fill_plugin_window_menu` and `presets::fill_window_menu` enable more. An effect slot's
/// window (`row` an `fx_key`) has no Piano roll and no Channel column, as in the original.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn plugin_window_menu(row: usize, detached: bool, x: f32, y: f32) -> Popup {
    // A container's effect has a slot effect's entries (Haze's design: spec plugins/patcher/README.md §4.3).
    let slot = crate::plugins::fx_of(row).is_some() || row >= crate::plugins::MEMBER_KEY;
    let mut items = vec![
        PItem::not_yet("Piano roll"),
        PItem::not_yet("Replace"),
        PItem::not_yet("Delete..."),
        PItem::head("Presets"),
        PItem::not_yet("Presets"),
        PItem::not_yet("Browse presets"),
        PItem::not_yet("Save preset as..."),
        PItem::not_yet("Add to favourites"),
        PItem::not_yet("Display preset name in preset selector").mark(Mark::Check(true)),
        PItem::head("A/B compare"),
        PItem::not_yet("Copy to B"),
        PItem::not_yet("Swap A / B"),
        PItem::head("Parameters"),
        PItem::new(
            "Link all parameters...",
            Cmd::Remote(crate::remote::RCmd::LinkAll(row)),
        ),
        PItem::new(
            "Show all parameters",
            Cmd::Param(crate::params::PCmd::Browse(row)),
        ),
        PItem::head("CPU"),
        PItem::not_yet("Allow threaded processing").mark(Mark::Check(true)),
        PItem::not_yet("Auto-bypass when silent").mark(Mark::Check(false)),
        PItem::sep(),
        PItem::not_yet("Rename, color and icon...").key("F2"),
        PItem::not_yet("Change color..."),
        PItem::not_yet("Random color"),
        PItem::not_yet("Change icon..."),
        // Named for what it does, not checked as in FL: Detach while docked, Attach while detached (owner, 2026-10-18).
        PItem::new(
            if detached { "Attach" } else { "Detach" },
            Cmd::PluginDetach(row, !detached),
        ),
        PItem::col(),
        PItem::head("Channel"),
        PItem::new(
            "Save channel state as...",
            Cmd::ChannelState(crate::channel_states::CsCmd::Save(row)),
        ),
        PItem::new(
            "Browse channel states",
            Cmd::ChannelState(crate::channel_states::CsCmd::Browse),
        ),
        PItem::sep(),
        PItem::new(
            "Route to free mixer track",
            Cmd::Rack(crate::rack::RCmd::AssignFree(row)),
        )
        .key("Ctrl+L"),
    ];
    if slot {
        items.remove(0);
        if let Some(c) = items.iter().position(|i| i.col) {
            items.truncate(c);
        }
    }
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Plugin window menu > CPU (spec: ui/plugin-window.md "CPU"): flips Smart disable (`smart`) or Allow threaded processing
/// of the plugin in window `key`, one undo step. Saved with the plugin (event 212's flags); the engine renders the same.
pub fn flip_plugin_cpu(s: &mut State, key: usize, smart: bool) {
    if plugin_cpu(&s.session, key).is_none() {
        return;
    }
    let flip = |c: &mut model::PluginCpu| {
        let b = if smart {
            &mut c.smart_disable
        } else {
            &mut c.threaded
        };
        *b = !*b;
    };
    let name = if smart {
        "Auto-bypass when silent"
    } else {
        "Threaded processing"
    };
    if let Some((t, k, id)) = crate::edit::container::of_key(&s.session, key) {
        crate::container_ui::edit_own(s, t, k, id, name, |m| flip(&mut m.cpu));
        return;
    }
    crate::mixer::track_ids(s);
    let c = match crate::plugins::fx_of(key) {
        Some((t, k)) => crate::mixer::track(&s.session, t).map(|m| {
            let mut cpu = m.slot_cpu(usize::from(k));
            flip(&mut cpu);
            Command::SetSlot {
                track: m.id.0,
                slot: k,
                enabled: None,
                mix: None,
                name: None,
                color: None,
                sidechain: None,
                auto_bypass: Some(cpu.smart_disable),
                threaded: Some(cpu.threaded),
            }
        }),
        None => s.session.project.channels.get(key).map(|ch| {
            let mut cpu = ch.misc.cpu;
            flip(&mut cpu);
            let mut c = Command::set_channel(ch.id.0);
            if let Command::SetChannel {
                auto_bypass,
                threaded,
                ..
            } = &mut c
            {
                (*auto_bypass, *threaded) = (Some(cpu.smart_disable), Some(cpu.threaded));
            }
            c
        }),
    };
    if let Some(Err(e)) = c.map(|c| crate::control_ui::command(s, name, None, vec![c])) {
        s.message = Some(e);
    }
}

/// Enables the window menu's entries that act on the window's channel or slot (`key`, a rack row or a `fx_key`; spec:
/// ui/plugin-window.md "Haze: the channel and slot entries"). A channel's window: Piano roll, Delete...,
/// Rename, color and icon..., Change color... and Random color are the rack's channel menu entries of those names
/// (ui/channel-rack.md §18), the boxes opening at the mouse as the picker's do. An effect slot's window: Replace ▸,
/// Delete... and Rename, color and icon... are the mixer slot menu's (ui/mixer.md §7.2), on that slot whichever track
/// is selected, and so are Change color... ▸ and Random color (the slot's colour). Both: the CPU entries (`fill_cpu`).
pub fn fill_plugin_window_menu(s: &State, key: usize, menu: &mut Popup) {
    use crate::mixer::MCmd;
    use crate::rack::RCmd;
    let set = |it: &mut PItem, cmd: Cmd| {
        it.cmd = cmd;
        it.enabled = true;
    };
    // Every command of a slot's entries runs with its track selected.
    fn on_track(t: u16, items: &mut [PItem]) {
        for it in items.iter_mut() {
            if it.cmd != Cmd::Nothing {
                it.cmd = Cmd::SlotWin(t, Box::new(std::mem::replace(&mut it.cmd, Cmd::Nothing)));
            }
            on_track(t, &mut it.children);
        }
    }
    // A container's effect: Replace ▸ puts another effect in its place (an instrument, another instrument), Delete...
    // removes it from the container. Its own name, colour, icon and CPU switches are a slot's entries on the member
    // (Haze's design, spec: plugins/patcher/README.md §4.5), each one undo step, saved with the container.
    if let Some(&(t, k, id)) = s.session.plugin_members.get(&key) {
        let Some(list) = crate::edit::container::members(&s.session, t, k) else {
            return;
        };
        let Some(i) = list.iter().position(|m| m.id == id) else {
            return;
        };
        let target = if list[i].instrument {
            crate::plugin_menu::Target::MemberInst(k, i)
        } else {
            crate::plugin_menu::Target::Member(k, i)
        };
        for it in menu.items.iter_mut() {
            match &*it.label {
                "Replace" => {
                    *it = PItem::new(
                        "Replace",
                        Cmd::PluginPalette {
                            target,
                            track: Some(t),
                            anchor: Some(crate::app::Win::Plugin),
                            replacing: true,
                        },
                    )
                    .mark(Mark::Icon(crate::icons::Icon::Search));
                }
                "Delete..." => set(
                    it,
                    Cmd::SlotWin(
                        t,
                        Box::new(Cmd::Mixer(MCmd::Member(k, i, crate::container::Op::Remove))),
                    ),
                ),
                "Rename, color and icon..." => set(
                    it,
                    Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::MemberRename(k, i)))),
                ),
                "Change color..." => {
                    let mut colors =
                        crate::mixer::color_items(|c| Cmd::Mixer(MCmd::MemberColor(k, i, c)));
                    on_track(t, &mut colors);
                    *it = PItem::sub("Change color...", colors);
                }
                "Random color" => set(
                    it,
                    Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::MemberRandomColor(k, i)))),
                ),
                "Change icon..." => *it = PItem::sub("Change icon...", icon_items(&s.session, key)),
                _ => {}
            }
        }
        fill_cpu(&s.session, key, menu);
        return;
    }
    if let Some((t, k)) = crate::plugins::fx_of(key) {
        for it in menu.items.iter_mut() {
            match &*it.label {
                "Replace" => {
                    *it = PItem::new(
                        "Replace",
                        Cmd::PluginPalette {
                            target: crate::plugin_menu::Target::Fx(Some(k)),
                            track: Some(t),
                            anchor: Some(crate::app::Win::Plugin),
                            replacing: true,
                        },
                    )
                    .mark(Mark::Icon(crate::icons::Icon::Search));
                }
                "Delete..." => set(
                    it,
                    Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::SlotDelete(k)))),
                ),
                "Rename, color and icon..." => set(
                    it,
                    Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::SlotRename(k)))),
                ),
                "Change color..." => {
                    let mut colors =
                        crate::mixer::color_items(|c| Cmd::Mixer(MCmd::SlotColor(k, c)));
                    on_track(t, &mut colors);
                    *it = PItem::sub("Change color...", colors);
                }
                "Random color" => set(
                    it,
                    Cmd::SlotWin(t, Box::new(Cmd::Mixer(MCmd::SlotRandomColor(k)))),
                ),
                "Change icon..." => *it = PItem::sub("Change icon...", icon_items(&s.session, key)),
                _ => {}
            }
        }
        fill_cpu(&s.session, key, menu);
        return;
    }
    let Some(ch) = s.session.project.channels.get(key).map(|c| c.index) else {
        return;
    };
    for it in menu.items.iter_mut() {
        match &*it.label {
            "Piano roll" => set(it, Cmd::Rack(RCmd::PianoRoll(key))),
            "Delete..." => set(it, Cmd::Rack(RCmd::Delete(key))),
            "Rename, color and icon..." => set(it, Cmd::Pick(PickCmd::Rename, ch)),
            "Change color..." => set(it, Cmd::Pick(PickCmd::ChangeColor, ch)),
            "Random color" => set(it, Cmd::Rack(RCmd::RandomColor(key))),
            "Change icon..." => *it = PItem::sub("Change icon...", icon_items(&s.session, key)),
            _ => {}
        }
    }
    fill_cpu(&s.session, key, menu);
}

/// The window menu's CPU entries, ticked from the plugin's switches; greyed (with the defaults' ticks) for a channel
/// hosting no plugin, as in the original.
pub fn fill_cpu(s: &crate::session::Session, key: usize, menu: &mut Popup) {
    let Some(c) = plugin_cpu(s, key) else { return };
    for it in menu.items.iter_mut() {
        let (on, smart) = match &*it.label {
            "Allow threaded processing" => (c.threaded, false),
            "Auto-bypass when silent" => (c.smart_disable, true),
            _ => continue,
        };
        it.cmd = Cmd::PluginCpu(key, smart);
        it.enabled = true;
        it.mark = Mark::Check(on);
    }
}
