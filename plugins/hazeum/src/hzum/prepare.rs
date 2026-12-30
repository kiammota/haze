// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::collections::{BTreeMap, BTreeSet};
use dsp::wavetable::Wavetable;
use crate::shapes::ShapeBank;
use super::{
    digest, resource, shapes, valid_hash, OscillatorSlot, ParamValue, Preset, Resource,
    ResourceKind, ValidationIssue, Value,
};

/// The synth supplies stable IDs, enum names, and its normalized default values.
/// This interface must reject unknown IDs and values before any host parameter is changed.
pub trait ParameterRegistry {
    fn resolve(&self, id: &str, value: &ParamValue) -> Result<f32, String>;
    fn defaults(&self) -> BTreeMap<String, f32> {
        BTreeMap::new()
    }
}

pub struct PreparedPreset {
    pub params: BTreeMap<String, f32>,
    pub tables: BTreeMap<OscillatorSlot, Wavetable>,
    /// Absent in older presets. Reset to ShapeBank::default() when applying such a preset.
    pub shapes: Option<ShapeBank>,
    /// Missing in legacy presets, which use empty sample banks.
    pub sources: [crate::sources::sample::SampleBank; 3],
}

/// A borrowed resource set whose hashes and HZWT payloads have been checked once.
/// This can be reused when validating many presets from the same bank.
pub struct ValidatedResources<'a> {
    resources: &'a BTreeMap<String, Resource>,
    allowed: Option<BTreeSet<String>>,
}

pub fn validate_resources(
    resources: &BTreeMap<String, Resource>,
) -> Result<ValidatedResources<'_>, ValidationIssue> {
    validate_selected(resources, resources.keys(), None)
}

/// Validate only the selected hashes without copying resource data. Preset validation
/// against the returned set rejects references outside that selection.
pub fn validate_selected_resources<'a>(
    resources: &'a BTreeMap<String, Resource>,
    selected: &BTreeSet<String>,
) -> Result<ValidatedResources<'a>, ValidationIssue> {
    validate_selected(resources, selected.iter(), Some(selected.clone()))
}

fn validate_selected<'a, 'b>(
    resources: &'a BTreeMap<String, Resource>,
    keys: impl Iterator<Item = &'b String>,
    allowed: Option<BTreeSet<String>>,
) -> Result<ValidatedResources<'a>, ValidationIssue> {
    let mut total = 0u64;
    for hash in keys {
        let item = resources
            .get(hash)
            .ok_or_else(|| ValidationIssue::rejected("resources", "missing_resource", hash))?;
        total = total.checked_add(item.data.len() as u64).ok_or_else(|| {
            ValidationIssue::rejected("resources", "resource_limit", "Resource size overflow")
        })?;
        if item.data.len() > super::MAX_RESOURCE_BYTES || total > super::MAX_RAW_RESOURCES {
            return Err(ValidationIssue::rejected(
                "resources",
                "resource_limit",
                "Resource limit exceeded",
            ));
        }
        if !valid_hash(hash) || digest(&item.data) != *hash {
            return Err(ValidationIssue::rejected(
                format!("resources.{hash}"),
                "resource_hash",
                "Invalid resource hash",
            ));
        }
        if item.kind == ResourceKind::Wavetable {
            resource::validate_wavetable(&item.data)?;
        }
    }
    Ok(ValidatedResources { resources, allowed })
}

pub fn validate_preset_with_resources(
    preset: &Preset,
    resources: &ValidatedResources<'_>,
    registry: &impl ParameterRegistry,
) -> Result<(), ValidationIssue> {
    prepare_inner(
        preset,
        resources.resources,
        registry,
        false,
        true,
        resources.allowed.as_ref(),
    )
    .map(|_| ())
}

/// Validates synth semantics without constructing FFT tables.
pub fn validate_preset(
    preset: &Preset,
    resources: &BTreeMap<String, Resource>,
    registry: &impl ParameterRegistry,
) -> Result<(), ValidationIssue> {
    prepare_inner(preset, resources, registry, false, false, None).map(|_| ())
}

/// Fully validates and builds a preset before the caller begins host gestures or publishes tables.
/// This function performs allocation and FFTs and must never run on the audio thread.
pub fn prepare_preset(
    preset: &Preset,
    resources: &BTreeMap<String, Resource>,
    registry: &impl ParameterRegistry,
) -> Result<PreparedPreset, ValidationIssue> {
    prepare_inner(preset, resources, registry, true, false, None)
}

