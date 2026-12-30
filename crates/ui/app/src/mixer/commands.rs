// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

// ---------------------------------------------------------------------------------------------------------
// Commands

pub fn run(app: &mut App, c: MCmd) -> Option<String> {
    if let MCmd::SlotScale(slot, pct) = c {
        let key = crate::plugins::fx_key(app.state.selected_mixer, slot);
        app.state.editor_host.set_editor_scale(
            &mut app.state.session.plugins,
            key,
            pct.map(|p| f32::from(p) / 100.0),
        );
        return None;
    }
    // A track's state takes its effects' settings from their instances.
    if let MCmd::SaveState(n) = c {
        let mut proj = app.state.session.project.clone();
        crate::project_plugins::store_hosted(&mut proj, &app.state.session.plugins);
        let m = proj.mixer.iter().find(|m| m.index == n)?;
        return Some(
            match crate::mixer_state::save(
                &crate::mixer_state::TrackState::of(m),
                &name(&app.state.session, n),
            ) {
                Ok(p) => {
                    format!(
                        "Saved the mixer track state \"{}\"",
                        p.file_stem().unwrap_or_default().to_string_lossy()
                    )
                }
                Err(e) => format!("Couldn't save the mixer track state: {e}"),
            },
        );
    }
    if let MCmd::SlotHelp(slot) = c {
        let name =
            slot_name(&app.state.session, app.state.selected_mixer, slot).unwrap_or_default();
        return Some(match slot_help(app, slot) {
            Some(url) => {
                crate::help_links::open(&url);
                format!("Opening {url}")
            }
            None => format!("{name} has no help page"),
        });
    }
    // Wrap in container and Wrap all in container: one step, with the remote control links they move (`App::wrap_slot`).
    if let MCmd::Wrap(slot, all) = c {
        crate::container::store_members_in(&mut app.state.session);
        return app.wrap_slot(slot, all);
    }
    // An effect slot's colour: one step on its track, as FL's "Name/color/icon effect" (spec: ui/undo-steps.md).
    // The track settings: the commands of the control plane, one undo step each.
    if commands_of(&app.state, &c).is_some() {
        track_ids(&mut app.state);
    }
    if let Some((name, commands)) = commands_of(&app.state, &c) {
        let e = apply(&mut app.state, name, commands);
        app.invalidate();
        return e.or_else(|| match c {
            MCmd::PdcAuto => Some(format!(
                "Automatic plugin delay compensation {}",
                if app.state.session.project.pdc_off {
                    "off"
                } else {
                    "on"
                }
            )),
            _ => None,
        });
    }
    if let MCmd::Route { dst, only, side } = c {
        let m = route(&mut app.state, dst, only, side);
        app.invalidate();
        return m;
    }
    if let MCmd::RouteFrom { src, only, side } = c {
        let m = route_from(&mut app.state, src, only, side);
        app.invalidate();
        return m;
    }
    if let MCmd::AddEffect(slot, index) = c {
        let m = add_effect(&mut app.state, slot, index);
        app.invalidate();
        return m;
    }
    if let MCmd::RemoveTeslasNow = c {
        let gone = teslas(&app.state.session);
        track_ids(&mut app.state);
        let s = &app.state;
        let c = gone
            .iter()
            .filter_map(|&(t, k)| {
                Some(Command::RemoveEffect {
                    track: id_of(s, t)?,
                    slot: k,
                })
            })
            .collect();
        let e = apply(&mut app.state, "Remove audio editors", c);
        app.invalidate();
        return e.or_else(|| {
            Some(match gone.len() {
                1 => "Removed 1 audio editor".into(),
                n => format!("Removed {n} audio editors"),
            })
        });
    }
    // The member edits apply their commands (`container_ui`), the containers' members as their windows left them first:
    // what the step keeps and an undo brings back.
    if matches!(
        c,
        MCmd::Member(..)
            | MCmd::MemberAdd(..)
            | MCmd::MemberAddInst(..)
            | MCmd::MemberReplace(..)
            | MCmd::MemberReplaceInst(..)
    ) {
        crate::container::store_members_in(&mut app.state.session);
        return run_now(app, c);
    }
    run_now(app, c)
}

