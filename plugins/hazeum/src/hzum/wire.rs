// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::collections::{BTreeMap, BTreeSet};
use super::*;

fn error(code: &'static str, message: impl Into<String>) -> ValidationIssue {
    ValidationIssue::fatal("$", code, message)
}
fn rejected(error: ValidationIssue, path: impl Into<String>) -> ValidationIssue {
    ValidationIssue::rejected(path, error.code, error.message)
}
fn map(v: Value) -> Result<Map, ValidationIssue> {
    if let Value::Map(m) = v {
        Ok(m)
    } else {
        Err(error("field_type", "Expected a map"))
    }
}
fn array(v: Value) -> Result<Vec<Value>, ValidationIssue> {
    if let Value::Array(a) = v {
        Ok(a)
    } else {
        Err(error("field_type", "Expected an array"))
    }
}
fn string(v: Value) -> Result<String, ValidationIssue> {
    if let Value::String(s) = v {
        Ok(s)
    } else {
        Err(error("field_type", "Expected a string"))
    }
}
fn uint(v: Value) -> Result<u64, ValidationIssue> {
    if let Value::UInt(n) = v {
        Ok(n)
    } else {
        Err(error("field_type", "Expected an unsigned integer"))
    }
}
fn u32_value(v: Value) -> Result<u32, ValidationIssue> {
    u32::try_from(uint(v)?).map_err(|_| error("integer_range", "Integer exceeds u32"))
}
fn required(m: &mut Map, key: &str) -> Result<Value, ValidationIssue> {
    m.remove(key)
        .ok_or_else(|| error("missing_field", format!("Missing {key}")))
}
fn text(m: &mut Map, key: &str) -> Result<String, ValidationIssue> {
    string(required(m, key)?)
}
fn optional_text(v: Value) -> Result<Option<String>, ValidationIssue> {
    match v {
        Value::Nil => Ok(None),
        other => string(other).map(Some),
    }
}
fn strings(v: Value) -> Result<Vec<String>, ValidationIssue> {
    array(v)?.into_iter().map(string).collect()
}
fn string_array(v: &[String]) -> Value {
    Value::Array(v.iter().cloned().map(Value::String).collect())
}
fn text_id(s: &str) -> Result<(), ValidationIssue> {
    if valid_id(s) {
        Ok(())
    } else {
        Err(error("uuid", "Expected a canonical lowercase UUID"))
    }
}
fn hash_id(s: &str) -> Result<(), ValidationIssue> {
    if valid_hash(s) {
        Ok(())
    } else {
        Err(error("hash", "Expected a lowercase BLAKE3 digest"))
    }
}
fn put(m: &mut Map, key: &str, v: Value) -> Result<(), ValidationIssue> {
    if m.contains_key(key) {
        return Err(error(
            "field_collision",
            format!("Duplicate known field {key}"),
        ));
    }
    m.insert(key.into(), v);
    Ok(())
}
fn opt_string(s: &Option<String>) -> Value {
    s.clone().map_or(Value::Nil, Value::String)
}

pub(super) fn header(bytes: &[u8]) -> Result<Header, ValidationIssue> {
    if bytes.len() < HEADER_BYTES || &bytes[..5] != b"HZUM\x1a" {
        return Err(error("header", "Invalid HZUM header"));
    }
    Ok(Header {
        version: SchemaVersion {
            major: bytes[5],
            minor: bytes[6],
        },
        flags: bytes[7],
    })
}

