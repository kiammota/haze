// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! A deliberately small, canonical MessagePack subset. Lengths are checked before allocation.

use std::collections::BTreeMap;

use super::{
    ValidationIssue, MAX_FILE_BYTES, MAX_RESOURCE_BYTES, MAX_STRING_BYTES, MAX_DEPTH, MAX_PRESETS,
    MAX_TAGS,
};

pub type Map = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    UInt(u64),
    F32(f32),
    String(String),
    Bin(Vec<u8>),
    Array(Vec<Value>),
    Map(Map),
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Self::String(s.into())
    }
}
impl From<String> for Value {
    fn from(s: String) -> Self {
        Self::String(s)
    }
}
impl From<u32> for Value {
    fn from(n: u32) -> Self {
        Self::UInt(n.into())
    }
}
impl From<u64> for Value {
    fn from(n: u64) -> Self {
        Self::UInt(n)
    }
}

// Bound the memory amplification of arrays/maps containing tiny values, including unknown fields.
pub(super) const MAX_VALUES: usize = 2_000_000;

#[derive(Clone, Copy)]
enum Scope {
    Root,
    Index,
    IndexEntry,
    Presets,
    PresetRoot,
    PresetMeta,
    Tags,
    Integrity,
    ContainerHash,
    Resources,
    Resource,
    ResourceData,
    Other,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    values_left: usize,
    container_hash: Option<std::ops::Range<usize>>,
}

