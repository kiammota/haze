// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The interface's side of `crate::params` (step 9: the session's side stays there).

use model::target::Target;
use crate::app::{Action, App, State};
use crate::playlist::{Cmd, Mark, PItem, Popup};
use crate::plugins::{fx_of, MEMBER_KEY};
use crate::params::*;

/// The automation clip name for parameter `index` of instance `key` (spec §4).
pub fn clip_name(s: &State, key: usize, index: usize) -> String {
    let param = s
        .session
        .params
        .lists
        .get(&key)
        .and_then(|l| l.params.get(index))
        .map_or_else(|| format!("Parameter {}", index + 1), |e| e.name.clone());
    format!("{} - {param}", owner_name(&s.session, key))
}

/// Whether the audio thread is actively rendering `key` (during playback or live input/tail).
/// Locking the plugin mutex or issuing synchronous worker IPC from the UI thread while audio is
/// active causes buffer underruns/crackles.
fn audio_active(s: &State, key: usize) -> bool {
    s.session.transport.playing()
        || s.session
            .plugins
            .hosted
            .get(&key)
            .and_then(|h| h.meter.as_deref())
            .and_then(|m| m.since_processed())
            .is_some_and(|d| d < std::time::Duration::from_millis(200))
}

/// Current normalized value of parameter `index` of instance `key`.
fn value_of(s: &State, key: usize, index: usize) -> Option<f64> {
    let list = s.session.params.lists.get(&key)?;
    let id = list.params.get(index)?.id;
    if audio_active(s, key) {
        return list.values.get(&id).copied();
    }
    let p = s.session.params.plugin(key)?;
    p.try_lock().ok()?.param_value(id)
}

/// Formatting a plugin parameter through its processor mutex (or synchronous worker IPC) while
/// audio is active competes with real-time rendering and causes audio crackles.
fn text_for(s: &State, key: usize, id: u32, v: f64) -> Option<String> {
    if audio_active(s, key) {
        return Some(format!("{:.1}%", v * 100.0));
    }
    s.session
        .params
        .plugin(key)?
        .try_lock()
        .ok()?
        .param_text(id, v)
}

/// Parameter `index` of instance `key`: its name, its normalized value, and setting it (the value box, spec:
/// ui/type-in-value.md).
pub fn param_name(s: &State, key: usize, index: usize) -> Option<String> {
    Some(
        s.session
            .params
            .lists
            .get(&key)?
            .params
            .get(index)?
            .name
            .clone(),
    )
}

pub fn param_value(s: &State, key: usize, index: usize) -> Option<f64> {
    value_of(s, key, index)
}

pub fn set_param_value(s: &mut State, key: usize, index: usize, v: f64) -> bool {
    let Some(id) = s
        .session
        .params
        .lists
        .get(&key)
        .and_then(|l| l.params.get(index))
        .map(|e| e.id)
    else {
        return false;
    };
    if audio_active(s, key)
        && let Some(mailbox) = s
            .session
            .plugins
            .hosted
            .get(&key)
            .and_then(|h| h.mailbox.as_ref())
    {
        let before = s.session.params.lists[&key].values.get(&id).copied();
        if !mailbox.send(id, v) {
            return false;
        }
        s.session.params.set_by_linked(key, id, v);
        if before.is_none_or(|old| old != v) {
            s.session.plugins.mark_edited(key);
            s.session.mark_plugin_edited();
        }
        return true;
    }
    let mut changed = false;
    let set = s.session.params.plugin(key).is_some_and(|p| {
        p.try_lock().is_ok_and(|mut p| {
            let before = p.param_value(id);
            let set = p.set_param(id, v);
            changed = set && before.is_none_or(|old| old != v);
            set
        })
    });
    if set {
        s.session.params.set_by_host(key, id, v);
        if changed {
            s.session.plugins.mark_edited(key);
            s.session.mark_plugin_edited();
        }
    }
    set
}

/// A value explicitly edited by the user. Editing a sampler envelope also enables that envelope.
/// Host automation, project restoration and Undo use the raw setter and preserve the switch.
pub fn set_user_param(s: &mut State, key: usize, index: usize, v: f64) -> bool {
    let before = param_value(s, key, index);
    let switch = s
        .session
        .plugins
        .hosted
        .get(&key)
        .filter(|h| h.name == crate::plugins::HAZE_SAMPLER)
        .and_then(|_| s.session.params.lists.get(&key))
        .and_then(|list| {
            let id = haze_sampler::params::envelope_switch_id(list.params.get(index)?.id)?;
            list.params.iter().position(|p| p.id == id)
        });
    let switch = switch
        .and_then(|i| Some((i, param_value(s, key, i)?)))
        .filter(|&(_, on)| on <= 0.5 && before.is_some_and(|old| (old - v).abs() > 1e-6));
    if !set_param_value(s, key, index, v) {
        return false;
    }
    let mut edits = vec![(index, before, v)];
    if let Some((i, on)) = switch {
        if set_param_value(s, key, i, 1.0) {
            edits.push((i, Some(on), 1.0));
        } else {
            s.message = Some("The sampler did not enable the envelope".into());
        }
    }
    crate::control_ui::param_set_many(s, key, edits);
    true
}

/// "Create automation clip" for parameter `index` of instance `key`: target, clip name, current value.
pub fn automation(s: &State, key: usize, index: usize) -> Option<(u32, String, f64)> {
    Some((
        target_of(&s.session, key, index)?,
        clip_name(s, key, index),
        value_of(s, key, index).unwrap_or(0.5),
    ))
}

/// The plugin's text for normalized `v` on a plugin-parameter target ("6.0dB"), when the instance is hosted.
pub fn value_text(s: &State, t: Target, v: f64) -> Option<String> {
    let (key, index) = key_of(&s.session, t)?;
    let id = s.session.params.lists.get(&key)?.params.get(index)?.id;
    text_for(s, key, id, v)
}

/// The hint of a parameter row in the browser (spec §6): "<parameter>: <value text>".
pub fn row_hint(s: &State, key: usize, index: usize) -> String {
    let Some(e) = s
        .session
        .params
        .lists
        .get(&key)
        .and_then(|l| l.params.get(index))
    else {
        return String::new();
    };
    let text = value_of(s, key, index).and_then(|v| text_for(s, key, e.id, v));
    match text {
        Some(t) => format!("{}: {t}", e.name),
        None => e.name.clone(),
    }
}