fn parse_version(v: Value) -> Result<(SchemaVersion, Map), ValidationIssue> {
    let mut m = map(v)?;
    let major = u8::try_from(uint(required(&mut m, "major")?)?)
        .map_err(|_| error("version", "Invalid major"))?;
    let minor = u8::try_from(uint(required(&mut m, "minor")?)?)
        .map_err(|_| error("version", "Invalid minor"))?;
    Ok((SchemaVersion { major, minor }, m))
}
fn version_value(version: SchemaVersion, mut extra: Map) -> Result<Value, ValidationIssue> {
    put(&mut extra, "major", Value::UInt(version.major.into()))?;
    put(&mut extra, "minor", Value::UInt(version.minor.into()))?;
    Ok(Value::Map(extra))
}
fn parse_meta(v: Value) -> Result<ContainerMeta, ValidationIssue> {
    let mut m = map(v)?;
    let meta = ContainerMeta {
        name: text(&mut m, "name")?,
        author: text(&mut m, "author")?,
        description: text(&mut m, "description")?,
        created: uint(required(&mut m, "created")?)?,
        app_version: text(&mut m, "app_version")?,
        unknown: m,
    };
    if meta.name.is_empty() {
        return Err(error("name", "Container name is required"));
    }
    Ok(meta)
}
fn meta_value(meta: &ContainerMeta) -> Result<Value, ValidationIssue> {
    let mut m = meta.unknown.clone();
    for (k, v) in [
        ("name", Value::String(meta.name.clone())),
        ("author", Value::String(meta.author.clone())),
        ("description", Value::String(meta.description.clone())),
        ("created", Value::UInt(meta.created)),
        ("app_version", Value::String(meta.app_version.clone())),
    ] {
        put(&mut m, k, v)?;
    }
    Ok(Value::Map(m))
}
fn parse_category(v: Value) -> Result<Category, ValidationIssue> {
    let mut m = map(v)?;
    let category = Category {
        id: text(&mut m, "id")?,
        parent: optional_text(required(&mut m, "parent")?)?,
        name: text(&mut m, "name")?,
        order: u32_value(required(&mut m, "order")?)?,
        color: optional_text(required(&mut m, "color")?)?,
        unknown: m,
    };
    text_id(&category.id)?;
    if let Some(id) = &category.parent {
        text_id(id)?;
    }
    Ok(category)
}
fn category_value(c: &Category) -> Result<Value, ValidationIssue> {
    let mut m = c.unknown.clone();
    for (k, v) in [
        ("id", Value::String(c.id.clone())),
        ("parent", opt_string(&c.parent)),
        ("name", Value::String(c.name.clone())),
        ("order", Value::UInt(c.order.into())),
        ("color", opt_string(&c.color)),
    ] {
        put(&mut m, k, v)?;
    }
    Ok(Value::Map(m))
}

/// Check all parent links in linear graph walks, including disconnected cycles.
fn categories_valid(categories: &[Category]) -> Result<(), ValidationIssue> {
    let mut ids = BTreeMap::new();
    for (i, c) in categories.iter().enumerate() {
        if ids.insert(c.id.as_str(), i).is_some() {
            return Err(error("category_id", "Duplicate category ID"));
        }
    }
    let mut state = vec![0u8; categories.len()];
    for start in 0..categories.len() {
        if state[start] != 0 {
            continue;
        }
        let mut path = Vec::new();
        let mut at = Some(start);
        while let Some(i) = at {
            if state[i] == 2 {
                break;
            }
            if state[i] == 1 {
                return Err(error(
                    "category_cycle",
                    "Category hierarchy contains a cycle",
                ));
            }
            state[i] = 1;
            path.push(i);
            at = match categories[i].parent.as_deref() {
                Some(parent) => Some(
                    *ids.get(parent)
                        .ok_or_else(|| error("category_parent", "Missing category parent"))?,
                ),
                None => None,
            };
        }
        for i in path {
            state[i] = 2;
        }
    }
    Ok(())
}
fn category_matches(
    id: Option<&str>,
    path: &[String],
    categories: &BTreeMap<&str, &Category>,
) -> bool {
    let mut id = id;
    for part in path.iter().rev() {
        let Some(c) = id.and_then(|id| categories.get(id)) else {
            return false;
        };
        if &c.name != part {
            return false;
        }
        id = c.parent.as_deref();
    }
    id.is_none()
}

