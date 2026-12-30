// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Stable HZUM names for Hazeum parameters. Numeric controls use normalized values;
//! categorical controls use the names below, which are part of the exchange format.

use std::collections::BTreeMap;
use std::marker::PhantomData;
use nih_plug::prelude::{ParamPtr, Params};
use crate::params::WaveParams;
use super::{
    OscillatorSlot, ParamValue, ParameterRegistry, Preset, PresetMeta, Resource, ValidationIssue,
};

struct Choices {
    names: &'static [&'static str],
    legacy: bool,
}

const ON_OFF: &[&str] = &["Off", "On"];
const FILTER: &[&str] = crate::filter::MODE_NAMES;
const WAVE: &[&str] = &["Sine", "Triangle", "Ramp", "Square"];
const OLD_SOURCE: &[&str] = &["Off", "LFO 1", "LFO 2", "Velocity", "Key"];
const OLD_TARGET: &[&str] = &[
    "Off", "Frame", "Pitch", "Level", "Pan", "Cutoff", "FM depth", "Warp",
];
const WARP: &[&str] = crate::modulation::WARP_NAMES;
const TABLE: &[&str] = &["Legacy", "Table 1", "Table 2", "Table 3"];
const ROUTING: &[&str] = &["Filter 1", "Filter 2", "Direct", "Both"];

fn choice(id: &str) -> Option<Choices> {
    let names = match id {
        "oversampling" => &["1x", "2x", "4x"][..],
        "filter-mode" | "f2_mode" => FILTER,
        "mod-mode" => &["Off", "Frequency", "Phase", "Ring"],
        "warp-mode" | "warp2-mode" => WARP,
        "voice-mode" => &["Poly", "Mono", "Legato"],
        "fx_delay-mode" => &["Stereo", "Ping-pong"],
        "fx_ext-route" => &["Post", "Pre"],
        "fx_filter-mode" => &["Low pass", "Band pass", "High pass", "Notch"],
        "oa_table" | "ob_table" | "oc_table" => TABLE,
        "srca_mode" | "srcb_mode" | "srcc_mode" => crate::sources::MODES,
        "sub_shape" => &["Sine", "Triangle", "Saw", "Square"],
        "routing_mode" => &["Serial", "Parallel"],
        "routing_oa" | "routing_ob" | "routing_oc" | "routing_sub" | "routing_noise" => ROUTING,
        "lfo1_wave" | "lfo2_wave" | "lfo3_wave" | "lfo4_wave" => WAVE,
        _ => {
            let (group, field) = id.split_once('_')?;
            if let Some(n) = group
                .strip_prefix("route")
                .and_then(|n| n.parse::<usize>().ok())
                && (1..=16).contains(&n)
            {
                let (names, legacy) = match field {
                    "source" if n <= 4 => (OLD_SOURCE, false),
                    "target" if n <= 4 => (OLD_TARGET, false),
                    "source-v2" if n <= 4 => (crate::params::SOURCE_V2, true),
                    "target-v2" if n <= 4 => (crate::params::TARGET_V2, true),
                    "source" if n > 4 => (crate::params::SOURCE_V2, false),
                    "target" if n > 4 => (crate::params::TARGET_V2, false),
                    "polarity" => (crate::params::POLARITIES, false),
                    _ => return None,
                };
                return Some(Choices { names, legacy });
            }
            if let Some(n) = group
                .strip_prefix("lfo")
                .and_then(|n| n.parse::<usize>().ok())
                && (1..=4).contains(&n)
            {
                return match field {
                    "division" => Some(Choices {
                        names: crate::params::DIVISIONS,
                        legacy: false,
                    }),
                    "retrigger" => Some(Choices {
                        names: crate::params::RETRIGGERS,
                        legacy: false,
                    }),
                    _ => None,
                };
            }
            return None;
        }
    };
    Some(Choices {
        names,
        legacy: false,
    })
}

const EFFECTS: [&str; 7] = [
    "Distortion",
    "Chorus",
    "Phaser",
    "Delay",
    "Reverb",
    "EQ",
    "Compressor",
];
const EXT_EFFECTS: [&str; 5] = ["Flanger", "Bitcrusher", "Stereo", "Multiband", "Filter"];

