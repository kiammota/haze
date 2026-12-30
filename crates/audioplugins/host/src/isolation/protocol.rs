// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Format-neutral framed binary control protocol between Haze and isolated plugin workers.

use std::io::{Read, Write};
use std::path::PathBuf;

use crate::{Descriptor, Format, Kind, Menu, MenuItem, NoteOut, ParamInfo};

pub const CONTROL_MAGIC: [u8; 4] = *b"HZPI";
pub const CONTROL_VERSION: u16 = 1;
pub const MAX_CONTROL_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_PARAMS: usize = 16_384;
pub const MAX_DESCRIPTORS: usize = 4_096;
pub const MAX_MENU_DEPTH: usize = 16;

// Host -> Worker commands
pub const CMD_ACTIVATE: u16 = 1;
pub const CMD_LOAD_STATE: u16 = 2;
pub const CMD_SAVE_STATE: u16 = 3;
pub const CMD_SET_PARAM: u16 = 4;
pub const CMD_SHUTDOWN: u16 = 5;
pub const CMD_FLUSH_PARAMS: u16 = 6;
pub const CMD_RENDER_MODE: u16 = 7;
pub const CMD_EDITOR_OPEN: u16 = 8;
pub const CMD_EDITOR_CLOSE: u16 = 9;
pub const CMD_SYSEX: u16 = 10;
pub const CMD_PARAM_TEXT: u16 = 11;
pub const CMD_MENU_DONE: u16 = 12;
pub const CMD_CAPTURE_NOTES: u16 = 13;
pub const CMD_SNAPSHOT: u16 = 14;

// Worker -> Host messages
pub const MSG_READY: u16 = 101;
pub const MSG_STATE: u16 = 103;
pub const MSG_ERROR: u16 = 104;
pub const MSG_HEARTBEAT: u16 = 105;
pub const MSG_COMPLETE: u16 = 106;
pub const MSG_REQUEST_FAILED: u16 = 107;
pub const MSG_PARAM_RESULT: u16 = 108;
pub const MSG_PARAM_EVENTS: u16 = 109;
pub const MSG_EDITOR_CAPABILITY: u16 = 110;
pub const MSG_EDITOR_OPENED: u16 = 111;
pub const MSG_EDITOR_CLOSED: u16 = 112;
pub const MSG_EDITOR_RESIZED: u16 = 113;
pub const MSG_EDITOR_FAILED: u16 = 114;
pub const MSG_PARAM_TEXT: u16 = 115;
pub const MSG_MENU: u16 = 116;
pub const MSG_AUTOMATION_REQUESTS: u16 = 117;
pub const MSG_NOTES_OUT: u16 = 118;
pub const MSG_SCAN_RESULT: u16 = 119;
pub const MSG_SNAPSHOT: u16 = 120;

pub fn write_frame(out: &mut impl Write, kind: u16, payload: &[u8]) -> Result<(), String> {
    if payload.len() > MAX_CONTROL_BYTES {
        return Err("plugin control payload exceeds the protocol limit".into());
    }
    out.write_all(&CONTROL_MAGIC).map_err(|e| e.to_string())?;
    out.write_all(&CONTROL_VERSION.to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&kind.to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(&(payload.len() as u32).to_le_bytes())
        .map_err(|e| e.to_string())?;
    out.write_all(payload).map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())
}

pub fn read_frame(input: &mut impl Read) -> Result<(u16, Vec<u8>), String> {
    let mut header = [0u8; 12];
    input.read_exact(&mut header).map_err(|e| e.to_string())?;
    if header[..4] != CONTROL_MAGIC || u16::from_le_bytes([header[4], header[5]]) != CONTROL_VERSION
    {
        return Err("invalid plugin control protocol header".into());
    }
    let kind = u16::from_le_bytes([header[6], header[7]]);
    let len = u32::from_le_bytes(
        header[8..12]
            .try_into()
            .map_err(|_| "invalid control frame length")?,
    ) as usize;
    if len > MAX_CONTROL_BYTES {
        return Err("plugin control payload exceeds the protocol limit".into());
    }
    let mut payload = vec![0u8; len];
    input.read_exact(&mut payload).map_err(|e| e.to_string())?;
    Ok((kind, payload))
}

