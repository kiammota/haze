// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Built-in themes, `.flstheme` files in `themes/` (parsed by `FlTheme::parse`). They colour either skin.
// spec: ui/theme-presets.md
//
// Settings lists these themes and any themes explicitly saved by the user.

macro_rules! presets {
    ($($name:literal),* $(,)?) => {
        /// (name, theme text), dark themes first.
        pub const PRESETS: &[(&str, &str)] = &[$(($name, include_str!(concat!("../themes/", $name, ".flstheme"))),)*];
    };
}

presets!("Moos", "Citrus", "Salamander", "Cobalt", "Spearmint");

/// Identify former bundled themes in saved preferences without retaining their palettes.
/// User-created themes with different colours remain untouched.
pub fn is_retired(text: &str) -> bool {
    if crate::FlTheme::parse(text)
        .colors
        .as_deref()
        .is_some_and(|c| c.eq_ignore_ascii_case("lemon"))
    {
        return true;
    }
    let mut lines: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with('#')
                && !line
                    .split_once('=')
                    .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("OverrideClips"))
        })
        .collect();
    lines.sort_unstable();
    let mut hash = 0xcbf29ce484222325u64;
    for line in lines {
        for byte in line.bytes().chain(std::iter::once(b'\n')) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
        }
    }
    const RETIRED: &[u64] = &[
        0x13b0ddb25f74a019, // Afterlight
        0x1a0b4e68e01ce22b, // Apricot
        0x8ab78295e8aa75cf, // Blueshift
        0x2e37b63a28a63b70, // Charcoal
        0xb2edb3bc262edb27, // Cinnamon Light
        0x80a6067a3dd29341, // Cinnamon
        0x4c5fe015e9ea87a1, // Dragonfruit
        0x7111fd956ec39e22, // Frost
        0xc661314512b8e313, // Graphite
        0x454dfef8e54d923f, // Jade
        0x9925b3b8f11cf56c, // Kiwi
        0xb25eb36e16c6c90e, // Lagoon
        0x28d2113b41351ddd, // Low Profile
        0x1226453cc10a59d8, // Mango
        0x952e0ff0403ebf4d, // Moss Light
        0xead29d5bfe68a2b8, // Orchid
        0xd695111c25770987, // Persimmon
        0x937d772b810fcaf7, // Raspberry
        0x16e76ed4e9b38d92, // Velour
    ];
    RETIRED.contains(&hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FlTheme;

    #[test]
    fn retired_and_custom_themes_are_distinguished() {
        assert!(is_retired(&format!(
            "{}HazeColors=Lemon\n",
            crate::fl::DARK_TEXT
        )));
        let old = r#"Hue=0
Saturation=0
Lightness=-153
Contrast=-8
Text=0
Selected=11463749
Highlight=-12480770
Mute=378495
Option=-14722580
StepEven=-12764879
StepOdd=-13155237
Lightmode=1
OverrideClips=0
TextColor=-4011828
Meter0=-12262223
Meter1=-12199786
Meter2=-11942401
Meter3=-11940122
Meter4=-13011725
Meter5=-14057992
PRGridback=5717552
PRGridCustom=0
PRGridContrast=100
PLGridback=4474686
PLGridCustom=0
PLGridContrast=100
EEGridback=5719864
EEGridCustom=0
EEGridContrast=100
BackColor=-16382458
"#;
        assert!(is_retired(old));
        assert!(is_retired(&crate::fl::set_key(old, "OverrideClips", "1")));
        assert!(!is_retired(crate::fl::DARK_TEXT));
        for (_, text) in PRESETS {
            assert!(!is_retired(text));
        }
        assert!(!is_retired("Hue=17\nSelected=12345\n"));
    }

    /// Every built-in theme parses, none is the stock Dark theme (each is its own colours), and all differ.
    #[test]
    fn presets_parse_and_differ() {
        assert_eq!(
            PRESETS.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
            ["Moos", "Citrus", "Salamander", "Cobalt", "Spearmint"]
        );
        let themes: Vec<FlTheme> = PRESETS.iter().map(|(_, t)| FlTheme::parse(t)).collect();
        for (th, (name, _)) in themes.iter().zip(PRESETS) {
            assert!(
                th.selected.is_some() && th.highlight.is_some() && th.text_color.is_some(),
                "{name}"
            );
            assert!(!th.is_stock(), "{name}");
        }
        for i in 0..themes.len() {
            for j in i + 1..themes.len() {
                assert_ne!(themes[i], themes[j], "{} {}", PRESETS[i].0, PRESETS[j].0);
            }
        }
    }
}