/// The values "Set..." offers for parameter `index` of instance `key` (§5.2, a Haze choice): every value of a
/// stepped parameter with up to `SET_STEPS` steps, named by the plugin's text; otherwise the default, then minimum,
/// 25 %, 50 %, 75 % and maximum with the plugin's text after them. The current value has the radio mark.
fn set_items(s: &State, key: usize, index: usize) -> Vec<PItem> {
    let Some(e) = s
        .session
        .params
        .lists
        .get(&key)
        .and_then(|l| l.params.get(index))
    else {
        return Vec::new();
    };
    let live = audio_active(s, key);
    let plugin = (!live).then(|| s.session.params.plugin(key)).flatten();
    let p = plugin.as_ref().and_then(|p| p.try_lock().ok());
    let now = if live {
        value_of(s, key, index)
    } else {
        p.as_ref().and_then(|p| p.param_value(e.id))
    };
    let text = |v: f64| {
        if live {
            Some(format!("{:.1}%", v * 100.0))
        } else {
            p.as_ref().and_then(|p| p.param_text(e.id, v))
        }
        .filter(|t| !t.trim().is_empty())
    };
    let item = |label: String, v: f64| {
        PItem::new(label, Cmd::Param(PCmd::Set(key, index, v)))
            .mark(Mark::Radio(now.is_some_and(|n| (n - v).abs() < 1e-6)))
    };
    if (1..=SET_STEPS).contains(&e.steps) {
        let n = f64::from(e.steps);
        return (0..=e.steps)
            .map(|k| f64::from(k) / n)
            .map(|v| item(text(v).unwrap_or_else(|| format!("{:.0}%", v * 100.0)), v))
            .collect();
    }
    let named = |name: &str, v: f64| {
        item(
            text(v).map_or_else(|| name.to_string(), |t| format!("{name} ({t})")),
            v,
        )
    };
    let mut v = vec![named("Default", e.default.clamp(0.0, 1.0)), PItem::sep()];
    v.extend(
        [
            ("Minimum", 0.0),
            ("25%", 0.25),
            ("50%", 0.5),
            ("75%", 0.75),
            ("Maximum", 1.0),
        ]
        .map(|(name, x)| named(name, x)),
    );
    v
}

/// The parameter menu of a container member's wet or dry level (`container::list_popup`, Haze's design): the
/// parameter menu with `link` for remote control and Enter value..., and no Copy, Paste or Set.
pub fn level_items(
    s: &State,
    create: Option<(u32, String, f64)>,
    link: crate::typein::Target,
) -> Vec<PItem> {
    parameter_items(s, None, create, Some(link))
}

/// The parameter menu FL shows on a parameter row and in TOOLS ▸ Last tweaked (FL observed, spec §5, §5.1, §6):
/// automation, remote control and value entries. `param` = (hosted key, index) of a plugin parameter; `create` = what
/// "Create automation clip" makes (`None` = disabled); `link` = what Link to controller... and Enter value... take.
fn parameter_items(
    s: &State,
    param: Option<(usize, usize)>,
    create: Option<(u32, String, f64)>,
    link: Option<crate::typein::Target>,
) -> Vec<PItem> {
    // spec: ui/settings-choices.md "Advanced: Initialize controls automatically"
    let [init, delete] = crate::init_ui::items(s, create.as_ref().map(|c| (c.0, c.2)));
    // Enabled only while a clip drives the parameter (FL observed); it shows that clip in the playlist (§5.2).
    let driven = create.as_ref().and_then(|c| driving_clip(&s.session, c.0));
    let edit = match driven {
        Some(ch) => PItem::new("Edit automation clip...", Cmd::Param(PCmd::EditClip(ch))),
        None => PItem::new("Edit automation clip...", Cmd::Nothing).off(),
    };
    // spec: ui/event-editor.md §1
    let range = param.and_then(|(key, index)| {
        s.session
            .params
            .lists
            .get(&key)?
            .params
            .get(index)
            .map(|e| e.range)
    });
    let events = crate::events::menu_item(create.as_ref(), range);
    let window = crate::events::window_item(create.as_ref(), range);
    let create = match create {
        Some((tgt, name, v)) => PItem::new(
            "Create automation clip",
            Cmd::CreateAutomation(tgt, name, v),
        ),
        None => PItem::new("Create automation clip", Cmd::Nothing).off(),
    };
    let copy = match param {
        Some((key, index)) => PItem::new("Copy value", Cmd::Param(PCmd::Copy(key, index))),
        None => PItem::new("Copy value", Cmd::Nothing).off(),
    };
    let paste = match param.filter(|_| s.value_clip.is_some()) {
        Some((key, index)) => PItem::new(
            crate::playlist::paste_label(s),
            Cmd::Param(PCmd::Paste(key, index)),
        ),
        None => PItem::new("Paste value", Cmd::Nothing).off(),
    };
    let set = param
        .map(|(key, index)| set_items(s, key, index))
        .filter(|v| !v.is_empty());
    let mut v = vec![
        // FL showed the other two disabled; Haze opens a second event editor window (ui/event-editor.md §3a).
        events,
        window,
        PItem::new("Edit automation in piano roll", Cmd::Nothing).off(),
        init,
        delete,
        PItem::sep(),
        create,
        edit,
    ];
    // spec: ui/remote-control.md §1. Ticked on a parameter an automation clip drives (FL observed) or a controller
    // is linked to.
    let linked = driven.is_some()
        || link.is_some_and(|t| crate::remote::link_of(&s.session.settings, t).is_some());
    let mut remote = crate::remote_ui::menu_items(link);
    if let Some(link) = remote.iter_mut().find(|i| i.label == "MIDI learn...") {
        link.mark = Mark::Check(linked);
    }
    v.extend(remote);
    v.extend([
        PItem::head("Value"),
        copy,
        paste,
        // spec: ui/type-in-value.md §8 (normalized mode only)
        match link {
            Some(t) => PItem::new("Enter value...", Cmd::TypeIn(t)),
            None => PItem::not_yet("Enter value..."),
        },
        match set {
            Some(values) => PItem::sub("Set...", values),
            None => PItem::not_yet("Set..."),
        },
    ]);
    v
}

/// The menu of a parameter row (browser right-click, spec §6).
pub fn param_menu(s: &State, key: usize, index: usize, x: f32, y: f32) -> Option<Popup> {
    let create = automation(s, key, index)?;
    Some(Popup {
        x,
        y,
        items: parameter_items(
            s,
            Some((key, index)),
            Some(create),
            Some(link_target(&s.session, key, index)),
        ),
        sub: None,
        scroll: [0; 2],
    })
}

/// The browser node key of instance `key` (spec §6): Generators ▸ channel, Effects ▸ "<track> - <slot>".
pub fn node_key(s: &State, key: usize) -> Option<String> {
    if key >= MEMBER_KEY {
        return Some(format!(
            "{ROOT}/Effects/{}",
            crate::container::member_label(&s.session, key)?
        ));
    }
    Some(match fx_of(key) {
        Some((track, slot)) => format!("{ROOT}/Effects/{}", effect_label(&s.session, track, slot)?),
        None => format!(
            "{ROOT}/Generators/{}",
            crate::views::browser::channel_label(s, key)?
        ),
    })
}

