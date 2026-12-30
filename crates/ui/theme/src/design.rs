// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Citrus shape language, semantic interaction/animation tokens, and plugin brand palette.

use crate::fl::{self, FlTheme};
use crate::Palette;

/// Shape language of the Citrus UI. Sizes that affect layout are not here.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Corner radius of buttons, boxes and combos.
    pub radius: f32,
    /// Corner radius of small parts (steps, slots, LEDs, notes).
    pub radius_small: f32,
    /// Corner radius of panels, popups and floating windows.
    pub radius_panel: f32,
    /// When true, decorative component borders are omitted in favour of tonal separation.
    pub borderless: bool,
}

impl Style {
    pub const CITRUS: Style = Style {
        radius: 3.0,
        radius_small: 2.5,
        radius_panel: 4.0,
        borderless: true,
    };

    pub fn borderless(&self) -> bool {
        self.borderless
    }
}

impl Default for Style {
    fn default() -> Self {
        Style::CITRUS
    }
}

/// Canonical pointer-interaction thresholds shared across controls (detents, magnetic holds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InteractionMetrics {
    /// Pitch drag hold window around semitone boundaries (in cents).
    pub magnetic_pitch_hold_cents: f32,
    /// Pitch drag catch edge beyond the hold window (in cents).
    pub magnetic_pitch_edge_cents: f32,
}

impl InteractionMetrics {
    pub const DEFAULT: Self = Self {
        magnetic_pitch_hold_cents: 30.0,
        magnetic_pitch_edge_cents: 48.0,
    };
}

/// Canonical animation decay and transition timings (in seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationTimings {
    /// Signal LED attack/decay time constant.
    pub signal_light_tau_secs: f32,
}

impl AnimationTimings {
    pub const DEFAULT: Self = Self {
        signal_light_tau_secs: 0.06,
    };
}

/// Semantic colour stops (raw hex tokens resolved through `Palette::s` / `Palette::h`) for round LED switches.
///
/// Centralizing these stops avoids duplicating hardcoded hex literals across dialog/tool views while
/// preserving each variant's exact visual appearance under theme adjustments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedPalette {
    pub bezel: u32,
    pub on_outer: u32,
    pub on_inner: u32,
    pub on_spec: u32,
    pub off_outer: u32,
    pub off_hover: u32,
    pub off_inner: u32,
}

impl LedPalette {
    /// Tool/dialog switch LED (Tapper, Strum, etc.).
    pub const SWITCH: Self = Self {
        bezel: 0x16191a,
        on_outer: 0xe8461c,
        on_inner: 0xff6a35,
        on_spec: 0xffc2a0,
        off_outer: 0x33373a,
        off_hover: 0x464a4d,
        off_inner: 0x2a2d30,
    };

    /// Settings page checkbox LED.
    pub const SETTINGS: Self = Self {
        bezel: 0x141516,
        on_outer: 0x952b15,
        on_inner: 0xf09672,
        on_spec: 0xffd2bc,
        off_outer: 0x58595a,
        off_hover: 0x6a6c6e,
        off_inner: 0x36393a,
    };
}

/// Semantic colour stops for the canonical playhead asset (head bevel, beam, directional glow, and sweep shader).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayheadPalette {
    /// Upper crown of the downward-pointing playhead head.
    pub head_top: u32,
    /// Primary amber-gold body of the playhead head and beam.
    pub head_mid: u32,
    /// Deeper amber lower bevel and base of the beam.
    pub head_tip: u32,
    /// Specular highlight along the top crown and animated shader sweep peak.
    pub specular: u32,
    /// Warm amber-orange directional glow halo trailing the beam.
    pub glow: u32,
    /// Crisp dark outline around the playhead head.
    pub rim: u32,
    /// Soft contrast shadow flanking the core beam and head.
    pub shadow: u32,
}

impl PlayheadPalette {
    pub const DEFAULT: Self = Self {
        head_top: 0xffd85e,
        head_mid: 0xf2a92e,
        head_tip: 0xd87c18,
        specular: 0xfff3bd,
        glow: 0xe89030,
        rim: 0x14110d,
        shadow: 0x090b0d,
    };
}

/// The Lemon brand palette used by stock plugin editors.
pub mod lemon {
    use crate::Color;
    /// Main colour (pale yellow): "on" controls, selection, the playhead, lit steps.
    pub const MAIN: Color = Color::rgb(0xffe066);
    /// Highlight: the bright top of lit controls, hover on lit controls, selected notes.
    pub const HIGHLIGHT: Color = Color::rgb(0xfff1b8);
    /// Dark: the main surface (toolbar).
    pub const DARK: Color = Color::rgb(0x3b3b3b);
    /// Dark highlight: raised faces on hover, hairlines, knob tracks.
    pub const DARK_HIGHLIGHT: Color = Color::rgb(0x666666);
    /// Coloured dark: glyphs and text on lemon, unlit LEDs, hovered menu rows.
    pub const COLORED_DARK: Color = Color::rgb(0x473900);
    /// In-between: a darker lemon for edges of lit controls and meter bodies.
    pub const DEEP: Color = Color::rgb(0xc9a92c);
    /// Text on the greys.
    pub const TEXT: Color = Color::rgb(0xececec);
}

/// The palette coloured by `theme` (a `.flstheme`). None leaves the default Citrus palette.
pub fn palette(theme: Option<&FlTheme>) -> Palette {
    let mut p = match theme {
        Some(th) => fl::palette(th),
        None => Palette::default(),
    };
    p.wallpaper = theme.and_then(fl::wallpaper);
    p
}

/// Citrus's own colours as theme text: where Settings ▸ Theme ▸ Adjustments start with no theme applied.
pub fn default_text() -> String {
    fl::DARK_TEXT.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_text_is_citrus_stock_dark() {
        assert!(FlTheme::parse(&default_text()).is_stock());
    }

    #[test]
    fn citrus_palette_matches_fl_theme() {
        assert_eq!(palette(None), Palette::default());
        let th = FlTheme::parse(
            "Hue=120\nSaturation=60\nLightness=-90\nContrast=0\nSelected=16744576\n",
        );
        assert_eq!(palette(Some(&th)), fl::palette(&th));
    }

    #[test]
    fn interaction_and_led_tokens_are_well_formed() {
        let m = InteractionMetrics::DEFAULT;
        assert!(m.magnetic_pitch_hold_cents > 0.0);
        assert!(m.magnetic_pitch_edge_cents > m.magnetic_pitch_hold_cents);
        const { assert!(AnimationTimings::DEFAULT.signal_light_tau_secs > 0.0) };
        assert_ne!(LedPalette::SWITCH.on_outer, LedPalette::SWITCH.off_outer);
        assert_ne!(
            LedPalette::SETTINGS.on_outer,
            LedPalette::SETTINGS.off_outer
        );
        assert_ne!(
            PlayheadPalette::DEFAULT.head_top,
            PlayheadPalette::DEFAULT.rim
        );
    }
}
