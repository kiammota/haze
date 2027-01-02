# Runtime stabilization audit

## Overview

This document separates repository-verifiable runtime work from gates that require a running Haze
build and real operating-system/device conditions. Items below remain incomplete until the stated
acceptance evidence exists; existing implementation or reports are not substitutes for the missing
manual or hardware validation.

## Playhead synchronization

The earlier fixes `06981a52` and `8bf72601` smoothed startup and device-block jitter;
`a95def85` moved sampling to redraw and `f67fc09d` rejected reports from old playback.
The callback still used `try_lock` on the mutex that also protects the visual clock.
When the UI held it, the callback skipped the block report. The visual clock added in
`8bf72601` increased work under that mutex, making the existing contention more likely.
This mechanism is reproducible in the held-mutex regression test. Its frequency on a
particular audio backend still requires a hardware capture.

- The device callback publishes timestamped blocks to a bounded, preallocated queue. It never
  acquires the display clock's mutex. If the reader falls behind, the oldest reports may be dropped.
- `Transport::display_tick` is the source for the visible playhead. It reconciles the device clock
  with Play and Pause transitions. Playback and MIDI timing still use the device position from
  `Transport::tick`.
- Reports from an earlier playback generation or with a timestamp no newer than the last accepted
  block are discarded. Stop and seek reset the history. A real loop may move the position backwards.
- The UI samples the position when preparing a redraw and uses the same snapshot for painting,
  damage and auto-scroll. Zoom and scroll change coordinates, not the transport clock.
- Transport tests cover delayed reports, a held UI mutex, startup, pause/resume, restart and looping.
  UI tests cover delayed redraw, auto-scroll and viewport rendering. Hardware-specific jitter still
  requires testing with the actual audio backend and display compositor.

## 1. Sample residency

- Implementation: bounded PCM residency/prefetch and pressure hysteresis are in the session transport
  and sampler crates.
- Automated evidence: run `cargo test -p haze-sampler --lib` and the relevant session transport tests.
- Missing gates: eviction/prefetch pressure and bounded queues under live playback, with zero audio
  interruption; compare the Astes benchmark to an identical release build and settings.
- Reproduction: use `python -m eng.scripts.profiling.resources`, real HZ/FLP projects, and the final release binary.
- Risk: cache and ring ownership changes can affect tails and active voices.

## 2. Resource measurement

- Implementation: `eng.scripts.profiling.resources` collects process memory, CPU, handles, threads and
  available GPU counters.
- Reproducible play/stop harness: `eng.scripts.benchmark.play_stop` drives the headless control plane and
  records the main process plus child-process tree in the selected output directory's `process.csv`.
- Release empty-project measurement on Windows (MiB, main process; no child processes): baseline
  private/working-set `8.16/21.27`, play `22.10/23.42`, 10 s playing `22.68/25.96`, stop
  `22.75/26.04`, +10 s `22.66/26.01`, +60 s `22.57/25.96`; threads `19 → 22 → 17` and
  handles `244 → 270 → 263`. The 14.4 MiB private-commit increase is not retained live by a
  stream or worker: explicit device close removes 2.7 MiB, while the remaining commit survives
  allocator compaction.
- Allocator A/B: Windows heap compaction reduced working set `27.29 → 1.85` MiB but private
  bytes stayed `72.15` MiB in the mimalloc run; the standard allocator's close/trim run left
  `20.11` MiB private. Mimalloc had a higher baseline (`31.97` MiB) and higher post-stop private
  bytes (`72.15` MiB). This classifies the residual as allocator/loader
  commit behavior, not a proven Haze object leak. No allocator switch is enabled by default.
- A 50× play/stop stress run ended at `23.07` MiB private versus `22.34` MiB after the short
  idle checkpoint, with no cumulative thread/handle growth; transport diagnostics reported
  `underruns=0`, `feeder=0`, `plugin=0`, `device=0`, `heard=0`.
- Missing gates: empty, FLP and HZ sessions; identical release builds/settings; helper processes
  counted separately and in total.
- Acceptance: no material regression from the documented Astes result; the historical 3 GB scenario
  is not reproduced and must not be claimed fixed without evidence.

## 3. Idle wakeups

- Implementation: UI frame scheduling and the watchdog are covered by scheduler/watchdog unit tests.
- Automated evidence:
  - `cargo test -p session stall::tests::wakes_only_when_a_tick_is_missed`
  - `cargo test -p haze gfx::scheduler::tests`
- Missing gates: record event-loop steps and paints in a running HZ session, classify every wake as
  legitimate input/device callback or unnecessary polling, and verify zero unnecessary idle paints.

## 4. Sleep/wake and project/plugin lifecycle

- Missing gates: sleep/wake across input, playback, MIDI, recording, plugin events, resize and
  background-task completion; verify no lost wakeup or stale playhead/meter/save notification.
- Reproduction: repeat open/close, editor open/close, seek, loop, device changes and suspend/resume.
  Inspect underruns, deadlocks and resource leaks.
- Risk: transport/device ownership and callback-thread shutdown.

## 5. Tails and resources

- Implementation: the transport includes tail preservation and project resource release/idle parking.
- Missing gates: live stop/close with active voices and monitoring, then inspect held project,
  plugin and worker resources.
- Acceptance: no truncated tails or leaks, and inactive workers/resources are released when safe.

## 6. Stress and backends

- Missing gates: repeated stress in the running application; CPU fallback and GPU backends; partial
  damage; detached surfaces; device loss.
- Acceptance: no stale playhead/meters/save notifications or crash/deadlock/underrun regressions.

## 7. Audio regression

- Automated evidence: run the relevant session, engine and sampler streaming/offline tests.
- Missing gates: streaming/offline equivalence on real playback; tails and plugin rendering with real
  devices/plugins.

## Environment blockers

The following cannot be completed from repository state alone:

- Windows/Linux/macOS and GPU behavior on the user's real systems.
- Physical input/MIDI/recording/monitoring and exact device latency.
- Validating isolated Vital/CLAP editor restoration and helper cleanup.
- A/B release measurements for the named projects and 3 GB scenario.
