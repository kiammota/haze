// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The interface's side of `crate::container` (step 9: the session's side stays there).

use std::collections::BTreeMap;
pub use crate::edit::container::*;
use model::target::MEMBER_IDS;
use crate::app::{App, State, Win};
use crate::knobs::KnobId;
use crate::playlist::{Cmd, PItem, Popup};
use crate::plugins::{fx_key, fx_of};
use crate::container::*;

/// Shows the window of the container at place (`t`, `slot`).
pub fn show(s: &mut State, t: u16, slot: u8) {
    if s.container.at != (t, slot) {
        s.container.live.clear();
    }
    s.container.at = (t, slot);
    s.raise(Win::Container);
}

/// What a member's level knob shows: the level the chain plays while the window shows its container, else the list's.
pub fn shown_level(s: &State, t: u16, k: u8, id: u32, wet: bool) -> f32 {
    let live = s
        .container
        .live
        .get(&id)
        .filter(|_| s.container.at == (t, k))
        .map(|l| if wet { l.0 } else { l.1 });
    live.or_else(|| level(&s.session, t, k, id, wet))
        .unwrap_or(0.0)
}

/// A level knob turned (`State::set_knob`): the list takes the level, no undo step (a drag's is taken at its press), and
/// the knob shows it until the chain plays it.
pub fn put_level(s: &mut State, t: u16, k: u8, id: u32, wet: bool, v: f32) {
    crate::follow::around(s, |s| s.session.set_knob(KnobId::Member(t, k, id, wet), v));
}

/// The open list's level knob shows `v` until the chain plays it (`put_level`).
pub fn show_level(s: &mut State, t: u16, k: u8, id: u32, wet: bool, v: f32) {
    if s.container.at == (t, k)
        && let Some(l) = s.container.live.get_mut(&id)
    {
        *(if wet { &mut l.0 } else { &mut l.1 }) = v;
    }
}

/// The right-click menu of a member's level knob: Reset, then its level's parameter menu (`params::level_items`).
pub fn knob_menu(s: &State, id: KnobId, x: f32, y: f32) -> Option<Popup> {
    let KnobId::Member(t, k, m, wet) = id else {
        return None;
    };
    let mut items = vec![PItem::new(
        "Reset",
        Cmd::Reset(crate::knobs::Control::Knob(id)),
    )];
    items.extend(crate::params_ui::level_items(
        s,
        level_automation(&s.session, t, k, m, wet),
        crate::typein::Target::Member(t, k, m, wet),
    ));
    Some(Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    })
}

/// Whether slot `slot` of the current track can be wrapped: a hosted effect, or (for Wrap all) a container.
pub fn can_wrap(app: &App, slot: u8, all: bool) -> bool {
    let t = app.state.selected_mixer;
    app.state
        .session
        .plugins
        .hosted
        .contains_key(&fx_key(t, slot))
        || (all && members(&app.state.session, t, slot).is_some())
}

/// Whether rack row `row`'s instrument can be wrapped: a plugin channel whose plugin is hosted (not a sampler, whose
/// sample is the channel's).
pub fn can_wrap_channel(s: &State, row: usize) -> bool {
    let ch = s.session.project.channels.get(row);
    ch.is_some_and(|c| c.kind == model::ChannelKind::Plugin && !is_container_channel(c))
        && s.session.hosted_rows.contains(&row)
}

/// Sets the wet (`wet`) or dry level of member `id` of the container in slot `k` of track `t` to `v` (0..1): one undo
/// step. The chain takes the level on the next tick, keeping its instances (`App::sync_containers`).
pub fn set_level(s: &mut State, t: u16, k: u8, id: u32, wet: bool, v: f32) {
    if leveled(&s.session, t, k, id, wet, v).is_none() {
        return;
    }
    if let Some(c) = level_cmd(s, t, k, id, wet, v) {
        member_edit(s, LEVEL, None, false, c);
    }
}

/// The id of the slot or channel holding the container at place (`t`, `k`), for commands.
fn container_id(s: &mut State, t: u16, k: u8) -> Option<u32> {
    crate::mixer::track_ids(s);
    crate::edit::container::place_id(&s.session, t, k).map(|i| i.0)
}