fn fail(code: &'static str, message: impl Into<String>) -> ValidationIssue {
    ValidationIssue::fatal("$", code, message)
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ValidationIssue> {
        let end = self
            .at
            .checked_add(n)
            .ok_or_else(|| fail("length_overflow", "Length overflow"))?;
        let bytes = self
            .bytes
            .get(self.at..end)
            .ok_or_else(|| fail("truncated", "Truncated MessagePack"))?;
        self.at = end;
        Ok(bytes)
    }
    fn byte(&mut self) -> Result<u8, ValidationIssue> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, ValidationIssue> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, ValidationIssue> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, ValidationIssue> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }
    fn length32(&mut self) -> Result<usize, ValidationIssue> {
        usize::try_from(self.u32()?)
            .map_err(|_| fail("length_overflow", "Length exceeds platform size"))
    }
    fn string(&mut self, len: usize) -> Result<String, ValidationIssue> {
        if len > MAX_STRING_BYTES {
            return Err(fail("string_limit", "String exceeds 4 KiB"));
        }
        let s = std::str::from_utf8(self.take(len)?).map_err(|_| fail("utf8", "Invalid UTF-8"))?;
        Ok(s.to_owned())
    }
    fn string_marker(&mut self, marker: u8) -> Result<String, ValidationIssue> {
        let len = match marker {
            0xa0..=0xbf => usize::from(marker & 31),
            0xd9 => {
                let n = self.byte()? as usize;
                if n < 32 {
                    return Err(fail("noncanonical", "Noncanonical string"));
                }
                n
            }
            0xda => {
                let n = usize::from(self.u16()?);
                if n <= u8::MAX as usize {
                    return Err(fail("noncanonical", "Noncanonical string"));
                }
                n
            }
            0xdb => {
                let n = self.length32()?;
                if n <= u16::MAX as usize {
                    return Err(fail("noncanonical", "Noncanonical string"));
                }
                n
            }
            _ => return Err(fail("map_key", "Map keys must be UTF-8 strings")),
        };
        self.string(len)
    }
    fn value(&mut self, depth: usize, scope: Scope) -> Result<Value, ValidationIssue> {
        if depth > MAX_DEPTH {
            return Err(fail("depth_limit", "MessagePack nesting exceeds 32"));
        }
        self.values_left = self
            .values_left
            .checked_sub(1)
            .ok_or_else(|| fail("value_limit", "Too many MessagePack values"))?;
        let marker = self.byte()?;
        Ok(match marker {
            0x00..=0x7f => Value::UInt(marker.into()),
            0xe0..=0xff => Value::Int(i64::from(marker as i8)),
            0xc0 => Value::Nil,
            0xc2 => Value::Bool(false),
            0xc3 => Value::Bool(true),
            0xcc => {
                let n = self.byte()?;
                if n < 128 {
                    return Err(fail("noncanonical", "Noncanonical integer"));
                }
                Value::UInt(n.into())
            }
            0xcd => {
                let n = self.u16()?;
                if n <= u8::MAX.into() {
                    return Err(fail("noncanonical", "Noncanonical integer"));
                }
                Value::UInt(n.into())
            }
            0xce => {
                let n = self.u32()?;
                if n <= u16::MAX.into() {
                    return Err(fail("noncanonical", "Noncanonical integer"));
                }
                Value::UInt(n.into())
            }
            0xcf => {
                let n = self.u64()?;
                if n <= u32::MAX.into() {
                    return Err(fail("noncanonical", "Noncanonical integer"));
                }
                Value::UInt(n)
            }
            0xd0 => {
                let n = self.byte()? as i8;
                if n >= -32 {
                    return Err(fail("noncanonical", "Noncanonical integer"));
                }
                Value::Int(n.into())
            }
            0xd1 => {
                let n = self.u16()? as i16;
                if n >= i8::MIN.into() {
                    return Err(fail("noncanonical", "Noncanonical integer"));
                }
                Value::Int(n.into())
            }
            0xd2 => {
                let n = self.u32()? as i32;
                if n >= i16::MIN.into() {
                    return Err(fail("noncanonical", "Noncanonical integer"));
                }
                Value::Int(n.into())
            }
            0xd3 => {
                let n = self.u64()? as i64;
                if n >= i32::MIN.into() {
                    return Err(fail("noncanonical", "Noncanonical integer"));
                }
                Value::Int(n)
            }
            0xca => {
                let n = f32::from_bits(self.u32()?);
                if !n.is_finite() {
                    return Err(fail("float", "Non-finite float"));
                }
                Value::F32(n)
            }
            0xa0..=0xbf | 0xd9..=0xdb => {
                let s = self.string_marker(marker)?;
                if matches!(scope, Scope::ContainerHash) {
                    self.container_hash = Some(self.at - s.len()..self.at);
                }
                Value::String(s)
            }
            0xc4..=0xc6 => {
                let n = match marker {
                    0xc4 => self.byte()? as usize,
                    0xc5 => {
                        let n = usize::from(self.u16()?);
                        if n <= u8::MAX as usize {
                            return Err(fail("noncanonical", "Noncanonical binary"));
                        }
                        n
                    }
                    _ => {
                        let n = self.length32()?;
                        if n <= u16::MAX as usize {
                            return Err(fail("noncanonical", "Noncanonical binary"));
                        }
                        n
                    }
                };
                let bytes = self.take(n)?;
                if matches!(scope, Scope::ResourceData) && n > MAX_RESOURCE_BYTES {
                    // Do not allocate a rejected resource. Its original bytes
                    // still participate in the container integrity hash.
                    Value::Nil
                } else {
                    Value::Bin(bytes.to_vec())
                }
            }
            0x90..=0x9f | 0xdc | 0xdd => {
                let n = match marker {
                    0x90..=0x9f => usize::from(marker & 15),
                    0xdc => {
                        let n = usize::from(self.u16()?);
                        if n < 16 {
                            return Err(fail("noncanonical", "Noncanonical array"));
                        }
                        n
                    }
                    _ => {
                        let n = self.length32()?;
                        if n <= u16::MAX as usize {
                            return Err(fail("noncanonical", "Noncanonical array"));
                        }
                        n
                    }
                };
                if matches!(scope, Scope::Index | Scope::Presets) && n > MAX_PRESETS {
                    return Err(fail("preset_limit", "Too many presets"));
                }
                if n > self.remaining() || n > self.values_left {
                    return Err(fail(
                        "length_limit",
                        "Array exceeds remaining input or value limit",
                    ));
                }
                if matches!(scope, Scope::Tags) && n > MAX_TAGS {
                    // Consume and validate the item without allocating its array.
                    // The schema layer rejects this index/preset independently.
                    for _ in 0..n {
                        self.value(depth + 1, Scope::Other)?;
                    }
                    return Ok(Value::Nil);
                }
                let mut a = Vec::new();
                a.try_reserve(n.min(1024))
                    .map_err(|_| fail("allocation", "Cannot allocate array"))?;
                for _ in 0..n {
                    if a.len() == a.capacity() {
                        a.try_reserve(1)
                            .map_err(|_| fail("allocation", "Cannot allocate array"))?;
                    }
                    let child = if matches!(scope, Scope::Index) {
                        Scope::IndexEntry
                    } else {
                        Scope::Other
                    };
                    a.push(self.value(depth + 1, child)?);
                }
                Value::Array(a)
            }
            0x80..=0x8f | 0xde | 0xdf => {
                let n = match marker {
                    0x80..=0x8f => usize::from(marker & 15),
                    0xde => {
                        let n = usize::from(self.u16()?);
                        if n < 16 {
                            return Err(fail("noncanonical", "Noncanonical map"));
                        }
                        n
                    }
                    _ => {
                        let n = self.length32()?;
                        if n <= u16::MAX as usize {
                            return Err(fail("noncanonical", "Noncanonical map"));
                        }
                        n
                    }
                };
                if n > self.remaining() / 2 || n > self.values_left {
                    return Err(fail(
                        "length_limit",
                        "Map exceeds remaining input or value limit",
                    ));
                }
                let mut m = Map::new();
                let mut previous: Option<String> = None;
                for _ in 0..n {
                    let marker = self.byte()?;
                    let key = self.string_marker(marker)?;
                    if previous
                        .as_ref()
                        .is_some_and(|p| p.as_bytes() >= key.as_bytes())
                    {
                        return Err(fail(
                            "map_order",
                            "Map keys must be unique and sorted by UTF-8 bytes",
                        ));
                    }
                    let next = match (scope, key.as_str()) {
                        (Scope::Root, "index") => Scope::Index,
                        (Scope::Root, "presets") => Scope::Presets,
                        (Scope::IndexEntry, "tags") => Scope::Tags,
                        (Scope::PresetRoot, "meta") => Scope::PresetMeta,
                        (Scope::PresetMeta, "tags") => Scope::Tags,
                        (Scope::Root, "integrity") => Scope::Integrity,
                        (Scope::Integrity, "container_hash") => Scope::ContainerHash,
                        (Scope::Root, "resources") => Scope::Resources,
                        (Scope::Resources, _) => Scope::Resource,
                        (Scope::Resource, "data") => Scope::ResourceData,
                        _ => Scope::Other,
                    };
                    let value = self.value(depth + 1, next)?;
                    previous = Some(key.clone());
                    m.insert(key, value);
                }
                Value::Map(m)
            }
            _ => return Err(fail("unsupported_type", "Unsupported MessagePack marker")),
        })
    }
}

