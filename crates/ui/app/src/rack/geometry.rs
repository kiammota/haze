// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// `k` hits spread as evenly as possible over `n` steps, the first on step 0.
pub fn euclid(n: usize, k: usize) -> Vec<bool> {
    (0..n).map(|i| k > 0 && (i * k) % n < k).collect()
}

// ---------------------------------------------------------------------------------------------------------
// Filter groups (§7): the project's (event 231 names, 145 a channel's group, 146 the filter shown). The rack lists
// them without "Unsorted", whose place in the file's list they keep. As in FL a channel is in one group, and grouping
// and choosing the filter are no undo step and no unsaved change (`ui/undo-steps.md`).

/// Group selected… / Add filter group (§7): a group named `name` after the others, holding `rows`, shown.
pub fn add_group(s: &mut State, name: &str, rows: &BTreeSet<usize>) {
    groups_edit(s, |p| {
        // Last in the file's list when it has "Unsorted" (after it too); else before the "Unsorted" it gets.
        let at = unsorted_at(p).map(|_| p.groups.len());
        let g = insert_group(p, at, name);
        put_in_group(p, rows.iter().copied(), Some(g));
        p.current_group = Some(g);
    });
    autosize(s);
}

/// A filter group edit `f`, made on a copy of the project, applied by `Command::SetGroups`: no undo step and no unsaved
/// change, as in FL.
pub(super) fn groups_edit(s: &mut State, f: impl FnOnce(&mut Project)) {
    crate::mixer::track_ids(s);
    let mut p = s.session.project.clone();
    f(&mut p);
    let now = &s.session.project;
    let members = |p: &Project| p.channels.iter().map(|c| c.rack.group).collect::<Vec<_>>();
    if p.groups == now.groups && p.current_group == now.current_group && members(&p) == members(now)
    {
        return;
    }
    let channels = p
        .channels
        .iter()
        .map(|c| crate::control::command::GroupIn {
            channel: c.id.0,
            group: c.rack.group,
        })
        .collect();
    let c = Command::SetGroups {
        groups: p.groups,
        channels,
        shown: p.current_group,
    };
    let dirty = s.session.dirty;
    if let Err(e) = crate::control_ui::run(s, vec![c]) {
        s.message = Some(e);
    }
    s.session.dirty = dirty;
}

/// `join_group` as the command that makes it (`Command::SetGroups`), for row `r`; `None` when it changes nothing.
pub fn join_group_cmd(s: &State, r: usize, name: &str) -> Option<Command> {
    let mut p = s.session.project.clone();
    let g = match p.groups.iter().position(|g| g == name) {
        Some(g) => g as u32,
        None => {
            let at = unsorted_at(&p).or(Some(p.groups.len()));
            insert_group(&mut p, at, name)
        }
    };
    put_in_group(&mut p, [r], Some(g));
    p.current_group = Some(g);
    let now = &s.session.project;
    let members = |p: &Project| p.channels.iter().map(|c| c.rack.group).collect::<Vec<_>>();
    if p.groups == now.groups && p.current_group == now.current_group && members(&p) == members(now)
    {
        return None;
    }
    let channels = p
        .channels
        .iter()
        .map(|c| crate::control::command::GroupIn {
            channel: c.id.0,
            group: c.rack.group,
        })
        .collect();
    Some(Command::SetGroups {
        groups: p.groups,
        channels,
        shown: p.current_group,
    })
}

/// The filter shown set to `f` (§7; no step, `groups_edit`).
pub fn show_filter(s: &mut State, f: Filter) {
    groups_edit(s, |p| {
        p.current_group = match f {
            Filter::All => None,
            Filter::Group(g) => file_group(p, g),
            Filter::Unsorted => Some(p.unsorted_group()),
        };
    });
}

/// The rows in `rows` zipped and the others unzipped (no undo step, an unsaved change: `ui/undo-steps.md`).
pub fn zip_rows(s: &mut State, rows: &BTreeSet<usize>) {
    crate::mixer::track_ids(s);
    let changes: Vec<(usize, bool)> = s
        .session
        .project
        .channels
        .iter()
        .enumerate()
        .filter(|(r, c)| c.rack.zipped != rows.contains(r))
        .map(|(r, _)| (r, rows.contains(&r)))
        .collect();
    let commands: Vec<Command> = changes
        .into_iter()
        .filter_map(|(r, on)| set_channel!(s, r, zipped: on))
        .collect();
    if !commands.is_empty()
        && let Err(e) = crate::control_ui::run(s, commands)
    {
        s.message = Some(e);
    }
}