/// `Command::SetMember` on member `member` of the container at place (`t`, `k`) setting nothing yet.
fn member_cmd(
    s: &mut State,
    t: u16,
    k: u8,
    member: u32,
) -> Option<crate::control::command::Command> {
    let container = container_id(s, t, k)?;
    Some(crate::control::command::Command::SetMember {
        container,
        member,
        wet: None,
        dry: None,
        name: None,
        color: None,
        icon: None,
        auto_bypass: None,
        threaded: None,
    })
}

/// `member_cmd` setting the wet (`wet`) or dry level to `v`.
fn level_cmd(
    s: &mut State,
    t: u16,
    k: u8,
    id: u32,
    wet: bool,
    v: f32,
) -> Option<crate::control::command::Command> {
    let mut c = member_cmd(s, t, k, id)?;
    if let crate::control::command::Command::SetMember { wet: w, dry: d, .. } = &mut c {
        *(if wet { w } else { d }) = Some(f64::from(v));
    }
    Some(c)
}

/// A container edit: command `c` as one undo step `name` (`run`: a controller's run joins it; `knob`: none while Undo
/// knob tweaks is off). The chain follows on the next tick, keeping its instances (`App::sync_containers`).
fn member_edit(
    s: &mut State,
    name: &'static str,
    run: Option<crate::history::Run>,
    knob: bool,
    c: crate::control::command::Command,
) -> Option<String> {
    let r = if knob {
        crate::control_ui::knob_command(s, name, run, vec![c])
    } else {
        crate::control_ui::command(s, name, run, vec![c])
    };
    r.err()
}

/// `set_level` from a controller (a remote link): one undo step while the same level keeps moving, none while Undo
/// knob tweaks is off, as a knob's.
pub fn set_level_run(s: &mut State, t: u16, k: u8, id: u32, wet: bool, v: f32) {
    if leveled(&s.session, t, k, id, wet, v).is_none() {
        return;
    }
    let run = crate::history::Run::Member(t, k, id, wet);
    if let Some(c) = level_cmd(s, t, k, id, wet, v) {
        member_edit(s, LEVEL, Some(run), true, c);
    }
}

/// Member `id` of the container at place (`t`, `k`) as `f` changes its own settings (its CPU switches, name, colour or
/// icon; spec: plugins/patcher/README.md §4.5): one undo step `name`, none when nothing changed. Saved with the
/// container; the chain takes an Auto-bypass switch on the next tick, keeping its instances.
pub fn edit_own(
    s: &mut State,
    t: u16,
    k: u8,
    id: u32,
    name: &'static str,
    f: impl FnOnce(&mut Member),
) {
    let Some(was) = members(&s.session, t, k).and_then(|l| l.into_iter().find(|m| m.id == id))
    else {
        return;
    };
    let mut m = was.clone();
    f(&mut m);
    let Some(mut c) = member_cmd(s, t, k, id) else {
        return;
    };
    if let crate::control::command::Command::SetMember {
        name: n,
        color,
        icon,
        auto_bypass,
        threaded,
        ..
    } = &mut c
    {
        if m.label != was.label {
            *n = Some(m.label.clone().unwrap_or_default());
        }
        if m.color != was.color {
            *color = Some(crate::control::command::color_text(m.color).unwrap_or_default());
        }
        if m.icon != was.icon {
            *icon = Some(
                crate::icon::ICONS
                    .iter()
                    .find(|(_, i)| Some(*i) == m.icon)
                    .map_or(String::new(), |(n, _)| n.to_string()),
            );
        }
        if m.cpu.smart_disable != was.cpu.smart_disable {
            *auto_bypass = Some(m.cpu.smart_disable);
        }
        if m.cpu.threaded != was.cpu.threaded {
            *threaded = Some(m.cpu.threaded);
        }
    }
    if let Some(e) = member_edit(s, name, None, false, c) {
        s.message = Some(e);
    }
}

/// A name typed for member `id` (the inline box of Rename, color and icon...): an empty one, or its plugin's name,
/// clears it.
pub fn rename(s: &mut State, t: u16, k: u8, id: u32, text: &str) {
    let text = text.trim();
    edit_own(s, t, k, id, NAME, |m| {
        m.label = (!text.is_empty() && text != m.name).then(|| text.to_string())
    });
}

