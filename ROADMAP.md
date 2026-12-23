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

## Playlist editing and visual quality

This work extends section 5. Audio stability remains the highest priority. Check items only after the relevant tests and visual review.

- [ ] Make Song playback use only clips placed in the arrangement. Verify that selecting a pattern never plays it in an empty Song and that Pattern playback remains available.
- [ ] Support fluid drag and drop from the Playlist pickers and Browser into the arrangement for patterns, audio and automation. Show the snapped destination while dragging, clear feedback on cancellation and verify Undo/Redo.
- [ ] Render overlapping Piano Roll notes without stray edges. Keep the visible note lanes consistent with hit testing, selection and partial redraws.
- [ ] Anchor selection rectangles to timeline and track or pitch coordinates across scrolling, zooming and resizing. Verify that the displayed selection and edited items remain aligned.

- [ ] Improve waveform resolution in the browser, Playlist, sampler, mixer and previews. Preserve transients and amplitude across zoom and DPI, use bounded background preparation, and verify CPU and GPU rendering.
- [ ] Resolve Playlist tool shortcuts with the typing keyboard enabled, show the active shortcuts in hints, and test key release and focus changes.
- [ ] Synchronize the visible grid and clip placement for Main, Line, Cell, None, fixed subdivisions, Events and Markers, including time signatures and tempo changes.
- [ ] Add immediate clip deletion feedback with a short fade. Support repeated, multiple and Erase-drag deletion, immediate playback removal, and Undo/Redo without deleting the original sources.
- [ ] Make adaptive Snap the Playlist default. Refine placement with horizontal zoom toward audio-sample precision, retain explicit fixed settings and Alt bypass, and keep the cursor anchored without moving existing clips.
- [ ] Verify clip starts, ends and resizing with short transients and long recordings at low, medium and extreme zoom. Review the Playlist and browser visually at multiple DPI scales and record hardware limitations.

## Sampler routing and sample history

- [ ] Restore a visible Mixer destination selector in the Sampler. Synchronize it with the Channel Rack, Mixer, audio engine and saved projects. Check window sizes, DPI and changes during playback.
- [ ] Verify Reverse → Undo → Redo updates the button, Sampler, Playlist and previews immediately and changes the audio actually played. Cover multiple instances of the same sample.
- [ ] Audit history and cache invalidation for Pitch, Stretch, Normalize, Gain and other sample properties. Test safe live restoration without clicks or interruption.

## Channel Rack drag and drop

- [ ] Show a thin insertion line above or below a channel while dragging samples. Insert at the displayed position, including the first and last boundaries and while scrolling.
- [ ] Keep sample replacement on the sampler name distinct from insertion. Clear feedback on leaving or cancelling the drag.
- [ ] Verify external files, Browser samples and channel reordering with Undo/Redo. Review insertion and replacement visually.

## Piano Roll Snap

- [ ] Synchronize note creation, movement, resizing and the visible grid with the active signature and zoom. Preserve fixed subdivisions and temporary Alt bypass.
- [ ] Verify grouped edits, ghost channels, boundary clamping, Undo/Redo and cursor-anchored zoom without changing existing notes.
- [ ] Exercise different tempos, signatures and zoom levels in automated tests. Review the grid and edit feedback visually at multiple DPI scales.

## Piano Roll keyboard and note rendering

- [ ] Render overlapping notes at their full pitch-row height, with clear stacking and matching hit testing. Verify the reported G#5 overlap at different zoom levels.
- [ ] Align white and black key shapes, hit testing, note rows and sounding highlights at fractional DPI scales.
- [ ] Keep physical keys neutral across themes and use separate indicators for sounding notes and roots. Adapt pitch labels to vertical zoom and the configured note names.
- [ ] Verify keyboard interaction, note labels, theme contrast and partial redraws with CPU and GPU rendering at multiple DPI scales.

## 10. Compact Sampler channel header

