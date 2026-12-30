// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! HazeQ2 is an independent, multiband stereo parametric equalizer.

pub mod params;
mod phase;
#[cfg(feature = "editor")]
mod editor;
#[cfg(feature = "editor")]
mod scope;

use std::num::NonZeroU32;
use std::sync::Arc;

use dsp::parametric::DynamicEq;
use dsp::parametric::MAX_BANDS;
use dsp::spectral::Spectral;
use nih_plug::prelude::*;

use params::Q2Params;

pub const CLAP_ID: &str = "org.haze.q2";
const SPECTRAL_SIZE: usize = 1024;

#[cfg(feature = "editor")]
#[derive(Clone)]
pub struct Q2State {
    pub params: Arc<Q2Params>,
    pub scope: Arc<scope::Scope>,
}

pub struct HazeQ2 {
    params: Arc<Q2Params>,
    eq: Box<DynamicEq>,
    linear_dynamics: Box<DynamicEq>,
    linear_dynamics_active: bool,
    phase: phase::PhaseControl,
    reported_latency: u32,
    spectral: Spectral,
    spectral_active: bool,
    spectral_mix: f32,
    external: bool,
    dynamic_external: bool,
    rate: f64,
    output: f32,
    output_target: f32,
    output_step: f32,
    follow: f64,
    energy: [f64; 2],
    auto_gain: f64,
    #[cfg(feature = "editor")]
    scope: Arc<scope::Scope>,
}

impl Default for HazeQ2 {
    fn default() -> Self {
        let params = Arc::new(Q2Params::default());
        #[cfg(feature = "editor")]
        let scope = Arc::new(scope::Scope::default());
        #[cfg(all(feature = "linked", feature = "editor"))]
        plugkit::inline::register(|| {
            let state = Q2State {
                params: params.clone(),
                scope: scope.clone(),
            };
            plugkit::inline::EditorFactory(Arc::new(move || {
                Box::new(editor::View::new(state.clone(), None))
            }))
        });
        let mut result = Self {
            params,
            eq: Box::new(DynamicEq::new(48000.0)),
            linear_dynamics: Box::new(DynamicEq::new(48000.0)),
            linear_dynamics_active: false,
            phase: phase::PhaseControl::default(),
            reported_latency: SPECTRAL_SIZE as u32,
            spectral: Spectral::new(48000.0, SPECTRAL_SIZE),
            spectral_active: false,
            spectral_mix: 0.0,
            external: false,
            dynamic_external: false,
            rate: 48000.0,
            output: 1.0,
            output_target: 1.0,
            output_step: 1.0 - (-1.0_f64 / 480.0).exp() as f32,
            follow: 1.0 - (-1.0_f64 / 24000.0).exp(),
            energy: [0.0; 2],
            auto_gain: 1.0,
            #[cfg(feature = "editor")]
            scope,
        };
        result.reset();
        result
    }
}

impl HazeQ2 {
    fn apply(&mut self) {
        let bands = std::array::from_fn(|i| self.params.band(i));
        let solo = bands.iter().any(|b| b.enabled && b.solo);
        self.linear_dynamics_active = false;
        for (i, &band) in bands.iter().enumerate() {
            let dynamics = self.params.dynamics(i);
            self.eq.set_band(i, band, dynamics);
            // Linear FIRs contain the static response. Apply the varying
            // contribution separately, with the same detector and routing.
            let dynamic_band = dsp::parametric::Band {
                enabled: band.enabled
                    && dynamics.enabled
                    && band.shape.supports_dynamics()
                    && (!solo || band.solo),
                solo: false,
                gain_db: 0.0,
                ..band
            };
            self.linear_dynamics_active |= dynamic_band.enabled;
            self.linear_dynamics.set_band(i, dynamic_band, dynamics);
        }
        self.phase.update(bands, self.params.linear_phase());
        self.output_target = 10.0_f32.powf(self.params.output_db() / 20.0);
        let (settings, external) = self.params.spectral_settings();
        self.spectral.set(settings);
        self.spectral_active = settings.enabled;
        self.external = external;
        self.dynamic_external = self.params.dynamic_sidechain();
    }

