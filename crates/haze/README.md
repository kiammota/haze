# `haze`

The desktop entry-point crate that boots Haze, owns native windows and the event loop, connects platform services (audio/MIDI backends, clipboard, file transfers, plugin editor frames), and coordinates rendering with `app` and `session`.

## Architecture & Module Responsibilities

```text
src/
├── main.rs                 Process entry point: display init, hazelog, isolated plugin worker dispatch
├── runtime/
│   ├── mod.rs              `Runtime` state, `winit::ApplicationHandler`, event-loop `step()` & idle cache trim
│   ├── bootstrap.rs        CLI/helper-process routing, deterministic startup sequence, and orderly shutdown
│   ├── config.rs           Runtime constants, cache/queue retention limits, and env flags
│   ├── wake.rs             Coalesced cross-thread UI wake gate (`wake_ui`) and Unix `SIGINT`/`SIGTERM` handler
│   ├── threads.rs          Lock-free supervision for auxiliary non-real-time threads (naming, panic isolation, stats)
│   ├── diagnostics.rs      Startup stage profiler, frame/wake telemetry (`OS_FRAMES`), and OS RSS sampling
│   ├── window.rs           Main window attributes, cached app icon, insets/border, `Grab`, viewport & rendering
│   ├── input.rs            Pointer, touch, keyboard, cursor lock, bounded async clipboard, and file transfer
│   ├── detached.rs         Detached native windows (`Options ▸ Detached`), cross-window drag, and painting
│   └── screenshot.rs       Offscreen `--screenshot` and `OS_BENCH` CLI mode
├── gfx/                    Frame scheduler, monitor sync, bounded damage tracker, resource accounting, softbuffer/Linux GPU
├── frames/                 Native plugin editor frames (`win32`, `x11`, `cocoa`, coalesced `hyprland` IPC)
├── cursor_assets.rs        Native editing tool cursors (single-pixmap rasterization)
├── menu_bar.rs             (macOS) Native AppKit menu bar
├── plugin_rebuild.rs       Dev-only `cargo run --release` plugin packager
├── window_check.rs         (macOS) Plugin editor frame geometry check CLI
└── winit_keys.rs           Platform key translation
```

## Startup & Shutdown Lifecycle

1. **Process Entry (`main.rs`)**: Initializes Linux display environment and `hazelog`. If launched as an isolated plugin worker (`host::isolation::is_worker()`), registers CLAP/VST2/VST3 adapters and exits after `worker_main`.
2. **Bootstrap (`runtime/bootstrap.rs`)**:
   - Dispatches short-lived helper modes (`plugin_scan`, `fl-native` check, macOS `--plugin-window-check`) before creating any UI or mixing threads.
   - Migrates legacy settings, installs panic logging, and starts the audio mixing thread pool (`mix_threads::start`).
   - Dispatches headless CLI modes (`--render`, `--screenshot`, `--serve`).
   - Builds the `winit::EventLoop`, wires all cross-thread wakers to the single coalesced `wake::wake_ui` gate, and launches the supervised Linux sound-server heal task.
   - Constructs `App`, restores startup project and window layout, starts optional control plane, initializes MIDI I/O, and enters `event_loop.run_app`.
3. **First Window & Frame (`runtime/mod.rs::resumed` → `window::render_main_window`)**:
   - Creates the main window first (no legacy splash screen or child process), then registers tool cursors, initializes graphics (`LinuxGpu` with `softbuffer` fallback on Linux; `softbuffer` on Windows/macOS), attaches clipboard/file-transfer bridges, and starts plugin loading.
4. **Orderly Shutdown (`exiting` → `bootstrap::shutdown`)**:
   - Finishes recovery state, persists main and detached window layouts, and writes a backup on Unix signals if unsaved changes exist.
   - If a contained plugin crash tripped `host::guard`, exits immediately without unloading plugin libraries.
   - Otherwise drops `Runtime` on the UI thread (releasing windows, canvases, surfaces, and plugin instances), runs `plugins::sweep_retired()`, and optionally relaunches if `restart_requested` is set.

