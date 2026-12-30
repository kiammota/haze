// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Haze's monophonic vocal pitch correction effect.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use nih_plug::prelude::*;

pub mod dsp;
#[cfg(feature = "editor")]
mod editor;
mod params;
pub use params::{MAX_RETUNE_MS, NOTE_IDS};
pub use dsp::note_mask;

use dsp::{Pitch, Tune};
use params::{GRAPH_HZ, TuneParams};

pub const CLAP_ID: &str = "org.lemonstudio.haze-tune";
const HISTORY: usize = 512;
const NO_POSITION: u32 = u32::MAX;

struct Scope {
    contour: [AtomicU64; HISTORY],
    position: AtomicU32,
    target: AtomicU32,
    confidence: AtomicU32,
    levels: AtomicU64,
    revision: AtomicU32,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            contour: std::array::from_fn(|_| AtomicU64::new(0)),
            position: AtomicU32::new(NO_POSITION),
            target: AtomicU32::new(0),
            confidence: AtomicU32::new(0),
            levels: AtomicU64::new(0),
            revision: AtomicU32::new(0),
        }
    }
}

impl Scope {
    fn reset(&self) {
        for point in &self.contour {
            point.store(0, Ordering::Relaxed);
        }
        self.position.store(NO_POSITION, Ordering::Relaxed);
        self.target.store(0, Ordering::Relaxed);
        self.confidence.store(0, Ordering::Relaxed);
        self.levels.store(0, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    fn push(&self, bin: u32, pitch: Pitch) {
        let pack = |note: f32| (note * 100.0).round().clamp(0.0, u16::MAX as f32) as u64;
        let data = (u64::from(bin + 1) << 32) | (pack(pitch.input) << 16) | pack(pitch.output);
        self.contour[bin as usize % HISTORY].store(data, Ordering::Relaxed);
        self.target.store(pitch.target.to_bits(), Ordering::Relaxed);
        self.confidence
            .store(pitch.confidence.to_bits(), Ordering::Relaxed);
        self.position.store(bin, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg(feature = "editor")]
    fn get(&self, bin: u32) -> Option<(f32, f32)> {
        let data = self.contour[bin as usize % HISTORY].load(Ordering::Relaxed);
        if data >> 32 != u64::from(bin) + 1 || data as u32 == 0 {
            return None;
        }
        Some((
            ((data >> 16) as u16) as f32 * 0.01,
            (data as u16) as f32 * 0.01,
        ))
    }
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    #[test]
    fn reset_clears_pitch_and_confidence() {
        let scope = Scope::default();
        scope.push(
            12,
            Pitch {
                input: 69.0,
                output: 69.0,
                target: 69.0,
                confidence: 0.97,
            },
        );
        assert_eq!(
            f32::from_bits(scope.confidence.load(Ordering::Relaxed)),
            0.97
        );
        scope.reset();
        assert_eq!(scope.position.load(Ordering::Relaxed), NO_POSITION);
        assert_eq!(scope.confidence.load(Ordering::Relaxed), 0);
        assert!(scope.contour.iter().all(|p| p.load(Ordering::Relaxed) == 0));
    }
}

struct HeldNotes {
    notes: [[u64; 128]; 16],
    serial: u64,
    latest: Option<u8>,
}

impl Default for HeldNotes {
    fn default() -> Self {
        Self {
            notes: [[0; 128]; 16],
            serial: 0,
            latest: None,
        }
    }
}

impl HeldNotes {
    fn event(&mut self, event: NoteEvent<()>, filter: i32) {
        let accepts = |ch: u8| ch < 16 && (filter == 0 || filter == i32::from(ch) + 1);
        match event {
            NoteEvent::NoteOn {
                channel,
                note,
                velocity,
                ..
            } if accepts(channel) && note < 128 && velocity > 0.0 => {
                self.serial += 1;
                self.notes[channel as usize][note as usize] = self.serial;
                self.latest = Some(note);
                return;
            }
            NoteEvent::NoteOff { channel, note, .. }
            | NoteEvent::Choke { channel, note, .. }
            | NoteEvent::NoteOn { channel, note, .. }
                if accepts(channel) && note < 128 =>
            {
                self.notes[channel as usize][note as usize] = 0;
                if self.latest != Some(note) {
                    return;
                }
            }
            NoteEvent::MidiCC {
                channel,
                cc: 120 | 123,
                ..
            } if accepts(channel) => self.notes[channel as usize].fill(0),
            _ => return,
        }
        self.latest = self
            .notes
            .iter()
            .flatten()
            .enumerate()
            .filter(|&(_, &v)| v != 0)
            .max_by_key(|&(_, &v)| v)
            .map(|(i, _)| (i % 128) as u8);
    }
}

pub struct HazeTune {
    params: Arc<TuneParams>,
    scope: Arc<Scope>,
    tune: Tune,
    notes: HeldNotes,
    midi_delay: Vec<Option<u8>>,
    midi_cursor: usize,
    midi_channel: i32,
    midi_port: i32,
    clock: i64,
    rate: f32,
    graph_bin: Option<u32>,
    graph_note: Option<f32>,
    input_meter: f32,
    output_meter: f32,
    meter_decay: f32,
}

impl Default for HazeTune {
    fn default() -> Self {
        let tune = Tune::new(48000.0);
        let plugin = Self {
            params: Arc::default(),
            scope: Arc::default(),
            midi_delay: vec![None; tune.latency()],
            tune,
            notes: HeldNotes::default(),
            midi_cursor: 0,
            midi_channel: 0,
            midi_port: 0,
            clock: 0,
            rate: 48000.0,
            graph_bin: None,
            graph_note: None,
            input_meter: 0.0,
            output_meter: 0.0,
            meter_decay: 0.9998,
        };
        #[cfg(all(feature = "editor", feature = "linked"))]
        plugkit::inline::register(|| editor::factory(plugin.params.clone(), plugin.scope.clone()));
        plugin
    }
}

const fn layout(n: u32) -> AudioIOLayout {
    AudioIOLayout {
        main_input_channels: NonZeroU32::new(n),
        main_output_channels: NonZeroU32::new(n),
        ..AudioIOLayout::const_default()
    }
}

impl Plugin for HazeTune {
    const NAME: &'static str = "HazeTune";
    const VENDOR: &'static str = "Haze";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[layout(2), layout(1)];
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    #[cfg(feature = "editor")]
    fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        Some(Box::new(editor::TuneEditor::new(
            self.params.clone(),
            self.scope.clone(),
        )))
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
        self.rate = config.sample_rate;
        self.tune = Tune::new(self.rate);
        self.midi_delay = vec![None; self.tune.latency()];
        self.meter_decay = (-1.0 / (self.rate * 0.18)).exp();
        self.reset();
        ctx.set_latency_samples(self.tune.latency() as u32);
        true
    }

    fn reset(&mut self) {
        self.tune.reset();
        self.scope.reset();
        self.notes = HeldNotes::default();
        self.midi_delay.fill(None);
        self.midi_cursor = 0;
        self.clock = 0;
        self.graph_bin = None;
        self.graph_note = None;
        self.input_meter = 0.0;
        self.output_meter = 0.0;
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        ctx: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let transport = ctx.transport();
        let song = transport.playing.then(|| transport.pos_samples()).flatten();
        let time = song.unwrap_or(self.clock);
        let mut settings = self.params.settings();
        let graph = self.params.graph_mode.value();
        let channel = self.params.channel.value();
        let port = self.params.port.value();
        if self.midi_channel != channel || self.midi_port != port {
            self.notes = HeldNotes::default();
            self.midi_delay.fill(None);
            self.midi_channel = channel;
            self.midi_port = port;
        }
        let midi_mode = self.params.midi.value();
        if midi_mode != 0 {
            settings.mask = 0;
        }
        let mut event = ctx.next_event();
        let count = buffer.samples();
        let out = buffer.as_slice();
        let [left, other @ ..] = out else {
            return ProcessStatus::Normal;
        };
        let right = other.first_mut();
        let mut right = right.map(|r| r.iter_mut());
        for (i, left) in left.iter_mut().enumerate() {
            while let Some(e) = event {
                if e.timing() as usize > i {
                    break;
                }
                self.notes.event(e, channel);
                event = ctx.next_event();
            }
            let midi = std::mem::replace(&mut self.midi_delay[self.midi_cursor], self.notes.latest);
            self.midi_cursor = (self.midi_cursor + 1) % self.midi_delay.len();
            let source = time + i as i64 - self.tune.latency() as i64;
            let bin = (source.max(0) as f64 * f64::from(GRAPH_HZ) / f64::from(self.rate))
                .min(f64::from(u32::MAX - 1)) as u32;
            if graph && song.is_some() && source >= 0 && self.graph_bin != Some(bin) {
                self.graph_bin = Some(bin);
                self.graph_note = self.params.graph.pitch(bin);
            }
            // A negative value encodes an octave-independent pitch class for the detector.
            let midi = midi.and_then(|n| match midi_mode {
                1 => Some(-1.0 - f32::from(n % 12)),
                2 => Some(f32::from(n)),
                _ => None,
            });
            let target = midi.or(if graph && song.is_some() && source >= 0 {
                self.graph_note
            } else {
                None
            });
            let r = right.as_mut().and_then(Iterator::next);
            let input = [*left, r.as_deref().copied().unwrap_or(*left)];
            let (output, pitch) = self.tune.process(input, settings, target);
            if let Some(pitch) = pitch {
                self.scope.push(bin, pitch);
            }
            self.input_meter =
                (self.input_meter * self.meter_decay).max(input[0].abs().max(input[1].abs()));
            self.output_meter =
                (self.output_meter * self.meter_decay).max(output[0].abs().max(output[1].abs()));
            *left = output[0];
            if let Some(r) = r {
                *r = output[1];
            }
        }
        self.clock = time + count as i64;
        self.scope.levels.store(
            (u64::from(self.input_meter.to_bits()) << 32) | u64::from(self.output_meter.to_bits()),
            Ordering::Relaxed,
        );
        ProcessStatus::Normal
    }
}

impl ClapPlugin for HazeTune {
    const CLAP_ID: &'static str = CLAP_ID;
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Real-time vocal pitch correction");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::PitchShifter,
        ClapFeature::Mono,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for HazeTune {
    const VST3_CLASS_ID: [u8; 16] = *b"HazeStudio_Tune!";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

#[cfg(not(feature = "linked"))]
nih_export_clap!(HazeTune);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(HazeTune);
plugkit::linked_clap_entry!(HazeTune);
