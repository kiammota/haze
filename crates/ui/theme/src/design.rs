// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Citrus shape language and plugin brand palette.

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
    pub const CITRUS: Style = Style { radius: 3.0, radius_small: 2.5, radius_panel: 4.0, borderless: true };

    pub fn borderless(&self) -> bool {
        self.borderless
    }
}

impl Default for Style {
    fn default() -> Self {
        Style::CITRUS
    }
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
        let th = FlTheme::parse("Hue=120\nSaturation=60\nLightness=-90\nContrast=0\nSelected=16744576\n");
        assert_eq!(palette(Some(&th)), fl::palette(&th));
    }
}
