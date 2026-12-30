// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HzError {
    Io(String),
    InvalidContainer(String),
    UnsupportedVersion(u32),
    UnsupportedCodec(String),
    UnsafeEntryName(String),
    LimitExceeded(String),
    ChecksumMismatch(String),
    SizeMismatch(String),
    MissingChunk(String),
    Malformed(String),
}

impl fmt::Display for HzError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) => write!(formatter, "{message}"),
            Self::InvalidContainer(message) => write!(formatter, "invalid HZ container: {message}"),
            Self::UnsupportedVersion(version) => {
                write!(formatter, "unsupported HZ format version {version}")
            }
            Self::UnsupportedCodec(codec) => write!(formatter, "unsupported HZ codec {codec}"),
            Self::UnsafeEntryName(name) => write!(formatter, "unsafe HZ entry name: {name}"),
            Self::LimitExceeded(message) => write!(formatter, "HZ limit exceeded: {message}"),
            Self::ChecksumMismatch(message) => write!(formatter, "HZ checksum mismatch: {message}"),
            Self::SizeMismatch(message) => write!(formatter, "HZ size mismatch: {message}"),
            Self::MissingChunk(name) => write!(formatter, "missing HZ chunk {name}"),
            Self::Malformed(message) => write!(formatter, "malformed HZ data: {message}"),
        }
    }
}

impl std::error::Error for HzError {}
