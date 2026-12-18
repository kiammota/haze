# Runtime stabilization audit

This document separates repository-verifiable runtime work from gates that require a running Haze
build and real operating-system/device conditions. Items below remain incomplete until the stated
acceptance evidence exists; existing implementation or reports are not substitutes for the missing
manual or hardware validation.

## 1. Sample residency

- Implementation: bounded PCM residency/prefetch and pressure hysteresis are in the session transport
  and sampler crates.
- Automated evidence: run `cargo test -p lemon-sampler --lib` and the relevant session transport tests.
- Missing gates: eviction/prefetch pressure and bounded queues under live playback, with zero audio
  interruption; compare the Astes benchmark to an identical release build and settings.
- Reproduction: use `tools/bench-resources.ps1`, real HZ/FLP projects, and the final release binary.
- Risk: cache and ring ownership changes can affect tails and active voices.

## 2. Resource measurement

- Implementation: `tools/bench-resources.ps1` collects process memory, CPU, handles, threads and
  available GPU counters.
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
