// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The undo step of a channel's mixer track.
pub const MIXER_TRACK: &str = "Channel mixer track";
/// The undo step of a channel's colour.
pub(super) const COLOR: &str = "Channel color";
/// The undo step of a channel's Misc and sound settings set from the rack's menus.
pub(super) const SETTINGS: &str = "Channel settings";

/// Row `r`'s channel id, for a command.
pub(super) fn ch_id(s: &State, r: usize) -> Option<u32> {
    s.session.project.channels.get(r).map(|c| c.id.0)
}

/// The rack's edit made of `commands`: one undo step named `name` (none when nothing changed); the error as the
/// message.
pub(super) fn apply(s: &mut State, name: &'static str, commands: Vec<Command>) -> Option<String> {
    crate::control_ui::command(s, name, None, commands).err()
}

/// A knob-like edit (the mute lights): a step only with Undo knob tweaks on.
pub(super) fn apply_knob(s: &mut State, name: &'static str, commands: Vec<Command>) {
    if let Err(e) = crate::control_ui::knob_command(s, name, None, commands) {
        s.message = Some(e);
    }
}

/// Each row in `rows` on (`true`) or off, as one mute and solo step.
pub(super) fn set_on(s: &mut State, rows: impl IntoIterator<Item = (usize, bool)>) {
    crate::mixer::track_ids(s);
    let p = &s.session.project;
    let changes: Vec<(usize, bool)> = rows
        .into_iter()
        .filter(|&(r, on)| p.channels.get(r).is_some_and(|c| c.enabled != on))
        .collect();
    let commands: Vec<Command> = changes
        .into_iter()
        .filter_map(|(r, on)| set_channel!(s, r, enabled: on))
        .collect();
    if !commands.is_empty() {
        apply_knob(s, MUTE_SOLO, commands);
    }
}

/// Rows `rows` take colours `colors`, one step.
pub(super) fn set_colors(
    s: &mut State,
    rows: &[usize],
    colors: impl IntoIterator<Item = Option<Rgb>>,
) -> Option<String> {
    crate::mixer::track_ids(s);
    let commands: Vec<Command> = rows
        .iter()
        .zip(colors)
        .filter_map(|(&r, c)| set_channel!(s, r, color: color_text(c).unwrap_or_default()))
        .collect();
    apply(s, COLOR, commands)
}

/// The shown pattern's id, for commands; `None` when the project holds no pattern with its number yet.
pub(super) fn shown_id(s: &mut State) -> Option<u32> {
    if s.session.project.patterns.iter().any(|p| p.id.is_none()) {
        crate::control_ui::settle_ids(s);
    }
    s.session
        .project
        .pattern(s.pattern().max(1))
        .map(|p| p.id.0)
}

/// The commands `make` builds for the shown pattern (given its id) as one step named `name` (with `run`, joining that
/// run's step; `quiet`, none: the length box). A pattern number the project holds no pattern for gets one first, in
/// the same step.
pub(super) fn on_pattern(
    s: &mut State,
    name: &'static str,
    run: Option<crate::history::Run>,
    quiet: bool,
    make: impl FnOnce(&State, u32) -> Vec<Command>,
) -> Option<String> {
    crate::mixer::track_ids(s);
    let n = s.pattern().max(1);
    let id_of = |r: &[serde_json::Value]| {
        r.first()
            .and_then(|v| v["pattern"].as_u64())
            .map(|id| id as u32)
    };
    let add = vec![Command::AddPattern {
        name: None,
        color: None,
        number: Some(n),
    }];
    let r = match (shown_id(s), quiet) {
        (Some(id), true) => crate::control_ui::run(s, make(s, id)).map(drop),
        (Some(id), false) => {
            let c = make(s, id);
            if c.is_empty() {
                return None;
            }
            crate::control_ui::command(s, name, run, c).map(drop)
        }
        (None, true) => crate::control_ui::run(s, add).and_then(|(r, _)| match id_of(&r) {
            Some(id) => crate::control_ui::run(s, make(s, id)).map(drop),
            None => Ok(()),
        }),
        (None, false) => {
            let r = crate::control_ui::command_then(s, name, add, |s, r| {
                id_of(r).map(|id| make(s, id)).unwrap_or_default()
            })
            .map(drop);
            if let (Ok(()), Some(run)) = (&r, run) {
                s.session.history.set_run(run);
            }
            r
        }
    };
    if quiet && r.is_ok() {
        s.session.dirty = true;
    }
    r.err()
}

/// The shown pattern's loops changed by `c`, one step named `name` (`run`: a loop box's drag), which is no unsaved
/// change (spec: ui/undo-steps.md).
pub(super) fn set_loops(
    s: &mut State,
    name: &'static str,
    run: Option<crate::history::Run>,
    c: LoopChange,
) {
    if c == LoopChange::default() {
        return;
    }
    crate::mixer::track_ids(s);
    let dirty = s.session.dirty;
    let make = |s: &State, pattern| {
        let ids: std::collections::HashMap<u16, u32> = s
            .session
            .project
            .channels
            .iter()
            .map(|ch| (ch.index, ch.id.0))
            .collect();
        let loops = c
            .loops
            .iter()
            .filter_map(|&(ch, value)| {
                Some(crate::control::command::LoopIn {
                    channel: *ids.get(&ch)?,
                    value,
                })
            })
            .collect();
        vec![Command::SetLoops {
            pattern,
            mode: c.mode,
            loops,
        }]
    };
    if let Some(e) = on_pattern(s, name, run, false, make) {
        s.message = Some(e);
    }
    s.session.dirty = dirty;
}