fn read(
    bytes: &[u8],
    root: bool,
    budget: &mut usize,
) -> Result<(Value, Option<std::ops::Range<usize>>), ValidationIssue> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(fail("file_limit", "MessagePack exceeds 256 MiB"));
    }
    let mut reader = Reader {
        bytes,
        at: 0,
        values_left: *budget,
        container_hash: None,
    };
    let value = reader.value(0, if root { Scope::Root } else { Scope::PresetRoot });
    *budget = reader.values_left;
    let value = value?;
    if reader.at != bytes.len() {
        return Err(fail("trailing_data", "Trailing MessagePack bytes"));
    }
    Ok((value, reader.container_hash))
}

pub(super) fn decode(bytes: &[u8], root: bool) -> Result<Value, ValidationIssue> {
    let mut budget = MAX_VALUES;
    read(bytes, root, &mut budget).map(|(value, _)| value)
}

pub(super) fn decode_preset(bytes: &[u8], budget: &mut usize) -> Result<Value, ValidationIssue> {
    read(bytes, false, budget).map(|(value, _)| value)
}

pub(super) fn decode_root(
    bytes: &[u8],
    budget: &mut usize,
) -> Result<(Value, Option<std::ops::Range<usize>>), ValidationIssue> {
    read(bytes, true, budget)
}

