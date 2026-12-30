// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The rows whose mute state is locked (Lock active/mute state, event 32): solos leave them as they are.
pub fn locked_rows(p: &model::Project) -> BTreeSet<usize> {
    p.channels
        .iter()
        .enumerate()
        .filter(|(_, c)| c.rack.locked)
        .map(|(r, _)| r)
        .collect()
}

/// The zipped rows (Zip selected, Unzip all, "Auto-collapse empty channels"; event 15): no undo step, as in FL, but an
/// unsaved change (`ui/undo-steps.md`); an undo or redo of another step leaves them as they are.
pub fn zipped_rows(p: &model::Project) -> BTreeSet<usize> {
    p.channels
        .iter()
        .enumerate()
        .filter(|(_, c)| c.rack.zipped)
        .map(|(r, _)| r)
        .collect()
}

pub fn toggle_mute(s: &mut State, r: usize) {
    if let Some(on) = s.session.project.channels.get(r).map(|c| !c.enabled) {
        set_on(s, [(r, on)]);
    }
}

/// Lock active / mute state on row `r` on or off: no step, as in FL (an undo leaves the lock as it is).
pub fn lock(s: &mut State, r: usize) -> Option<String> {
    crate::mixer::track_ids(s);
    let on = !is_locked(&s.session, r);
    let c = set_channel!(s, r, locked: on)?;
    crate::control_ui::run(s, vec![c]).err()
}

/// Row `r`'s channel on mixer track `t` (an insert number), one step, "Channel mixer track"; with `run`, a wheel's or
/// drag's notches join one step. Knob-like: no step while Undo knob tweaks is off.
pub fn set_mixer_track(
    s: &mut State,
    r: usize,
    t: u16,
    run: Option<crate::history::Run>,
) -> Option<String> {
    crate::mixer::track_ids(s);
    let track = s
        .session
        .project
        .mixer
        .iter()
        .find(|m| m.index == t)
        .map(|m| m.id.0)?;
    let c = set_channel!(s, r, track: track)?;
    crate::control_ui::knob_command(s, MIXER_TRACK, run, vec![c]).err()
}

/// Set swing mix for selected (§17): each selected channel's share of the main swing, 0..1 (channel event 97, 0..128;
/// spec: audio/swing.md).
pub fn swing_selected(s: &mut State, mix: f32) -> Option<String> {
    let mix = f64::from(mix.clamp(0.0, 1.0));
    let rows: Vec<usize> = s.rack.sel.iter().copied().collect();
    set_rows(s, SETTINGS, &rows, |s, r| set_channel!(s, r, swing: mix))
}

/// Transpose the selected channels' notes of the current pattern.
pub fn transpose_selected(s: &mut State, semis: i32) -> Option<String> {
    crate::mixer::track_ids(s);
    if s.session.project.patterns.iter().any(|p| p.id.is_none()) {
        crate::control_ui::settle_ids(s);
    }
    let channels: Vec<u32> = s.rack.sel.iter().filter_map(|&r| ch_id(s, r)).collect();
    let pattern = s.session.project.pattern(s.pattern().max(1))?.id.0;
    if channels.is_empty() {
        return None;
    }
    apply(
        s,
        "Transpose",
        vec![Command::TransposePattern {
            pattern,
            semitones: semis,
            channels,
        }],
    )
}

/// Window height for Auto resize (§17): Minimum = fit the shown rows; Maximum = down to the screen bottom.
pub fn auto_height(s: &State) -> Option<f32> {
    let fit = 96.0 + crate::views::rack::rows_h(s).max(crate::views::rack::ROW_H);
    let room = (s.screen.1 - s.wins[3].rect.y - 4.0).max(crate::views::rack::MIN_H);
    match s.rack.auto_resize {
        AutoResize::Off => None,
        AutoResize::Min => Some(fit.min(room)),
        AutoResize::Max => Some(room),
    }
}

/// Apply Auto resize after the shown rows changed.
pub fn autosize(s: &mut State) {
    if let Some(h) = auto_height(s) {
        s.wins[3].rect.h = h.max(crate::views::rack::MIN_H);
    }
}

