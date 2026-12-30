// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use sha2::{Digest, Sha256};

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut digest = Sha256::new();
    digest.update(bytes);
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Hash a large chunk while allowing a save to be cancelled between reads.
pub fn sha256_hex_cancelled(bytes: &[u8], cancelled: &dyn Fn() -> bool) -> Result<String, String> {
    let mut digest = Sha256::new();
    for chunk in bytes.chunks(64 * 1024) {
        crate::check_cancelled(cancelled)?;
        digest.update(chunk);
    }
    crate::check_cancelled(cancelled)?;
    Ok(format!("{:x}", digest.finalize()))
}

/// Compute the ZIP CRC in bounded blocks while saving.
pub fn crc32_cancelled(bytes: &[u8], cancelled: &dyn Fn() -> bool) -> Result<u32, String> {
    let table = crc_table();
    let mut crc = 0xffff_ffffu32;
    for chunk in bytes.chunks(64 * 1024) {
        crate::check_cancelled(cancelled)?;
        for &byte in chunk {
            crc = table[((crc ^ u32::from(byte)) & 0xff) as usize] ^ (crc >> 8);
        }
    }
    Ok(!crc)
}

#[cfg(test)]
pub fn crc32(bytes: &[u8]) -> u32 {
    let table = crc_table();
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        crc = table[((crc ^ u32::from(byte)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for i in 0u32..256 {
        let mut crc = i;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb88320
            } else {
                crc >> 1
            };
        }
        table[i as usize] = crc;
    }
    table
}