/// The slot menu's Container ▸ for a container in slot `slot` of the current track: its members, "1. Lemon Limiter
/// (wet 100%, dry 0%)", each opening its window, then Edit list... (the container's window, `show`).
pub fn list_items(s: &State, slot: u8) -> Option<Vec<PItem>> {
    let m = members(&s.session, s.selected_mixer, slot)?;
    let mx = |i: usize, op: Op| Cmd::Mixer(crate::mixer::MCmd::Member(slot, i, op));
    let mut v: Vec<PItem> = m
        .iter()
        .enumerate()
        .map(|(i, m)| PItem::new(label(i, m), mx(i, Op::Open)))
        .collect();
    if v.is_empty() {
        v.push(PItem::new("(empty)", Cmd::Nothing).off());
    }
    v.push(PItem::sep());
    v.push(PItem::new(
        "Edit list...",
        Cmd::Mixer(crate::mixer::MCmd::ContainerList(slot)),
    ));
    Some(v)
}

/// Member `i`'s menu in the container's window, on the container in slot `slot` of track `t` (its Move and Remove act on
/// the selected track's: `on_track` for another): Open editor, Wet: …% ▸ and Dry: …% ▸ (the parameter menu:
/// automation, remote control, the value box), Move up, Move down, Remove.
fn member_ops(s: &State, t: u16, slot: u8, m: &[Member], i: usize) -> Vec<PItem> {
    let mx = |op: Op| Cmd::Mixer(crate::mixer::MCmd::Member(slot, i, op));
    let on = |it: PItem, yes: bool| if yes { it } else { it.off() };
    // A level's submenu: the parameter menu of a knob (automation, remote control, value), Enter value... in percents.
    let level = |id: u32, wet: bool, v: f32| {
        let label = format!("{}: {}%", if wet { "Wet" } else { "Dry" }, pct(v));
        let create = level_automation(&s.session, t, slot, id, wet);
        PItem::sub(
            label,
            crate::params_ui::level_items(
                s,
                create,
                crate::typein::Target::Member(t, slot, id, wet),
            ),
        )
    };
    let mem = &m[i];
    vec![
        PItem::new("Open editor", mx(Op::Open)),
        level(mem.id, true, mem.wet),
        level(mem.id, false, mem.dry),
        on(PItem::new("Move up", mx(Op::Up)), i > 0),
        on(PItem::new("Move down", mx(Op::Down)), i + 1 < m.len()),
        PItem::new("Remove", mx(Op::Remove)),
    ]
}

impl App {
    /// Wrap in container and Wrap all in container (`all`) on slot `slot` of the current track as one undo step, then
    /// the remote control links of what moved follow it, in the same step (`relink`).
    pub fn wrap_slot(&mut self, slot: u8, all: bool) -> Option<String> {
        use crate::control::command::Command;
        let name = if all { WRAP_ALL } else { WRAP };
        let s = &mut self.state;
        crate::mixer::track_ids(s);
        let track = crate::mixer::track(&s.session, s.selected_mixer)?.id.0;
        match crate::control_ui::command(
            s,
            name,
            None,
            vec![Command::WrapEffects { track, slot, all }],
        ) {
            Ok(r) => r
                .first()
                .and_then(|v| v["message"].as_str())
                .map(str::to_string),
            Err(e) => Some(e.trim_start_matches("command 0: ").to_string()),
        }
    }

    /// The container list's entries on member `i` of the container in slot `slot` of the current track: Open editor, or
    /// (inside the undo step, `mixer::run`) Move up, Move down, Remove. The chain follows on the next tick.
    pub fn edit_member(&mut self, slot: u8, i: usize, op: Op) -> Option<String> {
        let t = self.state.selected_mixer;
        let list = members(&self.state.session, t, slot)?;
        if i >= list.len() {
            return None;
        }
        use crate::control::command::Command;
        let member = list[i].id;
        let s = &mut self.state;
        let container = container_id(s, t, slot)?;
        let (name, c) = match op {
            Op::Open => return self.open_member(t, slot, member),
            Op::Up if i > 0 => (
                MOVE,
                Command::MoveMember {
                    container,
                    member,
                    to: i - 1,
                },
            ),
            Op::Down if i + 1 < list.len() => (
                MOVE,
                Command::MoveMember {
                    container,
                    member,
                    to: i + 1,
                },
            ),
            Op::Remove => (REMOVE, Command::RemoveMember { container, member }),
            _ => return None,
        };
        member_edit(s, name, None, false, c)
    }

