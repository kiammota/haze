// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Plugin parameters in the app: the parameter lists of hosted instances (shown in the browser, "Show all parameters"),
//! the last tweaked parameter (Tools / Add menus), the parameter menu, and automation clips on plugin parameters
//! (targets, names, value texts).
//!
// spec: plugins/plugin-parameters.md §3 (targets), §4 (clip names), §5 (last tweaked; §5.1, §5.2 the parameter
// menu), §6 (browse parameters); plugins/patcher/README.md §4.2 (the effects inside a container)

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};

use model::target::{self, Target};

use crate::plugins::{fx_key, fx_of, MEMBER_KEY};

/// The values of an instance's parameters, by id.
fn read_values(p: &dyn host::Plugin, params: &[Entry]) -> BTreeMap<u32, f64> {
    let ids: Vec<u32> = params.iter().map(|e| e.id).collect();
    ids.iter()
        .zip(p.param_values(&ids))
        .filter_map(|(&id, v)| Some((id, v?)))
        .collect()
}

/// Browser tab of the project tree, and the sections plugin nodes live in (spec: ui/browser.md §2).
pub const PROJECT_TAB: usize = 1;
pub const ROOT: &str = "1:Current project";

/// One parameter of a hosted instance, as the browser and menus show it.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: u32,
    pub name: String,
    /// Hidden parameters keep their index but are not listed (spec §1).
    pub hidden: bool,
    /// The default value (normalized) and the number of steps (0 = continuous), for "Set..." (§5.2).
    pub default: f64,
    pub steps: u32,
    /// The plugin's plain range, used when recording automation.
    pub range: (f64, f64),
}

/// A hosted instance's parameter list in plugin order (position = automation index k).
#[derive(Debug, Clone)]
pub struct List {
    pub plugin: Weak<Mutex<dyn host::Plugin>>,
    pub params: Vec<Entry>,
    /// When `params_tick` last took the instance's events (`Hosted::due`).
    pub seen: crate::plugins::Look,
    /// The parameters' values as last read or sent by the plugin, by id: what an edit in the plugin's window moves
    /// from (its undo step's value).
    pub values: BTreeMap<u32, f64>,
    /// The parameters being edited in the plugin's window (a gesture begun and not ended): the value each moves from.
    pub open: BTreeMap<u32, f64>,
    /// When `values` were last read from the plugin, and whether they are to be read again (the host set a parameter
    /// whose value it does not know: `ParamUi::reread`).
    pub read_at: std::time::Instant,
    pub reread: bool,
}

/// `values` are read again at most this often when the plugin reports something other than its editor's edits (an
/// automation clip moving a parameter does on every tick).
const REREAD_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

impl ParamUi {
    /// The linked editor already knows the value it queued for the next audio block.
    pub fn set_by_linked(&mut self, key: usize, id: u32, v: f64) {
        if let Some(l) = self.lists.get_mut(&key) {
            l.values.insert(id, v);
            self.host_values.insert((key, id), v);
        }
    }

    /// The host set parameter `id` of instance `key` to `v` (an undo, the value box, Paste): what the plugin's window
    /// moves it from next.
    pub fn set_by_host(&mut self, key: usize, id: u32, v: f64) {
        if let Some(l) = self.lists.get_mut(&key) {
            l.values.insert(id, v);
            l.reread = true;
            self.host_values.insert((key, id), v);
        }
    }

    /// The host set parameters of instance `key` it does not know the value of: they are read again next tick.
    pub fn reread(&mut self, key: usize) {
        if let Some(l) = self.lists.get_mut(&key) {
            l.reread = true;
        }
    }
}

/// What the app knows about plugin parameters.
#[derive(Debug, Default)]
pub struct ParamUi {
    /// By hosted key (`plugins::Plugins::hosted`).
    pub lists: BTreeMap<usize, List>,
    /// Values already known to the host, including changes queued for the next audio block.
    host_values: BTreeMap<(usize, u32), f64>,
}

