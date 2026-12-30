// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Mixer track state, effect slot wrappers, and stereo fader matrix math.

use super::*;

pub(super) struct MixTrack {
    pub(super) wave: Box<wave_history::History>,
    /// Fader (0..16000, 12800 = unity), pan (-6400..6400) and stereo separation (-64..64, positive merges) as stored;
    /// automation rewrites them, then the matrix (spec: audio/mixer.md).
    pub(super) vol: i32,
    pub(super) pan: i32,
    pub(super) sep: i32,
    pub(super) on: bool,
    /// The project's panning law (event 23), for the pan in the matrix.
    pub(super) law: laws::PanLaw,
    /// Swap left / right and reverse polarity, on the fader matrix (spec: audio/mixer.md "Fader matrix").
    pub(super) swap: bool,
    pub(super) polarity: bool,
    /// The track's "effect slots enabled" switch: when off no slot runs (spec: audio/mixer.md).
    pub(super) slots_enabled: bool,
    /// Allow threaded processing: off, the track renders on the rendering thread even on several cores (spec:
    /// audio/multicore.md §5).
    pub(super) threaded: bool,
    /// The three-band equaliser, after the slots and before the fader.
    pub(super) eq: dsp::mixer::TrackEq,
    /// Insert effects in slot order (applied before the fader).
    pub(super) effects: Vec<FxSlot>,
    /// Slot switches and stored mix levels (0..12800) by slot, for hosted effects attached later.
    pub(super) slot_on: [bool; model::MAX_MIXER_SLOTS],
    pub(super) slot_mix: [i32; model::MAX_MIXER_SLOTS],
    /// Auto-bypass when silent, by slot (`auto_bypass`), for hosted effects attached later.
    pub(super) slot_smart: [bool; model::MAX_MIXER_SLOTS],
    /// Largest |sample| per side after the fader since the meters last read them.
    pub(super) peak: [f32; 2],
    /// The fader matrix's target gains `[[L←L, L←R], [R←L, R←R]]`, and the gains as they glide towards them.
    pub(super) matrix: [[f32; 2]; 2],
    pub(super) gains: [[Glide; 2]; 2],
    pub(super) mute_gain: Glide,
    /// The track's sends. Routes at level 0 (sidechain only) pass no audio but stay: automation may raise them.
    pub(super) routes: Vec<Route>,
    /// The settings as stored, put back when playback starts at another position.
    pub(super) stored: Stored,
    /// The output and input latency settings in milliseconds (event 236; spec: audio/delay-compensation.md "Settings").
    pub(super) latency: (f32, f32),
    /// What the engine itself plays into the track (sampler voices, the metronome) waits here for the latest path
    /// into it (delay compensation).
    pub(super) pad: pdc::Pad,
    /// The device input the track hears (-1: none, or not monitored) and the output pair it plays on directly (-1:
    /// none), numbered as stored (spec: audio/track-io.md §2.1, §2.2).
    pub(super) input: i32,
    pub(super) output: i32,
    /// Delay audio output (the track latency menu): the direct output waits to be as late as the master's, so both
    /// play in step; off, it is heard at once (spec: flp/layouts.md flag 0x4000; audio/track-io.md §2.6).
    pub(super) delay_output: bool,
    pub(super) direct_pad: pdc::Pad,
    /// Armed for disk recording: where the take is tapped and the input it records (spec: audio/track-io.md §2.5).
    pub(super) rec: Option<rec::Arm>,
    /// The delays of the slots on the recording path, in frames, told to the recorder (`RecordTap::late`).
    pub(super) rec_late: u32,
}

/// A mixer track's settings as the project stores them.
#[derive(Debug, Clone)]
pub(super) struct Stored {
    pub(super) vol: i32,
    pub(super) pan: i32,
    pub(super) sep: i32,
    pub(super) eq: [[i32; 3]; 3],
    pub(super) slot_on: [bool; model::MAX_MIXER_SLOTS],
    pub(super) slot_mix: [i32; model::MAX_MIXER_SLOTS],
    /// Send gains, one per route.
    pub(super) sends: Vec<f32>,
}

