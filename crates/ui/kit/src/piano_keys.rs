// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Physical piano-key colors shared by the editors.
//!
//! Key faces stay neutral and independent of the application theme. Root and
//! sounding notes are indicated by separate narrow marks on the faces.

use crate::Color;

/// Natural-key shading, from the light to the shaded edge.
pub const WHITE_LIGHT: Color = Color::rgb(0xe5e5e5);
pub const WHITE_SHADE: Color = Color::rgb(0xd0d0d0);
/// Sharp-key shading, from the light to the shaded edge.
pub const BLACK_LIGHT: Color = Color::rgb(0x393939);
pub const BLACK_SHADE: Color = Color::rgb(0x242424);
pub const WHITE_EDGE: Color = Color::rgb(0x9a9a9a);
pub const BLACK_EDGE: Color = Color::rgb(0x171717);
pub const WHITE_LABEL: Color = Color::rgb(0x414141);
pub const BLACK_LABEL: Color = Color::rgb(0xd6d6d6);
/// Interaction marks never replace the physical key face.
pub const ROOT_MARK: Color = Color::rgb(0xe3a039);
pub const ACTIVE_MARK: Color = Color::rgb(0x27b684);
/// Darker marks retain contrast on natural keys.
pub const ROOT_MARK_ON_WHITE: Color = Color::rgb(0x9b5d0d);
pub const ACTIVE_MARK_ON_WHITE: Color = Color::rgb(0x16805f);

/// Select a mark that contrasts with the corresponding physical key.
pub fn marks(black: bool) -> (Color, Color) {
    if black {
        (ROOT_MARK, ACTIVE_MARK)
    } else {
        (ROOT_MARK_ON_WHITE, ACTIVE_MARK_ON_WHITE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color) -> f32 {
        let linear = |v: u8| {
            let s = f32::from(v) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn physical_keys_are_neutral_and_labels_and_marks_are_readable() {
        for color in [
            WHITE_LIGHT,
            WHITE_SHADE,
            BLACK_LIGHT,
            BLACK_SHADE,
            WHITE_EDGE,
            BLACK_EDGE,
        ] {
            assert_eq!((color.r, color.g), (color.g, color.b));
        }
        for (face, label, black) in [
            (WHITE_SHADE, WHITE_LABEL, false),
            (BLACK_LIGHT, BLACK_LABEL, true),
        ] {
            assert!(contrast(face, label) >= 4.5);
            let (root, active) = marks(black);
            assert!(contrast(face, root) >= 3.0);
            assert!(contrast(face, active) >= 3.0);
        }
    }
}