fn effect_name(index: i32) -> String {
    crate::effects::order_from_index(index)
        .iter()
        .map(|kind| EFFECTS[*kind as usize])
        .collect::<Vec<_>>()
        .join(">")
}
fn effect_index(name: &str) -> Option<i32> {
    let parts: Vec<_> = name.split('>').collect();
    if parts.len() != EFFECTS.len() {
        return None;
    }
    let mut order = crate::effects::Kind::ALL;
    let mut seen = [false; 7];
    for (slot, part) in order.iter_mut().zip(parts) {
        let index = EFFECTS.iter().position(|name| *name == part)?;
        if seen[index] {
            return None;
        }
        seen[index] = true;
        *slot = crate::effects::Kind::ALL[index];
    }
    Some(crate::effects::order_index(order))
}
fn ext_effect_name(index: i32) -> String {
    crate::effects::ext_order_from_index(index)
        .iter()
        .map(|kind| EXT_EFFECTS[*kind as usize])
        .collect::<Vec<_>>()
        .join(">")
}
fn ext_effect_index(name: &str) -> Option<i32> {
    let parts: Vec<_> = name.split('>').collect();
    if parts.len() != EXT_EFFECTS.len() {
        return None;
    }
    let mut order = crate::effects::ExtKind::ALL;
    let mut seen = [false; 5];
    for (slot, part) in order.iter_mut().zip(parts) {
        let index = EXT_EFFECTS.iter().position(|name| *name == part)?;
        if seen[index] {
            return None;
        }
        seen[index] = true;
        *slot = crate::effects::ExtKind::ALL[index];
    }
    Some(crate::effects::ext_order_index(order))
}

/// Pointers remain valid while the borrowed parameter object is alive.
pub struct WaveRegistry<'a> {
    ptrs: BTreeMap<String, ParamPtr>,
    _owner: PhantomData<&'a WaveParams>,
}
impl<'a> WaveRegistry<'a> {
    pub fn new(params: &'a WaveParams) -> Self {
        Self {
            ptrs: params
                .param_map()
                .into_iter()
                .map(|(id, ptr, _)| (id, ptr))
                .collect(),
            _owner: PhantomData,
        }
    }

    /// Converts a host-normalized value into the stable exchange representation.
    pub fn from_normalized(&self, id: &str, norm: f32) -> Result<ParamValue, String> {
        let p = self
            .ptrs
            .get(id)
            .ok_or_else(|| format!("Unknown parameter {id}"))?;
        if !norm.is_finite() || !(0.0..=1.0).contains(&norm) {
            return Err(format!("Invalid value for {id}"));
        }
        if matches!(p, ParamPtr::BoolParam(_)) {
            return Ok(ParamValue::Enum(ON_OFF[usize::from(norm >= 0.5)].into()));
        }
        // SAFETY: every pointer is owned by the WaveParams borrowed by this registry.
        let index = unsafe { p.preview_plain(norm) }.round() as i32;
        if id == "fx_order" {
            return Ok(ParamValue::Enum(effect_name(index)));
        }
        if id == "fx_ext-order" {
            return Ok(ParamValue::Enum(ext_effect_name(index)));
        }
        if let Some(c) = choice(id) {
            let name = if c.legacy && index == 0 {
                Some("Legacy")
            } else {
                usize::try_from(index - i32::from(c.legacy))
                    .ok()
                    .and_then(|i| c.names.get(i).copied())
            };
            return name
                .map(|s| ParamValue::Enum(s.into()))
                .ok_or_else(|| format!("Invalid choice for {id}"));
        }
        Ok(ParamValue::Normalized(norm))
    }

