// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Validates HZ's ZIP structure without reading sample payloads into memory.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use unicode_normalization::UnicodeNormalization;

use crate::{MAX_ENTRIES, MAX_FILE_BYTES, safe_name};

fn read_at(file: &mut File, offset: u64, bytes: &mut [u8]) -> Result<(), String> {
    file.seek(SeekFrom::Start(offset))
        .and_then(|_| file.read_exact(bytes))
        .map_err(|error| error.to_string())
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().expect("fixed ZIP header"))
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("fixed ZIP header"))
}

#[cfg(test)]
pub(crate) fn validate_zip_layout(target: &Path) -> Result<(), String> {
    validate_zip_layout_cancelled(target, &|| false)
}

pub(crate) fn validate_zip_layout_cancelled(
    target: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    crate::check_open_cancelled(cancelled)?;
    let mut file = File::open(target).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    if size > MAX_FILE_BYTES {
        return Err("HZ file exceeds the safe size limit".into());
    }
    if size < 22 {
        return Err("HZ container is too short".into());
    }

    // The ZIP end record has a 22-byte header and at most 65535 bytes of comment.
    let tail_size = size.min(22 + u64::from(u16::MAX)) as usize;
    let tail_offset = size - tail_size as u64;
    let mut tail = vec![0; tail_size];
    read_at(&mut file, tail_offset, &mut tail)?;
    let end = (0..=tail.len() - 22)
        .rev()
        .find(|&at| {
            &tail[at..at + 4] == b"PK\x05\x06"
                && at + 22 + usize::from(u16_at(&tail, at + 20)) == tail.len()
        })
        .ok_or_else(|| "HZ container has no ZIP end record".to_string())?;
    if u16_at(&tail, end + 4) != 0
        || u16_at(&tail, end + 6) != 0
        || u16_at(&tail, end + 8) != u16_at(&tail, end + 10)
    {
        return Err("HZ container spans multiple ZIP disks".into());
    }
    let count = usize::from(u16_at(&tail, end + 10));
    if count > MAX_ENTRIES {
        return Err("HZ container contains too many ZIP entries".into());
    }
    let central_size = u64::from(u32_at(&tail, end + 12));
    let central_offset = u64::from(u32_at(&tail, end + 16));
    let central_end = central_offset + central_size;
    if central_end > tail_offset + end as u64 {
        return Err("HZ ZIP central directory is outside the file".into());
    }

    let mut pos = central_offset;
    let mut ranges = Vec::with_capacity(count);
    let mut names = BTreeSet::new();
    for _ in 0..count {
        crate::check_open_cancelled(cancelled)?;
        if pos + 46 > central_end {
            return Err("HZ contains a truncated ZIP central entry".into());
        }
        let mut central = [0; 46];
        read_at(&mut file, pos, &mut central)?;
        if &central[..4] != b"PK\x01\x02" {
            return Err("HZ contains a malformed ZIP central entry".into());
        }
        let method = u16_at(&central, 10);
        let crc = u32_at(&central, 16);
        let compressed = u64::from(u32_at(&central, 20));
        let uncompressed = u64::from(u32_at(&central, 24));
        let name_len = usize::from(u16_at(&central, 28));
        let extra_len = u64::from(u16_at(&central, 30));
        let comment_len = u64::from(u16_at(&central, 32));
        let local = u64::from(u32_at(&central, 42));
        let next = pos + 46 + name_len as u64 + extra_len + comment_len;
        if next > central_end || name_len > crate::limits::LIMITS.max_string_bytes {
            return Err("HZ ZIP central entry is outside the directory".into());
        }
        let mut name = vec![0; name_len];
        read_at(&mut file, pos + 46, &mut name)?;
        let name =
            String::from_utf8(name).map_err(|_| "HZ ZIP entry name is not UTF-8".to_string())?;
        if !safe_name(&name) {
            return Err(format!("unsafe HZ entry name: {name}"));
        }
        if !names.insert(name.nfc().collect::<String>().to_lowercase()) {
            return Err(format!("duplicate HZ entry name: {name}"));
        }
        if local + 30 > central_offset {
            return Err(format!("HZ local header missing for {name}"));
        }
        let mut header = [0; 30];
        read_at(&mut file, local, &mut header)?;
        if &header[..4] != b"PK\x03\x04" {
            return Err(format!("HZ local header missing for {name}"));
        }
        let local_name_len = usize::from(u16_at(&header, 26));
        let local_extra_len = u64::from(u16_at(&header, 28));
        let data_start = local + 30 + local_name_len as u64 + local_extra_len;
        if local_name_len != name_len || data_start > central_offset {
            return Err(format!("HZ local and central headers diverge for {name}"));
        }
        let mut local_name = vec![0; local_name_len];
        read_at(&mut file, local + 30, &mut local_name)?;
        if local_name != name.as_bytes() {
            return Err(format!("HZ local and central headers diverge for {name}"));
        }
        let local_crc = u32_at(&header, 14);
        let local_compressed = u64::from(u32_at(&header, 18));
        let local_uncompressed = u64::from(u32_at(&header, 22));
        if method != u16_at(&header, 8)
            || (local_crc != 0 && local_crc != crc)
            || (local_compressed != 0 && local_compressed != compressed)
            || (local_uncompressed != 0 && local_uncompressed != uncompressed)
        {
            return Err(format!("HZ local and central metadata diverge for {name}"));
        }
        let data_end = data_start + compressed;
        if data_end > central_offset {
            return Err(format!("HZ ZIP entry {name} overlaps metadata"));
        }
        ranges.push((local, data_end, name));
        pos = next;
    }
    ranges.sort_by_key(|range| range.0);
    for pair in ranges.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err(format!(
                "HZ ZIP entries overlap: {} and {}",
                pair[0].2, pair[1].2
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn archive() -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["project.hzm", "assets/tone.wav"] {
            writer
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"payload").unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn validates_headers_without_confusing_comment_signatures_for_end_records() {
        let path = std::env::temp_dir().join(format!("haze-zip-layout-{}.hz", std::process::id()));
        let mut bytes = archive();
        let end = bytes.len() - 22;
        bytes[end + 20..end + 22].copy_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(b"PK\x05\x06");
        std::fs::write(&path, &bytes).unwrap();
        validate_zip_layout(&path).unwrap();

        // A signature without its complete end record must produce an error without panicking.
        std::fs::write(&path, b"truncated archive PK\x05\x06").unwrap();
        assert!(validate_zip_layout(&path).is_err());
        bytes[0] = 0;
        std::fs::write(&path, bytes).unwrap();
        assert!(validate_zip_layout(&path).is_err());
        let _ = std::fs::remove_file(path);
    }
}
