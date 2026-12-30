// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Preview, restore and commit the piano tool's edits.

use super::*;

/// Scale levels and LFO on the event editor's control (event-editor.md §4): Scale levels on its events in the
/// selection (all of them without one), LFO drawn over the selection (the first bar without one), an event wherever
/// the wave's stored value changes, in place of the events there.
fn events_run(s: &mut State, step: Option<&'static str>) -> bool {
    use crate::events::{level, value};
    let (range, ppq) = (s.events.range, u32::from(s.session.project.ppq.max(4)));
    let pts = crate::events::points(s);
    let sel = s.events.sel.filter(|(a, b)| b > a);
    let ((a, b), new): ((u32, u32), Vec<(u32, i32)>) = match s.piano_dlg.tool {
        Tool::Levels => {
            let set = s.piano_dlg.levels;
            let (a, b) = sel.unwrap_or((0, u32::MAX));
            let new = pts
                .iter()
                .filter(|p| (a..b).contains(&p.0))
                .map(|&(t, v)| {
                    (
                        t,
                        value(range, levels::level(level(range, v), &set).clamp(0.0, 1.0)),
                    )
                })
                .collect();
            ((a, b), new)
        }
        Tool::Lfo => {
            let set = s.piano_dlg.lfo;
            let (num, den) = s
                .session
                .project
                .signature()
                .unwrap_or((s.session.project.bar().0, 4));
            let bar = (u32::from(num.max(1)) * ppq * 4 / u32::from(den.max(1))).max(1);
            let (a, b) = sel.unwrap_or((0, bar));
            let mut new: Vec<(u32, i32)> = Vec::new();
            for (t, y) in lfo::levels(&set, ppq, b - a) {
                let v = value(range, y);
                if new.last().map(|p| p.1) != Some(v) {
                    new.push((a + t, v));
                }
            }
            ((a, b), new)
        }
        _ => return false,
    };
    let old: Vec<(u32, i32)> = pts.into_iter().filter(|p| (a..b).contains(&p.0)).collect();
    if new == old {
        return false;
    }
    if let Some(name) = step {
        piano::snapshot_as(&mut s.session, name);
    }
    crate::events::replace(s, a, b, &new);
    true
}

/// The notes a tool would change now (`piano::targets`).
pub(super) fn target_notes(s: &State) -> Vec<Note> {
    let all = piano::notes(&s.session);
    piano::targets(s)
        .iter()
        .filter_map(|&i| all.get(i).copied())
        .collect()
}

/// The targets as the open session found them: its selection, or every note of its channel.
pub(super) fn base_targets(s: &State) -> Vec<Note> {
    match &s.piano_dlg.session {
        Some(se) if !se.base_sel.is_empty() => se
            .base_sel
            .iter()
            .filter_map(|&i| se.base.get(i).copied())
            .collect(),
        Some(se) => se
            .base
            .iter()
            .filter(|n| n.channel == se.channel)
            .copied()
            .collect(),
        None => target_notes(s),
    }
}