    fn frame(&mut self, input: [f32; 2], sidechain: Option<[f32; 2]>, auto: bool) -> [f32; 2] {
        let eq = self.eq.process(
            input,
            if self.dynamic_external {
                sidechain
            } else {
                None
            },
        );
        let linear_input = if self.linear_dynamics_active && self.phase.has_phase() {
            self.linear_dynamics.process(
                input,
                if self.dynamic_external {
                    sidechain
                } else {
                    None
                },
            )
        } else {
            input
        };
        let eq = self.phase.frame(eq, linear_input);
        let sidechain = if self.external { sidechain } else { None };
        let target = if self.spectral_active { 1.0 } else { 0.0 };
        self.spectral_mix += (target - self.spectral_mix).clamp(-1.0 / 128.0, 1.0 / 128.0);
        let wet = if self.spectral_active || self.spectral_mix > 0.0 {
            let dry = self.spectral.delayed_input();
            let processed = self.spectral.process(eq, sidechain);
            std::array::from_fn(|ch| dry[ch] + self.spectral_mix * (processed[ch] - dry[ch]))
        } else {
            self.spectral.capture(eq, sidechain)
        };
        if auto {
            // A slow RMS follower matches programme level without following transients.
            let k = self.follow;
            for (energy, frame) in self.energy.iter_mut().zip([input, wet]) {
                let power = (f64::from(frame[0]).powi(2) + f64::from(frame[1]).powi(2)) * 0.5;
                *energy += k * (power - *energy);
            }
            let target = if self.energy[0] > 1e-9 && self.energy[1] > 1e-9 {
                (self.energy[0] / self.energy[1])
                    .sqrt()
                    .clamp(0.2511886432, 3.981071706)
            } else {
                1.0
            };
            self.auto_gain += k * (target - self.auto_gain);
        } else {
            self.energy = [0.0; 2];
            self.auto_gain = 1.0;
        }
        self.output += self.output_step * (self.output_target - self.output);
        let gain = self.output * self.auto_gain as f32;
        [wet[0] * gain, wet[1] * gain]
    }
}

const SIDECHAIN_PORTS: &[NonZeroU32] = &[NonZeroU32::new(2).unwrap()];

const fn layout(channels: u32, sidechain: bool) -> AudioIOLayout {
    AudioIOLayout {
        main_input_channels: NonZeroU32::new(channels),
        main_output_channels: NonZeroU32::new(channels),
        aux_input_ports: if sidechain { SIDECHAIN_PORTS } else { &[] },
        ..AudioIOLayout::const_default()
    }
}

