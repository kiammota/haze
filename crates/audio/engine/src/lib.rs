// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Haze audio engine.
//!
//! - [`sample`]: decoding and resolving sample files.
//! - [`laws`]: gain, pan and pitch laws measured from FL Studio.
//! - [`effects`]: Haze's mixer-slot effects (EQ, limiter, reverb, delay, soft clipper, fast distortion,
//!   balance, stereo enhancer, transient processor, chorus, stereo shaper, flanger, phaser, peak controller).
//! - [`formula`]: links' mapping formulas.
//! - [`clock`]: the sequencer's tick clock (ticks to samples).
//! - [`engine`]: tick-based playback of patterns and the playlist through the mixer.
//! - [`metronome`]: the click on every beat while playing live.
//! - [`parallel`]: rendering on several cores (a pool of worker threads and the jobs' graph).
//! - [`voices`]: a hosted instrument's voices as the host counts them.
//! - [`wav`]: writing renders to disk.

pub mod chain;
pub mod diagnostics;
pub mod signal_probe;
pub mod rt;
pub mod clock;
pub mod effects;
pub mod engine;
pub mod envelope;
pub mod formula;
pub mod instrument;
pub mod laws;
pub mod metronome;
pub mod parallel;
pub mod play_trace;
pub mod sample;
pub mod voices;
pub mod wav;

pub use clock::Clock;
pub use diagnostics::{AudioDiagnostics, DiagnosticsSnapshot};
pub use signal_probe::{SignalProbe, SignalStats, StageSnapshot};
pub use rt::{ControlToken, DeferredDropQueue, FixedCopyVec, RetireRing};
pub use engine::{
    input_channels, live_edits, scheduled_notes, DeviceInput, Engine, EngineReport, LiveEdit, LoadGate, PlayMode,
    RecordPoint, RecordTap,
};
pub use instrument::{
    ChannelLevels, ChannelVoicing, HostedEffect, Instrument, MixerMidi, NoteLevels, RenderMode, MIXER_MIDI_LIMIT,
    SharedEffect, SharedInstrument, TransportInfo, TuningBend,
};
pub use sample::{Sample, SampleLibrary};