    /// Add effect ▸ in the container's list: effect `index` (of `Plugins::effects`; an instrument of
    /// `Plugins::available` for `instrument`, a channel's container only) at the end of the container in slot `slot` of
    /// the current track (the row in the track's place for a channel's), from the plugin's defaults: an effect wet
    /// only, an instrument at [`INSTRUMENT_LEVELS`]. Inside the undo step (`mixer::run`).
    pub fn add_member(&mut self, slot: u8, index: usize, instrument: bool) -> Option<String> {
        let t = self.state.selected_mixer;
        members(&self.state.session, t, slot)?;
        if instrument && slot != CHANNEL {
            return None;
        }
        let plugin = if instrument {
            self.state.session.plugins.available.get(index)?
        } else {
            self.state.session.plugins.effects.get(index)?
        }
        .desc
        .uid();
        let s = &mut self.state;
        let container = container_id(s, t, slot)?;
        let name = if instrument { ADD_INSTRUMENT } else { ADD };
        member_edit(
            s,
            name,
            None,
            false,
            crate::control::command::Command::AddMember {
                container,
                plugin,
                instrument,
            },
        )
    }

    /// A member window's Replace ▸: effect `index` (of `Plugins::effects`; an instrument of `Plugins::available` for
    /// `instrument`) in place of member `i` of the container in slot `slot` of the current track, from the plugin's
    /// defaults; the member keeps its place, id and levels, so its level's clips and links stay on it (as a slot's do
    /// when its effect is replaced). Inside the undo step (`mixer::run`).
    pub fn replace_member(
        &mut self,
        slot: u8,
        i: usize,
        index: usize,
        instrument: bool,
    ) -> Option<String> {
        let t = self.state.selected_mixer;
        let list = members(&self.state.session, t, slot)?;
        let plugin = if instrument {
            self.state.session.plugins.available.get(index)?
        } else {
            self.state.session.plugins.effects.get(index)?
        }
        .desc
        .uid();
        let member = list.get(i)?.id;
        let s = &mut self.state;
        let container = container_id(s, t, slot)?;
        member_edit(
            s,
            REPLACE,
            None,
            false,
            crate::control::command::Command::ReplaceMember {
                container,
                member,
                plugin,
                instrument,
            },
        )
    }

    /// The channel menu's Wrap in container (the original's Patcherize on a channel; spec: plugins/patcher/
    /// README.md §3.3, §4.4): rack row `row`'s instrument becomes the first member of a container on the channel, at
    /// [`INSTRUMENT_LEVELS`], with its state; the channel keeps its name, colour, notes, steps, mixer track and settings,
    /// which act on the container's output. One undo step: the channel takes a new id, so the instrument kept under the
    /// old one (`Plugins::keep`) comes back with an undo, as Replace's does. The clips, recorded pattern events and links
    /// on the instrument's parameters follow it onto its member (spec §4.5); those on the channel's own settings stay.
    pub fn wrap_channel(&mut self, row: usize) -> Option<String> {
        use crate::control::command::Command;
        let s = &mut self.state;
        crate::mixer::track_ids(s);
        let channel = s.session.project.channels.get(row)?.id.0;
        match crate::control_ui::command(s, WRAP, None, vec![Command::WrapInstrument { channel }]) {
            Ok(r) => {
                if let Ok(t) = u16::try_from(row) {
                    show(s, t, CHANNEL);
                }
                r.first()
                    .and_then(|v| v["message"].as_str())
                    .map(str::to_string)
            }
            Err(e) => Some(e.trim_start_matches("command 0: ").to_string()),
        }
    }