fn preset_meta_value(meta: &PresetMeta) -> Result<Value, ValidationIssue> {
    let mut m = meta.unknown.clone();
    for (k, v) in [
        ("name", Value::String(meta.name.clone())),
        ("author", Value::String(meta.author.clone())),
        ("description", Value::String(meta.description.clone())),
        ("category_path", string_array(&meta.category_path)),
        ("tags", string_array(&meta.tags)),
    ] {
        put(&mut m, k, v)?;
    }
    Ok(Value::Map(m))
}
fn parse_preset_meta(v: Value) -> Result<PresetMeta, ValidationIssue> {
    let mut m = map(v)?;
    let meta = PresetMeta {
        name: text(&mut m, "name")?,
        author: text(&mut m, "author")?,
        description: text(&mut m, "description")?,
        category_path: strings(required(&mut m, "category_path")?)?,
        tags: strings(required(&mut m, "tags")?)?,
        unknown: m,
    };
    if meta.tags.len() > MAX_TAGS {
        return Err(error("tags", "A preset may have at most 64 tags"));
    }
    Ok(meta)
}
fn origin_value(origin: &Origin) -> Result<Value, ValidationIssue> {
    let mut m = origin.unknown.clone();
    put(
        &mut m,
        "container_id",
        Value::String(origin.container_id.clone()),
    )?;
    put(&mut m, "preset_id", Value::String(origin.preset_id.clone()))?;
    Ok(Value::Map(m))
}
fn parse_origin(v: Value) -> Result<Origin, ValidationIssue> {
    let mut m = map(v)?;
    let origin = Origin {
        container_id: text(&mut m, "container_id")?,
        preset_id: text(&mut m, "preset_id")?,
        unknown: m,
    };
    text_id(&origin.container_id)?;
    text_id(&origin.preset_id)?;
    Ok(origin)
}
fn preset_value(p: &Preset) -> Result<Value, ValidationIssue> {
    let mut m = p.unknown.clone();
    let params = p
        .params
        .iter()
        .map(|(k, v)| {
            let v = match v {
                ParamValue::Normalized(n) if n.is_finite() && (0.0..=1.0).contains(n) => {
                    Value::F32(*n)
                }
                ParamValue::Normalized(_) => {
                    return Err(error(
                        "parameter_range",
                        "Parameter must be finite and normalized",
                    ));
                }
                ParamValue::Enum(s) => Value::String(s.clone()),
            };
            Ok((k.clone(), v))
        })
        .collect::<Result<Map, ValidationIssue>>()?;
    for (k, v) in [
        ("preset_id", Value::String(p.id.clone())),
        ("content_hash", Value::String(ZERO_HASH.into())),
        ("revision", Value::UInt(p.revision.into())),
        ("origin", origin_value(&p.origin)?),
        ("meta", preset_meta_value(&p.meta)?),
        ("params", Value::Map(params)),
        ("sections", Value::Map(p.sections.clone())),
        ("resources", string_array(&p.resources)),
        ("extra", Value::Map(p.extra.clone())),
    ] {
        put(&mut m, k, v)?;
    }
    Ok(Value::Map(m))
}
pub(super) fn preset_hash(p: &Preset) -> Result<String, ValidationIssue> {
    value::hash(&preset_value(p)?)
}
fn parse_preset(bytes: &[u8], budget: &mut usize) -> Result<Preset, ValidationIssue> {
    let mut root = value::decode_preset(bytes, budget)?;
    let Value::Map(ref mut m) = root else {
        return Err(error("field_type", "Expected a map"));
    };
    let hash = text(m, "content_hash")?;
    hash_id(&hash)?;
    m.insert("content_hash".into(), Value::String(ZERO_HASH.into()));
    if value::hash(&root)? != hash {
        return Err(error("preset_hash", "Preset hash mismatch"));
    }
    let mut m = map(root)?;
    m.remove("content_hash");
    let id = text(&mut m, "preset_id")?;
    text_id(&id)?;
    let revision = u32_value(required(&mut m, "revision")?)?;
    let origin = parse_origin(required(&mut m, "origin")?)?;
    let meta = parse_preset_meta(required(&mut m, "meta")?)?;
    let params = map(required(&mut m, "params")?)?
        .into_iter()
        .map(|(id, v)| {
            let value = match v {
                Value::F32(n) if n.is_finite() && (0.0..=1.0).contains(&n) => {
                    ParamValue::Normalized(n)
                }
                Value::String(s) => ParamValue::Enum(s),
                _ => {
                    return Err(error(
                        "parameter_value",
                        "Expected normalized float32 or enum name",
                    ));
                }
            };
            Ok((id, value))
        })
        .collect::<Result<_, ValidationIssue>>()?;
    let sections = map(required(&mut m, "sections")?)?;
    let resources = strings(required(&mut m, "resources")?)?;
    let mut unique = BTreeSet::new();
    for r in &resources {
        hash_id(r)?;
        if !unique.insert(r) {
            return Err(error("resource_reference", "Duplicate resource reference"));
        }
    }
    let extra = map(required(&mut m, "extra")?)?;
    Ok(Preset {
        id,
        content_hash: hash,
        revision,
        origin,
        meta,
        params,
        sections,
        resources,
        extra,
        unknown: m,
        index_extra: Map::new(),
        category_id: None,
    })
}