/// Delete filter group: the rack's group `g` goes, its channels to "Unsorted"; the filter shows All.
pub fn delete_group(s: &mut State, g: usize) {
    groups_edit(s, |p| {
        if let Some(i) = file_group(p, g) {
            p.groups.remove(i as usize);
            for c in &mut p.channels {
                c.rack.group = match c.rack.group {
                    Some(x) if x == i => None,
                    Some(x) if x > i => Some(x - 1),
                    other => other,
                };
            }
        }
        p.current_group = None;
    });
    autosize(s);
}

/// Loop options ▸ Always show advanced controls (§7; the original's manual: the looping controls stay visible with
/// looping off).
pub const ALWAYS_ADVANCED: &str = "Always show advanced controls";
/// Options ▸ Focus selected channel on playback (§17; the original's manual: on start or stop, the selected channel,
/// the highest one of several, scrolls into view).
pub const FOCUS_ON_PLAY: &str = "Focus selected channel on playback";
/// Options ▸ Mute removed steps (§17; the original's manual: a step turned off keeps its note, muted).
pub const MUTE_REMOVED: &str = "Mute removed steps";
/// Options ▸ Show complete piano roll preview (§17, on by default; the original's manual: off, a preview shows only
/// the notes in the step sequencer's visible bars).
pub const COMPLETE_PREVIEW: &str = "Show complete piano roll preview";
/// Options ▸ Show a mute button on the piano roll preview (§17, on by default; the original's manual: a mute button on
/// the preview, tied to the channel's mute).
pub const PREVIEW_MUTE: &str = "Show a mute button on the piano roll preview";

/// Options ▸ Auto switch display filter (§17; the original's manual: the display filter changes by itself to the
/// group that fits the content in use).
pub const AUTO_FILTER: &str = "Auto switch display filter";

/// The rack menus' check options that work; the other ones are shown greyed with their default ticks.
pub(super) const LIVE_OPTS: [&str; 6] = [
    ALWAYS_ADVANCED,
    FOCUS_ON_PLAY,
    MUTE_REMOVED,
    COMPLETE_PREVIEW,
    PREVIEW_MUTE,
    AUTO_FILTER,
];

/// Every tick: with Auto switch display filter ticked, a channel newly made the selected one (from the piano roll, a
/// plugin window, the playlist...) that the display filter hides switches the filter to its group, else to Unsorted
/// (Haze's design). A filter picked by hand stays until the selected channel changes. Returns whether it
/// switched.
pub fn filter_tick(s: &mut State) -> bool {
    let r = s.selected_channel;
    if s.rack.filter_seen == Some(r) {
        return false;
    }
    s.rack.filter_seen = Some(r);
    if !s.rack.opts.contains(AUTO_FILTER)
        || r >= s.session.project.channels.len()
        || in_filter(&s.session, r)
    {
        return false;
    }
    let f = s.session.project.channels[r]
        .rack
        .group
        .and_then(|i| rack_group(&s.session.project, i))
        .map_or(Filter::Unsorted, Filter::Group);
    show_filter(s, f);
    autosize(s);
    true
}

/// Every tick, with whether playback runs: on a start or a stop, with Focus selected channel on playback ticked, the
/// highest selected channel scrolls into view (§17). Returns whether the rack scrolled.
pub fn focus_tick(s: &mut State, playing: bool) -> bool {
    if s.rack.played == playing {
        return false;
    }
    s.rack.played = playing;
    match s.rack.sel.first() {
        Some(&r) if s.rack.opts.contains(FOCUS_ON_PLAY) => scroll_to_row(s, r),
        _ => false,
    }
}