    /// The browser's container entry dropped on the mixer (spec: plugins/patcher/README.md §3.3 "Shift+drop", §2.8):
    /// with Shift on a filled slot `slot` of the current track, Wrap in container on it, the same one undo step as the
    /// slot menu's; else an empty container in that slot (replacing its plugin, as an effect dropped there does) or in
    /// the track's first free slot, one step "Add effect". Haze's own: a Shift+drop on an empty slot or beside
    /// the slots is a plain drop, as there is no plugin to wrap.
    pub fn drop_container_on_slot(&mut self, slot: Option<u8>, shift: bool) -> Option<String> {
        let t = self.state.selected_mixer;
        let filled = |k: u8| {
            crate::mixer::track(&self.state.session, t)
                .is_some_and(|m| m.slots[usize::from(k)].is_some())
        };
        if let Some(k) = slot.filter(|&k| shift && filled(k)) {
            return crate::mixer::run(self, crate::mixer::MCmd::Wrap(k, false));
        }
        let free = || {
            crate::mixer::track(&self.state.session, t)
                .and_then(|m| m.slots.iter().position(Option::is_none))
                .map(|k| k as u8)
        };
        match slot.or_else(free) {
            Some(k) => crate::mixer::run(self, crate::mixer::MCmd::AddContainer(k)),
            None => Some("Every slot of this track is in use".into()),
        }
    }

    /// The browser's container entry dropped on the channel rack (spec: plugins/patcher/README.md §3.3 "Shift+drop",
    /// §2.8): with Shift on rack row `row`, the channel menu's Wrap in container on it (one undo step; a channel whose
    /// plugin cannot be wrapped says so and stays as it is); else a new channel at the bottom of the rack holding an
    /// empty container, as a generator dropped on the rack adds one, one step "Add channel". Haze's own: a
    /// Shift+drop beside the rows is a plain drop.
    pub fn drop_container_on_rack(&mut self, row: Option<usize>, shift: bool) -> Option<String> {
        if let Some(r) = row.filter(|_| shift) {
            return self.wrap_channel(r);
        }
        let s = &mut self.state;
        crate::mixer::track_ids(s);
        let c = crate::control::command::Command::AddChannel {
            name: None,
            plugin: Some(CONTAINER.into()),
            sample: None,
            track: None,
            kind: None,
            color: None,
            target: None,
            points: Vec::new(),
            children: Vec::new(),
            state: None,
        };
        let id = match crate::control_ui::command(s, crate::history::ADD_CHANNEL, None, vec![c]) {
            Ok(r) => r.first().and_then(|v| v["channel"].as_u64())? as u32,
            Err(e) => return Some(e),
        };
        let row = s
            .session
            .project
            .channels
            .iter()
            .position(|c| c.id.0 == id)?;
        s.selected_channel = row;
        s.rack.select_only(row);
        crate::rack::autosize(s);
        show(s, row as u16, CHANNEL);
        None
    }

    /// The container window's controls (`CAct`).
    pub fn container_act(&mut self, a: CAct) {
        let (t, k) = self.state.container.at;
        let Some(list) = members(&self.state.session, t, k) else {
            return;
        };
        let (x, y) = self.mouse;
        let s = &self.state;
        let mut items = match a {
            CAct::Open(i) => {
                let Some(id) = list.get(i).map(|m| m.id) else {
                    return;
                };
                if let Some(msg) = self.open_member(t, k, id) {
                    self.state.message = Some(msg);
                }
                return;
            }
            CAct::Menu(i) if i < list.len() => member_ops(s, t, k, &list, i),
            CAct::Menu(_) => return,
            CAct::Add if list.len() >= MAX_MEMBERS => {
                self.state.message =
                    Some(format!("A container holds at most {MEMBER_IDS} effects"));
                return;
            }
            // The plugin palette, its picks going to this container's track (spec: ui/plugin-menu.md §6).
            CAct::Add => {
                return self.open_plugin_palette(
                    crate::plugin_menu::Target::Container(k),
                    (x, y),
                    Some(t),
                );
            }
        };
        on_track(t, &mut items);
        self.state.playlist.popup = Some(Popup {
            x,
            y,
            items,
            sub: None,
            scroll: [0; 2],
        });
    }