struct IndexEntry {
    id: String,
    name: String,
    category: Option<String>,
    tags: Vec<String>,
    hash: String,
    extra: Map,
}
fn parse_index(v: Value) -> Result<IndexEntry, ValidationIssue> {
    let mut m = map(v)?;
    let entry = IndexEntry {
        id: text(&mut m, "preset_id")?,
        name: text(&mut m, "name")?,
        category: optional_text(required(&mut m, "category_id")?)?,
        tags: strings(required(&mut m, "tags")?)?,
        hash: text(&mut m, "content_hash")?,
        extra: m,
    };
    text_id(&entry.id)?;
    if let Some(id) = &entry.category {
        text_id(id)?;
    }
    hash_id(&entry.hash)?;
    if entry.tags.len() > MAX_TAGS {
        return Err(error("tags", "A preset may have at most 64 tags"));
    }
    Ok(entry)
}
fn index_value(p: &Preset, hash: &str) -> Result<Value, ValidationIssue> {
    let mut m = p.index_extra.clone();
    for (k, v) in [
        ("preset_id", Value::String(p.id.clone())),
        ("name", Value::String(p.meta.name.clone())),
        ("category_id", opt_string(&p.category_id)),
        ("tags", string_array(&p.meta.tags)),
        ("content_hash", Value::String(hash.into())),
    ] {
        put(&mut m, k, v)?;
    }
    Ok(Value::Map(m))
}
fn resource_value(r: &Resource) -> Result<Value, ValidationIssue> {
    let mut m = r.unknown.clone();
    for (k, v) in [
        ("kind", Value::String(r.kind.name().into())),
        ("codec", Value::String("raw".into())),
        ("raw_size", Value::UInt(r.data.len() as u64)),
        ("data", Value::Bin(r.data.clone())),
    ] {
        put(&mut m, k, v)?;
    }
    Ok(Value::Map(m))
}
fn parse_resource(hash: &str, v: Value) -> Result<Resource, ValidationIssue> {
    hash_id(hash)?;
    let mut m = map(v)?;
    let kind = ResourceKind::from_name(&text(&mut m, "kind")?)
        .ok_or_else(|| error("resource_kind", "Unsupported resource kind"))?;
    if text(&mut m, "codec")? != "raw" {
        return Err(error("resource_codec", "Only raw resources are supported"));
    }
    let size = uint(required(&mut m, "raw_size")?)?;
    if size > MAX_RESOURCE_BYTES as u64 {
        return Err(error("resource_limit", "Resource exceeds 64 MiB"));
    }
    let Value::Bin(data) = required(&mut m, "data")? else {
        return Err(error("resource_data", "Expected binary resource"));
    };
    if data.len() as u64 != size {
        return Err(error("resource_size", "Resource size mismatch"));
    }
    if digest(&data) != hash {
        return Err(error("resource_hash", "Resource hash mismatch"));
    }
    if kind == ResourceKind::Wavetable {
        resource::validate_wavetable(&data)?;
    }
    Ok(Resource {
        kind,
        data,
        unknown: m,
    })
}

