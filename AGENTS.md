# Haze — Agent Working Guide

## Objective

Deliver a stable, enjoyable, and maintainable Haze. The primary reference is the music production workflow. Users should be able to make music with immediate feedback, reliable audio, and predictable controls. FL Studio may serve as an interaction reference when requested. Preserve Haze's visual identity.

## Working practices

- Read the applicable instructions, ROADMAP, and relevant code before editing. Check Git status and preserve pre-existing changes.
- Understand the report and reproduce the issue when possible. Trace the root cause through the actual execution path, including state, events, rendering, and the audio engine as appropriate.
- Complete the fix within scope. Avoid patches that merely hide symptoms, decorative controls, and simulated functionality.
- Make routine decisions independently. Ask when a significant product decision or a destructive action requires authorization.
- Update the existing ROADMAP with the actual status of tasks. Do not mark unfinished or unvalidated work as complete.
- If authorized to use subagents, define file ownership and responsibilities. Coordinate shared areas and review the integration. Avoid concurrent edits to the same code.
- When authorized, make small, descriptive commits using Conventional Commits. Include only related changes and validate them before committing.

## Code quality — standing requirements

Write clean, documented, modular, readable, and focused code. Readers should understand the purpose, boundaries, and flow of a change without mentally unpacking complex expressions or navigating enormous files.

### Clarity

- Use names that convey intent and units, such as `duration_seconds` and `sample_position`.
- Prefer functions with one clear responsibility. Give complex steps meaningful names when that improves readability.
- Avoid long expressions, hard-to-follow chains, nested conditionals, and sprawling closures. Use meaningful intermediate variables.
- Avoid magic numbers. Name constants and explain the origin of limits and formulas when it is not obvious.
- Never sacrifice clarity to reduce line count. Use idiomatic Rust features when they simplify the code.
- Remove genuine duplication and dead code related to the change. Avoid generic abstractions without a concrete need.

### Modules and calculations

- Separate state, input, rendering, domain rules, and processing when they have distinct responsibilities.
- Avoid embedding complex calculations inside drawing calls, event handlers, initializers, or conditional expressions.
- Extract Snap, geometry, time, coordinate conversion, and DSP calculations into cohesive, testable functions or modules appropriate to the domain.
- Keep simple local calculations near their use when that improves readability. Extract them when complexity, reuse, or independent testing warrants it.
- Maintain clear boundaries between crates and modules. Expose only the necessary API and avoid circular dependencies.
- Review large files for mixed responsibilities. Split them by responsibility and domain while keeping related code together.
- When working in a disorganized area, make local improvements that support the task. Plan broad reorganizations separately, with tests and incremental migration.
- Preserve project compatibility, plugin compatibility, and required APIs. Migrate persisted identifiers when necessary.

### Documentation

- Document relevant public APIs with Rust doc comments, including units, invariants, and error conditions where useful.
- Explain non-obvious decisions, real-time constraints, and the reasons for chosen approaches in comments.
- Update documentation and examples when behavior changes. Avoid comments that merely repeat the code.
- Record important architectural decisions in the project's existing documentation structure.

### Tests

- Keep extensive test suites in dedicated files or directories such as `tests.rs` or `tests/`, following Rust conventions and accounting for access to private details.
- Name tests after the behavior and expected result.
- Cover boundaries and error cases for extracted calculations. For bugs, prefer a test that fails before the fix and passes afterward.
- Preserve behavior and performance during refactoring. Compare results for critical audio or rendering paths.

## Audio and real-time processing

- Prioritize stability during playback, editing, dragging, channel switching, routing, and window opening.
- Investigate underruns, lock contention, allocations, I/O, and heavy processing in the audio callback. Use safe communication between the UI and engine and respect buffer deadlines.
- Gain, parameter, and routing changes should avoid clicks and discontinuities. Use appropriate smoothing or transitions when needed.
- Check for stuck notes when pausing, stopping, deleting notes, and losing focus. Check the first Play after idle periods.
- Validate changes with actual audio and regression tests, including under load where possible. Report the device, backend, and platforms actually tested.
- Consider Windows, Linux, and macOS and their supported backends. Do not claim absolute stability based on testing a single platform.

## Interface and rendering