impl App {
    /// Every plugin tick: keeps the parameter lists of hosted instances and records the parameters their editors moved.
    pub fn params_tick(&mut self) {
        self.state.session.plugins.editors_open = self.state.editor_host.open_keys();
        let Tick {
            moved,
            recorded,
            automate,
            reverse_channels,
        } = params_in(&mut self.state.session);
        for row in self.state.editor_host.open_keys() {
            let changed = self.state.editor_host.inline(row).is_some_and(|editor| {
                self.state
                    .session
                    .params
                    .lists
                    .get(&row)
                    .is_some_and(|list| editor.borrow_mut().sync_host_parameters(list))
            });
            if changed && self.state.shown(crate::app::Win::Hosted(row)) {
                self.damage_rect(self.state.win_area(crate::app::Win::Hosted(row)));
            }
        }
        let mut wave_channels = reverse_channels;
        for row in self.state.session.samples.sync_sampler_waveforms(
            &self.state.session.plugins,
            &self.state.session.project.channels,
        ) {
            if !wave_channels.contains(&row) {
                wave_channels.push(row);
            }
        }
        Self::damage_reversed_sample_waveforms(self, &wave_channels);
        if let Some((key, index)) = moved {
            note(&mut self.state.tweaks, Tweak::Plugin { key, index });
            crate::auto_targets::tweaked(self);
            self.tweak_hint();
        }
        for (key, index, range, v) in recorded {
            if let Some(target) = target_of(&self.state.session, key, index) {
                self.record_param(target, range, v);
            }
        }
        for (key, index) in automate {
            self.state.message = self.params_automate(key, index);
            self.invalidate();
        }
    }

    /// A channel's sample Reverse affects every clip sourced from it, not just the one whose editor changed.
    /// Polls hosted Haze Samplers on every UI tick so background precompute completions immediately
    /// repaint affected Playlist clips and the Audio Clip Picker even when the mouse is idle.
    pub(crate) fn sync_sampler_waveforms_tick(&mut self) {
        let changed = self.state.session.samples.sync_sampler_waveforms(
            &self.state.session.plugins,
            &self.state.session.project.channels,
        );
        if !changed.is_empty() {
            Self::damage_reversed_sample_waveforms(self, &changed);
            if self.state.shown(crate::app::Win::Playlist) {
                self.damage_win(crate::app::Win::Playlist);
            }
        }
    }

    fn damage_reversed_sample_waveforms(app: &mut App, rows: &[usize]) {
        let Some(grid) = app.pl_grid() else { return };
        for rect in Self::reversed_sample_waveform_rects(&app.state, grid, rows) {
            app.damage_rect(rect);
        }
    }

    fn reversed_sample_waveform_rects(
        state: &State,
        grid: ui::Rect,
        rows: &[usize],
    ) -> Vec<ui::Rect> {
        if rows.is_empty() {
            return Vec::new();
        }
        let sources: std::collections::HashSet<u16> = rows
            .iter()
            .filter_map(|&row| state.session.project.channels.get(row).map(|ch| ch.index))
            .collect();
        let geom = crate::playlist::PGeom::new(state, grid);
        crate::playlist::clips(&state.session)
            .iter()
            .filter(|clip| matches!(clip.source, model::ClipSource::Channel(ch) if sources.contains(&ch)))
            .map(|clip| geom.body(clip).intersect(&grid))
            .filter(|rect| !rect.is_empty())
            .collect()
    }

    /// A plugin parameter set from outside its window (a remote control) to `level`, for automation recording.
    pub fn record_plugin_param(&mut self, key: usize, index: usize, level: f64) {
        let Some(target) = target_of(&self.state.session, key, index) else {
            return;
        };
        let range = self
            .state
            .session
            .params
            .lists
            .get(&key)
            .and_then(|l| l.params.get(index))
            .map(|p| p.range);
        if let Some(range) = range {
            self.record_param(target, range, level);
        }
    }

    /// A press on a host control: it becomes the last tweaked parameter when it has an automation target.
    pub fn note_host_tweak(&mut self, a: &Action) {
        if self.automation_target(a).is_some() {
            note(&mut self.state.tweaks, Tweak::Host(a.clone()));
            crate::auto_targets::tweaked(self);
        }
    }

    /// Target, clip name and current value of a tweak.
    pub(crate) fn tweak_automation(&self, t: &Tweak) -> Option<(u32, String, f64)> {
        match t {
            Tweak::Plugin { key, index } => automation(&self.state, *key, *index),
            Tweak::Host(a) => self.automation_target(a),
        }
    }

    /// The hint bar shows the plugin parameter that just moved: "<owner> - <parameter>: <value>" (spec §5).
    fn tweak_hint(&mut self) {
        let Some(Tweak::Plugin { key, index }) = self.state.tweaks.first().cloned() else {
            return;
        };
        let s = &self.state;
        let Some(v) = value_of(s, key, index) else {
            return;
        };
        let Some(id) = s
            .session
            .params
            .lists
            .get(&key)
            .and_then(|l| l.params.get(index))
            .map(|e| e.id)
        else {
            return;
        };
        let text = text_for(s, key, id, v).unwrap_or_else(|| format!("{:.0}%", v * 100.0));
        self.hint = std::borrow::Cow::Owned(format!("{}: {text}", clip_name(s, key, index)));
        self.damage_band(crate::app::HINT_RECT);
    }

    /// ADD / TOOLS menu entries for the last tweaked parameters (spec §5); returns a message.
    pub fn params_menu(&mut self, entry: MenuEntry) -> Option<String> {
        let nth = usize::from(entry == MenuEntry::NextToLast);
        let tweak = self.state.tweaks.get(nth).cloned();
        let create = tweak.as_ref().and_then(|t| self.tweak_automation(t));
        if entry == MenuEntry::Automation {
            let Some((tgt, name, v)) = create else {
                return Some(
                    "No parameter tweaked yet: move a plugin control or a knob first".into(),
                );
            };
            return crate::playlist::run(self, Cmd::CreateAutomation(tgt, name, v));
        }
        // The submenu, at the mouse (the main menu has no submenus of its own): the parameter's name, then the
        // parameter menu; "No parameter" and everything disabled while nothing was tweaked (FL observed).
        let (x, y) = self.mouse;
        let param = match tweak {
            Some(Tweak::Plugin { key, index }) => Some((key, index)),
            _ => None,
        };
        let head = create
            .as_ref()
            .map_or_else(|| "No parameter".to_string(), |c| c.1.clone());
        let mut items = vec![
            PItem {
                head: true,
                ..PItem::new(head, Cmd::Nothing)
            },
            PItem::head("Automation"),
        ];
        let link = param.map(|(key, index)| link_target(&self.state.session, key, index));
        items.extend(parameter_items(&self.state, param, create, link));
        items.extend([
            PItem::sep(),
            PItem::not_yet("Override temporary mapping..."),
        ]);
        self.state.playlist.popup = Some(Popup {
            x,
            y,
            items,
            sub: None,
            scroll: [0; 2],
        });
        self.invalidate();
        None
    }

