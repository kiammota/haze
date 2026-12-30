// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Hazeum, a polyphonic wavetable instrument with an allocation-free voice renderer.

#[cfg(feature = "editor")]
pub mod editor;
#[cfg(feature = "editor")]
mod import;
pub mod filter;
pub mod effects;
pub mod hzum;
pub mod library;
pub mod matrix;
pub mod modulation;
pub mod oversample;
pub mod params;
pub mod presets;
pub mod sequencer;
#[cfg(feature = "editor")]
mod preview;
pub mod shapes;
pub mod sources;
#[cfg(feature = "editor")]
mod scope;
pub mod synth;
pub mod table;

use std::num::NonZeroU32;
use std::sync::Arc;

use nih_plug::prelude::*;

use params::WaveParams;
use oversample::{Renderer, LATENCY};
use shapes::ShapeBank;
use synth::{Note, RenderContext};
use table::TableSnapshot;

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
    table: Arc<TableSnapshot>,
    retired: Option<Arc<TableSnapshot>>,
    shapes: ShapeBank,
    sources: Arc<sources::SourceSnapshot>,
    retired_sources: Option<Arc<sources::SourceSnapshot>>,
    synth: Renderer,
    sequence: sequencer::Sequencer,
    transport: sequencer::TransportState,
    effects: effects::Effects,
    // Separate direct output from the effects input. Sized during initialization.
    direct: [Vec<f32>; 2],
    #[cfg(feature = "editor")]
    preview: preview::PreviewRenderer,
    #[cfg(feature = "editor")]
    scope: Arc<scope::Scope>,
    #[cfg(feature = "editor")]
    host_held: [u16; 128],
    rate: f64,
}

impl Default for Hazeum {
    fn default() -> Self {
        let params: Arc<WaveParams> = Arc::default();
        let factor = params.oversampling();
        let synth = Renderer::new(factor);
        let effects = effects::Effects::new(48000.0, params.effects());
        #[cfg(feature = "editor")]
        let scope = Arc::default();
        let plugin = Self {
            table: params.table.snapshot_bank(),
            shapes: params.shapes.snapshot(),
            sources: params.sources.snapshot(),
            retired_sources: None,
            params,
            retired: None,
            synth,
            sequence: sequencer::Sequencer::default(),
            transport: sequencer::TransportState::default(),
            effects,
            direct: [Vec::new(), Vec::new()],
            #[cfg(feature = "editor")]
            preview: preview::PreviewRenderer::new(factor),
            #[cfg(feature = "editor")]
            scope,
            #[cfg(feature = "editor")]
            host_held: [0; 128],
            rate: 48000.0,
        };
        #[cfg(all(feature = "linked", feature = "editor"))]
        plugkit::inline::register(|| {
            let state = HazeumState {
                params: plugin.params.clone(),
                scope: plugin.scope.clone(),
            };
            plugkit::inline::EditorFactory(Arc::new(move || {
                Box::new(editor::View::new(state.clone(), None))
            }))
        });
        plugin
    }
}

/// Apply effects only to the filtered bus, then sum the latency-aligned direct bus.
fn process_effect_buses(
    effects: &mut effects::Effects,
    output: (&mut [f32], &mut [f32]),
    direct: (&mut [f32], &mut [f32]),
) {
    let (left, right) = output;
    let (direct_left, direct_right) = direct;
    for (((l, r), dl), dr) in left
        .iter_mut()
        .zip(right)
        .zip(direct_left)
        .zip(direct_right)
    {
        let [wet_l, wet_r] = effects.process([*l, *r]);
        *l = wet_l + *dl;
        *r = wet_r + *dr;
    }
}

fn end(ctx: &mut impl ProcessContext<Hazeum>, timing: u32, note: Note) {
    ctx.send_event(NoteEvent::VoiceTerminated {
        timing,
        channel: note.channel,
        note: note.key,
        voice_id: note.id,
    });
}

