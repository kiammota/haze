// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Data-driven factory preset library backed by 13 thematic `.hzum` MessagePack
//! banks (`plugins/hazeum/banks/*.hzum`). Metadata can be indexed lazily via
//! [`factory_bank_indices`] without decoding or materializing wavetable or
//! acoustic multisample resources at startup.

use std::sync::{Arc, OnceLock};

use crate::hzum::{self, BankIndex, Container};

mod tables;
pub use tables::TableShape;

pub const FACTORY_ID: &str = "5b57924e-f396-4da4-a5de-a54d27dc601a";
pub const INIT_PRESET_ID: &str = "b2f7ee56-8216-4a7d-9bf0-000000000001";

pub const CATEGORIES: &[&str] = &[
    "Utility",
    "OG Synths",
    "Bass & Sub",
    "Reese Bass",
    "808 Bass",
    "Leads",
    "Pads & Atmospheres",
    "Piano & Electric Piano",
    "Accordion & Organ",
    "Plucks",
    "Bells & Keys",
    "Strings",
    "FX",
];

/// Descriptor for a thematic `.hzum` factory bank distributed as binary data.
pub struct FactoryBankAsset {
    pub filename: &'static str,
    pub category: &'static str,
    pub bank_id: &'static str,
    pub bytes: &'static [u8],
}

pub const FACTORY_BANK_ASSETS: &[FactoryBankAsset] = &[
    FactoryBankAsset {
        filename: "00_utility.hzum",
        category: "Utility",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc601a",
        bytes: include_bytes!("../../banks/00_utility.hzum"),
    },
    FactoryBankAsset {
        filename: "01_og_synths.hzum",
        category: "OG Synths",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6001",
        bytes: include_bytes!("../../banks/01_og_synths.hzum"),
    },
    FactoryBankAsset {
        filename: "02_bass_sub.hzum",
        category: "Bass & Sub",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6002",
        bytes: include_bytes!("../../banks/02_bass_sub.hzum"),
    },
    FactoryBankAsset {
        filename: "03_reese_bass.hzum",
        category: "Reese Bass",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6003",
        bytes: include_bytes!("../../banks/03_reese_bass.hzum"),
    },
    FactoryBankAsset {
        filename: "04_808_bass.hzum",
        category: "808 Bass",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6004",
        bytes: include_bytes!("../../banks/04_808_bass.hzum"),
    },
    FactoryBankAsset {
        filename: "05_leads.hzum",
        category: "Leads",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6005",
        bytes: include_bytes!("../../banks/05_leads.hzum"),
    },
    FactoryBankAsset {
        filename: "06_pads_atmospheres.hzum",
        category: "Pads & Atmospheres",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6006",
        bytes: include_bytes!("../../banks/06_pads_atmospheres.hzum"),
    },
    FactoryBankAsset {
        filename: "07_piano_electric_piano.hzum",
        category: "Piano & Electric Piano",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6007",
        bytes: include_bytes!("../../banks/07_piano_electric_piano.hzum"),
    },
    FactoryBankAsset {
        filename: "08_accordion_organ.hzum",
        category: "Accordion & Organ",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6008",
        bytes: include_bytes!("../../banks/08_accordion_organ.hzum"),
    },
    FactoryBankAsset {
        filename: "09_plucks.hzum",
        category: "Plucks",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6009",
        bytes: include_bytes!("../../banks/09_plucks.hzum"),
    },
    FactoryBankAsset {
        filename: "10_bells_keys.hzum",
        category: "Bells & Keys",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6010",
        bytes: include_bytes!("../../banks/10_bells_keys.hzum"),
    },
    FactoryBankAsset {
        filename: "11_strings.hzum",
        category: "Strings",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6011",
        bytes: include_bytes!("../../banks/11_strings.hzum"),
    },
    FactoryBankAsset {
        filename: "12_fx.hzum",
        category: "FX",
        bank_id: "5b57924e-f396-4da4-a5de-a54d27dc6012",
        bytes: include_bytes!("../../banks/12_fx.hzum"),
    },
];

pub fn is_factory_bank_id(id: &str) -> bool {
    id == FACTORY_ID || FACTORY_BANK_ASSETS.iter().any(|asset| asset.bank_id == id)
}

/// Indexes metadata for all 13 thematic factory `.hzum` banks without decoding
/// preset payloads or materializing wavetable/multisample resources.
pub fn factory_bank_indices() -> Vec<BankIndex> {
    FACTORY_BANK_ASSETS
        .iter()
        .map(|asset| hzum::inspect_bank(asset.bytes).expect("bundled factory .hzum index is valid"))
        .collect()
}

