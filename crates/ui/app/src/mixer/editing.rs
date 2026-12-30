// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Undo step names of the mixer's edits.
pub(super) const ROUTING: &str = "Mixer routing";
pub(super) const INSERT: &str = "Insert mixer track";
pub(super) const SLOT: &str = "Effect slot";

/// The mixer tracks and channels have their ids, for commands (a track just added gets its own on the next tick). Only then: a
/// settle gives ids to everything new, and something about to go would take one.
pub fn track_ids(s: &mut State) {
    let p = &s.session.project;
    if p.mixer.iter().any(|m| m.id.is_none()) || p.channels.iter().any(|c| c.id.is_none()) {
        crate::control_ui::settle_ids(s);
    }
}

/// Track `t`'s id, for a command.
pub(super) fn id_of(s: &State, t: u16) -> Option<u32> {
    track(&s.session, t).map(|m| m.id.0)
}

/// The interface's edit made of `commands`: one undo step named `name` (none when nothing changed); the error as the
/// message when they can't be applied.
pub(super) fn apply(s: &mut State, name: &'static str, commands: Vec<Command>) -> Option<String> {
    crate::control_ui::command(s, name, None, commands).err()
}

/// Changes that make no undo step (a mute light, a solo).
pub(super) fn apply_quietly(s: &mut State, commands: Vec<Command>) {
    let _ = crate::control_ui::run(s, commands);
}

/// The commands that route track `from` to `to` only: its other routes and sends go.
pub(super) fn unroute_all(s: &State, from: u16, keep: Option<u16>) -> Vec<Command> {
    let Some(m) = track(&s.session, from) else {
        return Vec::new();
    };
    let mut dests: Vec<u16> = m
        .routes
        .iter()
        .copied()
        .chain(m.send_levels.iter().map(|l| l.0))
        .filter(|&d| Some(d) != keep)
        .collect();
    dests.sort_unstable();
    dests.dedup();
    dests
        .into_iter()
        .filter_map(|d| {
            Some(Command::SetSend {
                from: id_of(s, from)?,
                to: id_of(s, d)?,
                level: None,
            })
        })
        .collect()
}

pub const LAYOUTS: [&str; 8] = [
    "Compact",
    "Compact 2",
    "Compact alt",
    "Wide",
    "Wide 2",
    "Wide 3",
    "Wide alt",
    "Extra large",
];
/// Index of "Wide" (the default layout).
pub const WIDE: u8 = 3;
/// Indices of "Wide 2" and "Wide 3": Wide's strip, wider (`views::mixer::layout_strip_w`).
pub const WIDE_2: u8 = 4;
pub const WIDE_3: u8 = 5;
/// Index of "Wide alt": Wide with the meter to the left of the fader.
pub const WIDE_ALT: u8 = 6;

/// The setting that keeps the layout combo's choice for the next start, by its name (Haze's own).
pub(super) const LAYOUT_KEY: &str = "mixer_layout";

/// The layout chosen last, if it is one that is drawn; Wide otherwise.
pub(super) fn saved_layout() -> u8 {
    crate::prefs::text(LAYOUT_KEY)
        .and_then(|name| LAYOUTS.iter().position(|l| *l == name))
        .map(|i| i as u8)
        .filter(|&l| crate::views::mixer::layout_strip_w(l).is_some())
        .unwrap_or(WIDE)
}

/// Audio-time history for the waveform display.
pub const WAVE_LEN: usize = 4096;
pub const WAVE_SECONDS: f64 = 4.0;

/// The current track first, then the other selected ones.
pub fn selected(s: &State) -> Vec<u16> {
    let mut v = vec![s.selected_mixer];
    v.extend(
        s.mixer
            .sel
            .iter()
            .copied()
            .filter(|&t| t != s.selected_mixer),
    );
    v
}

pub fn is_selected(s: &State, n: u16) -> bool {
    s.selected_mixer == n || s.mixer.sel.contains(&n)
}

/// Whether track `n` is one of several selected: a press on its fader keeps the selection (spec: ui/mixer.md §2, §4).
pub fn in_group(s: &State, n: u16) -> bool {
    is_selected(s, n) && selected(s).len() > 1
}

/// The selected tracks' levels for a press on a selected fader: the ones kept since the selection was made, or the
/// faders as they are when something else has moved one since the last drag (the wheel, Ctrl+Z, automation).
pub fn group_levels(s: &mut State) -> Vec<(u16, f64)> {
    let mut sel = selected(s);
    sel.sort_unstable();
    if !s.mixer.faders.holds(&s.session, &sel) {
        let levels = sel.iter().map(|&t| (t, volume(&s.session, t))).collect();
        s.mixer.faders = FaderGroup {
            levels,
            moved: None,
            shifted: None,
        };
    }
    s.mixer.faders.levels.clone()
}

/// Where a selected fader goes in a group drag: from `other`, its kept level, by the same number of dB as the pressed
/// fader is from its own kept level `level` at `v`, held to the fader's range. At `v` = `level` it is exactly `other`. A
/// fader at -INF stays there. Moved up from a `level` of -INF, which is no number of dB, the others go to the top, as FL's
/// do (spec: ui/mixer.md §4).
pub fn group_fader(other: f64, level: f64, v: f64) -> f64 {
    use engine::laws::{fader_gain, fader_of_gain};
    if v == level || other <= 0.0 {
        return other;
    }
    if level <= 0.0 {
        return 1.0;
    }
    fader_of_gain(fader_gain(other) * fader_gain(v) / fader_gain(level))
}

/// Every slot's name typed in Haze, by (track, slot).
#[cfg(test)]
pub fn slot_names_of(p: &model::Project) -> HashMap<(u16, u8), String> {
    p.mixer
        .iter()
        .flat_map(|m| {
            m.slot_names
                .iter()
                .enumerate()
                .filter_map(move |(k, n)| Some(((m.index, k as u8), n.clone()?)))
        })
        .collect()
}

/// Every slot's colour, by (track, slot).
#[cfg(test)]
pub fn slot_colors_of(p: &model::Project) -> HashMap<(u16, u8), Rgb> {
    p.mixer
        .iter()
        .flat_map(|m| {
            m.slot_colors
                .iter()
                .enumerate()
                .filter_map(move |(k, c)| Some(((m.index, k as u8), (*c)?)))
        })
        .collect()
}

/// Tesla's "For" index of 5 minutes (Edison's menu: Forever, 1, 3, 5 minutes, ...), the audio logger's length.
pub(super) const AUDIO_LOG_5_MINUTES: u8 = 3;

/// The question before Remove all (audio editor) instances.
pub(super) fn remove_question(n: usize) -> String {
    match n {
        1 => "Remove 1 audio editor? Its audio is lost.".into(),
        n => format!("Remove {n} audio editors? Their audio is lost."),
    }
}

/// "Volume: 100%  0.0dB  1.00" (§4); `label` = "Volume" or "To Bus 3".
pub fn level_text(label: &str, v: f64) -> String {
    let g = engine::laws::fader_gain(v);
    let db = if g > 0.0 {
        format!("{:.1}dB", 20.0 * g.log10())
    } else {
        "-INFdB".into()
    };
    format!("{label}: {:.0}%  {db}  {g:.2}", v / 0.8 * 100.0)
}
