// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Exercise Hazeum through the real CLAP host and .hz project loader, without devices or windows.

#![cfg(feature = "stock-hazeum")]

use serde_json::Value;
use session::plugins::{HAZEUM, Plugins};
use session::session::Session;
use session::settings_file::SettingsStore;
use session::transport::Transport;
use session::{loading, project_io, project_plugins, projects};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

// NIH-plug's stable CLAP parameter IDs. Keep the original string IDs in these tests so a renamed
// parameter or a reordered automation index is detected at the host boundary.
fn parameter_id(name: &str) -> u32 {
    name.bytes().fold(0u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(u32::from(byte))
    }) & 0x7fff_ffff
}

fn set(session: &Session, row: usize, name: &str, value: f64) {
    let mut plugin = session.plugins.hosted[&row].plugin.lock().unwrap();
    assert!(
        plugin.set_param(parameter_id(name), value),
        "missing parameter {name}"
    );
    plugin.flush_pending();
}

fn value(session: &Session, row: usize, name: &str) -> f64 {
    session
        .plugins
        .param_value(row, parameter_id(name))
        .unwrap_or_else(|| panic!("missing parameter {name}"))
}

fn state(session: &Session, row: usize) -> Value {
    let bytes = session.plugins.state(row).expect("plugin state");
    serde_json::from_slice(hostlink::state::json(&bytes).1).expect("NIH-plug JSON")
}

fn install_state(session: &Session, row: usize, state: &Value) {
    assert!(
        session
            .plugins
            .set_state(row, &serde_json::to_vec(state).unwrap())
    );
}

fn new_session() -> Session {
    let settings = SettingsStore::memory();
    let project = projects::empty_project(&settings);
    let mut session = Session::new(project, Transport::new(None), settings);
    session.plugins = Plugins::builtins();
    session.plugins.set_rate(RATE);
    session
}

fn new_hosted_session() -> (Session, usize) {
    let settings = SettingsStore::memory();
    let mut project = projects::empty_project(&settings);
    let row = projects::add_plugin_channel(&mut project, HAZEUM);
    let mut session = Session::new(project, Transport::new(None), settings);
    session.plugins = Plugins::builtins();
    session.plugins.set_rate(RATE);
    let index = session.plugins.index_of(HAZEUM).expect("built-in Hazeum");
    session.plugins.create(row, index).unwrap();
    (session, row)
}

fn reopen(session: &mut Session, path: &std::path::Path, row: usize) {
    let (result, message) = project_io::save(session, path);
    assert!(result.is_ok(), "{message}: {result:?}");

    // Use the actual asynchronous headless loader rather than recreating the plugin by hand.
    let mut reopened = new_session();
    project_io::open_headless(&mut reopened, path).expect("open saved .hz");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while loading::tick(&mut reopened, false) != Some(true) {
        assert!(
            std::time::Instant::now() < deadline,
            "project loader timed out"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let reference = project_plugins::wrapped_channel(&reopened.project.channels[row])
        .expect("saved plugin wrapper");
    assert_eq!(reference.name, HAZEUM);
    assert!(
        reopened.plugins.hosted.contains_key(&row),
        "Hazeum did not load"
    );
    *session = reopened;
}

fn render(session: &Session, row: usize, automation: Option<(&str, f64)>) -> Vec<f32> {
    let mut plugin = session.plugins.hosted[&row].plugin.lock().unwrap();
    plugin.flush_pending();
    plugin.reset();
    plugin.note_on(0, 69, 0.8);
    if let Some((name, value)) = automation {
        let index = (0..plugin.param_count())
            .find(|&index| {
                plugin
                    .param_info(index)
                    .is_some_and(|info| info.id == parameter_id(name))
            })
            .unwrap_or_else(|| panic!("missing automation parameter {name}"));
        plugin.param(128, index as u32, value);
    }
    let mut audio = Vec::with_capacity(BLOCK * 32 * 2);
    for _ in 0..32 {
        let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
        plugin.process(RATE, &mut left, &mut right);
        audio.extend_from_slice(&left);
        audio.extend_from_slice(&right);
    }
    assert!(
        audio.iter().all(|sample| sample.is_finite()),
        "non-finite audio"
    );
    audio
}

fn peak(audio: &[f32]) -> f32 {
    audio
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()))
}

