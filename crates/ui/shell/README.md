# `shell` (`ui/shell`)

## Overview

`shell` provides platform-neutral window-system services completely decoupled from rendering (`kit`), styling (`theme`), and DAW state (`app`).

## Architecture & Backend Contract

- `display.rs` — `Backend` (`Windows`, `MacOS`, `X11`, `Wayland`, `Unknown`) and explicit `PlatformCapabilities` (`for_window`, `for_backend`) modeling platform differences (global window/cursor positioning, cursor warp/capture, plugin embedding, fractional scaling, multi-monitor) rather than forcing a lowest common denominator.
- `platform/` — Per-OS adapters (`linux.rs` + `display_probe.rs` + `wayland_warp.rs`, `macos.rs`, `windows.rs`) behind the shared functions in `platform/mod.rs`.
- `cursor/`, `clipboard.rs`, `file_transfer.rs`, `embedding.rs`, `events.rs`, `input.rs`, `surface.rs`, `window.rs` — Portable services for semantic cursors, clipboard, drag-and-drop, plugin window embedding, and input translation.

## Implementing or Extending a Backend

1. Expose any platform-dependent capability on `PlatformCapabilities` in `display.rs`.
2. Implement the native path inside `platform/{linux,macos,windows}.rs` without leaking OS types into `kit` or `app`.
3. Add policy/contract tests using `PlatformCapabilities::for_backend(...)` so behavior stays verifiable without a live display server.

```bash
cargo test -p shell
```
