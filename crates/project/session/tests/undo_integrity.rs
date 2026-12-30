// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Cross-feature undo/redo checks through the public command plane. Ids are checked explicitly because
//! model::Id compares equal regardless of its numeric value.

use model::{target, Project};
use serde_json::{json, Value};
use session::control::command::{ClipIn, MarkerIn, NoteIn, PointIn, Taken};
use session::control::{self, By, Command};
use session::{history, projects, session::Session, settings_file::SettingsStore, transport::Transport};

fn fixture() -> Session {
    let settings = SettingsStore::memory();
    let mut project = projects::default_project(&settings);
    projects::add_channel(&mut project);
    project.patterns[0].notes = vec![model::Note::step(0, 0), model::Note::step(1, 96)];
    project
        .arrangements
        .push(flp::project::default_arrangement());
    let mut session = Session::new(project, Transport::new(None), settings);
    control::settle_in(&mut session);
    session
}

fn command(value: Value) -> Command {
    serde_json::from_value(value).unwrap()
}

fn apply(session: &mut Session, commands: Vec<Command>) -> Vec<Value> {
    control::apply_in(session, &By::User, Some("Integrity edit"), commands).unwrap()
}

fn id(result: &Value, field: &str) -> u32 {
    u32::try_from(result[field].as_u64().unwrap()).unwrap()
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    project: Project,
    ids: Vec<u32>,
    tempo: f64,
}

fn snapshot(session: &Session) -> Snapshot {
    let p = &*session.project;
    let mut ids = Vec::new();
    ids.extend(p.channels.iter().map(|c| c.id.0));
    for pattern in &p.patterns {
        ids.push(pattern.id.0);
        ids.extend(pattern.notes.iter().map(|n| n.id.0));
        ids.extend(pattern.controls.iter().map(|c| c.id.0));
    }
    for track in &p.mixer {
        ids.push(track.id.0);
        ids.extend(track.slots.iter().flatten().map(|slot| slot.id.0));
    }
    for arrangement in &p.arrangements {
        ids.push(arrangement.id.0);
        ids.extend(arrangement.clips.iter().map(|c| c.id.0));
        ids.extend(arrangement.markers.iter().map(|m| m.id.0));
        ids.extend(arrangement.tracks.iter().map(|t| t.id.0));
    }
    for automation in &p.automations {
        ids.extend(automation.points.iter().map(|p| p.id.0));
    }
    Snapshot {
        project: p.clone(),
        ids,
        tempo: session.tempo(),
    }
}

fn round_trip(session: &mut Session, before: Snapshot, after: Snapshot) {
    assert_ne!(before, after, "the edit must change something");
    assert!(history::undo_in(session).is_some());
    assert_eq!(
        snapshot(session),
        before,
        "undo must restore values and numeric identities"
    );
    assert!(history::redo_in(session).is_some());
    assert_eq!(
        snapshot(session),
        after,
        "redo must restore values and numeric identities"
    );
}

#[test]
fn piano_notes_controls_and_routing_are_one_atomic_step() {
    let mut s = fixture();
    let pattern = s.project.patterns[0].id.0;
    let channels: Vec<_> = s.project.channels.iter().map(|c| c.id.0).collect();
    let tracks: Vec<_> = s.project.mixer.iter().map(|m| m.id.0).collect();
    let before = snapshot(&s);
    let mut notes: Vec<_> = s.project.patterns[0]
        .notes
        .iter()
        .map(|n| NoteIn::of(n, channels[n.channel as usize]))
        .collect();
    notes[0].key = 67;
    notes[0].position = 24;
    apply(
        &mut s,
        vec![
            Command::SetNotes {
                pattern,
                channel: None,
                notes,
            },
            command(
                json!({"op":"set_controls","pattern":pattern,"controls":[{"position":24,"value":6400,"channel":channels[0],"param":0}]}),
            ),
            command(json!({"op":"set_channel","channel":channels[0],"track":tracks[2]})),
            command(json!({"op":"set_send","from":tracks[1],"to":tracks[2],"level":0.35})),
        ],
    );
    assert_eq!(s.history.done(), 1);
    assert_eq!(s.project.channels[0].mixer_track, 2);
    assert_eq!(
        s.project.patterns[0].notes[0].id.0,
        before.project.patterns[0].notes[0].id.0
    );
    let after = snapshot(&s);
    round_trip(&mut s, before, after);
    assert!(history::undo_in(&mut s).is_some());
    apply(
        &mut s,
        vec![command(
            json!({"op":"set_channel","channel":channels[1],"pan":0.25}),
        )],
    );
    assert!(
        history::redo_in(&mut s).is_none(),
        "a new edit invalidates the redo branch"
    );
}

