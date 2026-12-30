// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The track below the last one that has clips.
pub fn track_after_used(s: &State) -> u16 {
    clips(&s.session)
        .iter()
        .map(|c| c.track + 1)
        .max()
        .unwrap_or(0)
        .min(TRACKS - 1)
}

/// Create an automation clip for `target` (§8): a new type-5 channel named `name` (its colour from
/// `State::clip_colors`), two flat points at `value`,
/// a clip over the time selection, else `automation_span` (spec: plugins/plugin-parameters.md §5), on the first free
/// track below the last used one. The channel becomes the rack's only selected one, in the filter group "Automation"
/// with the filter on it, as the original's rack shows after every Create automation clip (spec: ui/channel-rack.md
/// §19, measured 2026-11-02).
pub fn create_automation(s: &mut State, tgt: u32, name: &str, value: f64) -> u16 {
    create_automation_over(s, tgt, name, value, None)
}

/// `create_automation` with the clip from tick `a` to `b`, on the first free track from `track` on, when `over` gives
/// them (Audio clip ▸ Automate, spec: ui/automation-targets.md §1).
pub fn create_automation_over(
    s: &mut State,
    tgt: u32,
    name: &str,
    value: f64,
    over: Option<(u32, u32, u16)>,
) -> u16 {
    let index = s
        .session
        .project
        .channels
        .iter()
        .map(|c| c.index + 1)
        .max()
        .unwrap_or(0);
    match create_automation_placed(s, tgt, name, value, over, None) {
        Ok(index) => index,
        Err(error) => {
            s.message = Some(error);
            index
        }
    }
}

/// Create the clip at the track and tick where a parameter was dropped.
pub fn create_automation_at(
    s: &mut State,
    tgt: u32,
    name: &str,
    value: f64,
    track: u16,
    tick: u32,
) -> Result<u16, String> {
    create_automation_placed(s, tgt, name, value, None, Some((track, tick)))
}

fn create_automation_placed(
    s: &mut State,
    tgt: u32,
    name: &str,
    value: f64,
    over: Option<(u32, u32, u16)>,
    at: Option<(u16, u32)>,
) -> Result<u16, String> {
    if at.is_some_and(|(track, _)| track >= TRACKS) {
        return Err(format!("playlist tracks are 1..={TRACKS}"));
    }
    // One undo step, "Create automation clip": the channel, its group and the filter, the clip and the control's start
    // value while "Initialize controls automatically" is on (spec: ui/settings-choices.md "Advanced: Initialize
    // controls automatically").
    let value = value.clamp(0.0, 1.0);
    let init = crate::init::automatic(&s.session.settings, tgt, value).is_some();
    crate::control_ui::settle_ids(s);
    crate::follow::keep_rack_view(s);
    let name = unique_channel_name(&s.session, name);
    let index = s
        .session
        .project
        .channels
        .iter()
        .map(|c| c.index + 1)
        .max()
        .unwrap_or(0);
    let (start, end) = match (over, s.playlist.range) {
        (Some((a, b, _)), _) => (a, b),
        (None, Some((r0, r1))) if r1 > r0 => (r0, r1),
        _ => automation_span(s),
    };
    let length = end - start;
    let a = at.map_or(start, |(_, tick)| tick);
    let b = a
        .checked_add(length)
        .ok_or("automation clip extends past the timeline")?;
    let beats = f64::from(length) / f64::from(ppq(&s.session));
    let points = flp::project::new_automation(index, tgt, value, beats)
        .points
        .iter()
        .map(crate::control::command::PointIn::of)
        .collect();
    // Spec: ui/settings-choices.md "Light mode and clip note colours (2026-10-16)" (`clip_colors`).
    let color = crate::control::command::color_text(Some(s.session.clip_colors.new_channel(index)));
    let first = vec![Command::AddChannel {
        name: Some(name),
        plugin: None,
        sample: None,
        track: None,
        kind: Some("automation".into()),
        color,
        target: Some(tgt),
        points,
        children: Vec::new(),
        state: None,
    }];
    let track = at.map_or_else(
        || free_track(s, over.map_or_else(|| track_after_used(s), |o| o.2), a, b),
        |v| v.0,
    );
    crate::control_ui::command_then(s, crate::history::CREATE_AUTOMATION, first, |s, r| {
        let id = r
            .first()
            .and_then(|v| v["channel"].as_u64())
            .map(|id| id as u32);
        let Some(row) = s
            .session
            .project
            .channels
            .iter()
            .position(|c| Some(c.id.0) == id)
        else {
            return Vec::new();
        };
        let mut v: Vec<Command> = crate::rack::join_group_cmd(s, row, "Automation")
            .into_iter()
            .collect();
        v.push(Command::AddClip {
            track: track + 1,
            position: a,
            length: Some(b - a),
            pattern: None,
            channel: id,
        });
        if init {
            v.push(Command::SetStartValue {
                target: tgt,
                value: Some(value),
            });
        }
        v
    })?;
    if let Some(row) = s
        .session
        .project
        .channels
        .iter()
        .position(|c| c.index == index)
    {
        s.selected_channel = row;
        s.rack.select_only(row);
    }
    if let Some(i) = clips(&s.session)
        .iter()
        .rposition(|c| c.source == ClipSource::Channel(index))
    {
        s.playlist.sel = vec![i];
    }
    s.playlist.source = Some(ClipSource::Channel(index));
    s.playlist.picker = PickKind::Automation;
    Ok(index)
}