/// Apply the open dialog to the targets; `step` names the undo step (none for a preview).
fn run(s: &mut State, step: Option<&'static str>) -> bool {
    if s.piano_dlg.on_events {
        return events_run(s, step);
    }
    let d = &s.piano_dlg;
    match d.tool {
        Tool::Flam => {
            let set = d.flam;
            let off = set.offset(u32::from(s.session.project.ppq.max(4)), s.tempo());
            let mut used: Vec<u16> = piano::notes(&s.session)
                .iter()
                .map(|n| n.unk14)
                .filter(|&g| g != 0)
                .collect();
            used.sort_unstable();
            used.dedup();
            crate::piano_tools::apply_as(s, |_, ns| flam::flam(ns, &set, off, &used), step)
        }
        Tool::Flip => {
            let set = d.flip;
            crate::piano_tools::apply_as(s, |_, ns| flip::flip(ns, &set), step)
        }
        Tool::Levels => {
            let (set, lane) = (d.levels, s.piano.lane);
            crate::piano_tools::apply_as(s, |_, ns| levels::scale(ns, lane, &set), step)
        }
        Tool::Limit => {
            let set = d.limit;
            crate::piano_tools::apply_as(
                s,
                |_, ns| {
                    let range = set.range.or_else(|| limit::span(&ns)).unwrap_or((0, 131));
                    limit::limit(ns, &set, range)
                },
                step,
            )
        }
        // The periods count from tick 0 with a selection too (piano-claw.md §2).
        Tool::Claw => {
            let (set, ppq) = (d.claw, u32::from(s.session.project.ppq.max(4)));
            crate::piano_tools::apply_as(s, |_, ns| claw::claw(ns, &set, ppq), step)
        }
        Tool::Lfo => {
            let (set, lane, ppq) = (d.lfo, s.piano.lane, u32::from(s.session.project.ppq.max(4)));
            let len = piano::pattern_length(&s.session, s.pattern());
            if lane.is_channel() {
                return lfo_points(s, &set, lane, ppq, len, step);
            }
            // With a selection the time starts at its first note and End is reached a tick before its end
            // (piano-lfo.md §3).
            let sel = piano::channel(s)
                .is_some_and(|ch| !s.piano.selection(s.pattern(), Some(ch)).is_empty());
            crate::piano_tools::apply_as(
                s,
                |_, ns| {
                    let (origin, l) = match (sel, ns.iter().map(|n| n.position).min()) {
                        (true, Some(a)) => {
                            let b = ns
                                .iter()
                                .map(|n| n.position + n.length.max(1))
                                .max()
                                .unwrap_or(a + 1);
                            (a, (b - a).saturating_sub(1))
                        }
                        _ => (0, len),
                    };
                    lfo::lfo(ns, lane, &set, ppq, origin, l)
                },
                step,
            )
        }
        Tool::Quantize => {
            let (set, tpl, ppq) = (
                d.quant,
                d.quant_tpl.clone(),
                u32::from(s.session.project.ppq.max(4)),
            );
            crate::piano_tools::apply_as(s, |_, ns| quantize::quantize(ns, &tpl.0, &set, ppq), step)
        }
        // The new groups skip the numbers in use (piano-chop.md §6).
        Tool::Chop => {
            let (set, pat, ppq) = (
                d.chop,
                d.chop_pat.clone(),
                u32::from(s.session.project.ppq.max(4)),
            );
            let mut used: Vec<u16> = piano::notes(&s.session)
                .iter()
                .map(|n| n.unk14)
                .filter(|&g| g != 0)
                .collect();
            used.sort_unstable();
            used.dedup();
            crate::piano_tools::apply_as(s, |_, ns| chop::chop(ns, &pat.0, &set, ppq, &used), step)
        }
        Tool::Randomize => randomize_notes(s, step),
    }
}

/// Randomize (piano-randomize.md §3, §4): with Pattern on every note of the channel gives way to new ones over the
/// pattern's whole bars, on the piano roll's snap grid (one tick without a unit), and they end up selected, as FL leaves
/// them; with Pattern off the Levels section works on the targets.
fn randomize_notes(s: &mut State, step: Option<&'static str>) -> bool {
    let set = s.piano_dlg.rand;
    if !set.pattern {
        return crate::piano_tools::apply_as(s, |_, ns| randomize::levels(ns, &set), step);
    }
    let Some(ch) = piano::channel(s) else {
        return false;
    };
    let (grid, end) = (
        crate::piano_snap::unit(s).unwrap_or(1),
        piano::pattern_end(&s.session),
    );
    let mine: Vec<Note> = piano::notes(&s.session)
        .iter()
        .filter(|n| n.channel == ch)
        .copied()
        .collect();
    let out = randomize::randomize(mine.clone(), &set, ch, grid, end);
    if out == mine {
        return false;
    }
    if let Some(name) = step {
        piano::snapshot_as(&mut s.session, name);
    }
    let p = piano::pattern_mut(&mut s.session);
    let mut notes: Vec<Note> = p
        .notes
        .iter()
        .filter(|n| n.channel != ch)
        .copied()
        .collect();
    let start = notes.len();
    notes.extend(out);
    let end = notes.len();
    p.notes = notes;
    s.piano.select(s.pattern(), ch, (start..end).collect());
    piano::finish_edit(s);
    s.session.dirty = true;
    true
}

/// LFO on a channel lane: the lane's control points in the pattern become the wave's (piano-lfo.md §5); the other
/// lanes' stay.
fn lfo_points(
    s: &mut State,
    set: &lfo::Settings,
    lane: Lane,
    ppq: u32,
    len: u32,
    step: Option<&'static str>,
) -> bool {
    let (Some(ch), Some(param)) = (piano::channel(s), lane.param()) else {
        return false;
    };
    let kind = ControlPoint::new(0, ch, param, 0).kind;
    let mut ctl: Vec<ControlPoint> = piano::controls(&s.session)
        .iter()
        .filter(|c| c.kind != kind)
        .copied()
        .collect();
    ctl.extend(
        lfo::points(set, lane, ppq, len)
            .into_iter()
            .map(|(t, v)| ControlPoint::new(t, ch, param, v)),
    );
    ctl.sort_by_key(|c| c.position);
    if ctl == piano::controls(&s.session) {
        return false;
    }
    if let Some(name) = step {
        piano::snapshot_as(&mut s.session, name);
    }
    piano::pattern_mut(&mut s.session).controls = ctl;
    s.session.dirty = true;
    true
}