/// Scrolls the rack the least that shows row `r` whole (nothing when the display filter hides it). Returns whether it
/// scrolled.
pub fn scroll_to_row(s: &mut State, r: usize) -> bool {
    use crate::views::rack::{content_h, layout, panel, rect, ROW_H};
    let rows = layout(s);
    let Some(i) = rows.iter().position(|p| p.row == r) else {
        return false;
    };
    let view_h = panel(rect(s)).h;
    // The row's band in content pixels, as `views::rack::row_at` hits it; the first and last rows take the padding.
    let band = rows[i].top - 2.0 - (ROW_H - 22.0) / 2.0;
    let top = if i == 0 { 0.0 } else { band };
    let bottom = if i + 1 == rows.len() {
        content_h(s)
    } else {
        band + rows[i].pitch()
    };
    let now = s.rack_scroll;
    let to = if top < now {
        top
    } else if bottom > now + view_h {
        (bottom - view_h).min(top)
    } else {
        now
    };
    s.rack_scroll = to.max(0.0);
    to != now
}

/// Whether the rows show their loop boxes: in loop mode, or with Always show advanced controls ticked (§15).
pub fn loop_boxes(s: &State) -> bool {
    loop_mode(&s.session) || s.rack.opts.contains(ALWAYS_ADVANCED)
}

/// Whether step `k` of channel `ch` has a note (a note anywhere inside the step counts); a muted note, which a removed
/// step leaves with Mute removed steps on, does not.
pub fn step_on(notes: &[Note], ch: u16, k: u32, ps: u32) -> bool {
    notes
        .iter()
        .any(|n| n.channel == ch && n.position / ps == k && !n.muted())
}

/// Cut / Copy (§11): rows `rows`' notes of the pattern go to the clipboard, a row each, in rack order.
pub(super) fn copy_rows(s: &mut State, rows: &[usize]) {
    if !rows.is_empty() {
        s.rack.clipboard = Some(rows.iter().map(|&r| row_notes(&s.session, r)).collect());
    }
}

/// Cut (§11): copies rows `rows`, then clears their notes of the pattern (one undo step).
pub(super) fn cut_rows(s: &mut State, rows: &[usize]) {
    if rows.is_empty() {
        return;
    }
    copy_rows(s, rows);
    set_rows_notes(s, rows.iter().map(|&r| (r, Vec::new())).collect());
}

/// Paste (§11): the clipboard's first row replaces row `r`'s notes of the pattern, the next ones those of the rows shown
/// below it, in order; rows past the last one shown are left out (one undo step).
pub(super) fn paste_at(s: &mut State, r: usize) {
    let Some(rows) = s.rack.clipboard.clone() else {
        return;
    };
    let shown = shown(&s.session);
    let below = shown
        .iter()
        .position(|&x| x == r)
        .map_or(vec![r], |i| shown[i..].to_vec());
    // The pasted notes are new ones (the copied ones may still be there).
    let fresh = |notes: Vec<Note>| {
        notes
            .into_iter()
            .map(|n| Note {
                id: model::Id::NONE,
                ..n
            })
            .collect()
    };
    set_rows_notes(
        s,
        below
            .into_iter()
            .zip(rows)
            .map(|(to, notes)| (to, fresh(notes)))
            .collect(),
    );
}