- [ ] Keep Sampler piano keys neutral and consistent across all themes, with clear active-note and root-key indicators.
- [ ] Verify that changing themes never recolors the physical Sampler piano keys. Check the normal and multi-touch keyboards in the rendered interface.
- [ ] Verify the reported clipped Sampler header and body at narrow window sizes and fractional DPI. Keep controls and waveform within the window's visible bounds.
- [ ] Compare the complete header against the FL Studio reference at native scale. Verify the ON LED, visible PAN/VOL/PITCH knobs and values, compact TRACK selector, consistent spacing, and Haze Sampler branding. Preserve File, Time Stretching, Playback and Precomputed Effects.
- [ ] Show ON, PAN, VOL, PITCH and a numeric TRACK control in the Sampler header. Support wheel and drag changes, direct entry, Master and destination hints.
- [ ] Keep routing synchronized with the Channel Rack, Mixer and audio engine, including Undo/Redo and project save/reopen.
- [ ] Verify the compact header in inline and native editor windows at different sizes and DPI. Test routing changes during playback and record visual and hardware limits.

## 13. Sampler envelopes

- [ ] Enable the corresponding envelope when an envelope control or graph point is edited. Keep LFO edits independent and allow manual disabling.
- [ ] Verify the LED, graph, DSP, grouped Undo/Redo and saved state, including an explicitly disabled envelope.

## 14. Interactive Sampler waveform

- [ ] Show Start, Length, In, Out, Crossfade, Trim, Reverse and Normalize edits immediately, including Undo/Redo. Preserve the exact played waveform when background processing finishes.
- [ ] Reflect Pitch, Time and Stretch in the waveform and duration for each playback mode. Keep preview work bounded and outside the audio callback.
- [ ] Verify memory and disk samples, long recordings, live edits, playback, CPU/GPU rendering and DPI scales. Record visual and hardware limits.

## 15. Sampler identity

- [ ] Present Haze Sampler and Haze in the application and native title. Preserve legacy plugin names, IDs and project compatibility internally.
- [ ] Verify legacy project loading and search, and check the visible name in the rack, browser, plugin menus and editor.

## 16. Plugin discovery and editors

- [ ] Probe VST3 and CLAP classes in the scanner before caching them. Report initialization, activation, architecture, timeout and crash failures, and refresh old cache entries.
- [ ] Support individual and complete rescans. Open native editors when available and offer host parameter controls when an editor cannot be embedded.
- [ ] Verify real installed and bundled plugins, distinguish instruments from effects, and record which native editors could be opened on each platform.

## 17. Integrated editing validation

- [ ] Exercise parameter changes during playback, envelope activation and manual disabling, Reverse/Undo/Redo with multiple instances, and project save/reopen.
- [ ] Review Sampler and Piano Roll captures at multiple DPI scales, check CPU and GPU rendering, and record hardware and graphical-session limits.

## 18. Haze Kits Essentials catalog

- [x] Audit the 2,612 bundled BWB WAV files against their hashes, source names and folders, and measured PCM characteristics. Record classification rules, source provenance and screening measurements in the manifest.
- [x] Correct explicit category and spelling errors while preserving WAV bytes and existing kit IDs. Keep historical paths as aliases and search names, provenance, aliases and sound types in the Browser.
- [x] Validate the manifest, numbering, audio hashes and repeatable audit. Cover the reported bass drum, electric bass slide, bass drop, haunted bass, bass quake and kit bass examples in tests.
- [ ] Review the 421 entries flagged for category or sound-type uncertainty. The catalog currently classifies 39 loops, 2,320 one-shots and 253 uncertain sounds. The audit did not include a listening review.
- [ ] Verify the migrated catalog and search in the integrated application and packaged builds. See [the audit procedure](docs/haze-kits-essentials.md).


## 19. Hazeum interface and Serum 2 comparison

- [ ] Show a selectable category menu in the Hazeum preset browser. Filter without Enter after 500 ms of inactivity, including clearing and changing categories.
- [ ] Verify category selection by mouse and keyboard, scrolling through long lists, and search updates while the editor is idle.
- [ ] Route computer-keyboard notes to the focused instrument while piano typing is enabled. Escape returns focus to the workspace and releases held notes without closing the plugin.
- [ ] Check internal and native instrument editors separately, including text entry, key releases and focus restoration on each supported platform.
- [ ] Move the Hazeum specification alongside the plugin code and verify the references.
- [ ] Validate the compact overview, parameter interaction and audition keyboard visually at supported scales and platforms.
- [ ] Validate the new keyboard's audio, release and host behavior under playback load.
- [ ] Implement and validate sample, multisample, granular and spectral oscillator workflows for the requested Serum 2 functional comparison.
- [ ] Implement and validate arpeggiator and clip sequencing, including project and preset persistence.
- [ ] Audit remaining filter, modulation and effect behavior against the documented reference. Track differences in the [comparison](plugins/hazeum/docs/SERUM2_COMPARISON.md).