/// The menu commands that are commands of the control plane: their step's name and the commands.
pub(super) fn commands_of(s: &State, c: &MCmd) -> Option<(&'static str, Vec<Command>)> {
    let each = |n: u16, f: &dyn Fn(u16) -> Option<Command>| {
        targets(s, n).into_iter().filter_map(f).collect::<Vec<_>>()
    };
    let color = |t: u16, c: Option<Rgb>| set_track!(s, t, color: color_text(c).unwrap_or_default());
    Some(match *c {
        MCmd::Polarity(n) => {
            let on = !track(&s.session, n)?.polarity;
            (
                "Mixer track polarity",
                vec![set_track!(s, n, polarity: on)?],
            )
        }
        MCmd::Swap(n) => {
            let on = !track(&s.session, n)?.swap;
            ("Mixer track swap", vec![set_track!(s, n, swap: on)?])
        }
        MCmd::Effects(n) => {
            let on = !track(&s.session, n)?.slots_enabled;
            (
                "Mixer track effects",
                vec![set_track!(s, n, effects_enabled: on)?],
            )
        }
        MCmd::Color(n, col) => ("Mixer track color", each(n, &|t| color(t, col))),
        MCmd::RandomColor(n) => (
            "Mixer track color",
            each(n, &|t| {
                color(
                    t,
                    Some(crate::patterns::random_color(
                        u64::from(t).wrapping_mul(0x9e37_79b9) ^ u64::from(rand_seed()),
                    )),
                )
            }),
        ),
        MCmd::GradientColor => {
            let mut t = selected(s);
            t.sort_unstable();
            let mut c = Vec::new();
            if let (Some(&a), Some(&b)) = (t.first(), t.last()) {
                let (a, b) = (
                    track(&s.session, a).and_then(|m| m.color),
                    track(&s.session, b).and_then(|m| m.color),
                );
                c = crate::rack::gradient_colors(a, b, t.len())
                    .into_iter()
                    .zip(&t)
                    .filter_map(|(c, &n)| color(n, Some(c)))
                    .collect();
            }
            ("Mixer track color", c)
        }
        MCmd::AutoColorGroup(n) => {
            let col = group(&s.session, n)
                .and_then(|g| Some((g.clone(), track(&s.session, *g.start())?.color?)));
            (
                "Mixer track color",
                col.map(|(g, col)| g.filter_map(|t| color(t, Some(col))).collect())
                    .unwrap_or_default(),
            )
        }
        MCmd::Separator(n) => {
            let on = !track(&s.session, n).is_some_and(|m| m.separator);
            (
                "Mixer track separator",
                each(n, &|t| {
                    (t > 0).then(|| set_track!(s, t, separator: on)).flatten()
                }),
            )
        }
        MCmd::Dock(n, d) => {
            let d = ["left", "middle", "right"][usize::from(d.min(model::DOCK_RIGHT))];
            (
                "Mixer track docking",
                each(n, &|t| {
                    (t > 0)
                        .then(|| set_track!(s, t, dock: d.to_string()))
                        .flatten()
                }),
            )
        }
        MCmd::Threaded(n) => {
            let on = !track(&s.session, n).is_none_or(|m| m.threaded);
            (
                "Mixer track threading",
                each(n, &|t| set_track!(s, t, threaded: on)),
            )
        }
        MCmd::Reset(n) => (
            "Mixer track reset",
            each(n, &|t| {
                Some(Command::ResetTrack {
                    track: id_of(s, t)?,
                })
            }),
        ),
        MCmd::ResetRouting(n) => {
            let mut c = Vec::new();
            for t in targets(s, n).into_iter().filter(|&t| t != 0) {
                c.extend(unroute_all(s, t, None));
                c.extend(
                    id_of(s, t)
                        .zip(id_of(s, 0))
                        .map(|(from, to)| Command::SetSend {
                            from,
                            to,
                            level: Some(0.8),
                        }),
                );
            }
            (ROUTING, c)
        }
        MCmd::UnrouteTo(n) => {
            let tg = targets(s, n);
            let last = inserts(&s.session);
            let mut c = Vec::new();
            for m in s.session.project.mixer.iter().filter(|m| m.index <= last) {
                let mut dests: Vec<u16> = m
                    .routes
                    .iter()
                    .copied()
                    .chain(m.send_levels.iter().map(|l| l.0))
                    .filter(|d| tg.contains(d))
                    .collect();
                dests.sort_unstable();
                dests.dedup();
                c.extend(dests.into_iter().filter_map(|d| {
                    Some(Command::SetSend {
                        from: m.id.0,
                        to: id_of(s, d)?,
                        level: None,
                    })
                }));
            }
            (ROUTING, c)
        }
        MCmd::SlotDelete(k) => (
            "Remove effect",
            vec![Command::RemoveEffect {
                track: id_of(s, s.selected_mixer)?,
                slot: k,
            }],
        ),
        MCmd::SlotMove(k, d) => {
            let n_slots = track(&s.session, s.selected_mixer)
                .map_or(model::DEFAULT_MIXER_SLOTS, |m| m.slots.len())
                as i32;
            let o = i32::from(k) + i32::from(d);
            let c = (0..n_slots)
                .contains(&o)
                .then(|| {
                    id_of(s, s.selected_mixer).map(|track| Command::MoveEffect {
                        track,
                        slot: k,
                        to: o as u8,
                    })
                })
                .flatten();
            ("Move effect", c.into_iter().collect())
        }
        MCmd::SlotColor(k, col) => ("Effect slot color", vec![slot_color_cmd(s, k, col)?]),
        MCmd::SlotRandomColor(k) => {
            let t = s.selected_mixer;
            let col = crate::patterns::random_color(
                (u64::from(t) << 8 | u64::from(k)).wrapping_mul(0x9e37_79b9)
                    ^ u64::from(rand_seed()),
            );
            ("Effect slot color", vec![slot_color_cmd(s, k, Some(col))?])
        }
        MCmd::AutoBypassAll => (
            "Auto-bypass for all plugins",
            crate::edit::mixer::auto_bypass_switch(&s.session)
                .map(|on| Command::SetAutoBypass { on })
                .into_iter()
                .collect(),
        ),
        MCmd::PdcAuto => {
            let mut c = Command::set_project();
            if let Command::SetProject { pdc, .. } = &mut c {
                *pdc = Some(s.session.project.pdc_off);
            }
            ("Plugin delay compensation", vec![c])
        }
        _ => return None,
    })
}