/// Free-running LFOs need the renderer's clock to advance between notes.
/// Unrouted, muted, and note-retriggered LFOs do not require host callbacks
/// while the instrument is silent.
fn needs_free_lfo_clock(settings: &matrix::Settings) -> bool {
    use matrix::{Retrigger, Source, Target};

    settings.routes.iter().any(|route| {
        let index = match route.source {
            Source::Lfo1 => 0,
            Source::Lfo2 => 1,
            Source::Lfo3 => 2,
            Source::Lfo4 => 3,
            _ => return false,
        };
        let lfo = &settings.lfos[index];
        route.target != Target::Off
            && route.amount.is_finite()
            && route.amount != 0.0
            && lfo.retrigger == Retrigger::Free
            // Matrix::advance uses the default depth for non-finite values.
            && (!lfo.depth.is_finite() || lfo.depth > 0.0)
    })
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

    fn filter_state(state: &mut PluginState) {
        params::WaveParams::migrate_legacy_state(state);
    }

    #[cfg(feature = "editor")]
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(editor::HazeumEditor::new(HazeumState {
            params: self.params.clone(),
            scope: self.scope.clone(),
        })))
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
        // A host can restore state while an editor still has unconfirmed edits.
        #[cfg(feature = "editor")]
        self.params.live.clear();
        self.rate = f64::from(config.sample_rate);
        self.direct = std::array::from_fn(|_| vec![0.0; config.max_buffer_size as usize]);
        self.params.rate.store(
            config.sample_rate.to_bits(),
            std::sync::atomic::Ordering::Relaxed,
        );
        self.synth.reset(self.params.oversampling());
        self.sequence.reset();
        self.transport = sequencer::TransportState::default();
        #[cfg(feature = "editor")]
        {
            self.preview.reset(self.params.oversampling());
            self.host_held.fill(0);
            self.params.active_notes.clear();
        }
        self.effects = effects::Effects::new(self.rate, self.params.effects());
        ctx.set_latency_samples(LATENCY as u32);
        true
    }

    fn reset(&mut self) {
        self.synth.reset(self.params.oversampling());
        self.sequence.reset();
        self.transport = sequencer::TransportState::default();
        #[cfg(feature = "editor")]
        {
            self.preview.reset(self.params.oversampling());
            self.host_held.fill(0);
            self.params.active_notes.clear();
        }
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
        self.params
            .table
            .take_bank(&mut self.table, &mut self.retired);
        self.params.shapes.take(&mut self.shapes);
        self.params
            .sources
            .take(&mut self.sources, &mut self.retired_sources);
        let len = buffer.samples();
        let out = buffer.as_slice();
        for ch in out.iter_mut() {
            ch.fill(0.0);
        }
        let [left, right] = out else {
            return ProcessStatus::Normal;
        };
        let [direct_left, direct_right] = &mut self.direct;
        // Hosts must honor BufferConfig::max_buffer_size. Do not allocate in the callback.
        if len > direct_left.len() || len > direct_right.len() {
            return ProcessStatus::Normal;
        }
        let direct_left = &mut direct_left[..len];
        let direct_right = &mut direct_right[..len];
        direct_left.fill(0.0);
        direct_right.fill(0.0);
        let settings = self.params.settings_with_shapes(&self.shapes);
        let tables = self.table.refs();
        let spectra = self.table.spectra();
        let transport = ctx.transport();
        let playing = transport.playing;
        let tempo_bpm = transport
            .tempo
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(120.0);
        let render = RenderContext {
            tables: [
                tables[settings.osc_a.table],
                tables[settings.osc_b.table],
                tables[settings.osc_c.table],
            ],
            spectra: [
                Some(spectra[settings.osc_a.table]),
                Some(spectra[settings.osc_b.table]),
                Some(spectra[settings.osc_c.table]),
            ],
            sources: Some(&self.sources),
            settings: &settings,
            rate: self.rate,
            noise_scale: 1.0,
            tempo_bpm,
        };
        self.synth.set_factor(self.params.oversampling());
        self.synth
            .set_mode(settings.voice_mode, |note| end(ctx, 0, note));
        let sequence = self.params.sequence_settings();
        self.sequence.set_mode(sequence.mode, |action| {
            sequencer::dispatch(&mut self.synth, &settings, action, |note| end(ctx, 0, note));
        });
        if self.transport.stopped(playing) {
            // Some hosts stop the transport without sending note-offs. Handle
            // the edge before processing this block's live MIDI events.
            #[cfg(feature = "editor")]
            self.host_held.fill(0);
            self.sequence.stop(|action| {
                sequencer::dispatch(&mut self.synth, &settings, action, |note| end(ctx, 0, note));
            });
        }
        let mut at = 0;
        while let Some(event) = ctx.next_event() {
            let t = (event.timing() as usize).min(len);
            if t > at {
                self.sequence.render_routed(
                    &mut self.synth,
                    render,
                    &sequence,
                    (&mut left[at..t], &mut right[at..t]),
                    (&mut direct_left[at..t], &mut direct_right[at..t]),
                    |offset, note| end(ctx, (at + offset) as u32, note),
                );
                at = t;
            }
            let mut apply = |action| {
                sequencer::dispatch(&mut self.synth, &settings, action, |note| {
                    end(ctx, t as u32, note)
                });
            };
            match event {
                NoteEvent::NoteOn {
                    channel,
                    note,
                    voice_id,
                    velocity,
                    ..
                } => {
                    #[cfg(feature = "editor")]
                    {
                        let slot = &mut self.host_held[usize::from(note & 127)];
                        if velocity > 0.0 {
                            *slot = slot.saturating_add(1);
                        } else {
                            *slot = slot.saturating_sub(1);
                        }
                    }
                    self.sequence.note_on(
                        Note {
                            channel,
                            key: note,
                            id: voice_id,
                        },
                        velocity,
                        &mut apply,
                    );
                }
                NoteEvent::NoteOff {
                    channel,
                    note,
                    voice_id,
                    ..
                } => {
                    #[cfg(feature = "editor")]
                    {
                        let slot = &mut self.host_held[usize::from(note & 127)];
                        *slot = slot.saturating_sub(1);
                    }
                    self.sequence.note_off(
                        Note {
                            channel,
                            key: note,
                            id: voice_id,
                        },
                        false,
                        &mut apply,
                    );
                }
                NoteEvent::Choke {
                    channel,
                    note,
                    voice_id,
                    ..
                } => {
                    #[cfg(feature = "editor")]
                    {
                        let slot = &mut self.host_held[usize::from(note & 127)];
                        *slot = slot.saturating_sub(1);
                    }
                    self.sequence.note_off(
                        Note {
                            channel,
                            key: note,
                            id: voice_id,
                        },
                        true,
                        &mut apply,
                    );
                }
                NoteEvent::MidiPitchBend { channel, value, .. } => {
                    self.synth.bend(channel, f64::from(value * 2.0 - 1.0) * 2.0)
                }
                NoteEvent::MidiCC {
                    channel,
                    cc: 1,
                    value,
                    ..
                } => self.synth.wheel(channel, value),
                NoteEvent::MidiCC {
                    channel,
                    cc: 64,
                    value,
                    ..
                } => self.synth.sustain(channel, value >= 0.5),
                NoteEvent::MidiChannelPressure {
                    channel, pressure, ..
                } => self.synth.aftertouch(channel, pressure),
                NoteEvent::PolyPressure {
                    channel,
                    note,
                    pressure,
                    ..
                } => self.synth.poly_aftertouch(channel, note, pressure),
                NoteEvent::MidiCC {
                    channel,
                    cc: cc @ (120 | 123),
                    ..
                } => {
                    #[cfg(feature = "editor")]
                    self.host_held.fill(0);
                    self.synth.sustain(channel, false);
                    self.sequence.all_off(channel, cc == 120, &mut |action| {
                        sequencer::dispatch(&mut self.synth, &settings, action, |note| {
                            end(ctx, t as u32, note)
                        });
                    });
                }
                _ => {}
            }
        }
        if at < len {
            self.sequence.render_routed(
                &mut self.synth,
                render,
                &sequence,
                (&mut left[at..], &mut right[at..]),
                (&mut direct_left[at..], &mut direct_right[at..]),
                |offset, note| end(ctx, (at + offset) as u32, note),
            );
        }
        #[cfg(feature = "editor")]
        self.preview.mix(
            &self.params.preview,
            self.params.oversampling(),
            render,
            &sequence,
            (left, right),
            (direct_left, direct_right),
        );
        self.effects.set(self.params.effects());
        process_effect_buses(
            &mut self.effects,
            (left, right),
            (direct_left, direct_right),
        );
        #[cfg(feature = "editor")]
        {
            let mut mask = 0u128;
            for (key, &count) in self.host_held.iter().enumerate() {
                if count > 0 {
                    mask |= 1u128 << key;
                }
            }
            self.params.active_notes.store(mask);
            if self.scope.active() {
                self.scope.write(left, right);
            }
        }
        #[cfg(feature = "editor")]
        let preview_active = self.preview.active();
        #[cfg(not(feature = "editor"))]
        let preview_active = false;
        if self.synth.active()
            || self.sequence.running()
            || preview_active
            || self.effects.active()
            || needs_free_lfo_clock(&settings.matrix)
        {
            ProcessStatus::KeepAlive
        } else {
            ProcessStatus::Normal
        }
    }
}

impl ClapPlugin for Hazeum {
    const CLAP_ID: &'static str = CLAP_ID;
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Polyphonic band-limited wavetable synthesizer");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for Hazeum {
    const VST3_CLASS_ID: [u8; 16] = *b"HazeStudio_Hzum!";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

#[cfg(not(feature = "linked"))]
nih_export_clap!(Hazeum);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(Hazeum);
#[cfg(feature = "linked")]
plugkit::linked_clap_entry!(Hazeum);

#[cfg(test)]
#[path = "../tests/integration/liveness.rs"]
mod liveness_tests;

#[cfg(test)]
mod routing_tests;