fn prepare_inner(
    preset: &Preset,
    resources: &BTreeMap<String, Resource>,
    registry: &impl ParameterRegistry,
    build: bool,
    validated: bool,
    allowed: Option<&BTreeSet<String>>,
) -> Result<PreparedPreset, ValidationIssue> {
    let mut params = registry.defaults();
    for (id, value) in &preset.params {
        let norm = registry
            .resolve(id, value)
            .map_err(|e| ValidationIssue::rejected(format!("params.{id}"), "parameter", e))?;
        if !norm.is_finite() || !(0.0..=1.0).contains(&norm) {
            return Err(ValidationIssue::rejected(
                format!("params.{id}"),
                "parameter_range",
                "Invalid normalized value",
            ));
        }
        params.insert(id.clone(), norm);
    }
    if params
        .values()
        .any(|n| !n.is_finite() || !(0.0..=1.0).contains(n))
    {
        return Err(ValidationIssue::rejected(
            "params",
            "registry",
            "Invalid registry default",
        ));
    }
    let mut referenced = BTreeSet::new();
    let mut total = 0u64;
    for hash in &preset.resources {
        if !valid_hash(hash) || !referenced.insert(hash.as_str()) {
            return Err(ValidationIssue::rejected(
                "resources",
                "resource_reference",
                "Invalid or duplicate resource reference",
            ));
        }
        if allowed.is_some_and(|set| !set.contains(hash)) {
            return Err(ValidationIssue::rejected(
                "resources",
                "unvalidated_resource",
                hash,
            ));
        }
        let item = resources
            .get(hash)
            .ok_or_else(|| ValidationIssue::rejected("resources", "missing_resource", hash))?;
        total = total.checked_add(item.data.len() as u64).ok_or_else(|| {
            ValidationIssue::rejected("resources", "resource_limit", "Resource size overflow")
        })?;
        if item.data.len() > super::MAX_RESOURCE_BYTES || total > super::MAX_RAW_RESOURCES {
            return Err(ValidationIssue::rejected(
                "resources",
                "resource_limit",
                "Resource limit exceeded",
            ));
        }
        if !validated && digest(&item.data) != *hash {
            return Err(ValidationIssue::rejected(
                "resources",
                "resource_hash",
                hash,
            ));
        }
    }
    if preset.sections.contains_key("wavetable") {
        return Err(ValidationIssue::rejected(
            "sections.wavetable",
            "migration_required",
            "Migrate the legacy wavetable section first",
        ));
    }
    if let Some(name) = preset.sections.keys().find(|name| {
        !matches!(
            name.as_str(),
            "wavetables" | "lfo_shapes" | "sample_banks" | "factory_tables" | "factory_acoustic"
        )
    }) {
        return Err(ValidationIssue::rejected(
            format!("sections.{name}"),
            "unsupported_section",
            "This synth-state section cannot be applied",
        ));
    }
    let mut tables = BTreeMap::new();
    let mut built = BTreeMap::<String, Wavetable>::new();
    if let Some(section) = preset.sections.get("wavetables") {
        let Value::Map(section) = section else {
            return Err(ValidationIssue::rejected(
                "sections.wavetables",
                "section",
                "Expected a map",
            ));
        };
        if !matches!(section.get("version"), Some(Value::UInt(1))) {
            return Err(ValidationIssue::rejected(
                "sections.wavetables",
                "section_version",
                "Unsupported wavetable section version",
            ));
        }
        let Some(Value::Map(slots)) = section.get("slots") else {
            return Err(ValidationIssue::rejected(
                "sections.wavetables.slots",
                "section",
                "Expected a map",
            ));
        };
        for (name, value) in slots {
            let slot = OscillatorSlot::from_name(name).ok_or_else(|| {
                ValidationIssue::rejected(
                    "sections.wavetables.slots",
                    "slot",
                    "Unknown oscillator slot",
                )
            })?;
            let Value::String(hash) = value else {
                return Err(ValidationIssue::rejected(
                    "sections.wavetables.slots",
                    "resource_reference",
                    "Expected a resource hash",
                ));
            };
            if !referenced.contains(hash.as_str()) {
                return Err(ValidationIssue::rejected(
                    "sections.wavetables.slots",
                    "resource_reference",
                    "Wavetable is not in preset resources",
                ));
            }
            let item = &resources[hash];
            if item.kind != ResourceKind::Wavetable {
                return Err(ValidationIssue::rejected(
                    "sections.wavetables.slots",
                    "resource_kind",
                    "Resource is not a wavetable",
                ));
            }
            if !validated {
                resource::validate_wavetable(&item.data)?;
            }
            if build {
                if !built.contains_key(hash) {
                    built.insert(hash.clone(), resource::decode_wavetable(&item.data)?);
                }
                tables.insert(slot, built[hash].clone());
            }
        }
    }
    if let Some(section) = preset.sections.get("factory_tables") {
        let Value::Map(section) = section else {
            return Err(ValidationIssue::rejected(
                "sections.factory_tables",
                "section",
                "Expected a map",
            ));
        };
        if !matches!(section.get("version"), Some(Value::UInt(1))) {
            return Err(ValidationIssue::rejected(
                "sections.factory_tables",
                "section_version",
                "Unsupported factory_tables section version",
            ));
        }
        let Some(Value::Map(slots)) = section.get("slots") else {
            return Err(ValidationIssue::rejected(
                "sections.factory_tables.slots",
                "section",
                "Expected a map",
            ));
        };
        for (name, value) in slots {
            let slot = OscillatorSlot::from_name(name).ok_or_else(|| {
                ValidationIssue::rejected(
                    "sections.factory_tables.slots",
                    "slot",
                    "Unknown oscillator slot",
                )
            })?;
            let Value::String(shape_name) = value else {
                return Err(ValidationIssue::rejected(
                    "sections.factory_tables.slots",
                    "shape",
                    "Expected a factory table shape name",
                ));
            };
            let shape = crate::presets::TableShape::from_name(shape_name).ok_or_else(|| {
                ValidationIssue::rejected(
                    "sections.factory_tables.slots",
                    "shape",
                    "Unknown factory table shape",
                )
            })?;
            if build && !tables.contains_key(&slot) {
                tables.insert(slot, shape.cached());
            }
        }
    }
    let shapes = preset
        .sections
        .get("lfo_shapes")
        .map(shapes::decode_shapes)
        .transpose()?;
    let mut sources =
        super::sources::prepare(preset.sections.get("sample_banks"), &referenced, resources)?;
    if let Some(section) = preset.sections.get("factory_acoustic") {
        let Value::Map(section) = section else {
            return Err(ValidationIssue::rejected(
                "sections.factory_acoustic",
                "section",
                "Expected a map",
            ));
        };
        if !matches!(section.get("version"), Some(Value::UInt(1))) {
            return Err(ValidationIssue::rejected(
                "sections.factory_acoustic",
                "section_version",
                "Unsupported factory_acoustic section version",
            ));
        }
        let Some(Value::Map(slots)) = section.get("slots") else {
            return Err(ValidationIssue::rejected(
                "sections.factory_acoustic.slots",
                "section",
                "Expected a map",
            ));
        };
        for (name, value) in slots {
            let slot = OscillatorSlot::from_name(name).ok_or_else(|| {
                ValidationIssue::rejected(
                    "sections.factory_acoustic.slots",
                    "slot",
                    "Unknown oscillator slot",
                )
            })?;
            let Value::String(inst_name) = value else {
                return Err(ValidationIssue::rejected(
                    "sections.factory_acoustic.slots",
                    "instrument",
                    "Expected a factory acoustic instrument name",
                ));
            };
            let inst = crate::sources::acoustic::AcousticInstrument::from_name(inst_name)
                .ok_or_else(|| {
                    ValidationIssue::rejected(
                        "sections.factory_acoustic.slots",
                        "instrument",
                        "Unknown factory acoustic instrument",
                    )
                })?;
            let osc_idx = match slot {
                OscillatorSlot::A => 0,
                OscillatorSlot::B => 1,
                OscillatorSlot::C => 2,
                OscillatorSlot::Legacy => continue,
            };
            if build && sources[osc_idx].zones().is_empty() {
                sources[osc_idx] = inst.cached_bank();
            }
        }
    }
    Ok(PreparedPreset {
        params,
        tables,
        shapes,
        sources,
    })
}