- When screenshots are provided, examine the reference and deliver complete, aligned, functional controls. Compare the result visually when possible.
- Preserve proportions, alignment, spacing, themes, and focus, hover, and active states. Check DPI, zoom, and window sizes.
- Avoid blurry text, jagged edges, incorrect keyboard colors, and misaligned note labels.
- Waveforms should represent amplitudes and transients clearly. Review cache resolution, antialiasing, and CPU/GPU rendering paths. Avoid enlarging low-resolution previews.
- Keep the interface responsive during scrolling, dragging, and editing. Do not perform heavy processing on the UI thread.
- Validate Moos, Citrus, Salamander, Cobalt, and Spearmint when affected. Preserve compatibility with older settings when necessary.
- Do not claim visual validation based solely on passing tests. If the interface is unavailable, state what remains visually unverified.

## Playlist and Piano Roll

- Make the visible grid reflect the selected Snap setting and actual snapping when creating, moving, and resizing clips and notes.
- Respect subdivisions, time signatures, zoom, and fixed Snap modes. In automatic mode, refine precision with zoom to allow fine editing without requiring Alt.
- Preserve Alt for free editing and do not move existing items when zoom changes. Maintain relative distances in multi-item selections.
- Avoid jitter, unexpected jumps, and discrepancies between the indicator and the final position.
- When deleting clips, consider brief, subtle visual feedback without delaying logical deletion. Allow consecutive deletions and Undo during the transition. Preserve the source while other instances still use it.
- When the computer keyboard is in MIDI mode, tool shortcuts must use Alt to avoid accidental activation. Update tooltips and test focus changes and key releases.

## Sampler and Channel Rack

- Show Mixer routing through a compact, functional numeric control integrated into the Sampler header. Keep it synchronized with the Channel Rack, Mixer, save/load, and Undo/Redo.
- Render actual header controls with LEDs, knobs, and values according to the layout. Verify mouse and scroll interaction.
- Editing an envelope parameter should immediately enable the corresponding envelope and update its LED and graph. Allow manual deactivation.
- When adjusting Sample Start, Length, fades, Reverse, and other parameters, update the relevant visual representation during editing. Keep audio and visualization consistent.
- Invalidate caches when parameters change or Undo/Redo runs. Test Reverse → Undo → Redo across audio, waveforms, and controls in all relevant views.
- During Channel Rack drag and drop, show a precise insertion indicator between channels. Its position must match the actual insertion. Account for scrolling, cancellation, and external files.

## Plugins and identity

- Investigate plugins from discovery through instantiation and editor opening. Check scanner caches, architecture, helper processes, and window integration.
- Distinguish unavailable plugins, instantiation failures, and plugins without a native editor. Display useful errors and offer generic controls when available.
- Test available real plugins and record which loaded and which opened. A scanner entry alone does not prove a plugin works.
- Remove old user-visible Lemon Studio references, including titles and logos. Use Haze branding.
- Preserve technical identifiers and migrate data when necessary to avoid breaking existing projects.

## Projects and sample library

- Test saving, reopening, and playing .hz projects and importing .flp files when affected. Preserve paths, routing, parameters, and unknown plugin data.
- Undo/Redo must consistently restore state, audio, rendering, and persistence.
- Organize Haze Kits Essentials with useful categories, readable names, and traceable metadata. Review ambiguous cases using their origin and audio. Avoid classification based solely on keywords.
- Preserve original audio files and project references. Verify redistribution rights before including third-party samples in releases.

## Review before completion

- Reread the diff for vague names, hidden calculations, mixed responsibilities, duplication, and outdated documentation.
- Check that each new control reaches the correct state and engine. Verify error paths and Undo/Redo where applicable.
- Simplify implementations when understanding a local operation requires knowledge of distant details.
- Keep changes focused. Record larger architectural issues in the ROADMAP when relevant and still pending.

## Validation and completion

- Run relevant tests, formatting, and static checks appropriate to the scope. Investigate failures and distinguish pre-existing issues from regressions.
- Add tests for the corrected cause and for Undo/Redo, persistence, and playback paths when applicable.
- For visual changes, check the actual workflow, including empty states, selection, dragging, and different scales where possible.
- For audio changes, validate the processing path and measure real-time issues where possible.
- Avoid starting tests that require human interaction without a suitable automated mode. Terminate your own blocked test processes and preserve user processes.
- Do not change tests merely to make them pass. Do not hide relevant warnings or failures.
- At completion, briefly report what changed, which checks passed, what failed or could not be tested, and what remains pending.
- Declare a release ready only when the actual delivery criteria are met. Report CI status by platform and known blockers.
