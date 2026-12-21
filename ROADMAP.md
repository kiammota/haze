# Haze v0.1.0 Roadmap

**Status:** planned · **Baseline:** main, 2026-12-18 · **Goal:** a reliable first public alpha for everyday music production.

## Overview

The release prioritizes stability, responsiveness and coherent editing over new architectural experiments. Check an item only after implementation, regression tests and manual verification. P0 blocks release; P1 is the intended workflow scope; P2 is optional polish. Existing functionality listed below must be verified, not rewritten automatically.

## 1. Runtime stabilization (P0)
- [x] Preserve Hot/Warm/Cold sample residency; verify eviction, prefetch, bounded queues and pressure hysteresis without audio interruption.
- [ ] Measure CPU, private memory, working set, GPU, handles and child processes for empty, FLP and HZ sessions; compare identical release builds and settings.
- [x] Investigate residual idle wakeups (37–39 loop steps/s in the documented HZ test despite zero paints); remove unnecessary polling, not legitimate device callbacks.
- [ ] Verify sleep/wake on input, playback, MIDI, recording, plugin events, resize and background task completion; prevent lost wakeups.
- [x] Preserve tails, monitoring and active voices; park inactive workers and release project-owned resources after stop/close when safe.
- [ ] Stress repeated project open/close, plugin editor open/close, seek, loop, device changes and suspend/resume; detect leaks, underruns and deadlocks.
- [ ] Verify CPU fallback and GPU backends, partial damage, detached surfaces and device loss; no stale playhead, meters or save notifications.

**Acceptance:** repeat the documented Astes benchmark (~295 MiB private in final sample) without material regression under identical conditions; account for helper processes separately and in total. Zero unnecessary idle paints; document legitimate wakeups. No audio regressions in streaming/offline equivalence tests. The original 3 GB scenario remains unverified and must be reproduced before claiming a fix.

## 2. Project lifecycle and recovery (P0)
- [x] New project → Save As → Ctrl+S → close → Recent Projects → reopen → Ctrl+S, without redundant dialogs.
- [x] Repeat the entire flow for imported FLP → HZ; never overwrite the source FLP implicitly.
- [ ] Validate async save completion, revision tracking, dirty state, cancel/error paths and concurrent edits during save.
- [ ] Verify atomic replacement, autosave/recovery, missing media relinking, missing plugins and corrupt/truncated HZ handling.
- [ ] Round-trip patterns, clips, mixer routing, automation, plugin states and project settings; preserve unknown data where supported.
- [ ] Test large FLP opening, progress, cancellation and replacement of pending loads; report unsupported imports clearly.

## 3. Shared UI/UX foundation (P1)
- [ ] Centralize hit testing in UI kit: expand small button/icon click masks without changing visual size; clip to parent and resolve overlaps deterministically.
- [ ] Use a consistent target size (proposed 24 logical px minimum for compact controls where space permits); verify at multiple DPI scales.
- [ ] Standardize hover, pressed, selected, disabled, keyboard focus, tooltips and cursor feedback.
- [ ] Unify drag threshold, pointer capture, drop previews, auto-scroll and Escape cancellation across editors and detached windows.
- [ ] Audit text editing: Ctrl+A/C/X/V/Z, arrows, Home/End, selection, Delete/Backspace, focus and Unicode input.
- [ ] Verify borderless preference, visual hierarchy, spacing, clipping, menus and responsive layouts; avoid a full redesign.

## 4. Mixer (P1)
- [ ] Verify existing Ctrl+click, Ctrl+Shift+drag, linked faders and Shift+wheel track movement before changing them.
- [ ] Add or refine direct drag-and-drop channel reordering, insertion indicator, auto-scroll and cancellation.
- [ ] Support predictable single, additive, range and multi-channel selection; move selected strips as a group.
- [ ] Preserve stable track identity, sends, sidechains, automation, channel-rack assignments, playlist links, dock groups and plugin state during reorder.
- [ ] Refine effect-slot drag reorder, move/copy between tracks, browser-to-slot drop and feedback; validate undo/redo and latency compensation.
- [ ] Verify rename, color, mute/solo, routing, group operations and selection after deletion; keep Master protected.

## 5. Playlist / arrangement (P1)
- [ ] Refine clip drag preview at the actual destination, snapping, multi-selection, group movement, resize and duplication.
- [ ] Validate browser-to-playlist and rack-to-playlist drops, track compatibility, auto-scroll and cancel behavior.
- [ ] Verify stopped/playing playhead, seek, loop, zoom around cursor, scrolling, waveform rendering and partial redraw.
- [ ] Improve track headers: rename, color, reorder, mute/solo, selection and per-track height (verify current behavior first).
- [ ] Ensure edits preserve automation, clip offsets, fades, stretch and routing; undo/redo each gesture as one operation.
- [ ] Fix or explicitly disable Consolidate / Export all playlist tracks when hosted plugins cannot be rendered; never mute source clips after a failed render.
- [ ] P2: clip properties, per-clip pitch/pan/reverse, chop/merge and automation Make unique, only after core editing passes.

