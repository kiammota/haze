// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub(super) fn run_now(app: &mut App, c: MCmd) -> Option<String> {
    let at = app.mouse;
    let s = &mut app.state;
    // The commands below name tracks by id.
    crate::control_ui::settle_ids(s);
    let msg = match c {
        MCmd::Rename(n) => {
            start_rename(s, n, at);
            None
        }
        MCmd::AudioEditor(n) => {
            app.audio_editor(n, false);
            return None;
        }
        MCmd::AudioEditorRecord(n) => {
            app.audio_logger(n);
            return None;
        }
        MCmd::RemoveTeslas => return app.ask_remove_teslas(),
        MCmd::Input(t, v) => {
            // An input chosen where there was none asks whether to record it alone (§1.4).
            let fresh = track(&s.session, t).is_some_and(|m| m.audio_in < 0 && v >= 0);
            let ask =
                fresh && track(&s.session, t).is_some_and(|m| m.rec_source != model::REC_EXTERNAL);
            if set_io(s, t, set_track!(s, t, audio_in: v)) {
                // ... and arms the track (spec: audio/disk-recording.md §4).
                if fresh && let Some(m) = app.arm_tracks(&[t], true) {
                    app.state.message = Some(m);
                }
                if ask {
                    app.ask_external(t);
                }
            }
            return None;
        }
        MCmd::Output(t, v) => {
            set_io(s, t, set_track!(s, t, audio_out: v));
            None
        }
        MCmd::RecSource(t, v) => {
            set_io(s, t, set_track!(s, t, rec_source: v));
            None
        }
        MCmd::Monitor(t, v) => {
            set_io(s, t, set_track!(s, t, monitor: monitor_name(v).to_string()));
            None
        }
        MCmd::Solo(n) => {
            solo(s, n);
            None
        }
        MCmd::Arm(n, on) => {
            let tg = targets(s, n);
            app.arm_tracks(&tg, on)
        }
        MCmd::ArmTrack(t, on) => app.arm_tracks(&[t], on),
        MCmd::Latency(t, input, None) => {
            set_latency(s, t, input, 0.0);
            None
        }
        MCmd::Latency(t, input, Some(u)) => {
            crate::typein_ui::open(s, crate::typein::Target::Latency(t, input, u), at);
            None
        }
        MCmd::LatencyCheck(t, input, on) => {
            set_latency_check(s, t, input, on);
            None
        }
        MCmd::CreateGroup(n) => {
            crate::playlist::start_edit(s, EditTarget::MixerGroup(n), at);
            None
        }
        // spec: ui/mixer-selection.md §1.1: the routing at once, then the name box.
        MCmd::Submix(n) => {
            let m = create_submix(s, n);
            if s.mixer.submix.as_ref().is_some_and(|m| m.track == n) {
                crate::playlist::start_edit(s, EditTarget::MixerSubmix(n), at);
            }
            m
        }
        MCmd::SelectGroup(n) => {
            let Some(g) = group(&s.session, n) else {
                return Some("Not in a group".into());
            };
            s.selected_mixer = n;
            s.mixer.sel = g.collect();
            None
        }
        // Answered in `run`.
        MCmd::SlotHelp(_)
        | MCmd::SlotScale(..)
        | MCmd::SaveState(_)
        | MCmd::Polarity(_)
        | MCmd::Swap(_)
        | MCmd::Effects(_) => None,
        MCmd::AddEffect(..)
        | MCmd::RemoveTeslasNow
        | MCmd::SlotDelete(_)
        | MCmd::SlotMove(..)
        | MCmd::SlotColor(..)
        | MCmd::SlotRandomColor(_) => None,
        MCmd::Color(..)
        | MCmd::RandomColor(_)
        | MCmd::GradientColor
        | MCmd::AutoColorGroup(_)
        | MCmd::Separator(_)
        | MCmd::Dock(..)
        | MCmd::Threaded(_)
        | MCmd::AutoBypassAll
        | MCmd::PdcAuto
        | MCmd::Reset(_)
        | MCmd::ResetRouting(_)
        | MCmd::UnrouteTo(_)
        | MCmd::Route { .. }
        | MCmd::RouteFrom { .. } => None,
        MCmd::OpenState(n, p) => load_state(s, n, &p),
        MCmd::InsertState(n, p) => insert_state(s, n, &p),
        MCmd::ViewWaveforms => {
            view_waveforms(s);
            None
        }
        MCmd::ViewExtra => {
            s.mixer.extra = !s.mixer.extra;
            None
        }
        MCmd::ViewOpt(o) => {
            if o == view_opts::Opt::Compact {
                s.mixer.slot_scroll.clear();
            }
            view_opts::run(o);
            None
        }
        MCmd::SoloRouting => {
            crate::prefs::toggle(&crate::prefs::SOLO_KEEPS_ROUTING);
            refresh_solo(s, true);
            None
        }
        MCmd::AutoClips => {
            let on = crate::prefs::toggle(&crate::prefs::AUTO_AUDIO_CLIPS);
            Some(format!(
                "Auto-create audio clips {}",
                if on { "on" } else { "off" }
            ))
        }
        MCmd::RecCheck(i) => crate::disk_rec_menu::toggle(i),
        MCmd::RecDepth(i) => crate::disk_rec_menu::set_depth(i),
        MCmd::RenderArmed => return crate::disk_rec_menu::render_armed(app),
        MCmd::AltSolo(n) => {
            solo_with(s, n, true);
            None
        }
        MCmd::RouteChannels { dst, spread } => route_channels(s, dst, spread),
        MCmd::RouteChannelsFree => {
            let rows = selected_channels(s);
            route_free(s, &rows)
        }
        MCmd::SelectChannels(n) => {
            let tg = targets(s, n);
            let rows: std::collections::BTreeSet<usize> = s
                .session
                .project
                .channels
                .iter()
                .enumerate()
                .filter(|(_, c)| tg.contains(&c.mixer_track))
                .map(|(i, _)| i)
                .collect();
            let k = rows.len();
            s.rack.sel = rows;
            Some(format!("Selected {k} channel(s)"))
        }
        MCmd::SelectChannelsTracks(n) => {
            let tg = targets(s, n);
            let rows: std::collections::BTreeSet<usize> = s
                .session
                .project
                .channels
                .iter()
                .enumerate()
                .filter(|(_, c)| tg.contains(&c.mixer_track))
                .map(|(i, _)| i)
                .collect();
            let k = rows.len();
            s.rack.sel = rows;
            let tracks = crate::track_links::tracks_routed_to(&s.session, &tg);
            if let Some(&t) = tracks.first() {
                s.playlist.track = t;
            }
            Some(format!(
                "Selected {k} channel(s) and {} playlist track(s)",
                tracks.len()
            ))
        }
        MCmd::AssignAudio(n) => {
            let tg = targets(s, n);
            crate::track_links_ui::assign_audio(s, &tg)
        }
        MCmd::UnassignAudio(n) => {
            let tg = targets(s, n);
            crate::track_links_ui::unassign_audio(s, &tg)
        }
        MCmd::SelectDest(n) => select_linked(s, n, true),
        MCmd::SelectSources(n) => select_linked(s, n, false),
        MCmd::SelectAll => {
            s.mixer.sel = s
                .session
                .project
                .mixer
                .iter()
                .map(|m| m.index)
                .filter(|&t| t <= inserts(&s.session))
                .collect();
            s.mixer.faders = FaderGroup::default();
            None
        }
        MCmd::Trim { non_empty } => {
            let gone = trim_list(&s.session, non_empty);
            remove_tracks(s, &gone)
        }
        MCmd::MoveLeft(n) => move_track(s, n, -1),
        MCmd::MoveRight(n) => move_track(s, n, 1),
        MCmd::Delete(n) => delete_track(s, n),
        MCmd::InsertOne(n) => Some(
            insert_tracks(s, Some(n.max(1)), 1)
                .map_or_else(|e| e, |n| format!("Inserted {}", name(&s.session, n))),
        ),
        MCmd::InsertMultiple(n) => {
            crate::playlist::start_edit(s, EditTarget::MixerInsert(n.max(1)), at);
            if let Some(e) = s.playlist.edit.as_mut() {
                e.sel = true;
            }
            Some("How many tracks to insert: type a number, Enter inserts them".into())
        }
        MCmd::RenderWave(n) => {
            let tracks = targets(s, n);
            app.open_track_render(tracks);
            return None;
        }
        // Only a drawn layout is taken (the others are greyed out in the menu). Not saved (Haze's state).
        MCmd::Layout(l) => {
            if crate::views::mixer::layout_strip_w(l).is_some() {
                s.mixer.layout = l;
                crate::prefs::set_text(LAYOUT_KEY, LAYOUTS[usize::from(l)]);
            }
            None
        }
        MCmd::CablePhysics => {
            let c = s.cables.get_mut();
            c.debug = !c.debug;
            None
        }
        MCmd::Animations(l) => {
            crate::anim::set_level(l);
            crate::anim::save(l);
            s.cables.get_mut().animate(crate::anim::cables_swing(l));
            // Everything restyles at once (menus' borders, what animates): the whole window repaints.
            app.invalidate();
            None
        }
        // The slot's instance goes as a replaced effect's does; the container plays from the next tick
        // (`App::sync_containers`).
        MCmd::AddContainer(slot) => {
            track_ids(s);
            let t = s.selected_mixer;
            let c = id_of(s, t).map(|track| Command::AddEffect {
                track,
                slot: Some(slot),
                plugin: crate::container::CONTAINER.into(),
            });
            c.and_then(|c| apply(s, "Add effect", vec![c]))
        }
        // `run` makes it a step of its own.
        MCmd::Wrap(..) => None,
        MCmd::Member(slot, i, op) => {
            let msg = app.edit_member(slot, i, op);
            changed(&mut app.state.session);
            msg
        }
        MCmd::MemberAdd(slot, index) | MCmd::MemberAddInst(slot, index) => {
            let msg = app.add_member(slot, index, matches!(c, MCmd::MemberAddInst(..)));
            changed(&mut app.state.session);
            msg
        }
        MCmd::MemberReplace(slot, i, index) | MCmd::MemberReplaceInst(slot, i, index) => {
            let msg = app.replace_member(slot, i, index, matches!(c, MCmd::MemberReplaceInst(..)));
            changed(&mut app.state.session);
            msg
        }
        MCmd::MemberRename(slot, i) => {
            let t = s.selected_mixer;
            if let Some(m) =
                crate::edit::container::members(&s.session, t, slot).and_then(|l| l.get(i).cloned())
            {
                crate::playlist::start_edit(s, EditTarget::MemberName(t, slot, m.id), at);
            }
            None
        }
        MCmd::MemberColor(slot, i, c) => {
            let t = s.selected_mixer;
            if let Some(m) =
                crate::edit::container::members(&s.session, t, slot).and_then(|l| l.get(i).cloned())
            {
                crate::container_ui::edit_own(s, t, slot, m.id, crate::container::COLOR, |m| {
                    m.color = c
                });
            }
            None
        }
        MCmd::MemberRandomColor(slot, i) => {
            let t = s.selected_mixer;
            if let Some(m) =
                crate::edit::container::members(&s.session, t, slot).and_then(|l| l.get(i).cloned())
            {
                let seed = (u64::from(t) << 16 | u64::from(slot) << 8 | u64::from(m.id))
                    .wrapping_mul(0x9e37_79b9)
                    ^ u64::from(rand_seed());
                let c = crate::patterns::random_color(seed);
                crate::container_ui::edit_own(s, t, slot, m.id, crate::container::COLOR, |m| {
                    m.color = Some(c)
                });
            }
            None
        }
        MCmd::ContainerList(slot) => {
            crate::container_ui::show(s, s.selected_mixer, slot);
            None
        }
        MCmd::SlotRename(slot) => {
            let t = s.selected_mixer;
            crate::playlist::start_edit(s, EditTarget::SlotName(t, slot), at);
            None
        }
        MCmd::SlotView(slot) => {
            let t = s.selected_mixer;
            s.session.fx_requests.push(FxReq::Toggle { track: t, slot });
            None
        }
        // A slot's sidechain input is the track's own (its slot's saved state).
        MCmd::SlotSidechain(slot, port) => {
            track_ids(s);
            let t = s.selected_mixer;
            let c = id_of(s, t).map(|track| Command::SetSlot {
                track,
                slot,
                enabled: None,
                mix: None,
                name: None,
                color: None,
                sidechain: Some(port as u32),
                auto_bypass: None,
                threaded: None,
            });
            c.and_then(|c| apply(s, "Sidechain input", vec![c]))
        }
    };
    app.invalidate();
    msg
}