/// Keep the step count when a column left of the steps changes width (§17: the window width follows).
pub fn relayout(s: &mut State, f: impl FnOnce(&mut State)) {
    let before = crate::views::rack::base_w(s);
    f(s);
    let after = crate::views::rack::base_w(s);
    s.wins[3].rect.w = (s.wins[3].rect.w + after - before).max(crate::views::rack::min_w(s));
}

// ---------------------------------------------------------------------------------------------------------
// Renumbering (delete, clone, move, sort)

/// `remap_ui`'s part in the interface: the rack's state, the selections and the plugin window follow their rows.
pub fn remap_view(s: &mut State, map: &[Option<usize>]) {
    let m = |r: usize| map.get(r).copied().flatten();
    let len = s.session.project.channels.len().max(1);
    s.rack.remap(&m);
    let keep = |r: usize| m(r).unwrap_or(r.min(len - 1));
    s.selected_channel = keep(s.selected_channel);
    if m(s.plugin_channel).is_none() {
        s.hide(Win::Plugin);
    }
    s.plugin_channel = keep(s.plugin_channel);
    s.piano.clear_selection();
    s.playlist.sel.clear();
    s.playlist.hover_clip = None;
    if s.rack.sel.is_empty() && !s.session.project.channels.is_empty() {
        s.rack.select_only(s.selected_channel);
    }
    // The event editor follows its channel; a channel that goes closes it.
    match model::target::moved_channel(s.events.target, |c| m(usize::from(c)).map(|r| r as u16)) {
        Some(t) => s.events.target = t,
        None => s.hide(Win::Events),
    }
    // The container window of a channel's container follows its channel, and the palette's row its row; a row that
    // goes closes them.
    let (r, k) = s.container.at;
    if k == crate::container::CHANNEL {
        match m(usize::from(r)) {
            Some(n) => s.container.at = (n as u16, k),
            None => s.hide(Win::Container),
        }
    }
    use crate::plugin_menu::Target as Pick;
    match s.palette.target {
        Pick::Gen(Some(r)) | Pick::Replace(r) => match m(r) {
            Some(n) => {
                s.palette.target = if matches!(s.palette.target, Pick::Replace(_)) {
                    Pick::Replace(n)
                } else {
                    Pick::Gen(Some(n))
                }
            }
            None => s.hide(Win::PluginPalette),
        },
        _ => {}
    }
    // The playlist's Draw source and its clip brush follow their channel; a channel that goes takes them.
    let follow = |c: model::ClipSource| match c {
        model::ClipSource::Channel(ch) => {
            m(usize::from(ch)).map(|r| model::ClipSource::Channel(r as u16))
        }
        c => Some(c),
    };
    s.playlist.source = s.playlist.source.and_then(follow);
    s.playlist.brush = s.playlist.brush.and_then(|c| {
        Some(model::Clip {
            source: follow(c.source)?,
            ..c
        })
    });
    autosize(s);
}

/// Clone rows (§18): each copy goes right below its channel, named "<name> #2", same settings and mixer track,
/// no steps; the hosted instrument is copied with its state (`Command::CloneChannel`). One step; the clones become the
/// selection.
pub fn clone_rows(app: &mut App, rows: &[usize]) {
    let s = &mut app.state;
    crate::mixer::track_ids(s);
    let rows: BTreeSet<usize> = rows
        .iter()
        .copied()
        .filter(|&r| r < s.session.project.channels.len())
        .collect();
    let commands: Vec<Command> = rows
        .iter()
        .filter_map(|&r| ch_id(s, r))
        .map(|channel| Command::CloneChannel {
            channel,
            at_end: false,
        })
        .collect();
    if commands.is_empty() {
        return;
    }
    let made = match crate::control_ui::command(s, "Clone channel", None, commands) {
        Ok(r) => r,
        Err(e) => {
            s.message = Some(e);
            return;
        }
    };
    let ids: Vec<u32> = made
        .iter()
        .filter_map(|v| v["channel"].as_u64())
        .map(|id| id as u32)
        .collect();
    let new_rows: Vec<usize> = s
        .session
        .project
        .channels
        .iter()
        .enumerate()
        .filter(|(_, c)| ids.contains(&c.id.0))
        .map(|(r, _)| r)
        .collect();
    s.rack.sel = new_rows.iter().copied().collect();
    if let Some(&last) = new_rows.last() {
        s.selected_channel = last;
    }
    s.message = Some(if new_rows.len() == 1 {
        format!("Cloned as {}", channel_name(&s.session, new_rows[0]))
    } else {
        format!("Cloned {} channels", new_rows.len())
    });
}