## 6. Piano roll and channel rack (P1)
- [ ] Verify note placement, resize, selection, duplication, snap, velocity, ghost notes, zoom and undo/redo.
- [ ] Ensure preview notes stop on release, focus loss and project change; test MIDI and typing keyboard.
- [ ] Refine rack channel selection, drag reorder, mixer assignment and sample replacement; preserve patterns and group filters.
- [ ] Audit controls that appear active but do nothing (release velocity, loop options); implement essential behavior or clearly disable.
- [ ] P2: scale/chord helpers and advanced note tools; no parity requirement for every FL feature.

## 7. Browser, plugins and audio (P0/P1)
- [ ] P1: browser search editing, favorites, preview, missing files, keyboard navigation and native OS file drag-and-drop (Windows/X11/Wayland where supported).
- [ ] P0: test CLAP/VST2/VST3 scanning, state round-trip, automation, latency, missing plugins and failed loads.
- [ ] P0: resolve isolated CLAP editor workflow (supported editor path or explicit in-process compatibility option); verify state snapshots, crash/stall fallback, helper cleanup and Vital restoration/playback.
- [ ] P1: per-instance recovery and visible failure/overrun diagnostics; no VST isolation expansion required for this release.
- [ ] P0: validate HazeTune pitch correction, bypass, latency compensation, save/reopen and Pitcher import; document unsupported mappings.
- [ ] P0: verify playback, recording, monitoring, device changes, sample rates, buffer sizes, sidechains and plugin delay compensation.
- [ ] P0: render WAV and supported compressed formats; verify hosted plugins, automation, tails, cancellation and output length against live playback.

## 8. Platform and release engineering (P0)
- [ ] Run formatting, relevant crate tests, workspace tests and release builds; document any exclusions and review changes before committing.
- [ ] Validate Windows and Linux (X11/Wayland) on real systems; macOS remains experimental unless tested. Publish an honest support matrix.
- [ ] Verify install/package, bundled plugins, first launch, configuration paths, update behavior and clean uninstall instructions.
- [ ] Update README, docs/status.md, known limitations, HZ specification, changelog and performance report; remove stale Lemon-specific references where appropriate, preserve attribution.
- [ ] Build the 0.1.0 release candidate, smoke-test packaged binaries, tag v0.1.0 and publish checksums/release notes.

## Release gate
- [ ] Complete a real song from empty project through export; reopen the HZ and reproduce the result.
- [ ] Repeat with a large imported FLP; verify missing/unsupported items are reported and no silent data loss occurs.
- [ ] No known reproducible project-loss, crash, deadlock or critical audio regression in supported workflows.
- [ ] All P0 items and intended P1 core editing items verified; explicitly defer unfinished noncritical items.

## Not in v0.1.0
Real-time collaborative pairing, new major instruments, complete FL Studio parity, full modular patcher, GPU DSP, VST process-isolation expansion, broad UI rewrite. Reconsider after the first release.

## Execution order
1. Runtime and project lifecycle (P0).
2. Shared UI interaction primitives.
3. Mixer, then playlist, then piano roll/rack and browser.
4. Plugin/audio reliability (critical fixes may interrupt any phase).
5. Platform validation and release candidate.

Keep one active workstream at a time. Each task should state the reproduction or desired behavior, acceptance tests, affected modules and regression risks. Review the diff, run relevant tests and create a focused Git commit before moving on.

## References
- [Runtime stabilization audit](docs/runtime-stabilization.md)
- [README](README.md)
- [Feature status](docs/status.md)
- [Backend and interaction profiling](docs/backend-interaction-profiling.md)
- [CLAP isolation](docs/plugin-process-isolation.md)
- [HazeTune](docs/haze-tune.md)
- [Workspace](Cargo.toml)

## Additional release work

- [ ] P0: Investigate and eliminate audio crackling during Channel Rack selection, especially with Hazeum and sustained notes. Verify repeated visual selection preserves the running graph and plugin state. Add regression tests for rapid switching and measure callback timing, underruns, lock contention and allocations under UI load.
- [ ] P0: Audit audio callbacks, scheduling, buffers, latency, DSP, mixing, resampling, streaming, automation, plugins and live graph changes. Stress prolonged playback during clip drags, knob moves, zoom and window interaction. Validate available Linux, Windows and macOS backends at multiple sample rates and buffer sizes, and record which checks used real hardware.
- [x] Retain only Moos, Citrus, Salamander, Cobalt and Spearmint themes. Update the selector, registry, settings and tests, with a valid default for removed themes in projects and preferences.

### Validation evidence

- Channel Rack and playlist interaction with a sustained Hazeum note passed 40 consecutive isolated runs. Linked parameter edits use a bounded mailbox during playback. The preparation worker now accesses plugins only after the renderer requests preparation.
- A 600-second Linux private PulseAudio null-sink stress run at 48 kHz and 512 frames recorded zero underruns, 2,385 edits and 28,801,980 monitored frames. This run preceded the final preparation-worker fix. Physical audio devices and Windows/macOS hardware remain unverified.
- Large-project measurements used 1,000 clips, 32,000 notes and 64 automation targets. The two-worker render took 4.517 s versus 11.808 s serial with equal energy. The 100,000-clip UI benchmark reduced p95 zoom from 3,768.5 ms to 11.481 ms.
- Project I/O and sample residency were exercised with 64 channels, 10,000 clips, 64,000 notes and 64 sample files. Cache limits and cancellation are covered by automated tests.