/// One filled mixer slot: Haze's own effect or a hosted plugin, with the slot's switch and stored mix level
/// (0..12800) and its dry level as it glides (spec: audio/mixer.md "An effect slot").
pub(super) struct FxSlot {
    pub(super) slot: usize,
    pub(super) on: bool,
    pub(super) mix: i32,
    /// Auto-bypass when silent, and how long the slot has heard and put out silence (`auto_bypass`).
    pub(super) smart: bool,
    pub(super) quiet: auto_bypass::Quiet,
    /// Frames during which an effect may still produce audio after a silent block.
    pub(super) tail_frames: u64,
    /// Whether automatic PDC accounts for this slot's reported latency.
    pub(super) pdc_compensated: bool,
    /// The last tick passed the effect by.
    pub(super) skipped: bool,
    pub(super) dry: Glide,
    /// Switched on during the song: the effect is emptied before it runs again.
    pub(super) fresh: bool,
    pub(super) fx: Fx,
    /// The saved built-in instance, used to decide whether its DSP state can continue across an edit.
    pub(super) own_source: Option<model::SlotPlugin>,
    /// The delay the effect last reported (read after it processes), and the pad its dry part waits in for it (spec:
    /// audio/delay-compensation.md "A slot's dry part").
    pub(super) delay: u32,
    pub(super) dry_pad: pdc::Pad,
    /// The sidechain input: the track it listens to (worked out with the pads), and the pad that delays that track's
    /// output to the lateness at the slot (spec: audio/sidechain.md "Sidechain input").
    pub(super) key: Option<usize>,
    pub(super) key_pad: pdc::Pad,
    /// A hosted plugin's input ports, main and first auxiliary bus (0 = none), and the track its main bus takes instead
    /// of the track's own audio, with the pad that delays it like a sidechain input (spec: audio/sidechain.md "Hosted
    /// plugins' input buses").
    pub(super) ports: [usize; 2],
    pub(super) main: Option<usize>,
    pub(super) main_pad: pdc::Pad,
}

impl FxSlot {
    pub(super) fn new(slot: usize, on: bool, mix: i32, smart: bool, fx: Fx) -> FxSlot {
        let delay = match &fx {
            Fx::Own(e) => e.latency() as u32,
            Fx::Hosted(_) => 0,
        };
        FxSlot {
            slot,
            on,
            mix,
            smart,
            quiet: auto_bypass::Quiet::default(),
            tail_frames: 0,
            pdc_compensated: true,
            skipped: false,
            dry: Glide::new(dsp::mixer::dry_level(mix)),
            fresh: false,
            fx,
            own_source: None,
            delay,
            dry_pad: pdc::Pad::default(),
            key: None,
            key_pad: pdc::Pad::default(),
            ports: [0; 2],
            main: None,
            main_pad: pdc::Pad::default(),
        }
    }

    /// Attach the saved identity and settings of a built-in effect when constructing the mixer.
    pub(super) fn with_own_source(mut self, source: &model::SlotPlugin) -> Self {
        self.own_source = Some(source.clone());
        self
    }

    /// The number of the track's input the slot listens to, counted from 1 (0 = none).
    pub(super) fn key_input(&self) -> usize {
        match &self.fx {
            Fx::Own(e) => e.key_input(),
            Fx::Hosted(_) => self.ports[1],
        }
    }
}

/// A stored mix level (0..12800) from the model's 0..1.
pub(super) fn mix_level(v: f64) -> i32 {
    (v.clamp(0.0, 1.0) * 12800.0).round() as i32
}

pub(super) enum Fx {
    Own(Box<dyn Effect>),
    Hosted(crate::instrument::SharedEffect),
}

impl MixTrack {
    pub(super) fn unity() -> MixTrack {
        let unity = [[1.0, 0.0], [0.0, 1.0]];
        MixTrack {
            wave: Box::default(),
            vol: 12800,
            pan: 0,
            sep: 0,
            on: true,
            law: laws::PanLaw::Circular,
            swap: false,
            polarity: false,
            slots_enabled: true,
            threaded: true,
            eq: dsp::mixer::TrackEq::default(),
            effects: Vec::new(),
            slot_on: [true; model::MAX_MIXER_SLOTS],
            slot_mix: [12800; model::MAX_MIXER_SLOTS],
            slot_smart: [false; model::MAX_MIXER_SLOTS],
            peak: [0.0; 2],
            matrix: unity,
            gains: unity.map(|r| r.map(Glide::new)),
            mute_gain: Glide::new(1.0),
            routes: vec![],
            stored: Stored {
                vol: 12800,
                pan: 0,
                sep: 0,
                eq: dsp::mixer::EQ_DEFAULT,
                slot_on: [true; model::MAX_MIXER_SLOTS],
                slot_mix: [12800; model::MAX_MIXER_SLOTS],
                sends: vec![],
            },
            latency: (0.0, 0.0),
            pad: pdc::Pad::default(),
            input: -1,
            output: -1,
            delay_output: true,
            direct_pad: pdc::Pad::default(),
            rec: None,
            rec_late: 0,
        }
    }