    /// A right click in the container's window: a member's name opens its menu, a level knob its parameter menu.
    /// Returns whether `a` was one.
    pub fn container_right(&mut self, a: &crate::app::Action) -> bool {
        use crate::app::Action;
        let (x, y) = self.mouse;
        match *a {
            Action::Container(CAct::Open(i) | CAct::Menu(i)) => self.container_act(CAct::Menu(i)),
            Action::Knob(id @ KnobId::Member(..)) => {
                self.state.playlist.popup = knob_menu(&self.state, id, x, y)
            }
            _ => return false,
        }
        true
    }

    /// Every tick while the container's window is shown: the levels its chain plays (an automated level moves its knob),
    /// repainted when they change. A container gone (an undo, a deleted slot) closes the window.
    fn mirror_levels(&mut self) {
        if !self.state.shown(Win::Container) {
            return;
        }
        let (t, k) = self.state.container.at;
        if members(&self.state.session, t, k).is_none() {
            self.state.hide(Win::Container);
            self.invalidate();
            return;
        }
        let Some(live) = self.state.session.plugins.containers.get(&place_key(t, k)) else {
            return;
        };
        let Ok(c) = live.fx.try_lock() else { return };
        let now: BTreeMap<u32, (f32, f32)> =
            c.members.iter().map(|m| (m.id, (m.wet, m.dry))).collect();
        drop(c);
        if now != self.state.container.live {
            self.state.container.live = now;
            self.damage_win(Win::Container);
        }
    }

    /// Opens the window of member `id` of the container at place (`t`, `slot`).
    pub fn open_member(&mut self, t: u16, slot: u8, id: u32) -> Option<String> {
        let live = self
            .state
            .session
            .plugins
            .containers
            .get(&place_key(t, slot))?;
        let Some(key) = live
            .shape
            .iter()
            .position(|s| s.0 == id)
            .and_then(|at| live.keys[at])
        else {
            return Some("This plugin is not loaded (it was not found)".into());
        };
        self.open_member_key(key)
    }

    /// Opens the window of the member hosted under `key`.
    pub fn open_member_key(&mut self, key: usize) -> Option<String> {
        #[cfg(not(plugin_windows))]
        {
            let _ = key;
            Some(crate::app::plugin_windows_off())
        }
        #[cfg(plugin_windows)]
        {
            if self.offer_plugin_reload(key) {
                return None;
            }
            let info = self.member_infos().remove(&key)?;
            match self
                .state
                .editor_host
                .open_window(&mut self.state.session.plugins, key, info)
            {
                Ok(()) => {
                    self.state.raise(crate::app::Win::Hosted(key));
                    None
                }
                Err(e) => Some(format!("Plugin: {e}")),
            }
        }
    }

    /// The plugin frame's title of every member hosted, by key: the member's name (the one typed for it, else its
    /// plugin's) over its container's slot's title, with the member's own icon.
    #[cfg(plugin_windows)]
    pub fn member_infos(
        &self,
    ) -> std::collections::HashMap<usize, crate::plugin_window::ChannelInfo> {
        let mut v = std::collections::HashMap::new();
        for (&slot_key, live) in &self.state.session.plugins.containers {
            let info = match fx_of(slot_key) {
                Some(_) => crate::mixer::fx_info(&self.state.session.project, slot_key),
                None => crate::app::channel_info(&self.state.session.project, slot_key),
            };
            let Some(info) = info else { continue };
            let list = key_place(slot_key)
                .and_then(|(t, k)| members(&self.state.session, t, k))
                .unwrap_or_default();
            for ((id, _), key) in live.shape.iter().zip(&live.keys) {
                let Some(key) = key else { continue };
                let Some(h) = self.state.session.plugins.hosted.get(key) else {
                    continue;
                };
                let m = list.iter().find(|m| m.id == *id);
                let name = m.map_or(h.name.as_str(), Member::shown);
                v.insert(
                    *key,
                    crate::plugin_window::ChannelInfo {
                        name: format!("{name} ({})", info.name),
                        icon: m.and_then(|m| m.icon),
                        ..info.clone()
                    },
                );
            }
        }
        v
    }

