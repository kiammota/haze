// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Hazeum, a polyphonic wavetable instrument with an allocation-free voice renderer.
#![allow(semicolon_in_expressions_from_non_local_macros)]

#[cfg(feature = "editor")]
pub mod editor;
#[cfg(feature = "editor")]
mod import;
pub mod filter;
pub mod effects;
pub mod matrix;
pub mod modulation;
pub mod oversample;
pub mod params;
pub mod presets;
#[cfg(feature = "editor")]
mod scope;
pub mod synth;
pub mod table;

use std::num::NonZeroU32;
use std::sync::Arc;

use dsp::wavetable::Wavetable;
use nih_plug::prelude::*;

use params::WaveParams;
use oversample::{Renderer, LATENCY};
use synth::Note;

pub const CLAP_ID: &str = "org.haze.hazeum";

/// Shared, instance-specific state for the native and hosted editors.
#[derive(Clone)]
pub struct HazeumState {
    pub params: Arc<WaveParams>,
    #[cfg(feature = "editor")]
    pub(crate) scope: Arc<scope::Scope>,
}

impl HazeumState {
    pub fn new(params: Arc<WaveParams>) -> Self {
        Self {
            params,
            #[cfg(feature = "editor")]
            scope: Arc::default(),
        }
    }
}

pub struct Hazeum {
    params: Arc<WaveParams>,
    table: Arc<Wavetable>,
    retired: Option<Arc<Wavetable>>,
    synth: Renderer,
    effects: effects::Effects,
    #[cfg(feature = "editor")]
    scope: Arc<scope::Scope>,
    rate: f64,
}

impl Default for Hazeum {
    fn default() -> Self {
        let params: Arc<WaveParams> = Arc::default();
        let synth = Renderer::new(params.oversampling());
        let effects = effects::Effects::new(48000.0, params.effects());
        #[cfg(feature = "editor")]
        let scope = Arc::default();
        let plugin = Self {
            table: params.table.snapshot(),
            params,
            retired: None,
            synth,
            effects,
            #[cfg(feature = "editor")]
            scope,
            rate: 48000.0,
        };
        #[cfg(all(feature = "linked", feature = "editor"))]
        plugkit::inline::register(|| {
            let state = HazeumState { params: plugin.params.clone(), scope: plugin.scope.clone() };
            plugkit::inline::EditorFactory(Arc::new(move || Box::new(editor::View::new(state.clone(), None))))
        });
        plugin
    }
}

fn end(ctx: &mut impl ProcessContext<Hazeum>, timing: u32, note: Note) {
    ctx.send_event(NoteEvent::VoiceTerminated { timing, channel: note.channel, note: note.key, voice_id: note.id });
}

impl Plugin for Hazeum {
    const NAME: &'static str = "Hazeum";
    const VENDOR: &'static str = "Haze";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    #[cfg(feature = "editor")]
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(editor::HazeumEditor::new(HazeumState {
            params: self.params.clone(),
            scope: self.scope.clone(),
        })))
    }

    fn initialize(&mut self, _: &AudioIOLayout, config: &BufferConfig, ctx: &mut impl InitContext<Self>) -> bool {
        if !config.sample_rate.is_finite() || !(8000.0..=384000.0).contains(&config.sample_rate) {
            return false;
        }
        self.rate = f64::from(config.sample_rate);
        self.params.rate.store(config.sample_rate.to_bits(), std::sync::atomic::Ordering::Relaxed);
        self.synth.reset(self.params.oversampling());
        self.effects = effects::Effects::new(self.rate, self.params.effects());
        ctx.set_latency_samples(LATENCY as u32);
        true
    }

    fn reset(&mut self) {
        self.synth.reset(self.params.oversampling());
        self.effects.reset(self.params.effects());
        #[cfg(feature = "editor")]
        self.scope.reset();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        ctx: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        self.params.table.take(&mut self.table, &mut self.retired);
        let len = buffer.samples();
        let out = buffer.as_slice();
        for ch in out.iter_mut() {
            ch.fill(0.0);
        }
        let [left, right] = out else { return ProcessStatus::Normal };
        let settings = self.params.settings();
        self.synth.set_factor(self.params.oversampling());
        self.synth.set_mode(settings.voice_mode, |note| end(ctx, 0, note));
        let mut at = 0;
        while let Some(event) = ctx.next_event() {
            let t = (event.timing() as usize).min(len);
            if t > at {
                self.synth.render(&self.table, settings, self.rate, &mut left[at..t], &mut right[at..t], |note| {
                    end(ctx, t.saturating_sub(1) as u32, note)
                });
                at = t;
            }
            match event {
                NoteEvent::NoteOn { channel, note, voice_id, velocity, .. } => {
                    self.synth.note_on(Note { channel, key: note, id: voice_id }, velocity, settings, |note| {
                        end(ctx, t as u32, note)
                    });
                }
                NoteEvent::NoteOff { channel, note, voice_id, .. } => {
                    self.synth.note_off(Note { channel, key: note, id: voice_id }, false, settings, |note| {
                        end(ctx, t as u32, note)
                    });
                }
                NoteEvent::Choke { channel, note, voice_id, .. } => {
                    self.synth.note_off(Note { channel, key: note, id: voice_id }, true, settings, |note| {
                        end(ctx, t as u32, note)
                    });
                }
                NoteEvent::MidiPitchBend { value, .. } => self.synth.bend(f64::from(value * 2.0 - 1.0) * 2.0),
                NoteEvent::MidiCC { channel, cc: 120 | 123, .. } => {
                    self.synth.all_off(channel, false, settings, |note| end(ctx, t as u32, note))
                }
                _ => {}
            }
        }
        if at < len {
            self.synth.render(&self.table, settings, self.rate, &mut left[at..], &mut right[at..], |note| {
                end(ctx, len.saturating_sub(1) as u32, note)
            });
        }
        self.effects.set(self.params.effects());
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            [*l, *r] = self.effects.process([*l, *r]);
        }
        #[cfg(feature = "editor")]
        if self.scope.active() {
            self.scope.write(left, right);
        }
        if self.synth.active() || self.effects.active() { ProcessStatus::KeepAlive } else { ProcessStatus::Normal }
    }
}

impl ClapPlugin for Hazeum {
    const CLAP_ID: &'static str = CLAP_ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Polyphonic band-limited wavetable synthesizer");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] =
        &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Stereo];
}

impl Vst3Plugin for Hazeum {
    const VST3_CLASS_ID: [u8; 16] = *b"HazeStudio_Hzum!";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

#[cfg(not(feature = "linked"))]
nih_export_clap!(Hazeum);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(Hazeum);
#[cfg(feature = "linked")]
plugkit::linked_clap_entry!(Hazeum);