/// Slot `k` of the current track coloured `col`.
pub(super) fn slot_color_cmd(s: &State, k: u8, col: Option<Rgb>) -> Option<Command> {
    Some(Command::SetSlot {
        track: id_of(s, s.selected_mixer)?,
        slot: k,
        enabled: None,
        mix: None,
        name: None,
        color: Some(color_text(col).unwrap_or_default()),
        sidechain: None,
        auto_bypass: None,
        threaded: None,
    })
}

/// Effect `index` (in the plugin list) into slot `k` of the current track: one undo step, "Add effect". The plugin is
/// hosted as the interface hosts it (its window opens), not as a client's command is.
pub(super) fn add_effect(s: &mut State, k: u8, index: usize) -> Option<String> {
    add_effect_on(s, s.selected_mixer, k, index, None)
}

/// Effect `index` into slot `k` of track `t`, from `state` when given: its command, one step "Add effect", the
/// interface hosting it its own way so its window opens.
pub(super) fn add_effect_on(
    s: &mut State,
    t: u16,
    k: u8,
    index: usize,
    state: Option<Vec<u8>>,
) -> Option<String> {
    let nm = s
        .session
        .plugins
        .effects
        .get(index)
        .map(|a| a.desc.name.clone())?;
    track_ids(s);
    let c = Command::AddEffect {
        track: id_of(s, t)?,
        slot: Some(k),
        plugin: nm,
    };
    if let Err(e) = crate::control_ui::command(s, "Add effect", None, vec![c]) {
        return Some(e);
    }
    effect_made(s, t, k, index, state);
    None
}

/// The plugin of slot `k` of track `t`, just added by a command: made by the interface (plugin list `index`, with
/// `state`) rather than by the control host.
pub(super) fn effect_made(s: &mut State, t: u16, k: u8, index: usize, state: Option<Vec<u8>>) {
    let id = track(&s.session, t)
        .and_then(|m| m.slots[usize::from(k)].as_ref())
        .map(|p| p.id);
    s.session.control.host.retain(
        |r| !matches!(r, crate::control::HostReq::Effect { slot, .. } if Some(*slot) == id),
    );
    s.session.fx_requests.push(FxReq::Create {
        track: t,
        slot: k,
        index,
        state,
    });
}

/// A monitor mode's name in `Command::SetTrack`.
pub(super) fn monitor_name(v: u8) -> &'static str {
    match v {
        model::MONITOR_OFF => "off",
        model::MONITOR_ON => "on",
        _ => "armed",
    }
}

/// Track `t`'s input, output, record source or monitor mode set by `c` as a step, "Mixer track audio input / output";
/// whether it changed.
pub(super) fn set_io(s: &mut State, t: u16, c: Option<Command>) -> bool {
    let Some(c) = c else { return false };
    let before = track(&s.session, t).map(crate::history::track_io_of);
    let _ = crate::control_ui::command(s, crate::history::MIXER_TRACK_IO, None, vec![c]);
    track(&s.session, t).map(crate::history::track_io_of) != before
}

/// Track `t` takes its input alone (the External input question's Yes); no step of its own, as in FL.
pub fn external_only(s: &mut State, t: u16) {
    crate::control_ui::settle_ids(s);
    if let Some(c) = set_track!(s, t, rec_source: model::REC_EXTERNAL) {
        let _ = crate::control_ui::run(s, vec![c]);
        s.session.dirty = true;
    }
}