pub fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn put_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn put_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn put_f64(out: &mut Vec<u8>, value: f64) {
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn put_string(out: &mut Vec<u8>, value: &str) -> Result<(), String> {
    let len = u16::try_from(value.len()).map_err(|_| "plugin metadata string is too long")?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(value.as_bytes());
    Ok(())
}

pub fn take_u8(input: &mut &[u8]) -> Result<u8, String> {
    let (&first, rest) = input.split_first().ok_or("truncated plugin control byte")?;
    *input = rest;
    Ok(first)
}

pub fn take_u32(input: &mut &[u8]) -> Result<u32, String> {
    if input.len() < 4 {
        return Err("truncated plugin control integer".into());
    }
    let (head, rest) = input.split_at(4);
    *input = rest;
    Ok(u32::from_le_bytes(
        head.try_into().map_err(|_| "invalid integer")?,
    ))
}

pub fn take_i32(input: &mut &[u8]) -> Result<i32, String> {
    if input.len() < 4 {
        return Err("truncated plugin control signed integer".into());
    }
    let (head, rest) = input.split_at(4);
    *input = rest;
    Ok(i32::from_le_bytes(
        head.try_into().map_err(|_| "invalid signed integer")?,
    ))
}

pub fn take_u64(input: &mut &[u8]) -> Result<u64, String> {
    if input.len() < 8 {
        return Err("truncated plugin control u64".into());
    }
    let (head, rest) = input.split_at(8);
    *input = rest;
    Ok(u64::from_le_bytes(
        head.try_into().map_err(|_| "invalid u64")?,
    ))
}

pub fn take_f32(input: &mut &[u8]) -> Result<f32, String> {
    if input.len() < 4 {
        return Err("truncated plugin control f32".into());
    }
    let (head, rest) = input.split_at(4);
    *input = rest;
    Ok(f32::from_le_bytes(
        head.try_into().map_err(|_| "invalid f32")?,
    ))
}

pub fn take_f64(input: &mut &[u8]) -> Result<f64, String> {
    if input.len() < 8 {
        return Err("truncated plugin control value".into());
    }
    let (head, rest) = input.split_at(8);
    *input = rest;
    Ok(f64::from_le_bytes(
        head.try_into().map_err(|_| "invalid number")?,
    ))
}

pub fn take_string(input: &mut &[u8]) -> Result<String, String> {
    if input.len() < 2 {
        return Err("truncated plugin metadata string".into());
    }
    let len = u16::from_le_bytes([input[0], input[1]]) as usize;
    *input = &input[2..];
    if input.len() < len {
        return Err("truncated plugin metadata string".into());
    }
    let (text, rest) = input.split_at(len);
    *input = rest;
    String::from_utf8(text.to_vec()).map_err(|e| e.to_string())
}

pub fn encode_params(params: &[(u32, f64)]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(params.len() * 12);
    for &(id, value) in params {
        put_u32(&mut bytes, id);
        put_f64(&mut bytes, value);
    }
    bytes
}

pub struct MetadataPayload {
    pub latency: u32,
    pub tail: u32,
    pub puts_out_notes: bool,
    pub help_url: Option<String>,
    pub params: Vec<ParamInfo>,
    pub values: Vec<(u32, f64)>,
    pub extra_names: Vec<String>,
}

pub fn encode_metadata(
    latency: u32,
    tail: u32,
    puts_out_notes: bool,
    help_url: Option<&str>,
    params: &[(ParamInfo, f64)],
    extra_names: &[String],
) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    put_u32(&mut bytes, latency);
    put_u32(&mut bytes, tail);
    bytes.push(u8::from(puts_out_notes));
    match help_url {
        Some(url) => {
            bytes.push(1);
            put_string(&mut bytes, url)?;
        }
        None => bytes.push(0),
    }
    put_u32(&mut bytes, extra_names.len() as u32);
    put_u32(&mut bytes, params.len() as u32);
    for (info, value) in params {
        put_u32(&mut bytes, info.id);
        put_f64(&mut bytes, info.min);
        put_f64(&mut bytes, info.max);
        put_f64(&mut bytes, info.default);
        put_f64(&mut bytes, *value);
        put_u32(&mut bytes, info.steps);
        let flags = u32::from(info.automatable)
            | (u32::from(info.read_only) << 1)
            | (u32::from(info.hidden) << 2)
            | (u32::from(info.bypass) << 3)
            | (u32::from(info.enumerated) << 4);
        put_u32(&mut bytes, flags);
        put_string(&mut bytes, &info.name)?;
        put_string(&mut bytes, &info.unit)?;
        put_string(&mut bytes, &info.group)?;
    }
    for name in extra_names {
        put_string(&mut bytes, name)?;
    }
    Ok(bytes)
}