fn difference(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .fold(0.0f32, |max, (a, b)| max.max((a - b).abs()))
}

// Different waveforms and two frames per table make each oscillator and its position audible.
fn table(slot: usize) -> Vec<Vec<f32>> {
    (0..2)
        .map(|frame| {
            (0..128)
                .map(|n| {
                    let phase = n as f32 / 128.0;
                    let angle = phase * std::f32::consts::TAU;
                    match (slot, frame) {
                        (0, 0) => angle.sin(),
                        (0, _) => (2.0 * angle).sin() * 0.8,
                        (1, 0) => 2.0 * phase - 1.0,
                        (1, _) => (3.0 * angle).sin() * 0.8,
                        (2, 0) => {
                            if phase < 0.5 {
                                0.8
                            } else {
                                -0.8
                            }
                        }
                        (2, _) => (4.0 * angle).sin() * 0.8,
                        (3, 0) => 1.0 - 4.0 * (phase - 0.5).abs(),
                        _ => (5.0 * angle).sin() * 0.8,
                    }
                })
                .collect()
        })
        .collect()
}

fn edit_tables(session: &Session, row: usize) {
    let mut saved = state(session, row);
    saved["fields"]["wavetable"] = Value::String(serde_json::to_string(&table(0)).unwrap());
    let extras: Vec<_> = (1..4).map(table).collect();
    saved["fields"]["wavetable-bank"] = Value::String(serde_json::to_string(&extras).unwrap());
    install_state(session, row, &saved);
}

#[test]
fn edited_bank_parameters_and_automation_survive_hz_and_render_identically() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Hazeum edited.hz");
    let (mut session, row) = new_hosted_session();
    edit_tables(&session, row);
    for (name, value) in [
        ("oa_table", 1.0 / 3.0),
        ("oa_lvl", 0.65),
        ("position", 0.23),
        ("ob_on", 1.0),
        ("ob_follow-table", 0.0),
        ("ob_table", 2.0 / 3.0),
        ("ob_follow", 0.0),
        ("ob_pos", 0.42),
        ("ob_lvl", 0.27),
        ("ob_pan", 0.35),
        ("oc_on", 1.0),
        ("oc_follow-table", 0.0),
        ("oc_table", 1.0),
        ("oc_follow", 0.0),
        ("oc_pos", 0.68),
        ("oc_lvl", 0.23),
        ("oc_pan", 0.65),
        ("macro1", 0.4),
    ] {
        set(&session, row, name, value);
    }
    let names = [
        "oa_table",
        "oa_lvl",
        "position",
        "ob_on",
        "ob_follow-table",
        "ob_table",
        "ob_follow",
        "ob_pos",
        "oc_on",
        "oc_follow-table",
        "oc_table",
        "oc_follow",
        "oc_pos",
        "macro1",
    ];
    let expected_values: Vec<_> = names
        .iter()
        .map(|name| value(&session, row, name))
        .collect();
    let expected_state = state(&session, row);
    let expected = render(&session, row, None);
    assert!(
        peak(&expected) > 0.01,
        "edited instrument must produce audio"
    );
    let automated = render(&session, row, Some(("oa_table", 0.0)));
    assert!(
        difference(&expected, &automated) > 0.001,
        "automation must change the sound"
    );

    // Automation is a live edit. Restore the pre-automation state before saving the project.
    install_state(&session, row, &expected_state);
    reopen(&mut session, &path, row);
    for (name, expected) in names.into_iter().zip(expected_values) {
        let actual = value(&session, row, name);
        assert!(
            (actual - expected).abs() < 0.0001,
            "{name}: {actual} != {expected}"
        );
    }
    let restored = render(&session, row, None);
    assert!(
        peak(&restored) > 0.01,
        "restored instrument must produce audio"
    );
    assert!(
        difference(&expected, &restored) < 0.0001,
        "render changed after save: {}",
        difference(&expected, &restored)
    );
    let restored_automation = render(&session, row, Some(("oa_table", 0.0)));
    assert!(
        difference(&automated, &restored_automation) < 0.0001,
        "automation changed after save"
    );

    // Solo each oscillator and change its table to demonstrate independent audible controls.
    for (osc, active_table) in [("oa", 1.0 / 3.0), ("ob", 2.0 / 3.0), ("oc", 1.0)] {
        for candidate in ["oa", "ob", "oc"] {
            set(
                &session,
                row,
                &format!("{candidate}_on"),
                if candidate == osc { 1.0 } else { 0.0 },
            );
        }
        set(&session, row, &format!("{osc}_table"), active_table);
        let solo = render(&session, row, None);
        assert!(peak(&solo) > 0.005, "{osc} must produce audio");
        set(&session, row, &format!("{osc}_table"), 0.0);
        let changed = render(&session, row, None);
        assert!(
            difference(&solo, &changed) > 0.001,
            "{osc}'s table selection must affect audio"
        );
    }
}

