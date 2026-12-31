// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The saved mixer track states, one entry each running `cmd` with its file; a greyed "(no saved states)" without any.
pub(super) fn state_items(cmd: impl Fn(std::path::PathBuf) -> Cmd) -> Vec<PItem> {
    let v: Vec<PItem> = crate::mixer_state::list()
        .into_iter()
        .map(|(name, p)| PItem::new(name, cmd(p)))
        .collect();
    if v.is_empty() {
        vec![PItem::not_yet("(no saved states)")]
    } else {
        v
    }
}

/// Entries that do not apply to the master (its strip is fixed and starts no group).
pub(super) fn insert_only(n: u16, it: PItem) -> PItem {
    if n == 0 { it.off() } else { it }
}

/// Mixer-wide actions. Track actions remain in each track's context menu.
pub fn options_menu(s: &State, x: f32, y: f32) -> Popup {
    let items = vec![
        PItem::sub("Disk recording", crate::disk_rec_menu::items(s)),
        PItem::new(
            "Link all parameters...",
            Cmd::Remote(crate::remote::RCmd::LinkTrack(s.selected_mixer)),
        ),
        PItem::sub("Trim unused tracks", trim_items(&s.session)),
        PItem::new(AUTO_BYPASS_ALL_LABEL, Cmd::Mixer(MCmd::AutoBypassAll)),
        PItem::new(
            crate::prefs::SOLO_KEEPS_ROUTING.label,
            Cmd::Mixer(MCmd::SoloRouting),
        )
        .mark(Mark::Check(crate::prefs::check(
            &crate::prefs::SOLO_KEEPS_ROUTING,
        )))
        .hint(crate::prefs::SOLO_KEEPS_ROUTING_HINT),
        PItem::new(
            "Remove all audio editor instances",
            Cmd::Mixer(MCmd::RemoveTeslas),
        ),
        PItem::sep(),
        PItem::new(
            "Detached",
            Cmd::Detach(
                crate::app::Win::Mixer,
                !s.is_detached(crate::app::Win::Mixer),
            ),
        )
        .mark(Mark::Check(s.is_detached(crate::app::Win::Mixer))),
        PItem::sep(),
        PItem::new(
            "Mixer appearance & settings…",
            Cmd::SettingsGroup(
                crate::views::settings::APPEARANCE,
                crate::editor_settings::MIXER,
            ),
        ),
    ];
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Layout combo menu (§6.4): Wide, Wide 2 and Wide 3 are drawn (the same strip at 72, 80 and 88 px), and Wide alt
/// (Wide with the meter to the left of the fader). Compact, Compact 2 and Compact alt (narrower strips need the controls
/// re-laid out) and Extra large (each track's effects listed under it) are not drawn yet and stay greyed out.
pub fn layout_menu(s: &State, x: f32, y: f32) -> Popup {
    let mut items = Vec::new();
    for (i, &l) in LAYOUTS.iter().enumerate() {
        if i == 7 {
            items.push(PItem::sep());
        }
        let on = Mark::Radio(s.mixer.layout == i as u8);
        let drawn = crate::views::mixer::layout_strip_w(i as u8).is_some();
        items.push(
            if drawn {
                PItem::new(l, Cmd::Mixer(MCmd::Layout(i as u8)))
            } else {
                PItem::not_yet(l)
            }
            .mark(on),
        );
    }
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Empty slot: the effect list (§7.1), the plugin palette for this slot at the click (spec: ui/plugin-menu.md §1, §6;
/// its footer has the Plugin library).
pub(super) fn effect_palette(app: &mut App, slot: u8, at: (f32, f32)) {
    app.open_plugin_palette(crate::plugin_menu::Target::Fx(Some(slot)), at, None);
}

/// Filled slot ▸ (§7.2). Its Presets section works as in the plugin's window menu.
pub fn slot_menu(app: &App, slot: u8, x: f32, y: f32) -> Popup {
    let s = &app.state;
    let mx = |c: MCmd| Cmd::Mixer(c);
    // CPU: the plugin's switches, as in its window menu (spec: ui/plugin-window.md "CPU", audio/auto-bypass.md).
    let key = crate::plugins::fx_key(s.selected_mixer, slot);
    let cpu = crate::edit::playlist::plugin_cpu(&s.session, key).unwrap_or_default();
    let items = vec![
        PItem::new(
            "Replace",
            Cmd::PluginPalette {
                target: crate::plugin_menu::Target::Fx(Some(slot)),
                track: None,
                anchor: Some(crate::app::Win::Mixer),
                replacing: true,
            },
        )
        .mark(Mark::Icon(crate::icons::Icon::Search)),
        PItem::new("Delete...", mx(MCmd::SlotDelete(slot))),
        PItem::sep(),
        // Haze's Patcher, slice 1 (`crate::container`).
        PItem {
            enabled: crate::container_ui::can_wrap(app, slot, false),
            ..PItem::new(crate::container::WRAP, mx(MCmd::Wrap(slot, false)))
        },
        PItem {
            enabled: crate::container_ui::can_wrap(app, slot, true),
            ..PItem::new(crate::container::WRAP_ALL, mx(MCmd::Wrap(slot, true)))
        },
        PItem::head("Presets"),
        PItem::sub("Presets", vec![PItem::not_yet("(none)")]),
        PItem::not_yet("Browse presets"),
        PItem::not_yet("Save preset as..."),
        PItem::new(
            "Add to favourites",
            Cmd::Browser(crate::browser::BCmd::Star(crate::plugins::fx_key(
                s.selected_mixer,
                slot,
            ))),
        ),
        PItem::not_yet("Display preset name in preset selector").mark(Mark::Check(true)),
        PItem::head("A/B compare"),
        PItem::not_yet("Copy to B"),
        PItem::not_yet("Swap A / B"),
        PItem::head("Parameters"),
        // As the plugin window menu's: the link box over the plugin's parameters.
        PItem::new(
            "Link all parameters...",
            Cmd::Remote(crate::remote::RCmd::LinkAll(crate::plugins::fx_key(
                s.selected_mixer,
                slot,
            ))),
        ),
        PItem::new(
            "Show all parameters",
            Cmd::Param(crate::params::PCmd::Browse(crate::plugins::fx_key(
                s.selected_mixer,
                slot,
            ))),
        ),
        PItem::sub("Sidechain input", sidechain_items(s, slot)),
        PItem::head("CPU"),
        PItem::new("Allow threaded processing", Cmd::PluginCpu(key, false))
            .mark(Mark::Check(cpu.threaded)),
        PItem::new("Auto-bypass when silent", Cmd::PluginCpu(key, true))
            .mark(Mark::Check(cpu.smart_disable)),
        PItem::sep(),
        PItem::new("Move up", mx(MCmd::SlotMove(slot, -1))),
        PItem::new("Move down", mx(MCmd::SlotMove(slot, 1))),
        PItem::sep(),
        PItem::new("View editor", mx(MCmd::SlotView(slot))).mark(Mark::Check(false)),
        PItem::new("Rename, color and icon...", mx(MCmd::SlotRename(slot))).key("F2"),
        // Haze's design (session only, as the slot's name): the track menu's colours, for the slot.
        PItem::sub(
            "Change color...",
            color_items(|c| mx(MCmd::SlotColor(slot, c))),
        ),
        PItem::new("Random color", mx(MCmd::SlotRandomColor(slot))),
        // Haze's design (session only): drawn before the slot's name and on its plugin window.
        PItem::sub(
            "Change icon...",
            crate::playlist::icon_items(&s.session, crate::plugins::fx_key(s.selected_mixer, slot)),
        ),
        PItem::sep(),
        scaling_menu(app, slot),
        PItem::new("Help", mx(MCmd::SlotHelp(slot))),
    ];
    let mut items = items;
    // A container's members, listed (slice 1 gives them no windows of their own).
    if let Some(list) = crate::container_ui::list_items(s, slot) {
        items.insert(3, PItem::sub("Container", list));
    }
    let mut menu = Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    };
    crate::presets_ui::fill_window_menu(
        app,
        crate::plugins::fx_key(s.selected_mixer, slot),
        &mut menu,
    );
    menu
}

/// Sidechain input ▸: "None" and the current track's inputs by name, the slot's choice marked.
pub(super) fn sidechain_items(s: &State, slot: u8) -> Vec<PItem> {
    let t = s.selected_mixer;
    let now = track(&s.session, t)
        .and_then(|m| m.slots.get(usize::from(slot))?.as_ref())
        .filter(|p| p.name == model::plugin_state::wrapper::WRAPPER)
        .map_or(0, |p| {
            model::plugin_state::wrapper::input_ports(&p.state)
                .get(1)
                .map_or(0, |&p| p.max(0) as usize)
        });
    let mut items = vec![
        PItem::new("None", Cmd::Mixer(MCmd::SlotSidechain(slot, 0))).mark(Mark::Radio(now == 0)),
    ];
    for (i, n) in inputs(&s.session, t).into_iter().enumerate() {
        items.push(
            PItem::new(
                format!("{}. {}", i + 1, name(&s.session, n)),
                Cmd::Mixer(MCmd::SlotSidechain(slot, i + 1)),
            )
            .mark(Mark::Radio(now == i + 1)),
        );
    }
    items
}
