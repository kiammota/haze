// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Canonical widget interaction state, shared metrics, and tonal colour derivation.

use theme::{Color, Palette};

/// Interaction state of a control. `on` (latched / active) is separate from the pointer state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct State {
    pub hover: bool,
    pub pressed: bool,
    pub on: bool,
    pub disabled: bool,
}

impl State {
    pub const NORMAL: State = State {
        hover: false,
        pressed: false,
        on: false,
        disabled: false,
    };
    pub fn hover(hover: bool) -> State {
        State {
            hover,
            ..State::NORMAL
        }
    }
    pub fn new(hover: bool, pressed: bool, on: bool) -> State {
        State {
            hover,
            pressed,
            on,
            disabled: false,
        }
    }
    pub fn with_on(self, on: bool) -> State {
        State { on, ..self }
    }
    pub fn with_disabled(self, disabled: bool) -> State {
        State { disabled, ..self }
    }
}

/// Shared measurements (logical px). One place to retune the whole UI.
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    /// Corner radius of buttons, boxes and combos.
    pub radius: f32,
    /// Corner radius of small parts (steps, slots).
    pub radius_small: f32,
    /// Lightening of a face on hover (`Color::shade` amount).
    pub hover_lift: f32,
    /// Darkening of a face while pressed.
    pub press_sink: f32,
    /// Window title bar height.
    pub title_h: f32,
    /// Scroll bar thickness.
    pub scrollbar: f32,
    /// Minimum scroll bar thumb length.
    pub thumb_min: f32,
}

pub const METRICS: Metrics = Metrics {
    radius: 3.0,
    radius_small: 2.5,
    hover_lift: 0.08,
    press_sink: -0.06,
    title_h: 23.0,
    scrollbar: 10.0,
    thumb_min: 16.0,
};

/// Face colour of a neutral (surface) control for a state.
pub fn face(base: Color, st: State) -> Color {
    let m = METRICS;
    let c = if st.pressed {
        base.shade(m.press_sink)
    } else if st.hover {
        base.shade(m.hover_lift)
    } else {
        base
    };
    if st.disabled {
        c.mix(base, 0.5).shade(-0.1)
    } else {
        c
    }
}

/// Glyph / label colour for a state on a neutral face.
pub fn ink(t: &Palette, st: State) -> Color {
    if st.disabled {
        t.text_faint
    } else if st.on || st.pressed {
        t.on_glyph
    } else if st.hover {
        t.tx(0xffffff)
    } else {
        t.glyph
    }
}