enum Output {
    Bytes(Vec<u8>),
    Hash(Box<blake3::Hasher>),
}

struct Writer {
    output: Output,
    len: usize,
}
impl Writer {
    fn add(&mut self, bytes: &[u8]) -> Result<(), ValidationIssue> {
        let Some(len) = self
            .len
            .checked_add(bytes.len())
            .filter(|&n| n <= MAX_FILE_BYTES)
        else {
            return Err(fail("file_limit", "MessagePack exceeds 256 MiB"));
        };
        match &mut self.output {
            Output::Bytes(out) => {
                out.try_reserve(bytes.len())
                    .map_err(|_| fail("allocation", "Cannot allocate output"))?;
                out.extend_from_slice(bytes);
            }
            Output::Hash(hash) => {
                hash.update(bytes);
            }
        }
        self.len = len;
        Ok(())
    }
    fn byte(&mut self, b: u8) -> Result<(), ValidationIssue> {
        self.add(&[b])
    }
    fn uint(&mut self, n: u64) -> Result<(), ValidationIssue> {
        if n <= 127 {
            self.byte(n as u8)
        } else if n <= u8::MAX.into() {
            self.add(&[0xcc, n as u8])
        } else if n <= u16::MAX.into() {
            self.byte(0xcd)?;
            self.add(&(n as u16).to_be_bytes())
        } else if n <= u32::MAX.into() {
            self.byte(0xce)?;
            self.add(&(n as u32).to_be_bytes())
        } else {
            self.byte(0xcf)?;
            self.add(&n.to_be_bytes())
        }
    }
    fn int(&mut self, n: i64) -> Result<(), ValidationIssue> {
        if n >= 0 {
            return self.uint(n as u64);
        }
        if n >= -32 {
            self.byte(n as u8)
        } else if n >= i8::MIN.into() {
            self.add(&[0xd0, n as u8])
        } else if n >= i16::MIN.into() {
            self.byte(0xd1)?;
            self.add(&(n as i16).to_be_bytes())
        } else if n >= i32::MIN.into() {
            self.byte(0xd2)?;
            self.add(&(n as i32).to_be_bytes())
        } else {
            self.byte(0xd3)?;
            self.add(&n.to_be_bytes())
        }
    }
    fn length(
        &mut self,
        n: usize,
        fixed: Option<(u8, usize)>,
        m8: Option<u8>,
        m16: u8,
        m32: u8,
    ) -> Result<(), ValidationIssue> {
        if let Some((base, max)) = fixed
            && n <= max
        {
            return self.byte(base | n as u8);
        }
        if let Some(marker) = m8
            && n <= u8::MAX as usize
        {
            return self.add(&[marker, n as u8]);
        }
        if n <= u16::MAX as usize {
            self.byte(m16)?;
            self.add(&(n as u16).to_be_bytes())
        } else {
            let n = u32::try_from(n).map_err(|_| fail("length_overflow", "Length exceeds u32"))?;
            self.byte(m32)?;
            self.add(&n.to_be_bytes())
        }
    }
    fn string(&mut self, s: &str) -> Result<(), ValidationIssue> {
        if s.len() > MAX_STRING_BYTES {
            return Err(fail("string_limit", "String exceeds 4 KiB"));
        }
        self.length(s.len(), Some((0xa0, 31)), Some(0xd9), 0xda, 0xdb)?;
        self.add(s.as_bytes())
    }
    fn value(
        &mut self,
        value: &Value,
        depth: usize,
        left: &mut usize,
    ) -> Result<(), ValidationIssue> {
        if depth > MAX_DEPTH {
            return Err(fail("depth_limit", "MessagePack nesting exceeds 32"));
        }
        *left = left
            .checked_sub(1)
            .ok_or_else(|| fail("value_limit", "Too many MessagePack values"))?;
        match value {
            Value::Nil => self.byte(0xc0),
            Value::Bool(false) => self.byte(0xc2),
            Value::Bool(true) => self.byte(0xc3),
            Value::UInt(n) => self.uint(*n),
            Value::Int(n) => self.int(*n),
            Value::F32(n) => {
                if !n.is_finite() {
                    return Err(fail("float", "Non-finite float"));
                }
                self.byte(0xca)?;
                self.add(&n.to_bits().to_be_bytes())
            }
            Value::String(s) => self.string(s),
            Value::Bin(bytes) => {
                self.length(bytes.len(), None, Some(0xc4), 0xc5, 0xc6)?;
                self.add(bytes)
            }
            Value::Array(a) => {
                self.length(a.len(), Some((0x90, 15)), None, 0xdc, 0xdd)?;
                for v in a {
                    self.value(v, depth + 1, left)?;
                }
                Ok(())
            }
            Value::Map(m) => {
                self.length(m.len(), Some((0x80, 15)), None, 0xde, 0xdf)?;
                for (k, v) in m {
                    self.string(k)?;
                    self.value(v, depth + 1, left)?;
                }
                Ok(())
            }
        }
    }
}