/// Tracks a "selected track(s)" command acts on: the selection when `n` is in it, else `n` alone.
pub(super) fn targets(s: &State, n: u16) -> Vec<u16> {
    if is_selected(s, n) {
        selected(s)
    } else {
        vec![n]
    }
}

pub(super) fn rand_seed() -> u32 {
    crate::clip_colors::clock() as u32
}

/// Keys while the mixer is in front (§2): F2 rename, Del delete, Alt+Left / Right move, S solo, Alt+S alt solo,
/// Ctrl+L / Shift+Ctrl+L route the selected channels, Alt+L / Ctrl+Alt+L / Ctrl+A select (spec:
/// ui/mixer-track-commands.md).
pub fn key(app: &mut App, key: &crate::keys::Key, ctrl: bool, alt: bool) -> bool {
    use crate::keys::{Key, NamedKey};
    let n = app.state.selected_mixer;
    let letter = |c: &str, l: &str| c.eq_ignore_ascii_case(l);
    if ctrl && !alt && !app.shift && matches!(key, Key::Character(c) if letter(c, "f")) {
        super::open_find(app);
        return true;
    }
    if ctrl {
        let msg = match key {
            Key::Character(c) if !alt && !app.shift && letter(c, "e") => {
                run(app, MCmd::AudioEditor(n))
            }
            Key::Character(c) if letter(c, "l") && alt => run(app, MCmd::SelectSources(n)),
            Key::Character(c) if letter(c, "l") => {
                let spread = app.shift;
                run(app, MCmd::RouteChannels { dst: n, spread })
            }
            Key::Character(c) if letter(c, "a") && !alt => run(app, MCmd::SelectAll),
            _ => return false,
        };
        if msg.is_some() {
            app.state.message = msg;
        }
        app.invalidate();
        return true;
    }
    let msg = match key {
        Key::Character(c) if !alt && app.shift && letter(c, "e") => {
            run(app, MCmd::AudioEditorRecord(n))
        }
        Key::Character(c) if alt && letter(c, "s") => run(app, MCmd::AltSolo(n)),
        Key::Character(c) if alt && letter(c, "l") => run(app, MCmd::SelectChannels(n)),
        Key::Character(c) if alt && letter(c, "w") => run(app, MCmd::ViewWaveforms),
        // Disk recording: Alt+R renders the armed tracks, Shift+Alt+R the selected ones (spec: audio/disk-recording.md §2).
        Key::Character(c) if alt && letter(c, "r") && app.shift => run(app, MCmd::RenderWave(n)),
        Key::Character(c) if alt && letter(c, "r") => run(app, MCmd::RenderArmed),
        Key::Named(NamedKey::F2) => run(app, MCmd::Rename(n)),
        Key::Named(NamedKey::Delete) => run(app, MCmd::Delete(n)),
        Key::Named(NamedKey::ArrowLeft) if alt || app.shift => run(app, MCmd::MoveLeft(n)),
        Key::Named(NamedKey::ArrowRight) if alt || app.shift => run(app, MCmd::MoveRight(n)),
        Key::Named(NamedKey::ArrowLeft) => {
            if n > 0 {
                select(&mut app.state, n - 1, false);
            }
            None
        }
        Key::Named(NamedKey::ArrowRight) => {
            if n < inserts(&app.state.session) {
                select(&mut app.state, n + 1, false);
            }
            None
        }
        Key::Character(c) if c.eq_ignore_ascii_case("s") && !alt => run(app, MCmd::Solo(n)),
        _ => return false,
    };
    if msg.is_some() {
        app.state.message = msg;
    }
    app.invalidate();
    true
}

