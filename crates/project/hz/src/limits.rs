// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

#[derive(Clone, Copy, Debug)]
pub struct HzLimits {
    pub max_entries: usize,
    pub max_file_bytes: u64,
    pub max_project_chunk_bytes: u64,
    pub max_chunk_bytes: u64,
    pub max_asset_bytes: u64,
    pub max_metadata_json_bytes: u64,
    pub max_meta_total_bytes: u64,
    pub max_total_uncompressed_bytes: u64,
    pub max_string_bytes: usize,
    pub max_plugin_states: usize,
    pub max_assets: usize,
    pub max_decompression_ratio: u64,
}

pub const LIMITS: HzLimits = HzLimits {
    max_entries: 100_000,
    max_file_bytes: 2 * 1024 * 1024 * 1024,
    max_project_chunk_bytes: 256 * 1024 * 1024,
    max_chunk_bytes: 512 * 1024 * 1024,
    max_asset_bytes: 4 * 1024 * 1024 * 1024,
    max_metadata_json_bytes: 1024 * 1024,
    max_meta_total_bytes: 16 * 1024 * 1024,
    max_total_uncompressed_bytes: 2 * 1024 * 1024 * 1024,
    max_string_bytes: 16 * 1024,
    max_plugin_states: 4096,
    max_assets: 4096,
    max_decompression_ratio: 200,
};
