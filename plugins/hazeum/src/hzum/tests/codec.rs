// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[test]
fn canonical_integer_and_float_vectors() {
    let v = Value::Array(vec![
        Value::Int(-33),
        Value::Int(-32),
        Value::UInt(127),
        Value::UInt(128),
        Value::UInt(256),
        Value::F32(0.5),
    ]);
    let encoded = value::encode(&v).unwrap();
    assert_eq!(
        encoded,
        [
            0x96, 0xd0, 0xdf, 0xe0, 0x7f, 0xcc, 0x80, 0xcd, 1, 0, 0xca, 0x3f, 0, 0, 0
        ]
    );
    assert_eq!(
        value::encode(&value::decode(&encoded, false).unwrap()).unwrap(),
        encoded
    );
}

#[test]
fn rejects_noncanonical_and_unsupported_messagepack() {
    for bytes in [
        &b"\xcc\x01"[..],
        &b"\xd9\x01a"[..],
        &b"\xdc\x00\x01\xc0"[..],
        &b"\x82\xa1b\xc0\xa1a\xc0"[..],
        &b"\x82\xa1a\xc0\xa1a\xc0"[..],
        &b"\xcb\x3f\xf0\x00\x00\x00\x00\x00\x00"[..],
        &b"\xca\x7f\xc0\x00\x00"[..],
        &b"\xd4\x01\x00"[..],
        &b"\xc0\xc0"[..],
        &b"\xa1\xff"[..],
    ] {
        assert!(value::decode(bytes, false).is_err(), "{bytes:?}");
    }
}

#[test]
fn rejects_lengths_depth_and_strings_before_allocating() {
    for bytes in [
        &b"\xdd\xff\xff\xff\xff"[..],
        &b"\xc6\xff\xff\xff\xff"[..],
        &b"\xda\x10\x01"[..],
    ] {
        assert!(value::decode(bytes, false).is_err());
    }
    let mut deep = vec![0x91; MAX_DEPTH + 1];
    deep.push(0xc0);
    assert_eq!(value::decode(&deep, false).unwrap_err().code, "depth_limit");
    assert!(value::encode(&Value::String("x".repeat(MAX_STRING_BYTES + 1))).is_err());
    assert!(value::encode(&Value::F32(f32::INFINITY)).is_err());
    let oversized_index = [0x81, 0xa5, b'i', b'n', b'd', b'e', b'x', 0xdc, 0x27, 0x11];
    assert_eq!(
        value::decode(&oversized_index, true).unwrap_err().code,
        "preset_limit"
    );
}

#[test]
fn preset_blobs_share_an_allocation_budget() {
    let bytes = value::encode(&Value::Array(vec![Value::Nil; 3])).unwrap();
    let mut budget = 5;
    assert!(value::decode_preset(&bytes, &mut budget).is_ok());
    assert_eq!(budget, 1);
    assert!(value::decode_preset(&bytes, &mut budget).is_err());
}

#[test]
fn round_trip_retains_unknown_fields_at_each_level() {
    let mut c = fixture();
    let ext = Value::Map(Map::from([(
        "nested".into(),
        Value::Array(vec![Value::F32(0.3), Value::Bool(true)]),
    )]));
    c.version.minor = 7;
    c.unknown.insert("future".into(), ext.clone());
    c.version_extra.insert("future_version".into(), ext.clone());
    c.meta.unknown.insert("future_meta".into(), ext.clone());
    c.categories[0]
        .unknown
        .insert("future_category".into(), ext.clone());
    c.presets[0]
        .unknown
        .insert("future_preset".into(), ext.clone());
    c.presets[0]
        .meta
        .unknown
        .insert("future_preset_meta".into(), ext.clone());
    c.presets[0]
        .origin
        .unknown
        .insert("future_origin".into(), ext.clone());
    c.presets[0]
        .index_extra
        .insert("future_index".into(), ext.clone());
    c.integrity_extra
        .insert("future_integrity".into(), ext.clone());
    c.resources
        .values_mut()
        .next()
        .unwrap()
        .unknown
        .insert("future_resource".into(), ext);
    let bytes = encode(&c).unwrap();
    let decoded = decode(&bytes).unwrap();
    assert_eq!(decoded.presets.len(), 2);
    assert!(decoded.issues.iter().any(|i| i.code == "newer_minor"));
    assert_eq!(decoded.encode_original(), bytes);
    assert_eq!(encode(&decoded.into_container().unwrap()).unwrap(), bytes);
}

#[test]
fn header_inspection_and_version_consistency() {
    let bytes = encode(&fixture()).unwrap();
    let info = inspect(&bytes).unwrap();
    assert!(info.supported);
    assert_eq!(info.id.as_deref(), Some(BANK));
    assert_eq!(info.name.as_deref(), Some("Test bank"));
    let mut future = bytes.clone();
    future[5] = 2;
    assert!(!inspect(&future).unwrap().supported);
    assert!(decode(&future).is_err());
    assert!(migrate(&future).is_err());
    let mut mismatch = bytes;
    mismatch[6] = 2;
    assert_eq!(decode(&mismatch).unwrap_err().code, "version");
}
