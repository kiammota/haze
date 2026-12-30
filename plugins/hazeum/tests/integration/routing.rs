// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use hazeum::filter::{
    FilterBank, FilterSettings, Mode, PreparedBank, Routing, Settings, SourceRoute, Topology,
};
use hazeum::matrix::{
    Adsr, BeatDivision, FilterId, FilterParam, LfoPoints, LfoRate, LfoShape, Matrix, MixParam,
    OscId, OscParam, Point, Polarity, Route, Settings as MatrixSettings, SharedParam, Source,
    SourceFrame, Target,
};

#[test]
fn all_modulation_slots_reach_their_own_destination() {
    let targets = [
        Target::Osc(OscId::A, OscParam::Position),
        Target::Osc(OscId::B, OscParam::Position),
        Target::Osc(OscId::C, OscParam::Position),
        Target::Filter(FilterId::A, FilterParam::Cutoff),
        Target::Filter(FilterId::B, FilterParam::Cutoff),
        Target::Shared(SharedParam::ModDepth),
        Target::Mix(MixParam::SubLevel),
        Target::Mix(MixParam::NoiseLevel),
        Target::Osc(OscId::A, OscParam::Pitch),
        Target::Osc(OscId::B, OscParam::Pitch),
        Target::Osc(OscId::C, OscParam::Pitch),
        Target::Osc(OscId::A, OscParam::Pan),
        Target::Osc(OscId::B, OscParam::Pan),
        Target::Osc(OscId::C, OscParam::Pan),
        Target::Shared(SharedParam::Warp1),
        Target::Shared(SharedParam::Warp2),
    ];
    let mut settings = MatrixSettings::default();
    for (slot, target) in settings.routes.iter_mut().zip(targets) {
        *slot = Route {
            source: Source::Macro1,
            target,
            amount: 0.5,
            polarity: Polarity::Native,
        };
    }
    settings.macros[0] = 0.8;
    let mut matrix = Matrix::default();
    let values = (0..100)
        .map(|_| {
            matrix
                .advance(&settings, SourceFrame::default(), 48000.0, 64)
                .after
        })
        .last()
        .unwrap();
    for value in [
        values.osc[0].position,
        values.osc[1].position,
        values.osc[2].position,
        values.filters[0].cutoff,
        values.filters[1].cutoff,
        values.shared.mod_depth,
        values.mix.sub_level,
        values.mix.noise_level,
        values.osc[0].pitch,
        values.osc[1].pitch,
        values.osc[2].pitch,
        values.osc[0].pan,
        values.osc[1].pan,
        values.osc[2].pan,
        values.shared.warp1,
        values.shared.warp2,
    ] {
        assert!((value - 0.4).abs() < 1e-5, "unrouted destination: {value}");
    }
}

#[test]
fn source_polarity_and_envelopes_are_independent() {
    let mut settings = MatrixSettings::default();
    settings.routes[0] = Route {
        source: Source::Env2,
        target: Target::Osc(OscId::A, OscParam::Position),
        amount: 0.5,
        polarity: Polarity::Native,
    };
    settings.routes[1] = Route {
        source: Source::Env3,
        target: Target::Osc(OscId::B, OscParam::Position),
        amount: 0.5,
        polarity: Polarity::Bipolar,
    };
    settings.routes[2] = Route {
        source: Source::Wheel,
        target: Target::Osc(OscId::C, OscParam::Position),
        amount: 0.5,
        polarity: Polarity::Native,
    };
    let source = SourceFrame {
        envelopes: [0.1, 0.8, 0.25],
        wheel: 0.4,
        ..Default::default()
    };
    let mut matrix = Matrix::default();
    let values = (0..100)
        .map(|_| matrix.advance(&settings, source, 48000.0, 64).after)
        .last()
        .unwrap();
    assert!((values.osc[0].position - 0.4).abs() < 1e-5);
    assert!((values.osc[1].position + 0.25).abs() < 1e-5);
    assert!((values.osc[2].position - 0.2).abs() < 1e-5);
}

#[test]
fn tempo_sync_and_custom_curves_are_bounded() {
    let rate = LfoRate::Sync(BeatDivision::Eighth);
    assert_eq!(rate.hz(60.0), 2.0);
    assert_eq!(rate.hz(120.0), 4.0);
    assert_eq!(rate.hz(f64::NAN), 4.0);
    let mut points = LfoPoints::default();
    assert!(points.validate().is_ok());
    let shape = LfoShape::Points(points);
    assert!((shape.sample(0.25) - 1.0).abs() < 1e-6);
    assert!((shape.sample(0.75) + 1.0).abs() < 1e-6);
    points.points[1] = Point {
        x: 0.0,
        y: 0.5,
        curve: 0.0,
    };
    assert!(points.validate().is_err());
    points.points[1].x = f32::NAN;
    assert!(points.validate().is_err());
}

#[test]
fn filter_routing_preserves_direct_sources_and_serial_parallel_differ() {
    let mut settings = Settings {
        filters: [
            FilterSettings {
                mode: Mode::LowPass,
                cutoff: 300.0,
                resonance: 0.707,
            },
            FilterSettings {
                mode: Mode::HighPass,
                cutoff: 2500.0,
                resonance: 0.707,
            },
        ],
        routing: Routing {
            topology: Topology::Serial,
            sources: [SourceRoute::Both; 5],
        },
    };
    let mut serial = FilterBank::default();
    serial.set(PreparedBank::new(settings, 48000.0));
    settings.routing.topology = Topology::Parallel;
    let mut parallel = FilterBank::default();
    parallel.set(PreparedBank::new(settings, 48000.0));
    settings.routing.sources = [SourceRoute::Direct; 5];
    let mut direct = FilterBank::default();
    direct.set(PreparedBank::new(settings, 48000.0));
    let mut energy = [0.0_f64; 2];
    for i in 0..4800 {
        let x = (std::f64::consts::TAU * 440.0 * i as f64 / 48000.0).sin() as f32;
        let input = [[x, -x], [0.0; 2], [0.0; 2], [0.0; 2], [0.0; 2]];
        let a = serial.process(input);
        let b = parallel.process(input);
        let d = direct.process(input);
        assert_eq!(d, [x, -x]);
        if i >= 2400 {
            energy[0] += f64::from(a[0]).powi(2);
            energy[1] += f64::from(b[0]).powi(2);
        }
    }
    assert!(energy[0] < energy[1] * 0.05, "{energy:?}");
}

#[test]
fn envelope_defaults_are_finite() {
    let env = Adsr::default();
    assert!(
        env.attack.is_finite()
            && env.decay.is_finite()
            && env.sustain.is_finite()
            && env.release.is_finite()
    );
}