pub fn decode_metadata(bytes: &[u8], max_extras: usize) -> Result<MetadataPayload, String> {
    let mut input = bytes;
    let latency = take_u32(&mut input)?;
    let tail = take_u32(&mut input)?;
    let puts_out_notes = take_u8(&mut input)? != 0;
    let has_help = take_u8(&mut input)? != 0;
    let help_url = if has_help {
        Some(take_string(&mut input)?)
    } else {
        None
    };
    let extras = take_u32(&mut input)? as usize;
    let count = take_u32(&mut input)? as usize;
    if count > MAX_PARAMS {
        return Err("plugin worker returned too many parameters".into());
    }
    let mut params = Vec::with_capacity(count);
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        let id = take_u32(&mut input)?;
        let min = take_f64(&mut input)?;
        let max = take_f64(&mut input)?;
        let default = take_f64(&mut input)?;
        let value = take_f64(&mut input)?;
        let steps = take_u32(&mut input)?;
        let flags = take_u32(&mut input)?;
        let name = take_string(&mut input)?;
        let unit = take_string(&mut input)?;
        let group = take_string(&mut input)?;
        params.push(ParamInfo {
            id,
            name,
            unit,
            group,
            min,
            max,
            default,
            steps,
            automatable: flags & 1 != 0,
            read_only: flags & 2 != 0,
            hidden: flags & 4 != 0,
            bypass: flags & 8 != 0,
            enumerated: flags & 16 != 0,
        });
        values.push((id, value));
    }
    let mut extra_names = Vec::with_capacity(extras.min(max_extras));
    for i in 0..extras {
        let name = take_string(&mut input)?;
        if i < max_extras {
            extra_names.push(name);
        }
    }
    if !input.is_empty() {
        return Err("plugin worker metadata has trailing bytes".into());
    }
    Ok(MetadataPayload {
        latency,
        tail,
        puts_out_notes,
        help_url,
        params,
        values,
        extra_names,
    })
}

pub fn encode_descriptors(descs: &[Descriptor]) -> Result<Vec<u8>, String> {
    if descs.len() > MAX_DESCRIPTORS {
        return Err("too many plugin descriptors".into());
    }
    let mut out = Vec::new();
    put_u32(&mut out, descs.len() as u32);
    for d in descs {
        put_string(&mut out, d.format.as_str())?;
        put_string(&mut out, &d.id)?;
        put_string(&mut out, &d.name)?;
        put_string(&mut out, &d.vendor)?;
        put_string(&mut out, &d.version)?;
        let kind_byte = match d.kind {
            Kind::Instrument => 1,
            Kind::Effect => 2,
            Kind::Other => 0,
        };
        out.push(kind_byte);
        put_u32(&mut out, d.features.len() as u32);
        for f in &d.features {
            put_string(&mut out, f)?;
        }
        put_string(&mut out, &d.path.to_string_lossy())?;
    }
    Ok(out)
}

pub fn decode_descriptors(bytes: &[u8]) -> Result<Vec<Descriptor>, String> {
    let mut input = bytes;
    let count = take_u32(&mut input)? as usize;
    if count > MAX_DESCRIPTORS {
        return Err("scanner returned too many plugin descriptors".into());
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let fmt_str = take_string(&mut input)?;
        let format =
            Format::parse(&fmt_str).ok_or_else(|| format!("unknown plugin format {fmt_str}"))?;
        let id = take_string(&mut input)?;
        let name = take_string(&mut input)?;
        let vendor = take_string(&mut input)?;
        let version = take_string(&mut input)?;
        let kind = match take_u8(&mut input)? {
            1 => Kind::Instrument,
            2 => Kind::Effect,
            _ => Kind::Other,
        };
        let feat_count = take_u32(&mut input)? as usize;
        if feat_count > 256 {
            return Err("too many plugin features".into());
        }
        let mut features = Vec::with_capacity(feat_count);
        for _ in 0..feat_count {
            features.push(take_string(&mut input)?);
        }
        let path = PathBuf::from(take_string(&mut input)?);
        out.push(Descriptor {
            format,
            id,
            name,
            vendor,
            version,
            features,
            kind,
            path,
        });
    }
    if !input.is_empty() {
        return Err("scanner result has trailing bytes".into());
    }
    Ok(out)
}