/// Ask before deleting rows (§18: "The selected channel is about to be deleted.").
pub fn ask_delete(s: &mut State, rows: Vec<usize>) {
    s.rack.purging = false;
    if rows.is_empty() {
        return;
    }
    if rows.len() >= s.session.project.channels.len() {
        s.message = Some("A project keeps at least one channel".into());
        return;
    }
    // Its Manage messages entry off: as if Ok was pressed; `run` deletes them (spec: ui/settings-choices.md "Hints and
    // warnings: Manage messages and Project data size warning (2026-10-16)").
    if !crate::messages::on(&crate::messages::DELETE_CHANNEL) {
        s.rack.delete_now = Some(rows);
        return;
    }
    s.rack.pending_delete = Some(rows);
    crate::patterns::open_confirm(s);
}

/// Purge unused audio clips: the unused audio-clip channels go, after the delete confirmation; one undo step
/// (`delete_rows`; spec: ui/unused-channels.md §4).
pub fn ask_purge(s: &mut State) -> Option<String> {
    let rows: Vec<usize> = unused(&s.session)
        .into_iter()
        .filter(|&r| s.session.project.channels[r].kind == ChannelKind::AudioClip)
        .collect();
    if rows.is_empty() {
        return Some("No unused audio clips".into());
    }
    ask_delete(s, rows);
    s.rack.purging = s.rack.pending_delete.is_some();
    None
}

/// Delete rows `rows` as one undo step: the channels, their notes and clips go (`Command::DeleteChannel`; their hosted
/// instruments come back with an undo, `control::host`).
pub fn delete_step(app: &mut App, rows: &[usize]) {
    let s = &mut app.state;
    crate::mixer::track_ids(s);
    let commands: Vec<Command> = rows
        .iter()
        .filter_map(|&r| ch_id(s, r))
        .map(|channel| Command::DeleteChannel { channel })
        .collect();
    if let Some(e) = apply(s, crate::history::DELETE_CHANNEL, commands) {
        s.message = Some(e);
        return;
    }
    let first = rows.iter().copied().min().unwrap_or(0);
    let r = first.min(s.session.project.channels.len().saturating_sub(1));
    s.rack.select_only(r);
    s.selected_channel = r;
    s.message = Some(if rows.len() == 1 {
        "Deleted the channel".into()
    } else {
        format!("Deleted {} channels", rows.len())
    });
}

/// The rows in a new order (`order`: the old rows top to bottom, each once) by `Command::MoveChannel`, one step named
/// `name`; none when the order is the same.
pub(super) fn reorder_step(s: &mut State, name: &'static str, order: &[usize]) -> Option<String> {
    crate::mixer::track_ids(s);
    let want: Vec<u32> = order.iter().filter_map(|&r| ch_id(s, r)).collect();
    let mut now: Vec<u32> = s.session.project.channels.iter().map(|c| c.id.0).collect();
    if want.len() != now.len() {
        return None;
    }
    let mut commands = Vec::new();
    for (row, &id) in want.iter().enumerate() {
        if now[row] != id {
            let from = now.iter().position(|&x| x == id)?;
            let c = now.remove(from);
            now.insert(row, c);
            commands.push(Command::MoveChannel { channel: id, row });
        }
    }
    if commands.is_empty() {
        return None;
    }
    apply(s, name, commands)
}

/// Move a channel to a boundary in the original row order. One gesture records one undo step.
pub fn move_to(s: &mut State, from: usize, boundary: usize) -> Option<String> {
    let n = s.session.project.channels.len();
    if from >= n || boundary > n {
        return Some("The channel is no longer available".into());
    }
    let mut order: Vec<_> = (0..n).collect();
    order.remove(from);
    order.insert(boundary.saturating_sub(usize::from(from < boundary)), from);
    reorder_step(s, MOVE, &order)
}

