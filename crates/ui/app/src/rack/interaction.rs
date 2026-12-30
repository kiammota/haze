// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

// ---------------------------------------------------------------------------------------------------------
// Advanced fill dialog

pub fn open_fill(s: &mut State, r: usize) {
    let len = pattern_steps(&s.session).min(64);
    let steps = row_steps(&s.session, r, len);
    let at = (
        ((s.screen.0 - crate::views::rack::FILL_W) / 2.0).round(),
        ((s.screen.1 - crate::views::rack::FILL_H) / 2.0)
            .round()
            .max(90.0),
    );
    s.rack.fill = Some(FillDlg {
        row: r,
        kind: FillType::Manual,
        len,
        amount: 4,
        rotate: 0,
        steps,
        at,
    });
}

/// Restretch all (§17, Ctrl+Alt+R; Haze's design, the original's manual: it fits time-stretched samples to the
/// set tempo, which the original stops doing by itself while the project has tempo automation). Haze fits them
/// all the time, tempo automation or not, so this does it at once: the audio clips get their lengths, each channel
/// whose sample is fitted to a time in beats gives its Lemon Sampler the settings again, and playback takes the
/// stretches on its next tick. A hint counts the channels. No undo step: the lengths are worked out, not edited
/// (ui/playlist.md §9c).
pub(super) fn restretch_all(app: &mut App) -> Option<String> {
    let rows: Vec<usize> = (0..app.state.session.project.channels.len())
        .filter(|&r| tempo_fitted(&app.state.session.project.channels[r]))
        .collect();
    if crate::edit::playlist::fit_all(&mut app.state.session) {
        app.damage_win(Win::Playlist);
    }
    for &r in &rows {
        let sound = app.state.session.project.channels[r].sound;
        app.state.session.plugins.set_sampler_stretch(r, &sound);
    }
    app.state.session.dirty = true;
    let tempo = format!("{:.3}", app.state.tempo());
    let tempo = tempo.trim_end_matches('0').trim_end_matches('.');
    Some(match rows.len() {
        0 => "No stretched channels to restretch".to_string(),
        1 => format!("Restretched 1 channel to {tempo} BPM"),
        n => format!("Restretched {n} channels to {tempo} BPM"),
    })
}

/// A channel whose sound the tempo stretches: an audio clip channel (its clips last its sample at the tempo) or one
/// whose sample is fitted to a time in beats, with a sample.
pub(super) fn tempo_fitted(c: &model::Channel) -> bool {
    c.sample_path.is_some()
        && (c.kind == ChannelKind::AudioClip || c.sound.stretch_time().is_some())
}

// ---------------------------------------------------------------------------------------------------------
// Loops (§15)

/// The project as the transport plays it: in loop mode, channels with their own loop length repeat their first
/// steps across the pattern (polyrhythms).
pub fn play_project(s: &State) -> Project {
    play_project_in(&s.session)
}

/// Loop button > Burn: write the loops into the current pattern's notes and drop the loop lengths.
pub(super) fn burn(s: &mut State, all: bool) -> Option<String> {
    let looping = loop_rows(&s.session);
    let rows: Vec<usize> = if all {
        looping
    } else {
        s.rack
            .sel
            .iter()
            .copied()
            .filter(|r| looping.contains(r))
            .collect()
    };
    let mut p = s.session.project.clone();
    expand_loops(&mut p, &s.session, Some(&rows));
    let burnt = p
        .pattern(s.pattern())
        .map(|q| q.notes.clone())
        .unwrap_or_default();
    crate::mixer::track_ids(s);
    // Each row's notes as the loops played them, and its loop gone.
    type BurntRow = (u32, Vec<Note>, Option<(u16, Option<u32>)>);
    let parts: Vec<BurntRow> = rows
        .iter()
        .filter_map(|&r| {
            let ch = s.session.project.channels.get(r)?;
            Some((
                ch.id.0,
                burnt
                    .iter()
                    .filter(|n| n.channel == ch.index)
                    .copied()
                    .collect(),
                loop_put(&s.session, r, None),
            ))
        })
        .collect();
    on_pattern(s, "Burn loops", None, false, |_, pattern| {
        let mut c: Vec<Command> = parts
            .iter()
            .map(|(channel, notes, _)| Command::SetNotes {
                pattern,
                channel: Some(*channel),
                notes: notes
                    .iter()
                    .map(|n| crate::control::command::NoteIn::of(n, *channel))
                    .collect(),
            })
            .collect();
        let loops: Vec<crate::control::command::LoopIn> = parts
            .iter()
            .filter_map(|(channel, _, l)| {
                l.map(|(_, value)| crate::control::command::LoopIn {
                    channel: *channel,
                    value,
                })
            })
            .collect();
        if !loops.is_empty() {
            c.push(Command::SetLoops {
                pattern,
                mode: None,
                loops,
            });
        }
        c
    })
}

