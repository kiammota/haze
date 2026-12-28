// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

pub fn read_u16_le(bytes: &[u8], offset: usize) -> Option<u16> {
    let value = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes([value[0], value[1]]))
}

pub fn read_u32_le(bytes: &[u8], offset: usize) -> Option<u32> {
    let value = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes(value.try_into().ok()?))
}

pub fn read_u64_le(bytes: &[u8], offset: usize) -> Option<u64> {
    let value = bytes.get(offset..offset.checked_add(8)?)?;
    Some(u64::from_le_bytes(value.try_into().ok()?))
}

pub fn read_f32_le(bytes: &[u8], offset: usize) -> Option<f32> {
    let value = read_u32_le(bytes, offset)?;
    let result = f32::from_bits(value);
    result.is_finite().then_some(result)
}

pub fn read_f64_le(bytes: &[u8], offset: usize) -> Option<f64> {
    let value = read_u64_le(bytes, offset)?;
    let result = f64::from_bits(value);
    result.is_finite().then_some(result)
}