#[test]
fn legacy_state_keeps_wavetable_parameters_and_automation_through_hz() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Hazeum legacy.hz");
    let (mut session, row) = new_hosted_session();
    let mut legacy = state(&session, row);
    // Original Hazeum IDs, including the original nested parameter prefixes.
    let mut ids: Vec<String> = [
        "oversampling",
        "frame-size",
        "position",
        "voices",
        "detune",
        "spread",
        "phase",
        "sub",
        "noise",
        "attack",
        "decay",
        "sustain",
        "release",
        "level",
        "filter-mode",
        "cutoff",
        "resonance",
        "mod-mode",
        "mod-ratio",
        "mod-depth",
        "warp-mode",
        "warp-amount",
        "voice-mode",
        "glide",
        "fx_chorus-mix",
        "fx_chorus-rate",
        "fx_chorus-depth",
        "fx_delay-mix",
        "fx_delay-time",
        "fx_delay-feedback",
        "fx_delay-mode",
        "lfo1_wave",
        "lfo1_rate",
        "lfo2_wave",
        "lfo2_rate",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    for route in 1..=4 {
        for field in ["source", "target", "amount"] {
            ids.push(format!("route{route}_{field}"));
        }
    }
    // Existing projects can address parameters by position as well as by ID.
    // The original oscillator B extension followed the 47 original parameters.
    let mut indices = ids.clone();
    indices.extend(
        [
            "ob_on", "ob_oct", "ob_semi", "ob_fine", "ob_ph", "ob_lvl", "ob_pan", "ob_uni",
            "ob_det", "ob_spr",
        ]
        .map(str::to_owned),
    );
    let infos = session.plugins.param_infos(row);
    for (index, name) in indices.iter().enumerate() {
        assert_eq!(
            infos[index].id,
            parameter_id(name),
            "legacy automation index {index}: {name}"
        );
    }
    let params = legacy["params"].as_object_mut().unwrap();
    params.retain(|name, _| ids.contains(name));
    assert_eq!(params.len(), ids.len(), "legacy ID changed");
    params.insert("position".into(), serde_json::json!({"f32": 0.37}));
    legacy["fields"] = serde_json::json!({"wavetable": serde_json::to_string(&table(1)).unwrap()});
    install_state(&session, row, &legacy);
    assert!((value(&session, row, "position") - 0.37).abs() < 0.0001);
    let before = render(&session, row, None);
    assert!(peak(&before) > 0.01);
    let automated = render(&session, row, Some(("position", 1.0)));
    assert!(difference(&before, &automated) > 0.001);
    install_state(&session, row, &legacy);
    reopen(&mut session, &path, row);
    assert!((value(&session, row, "position") - 0.37).abs() < 0.0001);
    let after = render(&session, row, None);
    assert!(peak(&after) > 0.01);
    assert!(
        difference(&before, &after) < 0.0001,
        "legacy render changed: {}",
        difference(&before, &after)
    );
    let after_automation = render(&session, row, Some(("position", 1.0)));
    assert!(difference(&automated, &after_automation) < 0.0001);
}

#[test]
fn preset_identity_survives_a_project_roundtrip() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Hazeum preset identity.hz");
    let (mut session, row) = new_hosted_session();
    let mut saved = state(&session, row);
    let identity = serde_json::json!([
        "01234567-89ab-4cde-8fab-0123456789ab",
        "11234567-89ab-4cde-8fab-0123456789ab",
        "Glass Keys",
        [["level", 0.5]],
        12345,
        67890
    ])
    .to_string();
    saved["fields"]["preset-identity"] = Value::String(identity.clone());
    install_state(&session, row, &saved);
    reopen(&mut session, &path, row);
    assert_eq!(
        state(&session, row)["fields"]["preset-identity"],
        Value::String(identity)
    );
}
