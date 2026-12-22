# `ui` (`ui/kit`)

## Overview

`ui` (`crates/ui/kit`) provides Haze's backend-independent 2D `Canvas`, damage tracking, typography, icons, CPU/GPU (`wgpu`) renderers, and canonical themed widget painters.

## Module Map

### Core Canvas & Primitives (`kit/src/`)
- `lib.rs` — Core `Canvas` struct, viewport/clip/region orchestration, and GPU draw-list capture (`DrawList`).
- `raster.rs` — CPU software rasterizer: anti-aliased path coverage caching, vertical/radial fills, and SSE2/scalar pixel blending.
- `geom.rs` — `Rect`, DPI-aware pixel snapping (`snap_span`, `inner_rect`), pixel-shift helpers, and magnetic detent math (`magnetic_pitch`, `magnetic_detent`).
- `damage.rs` — Backend-independent dirty-region coalescing (`DamageState`, `add_damage`, `rect_minus`, `MAX_DAMAGE_RECTS`).
- `shapes.rs` — Vector shapes, rounded rectangles, arcs, polylines, polygons, and gradient fills.
- `canvas_text.rs`, `text.rs`, `text_sw.rs`, `typography/` — Unicode text shaping, line metrics, aligned labels (`TextAlign`, `Canvas::text_aligned`), Tabler icons, and glyph coverage blitting.
- `image.rs` — PNG decoding, filtered image blitting, resampling, and XRGB present-buffer copies.
- `layer.rs` — Off-screen opacity `Layer` and `Sprite` compositing for animations.
- `gpu/` — `wgpu` GPU renderer (`context`, `surface`, `pipelines`, `buffers`, `textures`, `renderer`, `shaders`).
- `visualization/` — Waveform, spectrum, spectrogram, and plot renderers.

### Canonical Widget Kit (`kit/src/kit/`)
- `state.rs` — `State`, `Metrics`, `METRICS`, tonal `face`/`ink` helpers.
- `buttons.rs` — `button`, `icon_button`, `flat_button`, `arrow_button`, `scroll_arrow_button`, `raised`, `sunken`, `bordered`, `Dir`, `chevron`, `triangle`, `spin_mark`.
- `controls.rs` — `combo`, `value_box`, `pill`, `led`, `led_level`, `led_switch` (backed by `theme::design::LedPalette`), `signal_light`, `KnobLook`, `knob`, `fader_handle`, `tick`, `cross`, `focus_frame`.
- `scroll.rs` — `thumb`, `scrollbar`, `scroll_thumb`, `scroll_arrow`, high-visibility scrollbar mode.
- `chrome.rs` — `title_bar`, `float_frame`, `popup`, `row_highlight`, `tooltip`, `window_buttons`.
- `menu.rs`, `waveform.rs`, `eq.rs`, `inst.rs`, `lemon.rs` — Domain-specific composite painters.

## Creating or Reusing a Widget

1. Keep widgets as pure painters taking `(&mut Canvas, &Palette, ..., State)` with zero application-state coupling.
2. Derive all colors from `theme::Palette` / `theme::design::*` tokens and sizes from `METRICS`; never hardcode raw hex colors or magic sensitivities.
3. Prefer `Canvas::text_aligned` with `TextAlign` over ad-hoc view-local label positioning helpers.
4. Re-export new shared primitives from `kit/src/kit.rs` and add headless unit tests where possible.

```bash
cargo test -p ui
```
