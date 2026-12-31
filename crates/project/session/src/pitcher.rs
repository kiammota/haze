// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Import of the engine-hosted Pitcher state observed in Image-Line's FL Studio 2026 demo and render test.

use std::collections::BTreeSet;

use flp::wrapper::{self, WRAPPER};
use model::{PluginRef, Project, target};
use serde_json::{Value, json};

use crate::plugins::HAZE_TUNE;

const PITCHER: &str = "Pitcher";
// Position of `speed` in HazeTune's parameter list, after correction mode, key and scale.
const SPEED_INDEX: u16 = 3;
const MAX_ARCHIVED_STATE: usize = 64 * 1024;

fn state(raw: &[u8], track: u16, slot: u8) -> Vec<u8> {
    let mut params = serde_json::Map::new();
    let mut unmapped = Vec::new();
    if matches!(raw.len(), 160 | 164)
        && raw.starts_with(b"SSLF\x98\0\0\x001RTP")
        && raw[160..].iter().all(|&byte| byte == 0)
    {
        let read = |offset| f32::from_le_bytes(raw[offset..][..4].try_into().unwrap());
        let unit = |offset| {
            let value = read(offset);
            (0.0..=1.0).contains(&value).then_some(value)
        };
        let flag = |offset| match read(offset) {
            0.0 => Some(false),
            1.0 => Some(true),
            _ => None,
        };
        if let Some(speed) = unit(12) {
            params.insert(
                "speed".into(),
                json!({"f32": (1.0 - speed) * haze_tune::MAX_RETUNE_MS}),
            );
            // Pitcher has one speed control. Avoid adding sustained-note and vibrato modifiers to that curve.
            for id in ["humanize", "flex", "vibrato"] {
                params.insert(id.into(), json!({"f32": 0.0}));
            }
        } else {
            unmapped.push("correction speed");
        }
        let fine = unit(24);
        if let Some(fine) = fine {
            params.insert("transpose".into(), json!({"f32": fine * 2.0 - 1.0}));
        } else {
            unmapped.push("fine tune");
        }
        match flag(28) {
            Some(true) => {
                params.insert("mix".into(), json!({"f32": 0.0}));
            }
            Some(false) => {}
            None => unmapped.push("global bypass"),
        }
        let bypass = (0..12)
            .map(|i| flag(32 + i * 4))
            .collect::<Option<Vec<_>>>();
        if let Some(bypass) = bypass {
            let mask = bypass
                .into_iter()
                .enumerate()
                .fold(0, |mask, (i, b)| mask | (i32::from(b) << i));
            params.insert("note-bypass".into(), json!({"i32": mask}));
        } else {
            unmapped.push("note bypass values");
        }
        if let Some(preserve) = flag(100) {
            params.insert("preserve".into(), json!({"bool": preserve}));
        } else {
            unmapped.push("formant switch");
        }
        if let Some(reference) = (400.0..=480.0).contains(&read(104)).then(|| read(104)) {
            params.insert("reference".into(), json!({"f32": reference}));
        } else if read(104) != 0.5 {
            unmapped.push("reference pitch encoding");
        }
        let midi = match (flag(112), flag(116), flag(120)) {
            (Some(false), Some(false), Some(false)) => Some(0),
            (Some(true), Some(false), Some(false)) => Some(1),
            (Some(true), Some(true), Some(false)) => Some(2),
            (_, _, Some(true)) => {
                unmapped.push("polyphonic harmonization, harmony pan, mix and velocity");
                // Single-note targeting still works when the port is set to match the source.
                Some(2)
            }
            _ => None,
        };
        if let Some(midi) = midi {
            params.insert("midi".into(), json!({"i32": midi}));
            if midi != 0 {
                unmapped.push("MIDI port encoding");
            }
        } else {
            unmapped.push("MIDI mode");
        }
        let note_bytes = &raw[144..156];
        if note_bytes.iter().all(|&n| n < 2) {
            let mask = note_bytes
                .iter()
                .enumerate()
                .fold(0, |m, (i, &n)| m | (u16::from(n) << i));
            // FL's demo has a G# major mask and enabled scale selectors. With the selectors unset,
            // preserve the mask as a custom selection even if it happens to match a diatonic scale.
            let (key, scale) = if mask == 0xfff {
                (0, 0)
            } else if read(124) == 1.0 && read(128) == 1.0 {
                (0..12)
                    .find(|&key| haze_tune::note_mask(key, 1, 0xfff) == mask)
                    .map_or((0, 7), |key| (key, 1))
            } else {
                (0, 7)
            };
            if scale == 7 {
                unmapped.push("key/scale selector encoding (note mask restored)");
            }
            params.insert("key".into(), json!({"i32": key}));
            params.insert("scale".into(), json!({"i32": scale}));
            for (id, &n) in haze_tune::NOTE_IDS.iter().zip(note_bytes) {
                params.insert((*id).into(), json!({"bool": n == 1}));
            }
        } else {
            unmapped.push("enabled-note encoding");
        }
        if !(55.0..=250.0).contains(&read(140)) {
            unmapped.push("minimum frequency encoding");
        } else {
            params.insert("min-hz".into(), json!({"f32": read(140)}));
        }
        if read(108) != 0.0 {
            unmapped.push("reference-channel encoding");
        }
        if read(20) != 0.5 {
            unmapped.push("formant gender offset");
        }
        if read(16) != 1.0 {
            unmapped.push("stereo spread");
        }
        if read(96) != 0.0 || raw[156..160] != [0; 4] {
            unmapped.push("unidentified fields at offsets 96/156");
        }
    } else {
        unmapped.push("unrecognized state header or size");
    }
    let archive = raw.len() <= MAX_ARCHIVED_STATE;
    if !unmapped.is_empty() {
        hazelog::warn!(
            "Pitcher → HazeTune on mixer track {track}, slot {}: {} source bytes; archive per instance: {archive}; unmapped: {}",
            slot + 1,
            raw.len(),
            unmapped.join(", ")
        );
    }
    let fields = if archive {
        json!({ "pitcher-source": serde_json::to_string(raw).unwrap_or_default() })
    } else {
        json!({})
    };
    let body = serde_json::to_vec(&json!({ "params": Value::Object(params), "fields": fields }))
        .unwrap_or_default();
    let mut blob = (body.len() as u64).to_le_bytes().to_vec();
    blob.extend(body);
    blob
}