#[test]
fn channel_scoped_set_notes_does_not_take_an_untouched_note_id() {
    let mut s = fixture();
    let pattern = s.project.patterns[0].id.0;
    let channel = s.project.channels[0].id.0;
    let untouched = s.project.patterns[0].notes[1];
    let original = s.project.patterns[0].notes[0].id.0;
    let before = snapshot(&s);
    // Copy a note from another channel into the channel being replaced.
    let mut copy = NoteIn::of(&untouched, channel);
    copy.position = 48;
    let result = apply(
        &mut s,
        vec![Command::SetNotes {
            pattern,
            channel: Some(channel),
            notes: vec![copy],
        }],
    );
    let copy_id = u32::try_from(result[0]["notes"][0].as_u64().unwrap()).unwrap();
    assert_ne!(copy_id, 0);
    assert_ne!(copy_id, untouched.id.0);
    assert_ne!(copy_id, original);
    let notes = &s.project.patterns[0].notes;
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].id.0, copy_id);
    assert_eq!(notes[1].id.0, untouched.id.0);
    let after = snapshot(&s);
    round_trip(&mut s, before, after);
}

#[test]
fn playlist_gesture_preserves_clip_identity_and_undoes_as_one_step() {
    let mut s = fixture();
    let pattern = s.project.patterns[0].id.0;
    let result = apply(
        &mut s,
        vec![
            command(json!({"op":"add_clip","track":1,"position":0,"length":384,"pattern":pattern})),
            command(
                json!({"op":"add_clip","track":2,"position":384,"length":384,"pattern":pattern}),
            ),
        ],
    );
    let clips = [id(&result[0], "clip"), id(&result[1], "clip")];
    s.history.reset();
    let before = snapshot(&s);
    let gesture = control::begin_in(&mut s, Some("Move clips"));
    for delta in [24, 48, 96] {
        control::apply_run_in(
            &mut s,
            &By::User,
            gesture,
            vec![
                command(json!({"op":"set_clip","clip":clips[0],"position":delta,"track":3})),
                command(json!({"op":"set_clip","clip":clips[1],"position":384+delta})),
            ],
        )
        .unwrap();
    }
    control::end_in(&mut s, gesture).unwrap();
    assert_eq!(s.history.done(), 1);
    let p = s.project.arrangement().unwrap();
    assert_eq!(
        (p.clips[0].id.0, p.clips[0].position, p.clips[0].track),
        (clips[0], 96, 2)
    );
    assert_eq!((p.clips[1].id.0, p.clips[1].position), (clips[1], 480));
    let after = snapshot(&s);
    round_trip(&mut s, before, after);
}

#[test]
fn mixer_fader_uses_a_small_undo_and_coalesces_mixed_track_edits() {
    let mut s = fixture();
    let track = s.project.mixer[1].id.0;
    let volume = |v| command(json!({"op":"set_track","track":track,"volume":v}));
    let undo = volume(0.4).undo_now(&s).unwrap();
    assert!(
        matches!(undo, Command::Put(t) if matches!(*t, Taken::TrackVolume(id, _) if id == track))
    );
    let before = snapshot(&s);
    let gesture = control::begin_in(&mut s, Some("Move mixer fader"));
    for edit in [
        volume(0.4),
        command(json!({"op":"set_track","track":track,"name":"Drums","volume":0.5})),
        volume(0.7),
    ] {
        control::apply_run_in(&mut s, &By::User, gesture, vec![edit]).unwrap();
    }
    control::end_in(&mut s, gesture).unwrap();
    assert_eq!(s.history.done(), 1);
    assert_eq!(s.project.mixer[1].volume, Some(0.7));
    assert_eq!(s.project.mixer[1].name.as_deref(), Some("Drums"));
    let after = snapshot(&s);
    round_trip(&mut s, before, after);
}

