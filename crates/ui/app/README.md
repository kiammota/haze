# `app` (`ui/app`)

## Overview

`app` composes Haze's complete DAW interface on top of `theme`, `ui` (`kit`), and `shell`, coordinating user interactions with `project/session` and `audio/engine`.

## Architecture

- `app/core/` — Application bootstrap, lifecycle, theme wiring, and top-level `State`.
- `app/frame/` — Event-driven frame orchestration: localized damage (`damage.rs`, backed by `ui::damage`), invalidation (`invalidation.rs`), hit-testing (`hit_test.rs`), painting (`paint.rs`), scheduling (`schedule.rs`), and wake diagnostics (`updates.rs` with `WakeReasons` / `needs_schedule()`).
- `app/input/` — Pointer, mouse, wheel, keyboard, drag, selection, and cursor routing.
- `app/actions/`, `app/services/`, `app/windows/` — Command dispatch, project I/O, background async updates, and docked/detached MDI windows.
- `views/` — DAW views (Playlist/Arranger, Piano Roll, Channel Rack, Mixer, Browser, Toolbar, Settings, Tapper, Strum, Dialogs) built over canonical `ui::kit::*` controls, `ui::Canvas::text_aligned`, and shared view helpers (`views::action_button`).

## Event-Driven & Performance Guidelines

- Never add unconditional timers or per-frame redraws when idle; inspect `App::wake_reasons()` if CPU usage rises at rest.
- Avoid per-frame heap allocations in `take_damage` and `motion_tick` (iterate `motion.damage()` in place).
- Invalidate only affected regions (`damage_rect` / `damage_win` / `damage_band`) instead of full-frame `invalidate()` whenever possible (capturing prior bounds before window auto-resizes).
- Reuse canonical `ui::kit` painters (`button`, `knob`, `led`, `led_switch`, `scrollbar`, `tooltip`) and `Canvas::text_aligned` instead of defining ad-hoc view-local controls.
- Keep audio interaction non-blocking via `session` commands and lock-free `ui_events` notifications.

```bash
cargo test -p app
```