impl ParamUi {
    /// Visible parameters of hosted instance `key`: (index, entry).
    pub fn visible(&self, key: usize) -> impl Iterator<Item = (usize, &Entry)> {
        self.lists
            .get(&key)
            .into_iter()
            .flat_map(|l| l.params.iter().enumerate().filter(|(_, e)| !e.hidden))
    }

    pub fn has_params(&self, key: usize) -> bool {
        self.visible(key).next().is_some()
    }

    /// The instance behind `key`, if it is still hosted.
    pub fn plugin(&self, key: usize) -> Option<Arc<Mutex<dyn host::Plugin>>> {
        self.lists.get(&key)?.plugin.upgrade()
    }
}

/// Commands from the parameter menus.
#[derive(Debug, Clone, PartialEq)]
pub enum PCmd {
    /// Plugin window ▸ "Show all parameters": hosted key.
    Browse(usize),
    /// "Copy value" / "Paste value" of parameter (hosted key, index).
    Copy(usize, usize),
    Paste(usize, usize),
    /// A value of the "Set..." submenu: parameter (hosted key, index), normalized value.
    Set(usize, usize, f64),
    /// "Edit automation clip...": the automation clip channel (its index) that drives the parameter.
    EditClip(u16),
}

/// The hosted key of the instance an automation target points at, and the parameter index. A container's parameter
/// (a slot's or a channel's) is its member's (`None` for a member's level, or a member whose plugin is not loaded).
pub fn key_of(s: &crate::session::Session, t: Target) -> Option<(usize, usize)> {
    if let Some((track, slot, k)) = crate::edit::container::target_place(s, t) {
        let (id, item) = target::member_of(k).filter(|m| m.1 < target::MEMBER_WET)?;
        return Some((
            crate::edit::container::member_key(s, crate::container::place_key(track, slot), id)?,
            usize::from(item),
        ));
    }
    match t {
        Target::ChannelParam(ch, k) => Some((
            s.project.channels.iter().position(|c| c.index == ch)?,
            usize::from(k),
        )),
        Target::SlotParam(track, slot, k) => Some((fx_key(track, slot), usize::from(k))),
        _ => None,
    }
}

/// The automation target of parameter `index` of hosted instance `key` (spec §3). A plugin inside a container's is
/// the container slot's or channel's parameter that names the member and the index (`model::target::member_item`).
pub fn target_of(s: &crate::session::Session, key: usize, index: usize) -> Option<u32> {
    let k = u16::try_from(index).ok().filter(|&k| k < 0x8000)?;
    if key >= MEMBER_KEY {
        let &(track, slot, id) = s.plugin_members.get(&key)?;
        return crate::edit::container::item_target(
            s,
            track,
            slot,
            target::member_item(id, k).filter(|_| k < target::MEMBER_WET)?,
        );
    }
    Some(match fx_of(key) {
        Some((track, slot)) => target::slot_param(track, slot, k),
        None => target::channel_param(s.project.channels.get(key)?.index, k),
    })
}

/// What a remote control link and the value box take parameter `index` of instance `key` as: an effect inside a
/// container by its place and id, which keep (its hosted key is the session's), the others by key.
pub fn link_target(s: &crate::session::Session, key: usize, index: usize) -> crate::typein::Target {
    match s.plugin_members.get(&key) {
        Some(&(track, slot, id)) => crate::typein::Target::MemberParam(track, slot, id, index),
        None => crate::typein::Target::Param(key, index),
    }
}

