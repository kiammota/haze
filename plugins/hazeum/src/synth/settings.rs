// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Copyable synthesis settings shared by the host and voice renderer.

use crate::{filter, matrix, modulation};

#[derive(Clone, Copy, Debug)]
pub struct OscillatorExtras {
    pub enabled: bool,
    pub octave: i32,
    pub semitone: i32,
    pub fine: f32,
    pub level: f32,
    pub pan: f32,
    pub table: usize,
    pub random_phase: f32,
    pub blend: f32,
}

impl Default for OscillatorExtras {
    fn default() -> Self {
        Self {
            enabled: true,
            octave: 0,
            semitone: 0,
            fine: 0.0,
            level: 1.0,
            pan: 0.0,
            table: 0,
            random_phase: 0.0,
            blend: 1.0,
        }
    }
}

/// B and C retain the parameter contract of the original oscillator B patch.
#[derive(Clone, Copy, Debug)]
pub struct OscillatorBSettings {
    pub enabled: bool,
    pub octave: i32,
    pub semitone: i32,
    pub fine: f32,
    pub phase: f32,
    pub level: f32,
    pub pan: f32,
    pub unison: usize,
    /// Cents on either side of the center pitch.
    pub detune: f32,
    pub spread: f32,
    pub table: usize,
    pub follow_position: bool,
    pub position: f32,
    pub random_phase: f32,
    pub blend: f32,
}

impl Default for OscillatorBSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            octave: 0,
            semitone: 0,
            fine: 0.0,
            phase: 0.0,
            level: 0.2,
            pan: 0.0,
            unison: 1,
            detune: 12.0,
            spread: 0.5,
            table: 0,
            follow_position: true,
            position: 0.0,
            random_phase: 0.0,
            blend: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubShape {
    #[default]
    Sine,
    Triangle,
    Saw,
    Square,
}

impl SubShape {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Triangle,
            2 => Self::Saw,
            3 => Self::Square,
            _ => Self::Sine,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SubSettings {
    pub shape: SubShape,
    pub octave: i32,
    pub phase: f32,
    pub pan: f32,
}

impl Default for SubSettings {
    fn default() -> Self {
        Self {
            shape: SubShape::Sine,
            octave: -1,
            phase: 0.0,
            pan: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VoiceMode {
    #[default]
    Poly,
    Mono,
    Legato,
}

impl VoiceMode {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Mono,
            2 => Self::Legato,
            _ => Self::Poly,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    // A's original controls remain the source of its position and unison settings.
    pub position: f32,
    pub unison: usize,
    pub detune: f32,
    pub spread: f32,
    pub phase: f32,
    pub sub: f32,
    pub noise: f32,
    pub level: f32,
    pub modulation: modulation::Settings,
    pub warp2: modulation::WarpSettings,
    pub matrix: matrix::Settings,
    pub filter: filter::Settings,
    pub voice_mode: VoiceMode,
    pub glide: f32,
    pub osc_a: OscillatorExtras,
    pub osc_b: OscillatorBSettings,
    pub osc_c: OscillatorBSettings,
    pub sub_settings: SubSettings,
    pub noise_pan: f32,
    /// Source modes are independent of the oscillators' pitch and mixer controls.
    pub sources: [crate::sources::SourceSettings; 3],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            position: 0.0,
            unison: 1,
            detune: 12.0,
            spread: 0.5,
            phase: 0.0,
            sub: 0.0,
            noise: 0.0,
            level: 0.2,
            modulation: Default::default(),
            warp2: Default::default(),
            matrix: Default::default(),
            filter: Default::default(),
            voice_mode: VoiceMode::Poly,
            glide: 0.0,
            osc_a: Default::default(),
            osc_b: Default::default(),
            osc_c: Default::default(),
            sub_settings: Default::default(),
            noise_pan: 0.0,
            sources: [Default::default(); 3],
        }
    }
}