#[test]
fn bulk_clip_marker_and_point_copies_keep_unique_ids() {
    let mut s = fixture();
    let pattern = s.project.patterns[0].id.0;
    let target = target::channel(s.project.channels[0].index, target::CHANNEL_VOLUME);
    let results = apply(
        &mut s,
        vec![
            command(json!({"op":"add_clip","track":1,"position":0,"length":384,"pattern":pattern})),
            command(json!({"op":"add_marker","marker":{"position":0,"name":"Intro"}})),
            command(json!({"op":"add_channel","kind":"automation","target":target})),
        ],
    );
    let automation = id(&results[2], "channel");
    let row = control::command::channel_row(&s.project, automation).unwrap();
    let index = s.project.channels[row].index;
    let arr = s.project.arrangement().unwrap();
    let mut clip = ClipIn::of(&arr.clips[0], &s.project);
    let mut marker = MarkerIn::of(&arr.markers[0]);
    let original_clip = clip.id.unwrap();
    let original_marker = marker.id.unwrap();
    clip.position = 384;
    marker.position = 384;
    let mut clips = vec![ClipIn::of(&arr.clips[0], &s.project)];
    clips.push(clip);
    let mut markers = vec![MarkerIn::of(&arr.markers[0])];
    markers.push(marker);
    let mut points: Vec<_> = s
        .project
        .automation(index)
        .unwrap()
        .points
        .iter()
        .map(PointIn::of)
        .collect();
    let original_point = points[0].id.unwrap();
    let mut point = points[0].clone();
    point.beat = 2.0;
    points.push(point);
    s.history.reset();
    let before = snapshot(&s);
    apply(
        &mut s,
        vec![
            Command::SetClips { clips },
            Command::SetMarkers { markers },
            Command::SetPoints {
                channel: automation,
                points,
            },
        ],
    );
    let arr = s.project.arrangement().unwrap();
    assert_eq!(arr.clips[0].id.0, original_clip);
    assert_ne!(arr.clips[1].id.0, original_clip);
    assert_eq!(arr.markers[0].id.0, original_marker);
    assert_ne!(arr.markers[1].id.0, original_marker);
    let points = &s.project.automation(index).unwrap().points;
    assert_eq!(points[0].id.0, original_point);
    assert_ne!(points[1].id.0, points[2].id.0);
    assert_ne!(points[2].id.0, original_point);
    let after = snapshot(&s);
    round_trip(&mut s, before, after);
}

#[test]
fn rack_reorder_keeps_automation_target_and_point_ids() {
    let mut s = fixture();
    let channels: Vec<_> = s.project.channels.iter().map(|c| c.id.0).collect();
    let target0 = target::channel(0, target::CHANNEL_VOLUME);
    let target1 = target::channel(1, target::CHANNEL_PAN);
    let result = apply(
        &mut s,
        vec![command(
            json!({"op":"add_channel","kind":"automation","target":target0}),
        )],
    );
    let automation = id(&result[0], "channel");
    apply(
        &mut s,
        vec![command(
            json!({"op":"set_targets","channel":automation,"targets":[target0,target1]}),
        )],
    );
    let row = control::command::channel_row(&s.project, automation).unwrap();
    let auto_index = s.project.channels[row].index;
    let mut points: Vec<_> = s
        .project
        .automation(auto_index)
        .unwrap()
        .points
        .iter()
        .map(PointIn::of)
        .collect();
    assert!(points.len() >= 2);
    points[0].value = 0.2;
    apply(
        &mut s,
        vec![Command::SetPoints {
            channel: automation,
            points,
        }],
    );
    s.history.reset();
    let before = snapshot(&s);
    apply(
        &mut s,
        vec![command(
            json!({"op":"move_channel","channel":channels[0],"row":1}),
        )],
    );
    let row0 = control::command::channel_row(&s.project, channels[0]).unwrap();
    let row1 = control::command::channel_row(&s.project, channels[1]).unwrap();
    assert_eq!((row0, row1), (1, 0));
    let auto = s.project.automation(auto_index).unwrap();
    assert_eq!(
        auto.targets,
        [
            target::channel(s.project.channels[row0].index, target::CHANNEL_VOLUME),
            target::channel(s.project.channels[row1].index, target::CHANNEL_PAN),
        ]
    );
    let after = snapshot(&s);
    round_trip(&mut s, before, after);
}

