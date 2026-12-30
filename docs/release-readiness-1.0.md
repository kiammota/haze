# Haze 1.0 release readiness

## Overview

This is the working acceptance record for Haze 1.0. A feature is complete only when the relevant interface, engine,
plugin and project round-trip paths have been exercised. The [feature reference](status.md) describes controls in detail.
The [runtime audit](runtime-stabilization.md), [HZ fidelity audit](hz-fidelity-audit.md),
[save audit](hz-save-audit.md), [profiling results](backend-interaction-profiling.md) and
[release instructions](releasing.md) contain the supporting evidence and its limits.

Statuses below distinguish implementation from validation. Existing tests are evidence of the cases they cover, not of
physical devices, other operating systems, or complete production sessions. The full release gate remains open.

## Scope and evidence

| Requirement | Status | Evidence and remaining acceptance work |
| --- | --- | --- |
| Open-source production DAW and beatmaking | Implemented, validation insufficient | GPL license, rack, sampler, playlist, mixer and export are connected through `app`, `session` and `engine`. Complete a real song and reopen its project. |
| Broad FL Studio workflow parity | Partially implemented | [Feature reference](status.md) lists both supported controls and missing behavior. Compare representative editing, instrument and routing workflows, including advanced tools and known gaps. Full feature-for-feature parity is not established. |
| Windows, Linux and macOS builds | Implemented, validation insufficient | [CI](../.github/workflows/ci.yml) builds and tests three hosted platforms. Native display smoke tests and Linux virtual audio do not establish physical device, GPU, suspend/resume or multi-display behavior. Dedicated validation also covers both macOS architectures. |
| Playlist editing, stretch, fades, snap and drag-and-drop | Partially implemented | UI gestures in `crates/ui/app/src/playlist`, project edits in `session/src/edit/playlist.rs`, rendering in `engine` and sampler state in HZ. Per-clip pitch, pan, reverse and chopping have code paths. Verify fractional positions, overlapping clips, stretch per instance, tempo changes, undo, and real pointer/DPI behavior. A properties window, merge and unique automation clips remain open. |
| Advanced Piano Roll and MIDI recording | Partially implemented | Piano UI, `session/src/record.rs`, `midi_in.rs` and `project/smf` implement note editing, tools and recording. Verify controller timing, focus loss, note release, quantization, step recording and save/reopen on physical MIDI devices. Some note tools and properties remain unavailable. |
| Channel Rack and Sampler | Partially implemented | Rack editing and `plugins/haze-sampler` feed the engine and saved channel state. Verify insertion and replacement, routing, envelopes, reverse/stretch and undo across multiple instances during playback. Layer and miscellaneous channel controls have gaps in the feature reference. |
| Mixer, sends, sidechains and PDC | Implemented, validation insufficient | `engine/src/engine/multicore.rs` and `pdc.rs` implement routing and delay pads; the mixer UI and session edits own routing changes. Verify complex routes, live latency changes, dry/wet paths, sidechains and offline/live equivalence with real plugins. |
| Automation clips, curves, recording and precision | Partially implemented | `engine/src/engine/automation.rs`, `param_auto.rs` and `session/src/record.rs` connect targets and recorded edits. `auto_targets.rs` provides target editing; the feature reference lists missing automation entries. Verify plugin gestures, timing, undo and persistence across all target types. |
| Multitrack recording, monitoring and synchronization | Implemented, validation insufficient | `engine/src/engine/rec.rs` exposes record taps; `session/src/record.rs` handles takes and device modules handle streams. Software loopback does not prove physical input/output latency or clock drift. Test simultaneous armed inputs, monitoring, alignment and long takes with real hardware. |
| VST3, CLAP and VST2 scanning, editors and states | Implemented, validation insufficient | `audioplugins/host`, `vst3`, `clap`, `vst2` and session plugin services cover hosting and persistence. Verify real third-party editors, restart, crashes, state capture and missing plugins on each supported architecture. See [isolation boundaries](plugin-process-isolation.md). |
| Essential native instruments and effects | Implemented, validation insufficient | Native plugins live in `plugins/`, are built into the app and packaged for external hosts. Existing null tests cover selected effects. Verify instruments, presets, automation, state and representative sound against reference renders. |
| Broad FLP import | Partially implemented | `project/flp/src/project.rs` maps known structures; `project_io.rs` opens them and HZ retains compatibility data. Unknown bytes can survive without being playable. Verify licensed real-project corpus, mapped instruments, automation, routing and explicit unsupported-feature warnings. |
| HZ integrity, backups and recovery | Implemented, validation insufficient | [HZ format](hz-format.md), `project/hz/src/recovery.rs`, `session/src/backup.rs` and `project_io.rs` define persistence and recovery. Test interrupted saves, corrupt targets, missing assets/plugins, concurrent edits, disk failures and repeated round trips on real projects. |
| WAV, FLAC, MP3 and individual stems | Implemented, validation insufficient | `session/src/export.rs` writes formats; playlist render jobs and mixer export use the export path. Verify decoded audio, lengths, tails, cancellation, hosted plugins and stem routing against live playback. |
| 4 GB RAM for light projects | Partially implemented | Bounded sample residency and process-tree profiling exist. The play/stop harness accepts a project and a sampled resident-memory limit. A Windows debug smoke test used a synthetic one-channel HZ and checked both passing and failing limits. An earlier Windows release build playing a synthetic one-note FLP peaked at 34,058,240 sampled resident bytes. No 4 GB system or representative production project is verified. |
| Low latency and responsive interface | Implemented, validation insufficient | [Profiling results](backend-interaction-profiling.md) include simulated playback, offscreen playlist and Windows loopback measurements. A Linux PulseAudio null-sink round trip passed at 48 kHz in stereo. Physical input-to-output and display latency, real device settings and loaded sessions remain unverified. |
| Long-session stability | Implemented, validation insufficient | Linux virtual-audio stress and play/stop harnesses exist. Repeat on the final commit with real devices, plugins, edits, recording, save/reopen and suspend/resume; record underruns and resource growth. |
| Tag-based release builds, tests, packaging, notes and publication | Implemented, validation insufficient | [Release workflow](../.github/workflows/release.yml) builds and signs candidates, requires exact-commit CI and native validation before final promotion. Notes are categorized from commits. Verify a signed dry run and native validation artifacts with configured keys and dedicated runners. No 1.0 tag or publication without owner approval. |