    /// Where member `key` plays, for the performance monitor: "Bus 2, slot 1, container", "Lemon Trio, container".
    pub fn member_place(&self, key: usize) -> Option<String> {
        let slot_key = self
            .state
            .session
            .plugins
            .containers
            .iter()
            .find(|(_, l)| l.keys.contains(&Some(key)))?
            .0;
        Some(match key_place(*slot_key)? {
            (r, CHANNEL) => format!("{}, container", place_name(&self.state.session, r, CHANNEL)),
            (0, k) => format!("Master, slot {}, container", k + 1),
            (t, k) => format!("Bus {t}, slot {}, container", k + 1),
        })
    }

    /// Every tick: the containers played follow the project's container slots and channels (a wrap, an edit of the
    /// list, an undo, an opened project, a slot or channel moved). A container whose list changed is built again from
    /// it: a member still there (by its id and plugin) keeps its instance and window; a new one is an instance of its
    /// plugin started from its saved state, or left out of the chain when its plugin is not found (the list keeps it). A
    /// list whose levels or Auto-bypass switches alone changed sets them on the chain.
    pub fn sync_containers(&mut self) {
        if let Some(note) = self.host(sync_containers_in) {
            // After the hint of an opened project's Patcher slots (`open_patchers`), which it completes.
            self.state.message = Some(match self.state.message.take() {
                Some(m) if m.contains("Patcher: ") => format!("{m}. {note}"),
                _ => note,
            });
        }
        self.mirror_levels();
    }
}

/// The commands of the window's menus run with their container's track selected (as a slot window's do); a channel's
/// container's run with its row in the track's place, which is how they find it.
pub fn on_track(t: u16, items: &mut [PItem]) {
    for it in items.iter_mut() {
        if let Cmd::Mixer(_) = it.cmd {
            it.cmd = Cmd::SlotWin(t, Box::new(std::mem::replace(&mut it.cmd, Cmd::Nothing)));
        }
        on_track(t, &mut it.children);
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod persistence_tests {
    use super::*;

    /// The state round-trips; version 1 (no ids) numbers the members; other bytes are not a container.
    #[test]
    fn the_list_is_kept() {
        let m = vec![
            Member {
                id: 3,
                instrument: true,
                uid: "clap:a".into(),
                name: "A".into(),
                wet: 1.0,
                dry: 0.0,
                state: vec![1, 2, 3],
                cpu: model::PluginCpu {
                    threaded: false,
                    smart_disable: true,
                },
                label: Some("Lead".into()),
                color: Some(model::Rgb::new(1, 2, 3)),
                icon: Some(crate::icon::ICONS[0].1),
            },
            Member {
                id: 1,
                instrument: false,
                uid: "vst3:b".into(),
                name: "B".into(),
                wet: 0.25,
                dry: 0.75,
                state: vec![],
                ..Member::default()
            },
        ];
        assert_eq!(decode(&encode(&m)), Some(m.clone()));
        assert_eq!(decode(&encode(&[])), Some(vec![]));
        let mut v1 = b"LCNT".to_vec();
        v1.extend(1u32.to_le_bytes());
        v1.extend(1u32.to_le_bytes());
        for f in [&b"clap:a"[..], b"A"] {
            v1.extend((f.len() as u32).to_le_bytes());
            v1.extend(f);
        }
        v1.extend(0.5f32.to_le_bytes());
        v1.extend(0.5f32.to_le_bytes());
        v1.extend(0u32.to_le_bytes());
        assert_eq!(
            decode(&v1),
            Some(vec![Member {
                id: 1,
                instrument: false,
                uid: "clap:a".into(),
                name: "A".into(),
                wet: 0.5,
                dry: 0.5,
                state: vec![],
                ..Member::default()
            }])
        );
        assert_eq!(decode(b"LCNT"), None);
        assert_eq!(decode(&[0; 16]), None);
        assert_eq!(levels(1.0, true), (1.0, 0.0));
        assert_eq!(levels(0.3, false), (0.0, 1.0));
        let (w, d) = levels(0.5, true);
        assert!((w - 0.5).abs() < 1e-6 && (d - 0.5).abs() < 1e-6);
    }
}
