// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Optional per-oscillator PCM banks in HZUM presets.

use std::collections::{BTreeMap, BTreeSet};

use crate::sources::sample::SampleBank;
use super::{Map, Preset, Resource, ResourceKind, ValidationIssue, Value};

const SLOTS: [&str; 3] = ["A", "B", "C"];

pub(super) fn capture(
    preset: &mut Preset,
    banks: &[SampleBank; 3],
    resources: &mut BTreeMap<String, Resource>,
) -> Result<(), ValidationIssue> {
    let mut slots = Map::new();
    for (slot, bank) in SLOTS.iter().zip(banks) {
        if bank.zones().is_empty() {
            continue;
        }
        let bytes = bank
            .encode()
            .map_err(|e| ValidationIssue::rejected("sample_banks", "sample_bank", e.to_string()))?;
        let (hash, resource) = Resource::new(ResourceKind::Sample, bytes)?;
        Resource::insert_shared(resources, hash.clone(), resource)?;
        if !preset.resources.contains(&hash) {
            preset.resources.push(hash.clone());
        }
        slots.insert((*slot).into(), Value::String(hash));
    }
    if !slots.is_empty() {
        preset.sections.insert(
            "sample_banks".into(),
            Value::Map(Map::from([
                ("version".into(), Value::UInt(1)),
                ("slots".into(), Value::Map(slots)),
            ])),
        );
    }
    Ok(())
}

pub(super) fn prepare(
    section: Option<&Value>,
    referenced: &BTreeSet<&str>,
    resources: &BTreeMap<String, Resource>,
) -> Result<[SampleBank; 3], ValidationIssue> {
    let mut banks = std::array::from_fn(|_| SampleBank::default());
    let Some(section) = section else {
        return Ok(banks);
    };
    let Value::Map(section) = section else {
        return Err(ValidationIssue::rejected(
            "sections.sample_banks",
            "section",
            "Expected a map",
        ));
    };
    if !matches!(section.get("version"), Some(Value::UInt(1))) {
        return Err(ValidationIssue::rejected(
            "sections.sample_banks",
            "section_version",
            "Unsupported sample bank version",
        ));
    }
    let Some(Value::Map(slots)) = section.get("slots") else {
        return Err(ValidationIssue::rejected(
            "sections.sample_banks.slots",
            "section",
            "Expected a map",
        ));
    };
    for (name, value) in slots {
        let Some(slot) = SLOTS.iter().position(|slot| slot == name) else {
            return Err(ValidationIssue::rejected(
                "sections.sample_banks.slots",
                "slot",
                "Unknown oscillator",
            ));
        };
        let Value::String(hash) = value else {
            return Err(ValidationIssue::rejected(
                "sections.sample_banks.slots",
                "resource_reference",
                "Expected a hash",
            ));
        };
        if !referenced.contains(hash.as_str()) {
            return Err(ValidationIssue::rejected(
                "sections.sample_banks.slots",
                "resource_reference",
                "Sample bank is not in preset resources",
            ));
        }
        let Some(resource) = resources
            .get(hash)
            .filter(|resource| resource.kind == ResourceKind::Sample)
        else {
            return Err(ValidationIssue::rejected(
                "sections.sample_banks.slots",
                "resource_kind",
                "Resource is not a sample bank",
            ));
        };
        banks[slot] = SampleBank::decode(&resource.data).map_err(|e| {
            ValidationIssue::rejected("sections.sample_banks", "sample_bank", e.to_string())
        })?;
    }
    Ok(banks)
}