#[test]
fn structural_copies_get_distinct_ids_and_keep_them_through_history() {
    let mut s = fixture();
    let channel = s.project.channels[0].id.0;
    let pattern = s.project.patterns[0].id.0;
    let target = target::channel(s.project.channels[0].index, target::CHANNEL_VOLUME);
    let result = apply(
        &mut s,
        vec![command(
            json!({"op":"add_channel","kind":"automation","target":target}),
        )],
    );
    let automation = id(&result[0], "channel");
    let row = control::command::channel_row(&s.project, automation).unwrap();
    let original_index = s.project.channels[row].index;
    let original_points: Vec<_> = s
        .project
        .automation(original_index)
        .unwrap()
        .points
        .iter()
        .map(|p| p.id.0)
        .collect();
    s.history.reset();
    let before = snapshot(&s);

    let mut notes: Vec<_> = s.project.patterns[0]
        .notes
        .iter()
        .map(|n| NoteIn::of(n, s.project.channels[n.channel as usize].id.0))
        .collect();
    let original_note = notes[0].id.unwrap();
    let mut copy = notes[0].clone();
    copy.position = 192;
    notes.push(copy);
    let results = apply(
        &mut s,
        vec![
            command(json!({"op":"clone_channel","channel":automation,"at_end":true})),
            Command::SetNotes {
                pattern,
                channel: None,
                notes,
            },
        ],
    );
    let copy_id = id(&results[0], "channel");
    assert_ne!(copy_id, automation);
    assert_eq!(s.project.channels[0].id.0, channel);
    let copy_row = control::command::channel_row(&s.project, copy_id).unwrap();
    let copy_auto = s
        .project
        .automation(s.project.channels[copy_row].index)
        .unwrap();
    assert_eq!(copy_auto.targets, [target]);
    assert_eq!(copy_auto.points.len(), original_points.len());
    for (point, original) in copy_auto.points.iter().zip(original_points) {
        assert_ne!(
            point.id.0, original,
            "copied automation points need their own ids"
        );
    }
    let note_ids: Vec<_> = s.project.patterns[0].notes.iter().map(|n| n.id.0).collect();
    assert_eq!(note_ids[0], original_note);
    assert_eq!(
        note_ids
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        note_ids.len()
    );
    assert_eq!(s.history.done(), 1);
    let after = snapshot(&s);
    round_trip(&mut s, before, after);
}

#[test]
fn large_pattern_edits_preserve_note_data_and_ids() {
    let settings = SettingsStore::memory();
    let mut project = projects::default_project(&settings);
    project.patterns[0].notes = (0..8192)
        .map(|n| {
            let mut note = model::Note::step(0, n * 24);
            note.velocity = (n % 120 + 1) as u8;
            note
        })
        .collect();
    let mut s = Session::new(project, Transport::new(None), settings);
    control::settle_in(&mut s);
    let before = snapshot(&s);
    let channel = s.project.channels[0].id.0;
    let pattern = s.project.patterns[0].id.0;
    let notes: Vec<_> = s.project.patterns[0]
        .notes
        .iter()
        .rev()
        .map(|n| NoteIn::of(n, channel))
        .collect();
    apply(
        &mut s,
        vec![Command::SetNotes {
            pattern,
            channel: None,
            notes,
        }],
    );
    assert_eq!(
        s.project.patterns[0].notes[0].id.0,
        before.project.patterns[0].notes[8191].id.0
    );
    assert_eq!(
        s.project.patterns[0].notes[0].velocity,
        before.project.patterns[0].notes[8191].velocity
    );
    let after = snapshot(&s);
    round_trip(&mut s, before, after);
}

#[test]
fn failed_composite_and_dry_run_leave_no_edit_or_history() {
    let mut s = fixture();
    let channel = s.project.channels[0].id.0;
    let before = snapshot(&s);
    let valid = || command(json!({"op":"set_channel","channel":channel,"volume":0.4}));
    let invalid = || command(json!({"op":"set_channel","channel":u32::MAX,"volume":0.3}));
    assert!(control::apply_in(&mut s, &By::User, None, vec![valid(), invalid()]).is_err());
    assert_eq!(snapshot(&s), before);
    assert_eq!(s.history.done(), 0);
    assert!(
        !control::dry_run_in(&mut s, vec![valid()], 0)
            .unwrap()
            .is_empty()
    );
    assert_eq!(snapshot(&s), before);
    assert_eq!(s.history.done(), 0);
}

