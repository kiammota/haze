// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// Version label for synthetic import fixtures. It does not validate a real FL 2026.2 file.
pub const SUPPORTED_VERSION: &[u8] = b"26.2.0.0\0";

pub fn set_version(file: &mut flp::FlpFile, version: &[u8]) {
    let mut found = false;
    for chunk in &mut file.chunks {
        if let flp::ChunkBody::Events(events) = &mut chunk.body {
            for event in events.iter_mut().filter(|event| event.id == 199) {
                event.value = flp::Value::var(version.to_vec());
                found = true;
            }
        }
    }
    assert!(found, "synthetic FLP must contain a version event");
}