## 20. Precise audio clip editing

- [ ] Reproduce the reported sample cut and stretch failure through Playlist pointer gestures. Verify visible handles, tool selection, Snap and preview agree at low and high zoom.
- [ ] Preserve fractional audio positions when slicing, moving and resizing. Test fixed and adaptive Snap, Alt bypass, and tempo or time-signature changes.
- [ ] Stretch individual clip instances without changing other uses of the same sample. Verify playback, export, save/reopen and Undo/Redo.
- [ ] Review the actual drag and cut feedback in an isolated graphical session and record any visual limits.

## 21. Stabilization & Release Readiness (v1.0.0)

**Status:** in progress · Feature expansion suspended until all stabilization gates are verified.

- [x] **1. Known test failures elimination**: Diagnose root causes and resolve all 6 recurring failures (`interaction_4::browser_sample_shows_its_waveform_panel`, `playlist_3::a_ripple_stays_on_its_arrangement`, `playlist_3::playlist_tool_wheel_and_select_box`, `timeline_selection::playlist_box_follows_tracks_and_time_after_viewport_changes`, `lemon_state_ui::tests::state_round_trips_through_a_lemon_file`, `project_plugins_ui::tests::added_mixer_tracks_save_and_reopen`) without relaxing assertions.
- [x] **2. Absolute project integrity**: Audit `.hz` save/load/recovery and `.flp` import across samples, clips, offsets, fades, pitch, stretch, patterns, MIDI notes, automations, mixer routing/sends/sidechains, plugins/parameters/state, project settings, undo semantics, and channel/track deletion/insertion/reorder across consecutive save-reopen-edit-save cycles.
- [x] **3. Audio engine real-time stability**: Audit critical audio path for crackles, underruns, dropouts, stuck notes, allocations, lock contention, I/O, IPC, and excessive callback work during clip moves, parameter/EQ tweaks, channel switches, plugin open/close, large projects, plugin scan/install, sample loading, and live Undo/Redo.
- [ ] **4. Audio fidelity & export parity**: Validate real & complex projects via `SignalProbe` and `--diagnose-parity` (gains, initial state, plugin parameters, PDC, zero duplicate Master/direct hardware routing, Peak/RMS/True Peak/clipping, export encoding integrity, pitch/stretch/resampling transients and low-end clarity).
- [ ] **5. UI & Focus Manager stability**: Audit Focus Manager event consumption/propagation, text inputs, typing MIDI note release, shortcuts, menus/popups/dialogs, internal/detached/hosted plugin editors, IME, keyboard nav, drag-and-drop, snapping, multi-selection, scroll, zoom, and Undo/Redo.
- [ ] **6. Visual polish**: Audit layout alignment, spacing, clipping, borders, contrast, and typography across Menu bar, Settings, Command Palette, and Plugin Manager; verify live multi-frame animation smoothness, damage tracking, CPU/GPU parity, and zero unnecessary allocations.
- [ ] **7. Plugin Manager & process isolation**: Validate install/discover/load/use/update/quarantine/remove with real VST2/VST3/CLAP plugins where available, crash/restart recovery, architecture compatibility, state persistence, IPC latency, small-buffer underruns, helper RSS, scanner audio impact, and helper shutdown cleanup.
- [ ] **8. Performance & resource budgets**: Benchmark startup time, project load time, first-Play latency, idle/load RAM, idle/playback CPU, UI render time, interaction frame pacing, large-library fuzzy find, and long-session memory stability.
- [x] **9. Cross-platform validation**: Verify compatibility across Linux (X11/Wayland/Hyprland), Windows, and macOS with honest distinction between native execution, simulated checks, compile verification, and remaining unverified hardware/platforms.
- [ ] **10. Release readiness gate**: All 6 known failures resolved, full relevant suites green, zero known project data loss, verified export parity, stable production workflows, input/visual regressions resolved, benchmarks/bottlenecks documented, and explicit remaining limitations recorded.