/// Turn step `k` of row `r` on or off.
/// A press's step and the drag's after it are one undo step, "Step seq edit" (`Run::Steps`).
pub fn set_step(s: &mut State, r: usize, k: u32, on: bool) {
    let mute = s.rack.opts.contains(MUTE_REMOVED);
    crate::mixer::track_ids(s);
    let Some(channel) = ch_id(s, r) else { return };
    let set = move |_: &State, pattern| {
        vec![Command::SetStep {
            pattern,
            channel,
            step: k,
            on,
            mute,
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

/// Toggle step `k` of row `r`; returns its new state (§9).
pub fn toggle_step(s: &mut State, r: usize, k: u32) -> bool {
    let on = !ch_index(&s.session, r).is_some_and(|ch| {
        s.session
            .project
            .pattern(s.pattern())
            .is_some_and(|p| step_on(&p.notes, ch, k, per_step(&s.session)))
    });
    set_step(s, r, k, on);
    on
}

// ---------------------------------------------------------------------------------------------------------
// Channel edits

/// Put row `r` into the filter group `name` and show that group (ADD > Audio clip / Automation clip, spec:
/// ui/add-clip-channels.md §1-3). A missing group is made, before "Unsorted" in the file's order.
pub fn join_group(s: &mut State, r: usize, name: &str) {
    groups_edit(s, |p| {
        let g = match p.groups.iter().position(|g| g == name) {
            Some(g) => g as u32,
            None => {
                let u = unsorted_at(p);
                insert_group(p, u.or(Some(p.groups.len())), name)
            }
        };
        put_in_group(p, [r], Some(g));
        p.current_group = Some(g);
    });
    autosize(s);
}

/// Color selected > Gradient: from the first selected channel's colour to the last one's (a hue sweep when they
/// match or have none; Haze's version of FL's gradient dialog).
pub fn gradient(s: &mut State) -> Option<String> {
    let rows: Vec<usize> = s
        .rack
        .sel
        .iter()
        .copied()
        .filter(|&r| r < s.session.project.channels.len())
        .collect();
    if rows.len() < 2 {
        return None;
    }
    let (a, b) = (
        s.session.project.channels[rows[0]].color,
        s.session.project.channels[*rows.last().expect("len >= 2")].color,
    );
    let colors = gradient_colors(a, b, rows.len());
    set_colors(s, &rows, colors.into_iter().map(|c| Some(c.for_channel())))
}

/// Rows `rows` get random colours, `salt` added to each row's own number (`edit::rack::random_color_of`).
pub(super) fn random_colors(s: &mut State, rows: &[usize], salt: u64) -> Option<String> {
    let colors: Vec<Option<Rgb>> = rows
        .iter()
        .map(|&r| Some(random_color_of(r as u64 + salt)))
        .collect();
    set_colors(s, rows, colors)
}

/// `k` (2 or more) colours from `a` to `b`, or a hue sweep when they match or either is missing (`gradient`; the
/// mixer's Gradient color... too).
pub fn gradient_colors(a: Option<Rgb>, b: Option<Rgb>, k: usize) -> Vec<Rgb> {
    let n = (k.max(2) - 1) as f32;
    (0..k)
        .map(|i| {
            let t = i as f32 / n;
            match (a, b) {
                (Some(a), Some(b)) if a != b => {
                    let l = |x: u8, y: u8| {
                        (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8
                    };
                    Rgb::new(l(a.r, b.r), l(a.g, b.g), l(a.b, b.b))
                }
                _ => crate::playlist::hsl_rgb(300.0 * t, 0.35, 0.45),
            }
        })
        .collect()
}

/// Ctrl / Alt + click on a LED (§10): solo this channel; the same click again on the soloed channel unmutes all, or,
/// with "Restore previous state after solo" on, puts back the states from before the first solo (a solo moved to
/// another channel keeps them; spec: ui/settings-choices.md "Miscellaneous"). Locked channels keep their state.
pub fn solo(s: &mut State, r: usize) {
    let on = solo_now(s, r);
    set_on(s, on.into_iter().enumerate());
}

/// The undo step of a channel muted, soloed or switched on or off: a knob tweak's, as in FL (none with "Undo knob
/// tweaks" off).
pub const MUTE_SOLO: &str = crate::midi_notes::MUTE_SOLO;

/// The ON switch of a channel's plugin window: the channel on or off, a mute and solo step.
pub fn toggle_on(s: &mut State, row: usize) {
    toggle_mute(s, row);
}

/// Which channels a solo click on row `r` leaves on, row by row.
pub(super) fn solo_now(s: &mut State, r: usize) -> Vec<bool> {
    let locked: BTreeSet<usize> = locked_rows(&s.session.project);
    let soloed_now = solo_of(&s.session, r);
    // A solo still in effect (the last solo click's shape, untouched since) keeps the states saved when it started.
    let in_solo = s.rack.soloed.is_some_and(|a| solo_of(&s.session, a));
    if !soloed_now && !in_solo {
        s.rack.pre_solo = Some(
            s.session
                .project
                .channels
                .iter()
                .map(|c| c.enabled)
                .collect(),
        );
    }
    let back = if soloed_now {
        s.rack
            .pre_solo
            .take()
            .filter(|_| in_solo && crate::prefs::check(&crate::prefs::RESTORE_AFTER_SOLO))
    } else {
        None
    };
    let on = s
        .session
        .project
        .channels
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if locked.contains(&i) {
                c.enabled || i == r
            } else if let Some(b) = &back {
                b.get(i).copied().unwrap_or(true)
            } else {
                i == r || soloed_now
            }
        })
        .collect();
    s.rack.soloed = (!soloed_now).then_some(r);
    on
}
