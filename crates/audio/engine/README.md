# `engine` (`audio/engine`)

## Overview

`engine` renders Haze's project graph tick by tick for both low-latency live playback and sample-accurate offline export, while remaining completely independent of OS audio drivers.

## Module Map

### Crate Root (`engine/src/`)
- `engine.rs` — Top-level `Engine` struct, public playback/rendering entrypoints, and tick orchestration (~1,620 lines).
- `rt.rs` — Structural real-time primitives: `ControlToken` (type-level control-thread proof), `FixedCopyVec` (non-allocating, zero-`Drop` RT scratch buffer), `RetireRing<T>` and `DeferredDropQueue` (lock-free reclamation that returns `Err(item)` on saturation instead of dropping on the audio thread), plus `assert_control_thread` / `assert_audio_thread`.
- `diagnostics.rs` — Lock-free `AudioDiagnostics` and `DiagnosticsSnapshot` (callback duration, avg/peak µs, jitter, budget ratio, over-budget/xrun counts, missed plugin ticks, MIDI queue depth, active voices).
- `parallel.rs` — Worker pool and `AudioScope` thread-local marker (`on_audio_thread()`), with bounded watchdog-safe backoff.
- `sample.rs`, `sample/paths.rs`, `sample/library.rs`, `sample/wave_compat.rs` — Audio container probing/decoding & peak extraction (`sample.rs`), cross-platform path/placeholder resolution & mount reachability (`paths.rs`), and decoded/prepared buffer caching (`library.rs`).
- `clock.rs`, `envelope.rs`, `laws.rs`, `instrument.rs`, `effects.rs`, `midi_out.rs` — Tick/frame clock, envelopes, gain/pan laws, and plugin hosting traits (`HostedInstrument`, `HostedEffect`).

### Engine Submodules (`engine/src/engine/`)
- `builder.rs` — Constructs `Engine` from a `model::Project` and pre-allocates all live scratch buffers (`out`, `late`, `chase_last: FixedCopyVec`, `inst_shapes`, `inst_shape_channels`, `inst_later`, `inst_missed`, PDC pads, mixer scratch).
- `channel.rs` — Per-channel playback state (`ChannelState`), channel adjustments (`Adjust`), volume/pan ramps (`Ramp`), and control events (`CtlEvent`).
- `track.rs` — Mixer track state (`MixTrack`), insert effect slots (`FxSlot`, `Fx`), and stored state for restore/reset.
- `triggers.rs` — Note/audio-clip trigger types (`Trigger`, `Voice`, `KeyboardVoice`, `VoiceSlide`, `ClipShape`, `InstTuning`), late clip/note collection, and note release/slide execution.
- `automation.rs` — Control points, `AutoClip` evaluation, allocation-free `chase_automation` (backed by `FixedCopyVec`), and global pitch/swing updates.
- `schedule.rs` — Pattern/playlist scheduling (`Sched`), swing delay, control points, rendered marker spans, and fallback tone generation.
- `preparation.rs` — Detached `PluginPreparation` handshake between the audio thread and control thread.
- `edits.rs` — Incremental live project diffs (`LiveEdit`, `live_edits`, `Engine::apply_edit`) without rebuilding the engine.
- `continuation.rs` — Seamless playback handoff (`continue_from`, `carry_on`, `fade_in_channels`) across project rebuilds.
- `mixer.rs`, `routing.rs`, `multicore.rs` — Mixer bus summing, send/sidechain routing with click-free `RouteFade`, and parallel track evaluation.
- `pdc.rs` — Automatic Plugin Delay Compensation (per-track, send, and sidechain delay pads with off-thread buffer retirement).
- `voices.rs`, `instruments.rs`, `slots.rs`, `lifecycle.rs` — Voice rendering, non-blocking hosted instrument/effect execution, and plugin slot management.
- `transport.rs`, `controllers.rs`, `layers.rs`, `marks.rs`, `notes.rs`, `param_auto.rs`, `rec.rs`, `device.rs`, `buffers.rs`, `wave_history.rs`, `auto_bypass.rs` — Transport seeking/looping (O(1) `span_index` cursor), automation links, layer channels, recording taps, device input routing, and smart-disable bypass.

## Audio Rendering Flow

1. **Control Thread**: Builds `Engine` (`builder.rs`), loads/replaces instruments or effects (`set_instrument`, `set_effect`, `prepare_live`, `prepare_pdc`, `PluginPreparation::prepare` — guarded by `assert_control_thread`), pushes `LiveEdit`s, and periodically calls `Engine::drain_deferred_drops()` and `Engine::diagnostics()`.
2. **Audio Thread (`Engine::render_tick`)**:
   - Enters `AudioScope` so plugins querying thread identity see the audio thread.
   - Advances transport/marker spans (O(1) `span_index`), loop jumps (`jump_to`), control points, automation clips (`chase_automation` via `FixedCopyVec`), and note triggers using pre-allocated buffers (zero heap allocations).
   - Renders sampler voices and hosted instruments (using non-blocking `try_lock()` in live mode; blocking `lock()` only during offline export).
   - Evaluates the mixer graph (serial or parallel via `multicore.rs`) with PDC alignment (`pdc.rs`), smoothed fader/pan/mute/send gains (`Glide`), and `RouteFade` crossfades.
   - Records lock-free timing, jitter, budget %, overruns, and queue depth into `AudioDiagnostics`.

## Testing & Verification

```bash
# Full engine unit test suite
cargo test -p engine

# Zero-allocation real-time regression tests (TrackingAllocator)
cargo test -p engine --test realtime
```

`engine/tests/realtime.rs` installs a global `TrackingAllocator` and fails if live playback, MIDI input, automation, parallel mixing, sidechain/extra outputs, PDC latency changes, live seeking, reading diagnostics, or saturating `FixedCopyVec` / `RetireRing` triggers any heap allocation or deallocation on the audio thread.