## Resource Ownership & Memory Policies

- **Tracked vs. OS Memory**: `gfx::ResourceManager` tracks runtime-owned graphics buffers separately (`main_canvas_bytes`, `main_surface_bytes`, `gpu_texture_bytes`, `detached_canvas_bytes`, `detached_surface_bytes`) against a 256 MiB warning budget, while `runtime::diagnostics::process_rss_bytes` queries OS resident memory on demand (Linux `/proc/self/statm`, Windows `K32GetProcessMemoryInfo`, macOS `getrusage`).
- **Resize Stability**: `LinuxGpu::present` skips border buffer allocation when `inset == (0, 0, 0, 0)`, avoiding transient full-frame RGBA allocations during window resizes.
- **Idle Trimming**: After 120 seconds without user interaction (`CACHE_IDLE_TRIM_DELAY`), `Runtime::trim_idle_caches` trims `Canvas` caches, detached canvas caches, `DamageTracker`, `ResourceManager` scratch vectors, and cross-window drag buffers. Background audio/plugin `user_event` wakes do not reset the idle trim timer.
- **Bounded Structures**: `DamageTracker` collapses into a single bounding rectangle above 32 disjoint dirty rects; `pending_paste` is capped at 16 entries (`MAX_PENDING_PASTE`); Hyprland plain-window address tracking prunes closed windows against live clients.

## Concurrency Model & Real-Time Audio Constraints

- **UI Thread**: Owns `Runtime`, `App`, winit windows, `Canvas`, `GraphicsBackend`, and `NativeFrames`. Strictly event-driven (`ControlFlow::Wait` when idle; `ControlFlow::WaitUntil` only for active animations, audio meters, or scheduled timers).
- **Coalesced Waking**: Every background producer (plugins, audio transport, clipboard, Wayland file transfer, macOS menu bar, Windows modal watchdog) wakes the UI via `wake::wake_ui`, which uses a single atomic flag cleared only at `about_to_wait`.
- **Supervised Helper Threads**: Non-real-time auxiliary tasks use `ThreadSupervisor::spawn_task` (named OS threads, panic isolation, lock-free atomic counters). Hyprland IPC polishing coalesces to at most one active `"haze-hyprland-plain"` thread.
- **Real-Time Audio Isolation**: The audio mixing threads (`mix_threads` / `engine`) are never locked by runtime diagnostics, graphics presentation, or thread supervision. Only the lock-free atomic `wake_ui_nonblocking` callback bridges audio/transport updates to the UI.

## Adding Services or Runtime Features

- Place new platform-agnostic coordination inside a focused submodule under `src/runtime/` and wire it through `Runtime` in `src/runtime/mod.rs`.
- Route any background thread wake to `runtime::wake::wake_ui` (never call `EventLoopProxy::send_event` directly).
- Use `ThreadSupervisor::spawn_task` for short-lived background helpers rather than bare `std::thread::spawn`.
- Isolate OS-specific calls behind small `#[cfg(...)]` helpers (or `shell` / `frames`) rather than branching whole event-loop paths.

## Diagnostics: Investigating Stalls & Memory Spikes

- **Startup & shutdown summary**: Run with `HAZE_DIAG=1` to print per-stage startup timings (ms), OS RSS, tracked CPU/GPU buffer KiB, peak tracked memory, idle trim count, and supervised thread counts to stderr.
- **Per-frame & per-second telemetry**: Run with `OS_FRAMES=/tmp/haze-frames.log` to record per-frame paint/present/input latency, damage rect counts, 1-second event-loop wake attribution, RSS/CPU/GPU memory breakdown, pending clipboard queue size, and slow ticks (`> 2.0 ms`).
- **Offscreen paint/scroll benchmark**: Run with `OS_BENCH=1 haze --screenshot /tmp/out.png` to benchmark full paint, present copy, partial damage, playback ticks, and playlist scroll blitting.
