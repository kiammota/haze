// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::atomic::{AtomicU64, Ordering};

use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::*;

use crate::dsp::{self, Settings};

pub const NOTES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
pub const NOTE_IDS: [&str; 12] = [
    "c", "cs", "d", "ds", "e", "f", "fs", "g", "gs", "a", "as", "b",
];
pub const SCALES: [&str; 8] = [
    "Chromatic",
    "Major",
    "Natural minor",
    "Harmonic minor",
    "Dorian",
    "Major pentatonic",
    "Minor pentatonic",
    "Custom",
];
pub const REGISTERS: [&str; 4] = ["Full range", "Soprano", "Alto / tenor", "Low voice"];
pub const MIDI_MODES: [&str; 3] = ["Off", "Nearest octave", "Exact note"];
pub const CORRECTION_MODES: [&str; 2] = ["Natural", "Aggressive"];
pub const GRAPH_HZ: u32 = 50;
pub const MAX_RETUNE_MS: f32 = 400.0;
const GRAPH_SIZE: usize = 8192;
const PROBES: usize = 32;

/// Sparse 20 ms pitch targets indexed by project time. Each lookup is bounded and reads atomics only.
/// The editor and host state operations are the writers. A zero pitch marks an erased cell.
pub struct Graph(Box<[AtomicU64]>);

impl Default for Graph {
    fn default() -> Self {
        Self((0..GRAPH_SIZE).map(|_| AtomicU64::new(0)).collect())
    }
}

impl Graph {
    fn cells(&self, bin: u32) -> impl Iterator<Item = &AtomicU64> {
        let key = bin.wrapping_mul(0x9e3779b9).rotate_left(12) as usize;
        (0..PROBES).map(move |i| &self.0[(key + i) & (GRAPH_SIZE - 1)])
    }

    pub fn pitch(&self, bin: u32) -> Option<f32> {
        for cell in self.cells(bin) {
            let data = cell.load(Ordering::Relaxed);
            if data == 0 {
                break;
            }
            if (data >> 32) as u32 == bin + 1 {
                let pitch = data as u32;
                return (pitch != 0).then_some(pitch as f32 * 0.01);
            }
        }
        None
    }

    pub fn edit(&self, bin: u32, note: Option<f32>) -> bool {
        if bin == u32::MAX {
            return false;
        }
        let pitch = note
            .filter(|n| n.is_finite())
            .map_or(0, |n| (n.clamp(1.0, 127.0) * 100.0).round() as u64);
        for cell in self.cells(bin) {
            let old = cell.load(Ordering::Relaxed);
            if old == 0 && pitch == 0 {
                return false;
            }
            let value = (u64::from(bin + 1) << 32) | pitch;
            if (old == 0 || old >> 32 == u64::from(bin + 1))
                && cell
                    .compare_exchange(old, value, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
            {
                return old != value;
            }
        }
        false
    }

    #[cfg(feature = "editor")]
    pub fn clear(&self) {
        for cell in &self.0 {
            cell.store(0, Ordering::Relaxed);
        }
    }
}

impl<'a> PersistentField<'a, Vec<(u32, f32)>> for Graph {
    fn set(&self, points: Vec<(u32, f32)>) {
        for cell in &self.0 {
            cell.store(0, Ordering::Relaxed);
        }
        for (bin, pitch) in points.into_iter().take(GRAPH_SIZE) {
            self.edit(bin, Some(pitch));
        }
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&Vec<(u32, f32)>) -> R,
    {
        let points = self
            .0
            .iter()
            .filter_map(|cell| {
                let value = cell.load(Ordering::Relaxed);
                let pitch = value as u32;
                (pitch != 0).then(|| ((value >> 32) as u32 - 1, pitch as f32 * 0.01))
            })
            .collect();
        f(&points)
    }
}

#[derive(Params)]
pub struct TuneParams {
    #[id = "correction-mode"]
    pub correction_mode: IntParam,
    #[id = "key"]
    pub key: IntParam,
    #[id = "scale"]
    pub scale: IntParam,
    #[id = "speed"]
    pub speed: FloatParam,
    #[id = "humanize"]
    pub humanize: FloatParam,
    #[id = "flex"]
    pub flex: FloatParam,
    #[id = "formant"]
    pub formant: FloatParam,
    #[id = "preserve"]
    pub preserve: BoolParam,
    #[id = "transpose"]
    pub transpose: FloatParam,
    #[id = "input"]
    pub input: IntParam,
    #[id = "tracking"]
    pub tracking: FloatParam,
    #[id = "vibrato"]
    pub vibrato: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "reference"]
    pub reference: FloatParam,
    #[id = "midi"]
    pub midi: IntParam,
    #[id = "channel"]
    pub channel: IntParam,
    #[id = "port"]
    pub port: IntParam,
    #[id = "min-hz"]
    pub minimum_hz: FloatParam,
    #[id = "graph-mode"]
    pub graph_mode: BoolParam,
    #[nested]
    pub notes: NoteParams,
    #[id = "note-bypass"]
    pub note_bypass: IntParam,
    #[persist = "graph"]
    pub graph: Graph,
    #[persist = "pitcher-source"]
    pub pitcher_source: std::sync::Mutex<Vec<u8>>,
}

