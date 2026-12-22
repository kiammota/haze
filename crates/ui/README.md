# `ui` (`crates/ui`)

## Layered Architecture

Haze's UI is organized into four focused crates with strict one-way dependencies (`theme` → `kit` (`ui`) → `shell` ← `app`), separating visual styling, rendering/widgets, native window-system services, and DAW workflows:

| Layer / Crate | Responsibilities | Does NOT depend on |
|---|---|---|
| [`theme/`](./theme) | Semantic color palettes, `Style` (`borderless`/`bordered`), `InteractionMetrics`, `AnimationTimings`, `LedPalette`, built-in presets, `.flstheme` parser | Rendering, windowing, audio, project model |
| [`kit/`](./kit) (`ui`) | Backend-independent `Canvas`, geometry/DPI snapping (`geom`), damage tracking (`damage`), vector shapes (`shapes`), text/icons (`canvas_text`, `typography`), layers/sprites (`layer`), CPU/GPU (`wgpu`) renderers, and canonical widget painters (`kit::*`) | Windowing/OS services, DAW session/project state |
| [`shell/`](./shell) | Native window-system services (Wayland, X11, Win32, AppKit), explicit `PlatformCapabilities`, clipboard, file D&D, semantic cursors, display/DPI queries, plugin window embedding | Rendering, theme, DAW application state |
| [`app/`](./app) | DAW views (Playlist, Piano Roll, Channel Rack, Mixer, Browser, Settings, Toolbar), hit-testing, input routing, undo/redo, detached MDI windows, event-driven frame scheduling, and non-blocking `session`/`engine` integration | Direct GPU/OS rendering details |

## Event-Driven Lifecycle

The UI does not run an unconditional render loop when idle:
1. **Idle sleep**: When `App::needs_schedule()` is `false` (no active playback, meters, animations, pending `ui_events`, or surface damage), the event loop rests in `ControlFlow::Wait`.
2. **Wake diagnostics**: Use `App::wake_reasons()` (`WakeReasons`) or `App::idle_wake_diagnostics()` to inspect which subsystem is requesting scheduled ticks.
3. **Localized invalidation**: Views mark dirty regions via `damage_rect` / `damage_band`, coalesced through `ui::damage::{add_damage, rect_minus, MAX_DAMAGE_RECTS}` so only changed areas repaint.
4. **UI ↔ Audio isolation**: Parameter edits and commands flow through `session` / lock-free queues; visual telemetry (`peaks`, `AudioDiagnostics`) is polled only while playback or meters are active, never blocking the real-time audio thread.

## Contributing

- **Adding or reusing a widget**: Check `kit/src/kit/{state,buttons,controls,scroll,chrome,menu,waveform,eq,inst,lemon}.rs` first. Widgets are pure painters (`kit::<widget>(canvas, palette, ..., State)`) styled exclusively via `theme` tokens (`Palette`, `LedPalette`, `Style`, `METRICS`).
- **Adding a platform capability**: Expose it via `shell::display::PlatformCapabilities` and implement per-OS adapters under `shell/src/platform/{linux,macos,windows}.rs`.
- **Testing**:
  ```bash
  cargo test -p theme
  cargo test -p ui
  cargo test -p shell
  cargo test -p app
  ```