/// Turn into automation clip (spec: ui/event-editor.md §5): an automation clip channel at the end of the rack named
/// `name` (made unique), linked to `target`, with `points`, in the rack group "Automation" and the playlist's clip
/// source, as ADD > Automation clip makes one; the control's events leave the selected pattern. One undo step.
/// Returns its rack row.
pub fn automation_channel(
    s: &mut State,
    target: u32,
    name: &str,
    points: Vec<model::AutoPoint>,
) -> usize {
    crate::control_ui::settle_ids(s);
    crate::follow::keep_rack_view(s);
    let name = unique_channel_name(&s.session, name);
    let index = s
        .session
        .project
        .channels
        .iter()
        .map(|c| c.index + 1)
        .max()
        .unwrap_or(0);
    let color = crate::control::command::color_text(Some(s.session.clip_colors.new_channel(index)));
    let points = points
        .iter()
        .map(crate::control::command::PointIn::of)
        .collect();
    let first = vec![Command::AddChannel {
        name: Some(name),
        plugin: None,
        sample: None,
        track: None,
        kind: Some("automation".into()),
        color,
        target: Some(target),
        points,
        children: Vec::new(),
        state: None,
    }];
    let n = s.pattern();
    let made = crate::control_ui::command_then(s, crate::events::TURN_INTO_CLIP, first, |s, r| {
        let id = r
            .first()
            .and_then(|v| v["channel"].as_u64())
            .map(|id| id as u32);
        let Some(row) = s
            .session
            .project
            .channels
            .iter()
            .position(|c| Some(c.id.0) == id)
        else {
            return Vec::new();
        };
        let mut v: Vec<Command> = crate::rack::join_group_cmd(s, row, "Automation")
            .into_iter()
            .collect();
        // The control's events leave the pattern: the clip drives it now.
        if let Some(p) = s
            .session
            .project
            .pattern(n)
            .filter(|p| p.controls.iter().any(|c| c.kind == target))
        {
            let kept = p.controls.iter().filter(|c| c.kind != target);
            let controls = kept
                .map(|c| crate::control::command::ControlIn {
                    position: c.position,
                    value: c.value,
                    channel: None,
                    param: None,
                    kind: Some(c.kind),
                    id: (c.id.0 != 0).then_some(c.id.0),
                })
                .collect();
            v.push(Command::SetControls {
                pattern: p.id.0,
                controls,
            });
        }
        v
    });
    if let Err(e) = made {
        s.message = Some(e);
    }
    s.playlist.source = Some(ClipSource::Channel(index));
    s.playlist.picker = PickKind::Automation;
    s.session
        .project
        .channels
        .iter()
        .position(|c| c.index == index)
        .unwrap_or(0)
}

/// Where a new automation clip goes without a time selection (spec: ui/settings-choices.md "Miscellaneous: seven
/// more checks, Default template and Startup project", "Create automation clips at the playback position"): from the
/// song position with the check on, from bar 1 with it off; to the song's end (the largest end of a clip that is not
/// muted, audio/song-structure.md) when that lies after the start, else for the current pattern's length.
pub fn automation_span(s: &State) -> (u32, u32) {
    let a = if crate::prefs::check(&crate::prefs::AUTOMATION_AT_PLAYBACK_POSITION) {
        s.session.song_pos
    } else {
        0
    };
    let end = clips(&s.session)
        .iter()
        .filter(|c| !c.muted)
        .map(|c| c.end())
        .max()
        .unwrap_or(0);
    let b = if end > a {
        end
    } else {
        a + source_len(&s.session, ClipSource::Pattern(s.pattern())).max(1)
    };
    (a, b)
}

