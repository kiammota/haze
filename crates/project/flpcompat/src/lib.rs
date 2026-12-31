// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! FLP project file support.
//!
//! External FLP interpretation uses OpenFLP. The native codec retains Haze project compatibility.
//! Requirement: read → write must reproduce the input byte-for-byte; unknown events are
//! preserved verbatim.
//!
//! - [`FlpFile::parse`] / [`FlpFile::to_bytes`]: the lossless container layer.
//! - [`check_alignment`]: the stream-alignment checks every test over real files should run,
//!   because a wrong event size can still round-trip byte-identically.

// spec: flp/container.md

mod check;
mod compatibility;
mod container;
mod error;
mod event;
pub mod lemon;
pub mod openflp_adapter;
pub mod patcher;
pub mod project;
pub mod wrapper;

pub use check::{AlignmentIssue, TEXT_RUN_MIN, check_alignment};
pub use container::{Chunk, ChunkBody, FlpFile, Header, Tag};
pub use error::{ReadError, WriteError};
pub use event::{Event, EventReader, Kind, SIZE_EXCEPTIONS, Value, kind_of, range_kind};

#[cfg(test)]
mod tests;