    /// "Create automation clip" from a plugin's own parameter menu (host link, spec §6): parameter `index` of instance
    /// `key`. Returns a message.
    pub fn params_automate(&mut self, key: usize, index: usize) -> Option<String> {
        self.params_tick();
        let Some((tgt, name, v)) = automation(&self.state, key, index) else {
            return Some("This parameter cannot be automated".into());
        };
        crate::playlist::run(self, Cmd::CreateAutomation(tgt, name, v))
    }

    /// Parameter commands (popup menus).
    pub fn params_cmd(&mut self, c: PCmd) -> Option<String> {
        match c {
            PCmd::Browse(key) => self.browse_params(key),
            PCmd::Copy(key, index) => {
                self.state.value_clip = value_of(&self.state, key, index);
                None
            }
            PCmd::Paste(key, index) => {
                let v = self.state.value_clip?;
                self.params_set(key, index, v)
            }
            PCmd::Set(key, index, v) => self.params_set(key, index, v),
            PCmd::EditClip(ch) => {
                let found = crate::playlist::reveal_source(&mut self.state, ch);
                self.invalidate();
                let name = self
                    .state
                    .session
                    .project
                    .channel(ch)
                    .and_then(|c| c.name.clone())
                    .unwrap_or_else(|| "the automation clip".into());
                (!found).then(|| format!("No clip of \"{name}\" in this arrangement"))
            }
        }
    }

    /// Parameter `index` of instance `key` set to `v` from a menu (Paste value, Set...): a host edit (spec §2) that
    /// counts as the user's edit of the plugin; one undo step, "Plugin parameter" (`control::param_set`). Returns a message
    /// when the plugin did not take it.
    fn params_set(&mut self, key: usize, index: usize, v: f64) -> Option<String> {
        let ok = set_user_param(&mut self.state, key, index, v);
        (!ok).then(|| "The plugin did not take the value".to_string())
    }

    /// "Show all parameters" (spec §6): the browser shows the instance's parameters in the Current project tab.
    pub fn browse_params(&mut self, key: usize) -> Option<String> {
        self.params_tick();
        let s = &mut self.state;
        if !s.session.params.has_params(key) {
            return Some("This plugin has no parameters to browse".into());
        }
        let node = node_key(s, key)?;
        s.show_browser = true;
        s.browser_tab = PROJECT_TAB;
        crate::browser::clear_search(s);
        let section = node
            .rsplit_once('/')
            .map_or(ROOT.to_string(), |(a, _)| a.to_string());
        for k in [ROOT.to_string(), section, node.clone()] {
            s.browser_open.insert(k);
        }
        s.browser_sel = Some(node);
        crate::browser::reveal(s);
        self.invalidate();
        None
    }

    /// Right-click on a browser row: a parameter row opens its automation menu (spec §6). True when handled.
    pub fn params_browser_right(&mut self, row: usize, x: f32, y: f32) -> bool {
        let rows = crate::views::browser::rows(&self.state);
        let Some(crate::views::browser::Item::Param(key, index)) =
            rows.get(row).map(|r| r.item.clone())
        else {
            return false;
        };
        self.state.playlist.popup = param_menu(&self.state, key, index, x, y);
        self.invalidate();
        true
    }

    /// A parameter row dropped on the playlist at (`track`, `tick`): an automation clip there (spec §6).
    pub fn params_drop(
        &mut self,
        key: usize,
        index: usize,
        track: u16,
        tick: u32,
    ) -> Option<String> {
        let (tgt, name, v) = automation(&self.state, key, index)?;
        let s = &mut self.state;
        if let Err(error) = crate::playlist::create_automation_at(s, tgt, &name, v, track, tick) {
            return Some(error);
        }
        Some(format!("Created automation clip \"{name}\""))
    }
}

/// Something the user moved last (spec §5).
#[derive(Debug, Clone, PartialEq)]
pub enum Tweak {
    /// A plugin parameter changed in the plugin's own editor: hosted key, parameter index.
    Plugin { key: usize, index: usize },
    /// A host control with an automation target (knob, fader, tempo).
    Host(Action),
}

/// The hosted instances moved (`m(old key) = new key`, `None`: gone): "Most recent" and "Second most recent" follow
/// their plugin's parameter; one whose plugin went is forgotten.
pub fn remap(last: &mut Vec<Tweak>, m: impl Fn(usize) -> Option<usize>) {
    last.retain_mut(|t| match t {
        Tweak::Plugin { key, .. } => m(*key).map(|k| *key = k).is_some(),
        Tweak::Host(_) => true,
    });
}