/// The order (old rows top to bottom) that moves the rows in `sel` one row up (`dir` -1) or down (+1), the others
/// making room; `None` when one of them is at the edge already.
pub(super) fn moved_order(n: usize, sel: &BTreeSet<usize>, dir: i32) -> Option<Vec<usize>> {
    if sel.is_empty() || (dir < 0 && sel.contains(&0)) || (dir > 0 && sel.contains(&(n - 1))) {
        return None;
    }
    let mut order: Vec<usize> = (0..n).collect();
    if dir < 0 {
        for i in 1..n {
            if sel.contains(&order[i]) && !sel.contains(&order[i - 1]) {
                order.swap(i, i - 1);
            }
        }
    } else {
        for i in (0..n - 1).rev() {
            if sel.contains(&order[i]) && !sel.contains(&order[i + 1]) {
                order.swap(i, i + 1);
            }
        }
    }
    Some(order)
}

/// Move the selected channels one row up (`dir` -1) or down (+1), one step, "Move channel".
pub fn move_selected(app: &mut App, dir: i32) -> Option<String> {
    let s = &mut app.state;
    let order = moved_order(s.session.project.channels.len(), &s.rack.sel, dir)?;
    reorder_step(s, MOVE, &order)
}

/// The undo step of channels moved or sorted.
pub(super) const MOVE: &str = "Move channel";

/// Shift+wheel over channel `r`'s name button (§13): it becomes the only selected channel and moves one row per notch,
/// up for `notches` > 0. While the mouse stays still, more notches move the same channel, which has left the cursor.
pub fn wheel_move(app: &mut App, r: usize, notches: i32) {
    let at = app.mouse;
    let r = match app.state.rack.wheel_grab {
        Some((g, m)) if m == at && g < app.state.session.project.channels.len() => g,
        _ => r,
    };
    app.state.rack.select_only(r);
    // A "Move channel" step, as the menu's and Alt+Up / Down's moves are: the notches' moves made one order.
    let n = app.state.session.project.channels.len();
    let (mut order, mut pos): (Vec<usize>, usize) = ((0..n).collect(), r);
    for _ in 0..notches.unsigned_abs() {
        let Some(o) = moved_order(n, &BTreeSet::from([pos]), -notches.signum()) else {
            break;
        };
        pos = o.iter().position(|&x| x == pos).unwrap_or(pos);
        order = o.iter().map(|&x| order[x]).collect();
    }
    let s = &mut app.state;
    if let Some(e) = reorder_step(s, MOVE, &order) {
        s.message = Some(e);
    }
    let now = app.state.rack.sel.first().copied().unwrap_or(r);
    app.state.rack.wheel_grab = Some((now, at));
}

pub fn sort(app: &mut App, by: SortBy) -> Option<String> {
    let s = &app.state;
    let mut order: Vec<usize> = (0..s.session.project.channels.len()).collect();
    let ch = |r: usize| &s.session.project.channels[r];
    match by {
        SortBy::Color => order.sort_by_key(|&r| {
            ch(r).color.map_or(u32::MAX, |c| {
                u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)
            })
        }),
        SortBy::Name => order.sort_by_key(|&r| channel_name(&s.session, r).to_lowercase()),
        SortBy::Track => order.sort_by_key(|&r| ch(r).mixer_track),
        SortBy::Type => order.sort_by_key(|&r| match ch(r).kind {
            ChannelKind::Sampler => 0,
            ChannelKind::Plugin => 1,
            ChannelKind::Layer => 2,
            ChannelKind::AudioClip => 3,
            ChannelKind::Automation => 4,
            ChannelKind::Other(k) => 5 + u32::from(k),
        }),
    }
    reorder_step(&mut app.state, MOVE, &order)
}

// ---------------------------------------------------------------------------------------------------------
// Name boxes

