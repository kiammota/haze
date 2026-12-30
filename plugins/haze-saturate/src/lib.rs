// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Haze's stereo saturation effect.

pub mod dsp;
mod params;
#[cfg(feature = "editor")]
mod editor;

use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use nih_plug::prelude::*;

use dsp::{LATENCY, Saturator};
use params::SaturationParams;

pub const CLAP_ID: &str = "org.haze.saturate";
const SCOPE_SIZE: usize = 1024;

/// Audio-thread writes are bounded and lock-free. The editor takes snapshots.
pub struct Scope {
    frames: [AtomicU64; SCOPE_SIZE],
    position: AtomicU64,
    rate: AtomicU32,
    readers: AtomicUsize,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            frames: std::array::from_fn(|_| AtomicU64::new(0)),
            position: AtomicU64::new(0),
            rate: AtomicU32::new(48000.0f32.to_bits()),
            readers: AtomicUsize::new(0),
        }
    }
}

impl Scope {
    fn active(&self) -> bool {
        self.readers.load(Ordering::Relaxed) != 0
    }
    #[cfg(feature = "editor")]
    fn rate(&self) -> f32 {
        f32::from_bits(self.rate.load(Ordering::Relaxed))
    }
    fn push(&self, input: f32, output: f32) {
        let n = self.position.load(Ordering::Relaxed);
        self.frames[n as usize % SCOPE_SIZE].store(
            (u64::from(input.to_bits()) << 32) | u64::from(output.to_bits()),
            Ordering::Relaxed,
        );
        self.position.store(n.wrapping_add(1), Ordering::Release);
    }

    #[cfg(feature = "editor")]
    fn snapshot(&self) -> [[f32; SCOPE_SIZE]; 2] {
        let end = self.position.load(Ordering::Acquire);
        let mut out = [[0.0; SCOPE_SIZE]; 2];
        let [left, right] = &mut out;
        for (i, (left, right)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let distance = (SCOPE_SIZE - i) as u64;
            if end < distance {
                continue;
            }
            let frame = self.frames[(end - distance) as usize % SCOPE_SIZE].load(Ordering::Relaxed);
            *left = f32::from_bits((frame >> 32) as u32);
            *right = f32::from_bits(frame as u32);
        }
        out
    }
}

#[derive(Clone)]
pub struct SaturationState {
    params: Arc<SaturationParams>,
    scope: Arc<Scope>,
}

pub struct HazeSaturate {
    state: SaturationState,
    dsp: Saturator,
    rate: f64,
}

impl Default for HazeSaturate {
    fn default() -> Self {
        let state = SaturationState {
            params: Arc::default(),
            scope: Arc::default(),
        };
        let dsp = Saturator::new(48000.0, state.params.settings());
        #[cfg(all(feature = "linked", feature = "editor"))]
        plugkit::inline::register(|| {
            let state = state.clone();
            plugkit::inline::EditorFactory(Arc::new(move || {
                Box::new(editor::View::new(state.clone(), None))
            }))
        });
        Self {
            state,
            dsp,
            rate: 48000.0,
        }
    }
}

const fn layout(channels: u32) -> AudioIOLayout {
    AudioIOLayout {
        main_input_channels: NonZeroU32::new(channels),
        main_output_channels: NonZeroU32::new(channels),
        ..AudioIOLayout::const_default()
    }
}

impl Plugin for HazeSaturate {
    const NAME: &str = "HazeSaturate";
    const VENDOR: &str = "Haze";
    const URL: &str = "";
    const EMAIL: &str = "";
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[layout(2), layout(1)];

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.state.params.clone()
    }

    #[cfg(feature = "editor")]
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(editor::SaturateEditor::new(self.state.clone())))
    }

    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        config: &BufferConfig,
        ctx: &mut impl InitContext<Self>,
    ) -> bool {
        if !config.sample_rate.is_finite() || !(8000.0..=384000.0).contains(&config.sample_rate) {
            return false;
        }
        self.rate = f64::from(config.sample_rate);
        self.state
            .scope
            .rate
            .store(config.sample_rate.to_bits(), Ordering::Relaxed);
        self.reset();
        ctx.set_latency_samples(LATENCY as u32);
        true
    }

    fn reset(&mut self) {
        self.dsp = Saturator::new(self.rate, self.state.params.settings());
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        _: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        self.dsp.set(self.state.params.settings());
        let observe = self.state.scope.active();
        let out = buffer.as_slice();
        match out {
            [left, right] => {
                for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                    let input = [*l, *r];
                    let y = self.dsp.process_frame(input);
                    if observe {
                        let dry = self.dsp.aligned_input();
                        self.state
                            .scope
                            .push((dry[0] + dry[1]) * 0.5, (y[0] + y[1]) * 0.5);
                    }
                    [*l, *r] = y;
                }
            }
            [mono] => {
                for x in mono.iter_mut() {
                    let input = *x;
                    let y = self.dsp.process_frame([input, input])[0];
                    if observe {
                        self.state.scope.push(self.dsp.aligned_input()[0], y);
                    }
                    *x = y;
                }
            }
            _ => {}
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for HazeSaturate {
    const CLAP_ID: &str = CLAP_ID;
    const CLAP_DESCRIPTION: Option<&str> = Some("Oversampled stereo saturation and waveshaping");
    const CLAP_MANUAL_URL: Option<&str> = None;
    const CLAP_SUPPORT_URL: Option<&str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Distortion,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for HazeSaturate {
    const VST3_CLASS_ID: [u8; 16] = *b"HazeStudio_Sat01";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
}

#[cfg(not(feature = "linked"))]
nih_export_clap!(HazeSaturate);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(HazeSaturate);
#[cfg(feature = "linked")]
plugkit::linked_clap_entry!(HazeSaturate);