/// Notes `t` as the last tweaked, newest first: "Most recent", "Second most recent".
pub fn note(last: &mut Vec<Tweak>, t: Tweak) {
    if last.first() == Some(&t) {
        return;
    }
    last.retain(|x| *x != t);
    last.insert(0, t);
    last.truncate(2);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{Mutex, Weak};
    use model::target;
    use crate::plugins::fx_key;

    #[test]
    fn channel_reverse_damages_all_and_only_its_visible_clip_waveforms() {
        let mut app = App::new(None);
        let row = app
            .state
            .session
            .project
            .channels
            .iter()
            .position(|ch| ch.kind.is_sampler())
            .unwrap();
        let channel = app.state.session.project.channels[row].index;
        let other = app
            .state
            .session
            .project
            .channels
            .iter()
            .find(|ch| ch.index != channel)
            .unwrap()
            .index;
        let clips = &mut crate::playlist::arr_mut(&mut app.state.session).clips;
        clips.push(model::Clip::new(
            0,
            960,
            0,
            model::ClipSource::Channel(channel),
        ));
        clips.push(model::Clip::new(
            960,
            960,
            1,
            model::ClipSource::Channel(channel),
        ));
        clips.push(model::Clip::new(
            1920,
            960,
            2,
            model::ClipSource::Channel(other),
        ));
        clips.push(model::Clip::new(
            u32::MAX - 960,
            960,
            3,
            model::ClipSource::Channel(channel),
        ));

        let rects = App::reversed_sample_waveform_rects(
            &app.state,
            ui::Rect::new(0.0, 0.0, 500.0, 500.0),
            &[row],
        );
        assert_eq!(
            rects.len(),
            2,
            "both visible clips on the source channel, not other/offscreen clips"
        );
        assert!(rects.iter().all(|rect| rect.w > 0.0 && rect.h > 0.0));
    }

    /// A stand-in instance for typing `Weak` (never upgraded).
    struct Dummy;
    impl engine::Instrument for Dummy {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }
    impl engine::HostedEffect for Dummy {
        fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }
    impl host::Plugin for Dummy {
        fn desc(&self) -> &host::Descriptor {
            unimplemented!()
        }
        fn activate(&mut self, _: u32) -> bool {
            true
        }
        fn idle(&mut self) {}
        fn has_editor(&self) -> bool {
            false
        }
        fn editor_open(&self) -> bool {
            false
        }
        fn open_editor(&mut self, _: *mut std::ffi::c_void, _: f32) -> Result<(u32, u32), String> {
            Err(String::new())
        }
        fn editor_size(&self) -> Option<(u32, u32)> {
            None
        }
        fn close_editor(&mut self) {}
        fn save_state(&self) -> Option<Vec<u8>> {
            None
        }
        fn load_state(&mut self, _: &[u8]) -> bool {
            false
        }
    }

    fn entry(m: &Popup, label: &str) -> PItem {
        m.items
            .iter()
            .find(|i| i.label == label)
            .cloned()
            .unwrap_or_else(|| panic!("no {label:?}"))
    }

    #[test]
    fn targets_and_names() {
        let mut app = App::new(None);
        let s = &mut app.state;
        s.session.project.project_mut_for_test().channels[0].name = Some("Lead".into());
        let ch = s.session.project.channels[0].index;
        assert_eq!(
            target_of(&s.session, 0, 7),
            Some(target::channel_param(ch, 7))
        );
        assert_eq!(
            target_of(&s.session, fx_key(2, 3), 35),
            Some(target::slot_param(2, 3, 35))
        );
        assert_eq!(
            key_of(&s.session, Target::ChannelParam(ch, 7)),
            Some((0, 7))
        );
        assert_eq!(
            key_of(&s.session, Target::SlotParam(2, 3, 35)),
            Some((fx_key(2, 3), 35))
        );
        let cutoff = Entry {
            id: 9,
            name: "Cutoff".into(),
            hidden: false,
            default: 1.0,
            steps: 0,
            range: (0.0, 1.0),
        };
        s.session.params.lists.insert(
            0,
            List {
                plugin: Weak::<Mutex<Dummy>>::new(),
                params: vec![cutoff],
                seen: crate::plugins::Look::never(),
                values: BTreeMap::new(),
                open: BTreeMap::new(),
                read_at: std::time::Instant::now(),
                reread: false,
            },
        );
        assert_eq!(clip_name(s, 0, 0), "Lead - Cutoff");
        // Last tweaked keeps the two newest, newest first, without repeats.
        let p = &mut s.tweaks;
        note(p, Tweak::Plugin { key: 0, index: 0 });
        note(p, Tweak::Host(Action::Tempo));
        note(p, Tweak::Plugin { key: 0, index: 0 });
        assert_eq!(
            *p,
            vec![
                Tweak::Plugin { key: 0, index: 0 },
                Tweak::Host(Action::Tempo)
            ]
        );
    }

    /// The built-in EQ in a mixer slot: "Show all parameters" lists its parameters in the browser, a parameter row makes
    /// an automation clip (menu or drop on the playlist) aimed at the slot parameter and named after it, clip values read
    /// as the plugin's text, and the last tweaked parameter feeds the ADD / TOOLS entries.
    #[test]
    #[cfg(feature = "stock-parametric-eq-2")]
    fn slot_plugin_parameters_browse_and_automate() {
        use crate::views::browser::{rows, Item};
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
        a.reset_hosted();
        a.state.session.plugins.effects = crate::plugins::builtin_effects();
        let eq = model::SlotPlugin {
            id: model::Id::NONE,
            name: crate::plugins::EQ_FILE_NAME.into(),
            state: haze_eq::params::default_state(),
        };
        a.state.session.project.project_mut_for_test().mixer[2].slots[1] = Some(eq);
        a.sync_effects();
        let key = fx_key(2, 1);
        assert_eq!(a.browse_params(key), None);
        assert_eq!(a.state.session.params.visible(key).count(), 36);
        let node = "1:Current project/Effects/HazEQ (Bus 2)";
        assert_eq!(
            (
                a.state.show_browser,
                a.state.browser_tab,
                a.state.browser_sel.as_deref()
            ),
            (true, PROJECT_TAB, Some(node))
        );
        let list = rows(&a.state);
        let names: Vec<&str> = list
            .iter()
            .filter(|r| matches!(r.item, Item::Param(k, _) if k == key))
            .map(|r| r.label.as_str())
            .collect();
        assert_eq!(
            (names.len(), names[0], names[35]),
            (36, "Band 1 level", "Main level")
        );
        assert_eq!(row_hint(&a.state, key, 0), "Band 1 level: 0.0dB");

        // Right-click a parameter row: its automation menu.
        let row = list
            .iter()
            .position(|r| r.item == Item::Param(key, 35))
            .unwrap();
        assert!(a.params_browser_right(row, 10.0, 10.0));
        let menu = a.state.playlist.popup.take().unwrap();
        let tgt = target::slot_param(2, 1, 35);
        let create = menu
            .items
            .iter()
            .find(|i| i.label == "Create automation clip")
            .unwrap();
        assert_eq!(
            create.cmd,
            Cmd::CreateAutomation(tgt, "HazEQ - Bus 2 - Main level".into(), 0.5)
        );
        // A plugin parameter's stored units aren't known: no initial value (spec: ui/settings-choices.md "Advanced:
        // Initialize controls automatically").
        let init = menu
            .items
            .iter()
            .find(|i| i.label == crate::init::INIT_LABEL)
            .unwrap();
        assert!(!init.enabled && matches!(init.cmd, Cmd::NotYet(_)));
        // Copy value (main level), then paste another value onto band 1 level.
        crate::playlist::run(&mut a, Cmd::Param(PCmd::Copy(key, 35)));
        assert_eq!(a.state.value_clip, Some(0.5));
        a.state.value_clip = Some(0.75);
        assert_eq!(
            crate::playlist::run(&mut a, Cmd::Param(PCmd::Paste(key, 0))),
            None
        );
        a.state.session.plugins.hosted[&key]
            .plugin
            .lock()
            .unwrap()
            .idle();
        assert!((value_of(&a.state, key, 0).unwrap() - 0.75).abs() < 1e-6);

        // Dropped on the playlist: a clip there, aimed at the parameter.
        let msg = a.params_drop(key, 35, 3, 384);
        assert_eq!(
            msg.as_deref(),
            Some("Created automation clip \"HazEQ - Bus 2 - Main level\"")
        );
        let ch = a.state.session.project.channels.last().unwrap().index;
        assert_eq!(
            a.state
                .session
                .project
                .automations
                .last()
                .map(|x| (x.channel, x.target())),
            Some((ch, Some(tgt)))
        );
        let clip = crate::playlist::arr_mut(&mut a.state.session)
            .clips
            .last()
            .cloned()
            .unwrap();
        assert_eq!(
            (clip.position, clip.track, clip.source),
            (384, 3, model::ClipSource::Channel(ch))
        );
        assert!(crate::history_ui::undo(&mut a.state).is_some());
        assert!(
            !a.state
                .session
                .project
                .channels
                .iter()
                .any(|c| c.index == ch)
        );
        assert!(crate::history_ui::redo(&mut a.state).is_some());
        let restored = crate::playlist::clips(&a.state.session)
            .iter()
            .find(|c| c.source == clip.source)
            .unwrap();
        assert_eq!((restored.position, restored.track), (384, 3));
        assert_eq!(
            value_text(&a.state, Target::SlotParam(2, 1, 0), 1.0).as_deref(),
            Some("18.0dB")
        );

        // Last tweaked: nothing yet ("No parameter", disabled entries), then a plugin parameter; a second clip on it
        // gets a numbered name.
        assert!(
            a.params_menu(MenuEntry::Automation)
                .is_some_and(|m| m.starts_with("No parameter"))
        );
        assert_eq!(a.params_menu(MenuEntry::Last), None);
        let menu = a.state.playlist.popup.take().unwrap();
        assert_eq!(
            (menu.items[0].label.as_ref(), menu.items[0].head),
            ("No parameter", true)
        );
        assert!(
            menu.items
                .iter()
                .any(|i| i.label == "Create automation clip" && !i.enabled)
        );
        note(&mut a.state.tweaks, Tweak::Plugin { key, index: 35 });
        a.params_menu(MenuEntry::Automation);
        let last = a.state.session.project.channels.last().unwrap();
        assert_eq!(last.name.as_deref(), Some("HazEQ - Bus 2 - Main level #2"));
        // A plugin's own knob menu (host link): a clip on band 1 frequency.
        a.params_automate(key, 7);
        let last = a.state.session.project.channels.last().unwrap();
        assert_eq!(last.name.as_deref(), Some("HazEQ - Bus 2 - Band 1 freq"));
        assert_eq!(
            a.state
                .session
                .project
                .automations
                .last()
                .and_then(|x| x.target()),
            Some(target::slot_param(2, 1, 7))
        );
        a.note_host_tweak(&Action::Tempo);
        assert_eq!(a.params_menu(MenuEntry::NextToLast), None);
        let menu = a.state.playlist.popup.take().unwrap();
        assert!(
            menu.items
                .iter()
                .any(|i| matches!(&i.cmd, Cmd::CreateAutomation(t, _, _) if *t == tgt))
        );
    }

    #[cfg(feature = "stock-parametric-eq-2")]
    /// The app with the built-in EQ hosted in mixer track 2's slot 2, its parameters listed in the browser.
    fn eq_app() -> (App, usize) {
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
        a.reset_hosted();
        a.state.session.plugins.effects = crate::plugins::builtin_effects();
        let eq = model::SlotPlugin {
            id: model::Id::NONE,
            name: crate::plugins::EQ_FILE_NAME.into(),
            state: haze_eq::params::default_state(),
        };
        a.state.session.project.project_mut_for_test().mixer[2].slots[1] = Some(eq);
        a.sync_effects();
        let key = fx_key(2, 1);
        assert_eq!(a.browse_params(key), None);
        (a, key)
    }

    /// The parameter menu of a browser parameter row (right-click).
    fn row_menu(a: &mut App, key: usize, index: usize) -> Popup {
        use crate::views::browser::{rows, Item};
        let row = rows(&a.state)
            .iter()
            .position(|r| r.item == Item::Param(key, index))
            .unwrap();
        assert!(a.params_browser_right(row, 10.0, 10.0));
        a.state.playlist.popup.take().unwrap()
    }

    #[test]
    #[cfg(feature = "stock-parametric-eq-2")]
    fn parameter_set_is_an_undo_step() {
        let (mut a, key) = eq_app();
        let idle = |a: &App| {
            a.state.session.plugins.hosted[&key]
                .plugin
                .lock()
                .unwrap()
                .idle()
        };
        let v0 = value_of(&a.state, key, 35).unwrap();
        a.state.session.history.reset();
        crate::playlist::run(&mut a, Cmd::Param(PCmd::Set(key, 35, 1.0)));
        idle(&a);
        assert!((value_of(&a.state, key, 35).unwrap() - 1.0).abs() < 1e-6);
        assert_eq!(
            a.state
                .session
                .history
                .entries(&crate::settings_file::store())
                .last()
                .map(|e| e.1),
            Some(crate::control::command::PLUGIN_PARAMETER)
        );
        assert_eq!(
            crate::history_ui::undo(&mut a.state).as_deref(),
            Some(crate::control::command::PLUGIN_PARAMETER)
        );
        a.host_commands();
        idle(&a);
        assert!(
            (value_of(&a.state, key, 35).unwrap() - v0).abs() < 1e-6,
            "back"
        );
        assert_eq!(
            crate::history_ui::redo(&mut a.state).as_deref(),
            Some(crate::control::command::PLUGIN_PARAMETER)
        );
        a.host_commands();
        idle(&a);
        assert!(
            (value_of(&a.state, key, 35).unwrap() - 1.0).abs() < 1e-6,
            "redone"
        );
        crate::playlist::run(&mut a, Cmd::Param(PCmd::Set(key, 35, 1.0)));
        assert_eq!(a.state.session.history.len(), 1, "the same value again");
    }

    #[test]
    #[cfg(feature = "stock-parametric-eq-2")]
    fn parameter_menu_set_edit_clip_and_link() {
        let (mut a, key) = eq_app();
        let m = row_menu(&mut a, key, 35);
        // spec: ui/event-editor.md §1: the parameter's events, in the range the plugin states.
        let ev = entry(&m, "Edit automation");
        assert!(
            ev.enabled && matches!(ev.cmd, Cmd::EditEvents(_, _, _, Some(_))),
            "{:?}",
            ev.cmd
        );
        // ui/event-editor.md §3a: a second editor window, on the same control and range.
        let win = entry(&m, "Edit automation in a window");
        assert!(
            win.enabled && matches!(win.cmd, Cmd::EditEventsWindow(_, _, _, Some(_))),
            "{:?}",
            win.cmd
        );
        let piano = entry(&m, "Edit automation in piano roll");
        assert!(!piano.enabled && piano.cmd == Cmd::Nothing);
        assert!(!entry(&m, "Edit automation clip...").enabled);
        assert!(!entry(&m, "Override global mapping...").enabled);
        assert_eq!(entry(&m, "MIDI learn...").mark, Mark::Check(false));

        // Set... on Main level (continuous, at its default 0.5): default, then the quarters, with the plugin's text.
        let set = entry(&m, "Set...");
        assert!(set.enabled);
        let labels: Vec<&str> = set.children.iter().map(|i| i.label.as_ref()).collect();
        assert_eq!(labels.len(), 7);
        assert!(
            labels[0].starts_with("Default (")
                && labels[2].starts_with("Minimum (")
                && labels[6].starts_with("Maximum ("),
            "{labels:?}"
        );
        assert!(set.children[1].sep);
        let marked: Vec<&str> = set
            .children
            .iter()
            .filter(|i| i.mark == Mark::Radio(true))
            .map(|i| i.label.as_ref())
            .collect();
        assert_eq!(marked.len(), 2, "the default and 50%: {labels:?}");
        let max = set.children[6].cmd.clone();
        assert_eq!(max, Cmd::Param(PCmd::Set(key, 35, 1.0)));
        assert_eq!(crate::playlist::run(&mut a, max), None);
        a.state.session.plugins.hosted[&key]
            .plugin
            .lock()
            .unwrap()
            .idle();
        assert!((value_of(&a.state, key, 35).unwrap() - 1.0).abs() < 1e-6);
        let set = entry(&row_menu(&mut a, key, 35), "Set...");
        assert_eq!(
            set.children
                .iter()
                .position(|i| i.mark == Mark::Radio(true)),
            Some(6),
            "Maximum is marked now"
        );

        // A stepped parameter (Band 1 type): one entry per value, named by the plugin.
        let steps = a.state.session.params.lists[&key].params[21].steps;
        assert!((1..=SET_STEPS).contains(&steps), "{steps}");
        let set = entry(&row_menu(&mut a, key, 21), "Set...");
        assert_eq!(set.children.len(), steps as usize + 1);
        let last = set.children.last().unwrap();
        let text = param_text_of(&a, key, 21, 1.0);
        assert_eq!(last.label.as_ref(), text);
        crate::playlist::run(&mut a, last.cmd.clone());
        a.state.session.plugins.hosted[&key]
            .plugin
            .lock()
            .unwrap()
            .idle();
        assert!((value_of(&a.state, key, 21).unwrap() - 1.0).abs() < 1e-6);

        // A clip on Main level: Edit automation clip... is enabled and Link to controller... ticked.
        let (tgt, name, v) = automation(&a.state, key, 35).unwrap();
        crate::playlist::run(&mut a, Cmd::CreateAutomation(tgt, name, v));
        let ch = a.state.session.project.channels.last().unwrap().index;
        let m = row_menu(&mut a, key, 35);
        assert_eq!(entry(&m, "MIDI learn...").mark, Mark::Check(true));
        let edit = entry(&m, "Edit automation clip...");
        assert_eq!(
            (edit.enabled, &edit.cmd),
            (true, &Cmd::Param(PCmd::EditClip(ch)))
        );
        // Picked: the clip is the current source, selected and in view, the playlist in front.
        let clip = crate::playlist::clips(&a.state.session)
            .iter()
            .position(|c| c.source == model::ClipSource::Channel(ch))
            .unwrap();
        let first = crate::playlist::clips(&a.state.session)[clip];
        a.state.playlist.sel.clear();
        a.state.playlist_scroll = (5000.0, 900.0);
        a.state.raise(crate::app::Win::Mixer);
        assert_eq!(crate::playlist::run(&mut a, edit.cmd), None);
        let s = &a.state;
        assert_eq!(
            (s.playlist.source, s.playlist.picker),
            (
                Some(model::ClipSource::Channel(ch)),
                crate::playlist::PickKind::Automation
            )
        );
        assert_eq!(s.playlist.sel, vec![clip]);
        assert_eq!(
            s.playlist_scroll.1,
            crate::playlist::Rows::new(s).top(first.track)
        );
        assert!(s.playlist_scroll.0 < 5000.0);
        assert_eq!(s.z.last(), Some(&crate::app::Win::Playlist));
        // Its clips gone from the arrangement: a message, the source still picked.
        crate::playlist::arr_mut(&mut a.state.session)
            .clips
            .retain(|c| c.source != model::ClipSource::Channel(ch));
        let msg = crate::playlist::run(&mut a, Cmd::Param(PCmd::EditClip(ch)));
        assert!(msg.is_some_and(|m| m.starts_with("No clip of")));
        // Another parameter: no clip, not linked; a controller linked to it ticks Link to controller... too.
        let m = row_menu(&mut a, key, 0);
        assert!(!entry(&m, "Edit automation clip...").enabled);
        assert_eq!(entry(&m, "MIDI learn...").mark, Mark::Check(false));
        crate::remote::add(
            &crate::settings_file::store(),
            crate::remote::Link::new(0, 7, crate::typein::Target::Param(key, 0)),
            true,
        );
        assert_eq!(
            entry(&row_menu(&mut a, key, 0), "MIDI learn...").mark,
            Mark::Check(true)
        );
        crate::remote::remove(
            &crate::settings_file::store(),
            crate::typein::Target::Param(key, 0),
        );

        // TOOLS ▸ Last tweaked on the tempo (a host control): Edit automation clip... follows a tempo clip too.
        a.note_host_tweak(&Action::Tempo);
        let (tgt, name, v) = a.automation_target(&Action::Tempo).unwrap();
        crate::playlist::run(&mut a, Cmd::CreateAutomation(tgt, name, v));
        assert_eq!(a.params_menu(MenuEntry::Last), None);
        let m = a.state.playlist.popup.take().unwrap();
        let tempo = a.state.session.project.channels.last().unwrap().index;
        assert_eq!(
            entry(&m, "Edit automation clip...").cmd,
            Cmd::Param(PCmd::EditClip(tempo))
        );
        assert!(!entry(&m, "Set...").enabled, "no plugin parameter");
    }

    /// The plugin's text for value `v` of parameter `index` of instance `key`.
    fn param_text_of(a: &App, key: usize, index: usize, v: f64) -> String {
        let id = a.state.session.params.lists[&key].params[index].id;
        a.state
            .session
            .params
            .plugin(key)
            .unwrap()
            .lock()
            .unwrap()
            .param_text(id, v)
            .unwrap()
    }

    /// Corpus check (HAZE_FLP_CORPUS): automation clips made on Parametric EQ 2 slot parameters load as slot
    /// parameter targets of the hosted HazEQ, and every clip whose name still ends in the parameter
    /// name ("... - Band 7 freq") points at the parameter of that name: the index maps 1:1 (spec §3, §7).
    #[test]
    fn corpus_eq_automation_points_at_the_same_parameters() {
        let Some(list) = std::env::var_os("HAZE_FLP_CORPUS") else {
            return;
        };
        let text = std::fs::read_to_string(list).unwrap();
        let (mut checked, mut bad) = (0, Vec::new());
        for path in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let Some(project) = std::fs::read(path)
                .ok()
                .and_then(|b| flp::FlpFile::parse(&b).ok())
                .and_then(|f| flp::project::load(&f).ok())
            else {
                continue;
            };
            let eq_slot = |t: u16, k: u8| {
                let m = project.mixer.iter().find(|m| m.index == t);
                m.and_then(|m| m.slots.get(usize::from(k))?.as_ref())
                    .is_some_and(|p| p.name == crate::plugins::EQ_FILE_NAME)
            };
            let links: Vec<(u16, Target)> = project
                .automations
                .iter()
                .filter_map(|x| Some((x.channel, target::decode(x.target()?))))
                .filter(|&(_, t)| matches!(t, Target::SlotParam(tr, sl, _) if eq_slot(tr, sl)))
                .collect();
            if links.is_empty() {
                continue;
            }
            let mut a = App::new(None);
            a.state.session.project = crate::locked::Locked::new(project);
            a.reset_hosted();
            a.state.session.plugins.effects = crate::plugins::builtin_effects();
            a.sync_effects();
            a.params_tick();
            for (ch, t) in links {
                let s = &a.state;
                let (key, k) = key_of(&s.session, t).unwrap();
                let param = s
                    .session
                    .params
                    .lists
                    .get(&key)
                    .and_then(|l| l.params.get(k))
                    .map(|e| e.name.clone());
                assert!(param.is_some(), "{path}: {t:?} has no hosted parameter");
                let name = s
                    .session
                    .project
                    .channels
                    .iter()
                    .find(|c| c.index == ch)
                    .and_then(|c| c.name.clone())
                    .unwrap_or_default();
                let base = name
                    .rsplit_once(" #")
                    .filter(|(_, n)| n.parse::<u32>().is_ok())
                    .map_or(name.as_str(), |(b, _)| b);
                let Some((_, tail)) = base
                    .rsplit_once(" - ")
                    .filter(|(_, t)| t.starts_with("Band ") || t.starts_with("Main "))
                else {
                    continue;
                };
                checked += 1;
                if param.as_deref() != Some(tail) {
                    bad.push(format!("{path}: {name:?} -> {param:?}"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
        assert!(checked >= 10, "only {checked} named EQ clips");
    }

    /// Writes a project with an automation clip on a slot plugin parameter, for opening in other software:
    /// OS_PARAM_FLP_IN (a project with a parametric EQ in a mixer slot) -> OS_PARAM_FLP_OUT, one clip on the EQ's band 1
    /// frequency (parameter OS_PARAM_K, default 7) rising from 0 to 1 over its 4 bars (spec §7).
    #[test]
    #[ignore]
    fn write_parameter_automation_project() {
        let (Some(input), Some(out)) = (
            std::env::var_os("OS_PARAM_FLP_IN"),
            std::env::var_os("OS_PARAM_FLP_OUT"),
        ) else {
            return;
        };
        let k: usize = std::env::var("OS_PARAM_K")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(7);
        let mut a = App::new(None);
        a.open(input.into());
        a.state.session.plugins.effects = crate::plugins::builtin_effects();
        a.sync_effects();
        a.params_tick();
        let key = a
            .state
            .session
            .params
            .lists
            .keys()
            .copied()
            .find(|&k| fx_of(k).is_some())
            .expect("a hosted EQ slot");
        println!("{:?}", a.params_automate(key, k));
        let auto = a
            .state
            .session
            .project
            .project_mut_for_test()
            .automations
            .last_mut()
            .unwrap();
        println!("target {:#010x}", auto.target().unwrap());
        let end = auto.points.last().map_or(16.0, |p| p.beat.max(16.0));
        auto.points = vec![
            model::AutoPoint::new(0.0, 0.0),
            model::AutoPoint::new(end, 1.0),
        ];
        a.save_to(out.into());
        println!("{:?}", a.state.message);
    }

    /// The parameter menu's entries past "Create automation clip" (spec §5.1, §5.2): the event entries greyed (Edit
    /// events "not yet", the other two disabled as FL shows them); "Set..." lists a stepped parameter's values by the
    /// plugin's text and a continuous one's default and quarter values, the current one marked, and a pick sets the
    /// parameter; "Edit automation clip..." is enabled once a clip drives the parameter and shows that clip in the
    /// playlist; "MIDI learn..." is ticked while a clip drives the parameter or a controller is linked to it.
    /// Set... is one undo step, "Plugin parameter": Ctrl+Z puts the parameter back, redo sets it again; a pick of the
    /// value it has makes none (OS, `control::param_set`).
    /// A plugin parameter set from the app makes the project unsaved, as its state is saved with it; a copy written (an
    /// autosave) leaves it so, saving clears it.
    #[test]
    #[cfg(feature = "stock-parametric-eq-2")]
    fn a_plugin_parameter_change_is_unsaved() {
        let (mut a, key) = eq_app();
        a.mark_saved();
        assert!(!a.unsaved());
        crate::playlist::run(&mut a, Cmd::Param(PCmd::Set(key, 35, 1.0)));
        assert!(a.unsaved(), "a parameter set");
        let copy =
            std::env::temp_dir().join(format!("lemon-unsaved-copy-{}.flp", std::process::id()));
        assert_eq!(a.save_copy(copy.clone()), Some(Ok(())));
        let _ = std::fs::remove_file(&copy);
        assert!(a.unsaved(), "after a copy");
        a.mark_saved();
        assert!(!a.unsaved(), "saved");
    }

    #[test]
    #[cfg(feature = "stock-parametric-eq-2")]
    fn editing_a_stand_in_marks_its_state_for_saving() {
        let (mut app, key) = eq_app();
        let index = 35;
        let before = param_value(&app.state, key, index).unwrap();
        let value = if before > 0.5 { 0.0 } else { 1.0 };
        app.state.session.plugins.mark_stand_in(key);
        assert!(set_param_value(&mut app.state, key, index, value));
        assert!(!app.state.session.plugins.hosted[&key].stand_in);

        let plugin = app.state.session.plugins.hosted[&key].plugin.clone();
        plugin.lock().unwrap().idle();
        app.state.session.plugins.mark_stand_in(key);
        let id = app.state.session.params.lists[&key].params[index].id;
        assert!(plugin.lock().unwrap().set_param(id, before));
        crate::control_ui::param_set(&mut app.state, key, index, Some(value), before);
        assert!(!app.state.session.plugins.hosted[&key].stand_in);
    }
}