/// Who owns hosted instance `key`, as clip names write it (spec §4): the channel name, or "<slot plugin> - <track>",
/// or for an effect inside a container "<effect> in <container> - <track>".
pub fn owner_name(s: &crate::session::Session, key: usize) -> String {
    if let Some(&(track, slot, id)) = s.plugin_members.get(&key) {
        let name = crate::edit::container::members(s, track, slot)
            .and_then(|l| l.into_iter().find(|m| m.id == id))
            .map_or_else(|| "Effect".into(), |m| m.shown().to_string());
        if slot == crate::container::CHANNEL {
            return format!(
                "{name} in Container - {}",
                crate::edit::container::place_name(s, track, slot)
            );
        }
        let plugin = crate::edit::mixer::slot_name(s, track, slot)
            .unwrap_or_else(|| format!("Slot {}", slot + 1));
        return format!(
            "{name} in {} - {}",
            crate::plugins::slot_label(&plugin),
            crate::edit::mixer::name(s, track)
        );
    }
    match fx_of(key) {
        Some((track, slot)) => {
            let plugin = crate::edit::mixer::slot_name(s, track, slot)
                .unwrap_or_else(|| format!("Slot {}", slot + 1));
            format!(
                "{} - {}",
                crate::plugins::slot_label(&plugin),
                crate::edit::mixer::name(s, track)
            )
        }
        None => {
            let ch = s.project.channels.get(key);
            ch.and_then(|c| c.name.clone().or_else(|| c.plugin.clone()))
                .unwrap_or_else(|| format!("Channel {}", key + 1))
        }
    }
}

/// The automation clip channel that drives target `t`: the first in rack order whose clip is linked to it.
pub fn driving_clip(s: &crate::session::Session, t: u32) -> Option<u16> {
    s.project.channels.iter().map(|c| c.index).find(|&ch| {
        s.project
            .automation(ch)
            .is_some_and(|a| a.targets.contains(&t))
    })
}

/// Stepped parameters with up to this many steps list every value under "Set..." (a Haze choice).
pub const SET_STEPS: u32 = 32;

/// A slot's row label under Effects: "<slot plugin> (<track name>)" (FL observed, spec §6).
pub fn effect_label(s: &crate::session::Session, track: u16, slot: u8) -> Option<String> {
    Some(format!(
        "{} ({})",
        crate::edit::mixer::slot_name(s, track, slot)?,
        crate::edit::mixer::name(s, track)
    ))
}

/// The menu entries for the last tweaked parameters (spec §5; `views::menus::MenuCmd::Params`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuEntry {
    /// ADD > Automation for the most recent parameter: its automation clip at once.
    Automation,
    /// TOOLS > Most recent ▸ / Second most recent ▸: the parameter's menu, at the mouse.
    Last,
    NextToLast,
}

/// What a plugin tick of the parameters leaves to the app (`App::params_tick`).
pub struct Tick {
    /// A parameter was tweaked in its window, (key, index): the hint shows it and it is the last tweaked.
    pub moved: Option<(usize, usize)>,
    /// Values for automation recording: (key, index, range, value).
    pub recorded: Vec<(usize, usize, (f64, f64), f64)>,
    /// "Create automation clip" picked in a plugin's own menu: (key, index).
    pub automate: Vec<(usize, usize)>,
    /// Sampler channels whose processed Reverse switch changed: their playlist waveforms need repainting.
    pub reverse_channels: Vec<usize>,
}

