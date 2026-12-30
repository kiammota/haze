// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::collections::BTreeMap;
use dsp::wavetable::Wavetable;
use super::{digest, resource, Map, Severity, ValidationIssue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchemaVersion {
    pub major: u8,
    pub minor: u8,
}
impl Default for SchemaVersion {
    fn default() -> Self {
        Self { major: 1, minor: 1 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ContainerMeta {
    pub name: String,
    pub author: String,
    pub description: String,
    pub created: u64,
    pub app_version: String,
    pub unknown: Map,
}

#[derive(Clone, Debug, Default)]
pub struct Category {
    pub id: String,
    pub parent: Option<String>,
    pub name: String,
    pub order: u32,
    pub color: Option<String>,
    pub unknown: Map,
}

#[derive(Clone, Debug, Default)]
pub struct PresetMeta {
    pub name: String,
    pub author: String,
    pub description: String,
    pub category_path: Vec<String>,
    pub tags: Vec<String>,
    pub unknown: Map,
}

#[derive(Clone, Debug, Default)]
pub struct Origin {
    pub container_id: String,
    pub preset_id: String,
    pub unknown: Map,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParamValue {
    Normalized(f32),
    Enum(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OscillatorSlot {
    Legacy,
    A,
    B,
    C,
}
impl OscillatorSlot {
    pub fn name(self) -> &'static str {
        match self {
            Self::Legacy => "Legacy",
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
        }
    }
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "Legacy" => Some(Self::Legacy),
            "A" => Some(Self::A),
            "B" => Some(Self::B),
            "C" => Some(Self::C),
            _ => None,
        }
    }
    pub fn bank_index(self) -> usize {
        match self {
            Self::Legacy => 0,
            Self::A => 1,
            Self::B => 2,
            Self::C => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PresetKey {
    pub container_id: String,
    pub preset_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourceKind {
    Wavetable,
    Sample,
}
impl ResourceKind {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Wavetable => "wavetable",
            Self::Sample => "sample",
        }
    }
    pub(super) fn from_name(s: &str) -> Option<Self> {
        match s {
            "wavetable" => Some(Self::Wavetable),
            "sample" => Some(Self::Sample),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Resource {
    pub kind: ResourceKind,
    pub data: Vec<u8>,
    pub unknown: Map,
}
impl Resource {
    pub fn new(kind: ResourceKind, data: Vec<u8>) -> Result<(String, Self), ValidationIssue> {
        if data.len() > super::MAX_RESOURCE_BYTES {
            return Err(ValidationIssue::fatal(
                "resources",
                "resource_limit",
                "Resource exceeds 64 MiB",
            ));
        }
        Ok((
            digest(&data),
            Self {
                kind,
                data,
                unknown: Map::new(),
            },
        ))
    }
    pub fn wavetable(table: &Wavetable) -> Result<(String, Self), ValidationIssue> {
        Self::new(ResourceKind::Wavetable, resource::encode_wavetable(table)?)
    }

    /// Check whether a resource can be shared without changing the meaning
    /// of existing references. This also allows a batch to be checked before
    /// any of its entries are inserted.
    pub fn validate_shared(
        resources: &BTreeMap<String, Resource>,
        hash: &str,
        resource: &Resource,
    ) -> Result<(), ValidationIssue> {
        let path = format!("resources.{hash}");
        if resource.data.len() > super::MAX_RESOURCE_BYTES {
            return Err(ValidationIssue::rejected(
                path,
                "resource_limit",
                "Resource exceeds 64 MiB",
            ));
        }
        if !super::valid_hash(hash) || digest(&resource.data) != hash {
            return Err(ValidationIssue::rejected(
                path,
                "resource_hash",
                "Invalid resource hash",
            ));
        }
        if ["kind", "codec", "raw_size", "data"]
            .iter()
            .any(|key| resource.unknown.contains_key(*key))
        {
            return Err(ValidationIssue::rejected(
                path,
                "field_collision",
                "Resource extension conflicts with a known field",
            ));
        }
        if resource.kind == ResourceKind::Wavetable {
            resource::validate_wavetable(&resource.data)?;
        }
        if let Some(existing) = resources.get(hash) {
            if existing.kind != resource.kind || existing.data != resource.data {
                return Err(ValidationIssue::rejected(
                    path,
                    "resource_conflict",
                    "The existing resource has a different kind or content",
                ));
            }
            if resource
                .unknown
                .iter()
                .any(|(key, value)| existing.unknown.get(key).is_some_and(|v| v != value))
            {
                return Err(ValidationIssue::rejected(
                    path,
                    "resource_conflict",
                    "The existing resource has conflicting extension fields",
                ));
            }
        }
        Ok(())
    }

    /// Insert a content-addressed resource into a shared bank. Compatible
    /// extension fields are merged, while conflicts leave the bank untouched.
    pub fn insert_shared(
        resources: &mut BTreeMap<String, Resource>,
        hash: String,
        resource: Resource,
    ) -> Result<(), ValidationIssue> {
        Self::validate_shared(resources, &hash, &resource)?;
        match resources.entry(hash) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(resource);
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                let existing = entry.get_mut();
                for (key, value) in resource.unknown {
                    existing.unknown.entry(key).or_insert(value);
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Preset {
    pub id: String,
    /// The decoded digest. Encoding always recomputes it from the current fields.
    pub content_hash: String,
    pub revision: u32,
    pub origin: Origin,
    pub meta: PresetMeta,
    pub params: BTreeMap<String, ParamValue>,
    pub sections: Map,
    pub resources: Vec<String>,
    pub extra: Map,
    pub unknown: Map,
    /// Unknown index fields are preserved at their original level.
    pub index_extra: Map,
    pub category_id: Option<String>,
}
impl Preset {
    pub fn new(id: String, container_id: String, meta: PresetMeta) -> Self {
        Self {
            origin: Origin {
                container_id,
                preset_id: id.clone(),
                unknown: Map::new(),
            },
            id,
            content_hash: String::new(),
            revision: 1,
            meta,
            params: BTreeMap::new(),
            sections: Map::new(),
            resources: Vec::new(),
            extra: Map::new(),
            unknown: Map::new(),
            index_extra: Map::new(),
            category_id: None,
        }
    }
    pub fn computed_hash(&self) -> Result<String, ValidationIssue> {
        super::wire::preset_hash(self)
    }
    pub fn set_wavetable(
        &mut self,
        slot: OscillatorSlot,
        table: &Wavetable,
        resources: &mut BTreeMap<String, Resource>,
    ) -> Result<(), ValidationIssue> {
        use super::Value;
        let (hash, item) = Resource::wavetable(table)?;
        let mut section = match self.sections.get("wavetables") {
            None => Map::from([
                ("version".into(), Value::UInt(1)),
                ("slots".into(), Value::Map(Map::new())),
            ]),
            Some(Value::Map(m)) => m.clone(),
            _ => {
                return Err(ValidationIssue::fatal(
                    "sections.wavetables",
                    "section",
                    "Invalid wavetable section",
                ));
            }
        };
        if !matches!(section.get("version"), Some(Value::UInt(1))) {
            return Err(ValidationIssue::fatal(
                "sections.wavetables",
                "section_version",
                "Unsupported wavetable section",
            ));
        }
        let Some(Value::Map(slots)) = section.get_mut("slots") else {
            return Err(ValidationIssue::fatal(
                "sections.wavetables.slots",
                "section",
                "Invalid wavetable slots",
            ));
        };
        if let Some(old) = slots.get(slot.name())
            && !matches!(old, Value::String(s) if super::valid_hash(s))
        {
            return Err(ValidationIssue::rejected(
                "sections.wavetables.slots",
                "resource_reference",
                "The existing slot has an invalid resource reference",
            ));
        }
        slots.insert(slot.name().into(), Value::String(hash.clone()));
        Resource::insert_shared(resources, hash.clone(), item)?;
        self.sections
            .insert("wavetables".into(), Value::Map(section));
        // Keep the previous reference. Unknown fields and extension sections
        // can refer to it using an opaque representation that we cannot safely
        // interpret. Pruning requires an explicit, format-aware operation.
        if !self.resources.contains(&hash) {
            self.resources.push(hash.clone());
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Container {
    pub id: String,
    pub version: SchemaVersion,
    pub version_extra: Map,
    pub meta: ContainerMeta,
    pub categories: Vec<Category>,
    pub presets: Vec<Preset>,
    pub resources: BTreeMap<String, Resource>,
    pub extra: Map,
    pub unknown: Map,
    pub integrity_extra: Map,
}
impl Container {
    pub fn new(id: String, meta: ContainerMeta) -> Self {
        Self {
            id,
            version: SchemaVersion::default(),
            version_extra: Map::new(),
            meta,
            categories: Vec::new(),
            presets: Vec::new(),
            resources: BTreeMap::new(),
            extra: Map::new(),
            unknown: Map::new(),
            integrity_extra: Map::new(),
        }
    }
}

/// Accepted items are available for selective use. Re-encoding the editable model is
/// deliberately blocked if any items were rejected.
#[derive(Clone, Debug)]
pub struct Decoded {
    pub version: SchemaVersion,
    pub version_extra: Map,
    pub id: String,
    pub meta: ContainerMeta,
    pub categories: Vec<Category>,
    pub presets: Vec<Preset>,
    pub resources: BTreeMap<String, Resource>,
    pub issues: Vec<ValidationIssue>,
    pub extra: Map,
    pub unknown: Map,
    pub integrity_extra: Map,
    pub(super) original: Vec<u8>,
}
impl Decoded {
    pub fn encode_original(&self) -> &[u8] {
        &self.original
    }
    pub fn into_container(self) -> Result<Container, ValidationIssue> {
        if self
            .issues
            .iter()
            .any(|i| i.severity == Severity::ItemRejected)
        {
            return Err(ValidationIssue::fatal(
                "$",
                "rejected_items",
                "Explicit repair is required before writing rejected items",
            ));
        }
        Ok(Container {
            id: self.id,
            version: self.version,
            version_extra: self.version_extra,
            meta: self.meta,
            categories: self.categories,
            presets: self.presets,
            resources: self.resources,
            extra: self.extra,
            unknown: self.unknown,
            integrity_extra: self.integrity_extra,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub version: SchemaVersion,
    pub flags: u8,
}

#[derive(Clone, Debug)]
pub struct Inspection {
    pub header: Header,
    pub supported: bool,
    pub id: Option<String>,
    pub name: Option<String>,
}