/// New peaks from the audio thread: meters rise, fall and hold by elapsed time (`meters::step`). True while any meter
/// is still moving.
pub fn feed_meters(s: &mut State, peaks: &[[f32; 2]]) -> bool {
    let now = std::time::Instant::now();
    // Long gaps (the app was idle) count as one frame, so a meter does not vanish in a single step.
    let dt = s
        .mixer
        .meter_at
        .map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32().min(0.1));
    s.mixer.meter_at = Some(now);
    let m = &mut s.mixer.meters;
    if m.len() < peaks.len() {
        m.resize(peaks.len(), Default::default());
    }
    let mut moving = false;
    for (i, v) in m.iter_mut().enumerate() {
        let p = peaks.get(i).copied().unwrap_or([0.0; 2]);
        moving |= crate::meters::step(v, p, dt, &s.mixer.meter_cfg);
    }
    if !moving {
        s.mixer.meter_at = None;
    }
    moving
        | s.mixer
            .activity
            .update_stereo(peaks, now, crate::activity::threshold_db())
}

/// Whether a visible waveform still has signal in its time window.
pub fn waves_active(s: &State) -> bool {
    let m = &s.mixer;
    m.waveforms
        && m.wave_last_signal
            .is_some_and(|f| m.wave_cursor - (f as f64) < f64::from(m.wave_rate) * WAVE_SECONDS)
}

