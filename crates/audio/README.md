# `audio`

## Overview

`crates/audio` is Haze's core audio layer. It is split into two focused crates with clear responsibilities and zero UI or platform-driver coupling:

## Modules

- [`dsp/`](./dsp) — Reusable, allocation-free signal-processing primitives (filters, smoothing/glide, biquads, parametric EQ, dynamics, distortion, reverb/delay helpers, resamplers, and time-stretching).
- [`engine/`](./engine) — Tick-based real-time audio engine: project scheduling, voice management, mixer graph, sends/sidechains, Plugin Delay Compensation (PDC), live edits, multicore graph execution, real-time diagnostics, and offline export.

## Boundaries with the Rest of Haze

- **`model`**: `engine` consumes project data (`Project`, patterns, clips, mixer tracks, automation curves) from `model` and never mutates UI state directly.
- **`audioplugins` (Plugin Isolation)**: `engine` interacts with instruments and effects exclusively through the `HostedInstrument` and `HostedEffect` traits (`engine/src/instrument.rs`, `engine/src/effects.rs`). Out-of-process plugin workers (CLAP/VST2/VST3) and their IPC/shared-memory transport live in `crates/audioplugins`; on the real-time path, `engine` uses non-blocking `try_lock()` in live mode so a stalled plugin never blocks the audio thread.
- **Audio Hardware / OS Backends**: OS-specific audio drivers (WASAPI, ASIO, CoreAudio, PipeWire, ALSA, PulseAudio, JACK) live outside `crates/audio`. Host layers feed hardware input via `DeviceInput` and pull rendered blocks via `Engine::process` / `Engine::next_tick`.

## Real-Time Contract

Code executing inside an audio callback (`AudioScope::enter()`, `Engine::render_tick`, mixer processing, voice rendering, and `dsp` primitives) must obey:

1. **Zero heap allocations or deallocations** (`Vec` growth, `Box::new`, `String`, `Drop` of heap-backed objects).
2. **Zero blocking locks or I/O** (no mutex `lock()` in live mode, no filesystem/network/logging syscalls).
3. **Explicit thread boundaries**: control-thread mutations call `engine::rt::assert_control_thread(...)`, and heavy drops retired during playback are pushed to `DeferredDropQueue` to be drained off the audio thread.
4. **Click-free continuity**: gain, pan, mute, send, and routing transitions use pre-allocated smoothers (`Glide`, `Ramp`, `RouteFade`, `ClipShape`).

## Testing

```bash
# DSP unit tests (all features, compiles vendored Signalsmith Stretch via cc without libclang)
cargo test -p dsp

# DSP unit tests without native-stretch (portable WSOLA fallback)
cargo test -p dsp --no-default-features

# Engine unit tests + zero-allocation real-time regression suite
cargo test -p engine
cargo test -p engine --test realtime
```