// ---------------------------------------------------------------------------------------------------------
// Keyboard (§20)

/// Keys while the rack is the front window. Returns whether the key was taken.
pub fn key(app: &mut App, key: &crate::keys::Key, ctrl: bool, alt: bool) -> bool {
    key_with_binding(app, key, ctrl, alt, false)
}

/// A bound command may use a plain-key action while typing to piano is enabled.
pub fn key_with_binding(
    app: &mut App,
    key: &crate::keys::Key,
    ctrl: bool,
    alt: bool,
    bound: bool,
) -> bool {
    use crate::keys::{Key, NamedKey};
    let shift = app.shift;
    let s = &mut app.state;
    if s.playlist.popup.is_some() {
        if matches!(key, Key::Named(NamedKey::Escape)) {
            s.playlist.popup = None;
            app.invalidate();
            return true;
        }
        return false;
    }
    if s.rack.fill.is_some() {
        match key {
            Key::Named(NamedKey::Escape) => s.rack.fill = None,
            Key::Named(NamedKey::Enter) => fill_accept(s),
            _ => return false,
        }
        app.invalidate();
        return true;
    }
    let sel: Vec<usize> = s.rack.sel.iter().copied().collect();
    let focus = s.selected_channel;
    let letter = |c: &str, l: &str| c.eq_ignore_ascii_case(l);
    let cmd = match key {
        Key::Named(NamedKey::ArrowUp) if alt => RCmd::MoveSel(-1),
        Key::Named(NamedKey::ArrowDown) if alt => RCmd::MoveSel(1),
        Key::Named(k @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) if !ctrl => {
            let rows = shown(&s.session);
            let cur = rows
                .iter()
                .position(|&r| Some(&r) == s.rack.sel.iter().next())
                .or_else(|| rows.iter().position(|&r| r == focus));
            let next = match (cur, k) {
                (Some(i), NamedKey::ArrowUp) => i.saturating_sub(1),
                (Some(i), _) => (i + 1).min(rows.len().saturating_sub(1)),
                (None, _) => 0,
            };
            if let Some(&r) = rows.get(next) {
                s.rack.select_only(r);
                app.focus_channel(r);
            }
            app.invalidate();
            return true;
        }
        Key::Named(k @ (NamedKey::ArrowLeft | NamedKey::ArrowRight)) if ctrl && shift => {
            RCmd::Rotate(focus, if *k == NamedKey::ArrowLeft { -1 } else { 1 })
        }
        Key::Named(k @ (NamedKey::PageUp | NamedKey::PageDown)) => {
            let mut all = vec![Filter::All];
            all.extend((0..groups(&s.session.project).len()).map(Filter::Group));
            all.push(Filter::Unsorted);
            let now = filter(&s.session.project);
            let i = all.iter().position(|&f| f == now).unwrap_or(0);
            let j = if *k == NamedKey::PageUp {
                (i + all.len() - 1) % all.len()
            } else {
                (i + 1) % all.len()
            };
            RCmd::SetFilter(all[j])
        }
        Key::Named(NamedKey::Delete) if alt => RCmd::DeleteSel,
        Key::Named(NamedKey::Escape) => {
            s.hide(Win::ChannelRack);
            app.invalidate();
            return true;
        }
        Key::Character(c) if alt && shift && letter(c, "c") => RCmd::ColorGradient,
        Key::Character(c) if ctrl && alt && letter(c, "c") => RCmd::ColorRandom,
        Key::Character(c) if alt && !ctrl && letter(c, "c") => RCmd::CloneSel,
        Key::Character(c) if alt && !ctrl && letter(c, "g") => RCmd::GroupSel,
        Key::Character(c) if alt && !ctrl && letter(c, "z") => RCmd::ZipSel,
        Key::Character(c) if alt && !ctrl && letter(c, "u") => RCmd::UnzipAll,
        Key::Character(c) if alt && !ctrl && letter(c, "m") => RCmd::ShowMixer,
        Key::Character(c) if ctrl && !alt && letter(c, "l") => RCmd::AssignFreeSel,
        Key::Character(c) if ctrl && alt && !shift && letter(c, "r") => RCmd::Restretch,
        Key::Character(c) if ctrl && !alt && !shift && letter(c, "x") => RCmd::CutSel,
        Key::Character(c) if ctrl && !alt && !shift && letter(c, "c") => RCmd::CopySel,
        Key::Character(c) if ctrl && !alt && !shift && letter(c, "v") => RCmd::PasteSel,
        Key::Character(c) if ctrl && !alt && letter(c, "k") => {
            s.rack.graph_open = !s.rack.graph_open;
            app.invalidate();
            return true;
        }
        // (shift / ctrl +) 0..9: mute / solo channels 1..10 when the typing keyboard does not take the digits (§10); it
        // takes the plain ones only, so Ctrl + a digit solos with it on too.
        Key::Character(c)
            if !alt
                && (bound || ctrl || !app.typing_on())
                && c.len() == 1
                && c.chars().all(|d| d.is_ascii_digit()) =>
        {
            let d = c.parse::<usize>().unwrap_or(0);
            let r = if d == 0 { 9 } else { d - 1 };
            let s = &mut app.state;
            if r < s.session.project.channels.len() {
                if ctrl { solo(s, r) } else { toggle_mute(s, r) }
            }
            app.invalidate();
            return true;
        }
        _ => return false,
    };
    let _ = sel;
    if let Some(m) = run(app, cmd) {
        app.state.message = Some(m);
    }
    true
}