## Acceptance work

1. Restore green formatting, Clippy, automated tests and platform CI on the exact `main` commit. Review actual job results.
2. Run save/recovery and FLP corpus checks, including unsupported mappings and preservation of missing plugin state.
3. Exercise editing, focus, undo, routing, automation and export together with real hosted instruments and effects.
4. Measure playback, recording, memory and UI pacing on the supported platforms and 4 GB target. Keep hardware results separate from
   simulations and virtual devices.
5. Validate signed candidate downloads with the [engineering workflow](../.github/workflows/eng-validation.yml), then provide a
   runnable build for the owner's composition, editing, recording, mixing, saving and export test.

## Carryover from the alpha roadmap

- Runtime work includes idle wakeups, active tails, device changes, plugin editor lifecycle, sample eviction and CPU/GPU partial
  redraw under interaction. The runtime audit records earlier measurements and remaining device checks.
- Project lifecycle work includes save cancellation and revision tracking, atomic replacement, backup discovery, relinking,
  missing plugins, large imports and preservation across repeated saves.
- Shared interaction work includes compact hit targets, focus and Unicode text input, pointer capture, drag cancellation,
  auto-scroll, DPI scaling and consistent menu feedback. Verify playlist and piano selection anchors through zoom and scroll.
- Mixer work includes group selection and reorder, slot moves, sidechain and automation identity, protected Master and undo.
- Playlist and rack work includes precise snap, sample insertion versus replacement, insertion indicators, clip fades and
  offsets, waveform resolution, reverse/stretch undo and sample routing. Validate actual audio after edits.
- Piano work includes note overlap hit testing, neutral keyboard colors, key labels, preview release and grouped edits.
- Sampler work includes visible track routing, envelope enable/disable, waveform changes and legacy identity preservation.
- Plugin discovery requires isolated scans, rescan, native editor fallback and state recovery. Hazeum preset search,
  keyboard focus and audition require visual/audio verification. Its [comparison](../plugins/hazeum/docs/SERUM2_COMPARISON.md)
  tracks remaining sampler, synthesis and sequencing gaps.
- The Haze Kits catalog has automated hash and classification checks. The flagged entries still need listening review and
  packaged browser verification. See [catalog audit](haze-kits-essentials.md).

## Release decision

The owner must complete a real production test and explicitly approve publication. Do not create `v1.0.0` or publish 1.0
before that approval. Record the exact commit, successful CI URL, build command, hardware evidence and remaining limitations
when the technical gates are met.