pub struct NoteParams([BoolParam; 12]);

// SAFETY: the immutable array owns each parameter for the lifetime of the parameter object.
unsafe impl Params for NoteParams {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        self.0
            .iter()
            .zip(NOTE_IDS)
            .map(|(p, id)| (id.into(), p.as_ptr(), "Notes".into()))
            .collect()
    }
}

impl Default for TuneParams {
    fn default() -> Self {
        fn choices(name: &str, names: &'static [&'static str]) -> IntParam {
            IntParam::new(
                name,
                0,
                IntRange::Linear {
                    min: 0,
                    max: names.len() as i32 - 1,
                },
            )
            .with_value_to_string(std::sync::Arc::new(move |n| names[n as usize].to_string()))
            .with_string_to_value(std::sync::Arc::new(move |s| {
                names
                    .iter()
                    .position(|name| name.eq_ignore_ascii_case(s))
                    .map(|i| i as i32)
            }))
        }
        let float = |name, default, min, max, step, unit| {
            FloatParam::new(name, default, FloatRange::Linear { min, max })
                .with_step_size(step)
                .with_unit(unit)
        };
        let percent = |name, default| float(name, default, 0.0, 100.0, 0.1, " %");
        Self {
            correction_mode: choices("Correction Mode", &CORRECTION_MODES),
            key: choices("Key", &NOTES),
            scale: choices("Scale", &SCALES),
            speed: FloatParam::new(
                "Retune Speed",
                35.0,
                FloatRange::Reversed(&FloatRange::Linear {
                    min: 0.0,
                    max: MAX_RETUNE_MS,
                }),
            )
            .with_step_size(0.1)
            .with_unit(" ms"),
            humanize: percent("Humanize", 20.0),
            flex: percent("Flex-Tune", 10.0),
            formant: float("Formant", 0.0, -12.0, 12.0, 0.01, " st"),
            preserve: BoolParam::new("Preserve Formants", true),
            transpose: float("Transpose", 0.0, -12.0, 12.0, 0.01, " st"),
            input: choices("Input Type", &REGISTERS),
            tracking: percent("Tracking", 55.0),
            vibrato: percent("Natural Vibrato", 30.0),
            mix: percent("Mix", 100.0),
            reference: float("Reference Pitch", 440.0, 400.0, 480.0, 0.01, " Hz"),
            midi: choices("MIDI Target", &MIDI_MODES),
            channel: IntParam::new(
                "MIDI Channel (0 = Omni)",
                0,
                IntRange::Linear { min: 0, max: 16 },
            ),
            port: IntParam::new("MIDI Port", 0, IntRange::Linear { min: 0, max: 255 })
                .non_automatable(),
            minimum_hz: float("Minimum F0", 55.0, 55.0, 250.0, 1.0, " Hz"),
            graph_mode: BoolParam::new("Graph Mode", false),
            notes: NoteParams(std::array::from_fn(|n| BoolParam::new(NOTES[n], true))),
            note_bypass: IntParam::new(
                "Note Bypass Mask",
                0,
                IntRange::Linear { min: 0, max: 4095 },
            )
            .hide_in_generic_ui(),
            graph: Graph::default(),
            pitcher_source: Default::default(),
        }
    }
}

impl TuneParams {
    pub fn settings(&self) -> Settings {
        let notes = self
            .notes
            .0
            .iter()
            .enumerate()
            .fold(0, |mask, (i, p)| mask | (u16::from(p.value()) << i));
        Settings {
            aggressive: self.correction_mode.value() != 0,
            mask: dsp::note_mask(self.key.value(), self.scale.value(), notes),
            bypass: self.note_bypass.value() as u16,
            retune_ms: self.speed.value(),
            humanize: self.humanize.value() * 0.01,
            flex: self.flex.value() * 0.01,
            formant: self.formant.value(),
            preserve: self.preserve.value(),
            transpose: self.transpose.value(),
            register: self.input.value(),
            minimum_hz: self.minimum_hz.value(),
            tracking: self.tracking.value() * 0.01,
            vibrato: self.vibrato.value() * 0.01,
            mix: self.mix.value() * 0.01,
            reference: self.reference.value(),
        }
    }
}