/// A FL import writes actual HazeTune instances. Slot wet and enable events remain on the same track and slot.
pub fn convert(mut project: Project) -> Project {
    let mut converted = BTreeSet::new();
    for track in &mut project.mixer {
        for (i, slot) in track.slots.iter_mut().enumerate() {
            let Some(slot) = slot
                .as_mut()
                .filter(|slot| slot.name.eq_ignore_ascii_case(PITCHER))
            else {
                continue;
            };
            let index = i as u8;
            let state = state(&slot.state, track.index, index);
            slot.state = wrapper::encode(
                None,
                &PluginRef {
                    format: "clap".into(),
                    id: String::new(),
                    name: HAZE_TUNE.into(),
                    vendor: "Haze".into(),
                    path: format!("{HAZE_TUNE}.clap"),
                    state,
                },
            );
            slot.name = WRAPPER.into();
            converted.insert((track.index, index));
        }
    }
    if converted.is_empty() {
        return project;
    }

    let remap = |id, source: &str| match target::decode(id) {
        target::Target::SlotParam(track, slot, param) if converted.contains(&(track, slot)) => {
            if param == 0 {
                // Verified by the Correction speed lane in Astes – Bien Duro. Retune Speed uses reversed
                // normalization, so curves, initial levels and remote formulas keep their original domain.
                Some(target::slot_param(track, slot, SPEED_INDEX))
            } else {
                hazelog::warn!(
                    "Pitcher → HazeTune: unmapped {source} target {id:#010x} (parameter {param}) on track {track}, slot {}",
                    slot + 1
                );
                None
            }
        }
        _ => Some(id),
    };
    for clip in &mut project.automations {
        clip.targets
            .retain_mut(|t| remap(*t, "automation clip").map(|new| *t = new).is_some());
    }
    for pattern in &mut project.patterns {
        pattern.controls.retain_mut(|p| {
            remap(p.kind, "pattern control point")
                .map(|new| p.kind = new)
                .is_some()
        });
    }
    project.init_controls.retain_mut(|p| {
        remap(p.target, "initial control")
            .map(|new| p.target = new)
            .is_some()
    });
    project.controller_links.retain_mut(|link| {
        remap(link.target(), "controller link")
            .map(|new| link.set_target(new))
            .is_some()
    });
    project
}
#[cfg(test)]
mod tests {
    use super::*;
    use model::{Automation, AutoPoint, Id, MixerTrack, SlotPlugin};