/// Consume timestamped audio bins using the existing mixer update. The cursor follows the device clock.
pub fn feed_waveforms(
    s: &mut State,
    cursor: u64,
    rate: u32,
    bins: &[(u64, Vec<[f32; 2]>)],
    playing: bool,
    now: std::time::Instant,
) -> bool {
    let was_active = waves_active(s);
    let m = &mut s.mixer;
    if m.wave_rate != 0 && m.wave_rate != rate {
        m.waves.clear();
        m.wave_ends.clear();
        m.wave_last_signal = None;
        m.wave_cursor = 0.0;
        m.wave_at = None;
    }
    m.wave_rate = rate;
    let elapsed = m
        .wave_at
        .map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f64());
    if playing {
        if !m.wave_playing {
            m.wave_cursor = cursor as f64;
        } else {
            m.wave_cursor = m.wave_cursor.max(cursor as f64);
        }
    } else if m.wave_at.is_some() {
        m.wave_cursor = (m.wave_cursor + elapsed * f64::from(rate)).max(cursor as f64);
    } else {
        m.wave_cursor = cursor as f64;
    }
    m.wave_at = Some(now);
    m.wave_playing = playing;
    for (end, peaks) in bins {
        let end = *end;
        if m.wave_ends.back().is_some_and(|&last| end <= last) {
            continue;
        }
        let previous = m.waves.len();
        m.waves
            .resize_with(m.waves.len().max(peaks.len()), Default::default);
        for wave in &mut m.waves[previous..] {
            wave.resize(m.wave_ends.len(), [0.0; 2]);
        }
        for (i, wave) in m.waves.iter_mut().enumerate() {
            wave.push_back(peaks.get(i).copied().unwrap_or([0.0; 2]));
            if wave.len() > WAVE_LEN {
                wave.pop_front();
            }
        }
        if peaks.iter().any(|p| p[0] != 0.0 || p[1] != 0.0) {
            m.wave_last_signal = Some(end);
        }
        m.wave_ends.push_back(end);
        if m.wave_ends.len() > WAVE_LEN {
            m.wave_ends.pop_front();
        }
    }
    was_active || waves_active(s)
}
