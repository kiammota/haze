// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Factory sounds. Values are in each parameter's native units.

pub struct Preset {
    pub name: &'static str,
    pub values: &'static [(&'static str, f32)],
}

pub const FACTORY: &[Preset] = &[
    Preset { name: "Init", values: &[] },
    Preset {
        name: "Deep Bass",
        values: &[
            ("position", 0.68),
            ("sub", 0.65),
            ("filter-mode", 1.0),
            ("cutoff", 620.0),
            ("resonance", 1.3),
            ("voice-mode", 1.0),
            ("glide", 0.055),
            ("attack", 0.004),
            ("decay", 0.24),
            ("sustain", 0.58),
            ("release", 0.12),
            ("level", 0.16),
        ],
    },
    Preset {
        name: "Glass Pluck",
        values: &[
            ("position", 0.16),
            ("mod-mode", 1.0),
            ("mod-ratio", 2.0),
            ("mod-depth", 0.19),
            ("attack", 0.002),
            ("decay", 0.22),
            ("sustain", 0.08),
            ("release", 0.18),
            ("fx_delay-mix", 0.26),
            ("fx_delay-time", 0.375),
            ("fx_delay-feedback", 0.38),
            ("fx_delay-mode", 1.0),
            ("oversampling", 1.0),
        ],
    },
    Preset {
        name: "Drifting Pad",
        values: &[
            ("position", 0.42),
            ("voices", 4.0),
            ("detune", 17.0),
            ("spread", 0.9),
            ("attack", 0.8),
            ("decay", 1.2),
            ("sustain", 0.82),
            ("release", 1.5),
            ("filter-mode", 1.0),
            ("cutoff", 4100.0),
            ("resonance", 0.8),
            ("level", 0.12),
            ("fx_chorus-mix", 0.38),
            ("fx_chorus-rate", 0.38),
            ("fx_chorus-depth", 0.72),
            ("lfo1_wave", 0.0),
            ("lfo1_rate", 0.3),
            ("route1_source", 1.0),
            ("route1_target", 1.0),
            ("route1_amount", 0.24),
        ],
    },
    Preset {
        name: "Bright Lead",
        values: &[
            ("position", 0.91),
            ("voices", 3.0),
            ("detune", 9.0),
            ("spread", 0.65),
            ("filter-mode", 1.0),
            ("cutoff", 5800.0),
            ("resonance", 1.1),
            ("voice-mode", 2.0),
            ("glide", 0.085),
            ("attack", 0.008),
            ("release", 0.18),
            ("level", 0.12),
            ("fx_delay-mix", 0.18),
            ("fx_delay-time", 0.25),
            ("fx_delay-feedback", 0.3),
            ("oversampling", 1.0),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use nih_plug::prelude::Params;
    use std::collections::HashSet;

    #[test]
    fn factory_values_reference_real_unique_parameters() {
        let params = crate::params::WaveParams::default();
        let ids: HashSet<_> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
        for preset in FACTORY {
            let mut seen = HashSet::new();
            for &(id, value) in preset.values {
                assert!(ids.contains(id), "{}: unknown parameter {id}", preset.name);
                assert!(seen.insert(id), "{}: duplicate parameter {id}", preset.name);
                assert!(value.is_finite());
            }
        }
    }
}