pub fn encode(container: &Container) -> Result<Vec<u8>, ValidationIssue> {
    if container.version.major != 1 {
        return Err(error("version", "Unsupported HZUM major"));
    }
    if container.presets.len() > MAX_PRESETS {
        return Err(error("preset_limit", "Too many presets"));
    }
    let mut presets = Vec::new();
    let mut index = Vec::new();
    for p in &container.presets {
        let hash = preset_hash(p)?;
        let mut m = map(preset_value(p)?)?;
        m.insert("content_hash".into(), Value::String(hash.clone()));
        presets.push(Value::Bin(value::encode(&Value::Map(m))?));
        index.push(index_value(p, &hash)?);
    }
    let resources = container
        .resources
        .iter()
        .map(|(hash, r)| Ok((hash.clone(), resource_value(r)?)))
        .collect::<Result<Map, ValidationIssue>>()?;
    let categories = container
        .categories
        .iter()
        .map(category_value)
        .collect::<Result<_, _>>()?;
    let mut integrity = container.integrity_extra.clone();
    put(&mut integrity, "algo", Value::String("blake3".into()))?;
    put(
        &mut integrity,
        "container_hash",
        Value::String(ZERO_HASH.into()),
    )?;
    let mut m = container.unknown.clone();
    for (k, v) in [
        ("format", Value::String("hazeum-container".into())),
        (
            "schema_version",
            version_value(container.version, container.version_extra.clone())?,
        ),
        ("id", Value::String(container.id.clone())),
        ("meta", meta_value(&container.meta)?),
        ("categories", Value::Array(categories)),
        ("index", Value::Array(index)),
        ("presets", Value::Array(presets)),
        ("resources", Value::Map(resources)),
        ("extra", Value::Map(container.extra.clone())),
        ("integrity", Value::Map(integrity)),
    ] {
        put(&mut m, k, v)?;
    }
    let mut root = Value::Map(m);
    let hash = value::hash(&root)?;
    let Value::Map(ref mut m) = root else {
        unreachable!()
    };
    let Some(Value::Map(integrity)) = m.get_mut("integrity") else {
        unreachable!()
    };
    integrity.insert("container_hash".into(), Value::String(hash));
    let prefix = [
        b'H',
        b'Z',
        b'U',
        b'M',
        0x1a,
        container.version.major,
        container.version.minor,
        0,
    ];
    let out = value::encode_prefixed(&root, &prefix)?;
    drop(root);
    let verified = decode_impl(&out, false)?;
    if let Some(issue) = verified
        .issues
        .iter()
        .find(|i| i.severity == Severity::ItemRejected)
    {
        return Err(issue.clone());
    }
    Ok(out)
}

pub fn decode(bytes: &[u8]) -> Result<Decoded, ValidationIssue> {
    decode_impl(bytes, true)
}

/// Reuse an owned input buffer for recovery instead of copying the file.
pub(super) fn decode_owned(bytes: Vec<u8>) -> Result<Decoded, ValidationIssue> {
    let mut decoded = decode_impl(&bytes, false)?;
    decoded.original = bytes;
    Ok(decoded)
}