#[test]
fn watched_dry_runs_failed_edits_and_noops_do_not_report_project_changes() {
    let mut s = fixture();
    let channel = s.project.channels[0].id.0;
    s.control.watched = true;
    let tempo = s.tempo();
    s.control.saw(&s.project, tempo);
    assert!(!s.control.changed_since_seen(&s.project, tempo));

    let valid = || command(json!({"op":"set_channel","channel":channel,"volume":0.4}));
    let invalid = || command(json!({"op":"set_channel","channel":u32::MAX,"volume":0.3}));
    control::dry_run_in(&mut s, vec![valid()], 0).unwrap();
    assert!(
        !s.control.changed_since_seen(&s.project, tempo),
        "dry run must not emit a change"
    );
    assert!(control::apply_in(&mut s, &By::User, None, vec![valid(), invalid()]).is_err());
    assert!(
        !s.control.changed_since_seen(&s.project, tempo),
        "rollback must not emit a change"
    );
    s.project.set_tempo(tempo);
    assert!(
        !s.control.changed_since_seen(&s.project, tempo),
        "setting the current value is a no-op"
    );

    s.project.set_tempo(tempo + 1.0);
    assert!(
        s.control.changed_since_seen(&s.project, tempo + 1.0),
        "real edits are reported"
    );
    assert!(
        !s.control.changed_since_seen(&s.project, tempo + 1.0),
        "a change is reported once"
    );
}

#[cfg(feature = "stock-trio")]
#[test]
fn hosted_plugin_parameter_and_state_follow_undo_redo() {
    use session::plugins::Plugins;
    fn idle_plugin(session: &Session, row: usize) {
        let mut plugin = session.plugins.hosted[&row].plugin.lock().unwrap();
        plugin.idle();
        plugin.flush_pending();
    }
    let settings = SettingsStore::memory();
    let mut project = projects::default_project(&settings);
    let row = projects::add_plugin_channel(&mut project, session::osc3::LEMON_TRIO);
    let mut s = Session::new(project, Transport::new(None), settings);
    control::settle_in(&mut s);
    s.plugins = Plugins::builtins();
    let index = s.plugins.index_of(session::osc3::LEMON_TRIO).unwrap();
    s.plugins.create(row, index).unwrap();
    s.hosted_rows.push(row);
    let owner = s.project.channels[row].id.0;
    let info = s
        .plugins
        .param_infos(row)
        .into_iter()
        .find(|p| {
            !p.read_only
                && !p.hidden
                && !p.bypass
                && (p.steps == 0 || p.steps >= 10)
                && s.plugins.param_value(row, p.id).is_some()
        })
        .unwrap();
    let old = s.plugins.param_value(row, info.id).unwrap();
    let requested = if old < 0.5 { 0.8 } else { 0.2 };
    s.control.saw_param(owner, info.id, old);
    apply(
        &mut s,
        vec![Command::SetParam {
            owner,
            param: info.id,
            value: requested,
            from: Some(old),
        }],
    );
    control::host::host_commands(&mut s);
    idle_plugin(&s, row);
    let new = s.plugins.param_value(row, info.id).unwrap();
    assert!((new - requested).abs() < 0.051 && (new - old).abs() > 0.1);
    assert!(history::undo_in(&mut s).is_some());
    control::host::host_commands(&mut s);
    idle_plugin(&s, row);
    assert!((s.plugins.param_value(row, info.id).unwrap() - old).abs() < 1e-5);
    assert!(history::redo_in(&mut s).is_some());
    control::host::host_commands(&mut s);
    idle_plugin(&s, row);
    assert!((s.plugins.param_value(row, info.id).unwrap() - new).abs() < 1e-5);

    let old_state = s.plugins.state(row).unwrap();
    let requested = if new < 0.5 { 0.8 } else { 0.2 };
    {
        let mut plugin = s.plugins.hosted[&row].plugin.lock().unwrap();
        assert!(plugin.set_param(info.id, requested));
    }
    assert!(s.plugins.set_state(row, &old_state));
    {
        let mut plugin = s.plugins.hosted[&row].plugin.lock().unwrap();
        plugin.flush_pending();
    }
    let restored = s.plugins.param_value(row, info.id).unwrap();
    assert!(
        (restored - new).abs() < 1e-5,
        "state supersedes queued edits: restored {restored}, expected {new}"
    );
    {
        let mut plugin = s.plugins.hosted[&row].plugin.lock().unwrap();
        assert!(plugin.set_param(info.id, requested));
        plugin.idle();
        plugin.flush_pending();
    }
    let other = s.plugins.param_value(row, info.id).unwrap();
    assert!((other - new).abs() > 0.1);
    let new_state = s.plugins.state(row).unwrap();
    assert!(s.plugins.set_state(row, &old_state));
    apply(
        &mut s,
        vec![Command::SetPluginState {
            owner,
            state: new_state,
        }],
    );
    control::host::host_commands(&mut s);
    assert!((s.plugins.param_value(row, info.id).unwrap() - other).abs() < 1e-5);
    assert!(history::undo_in(&mut s).is_some());
    control::host::host_commands(&mut s);
    assert!((s.plugins.param_value(row, info.id).unwrap() - new).abs() < 1e-5);
    assert!(history::redo_in(&mut s).is_some());
    control::host::host_commands(&mut s);
    assert!((s.plugins.param_value(row, info.id).unwrap() - other).abs() < 1e-5);
}