pub fn encode_notes_out(notes: &[NoteOut]) -> Vec<u8> {
    let mut out = Vec::with_capacity(notes.len() * 11);
    for n in notes {
        put_u32(&mut out, n.offset);
        out.push(n.key);
        out.push(n.channel);
        put_f32(&mut out, n.velocity);
        out.push(u8::from(n.on));
    }
    out
}

pub fn decode_notes_out(bytes: &[u8]) -> Result<Vec<NoteOut>, String> {
    let mut input = bytes;
    let mut out = Vec::with_capacity(bytes.len() / 11);
    while !input.is_empty() {
        let offset = take_u32(&mut input)?;
        let key = take_u8(&mut input)?;
        let channel = take_u8(&mut input)?;
        let velocity = take_f32(&mut input)?;
        let on = take_u8(&mut input)? != 0;
        out.push(NoteOut {
            offset,
            key,
            channel,
            velocity,
            on,
        });
    }
    Ok(out)
}

pub fn encode_u32_list(ids: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ids.len() * 4);
    for &id in ids {
        put_u32(&mut out, id);
    }
    out
}

pub fn decode_u32_list(bytes: &[u8]) -> Result<Vec<u32>, String> {
    if !bytes.len().is_multiple_of(4) {
        return Err("invalid u32 list payload".into());
    }
    let mut input = bytes;
    let mut out = Vec::with_capacity(bytes.len() / 4);
    while !input.is_empty() {
        out.push(take_u32(&mut input)?);
    }
    Ok(out)
}

pub fn encode_menu(menu: &Menu) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    put_u64(&mut out, menu.id);
    put_i32(&mut out, menu.at.0);
    put_i32(&mut out, menu.at.1);
    encode_menu_items(&mut out, &menu.items, 0)?;
    Ok(out)
}

fn encode_menu_items(out: &mut Vec<u8>, items: &[MenuItem], depth: usize) -> Result<(), String> {
    if depth > MAX_MENU_DEPTH {
        return Err("plugin menu nesting too deep".into());
    }
    put_u32(out, items.len() as u32);
    for item in items {
        match item {
            MenuItem::Entry {
                label,
                pick,
                enabled,
                checked,
            } => {
                out.push(0);
                put_string(out, label)?;
                put_u32(out, *pick as u32);
                out.push(u8::from(*enabled) | (u8::from(*checked) << 1));
            }
            MenuItem::Separator => out.push(1),
            MenuItem::Sub { label, items } => {
                out.push(2);
                put_string(out, label)?;
                encode_menu_items(out, items, depth + 1)?;
            }
        }
    }
    Ok(())
}

pub fn decode_menu(bytes: &[u8]) -> Result<Menu, String> {
    let mut input = bytes;
    let id = take_u64(&mut input)?;
    let x = take_i32(&mut input)?;
    let y = take_i32(&mut input)?;
    let items = decode_menu_items(&mut input, 0)?;
    if !input.is_empty() {
        return Err("plugin menu payload has trailing bytes".into());
    }
    Ok(Menu {
        id,
        at: (x, y),
        items,
    })
}

fn decode_menu_items(input: &mut &[u8], depth: usize) -> Result<Vec<MenuItem>, String> {
    if depth > MAX_MENU_DEPTH {
        return Err("plugin menu nesting too deep".into());
    }
    let count = take_u32(input)? as usize;
    if count > 1024 {
        return Err("too many menu items".into());
    }
    let mut items = Vec::with_capacity(count);
    for _ in 0..count {
        match take_u8(input)? {
            0 => {
                let label = take_string(input)?;
                let pick = take_u32(input)? as usize;
                let flags = take_u8(input)?;
                items.push(MenuItem::Entry {
                    label,
                    pick,
                    enabled: flags & 1 != 0,
                    checked: flags & 2 != 0,
                });
            }
            1 => items.push(MenuItem::Separator),
            2 => {
                let label = take_string(input)?;
                let sub = decode_menu_items(input, depth + 1)?;
                items.push(MenuItem::Sub { label, items: sub });
            }
            _ => return Err("invalid menu item kind".into()),
        }
    }
    Ok(items)
}