/// ADD > Audio clip and ADD > Automation clip (spec: ui/add-clip-channels.md §3): a channel of `kind` at the end of
/// the rack named "Audio Clip" / "Automation Clip" (made unique), on the master, the only selected channel, in the
/// rack filter group "Audio" / "Automation" with the filter on it, and the playlist's clip source; no clip is
/// placed. An audio clip has no sample and the default stretch and declick settings; an automation clip has FL's
/// two default points and no target. One undo step. Returns the rack row.
pub fn add_clip_channel(s: &mut State, kind: ChannelKind) -> usize {
    let audio = kind == ChannelKind::AudioClip;
    let name = unique_channel_name(
        &s.session,
        if audio {
            "Audio Clip"
        } else {
            "Automation Clip"
        },
    );
    let color = (!audio).then(|| Rgb::new(0x5a, 0x74, 0x4c));
    let group = if audio { "Audio" } else { "Automation" };
    let row = add_kind_channel(
        s,
        if audio {
            "Add audio clip"
        } else {
            "Add automation clip"
        },
        if audio { "audio_clip" } else { "automation" },
        name,
        color,
        Vec::new(),
        Some(group),
    );
    s.selected_channel = row;
    s.rack.select_only(row);
    crate::rack::autosize(s);
    let index = s.session.project.channels.get(row).map_or(0, |c| c.index);
    s.playlist.source = Some(ClipSource::Channel(index));
    s.playlist.picker = if audio {
        PickKind::Audio
    } else {
        PickKind::Automation
    };
    row
}

/// A channel of kind `kind` (`Command::AddChannel`) named `name`, in filter group `group` (made when the project has
/// none, and shown), one step `step`; the rack's selection and the clip source before it go back with its undo
/// (`follow::RackView`). Its row.
pub(super) fn add_kind_channel(
    s: &mut State,
    step: &'static str,
    kind: &str,
    name: String,
    color: Option<Rgb>,
    children: Vec<u32>,
    group: Option<&str>,
) -> usize {
    let view = crate::follow::RackView::now(s);
    let c = Command::AddChannel {
        name: Some(name),
        plugin: None,
        sample: None,
        track: None,
        kind: Some(kind.into()),
        color: crate::control::command::color_text(color),
        target: None,
        points: Vec::new(),
        children,
        state: None,
    };
    let join = |s: &State, r: &[serde_json::Value]| -> Vec<Command> {
        let id = r.first().and_then(|v| v["channel"].as_u64()).unwrap_or(0) as u32;
        let row = s.session.project.channels.iter().position(|c| c.id.0 == id);
        group
            .zip(row)
            .and_then(|(g, row)| crate::rack::join_group_cmd(s, row, g))
            .into_iter()
            .collect()
    };
    let id = match crate::control_ui::command_then(s, step, vec![c], join) {
        Ok(r) => r.first().and_then(|v| v["channel"].as_u64()).unwrap_or(0) as u32,
        Err(e) => {
            s.message = Some(e);
            return s.session.project.channels.len().saturating_sub(1);
        }
    };
    if let Some(step) = s.session.history.newest_id() {
        s.rack_views.insert(step, view);
    }
    s.session
        .project
        .channels
        .iter()
        .position(|c| c.id.0 == id)
        .unwrap_or(s.session.project.channels.len().saturating_sub(1))
}

/// ADD > Layer (spec: ui/add-clip-channels.md §4, Haze's design): a layer channel at the end of the rack named
/// "Layer" (made unique), on the master, at full volume so its children keep their levels; its children are the
/// channels selected in the rack, in rack order (FL's Set children, done at once). It becomes the only selected
/// channel. One undo step. Returns the rack row.
pub fn add_layer_channel(s: &mut State) -> usize {
    crate::mixer::track_ids(s);
    let children: Vec<u32> = s
        .rack
        .sel
        .iter()
        .filter_map(|&r| s.session.project.channels.get(r))
        .map(|c| c.id.0)
        .collect();
    let name = unique_channel_name(&s.session, "Layer");
    let row = add_kind_channel(s, "Add layer", "layer", name, None, children, None);
    s.selected_channel = row;
    s.rack.select_only(row);
    row
}