#[cfg(feature = "stock-trio")]
#[test]
fn saving_immediately_captures_pending_hosted_parameters() {
    use session::{plugins::Plugins, project_io};

    let settings = SettingsStore::memory();
    let mut project = projects::default_project(&settings);
    let row = projects::add_plugin_channel(&mut project, session::osc3::LEMON_TRIO);
    let mut s = Session::new(project, Transport::new(None), settings);
    control::settle_in(&mut s);
    s.plugins = Plugins::builtins();
    let index = s.plugins.index_of(session::osc3::LEMON_TRIO).unwrap();
    s.plugins.create(row, index).unwrap();
    s.hosted_rows.push(row);
    let owner = s.project.channels[row].id.0;
    let info = s
        .plugins
        .param_infos(row)
        .into_iter()
        .find(|p| {
            !p.read_only
                && !p.hidden
                && !p.bypass
                && (p.steps == 0 || p.steps >= 10)
                && s.plugins.param_value(row, p.id).is_some()
        })
        .unwrap();
    let old = s.plugins.param_value(row, info.id).unwrap();
    let requested = if old < 0.5 { 0.8 } else { 0.2 };
    s.control.saw_param(owner, info.id, old);
    apply(
        &mut s,
        vec![Command::SetParam {
            owner,
            param: info.id,
            value: requested,
            from: Some(old),
        }],
    );

    // Save before a host tick or audio block has delivered the command to the plugin.
    let path = std::env::temp_dir().join(format!("haze-pending-param-{}.hz", std::process::id()));
    let snapshot =
        project_io::prepare_save_snapshot(&mut s, &path, 1, Vec::new(), &mut |_| {}).unwrap();
    let fl = snapshot.project.channels[row]
        .plugin_state
        .as_deref()
        .unwrap();
    let state = lemon_3x_osc::params::plugin_state_from_fl(fl);
    s.plugins.create_with(row + 1, index, Some(&state)).unwrap();
    let saved = s.plugins.param_value(row + 1, info.id).unwrap();
    assert!((saved - requested).abs() < 0.051 && (saved - old).abs() > 0.1);

    // The host may also hold an edit until the next audio block after the command was dispatched.
    {
        let mut plugin = s.plugins.hosted[&row].plugin.lock().unwrap();
        assert!(plugin.set_param(info.id, old));
    }
    let state = s.plugins.state(row).unwrap();
    s.plugins.create_with(row + 2, index, Some(&state)).unwrap();
    let saved = s.plugins.param_value(row + 2, info.id).unwrap();
    assert!((saved - old).abs() < 0.051 && (saved - requested).abs() > 0.1);
}