    /// The settings as they are now, kept to be put back by [`MixTrack::restore`].
    pub(super) fn store(&mut self) {
        self.stored = Stored {
            vol: self.vol,
            pan: self.pan,
            sep: self.sep,
            eq: [0, 1, 2].map(|b| self.eq.settings(b)),
            slot_on: self.slot_on,
            slot_mix: self.slot_mix,
            sends: self.routes.iter().map(|r| r.gain).collect(),
        };
    }

    /// Puts the stored settings back (playback starting at another position: nothing of an automation clip holds
    /// before the clip; spec: audio/automation.md "When a clip acts"), with every gain at its target when `settle`,
    /// else gliding there.
    pub(super) fn restore(&mut self, settle: bool) {
        let (vol, pan, sep, eq, slot_on, slot_mix) = (
            self.stored.vol,
            self.stored.pan,
            self.stored.sep,
            self.stored.eq,
            self.stored.slot_on,
            self.stored.slot_mix,
        );
        (self.vol, self.pan, self.sep) = (vol, pan, sep);
        for (b, band) in eq.iter().enumerate() {
            for (f, &v) in band.iter().enumerate() {
                if self.eq.settings(b)[f] != v {
                    self.eq.set(b, f, v);
                }
            }
        }
        for k in 0..model::MAX_MIXER_SLOTS {
            self.set_slot_on(k, slot_on[k]);
            self.set_slot_mix(k, slot_mix[k]);
        }
        for (r, &g) in self.routes.iter_mut().zip(&self.stored.sends) {
            r.gain = g;
        }
        self.matrix = self.compute_matrix();
        if settle {
            self.settle();
        }
    }

    /// Every gain at its target at once: the matrix, the slots' dry levels, the sends.
    pub(super) fn settle(&mut self) {
        self.mute_gain = Glide::new(if self.on { 1.0 } else { 0.0 });
        self.gains = self.matrix.map(|r| r.map(Glide::new));
        for fx in &mut self.effects {
            fx.dry = Glide::new(dsp::mixer::dry_level(fx.mix));
        }
        for r in &mut self.routes {
            r.glide = Glide::new(r.gain);
        }
    }

    /// Slot `slot`'s switch. A slot switched on empties its effect first; neither way fades (spec: audio/mixer.md
    /// "Changes while the song plays").
    pub(super) fn set_slot_on(&mut self, slot: usize, on: bool) {
        let Some(s) = self.slot_on.get_mut(slot) else {
            return;
        };
        *s = on;
        for fx in self.effects.iter_mut().filter(|f| f.slot == slot) {
            fx.fresh |= on && !fx.on;
            fx.on = on;
        }
    }

    /// Slot `slot`'s stored mix level (0..12800); its dry level glides there.
    pub(super) fn set_slot_mix(&mut self, slot: usize, mix: i32) {
        let Some(m) = self.slot_mix.get_mut(slot) else {
            return;
        };
        *m = mix;
        for fx in self.effects.iter_mut().filter(|f| f.slot == slot) {
            fx.mix = mix;
        }
    }

    /// The fader matrix (volume, pan under the project's panning law, stereo separation, switch; spec: audio/mixer.md
    /// "Fader matrix", audio/gain-laws.md "Panning law: Triangular") with swap and polarity on top, as
    /// `[[L←L, L←R], [R←L, R←R]]`.
    pub(super) fn compute_matrix(&self) -> [[f32; 2]; 2] {
        let [ll, rl, rr, lr] =
            dsp::mixer::fader_matrix_law(self.vol, self.pan, self.sep, true, self.law);
        let mut m = [[ll, rl], [lr, rr]];
        // Swap exchanges the two outputs after pan and separation, not the inputs: (LL, RR, RL, LR) become
        // (LR, RL, RR, LL).
        if self.swap {
            m = [m[1], m[0]];
        }
        if self.polarity {
            m = m.map(|r| r.map(|g| -g));
        }
        m
    }
}