pub(super) fn encode(value: &Value) -> Result<Vec<u8>, ValidationIssue> {
    encode_prefixed(value, &[])
}

pub(super) fn encode_prefixed(value: &Value, prefix: &[u8]) -> Result<Vec<u8>, ValidationIssue> {
    let mut writer = Writer {
        output: Output::Bytes(Vec::new()),
        len: 0,
    };
    writer.add(prefix)?;
    let mut left = MAX_VALUES;
    writer.value(value, 0, &mut left)?;
    let Output::Bytes(bytes) = writer.output else {
        unreachable!()
    };
    Ok(bytes)
}

/// Hash canonical bytes as they are written, without materializing another
/// copy of potentially large resources.
pub(super) fn hash(value: &Value) -> Result<String, ValidationIssue> {
    let mut writer = Writer {
        output: Output::Hash(Box::new(blake3::Hasher::new())),
        len: 0,
    };
    let mut left = MAX_VALUES;
    writer.value(value, 0, &mut left)?;
    let Output::Hash(hash) = writer.output else {
        unreachable!()
    };
    Ok(hash.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_hash_matches_encoded_bytes_and_finds_only_root_integrity() {
        let value = Value::Map(Map::from([
            (
                "integrity".into(),
                Value::Map(Map::from([(
                    "container_hash".into(),
                    Value::String("a".repeat(64)),
                )])),
            ),
            (
                "other".into(),
                Value::Map(Map::from([(
                    "container_hash".into(),
                    Value::String("b".repeat(64)),
                )])),
            ),
        ]));
        let encoded = encode(&value).unwrap();
        assert_eq!(
            hash(&value).unwrap(),
            blake3::hash(&encoded).to_hex().to_string()
        );
        let mut budget = MAX_VALUES;
        let (_, range) = decode_root(&encoded, &mut budget).unwrap();
        let range = range.unwrap();
        assert_eq!(&encoded[range], "a".repeat(64).as_bytes());
    }

    #[test]
    fn oversized_resource_is_skipped_without_copying_its_payload() {
        let len = MAX_RESOURCE_BYTES + 1;
        let mut bytes = Vec::with_capacity(len + 32);
        bytes.extend_from_slice(b"\x81\xa9resources\x81\xa2id\x81\xa4data\xc6");
        bytes.extend_from_slice(&(len as u32).to_be_bytes());
        bytes.resize(bytes.len() + len, 0);
        let mut budget = MAX_VALUES;
        let (value, _) = decode_root(&bytes, &mut budget).unwrap();
        let Value::Map(root) = value else {
            panic!("root")
        };
        let Value::Map(resources) = &root["resources"] else {
            panic!("resources")
        };
        let Value::Map(resource) = &resources["id"] else {
            panic!("resource")
        };
        assert_eq!(resource["data"], Value::Nil);
    }

    #[test]
    fn root_and_preset_share_the_same_value_budget() {
        let root = encode(&Value::Array(vec![Value::Nil; 2])).unwrap();
        let preset = encode(&Value::Array(vec![Value::Nil; 2])).unwrap();
        let mut budget = 5;
        decode_root(&root, &mut budget).unwrap();
        assert_eq!(budget, 2);
        assert!(decode_preset(&preset, &mut budget).is_err());
        assert!(budget <= 2);
    }
}