/// Accept in the Advanced fill dialog: write the sequence to the channel.
pub fn fill_accept(s: &mut State) {
    if let Some(f) = s.rack.fill.take() {
        let notes = sequenced(&s.session, f.row, &f.steps);
        set_rows_notes(s, vec![(f.row, notes)]);
    }
}

pub fn fill_hit(s: &mut State, h: FillHit) {
    match h {
        FillHit::Accept => return fill_accept(s),
        FillHit::Close => {
            s.rack.fill = None;
            return;
        }
        _ => {}
    }
    let Some(f) = s.rack.fill.as_mut() else {
        return;
    };
    match h {
        FillHit::Type => {
            f.kind = match f.kind {
                FillType::Manual => FillType::Every,
                FillType::Every => FillType::Euclid,
                FillType::Euclid => FillType::Manual,
            };
            f.amount = f.amount.clamp(1, f.len.max(1));
        }
        FillHit::Len(d) => {
            f.len = (f.len as i32 + d).clamp(1, 64) as u32;
            f.amount = f.amount.clamp(1, f.len);
        }
        FillHit::Amount(d) => f.amount = (f.amount as i32 + d).clamp(1, f.len.max(1) as i32) as u32,
        FillHit::Rotate(d) => {
            let n = f.len.max(1) as i32;
            if f.kind == FillType::Manual {
                let k = d.rem_euclid(n) as usize;
                {
                    let n = f.steps.len();
                    f.steps.rotate_right(k.min(n));
                }
            } else {
                f.rotate = (f.rotate as i32 + d).rem_euclid(n) as u32;
            }
        }
        FillHit::Dot(k) => {
            if let Some(b) = f.steps.get_mut(k) {
                *b = !*b;
            }
            f.kind = FillType::Manual;
            f.rotate = 0;
        }
        FillHit::Random => {
            let mut x = seed() | 1;
            for b in f.steps.iter_mut() {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                *b = x % 100 < 35;
            }
            f.kind = FillType::Manual;
            f.rotate = 0;
        }
        FillHit::Reset => {
            f.steps.iter_mut().for_each(|b| *b = false);
            f.kind = FillType::Manual;
            f.rotate = 0;
        }
        FillHit::Accept | FillHit::Close | FillHit::Inside => {}
    }
    f.rebuild();
}

/// Undo step names of loop edits, as FL 24.1.1's history names them (spec: ui/undo-steps.md): the loop icon and the
/// loop type; a loop box's drag or wheel (measured on Advanced looping's loop point; the same for a loop length).
pub const LOOP_MODE_STEP: &str = "Set pattern loop mode";
pub const LOOP_POINT_STEP: &str = "Set advanced looping settings";