/// Put the notes back to the session's start and apply the dialog to them, without an undo step. Notes or control
/// points changed by something else since the last preview (another pattern or channel, an edit, an undo) start the
/// session again from them.
pub fn preview(s: &mut State) {
    let ch = match piano::channel(s) {
        Some(ch) => ch,
        None if s.piano_dlg.on_events => 0,
        None => return,
    };
    let (mut now, mut now_ctl) = (
        piano::notes(&s.session).to_vec(),
        piano::controls(&s.session).to_vec(),
    );
    let fresh = match &s.piano_dlg.session {
        Some(se) => {
            se.pattern != s.pattern()
                || se.channel != ch
                || se.last != now
                || se.last_ctl != now_ctl
        }
        None => true,
    };
    if fresh {
        // The last preview goes first: on another pattern or channel it would stay, with no undo step.
        if restore(s) {
            (now, now_ctl) = (
                piano::notes(&s.session).to_vec(),
                piano::controls(&s.session).to_vec(),
            );
        }
        let base_sel = s.piano.selection(s.pattern(), Some(ch));
        let se = Session {
            pattern: s.pattern(),
            channel: ch,
            base: now,
            base_sel,
            base_ctl: now_ctl,
            last: Vec::new(),
            last_ctl: Vec::new(),
            shown: false,
        };
        s.piano_dlg.session = Some(se);
    }
    restore(s);
    run(s, None);
    let (last, last_ctl) = (
        piano::notes(&s.session).to_vec(),
        piano::controls(&s.session).to_vec(),
    );
    if let Some(se) = &mut s.piano_dlg.session {
        (se.last, se.last_ctl, se.shown) = (last, last_ctl, true);
    }
}

/// The session's notes, selection and control points back in the pattern it previewed on (the one shown may be another
/// by now: New pattern, the pattern selector), when they are still what its last preview left.
fn restore(s: &mut State) -> bool {
    let Some(se) = &s.piano_dlg.session else {
        return false;
    };
    let Some(i) = s
        .session
        .project
        .patterns
        .iter()
        .position(|p| p.number == se.pattern)
    else {
        return false;
    };
    let p = &s.session.project.patterns[i];
    if se.shown && (p.notes != se.last || p.controls != se.last_ctl) {
        return false;
    }
    let (base, base_ctl, sel, ch, number) = (
        se.base.clone(),
        se.base_ctl.clone(),
        se.base_sel.clone(),
        se.channel,
        se.pattern,
    );
    crate::edit::notes::put_pattern(&mut s.session, number, base, base_ctl);
    if sel.is_empty() {
        s.piano.clear_selection();
    } else {
        s.piano.select(number, ch, sel);
    }
    s.session.dirty = true;
    true
}

/// Accept: the result becomes one undo step, the settings are kept for the next opening. Returns the status text.
pub fn accept(s: &mut State) -> String {
    let (tool, on_events) = (s.piano_dlg.tool, s.piano_dlg.on_events);
    let who = if on_events {
        "Event editor"
    } else {
        "Piano roll"
    };
    // Accept applies what was previewed: after a switch to another pattern, the previewed one only gets its notes back.
    let here = s
        .piano_dlg
        .session
        .as_ref()
        .is_some_and(|se| se.pattern == s.pattern());
    if !restore(s) || !here {
        s.piano_dlg.session = None;
        return format!("{who}: nothing to change");
    }
    let d = &mut s.piano_dlg;
    d.session = None;
    match tool {
        Tool::Flam => d.kept_flam = d.flam,
        Tool::Flip => d.kept_flip = d.flip,
        Tool::Levels if on_events => d.kept_levels = d.levels,
        Tool::Levels => (d.kept_levels, d.kept_lane) = (d.levels, Some(s.piano.lane)),
        Tool::Limit => d.kept_limit = d.limit,
        Tool::Claw => d.kept_claw = d.claw,
        Tool::Lfo => d.kept_lfo = d.lfo,
        Tool::Quantize => (d.kept_quant, d.kept_quant_tpl) = (d.quant, d.quant_tpl.clone()),
        Tool::Chop => (d.kept_chop, d.kept_chop_pat) = (d.chop, d.chop_pat.clone()),
        Tool::Randomize => d.kept_rand = d.rand,
    }
    let step = if on_events {
        crate::events::EDIT
    } else {
        tool.step()
    };
    if run(s, Some(step)) {
        format!("{who}: {}", tool.done())
    } else {
        format!("{who}: {}: nothing to change", tool.done())
    }
}

/// The × button: the notes as they were before the dialog opened.
pub fn cancel(s: &mut State) {
    restore(s);
    s.piano_dlg.session = None;
}