pub fn box_text(s: &State, b: RBox) -> String {
    match b {
        RBox::Channel(r) => channel_name(&s.session, r),
        RBox::GroupSel | RBox::NewGroup => {
            format!("Group {}", groups(&s.session.project).len() + 1)
        }
        RBox::RenameGroup(g) => groups(&s.session.project)
            .get(g)
            .map(|g| g.name.clone())
            .unwrap_or_default(),
        RBox::Transpose | RBox::ColorSel => String::new(),
        RBox::NameWidth => s.rack.name_pct.to_string(),
        RBox::SwingMix => {
            let r = s.rack.sel.first().copied().unwrap_or(s.selected_channel);
            s.session
                .project
                .channels
                .get(r)
                .map_or(String::new(), |c| {
                    format!("{}", (c.misc.swing * 100.0).round())
                })
        }
    }
}

pub fn box_caption(s: &State, b: RBox) -> String {
    match b {
        RBox::Channel(r) => {
            format!(
                "Channel #{} name",
                s.session
                    .project
                    .channels
                    .get(r)
                    .map_or(r + 1, |c| usize::from(c.index) + 1)
            )
        }
        RBox::GroupSel | RBox::NewGroup | RBox::RenameGroup(_) => "Filter group name".into(),
        RBox::Transpose => "Semitones".into(),
        RBox::SwingMix => "Swing mix (%)".into(),
        RBox::NameWidth => "Channel button width (%)".into(),
        RBox::ColorSel => format!("Color of {} channel(s)", s.rack.sel.len()),
    }
}

pub fn box_accept(s: &mut State, b: RBox, text: &str) {
    let text = text.trim();
    match b {
        RBox::Channel(r) => {
            let name = text.to_string();
            if let Some(e) = set_rows(
                s,
                "Channel name",
                &[r],
                |s, r| set_channel!(s, r, name: name.clone()),
            ) {
                s.message = Some(e);
            }
        }
        RBox::GroupSel | RBox::NewGroup if !text.is_empty() => {
            let members = if b == RBox::GroupSel {
                s.rack.sel.clone()
            } else {
                BTreeSet::new()
            };
            add_group(s, text, &members);
        }
        RBox::RenameGroup(g) if !text.is_empty() => groups_edit(s, |p| {
            if let Some(n) = file_group(p, g).and_then(|i| p.groups.get_mut(i as usize)) {
                *n = text.to_string();
            }
        }),
        RBox::Transpose => {
            if let Ok(v) = text.trim_start_matches('+').parse::<i32>() {
                s.message = transpose_selected(s, v).or(s.message.take());
            }
        }
        RBox::SwingMix => {
            if let Ok(v) = text.trim_end_matches('%').trim().parse::<f32>() {
                s.message = swing_selected(s, v / 100.0).or(s.message.take());
            }
        }
        // The range the dots drag gives.
        RBox::NameWidth => {
            if let Ok(v) = text.trim_end_matches('%').trim().parse::<f32>()
                && v.is_finite()
            {
                relayout(s, |s| {
                    s.rack.name_pct =
                        v.round().clamp(NAME_PCT_MIN as f32, NAME_PCT_MAX as f32) as u32
                });
            }
        }
        _ => {}
    }
}

/// A swatch picked in the rack's name box `b`: the row's colour, or Color selected ▸ All...'s every selected channel
/// (and that box closes). One step.
pub fn box_color(s: &mut State, b: RBox, col: Rgb) -> Option<String> {
    let rows: Vec<usize> = match b {
        RBox::Channel(r) => vec![r],
        RBox::ColorSel => {
            s.pat_ui.name_box = None;
            s.rack.sel.iter().copied().collect()
        }
        _ => return None,
    };
    crate::mixer::track_ids(s);
    let commands = rows
        .into_iter()
        .filter_map(|row| {
            let mut command =
                set_channel!(s, row, color: color_text(Some(col)).unwrap_or_default())?;
            if let Command::SetChannel { exact_color, .. } = &mut command {
                *exact_color = true;
            }
            Some(command)
        })
        .collect();
    apply(s, COLOR, commands)
}

/// Open a rack name box at `at`.
pub fn open_box(s: &mut State, b: RBox, at: (f32, f32)) {
    crate::patterns::open_name_box(s, crate::patterns::BoxTarget::Rack(b), at);
}
