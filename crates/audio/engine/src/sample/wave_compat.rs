// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! A seekable, read-only view of PCM WAVs with surplus empty format bytes.
//!
//! Some encoders write an 18-byte WAVEFORMATEX with `cbSize = 0` plus
//! additional zero padding. Symphonia accepts only 16, 18 or 40 bytes for
//! PCM format chunks. Present a canonical 16-byte chunk to the decoder while
//! leaving the original file, its samples and all other chunks untouched.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use symphonia::core::io::MediaSource;

const MAX_PREFIX: u64 = 1024 * 1024;
const MAX_FORMAT: u32 = 4096;

struct Header {
    prefix: Vec<u8>,
    tail_start: u64,
    length: u64,
}

/// Open a decoder source. Ordinary files retain their original byte layout.
pub(super) fn source(mut file: File, length: u64) -> io::Result<Box<dyn MediaSource>> {
    let header = compatible_header(&mut file, length);
    file.rewind()?;
    Ok(match header {
        Some(header) => Box::new(WaveView {
            file,
            header,
            position: 0,
        }),
        None => Box::new(file),
    })
}

fn compatible_header(file: &mut File, length: u64) -> Option<Header> {
    let mut riff = [0; 12];
    file.rewind().ok()?;
    file.read_exact(&mut riff).ok()?;
    if &riff[..4] != b"RIFF" || &riff[8..] != b"WAVE" {
        return None;
    }
    let riff_size = u32::from_le_bytes(riff[4..8].try_into().ok()?);
    let riff_end = u64::from(riff_size).checked_add(8)?;
    if riff_end > length {
        return None;
    }
    let mut offset = 12u64;
    while offset.checked_add(8)? <= riff_end.min(MAX_PREFIX) {
        file.seek(SeekFrom::Start(offset)).ok()?;
        let mut chunk = [0; 8];
        file.read_exact(&mut chunk).ok()?;
        let size = u32::from_le_bytes(chunk[4..].try_into().ok()?);
        let end = offset.checked_add(8 + u64::from(size) + u64::from(size & 1))?;
        if end > riff_end {
            return None;
        }
        if &chunk[..4] == b"data" {
            return None;
        }
        if &chunk[..4] == b"fmt " {
            // These sizes already work in Symphonia, and 40 bytes can carry
            // real WAVEFORMATEXTENSIBLE information. Only remove empty padding.
            if !(19..=MAX_FORMAT).contains(&size) || size == 40 {
                return None;
            }
            let mut format = vec![0; size as usize];
            file.read_exact(&mut format).ok()?;
            let tag = u16::from_le_bytes(format[..2].try_into().ok()?);
            if !matches!(tag, 1 | 3) || format[16..].iter().any(|&byte| byte != 0) {
                return None;
            }
            let prefix_len = offset.checked_add(8 + 16)?;
            if prefix_len > MAX_PREFIX {
                return None;
            }
            let removed = end.checked_sub(prefix_len)?;
            let canonical_riff_size =
                u32::try_from(u64::from(riff_size).checked_sub(removed)?).ok()?;
            let mut prefix = vec![0; usize::try_from(prefix_len).ok()?];
            file.rewind().ok()?;
            file.read_exact(&mut prefix).ok()?;
            prefix[4..8].copy_from_slice(&canonical_riff_size.to_le_bytes());
            let size_offset = usize::try_from(offset.checked_add(4)?).ok()?;
            prefix[size_offset..size_offset + 4].copy_from_slice(&16u32.to_le_bytes());
            return Some(Header {
                prefix,
                tail_start: end,
                length: length.checked_sub(removed)?,
            });
        }
        offset = end;
    }
    None
}

struct WaveView {
    file: File,
    header: Header,
    position: u64,
}

impl Read for WaveView {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.position >= self.header.length || buf.is_empty() {
            return Ok(0);
        }
        let prefix_len = self.header.prefix.len() as u64;
        let count = if self.position < prefix_len {
            let start = self.position as usize;
            let count = buf.len().min(self.header.prefix.len() - start);
            buf[..count].copy_from_slice(&self.header.prefix[start..start + count]);
            count
        } else {
            let offset = self.header.tail_start + (self.position - prefix_len);
            self.file.seek(SeekFrom::Start(offset))?;
            let count = usize::try_from(self.header.length - self.position)
                .unwrap_or(usize::MAX)
                .min(buf.len());
            self.file.read(&mut buf[..count])?
        };
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for WaveView {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let position = match from {
            SeekFrom::Start(pos) => i128::from(pos),
            SeekFrom::Current(delta) => i128::from(self.position) + i128::from(delta),
            SeekFrom::End(delta) => i128::from(self.header.length) + i128::from(delta),
        };
        self.position = u64::try_from(position).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidInput, "invalid WAV view position")
        })?;
        Ok(self.position)
    }
}

impl MediaSource for WaveView {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.header.length)
    }
}

#[cfg(test)]
mod tests;
