// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Sample-clocked arpeggiation and clip sequencing. The audio thread uses
//! fixed-size storage and emits events into the instrument's normal renderer.

mod params;
pub use params::{SequenceParams, DIRECTIONS, DIVISIONS, MODES};

use crate::synth::Note;

const HELD_KEYS: usize = 32;
pub const STEPS: usize = 16;
const GENERATED_ID: i32 = -1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Off,
    Arpeggiator,
    Clip,
}

impl Mode {
    /// Decode the host's sequence-mode parameter.
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Arpeggiator,
            2 => Self::Clip,
            _ => Self::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Up,
    Down,
    UpDown,
    Played,
}

#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub enabled: bool,
    pub semitones: i32,
    pub velocity: f32,
    pub gate: f32,
}

impl Default for Step {
    fn default() -> Self {
        Self {
            enabled: true,
            semitones: 0,
            velocity: 1.0,
            gate: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub mode: Mode,
    pub direction: Direction,
    pub octaves: usize,
    /// Duration of one step in quarter-note beats.
    pub beats: f64,
    pub gate: f32,
    pub swing: f32,
    pub length: usize,
    pub steps: [Step; STEPS],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Off,
            direction: Direction::Up,
            octaves: 1,
            beats: 0.25,
            gate: 0.8,
            swing: 0.0,
            length: 8,
            steps: [Step::default(); STEPS],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Action {
    On(Note, f32),
    Off(Note, bool),
    AllOff(u8, bool),
    /// A held input has ended; generated notes have no host voice identity.
    End(Note),
    /// Silence all voices when changing the sequence mode.
    Reset,
}

#[derive(Clone, Copy)]
struct Held {
    note: Note,
    velocity: f32,
    order: u64,
}

fn matches(candidate: Note, event: Note) -> bool {
    candidate.channel == event.channel
        && candidate.key == event.key
        && event.id.is_none_or(|id| candidate.id == Some(id))
}

fn bounded(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

pub fn generated(note: Note) -> bool {
    note.id == Some(GENERATED_ID)
}

/// Detect a host stop without disabling live MIDI while the host is stopped.
#[derive(Default)]
pub struct TransportState {
    playing: bool,
}

impl TransportState {
    /// Returns true once on each playing-to-stopped transition.
    pub fn stopped(&mut self, playing: bool) -> bool {
        let stopped = self.playing && !playing;
        self.playing = playing;
        stopped
    }
}

pub struct Sequencer {
    mode: Mode,
    held: [Option<Held>; HELD_KEYS],
    order: u64,
    step: u64,
    to_step: f64,
    to_gate: f64,
    current: Option<(Note, Note)>,
}

impl Default for Sequencer {
    fn default() -> Self {
        Self {
            mode: Mode::Off,
            held: [None; HELD_KEYS],
            order: 0,
            step: 0,
            to_step: 0.0,
            to_gate: f64::INFINITY,
            current: None,
        }
    }
}

impl Sequencer {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// End held inputs and silence their voices on a host stop. Preserve the
    /// selected mode so new live input can still be auditioned while stopped.
    pub fn stop(&mut self, mut emit: impl FnMut(Action)) {
        for held in self.held.iter().flatten() {
            emit(Action::End(held.note));
        }
        emit(Action::Reset);
        *self = Self {
            mode: self.mode,
            ..Self::default()
        };
    }

    pub fn set_mode(&mut self, mode: Mode, mut emit: impl FnMut(Action)) {
        if self.mode == mode {
            return;
        }
        // A mode change cannot leave a direct or generated note hanging.
        if self.mode != Mode::Off {
            for held in self.held.iter().flatten() {
                emit(Action::End(held.note));
            }
        }
        emit(Action::Reset);
        *self = Self {
            mode,
            ..Self::default()
        };
    }

    pub fn note_on(&mut self, note: Note, velocity: f32, mut emit: impl FnMut(Action)) {
        if !velocity.is_finite() || velocity <= 0.0 {
            self.note_off(note, false, emit);
            return;
        }
        if self.mode == Mode::Off {
            emit(Action::On(note, velocity));
            return;
        }
        if let Some(index) = self
            .held
            .iter()
            .position(|slot| slot.is_some_and(|h| h.note == note))
        {
            let old = self.held[index].take().unwrap();
            // A repeated press owns a new input lifetime. Stop the old
            // generated voice before reporting that lifetime as ended.
            self.stop_owner(old.note, false, &mut emit);
            emit(Action::End(old.note));
        }
        let slot = self
            .held
            .iter()
            .position(Option::is_none)
            .unwrap_or_else(|| {
                self.held
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, h)| h.unwrap().order)
                    .map_or(0, |(i, _)| i)
            });
        if let Some(old) = self.held[slot].take() {
            self.stop_owner(old.note, false, &mut emit);
            emit(Action::End(old.note));
        }
        if self.held.iter().all(Option::is_none) {
            self.step = 0;
            self.to_step = 0.0;
        }
        self.order = self.order.wrapping_add(1);
        self.held[slot] = Some(Held {
            note,
            velocity: velocity.clamp(0.0, 1.0),
            order: self.order,
        });
    }

    fn stop_owner(&mut self, owner: Note, choke: bool, emit: &mut impl FnMut(Action)) {
        if self.current.is_some_and(|(_, source)| source == owner) {
            let (note, _) = self.current.take().unwrap();
            emit(Action::Off(note, choke));
            self.to_gate = f64::INFINITY;
        }
    }

    pub fn note_off(&mut self, note: Note, choke: bool, mut emit: impl FnMut(Action)) {
        if self.mode == Mode::Off {
            emit(Action::Off(note, choke));
            return;
        }
        for i in 0..HELD_KEYS {
            if self.held[i].is_some_and(|h| matches(h.note, note)) {
                let old = self.held[i].take().unwrap();
                self.stop_owner(old.note, choke, &mut emit);
                emit(Action::End(old.note));
            }
        }
        if !self.running() {
            self.step = 0;
            self.to_step = 0.0;
        }
    }

    pub fn all_off(&mut self, channel: u8, choke: bool, mut emit: impl FnMut(Action)) {
        if self.mode != Mode::Off {
            for i in 0..HELD_KEYS {
                if self.held[i].is_some_and(|h| h.note.channel == channel) {
                    let old = self.held[i].take().unwrap();
                    self.stop_owner(old.note, choke, &mut emit);
                    emit(Action::End(old.note));
                }
            }
        }
        emit(Action::AllOff(channel, choke));
    }

    pub fn running(&self) -> bool {
        self.mode != Mode::Off && self.held.iter().any(Option::is_some)
    }

    /// Number of whole output frames before the next event. Call `fire` first.
    pub fn frames_until_event(&self) -> usize {
        if !self.running() {
            return usize::MAX;
        }
        self.to_step.min(self.to_gate).round().max(0.0) as usize
    }

    pub fn advance(&mut self, frames: usize) {
        if self.running() {
            self.to_step -= frames as f64;
            self.to_gate -= frames as f64;
        }
    }

    pub fn fire(&mut self, settings: &Settings, rate: f64, bpm: f64, mut emit: impl FnMut(Action)) {
        if !self.running() {
            return;
        }
        // Events are rounded to the nearest sample. Keep the fractional
        // remainder on the step clock to prevent drift across long sequences.
        if self.to_gate <= 0.5 || self.to_step <= 0.5 {
            if let Some((note, _)) = self.current.take() {
                emit(Action::Off(note, false));
            }
            self.to_gate = f64::INFINITY;
        }
        if self.to_step > 0.5 {
            return;
        }
        let rate = if rate.is_finite() && rate > 0.0 {
            rate
        } else {
            48000.0
        };
        let bpm = if bpm.is_finite() && bpm > 0.0 {
            bpm.clamp(20.0, 400.0)
        } else {
            120.0
        };
        let beats = if settings.beats.is_finite() {
            settings.beats.clamp(1.0 / 64.0, 4.0)
        } else {
            0.25
        };
        let swing = if settings.swing.is_finite() {
            f64::from(settings.swing.clamp(0.0, 1.0)) * 0.45
        } else {
            0.0
        };
        let duration = (rate * 60.0 / bpm
            * beats
            * if self.step.is_multiple_of(2) {
                1.0 + swing
            } else {
                1.0 - swing
            })
        .max(1.0);
        let step = settings.steps[(self.step % settings.length.clamp(1, STEPS) as u64) as usize];
        if (self.mode != Mode::Clip || step.enabled)
            && let Some(owner) = self.owner(settings)
        {
            let transpose = if self.mode == Mode::Clip {
                step.semitones.clamp(-48, 48)
            } else {
                0
            };
            let octave = if self.mode == Mode::Arpeggiator {
                self.octave(settings) * 12
            } else {
                0
            };
            let key = (i32::from(owner.note.key) + transpose + octave).clamp(0, 127) as u8;
            let note = Note {
                channel: owner.note.channel,
                key,
                id: Some(GENERATED_ID),
            };
            let velocity = owner.velocity
                * if self.mode == Mode::Clip {
                    bounded(step.velocity, 0.0, 1.0, 0.0)
                } else {
                    1.0
                };
            if velocity > 0.0 {
                emit(Action::On(note, velocity));
                self.current = Some((note, owner.note));
                let gate = bounded(settings.gate, 0.01, 1.0, 0.8)
                    * if self.mode == Mode::Clip {
                        bounded(step.gate, 0.01, 1.0, 1.0)
                    } else {
                        1.0
                    };
                self.to_gate = (duration * f64::from(gate)).max(1.0) + self.to_step;
            }
        }
        self.to_step += duration;
        self.step = self.step.wrapping_add(1);
    }

    fn ordered(&self, direction: Direction) -> ([Option<Held>; HELD_KEYS], usize) {
        let mut keys = [None; HELD_KEYS];
        let mut count = 0;
        for held in self.held.iter().flatten() {
            keys[count] = Some(*held);
            count += 1;
        }
        keys[..count].sort_unstable_by_key(|h| {
            let h = h.unwrap();
            if direction == Direction::Played {
                (0u8, h.order)
            } else {
                (h.note.key, h.order)
            }
        });
        (keys, count)
    }

    fn index(&self, settings: &Settings, count: usize) -> usize {
        let total = count * settings.octaves.clamp(1, 4);
        if total == 0 {
            return 0;
        }
        let cycle = if settings.direction == Direction::UpDown && total > 1 {
            2 * total - 2
        } else {
            total
        };
        let pos = (self.step % cycle as u64) as usize;
        match settings.direction {
            Direction::Down => total - 1 - pos,
            Direction::UpDown if pos >= total => cycle - pos,
            _ => pos,
        }
    }

    fn owner(&self, settings: &Settings) -> Option<Held> {
        let (keys, count) = self.ordered(if self.mode == Mode::Clip {
            Direction::Up
        } else {
            settings.direction
        });
        if count == 0 {
            return None;
        }
        let index = if self.mode == Mode::Clip {
            0
        } else {
            self.index(settings, count) % count
        };
        keys[index]
    }

    fn octave(&self, settings: &Settings) -> i32 {
        let (_, count) = self.ordered(settings.direction);
        self.index(settings, count).checked_div(count).unwrap_or(0) as i32
    }
}

#[cfg(test)]
mod tests;

/// Apply a sequencer event to the same renderer used for direct MIDI input.
pub fn dispatch(
    renderer: &mut crate::oversample::Renderer,
    settings: &crate::synth::Settings,
    action: Action,
    mut ended: impl FnMut(Note),
) {
    let mut notify = |note| {
        if !generated(note) {
            ended(note);
        }
    };
    match action {
        Action::On(note, velocity) => renderer.note_on(note, velocity, settings, notify),
        Action::Off(note, choke) => renderer.note_off(note, choke, settings, notify),
        Action::AllOff(channel, choke) => {
            // Renderer exposes note operations; channel-wide release uses the
            // same method on both oversampling paths.
            renderer.all_off(channel, choke, settings, notify);
        }
        Action::End(note) => notify(note),
        Action::Reset => {
            for channel in 0..16 {
                renderer.all_off(channel, true, settings, &mut notify);
            }
        }
    }
}

impl Sequencer {
    /// Render up to the next event boundary, preserving separate effects and direct buses.
    /// The callback receives the offset within this slice.
    pub fn render_routed(
        &mut self,
        renderer: &mut crate::oversample::Renderer,
        context: crate::synth::RenderContext<'_>,
        settings: &Settings,
        output: (&mut [f32], &mut [f32]),
        direct: (&mut [f32], &mut [f32]),
        mut ended: impl FnMut(usize, Note),
    ) {
        let (left, right) = output;
        let (direct_left, direct_right) = direct;
        let mut at = 0;
        while at < left.len() {
            self.fire(settings, context.rate, context.tempo_bpm, |action| {
                dispatch(renderer, context.settings, action, |note| ended(at, note));
            });
            let frames = self.frames_until_event().min(left.len() - at).max(1);
            let end = at + frames;
            renderer.render_routed(
                context,
                (&mut left[at..end], &mut right[at..end]),
                (&mut direct_left[at..end], &mut direct_right[at..end]),
                |note| {
                    if !generated(note) {
                        ended(end - 1, note);
                    }
                },
            );
            self.advance(frames);
            at = end;
        }
    }

    /// Render up to the next event boundary without quantizing events to the
    /// host's block size. The callback receives the offset within this slice.
    pub fn render(
        &mut self,
        renderer: &mut crate::oversample::Renderer,
        context: crate::synth::RenderContext<'_>,
        settings: &Settings,
        left: &mut [f32],
        right: &mut [f32],
        mut ended: impl FnMut(usize, Note),
    ) {
        let mut at = 0;
        while at < left.len() {
            self.fire(settings, context.rate, context.tempo_bpm, |action| {
                dispatch(renderer, context.settings, action, |note| ended(at, note));
            });
            let frames = self.frames_until_event().min(left.len() - at).max(1);
            renderer.render(
                context,
                (&mut left[at..at + frames], &mut right[at..at + frames]),
                |note| {
                    if !generated(note) {
                        ended(at + frames - 1, note);
                    }
                },
            );
            self.advance(frames);
            at += frames;
        }
    }
}