/// `App::params_tick` in the session: the hosted instances' parameter lists kept, their editors' edits as undo steps,
/// the user's edits marked, Haze Sampler's own settings taken by its channel.
pub fn params_in(ses: &mut crate::session::Session) -> Tick {
    let ui = &mut ses.params;
    ui.lists.retain(|k, _| ses.plugins.hosted.contains_key(k));
    let mut moved = None;
    let mut edited = Vec::new();
    let mut automate = Vec::new();
    let mut recorded = Vec::new();
    let mut stretch = Vec::new();
    let mut reverse = Vec::new();
    let host_values = std::mem::take(&mut ui.host_values);
    // A linked parameter can be queued without a plugin event or a synchronous read. Update the
    // channel from the value the host sent so Undo also updates every Playlist preview while playing.
    for (&(key, id), &v) in &host_values {
        if key >= crate::plugins::FX_KEY
            || !ses
                .plugins
                .hosted
                .get(&key)
                .is_some_and(|h| h.name == crate::plugins::HAZE_SAMPLER)
        {
            continue;
        }
        if let Some(entry) = ui
            .lists
            .get(&key)
            .and_then(|l| l.params.iter().find(|p| p.id == id))
        {
            stretch.push((key, entry.name.clone(), v));
            if entry.name == haze_sampler::params::FX_REVERSE {
                reverse.push((key, v > 0.5));
            }
        }
    }
    let (mut seen, mut steps) = (Vec::new(), Vec::new());
    for (&key, h) in &ses.plugins.hosted {
        // Only an instance with something new is locked, and never waited for: one the audio thread is rendering
        // is read again next tick (its events stay queued).
        let editor = ses.plugins.editors_open.contains(&key);
        let host_reread = ui.lists.get(&key).is_some_and(|l| l.reread);
        // Linked editors share their controls with the plugin. An open window alone
        // does not require locking the instance on every UI frame.
        let Some(look) = h.due(
            ui.lists
                .get(&key)
                .map_or(crate::plugins::Look::never(), |l| l.seen),
            (editor && h.inline.is_none() && h.poll_editor) || host_reread,
        ) else {
            continue;
        };
        // A plugin's parameters can take a few ms to read (`lock_for_tick`).
        let Some(mut p) = crate::plugins::lock_for_tick(&h.plugin, h.meter.as_deref()) else {
            continue;
        };
        // The dropout log is Linux only; elsewhere the hold is only timed.
        #[cfg(target_os = "linux")]
        let t0 = crate::dropout_log::Hold::start();
        #[cfg(not(target_os = "linux"))]
        let t0 = std::time::Instant::now();
        let weak = Arc::downgrade(&h.plugin);
        let count = p.param_count();
        let stale = ui
            .lists
            .get(&key)
            .is_none_or(|l| l.params.len() != count || !Weak::ptr_eq(&l.plugin, &weak));
        if stale {
            let params: Vec<Entry> = (0..count)
                .map(|i| match p.param_info(i) {
                    Some(info) => Entry {
                        id: info.id,
                        name: info.name,
                        hidden: info.hidden,
                        default: info.default,
                        steps: info.steps,
                        range: (info.min, info.max),
                    },
                    None => Entry {
                        id: u32::MAX,
                        name: String::new(),
                        hidden: true,
                        default: 0.0,
                        steps: 0,
                        range: (0.0, 1.0),
                    },
                })
                .collect();
            let values = read_values(&*p, &params);
            let now = std::time::Instant::now();
            ui.lists.insert(
                key,
                List {
                    plugin: weak,
                    params,
                    seen: look,
                    values,
                    open: BTreeMap::new(),
                    read_at: now,
                    reread: false,
                },
            );
        }
        let events = p.take_param_events();
        if let Some(l) = ui.lists.get_mut(&key) {
            let moved_count = l.seen.count != look.count;
            l.seen = look;
            let owner = h.owner;
            // What this tick's edits in the window change, by parameter: the value each moved from and to, and
            // whether a value came without a gesture.
            let mut changed: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
            let mut loose = false;
            for e in &events {
                match *e {
                    host::ParamEvent::Begin(id) => {
                        let from = l.values.get(&id).copied().or_else(|| p.param_value(id));
                        if let Some(from) = from {
                            l.open.entry(id).or_insert(from);
                        }
                    }
                    host::ParamEvent::Value(id, v) => {
                        let from = l.values.insert(id, v);
                        seen.push((owner, id, v));
                        if let (false, Some(from)) = (l.open.contains_key(&id), from) {
                            changed.entry(id).or_insert((from, v)).1 = v;
                            loose = true;
                        }
                    }
                    host::ParamEvent::End(id) => {
                        if let Some(from) = l.open.remove(&id) {
                            let now = l.values.get(&id).copied().unwrap_or(from);
                            changed.entry(id).or_insert((from, now)).1 = now;
                        }
                    }
                }
            }
            let changed: Vec<(u32, f64)> = changed
                .into_iter()
                .filter(|(_, (from, now))| from != now)
                .map(|(id, (from, _))| (id, from))
                .collect();
            if !changed.is_empty() && !owner.is_none() {
                steps.push((owner.0, changed, loose));
            }
            // The plugin reported something other than its editor's edits (a preset it loaded, a restart,
            // automation), or the host set what it doesn't know: the values are read again, so an undo moves
            // back to what was there. Never during a gesture, whose start is kept.
            let due = l.reread
                || (events.is_empty() && moved_count && l.read_at.elapsed() >= REREAD_EVERY);
            if !stale && due && l.open.is_empty() {
                l.values = read_values(&*p, &l.params);
                (l.read_at, l.reread) = (std::time::Instant::now(), false);
            }
        }
        let sampler = key < crate::plugins::FX_KEY && h.name == crate::plugins::HAZE_SAMPLER;
        let reverse_id = sampler
            .then(|| {
                ui.lists
                    .get(&key)
                    .and_then(|l| {
                        l.params
                            .iter()
                            .find(|i| i.name == haze_sampler::params::FX_REVERSE)
                    })
                    .map(|i| i.id)
            })
            .flatten();
        let auto_requests = p.take_automation_requests();
        let fallback_reverse = (host_reread && !host_values.keys().any(|(k, _)| *k == key))
            .then(|| reverse_id.and_then(|id| p.param_value(id)).map(|v| v > 0.5))
            .flatten();
        // Release the plugin audio mutex before scanning parameter lists and events.
        drop(p);
        if let Some(m) = &h.meter {
            m.note_hold(t0.elapsed());
        }
        #[cfg(target_os = "linux")]
        crate::dropout_log::held(&h.name, "reading its parameters", t0);
        let mut reverse_value = None;
        for e in events {
            if let (true, host::ParamEvent::Value(id, v)) = (sampler, &e) {
                if let Some(x) = ui
                    .lists
                    .get(&key)
                    .and_then(|l| l.params.iter().find(|x| x.id == *id))
                {
                    stretch.push((key, x.name.clone(), *v));
                }
                if Some(*id) == reverse_id {
                    reverse_value = Some(*v > 0.5);
                }
            }
            let (host::ParamEvent::Begin(id) | host::ParamEvent::Value(id, _)) = e else {
                continue;
            };
            edited.push(key);
            if let Some(index) = ui
                .lists
                .get(&key)
                .and_then(|l| l.params.iter().position(|x| x.id == id))
            {
                moved = Some((key, index));
                // What automation recording takes: the value with the parameter's stated range (from cache).
                if let (host::ParamEvent::Value(_, v), Some(range)) = (
                    e,
                    ui.lists
                        .get(&key)
                        .and_then(|l| l.params.get(index))
                        .map(|entry| entry.range),
                ) {
                    recorded.push((key, index, range, v));
                }
            }
        }
        if reverse_value.is_none() {
            reverse_value = fallback_reverse;
        }
        if let Some(on) = reverse_value {
            reverse.push((key, on));
        }
        // "Create automation clip" picked in the plugin's own menu (CLAP context menu).
        for id in auto_requests {
            if let Some(index) = ui
                .lists
                .get(&key)
                .and_then(|l| l.params.iter().position(|x| x.id == id))
            {
                automate.push((key, index));
            }
        }
    }
    // An edit in a plugin's window is an undo step (by the owner's id, so it follows moves): a gesture's from its
    // begin to its end, values sent without one joined while they come in a row.
    for (owner, id, v) in seen {
        if !owner.is_none() {
            ses.control.saw_param(owner.0, id, v);
        }
    }
    for (owner, changed, run) in steps {
        crate::control::param_edit(ses, owner, &changed, run);
    }
    // A knob moved in a plugin's own window is the user's edit (`Plugins::mark_edited`).
    for key in edited {
        ses.plugins.mark_edited(key);
    }
    // Haze Sampler's time-stretch knobs are the channel's own settings: the channel takes the editor's edits, so
    // its audio clips get their new length (`playlist::fit_audio`), playback and saving follow (ui/playlist.md §9c).
    // So are its root note page's: the engine applies the main pitch switch.
    for (row, name, v) in stretch {
        if crate::edit::rack::update_sampler_param(ses, row, &name, v) {
            ses.dirty = true;
        }
    }
    let mut reverse_channels = Vec::new();
    for (row, on) in reverse {
        if crate::edit::rack::set_sample_reverse(ses, row, on) {
            reverse_channels.push(row);
        }
    }
    Tick {
        moved,
        recorded,
        automate,
        reverse_channels,
    }
}