    fn effect_slot(project: &Project, track: u16, k: usize) -> &SlotPlugin {
        project
            .mixer
            .iter()
            .find(|m| m.index == track)
            .unwrap()
            .slots[k]
            .as_ref()
            .unwrap()
    }

    fn write_float(raw: &mut [u8], offset: usize, value: f32) {
        raw[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn hz_round_trip_keeps_the_converted_slot_and_loads_its_full_clap_state() {
        let dir = std::env::temp_dir();
        let input = dir.join(format!("haze-test-pitcher-{}.flp", std::process::id()));
        let saved = dir.join(format!("haze-test-pitcher-{}.hz", std::process::id()));
        let mut project = crate::projects::test_project();
        project
            .arrangements
            .push(flp::project::default_arrangement());
        let track = project
            .mixer
            .iter_mut()
            .find(|m| m.index == 1)
            .expect("insert track");
        let mut raw = vec![0; 160];
        raw[..12].copy_from_slice(b"SSLF\x98\0\0\x001RTP");
        for (offset, value) in [
            (12, 0.75),
            (16, 1.0),
            (20, 0.5),
            (24, 0.5),
            (100, 1.0),
            (104, 442.0),
            (112, 1.0),
            (116, 1.0),
            (140, 82.0),
        ] {
            write_float(&mut raw, offset, value);
        }
        raw[144] = 1;
        raw[148] = 1;
        track.slots[4] = Some(SlotPlugin {
            id: Id::NONE,
            name: PITCHER.into(),
            state: raw,
        });
        track.slot_on[4] = false;
        track.slot_mix[4] = 0.625;
        let mut file = flp::project::create(&project).unwrap();
        crate::project_io::test_flp_for_import(&mut file);
        std::fs::write(&input, file.to_bytes().unwrap()).unwrap();
        let (_, mut imported, _) = crate::project_io::read(&input).unwrap();
        let slot = effect_slot(&imported, 1, 4);
        let mut reference = wrapper::decode(&slot.state).unwrap();
        assert_eq!(reference.name, HAZE_TUNE);
        let mut plugins = crate::plugins::Plugins::builtins();
        plugins.set_rate(48000);
        let index = plugins.effect_index(HAZE_TUNE).unwrap();
        plugins
            .create_effect(1, 4, index, Some(&reference.state))
            .unwrap();
        let key = crate::plugins::fx_key(1, 4);
        let info = plugins.param_infos(key);
        assert_eq!(info[SPEED_INDEX as usize].name, "Retune Speed");
        let value = |name: &str| {
            plugins
                .param_value(key, info.iter().find(|i| i.name == name).unwrap().id)
                .unwrap()
        };
        assert!((value("Retune Speed") - 0.75).abs() < 1e-6);
        assert_eq!(value("MIDI Target"), 1.0); // The last step in the normalized host domain.
        assert_eq!(value("Preserve Formants"), 1.0);

        let blob = plugins.state(key).unwrap();
        let (_, blob) = hostlink::state::json(&blob);
        let mut state: Value = serde_json::from_slice(blob).unwrap();
        state["fields"]["graph"] = json!("[[18,62.5],[19,63.0]]");
        state["params"]["graph-mode"] = json!({"bool": true});
        let plain = serde_json::to_vec(&state).unwrap();
        reference.state = (plain.len() as u64)
            .to_le_bytes()
            .into_iter()
            .chain(plain)
            .collect();
        assert!(plugins.set_state(key, &reference.state));
        crate::project_plugins::store_hosted(&mut imported, &plugins);
        let bytes = flp::project::create(&imported).unwrap().to_bytes().unwrap();
        hz::write_atomic(
            &saved,
            "Haze test",
            "hazetune",
            imported.ppq,
            imported.tempo,
            &bytes,
            &[],
            &[],
        )
        .unwrap();
        let (_, restored, _) = crate::project_io::read(&saved).unwrap();
        let track = restored.mixer.iter().find(|m| m.index == 1).unwrap();
        assert!(!track.slot_on[4]);
        assert_eq!(track.slot_mix[4], 0.625);
        let reference = wrapper::decode(&effect_slot(&restored, 1, 4).state).unwrap();
        plugins
            .create_effect(1, 4, index, Some(&reference.state))
            .unwrap();
        let blob = plugins.state(key).unwrap();
        let (_, body) = hostlink::state::json(&blob);
        let state: Value = serde_json::from_slice(body).unwrap();
        assert_eq!(state["params"]["graph-mode"], json!({"bool": true}));
        let graph: Vec<(u32, f32)> =
            serde_json::from_str(state["fields"]["graph"].as_str().unwrap()).unwrap();
        assert!(graph.contains(&(18, 62.5)) && graph.contains(&(19, 63.0)));
        assert!(state["fields"]["pitcher-source"].as_str().unwrap().len() > 160);
        let _ = std::fs::remove_file(input);
        let _ = std::fs::remove_file(saved);
    }

    #[test]
    fn automation_moves_only_verified_parameters_and_keeps_slot_mix() {
        let base = target::slot_param(1, 4, 0);
        let other = target::slot_param(1, 4, 34);
        let wet = target::slot(1, 4, target::SLOT_MIX);
        let mut track = MixerTrack::new(1);
        track.slots[4] = Some(SlotPlugin {
            id: Id::NONE,
            name: PITCHER.into(),
            state: Vec::new(),
        });
        let point = AutoPoint::new(2.0, 0.42);
        let p = convert(Project {
            mixer: vec![track],
            automations: vec![Automation {
                channel: 0,
                targets: vec![base, other, wet],
                points: vec![point],
                header: Vec::new(),
                tail: Vec::new(),
                lfo: Default::default(),
            }],
            ..Default::default()
        });
        assert_eq!(
            p.automations[0].targets,
            [target::slot_param(1, 4, SPEED_INDEX), wet]
        );
        assert_eq!(p.automations[0].points, [point]);
    }

    #[test]
    #[ignore = "set HAZE_PITCHER_DEMOS to the Image-Line FL Studio 2026 Data directory"]
    fn pitcher_official_flps_import() {
        let root = std::path::PathBuf::from(std::env::var_os("HAZE_PITCHER_DEMOS").unwrap());
        for (file, expected) in [
            ("System/Render tests/Pitcher.flp", 1),
            ("Demo projects/Demo songs/Astes - Bien Duro.flp", 11),
        ] {
            let path = root.join(file);
            let (_, p, _) = crate::project_io::read(&path).unwrap();
            let refs: Vec<_> = p
                .mixer
                .iter()
                .flat_map(|m| m.slots.iter().flatten())
                .filter_map(crate::project_plugins::wrapped_slot)
                .filter(|r| r.name == HAZE_TUNE)
                .collect();
            assert_eq!(refs.len(), expected, "{file}");
            for reference in refs {
                let (_, bytes) = hostlink::state::json(&reference.state);
                let state: Value = serde_json::from_slice(bytes).unwrap();
                assert!(state["params"]["speed"]["f32"].is_number());
            }
            if expected == 11 {
                let speed = p.automation(92).unwrap();
                assert!(
                    speed
                        .targets
                        .contains(&target::slot_param(1, 2, SPEED_INDEX))
                );
                assert!(
                    speed
                        .targets
                        .contains(&target::slot_param(2, 2, SPEED_INDEX))
                );
                assert_eq!(
                    p.automation(133).unwrap().targets,
                    [target::slot(3, 1, target::SLOT_MIX)]
                );
            }
        }
    }
}