fn decode_impl(bytes: &[u8], retain_original: bool) -> Result<Decoded, ValidationIssue> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(error("file_limit", "HZUM exceeds 256 MiB"));
    }
    let h = header(bytes)?;
    if h.version.major != 1 || h.flags != 0 {
        return Err(error("version", "Unsupported HZUM version or flags"));
    }
    let body = &bytes[HEADER_BYTES..];
    // Root values and independently encoded preset blobs share a single
    // allocation budget for the entire container.
    let mut value_budget = value::MAX_VALUES;
    let (root, hash_range) = value::decode_root(body, &mut value_budget)?;
    let mut m = map(root)?;
    let mut issues = Vec::new();
    let mut integrity = map(m
        .remove("integrity")
        .ok_or_else(|| error("integrity", "Missing integrity"))?)?;
    if text(&mut integrity, "algo")? != "blake3" {
        return Err(error("integrity", "Unsupported integrity algorithm"));
    }
    let stored_hash = text(&mut integrity, "container_hash")?;
    hash_id(&stored_hash)?;
    // The reader has already checked canonical MessagePack. Hash the original
    // bytes with only the hash string zeroed, including rejected large resources.
    let range = hash_range
        .filter(|r| r.len() == ZERO_HASH.len())
        .ok_or_else(|| error("integrity", "Missing canonical container hash"))?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&body[..range.start]);
    hasher.update(ZERO_HASH.as_bytes());
    hasher.update(&body[range.end..]);
    let actual_hash = hasher.finalize().to_hex().to_string();
    if stored_hash != actual_hash {
        issues.push(ValidationIssue::warning(
            "integrity.container_hash",
            "container_hash",
            "Container hash mismatch",
        ));
    }
    if text(&mut m, "format")? != "hazeum-container" {
        return Err(error("format", "Unexpected HZUM format"));
    }
    let (version, version_extra) = parse_version(required(&mut m, "schema_version")?)?;
    if version != h.version {
        return Err(error("version", "Header and schema version differ"));
    }
    if version.minor > 1 {
        issues.push(ValidationIssue::warning(
            "schema_version",
            "newer_minor",
            "Newer compatible minor version",
        ));
    }
    let id = text(&mut m, "id")?;
    text_id(&id)?;
    let meta = parse_meta(required(&mut m, "meta")?)?;
    let categories = array(required(&mut m, "categories")?)?
        .into_iter()
        .map(parse_category)
        .collect::<Result<Vec<_>, _>>()?;
    categories_valid(&categories)?;
    let category_index: BTreeMap<_, _> = categories.iter().map(|c| (c.id.as_str(), c)).collect();
    let indices = array(required(&mut m, "index")?)?;
    let blobs = array(required(&mut m, "presets")?)?;
    if indices.len() > MAX_PRESETS || blobs.len() > MAX_PRESETS {
        return Err(error("preset_limit", "Too many presets"));
    }
    let raw_resources = map(required(&mut m, "resources")?)?;
    let mut total = 0u64;
    let mut resources = BTreeMap::new();
    for (hash, value) in raw_resources {
        if let Value::Map(ref r) = value
            && let Some(Value::UInt(size)) = r.get("raw_size")
        {
            total = total
                .checked_add(*size)
                .ok_or_else(|| error("resource_limit", "Resource size overflow"))?;
            if total > MAX_RAW_RESOURCES {
                return Err(error("resource_limit", "Declared resources exceed 1 GiB"));
            }
        }
        match parse_resource(&hash, value) {
            Ok(r) => {
                resources.insert(hash, r);
            }
            Err(e) => issues.push(rejected(e, format!("resources.{hash}"))),
        }
    }
    let extra = map(required(&mut m, "extra")?)?;
    let index_entries: Vec<_> = indices.into_iter().map(parse_index).collect();
    let mut candidates = Vec::new();
    let n = blobs.len().max(index_entries.len());
    let mut blobs = blobs.into_iter();
    let mut indices = index_entries.into_iter();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for i in 0..n {
        let index = indices.next();
        let blob = blobs.next();
        let result = (|| {
            let index = index.ok_or_else(|| error("index", "Missing index entry"))??;
            let Some(Value::Bin(blob)) = blob else {
                return Err(error("preset", "Expected a preset binary"));
            };
            let mut p = parse_preset(&blob, &mut value_budget)?;
            if p.id != index.id
                || p.meta.name != index.name
                || p.meta.tags != index.tags
                || p.content_hash != index.hash
            {
                return Err(error("index_mismatch", "Preset and index differ"));
            }
            if !category_matches(
                index.category.as_deref(),
                &p.meta.category_path,
                &category_index,
            ) {
                return Err(error("category", "Preset category path and index differ"));
            }
            if p.resources.iter().any(|hash| !resources.contains_key(hash)) {
                return Err(error(
                    "missing_resource",
                    "Preset references a missing or rejected resource",
                ));
            }
            p.category_id = index.category;
            p.index_extra = index.extra;
            Ok(p)
        })();
        match result {
            Ok(p) => {
                *counts.entry(p.id.clone()).or_default() += 1;
                candidates.push((i, p));
            }
            Err(e) => issues.push(rejected(e, format!("presets[{i}]"))),
        }
    }
    let mut presets = Vec::new();
    for (i, p) in candidates {
        if counts[&p.id] > 1 {
            issues.push(ValidationIssue::rejected(
                format!("presets[{i}]"),
                "duplicate_id",
                "Duplicate preset ID",
            ));
        } else {
            presets.push(p);
        }
    }
    Ok(Decoded {
        version,
        version_extra,
        id,
        meta,
        categories,
        presets,
        resources,
        issues,
        extra,
        unknown: m,
        integrity_extra: integrity,
        original: if retain_original {
            bytes.to_vec()
        } else {
            Vec::new()
        },
    })
}