/// A press in the graph editor (§14): one undo step for the drag, dropped on release when it changed nothing (spec:
/// ui/undo-steps.md, "Graph editor change velocity", one per drag). Only the velocity tab's name was measured.
pub fn graph_step(s: &mut State) {
    s.session.history.end_run_of(crate::history::Run::Graph);
}

/// Graph editor (§14): set step `k`'s value of the focused channel from 0..1; a column without a step edits the
/// nearest step note to its left.
/// A press and its drag are one undo step (`Run::Graph`; `graph_step` ends the one before).
pub fn graph_set(s: &mut State, k: u32, v: f32) -> Option<String> {
    let r = s.selected_channel;
    let ch = ch_index(&s.session, r)?;
    let ps = per_step(&s.session);
    let tab = s.rack.graph_tab;
    let mut notes = row_notes(&s.session, r);
    let idx = notes
        .iter()
        .enumerate()
        .filter(|(_, x)| x.channel == ch && x.position / ps <= k)
        .max_by_key(|(_, x)| x.position)
        .map(|(i, _)| i)?;
    tab.set(&mut notes[idx], v, ps);
    let text = tab.text(&notes[idx], ps);
    crate::mixer::track_ids(s);
    let channel = ch_id(s, r)?;
    let name = if tab == Tab::Vel {
        "Graph editor change velocity"
    } else {
        "Graph editor change"
    };
    let set = move |_: &State, pattern| {
        vec![Command::SetNotes {
            pattern,
            channel: Some(channel),
            notes: notes
                .iter()
                .map(|n| crate::control::command::NoteIn::of(n, channel))
                .collect(),
        }]
    };
    if let Some(e) = on_pattern(s, name, Some(crate::history::Run::Graph), false, set) {
        s.message = Some(e);
    }
    Some(text)
}

// ---------------------------------------------------------------------------------------------------------
// Saving (spec: ui/channel-rack.md "Saving"; flp/events/channels.md, project-info.md, patterns.md)