/// The loop icon: loop mode on or off, one step (the window width follows the loop boxes, `relayout`).
pub fn toggle_loop_mode(s: &mut State) {
    relayout(s, |s| {
        let c = loop_mode_change(&s.session, !loop_mode(&s.session));
        set_loops(s, crate::history::LOOP_MODE, None, c);
    });
}

/// A loop box set to `v` (a drag's moves join the drag's step, `drag`; a wheel notch is a step of its own); the hint.
pub fn loop_box(s: &mut State, r: usize, v: i32, drag: bool) -> String {
    let (c, hint) = loop_box_change(&s.session, r, v);
    let run = drag.then_some(crate::history::Run::Loop(r));
    set_loops(
        s,
        crate::history::LOOP_POINT,
        run,
        LoopChange {
            mode: None,
            loops: c.into_iter().collect(),
        },
    );
    hint
}

/// Rows' notes in the shown pattern replaced (`rows`: each row with its new notes), one step, "Step seq edit".
pub(super) fn set_rows_notes(s: &mut State, rows: Vec<(usize, Vec<Note>)>) -> Option<String> {
    crate::mixer::track_ids(s);
    let rows: Vec<(u32, Vec<Note>)> = rows
        .into_iter()
        .filter_map(|(r, n)| Some((ch_id(s, r)?, n)))
        .collect();
    if rows.is_empty() {
        return None;
    }
    let e = on_pattern(
        s,
        crate::history::STEP_SEQ_EDIT,
        None,
        false,
        |_, pattern| {
            rows.into_iter()
                .map(|(channel, notes)| Command::SetNotes {
                    pattern,
                    channel: Some(channel),
                    notes: notes
                        .iter()
                        .map(|n| crate::control::command::NoteIn::of(n, channel))
                        .collect(),
                })
                .collect()
        },
    );
    if let Some(e) = &e {
        s.message = Some(e.clone());
    }
    e
}

/// The shown pattern's length set to `steps` (`None`: Auto) by its command, with no undo step, as in FL (measured
/// 2026-10-28).
pub fn set_length(s: &mut State, steps: Option<u32>) {
    let (ps, max) = (per_step(&s.session), max_steps(&s.session));
    let len = steps.filter(|&v| v > 0).map_or(0, |v| v.min(max) * ps);
    let set = move |_: &State, pattern| {
        vec![Command::SetPattern {
            pattern,
            name: None,
            color: None,
            length: Some(len),
        }]
    };
    if let Some(e) = on_pattern(s, "", None, true, set) {
        s.message = Some(e);
    }
}

/// Before a press in the step sequencer on step `k`: a step past an explicit length grows the pattern to the end of the
/// pattern's bar holding it (§5, §23), the first change of the press's step.
pub fn grow_for_step(s: &mut State, k: u32) {
    s.session.history.end_run_of(crate::history::Run::Steps);
    if explicit_len(&s.session).is_none_or(|l| k < l) {
        return;
    }
    let (ps, max) = (per_step(&s.session), max_steps(&s.session));
    let len = s
        .session
        .project
        .pattern_bar_end(s.pattern(), (k + 1) * ps)
        .div_ceil(ps)
        .min(max)
        * ps;
    let set = move |_: &State, pattern| {
        vec![Command::SetPattern {
            pattern,
            name: None,
            color: None,
            length: Some(len),
        }]
    };
    if let Some(e) = on_pattern(
        s,
        crate::history::STEP_SEQ_EDIT,
        Some(crate::history::Run::Steps),
        false,
        set,
    ) {
        s.message = Some(e);
    }
}

/// Rows `rows` with `f` making each one's command (`set_channel!`), one step named `name`.
pub(super) fn set_rows(
    s: &mut State,
    name: &'static str,
    rows: &[usize],
    f: impl Fn(&State, usize) -> Option<Command>,
) -> Option<String> {
    crate::mixer::track_ids(s);
    let commands: Vec<Command> = rows.iter().filter_map(|&r| f(s, r)).collect();
    apply(s, name, commands)
}

/// Name button width at 100 % (§17): wide enough for a new project's "Lemon Sampler" at every UI scale with every text
/// engine; Linux's Barlow is the widest (Haze).
pub const NAME_W: f32 = 94.0;
/// FL's name button width at 100 % (§17): the measured columns right of the name button assume it.
pub const FL_NAME_W: f32 = 82.0;
/// Width of the mixer-box column (§17: Alt+M moves everything right of it ≈ 41 px).
pub const MIX_W: f32 = 41.0;
/// Extra width of loop mode (§15).
pub const LOOP_W: f32 = 40.0;
/// The channel button widths the dots drag and Custom give, in percent of [`NAME_W`] (§17).
pub const NAME_PCT_MIN: u32 = 30;
pub const NAME_PCT_MAX: u32 = 400;
/// Row pitch of a zipped channel (§17).
pub const ZIP_H: f32 = 12.0;
/// Pixels of vertical drag per step on the pattern length box and the loop boxes (§7, §15).
pub const LEN_DRAG: f32 = 4.0;
/// Pixels of vertical drag per insert on the mixer box (§12).
pub const MIXER_DRAG: f32 = 10.0;
/// Keys the graph editor's Note tab spans (two octaves around C5, a Haze choice).
pub const KEY_LO: u16 = 48;
pub const KEY_HI: u16 = 72;

/// "C5" for key 60, as the settings choose it (`crate::note_names`).
pub fn key_name(k: u16) -> String {
    crate::note_names::note_name(&crate::settings_file::store(), i32::from(k))
}