    pub fn capture_with(
        &self,
        mut value: impl FnMut(&str, f32) -> f32,
    ) -> Result<BTreeMap<String, ParamValue>, ValidationIssue> {
        self.ptrs
            .iter()
            .map(|(id, p)| {
                // SAFETY: the parameter owner outlives the registry.
                let current = unsafe { p.unmodulated_normalized_value() };
                self.from_normalized(id, value(id, current))
                    .map(|v| (id.clone(), v))
                    .map_err(|e| ValidationIssue::rejected(format!("params.{id}"), "parameter", e))
            })
            .collect()
    }
}
impl ParameterRegistry for WaveRegistry<'_> {
    fn resolve(&self, id: &str, value: &ParamValue) -> Result<f32, String> {
        let p = self
            .ptrs
            .get(id)
            .ok_or_else(|| format!("Unknown parameter {id}"))?;
        let plain = if matches!(p, ParamPtr::BoolParam(_)) {
            match value {
                ParamValue::Enum(s) if s == "Off" => return Ok(0.0),
                ParamValue::Enum(s) if s == "On" => return Ok(1.0),
                _ => return Err(format!("Expected Off or On for {id}")),
            }
        } else if id == "fx_order" {
            match value {
                ParamValue::Enum(s) => effect_index(s),
                _ => None,
            }
            .ok_or_else(|| format!("Invalid effect order for {id}"))? as f32
        } else if id == "fx_ext-order" {
            match value {
                ParamValue::Enum(s) => ext_effect_index(s),
                _ => None,
            }
            .ok_or_else(|| format!("Invalid extended effect order for {id}"))? as f32
        } else if let Some(c) = choice(id) {
            let ParamValue::Enum(name) = value else {
                return Err(format!("Expected a named choice for {id}"));
            };
            if c.legacy && name == "Legacy" {
                0.0
            } else {
                let i = c
                    .names
                    .iter()
                    .position(|s| *s == name)
                    .ok_or_else(|| format!("Unknown choice for {id}"))?;
                (i + usize::from(c.legacy)) as f32
            }
        } else {
            return match value {
                ParamValue::Normalized(n) if n.is_finite() && (0.0..=1.0).contains(n) => {
                    // SAFETY: the parameter owner outlives the registry.
                    let norm = if matches!(p, ParamPtr::IntParam(_)) {
                        unsafe { p.preview_normalized(p.preview_plain(*n)) }
                    } else {
                        *n
                    };
                    Ok(norm)
                }
                _ => Err(format!("Expected a normalized number for {id}")),
            };
        };
        // SAFETY: the parameter owner outlives the registry.
        Ok(unsafe { p.preview_normalized(plain) })
    }
    fn defaults(&self) -> BTreeMap<String, f32> {
        self.ptrs
            .iter()
            .map(|(id, p)| {
                // SAFETY: the parameter owner outlives the registry.
                (id.clone(), unsafe { p.default_normalized_value() })
            })
            .collect()
    }
}

/// Snapshot all unmodulated host parameter values in HZUM form.
pub fn capture(params: &WaveParams) -> Result<BTreeMap<String, ParamValue>, ValidationIssue> {
    WaveRegistry::new(params).capture_with(|_, value| value)
}

/// Capture parameters, the four wavetable slots and custom LFO shapes for a new preset.
/// Use capture_preset_with when the editor has pending host gesture values.
pub fn capture_preset(
    params: &WaveParams,
    id: String,
    container_id: String,
    meta: PresetMeta,
    resources: &mut BTreeMap<String, Resource>,
) -> Result<Preset, ValidationIssue> {
    capture_preset_with(params, id, container_id, meta, resources, |_, value| value)
}

pub fn capture_preset_with(
    params: &WaveParams,
    id: String,
    container_id: String,
    meta: PresetMeta,
    resources: &mut BTreeMap<String, Resource>,
    value: impl FnMut(&str, f32) -> f32,
) -> Result<Preset, ValidationIssue> {
    let mut preset = Preset::new(id, container_id, meta);
    preset.params = WaveRegistry::new(params).capture_with(value)?;
    let bank = params.table.snapshot_bank();
    let shapes = params.shapes.snapshot();
    let mut additions = BTreeMap::new();
    for slot in [
        OscillatorSlot::Legacy,
        OscillatorSlot::A,
        OscillatorSlot::B,
        OscillatorSlot::C,
    ] {
        let table = bank
            .table(slot.bank_index())
            .ok_or_else(|| ValidationIssue::rejected("tables", "slot", "Missing table"))?;
        preset.set_wavetable(slot, table, &mut additions)?;
    }
    preset.set_shapes(&shapes)?;
    let sources = params.sources.snapshot();
    super::sources::capture(&mut preset, &sources.banks, &mut additions)?;
    preset.content_hash = preset.computed_hash()?;
    // Check the entire batch before changing the caller's shared resource bank.
    // A matching hash must not overwrite an existing kind or extension field.
    for (hash, resource) in &additions {
        Resource::validate_shared(resources, hash, resource)?;
    }
    for (hash, resource) in additions {
        Resource::insert_shared(resources, hash, resource)?;
    }
    Ok(preset)
}