/// Group combo (§7): left click lists the filters.
pub fn filter_menu(s: &crate::session::Session, x: f32, y: f32) -> Popup {
    let f = filter(&s.project);
    let mut items =
        vec![it("All", RCmd::SetFilter(Filter::All)).mark(Mark::Radio(f == Filter::All))];
    items.extend(groups(&s.project).iter().enumerate().map(|(i, g)| {
        it(g.name.clone(), RCmd::SetFilter(Filter::Group(i)))
            .mark(Mark::Radio(f == Filter::Group(i)))
    }));
    items.push(
        it("Unsorted", RCmd::SetFilter(Filter::Unsorted)).mark(Mark::Radio(f == Filter::Unsorted)),
    );
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Group combo right click (§7).
pub fn filter_edit_menu(s: &crate::session::Session, x: f32, y: f32) -> Popup {
    let group = matches!(filter(&s.project), Filter::Group(_));
    let del = it("Delete filter group", RCmd::DeleteGroup);
    let ren = it("Rename filter group", RCmd::RenameGroup);
    Popup {
        x,
        y,
        items: vec![
            it("Add filter group", RCmd::AddGroup),
            if group { del } else { del.off() },
            if group { ren } else { ren.off() },
        ],
        sub: None,
        scroll: [0; 2],
    }
}

/// Pattern length box right click (§7).
pub fn length_menu(s: &crate::session::Session, x: f32, y: f32) -> Popup {
    let (cur, bar) = (explicit_len(s), bar_steps(s));
    let mut items = vec![
        PItem::head("Set to"),
        it("Auto", RCmd::SetLen(None)).mark(Mark::Radio(cur.is_none())),
    ];
    for bars in [1u32, 2, 4, 8, 16, 32] {
        let label = if bars == 1 {
            "1 bar".to_string()
        } else {
            format!("{bars} bars")
        };
        items.push(
            it(label, RCmd::SetLen(Some(bars * bar))).mark(Mark::Radio(cur == Some(bars * bar))),
        );
    }
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

// ---------------------------------------------------------------------------------------------------------
// Multi-output plugins (spec: audio/multi-output.md)

/// The extra outputs of the plugin on row `r` and where each plays: its name and port (tracks after the channel's
/// own, 0 for none).
pub fn outputs(app: &App, r: usize) -> Vec<(String, usize)> {
    let names = app.state.session.plugins.extra_output_names(r);
    let ports = app
        .state
        .session
        .project
        .channels
        .get(r)
        .map(crate::effect_ports::channel_outputs)
        .unwrap_or_default();
    names
        .into_iter()
        .enumerate()
        .map(|(k, n)| (n, ports.get(k).copied().unwrap_or(0)))
        .collect()
}

/// Outputs ▸ for the plugin window menu of row `r`: Auto map outputs, then each extra output with "None" and the
/// tracks after the channel's own to pick from. `None` when the plugin has no extra outputs.
pub fn outputs_menu(app: &App, r: usize) -> Option<PItem> {
    let s = &app.state.session;
    let list = outputs(app, r);
    if list.is_empty() {
        return None;
    }
    let own = s.project.channels.get(r)?.mixer_track;
    let last = session::edit::mixer::inserts(s);
    let mut items = vec![
        PItem::new("Auto map outputs", Cmd::Rack(RCmd::AutoMapOutputs(r))),
        PItem::sep(),
    ];
    for (k, (name, port)) in list.into_iter().enumerate() {
        let mut picks =
            vec![PItem::new("None", Cmd::Rack(RCmd::Output(r, k, 0))).mark(Mark::Radio(port == 0))];
        for t in own.saturating_add(1)..=last {
            let p = usize::from(t - own);
            picks.push(
                PItem::new(
                    format!("{t}. {}", session::edit::mixer::name(s, t)),
                    Cmd::Rack(RCmd::Output(r, k, p)),
                )
                .mark(Mark::Radio(port == p)),
            );
        }
        // A port the saved state names past the last track plays nowhere; it stays as saved.
        items.push(PItem::sub(format!("{}. {name}", k + 2), picks));
    }
    Some(PItem::sub("Outputs", items))
}

/// The undo step of Outputs ▸.
pub(super) const OUTPUTS: &str = "Channel outputs";

/// Outputs ▸ an output ▸ a track (`RCmd::Output`): one step.
pub(super) fn set_output(app: &mut App, r: usize, k: usize, port: usize) -> Option<String> {
    app.invalidate();
    let s = &mut app.state;
    crate::mixer::track_ids(s);
    let c = set_channel!(s, r, outputs: vec![(k as u32, port as u32)])?;
    apply(s, OUTPUTS, vec![c])
}

/// Outputs ▸ Auto map outputs: extra output k to the (k+1)th track after the channel's own, as far as there are tracks.
/// A destination track with no name takes the output's (Haze's design), so the mixer says what plays there.
/// One step.
pub(super) fn auto_map_outputs(app: &mut App, r: usize) -> Option<String> {
    let list = outputs(app, r);
    app.invalidate();
    if list.is_empty() {
        return Some("This channel's plugin has no extra outputs".into());
    }
    let s = &mut app.state;
    let own = s.session.project.channels.get(r).map(|c| c.mixer_track)?;
    let last = usize::from(session::edit::mixer::inserts(&s.session));
    let fits = list.len().min(last.saturating_sub(usize::from(own)));
    let ports: Vec<(u32, u32)> = (0..list.len())
        .map(|k| (k as u32, if k < fits { k as u32 + 1 } else { 0 }))
        .collect();
    crate::mixer::track_ids(s);
    let mut cmds: Vec<Command> = set_channel!(s, r, outputs: ports).into_iter().collect();
    for (k, (name, _)) in list.iter().enumerate().take(fits) {
        let t = own + 1 + k as u16;
        let Some(m) = s.session.project.mixer.iter().find(|m| m.index == t) else {
            continue;
        };
        if m.name.as_deref().is_none_or(str::is_empty) {
            let mut c = Command::set_track(m.id.0);
            if let Command::SetTrack { name: n, .. } = &mut c {
                *n = Some(name.clone());
            }
            cmds.push(c);
        }
    }
    if let Some(e) = apply(s, OUTPUTS, cmds) {
        return Some(e);
    }
    Some(if fits < list.len() {
        format!(
            "Mapped {fits} of {} outputs: no more tracks after this channel's",
            list.len()
        )
    } else {
        format!(
            "Mapped {fits} outputs to tracks {}-{}",
            own + 1,
            usize::from(own) + fits
        )
    })
}
