# `theme` (`ui/theme`)

## Overview

`theme` is the zero-dependency styling foundation of Haze's UI. It defines semantic color palettes, shape language, interaction/animation tokens, built-in presets, and the FL Studio `.flstheme` parser.

## Modules

- `lib.rs` — `Color`, `Palette`, HSL/contrast adjustment model, and serialization.
- `design.rs` — `Style` (radii, `borderless` mode), `InteractionMetrics` (magnetic pitch detent thresholds), `AnimationTimings`, `LedPalette` (`SWITCH`, `SETTINGS`), and the `lemon` plugin palette.
- `fl.rs` — `.flstheme` parser, color-role mapping, and wallpaper extraction.
- `presets.rs` — Built-in theme presets.
- `waves.rs` — Waveform gradient stops and frequency-band color mixing.

## Testing

```bash
cargo test -p theme
```