/// Decodes and caches a single thematic `.hzum` bank on demand.
pub fn factory_bank_by_index(index: usize) -> Option<Arc<Container>> {
    static CACHE: OnceLock<Vec<OnceLock<Arc<Container>>>> = OnceLock::new();
    let slots = CACHE.get_or_init(|| {
        (0..FACTORY_BANK_ASSETS.len())
            .map(|_| OnceLock::new())
            .collect()
    });
    let slot = slots.get(index)?;
    let asset = &FACTORY_BANK_ASSETS[index];
    Some(
        slot.get_or_init(|| {
            let decoded = hzum::decode(asset.bytes).expect("bundled factory .hzum decodes cleanly");
            assert!(
                decoded.issues.is_empty(),
                "bundled {} had issues: {:?}",
                asset.filename,
                decoded.issues
            );
            Arc::new(
                decoded
                    .into_container()
                    .expect("bundled factory .hzum is a valid container"),
            )
        })
        .clone(),
    )
}

/// Returns all 13 thematic factory `.hzum` bank containers (lazily decoded and shared via `Arc`).
pub fn factory_banks() -> Vec<Arc<Container>> {
    (0..FACTORY_BANK_ASSETS.len())
        .filter_map(factory_bank_by_index)
        .collect()
}

/// Merged view of all 13 factory `.hzum` banks under [`FACTORY_ID`] for callers
/// expecting a single container (e.g. import preview tests and legacy callers).
pub fn factory_bank() -> Container {
    static MERGED: OnceLock<Container> = OnceLock::new();
    MERGED
        .get_or_init(|| {
            let mut merged = Container::new(
                FACTORY_ID.into(),
                hzum::ContainerMeta {
                    name: "Hazeum Factory".into(),
                    author: "Haze".into(),
                    description: "200 original Hazeum presets across 12 thematic .hzum banks"
                        .into(),
                    app_version: env!("CARGO_PKG_VERSION").into(),
                    ..Default::default()
                },
            );
            for (order, bank) in factory_banks().into_iter().enumerate() {
                for mut cat in bank.categories.clone() {
                    cat.order = order as u32;
                    if !merged
                        .categories
                        .iter()
                        .any(|existing| existing.id == cat.id)
                    {
                        merged.categories.push(cat);
                    }
                }
                for (hash, resource) in &bank.resources {
                    merged
                        .resources
                        .entry(hash.clone())
                        .or_insert_with(|| resource.clone());
                }
                for mut preset in bank.presets.clone() {
                    preset.origin.container_id = FACTORY_ID.into();
                    preset.content_hash =
                        preset.computed_hash().expect("valid merged factory preset");
                    merged.presets.push(preset);
                }
            }
            merged
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashSet};

    #[test]
    fn factory_hzum_banks_index_and_decode_200_musical_presets() {
        let indices = factory_bank_indices();
        assert_eq!(indices.len(), 13);
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for index in &indices {
            for preset in &index.presets {
                assert!(hzum::valid_id(&preset.id), "{}", preset.name);
                assert!(ids.insert(preset.id.clone()), "duplicate id {}", preset.id);
                assert!(
                    names.insert(preset.name.clone()),
                    "duplicate name {}",
                    preset.name
                );
                *counts.entry(preset.category.clone()).or_default() += 1;
            }
        }
        let expected = [
            ("Utility", 1),
            ("OG Synths", 40),
            ("Bass & Sub", 20),
            ("Reese Bass", 15),
            ("808 Bass", 15),
            ("Leads", 20),
            ("Pads & Atmospheres", 20),
            ("Piano & Electric Piano", 15),
            ("Accordion & Organ", 10),
            ("Plucks", 15),
            ("Bells & Keys", 15),
            ("Strings", 10),
            ("FX", 5),
        ];
        for (cat, count) in expected {
            assert_eq!(
                counts.get(cat).copied().unwrap_or(0),
                count,
                "category {cat}"
            );
        }
        assert_eq!(ids.len(), 201);
    }

    #[test]
    fn every_thematic_hzum_bank_roundtrips_canonically() {
        let params = crate::params::WaveParams::default();
        let registry = hzum::WaveRegistry::new(&params);
        for (i, asset) in FACTORY_BANK_ASSETS.iter().enumerate() {
            let bank = factory_bank_by_index(i).expect("bank decodes");
            let reencoded = hzum::encode(&bank).expect("bank reencodes");
            assert_eq!(
                reencoded, asset.bytes,
                "{} is not canonical",
                asset.filename
            );
            for preset in &bank.presets {
                hzum::validate_preset(preset, &bank.resources, &registry)
                    .unwrap_or_else(|e| panic!("{} ({}): {e}", preset.meta.name, asset.filename));
            }
        }
    }

    #[test]
    fn original_shapes_have_distinct_frames_and_finite_samples() {
        for &shape in TableShape::ALL_ORIGINAL {
            let table = shape.cached();
            let a = table.frame(0).unwrap();
            let b = table.frame(table.len() - 1).unwrap();
            assert!(a.iter().chain(b).all(|v| v.is_finite()));
            assert!(a.iter().any(|v| v.abs() > 0.5));
            assert!(
                a.iter().zip(b).any(|(a, b)| (a - b).abs() > 0.01),
                "{shape:?}"
            );
        }
    }
}