impl Plugin for HazeQ2 {
    const NAME: &str = "HazeQ2";
    const VENDOR: &str = "Haze";
    const URL: &str = "";
    const EMAIL: &str = "";
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        layout(2, true),
        layout(2, false),
        layout(1, true),
        layout(1, false),
    ];
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    #[cfg(feature = "editor")]
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(editor::Q2Editor::new(Q2State {
            params: self.params.clone(),
            scope: self.scope.clone(),
        })))
    }

    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        if !config.sample_rate.is_finite() || !(8000.0..=384000.0).contains(&config.sample_rate) {
            return false;
        }
        self.rate = f64::from(config.sample_rate);
        self.spectral = Spectral::new(config.sample_rate, SPECTRAL_SIZE);
        let bands: [dsp::parametric::Band; MAX_BANDS] =
            std::array::from_fn(|i| self.params.band(i));
        self.phase
            .initialize(self.rate, bands, self.params.linear_phase());
        #[cfg(feature = "editor")]
        self.scope.rate.store(
            config.sample_rate.to_bits(),
            std::sync::atomic::Ordering::Relaxed,
        );
        self.output_step = (1.0 - (-1.0 / (self.rate * 0.01)).exp()) as f32;
        self.follow = 1.0 - (-1.0 / (self.rate * 0.5)).exp();
        self.reset();
        // Keep PDC constant across spectral bypass changes. Host latency
        // notifications may be asynchronous during playback.
        self.reported_latency = (self.spectral.latency() + self.phase.latency()) as u32;
        context.set_latency_samples(self.reported_latency);
        true
    }

    fn reset(&mut self) {
        *self.eq = DynamicEq::new(self.rate);
        *self.linear_dynamics = DynamicEq::new(self.rate);
        self.apply();
        self.eq.snap();
        self.linear_dynamics.snap();
        self.phase.reset();
        self.spectral.reset();
        self.spectral_mix = if self.spectral_active { 1.0 } else { 0.0 };
        self.output = self.output_target;
        self.energy = [0.0; 2];
        self.auto_gain = 1.0;
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        self.apply();
        let auto = self.params.auto_gain();
        let side = if self.external || self.dynamic_external {
            aux.inputs.first_mut().map(|buffer| buffer.as_slice())
        } else {
            None
        };
        let side_frame = |i: usize| -> Option<[f32; 2]> {
            match side.as_deref()? {
                [l, r] => Some([*l.get(i)?, *r.get(i)?]),
                [m] => {
                    let x = *m.get(i)?;
                    Some([x, x])
                }
                _ => None,
            }
        };
        #[cfg(feature = "editor")]
        let observe = self.scope.active();
        match buffer.as_slice() {
            [left, right] => {
                for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                    let input = [*l, *r];
                    [*l, *r] = self.frame(input, side_frame(i), auto);
                    #[cfg(feature = "editor")]
                    if observe {
                        self.scope.push(input, [*l, *r]);
                    }
                }
            }
            [mono] => {
                for (i, x) in mono.iter_mut().enumerate() {
                    let input = *x;
                    let output = self.frame([input, input], side_frame(i), auto);
                    *x = output[0];
                    #[cfg(feature = "editor")]
                    if observe {
                        self.scope.push([input, input], output);
                    }
                }
            }
            _ => {}
        }
        #[cfg(feature = "editor")]
        if observe {
            self.scope
                .phase
                .store(self.phase.status(), std::sync::atomic::Ordering::Relaxed);
            for i in 0..dsp::parametric::MAX_BANDS {
                self.scope.set_activity(i, self.eq.activity(i) as f32);
            }
        }
        let latency = (self.spectral.latency() + self.phase.latency()) as u32;
        if latency != self.reported_latency {
            self.reported_latency = latency;
            context.set_latency_samples(latency);
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for HazeQ2 {
    const CLAP_ID: &str = CLAP_ID;
    const CLAP_DESCRIPTION: Option<&str> = Some("Advanced stereo parametric equalizer");
    const CLAP_MANUAL_URL: Option<&str> = None;
    const CLAP_SUPPORT_URL: Option<&str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Equalizer,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for HazeQ2 {
    const VST3_CLASS_ID: [u8; 16] = *b"HazeStudio_Q2_01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
}

#[cfg(not(feature = "linked"))]
nih_export_clap!(HazeQ2);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(HazeQ2);
#[cfg(feature = "linked")]
plugkit::linked_clap_entry!(HazeQ2);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    struct TestContext {
        latencies: std::sync::Mutex<Vec<u32>>,
    }

    impl ProcessContext<HazeQ2> for TestContext {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Clap
        }
        fn execute_background(&self, _: ()) {}
        fn execute_gui(&self, _: ()) {}
        fn transport(&self) -> &Transport {
            panic!("transport is unused")
        }
        fn next_event(&mut self) -> Option<PluginNoteEvent<HazeQ2>> {
            None
        }
        fn send_event(&mut self, _: PluginNoteEvent<HazeQ2>) {}
        fn set_latency_samples(&self, samples: u32) {
            self.latencies.lock().unwrap().push(samples);
        }
        fn set_current_voice_capacity(&self, _: u32) {}
    }

    #[cfg(feature = "editor")]
    #[test]
    fn host_receives_latency_changes_only_after_phase_is_ready() {
        use std::time::{Duration, Instant};
        let mut plugin = HazeQ2::default();
        let mut context = TestContext {
            latencies: Default::default(),
        };
        let mut previous = 0.0_f32;
        let mut largest_step = 0.0_f32;
        let mut samples = 0;
        let mut process_block = |plugin: &mut HazeQ2, context: &mut TestContext| {
            let (mut left, mut right) = ([0.1; 512], [0.1; 512]);
            let mut buffer = Buffer::default();
            // SAFETY: both channel slices remain live until process returns.
            unsafe {
                buffer.set_slices(512, |out| {
                    out.push(&mut left);
                    out.push(&mut right);
                });
            }
            let mut aux = AuxiliaryBuffers {
                inputs: &mut [],
                outputs: &mut [],
            };
            plugin.process(&mut buffer, &mut aux, context);
            drop(buffer);
            for &sample in &left {
                if samples >= 2048 {
                    largest_step = largest_step.max((sample - previous).abs());
                }
                previous = sample;
                samples += 1;
            }
        };
        for _ in 0..4 {
            process_block(&mut plugin, &mut context);
        }
        plugin
            .params
            .live
            .set(plugin.params.linear_phase.as_ptr(), 1.0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !plugin.phase.has_phase() {
            assert!(Instant::now() < deadline, "FIR worker did not complete");
            process_block(&mut plugin, &mut context);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(context.latencies.lock().unwrap().is_empty());
        for _ in 0..300 {
            process_block(&mut plugin, &mut context);
        }
        let expected = (dsp::parametric::LinearPhase::latency_at(48000.0) + SPECTRAL_SIZE) as u32;
        assert_eq!(*context.latencies.lock().unwrap(), vec![expected]);
        plugin
            .params
            .live
            .set(plugin.params.linear_phase.as_ptr(), 0.0);
        for _ in 0..4 {
            process_block(&mut plugin, &mut context);
        }
        assert_eq!(
            *context.latencies.lock().unwrap(),
            vec![expected, SPECTRAL_SIZE as u32]
        );
        plugin
            .params
            .live
            .set(plugin.params.linear_phase.as_ptr(), 1.0);
        for _ in 0..8 {
            process_block(&mut plugin, &mut context);
        }
        assert_eq!(
            *context.latencies.lock().unwrap(),
            vec![expected, SPECTRAL_SIZE as u32, expected]
        );
        assert!(largest_step < 0.005, "transition step {largest_step}");
    }

    #[test]
    fn host_ids_are_unique_and_bands_are_independent() {
        let mut plugin = HazeQ2::default();
        let map = plugin.params.param_map();
        let ids: HashSet<_> = map.iter().map(|(id, _, _)| id).collect();
        assert_eq!(ids.len(), 24 * (8 + 6) + 4 + params::SPECTRAL_IDS.len());
        let hashes: HashSet<_> = ids
            .iter()
            .map(|id| {
                id.bytes()
                    .fold(0_u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)))
                    & 0x7fff_ffff
            })
            .collect();
        assert_eq!(hashes.len(), ids.len());
        assert!(
            plugin
                .frame([0.2, -0.3], None, false)
                .iter()
                .all(|x| x.is_finite())
        );
    }

    #[test]
    fn automatic_gain_matches_sustained_programme_level() {
        use dsp::parametric::{Band, Shape};
        let mut plugin = HazeQ2::default();
        plugin.eq.set_band(
            0,
            Band {
                shape: Shape::LowShelf,
                frequency: 2000.0,
                gain_db: 12.0,
                enabled: true,
                ..Band::default()
            },
            Default::default(),
        );
        plugin.eq.snap();
        let (mut input, mut output) = (0.0_f64, 0.0_f64);
        for i in 0..240_000 {
            let x = (std::f64::consts::TAU * 100.0 * i as f64 / 48000.0).sin() as f32 * 0.1;
            let y = plugin.frame([x, x], None, true)[0];
            if i >= 216_000 {
                input += f64::from(x).powi(2);
                output += f64::from(y).powi(2);
            }
        }
        let db = 10.0 * (output / input).log10();
        assert!(db.abs() < 0.1, "residual gain {db} dB");
    }

    #[cfg(feature = "editor")]
    #[test]
    fn spectral_sidechain_parameters_reach_the_audio_path() {
        let mut plugin = HazeQ2::default();
        let p = &plugin.params;
        p.live.set(p.spectral.enabled.as_ptr(), 1.0);
        p.live.set(p.spectral.sidechain.as_ptr(), 1.0);
        plugin.apply();
        assert!(plugin.spectral_active && plugin.external);
        let mut power = 0.0_f64;
        for i in 0..48_000 {
            let phase = std::f64::consts::TAU * 1500.0 * i as f64 / 48000.0;
            let x = phase.sin() as f32 * 0.05;
            let side = phase.sin() as f32 * 0.9;
            let y = plugin.frame([x, x], Some([side, side]), false)[0];
            if i >= 36_000 {
                power += f64::from(y).powi(2);
            }
        }
        let expected = 12_000.0 * 0.05_f64.powi(2) * 0.5;
        assert!(10.0 * (power / expected).log10() < -6.0);
    }

    #[cfg(feature = "editor")]
    #[test]
    fn band_dynamics_and_sidechain_reach_the_audio_path() {
        let mut plugin = HazeQ2::default();
        let p = &plugin.params;
        let b = &p.bands[0];
        p.live.set(b.enabled.as_ptr(), 1.0);
        p.live
            .set(b.frequency.as_ptr(), b.frequency.preview_normalized(1000.0));
        p.live.set(b.q.as_ptr(), b.q.preview_normalized(2.0));
        p.live.set(b.dynamic_enabled.as_ptr(), 1.0);
        p.live.set(
            b.dynamic_threshold.as_ptr(),
            b.dynamic_threshold.preview_normalized(-30.0),
        );
        p.live.set(p.dynamic_sidechain.as_ptr(), 1.0);
        plugin.apply();
        let mut wet = 0.0_f64;
        let mut dry = 0.0_f64;
        for i in 0..48_000 {
            let phase = std::f64::consts::TAU * 1000.0 * i as f64 / 48000.0;
            let x = phase.sin() as f32 * 0.05;
            let side = phase.sin() as f32 * 0.9;
            let y = plugin.frame([x, x], Some([side, side]), false)[0];
            if i >= 36_000 {
                wet += f64::from(y).powi(2);
                dry += f64::from(x).powi(2);
            }
        }
        assert!(10.0 * (wet / dry).log10() < -10.0);
    }

    #[cfg(feature = "editor")]
    #[test]
    fn linear_phase_reports_and_renders_the_full_delay() {
        let mut plugin = HazeQ2::default();
        plugin
            .params
            .live
            .set(plugin.params.linear_phase.as_ptr(), 1.0);
        let bands = std::array::from_fn(|i| plugin.params.band(i));
        plugin.phase.initialize(48000.0, bands, true);
        plugin.reset();
        let latency = plugin.phase.latency() + plugin.spectral.latency();
        assert!(latency > SPECTRAL_SIZE);
        for i in 0..latency + 2048 {
            let input = if i == 0 { [0.5, -0.25] } else { [0.0; 2] };
            let output = plugin.frame(input, None, false);
            let expected = if i == latency { [0.5, -0.25] } else { [0.0; 2] };
            for ch in 0..2 {
                assert!((output[ch] - expected[ch]).abs() < 2e-6, "{i}: {output:?}");
            }
        }
    }

    #[cfg(feature = "editor")]
    #[test]
    fn linear_phase_preserves_the_band_response() {
        let mut plugin = HazeQ2::default();
        let p = &plugin.params;
        let b = &p.bands[0];
        p.live.set(b.enabled.as_ptr(), 1.0);
        p.live
            .set(b.frequency.as_ptr(), b.frequency.preview_normalized(1000.0));
        p.live.set(b.gain.as_ptr(), b.gain.preview_normalized(12.0));
        p.live.set(b.q.as_ptr(), b.q.preview_normalized(1.0));
        p.live.set(p.linear_phase.as_ptr(), 1.0);
        let bands = std::array::from_fn(|i| p.band(i));
        plugin.phase.initialize(48000.0, bands, true);
        plugin.reset();
        let (mut input, mut output) = (0.0_f64, 0.0_f64);
        for i in 0..200000 {
            let x = (std::f64::consts::TAU * 1000.0 * i as f64 / 48000.0).sin() as f32 * 0.1;
            let y = plugin.frame([x, x], None, false)[0];
            if i >= 150000 {
                input += f64::from(x).powi(2);
                output += f64::from(y).powi(2);
            }
        }
        let db = 10.0 * (output / input).log10();
        assert!((db - 12.0).abs() < 0.2, "{db} dB");
    }

    #[cfg(feature = "editor")]
    #[test]
    fn linear_phase_retains_band_dynamics() {
        let mut plugin = HazeQ2::default();
        let p = &plugin.params;
        let b = &p.bands[0];
        p.live.set(b.enabled.as_ptr(), 1.0);
        p.live
            .set(b.frequency.as_ptr(), b.frequency.preview_normalized(1000.0));
        p.live.set(b.dynamic_enabled.as_ptr(), 1.0);
        p.live.set(
            b.dynamic_threshold.as_ptr(),
            b.dynamic_threshold.preview_normalized(-30.0),
        );
        p.live.set(p.linear_phase.as_ptr(), 1.0);
        let bands = std::array::from_fn(|i| p.band(i));
        plugin.phase.initialize(48000.0, bands, true);
        plugin.reset();
        let (mut input, mut output) = (0.0_f64, 0.0_f64);
        for i in 0..200000 {
            let x = (std::f64::consts::TAU * 1000.0 * i as f64 / 48000.0).sin() as f32 * 0.5;
            let y = plugin.frame([x, x], None, false)[0];
            if i >= 150000 {
                input += f64::from(x).powi(2);
                output += f64::from(y).powi(2);
            }
        }
        let db = 10.0 * (output / input).log10();
        assert!((db + 12.0).abs() < 0.5, "{db} dB");
    }

    #[cfg(feature = "editor")]
    #[test]
    fn linear_phase_does_not_apply_unsupported_dynamic_shapes_twice() {
        use dsp::parametric::Shape;
        let mut plugin = HazeQ2::default();
        let p = &plugin.params;
        let b = &p.bands[0];
        p.live.set(b.enabled.as_ptr(), 1.0);
        p.live
            .set(b.frequency.as_ptr(), b.frequency.preview_normalized(1000.0));
        p.live.set(b.shape.as_ptr(), b.shape.preview_normalized(3));
        p.live.set(p.linear_phase.as_ptr(), 1.0);
        assert_eq!(p.band(0).shape, Shape::LowCut);
        let bands = std::array::from_fn(|i| p.band(i));
        plugin.phase.initialize(48000.0, bands, true);
        plugin.reset();
        let latency = plugin.phase.latency() + SPECTRAL_SIZE;
        let render = |plugin: &mut HazeQ2| -> Vec<[f32; 2]> {
            (0..latency + 4096)
                .map(|i| {
                    let x = (std::f32::consts::TAU * 700.0 * i as f32 / 48000.0).sin() * 0.2;
                    plugin.frame([x, -x], None, false)
                })
                .collect()
        };
        let baseline = render(&mut plugin);
        plugin
            .params
            .live
            .set(plugin.params.bands[0].dynamic_enabled.as_ptr(), 1.0);
        plugin.reset();
        assert!(!plugin.linear_dynamics_active);
        let enabled = render(&mut plugin);
        assert!(baseline[latency..].iter().any(|v| v[0].abs() > 0.01));
        for (a, b) in baseline.iter().zip(enabled) {
            assert!(
                (a[0] - b[0]).abs() < 2e-6 && (a[1] - b[1]).abs() < 2e-6,
                "{a:?} vs {b:?}"
            );
        }
        for shape in [4, 5, 6] {
            plugin.params.live.set(
                plugin.params.bands[0].shape.as_ptr(),
                plugin.params.bands[0].shape.preview_normalized(shape),
            );
            plugin.apply();
            assert!(!plugin.linear_dynamics_active, "shape {shape}");
        }
    }

    #[cfg(feature = "editor")]
    #[test]
    fn spectral_bypass_keeps_the_reported_timeline_on_both_transitions() {
        let mut plugin = HazeQ2::default();
        plugin
            .params
            .live
            .set(plugin.params.spectral.range.as_ptr(), 0.0);
        let mut input = Vec::new();
        for i in 0_usize..16_000 {
            if matches!(i, 3001 | 8007 | 9999 | 13005) {
                let enabled = if matches!(i, 3001 | 9999) { 1.0 } else { 0.0 };
                plugin
                    .params
                    .live
                    .set(plugin.params.spectral.enabled.as_ptr(), enabled);
                plugin.apply();
            }
            let x = [
                (i as f32 * 0.117).sin() * 0.4,
                (i as f32 * 0.071).cos() * 0.3,
            ];
            input.push(x);
            let output = plugin.frame(x, None, false);
            let expected = i.checked_sub(SPECTRAL_SIZE).map_or([0.0; 2], |j| input[j]);
            for ch in 0..2 {
                assert!(
                    (output[ch] - expected[ch]).abs() < 3e-5,
                    "{i}: {output:?} vs {expected:?}"
                );
            }
        }
    }

    #[cfg(feature = "editor")]
    #[test]
    fn spectral_bypass_fades_a_compressed_signal_without_a_step() {
        let mut plugin = HazeQ2::default();
        plugin
            .params
            .live
            .set(plugin.params.spectral.enabled.as_ptr(), 1.0);
        plugin.reset();
        let mut previous = 0.0_f32;
        let mut largest_step = 0.0_f32;
        for i in 0..50_000 {
            if i == 48_028 {
                plugin
                    .params
                    .live
                    .set(plugin.params.spectral.enabled.as_ptr(), 0.0);
                plugin.apply();
            }
            let x = (std::f64::consts::TAU * 1000.0 * i as f64 / 48000.0).sin() as f32 * 0.5;
            let y = plugin.frame([x, x], None, false)[0];
            if (48_028..48_400).contains(&i) {
                largest_step = largest_step.max((y - previous).abs());
            }
            previous = y;
        }
        // The natural maximum slope of this sine is about 0.065 per sample.
        assert!(largest_step < 0.09, "transition step {largest_step}");
    }
}
