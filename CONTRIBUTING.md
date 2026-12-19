# Contributing to Haze

## Overview

Haze is an open-source digital audio workstation built in Rust, focused on performance, reliability, creative freedom, interoperability, and an intuitive music production workflow.

Community contributions are welcome, regardless of experience level. You do not need to be an audio engineer or an experienced Rust developer to contribute.

## Ways to contribute

- **Audio and DSP:** Improve audio processing, real-time performance, instruments, effects, mixing, and routing.
- **UI and UX:** Improve usability, accessibility, visual consistency, editing workflows, and graphical performance.
- **Runtime and infrastructure:** Optimize resource management, memory usage, concurrency, rendering, and application responsiveness.
- **Plugins:** Develop native instruments and effects, improve plugin hosting, and expand compatibility.
- **Project interoperability:** Improve project serialization, FLP compatibility, MIDI support, and audio format handling.
- **Platform support:** Improve reliability across Windows, Linux, and macOS.
- **Testing:** Reproduce bugs, identify regressions, benchmark performance, and validate existing functionality.
- **Documentation:** Improve technical documentation, tutorials, examples, and contributor resources.

Musicians, producers, designers, and testers are just as welcome as developers.

## Getting started

Browse the repository's issues to find something that matches your interests.

- `good first issue` — Suitable for new contributors.
- `help wanted` — Contributions are particularly welcome.
- `area:*` — Identifies the affected subsystem.
- `type:*` — Identifies the nature of the contribution.
- `platform:*` — Identifies the affected platform.
- `priority:*` — Indicates the importance of an issue.

For significant features or architectural changes, open an issue to discuss the proposed approach before beginning implementation.

Small fixes and improvements can be submitted directly through a pull request.

## Development workflow

### 1. Fork and branch

Fork the repository and create a descriptive branch from `main`.

Examples:

- `fix/piano-roll-snap`
- `feat/sample-effects`
- `perf/playlist-rendering`
- `refactor/runtime`
- `docs/build-guide`

### 2. Build and validate

Follow the repository's formatting rules and run the appropriate checks:

```bash
cargo fmt --all
cargo clippy --workspace
cargo test --workspace
```

For faster development without rebuilding native plugins:

```bash
HAZE_NO_PLUGIN_BUILD=1 cargo run -p haze --release
```

Crate-specific tests are encouraged during development. Changes affecting multiple subsystems should receive broader validation.

See [docs/development.md](docs/development.md) for workspace structure, build requirements, and development tools.

### 3. Commit your changes

Use Conventional Commits with clear, descriptive messages.

Examples:

```text
fix(mixer): prevent audio glitches during routing changes
feat(playlist): add clip duplication shortcut
perf(runtime): reduce idle memory consumption
refactor(ui): extract shared visualization components
docs: improve Linux build instructions
```

Keep commits focused. Avoid combining unrelated changes into a single commit.

### 4. Open a pull request

Describe:

- What changed and why.
- Which subsystems are affected.
- How the changes were tested.
- Any known limitations or remaining work.
- Relevant operating systems and audio backends.

Include screenshots or recordings for visual changes and benchmark results for performance improvements whenever possible.

## Engineering principles

Haze follows a modular architecture designed to remain maintainable as the project grows.

Contributions should respect the following principles:

### Real-time audio safety

Audio processing must remain independent of graphical rendering, file operations, and other potentially blocking tasks.

Avoid blocking operations, unnecessary allocations, and unbounded work on real-time audio threads.

### Performance and resource efficiency

Haze should remain responsive under demanding workloads and consume minimal resources when idle.

Performance improvements should be supported by reproducible measurements rather than assumptions.

### Modular architecture

Respect existing subsystem boundaries. Prefer reusable components over duplicated implementations, and avoid introducing unnecessary coupling between modules.

### Graphical consistency

Use existing UI toolkit components, shared visualization infrastructure, and rendering abstractions whenever appropriate.

Graphical improvements should preserve responsiveness and account for supported rendering backends.

### Cross-platform compatibility

Avoid unnecessary platform-specific assumptions. Platform-dependent functionality should remain isolated behind appropriate abstractions.

Clearly document platform limitations when full compatibility cannot be verified.

### Project integrity

Changes affecting project loading, saving, serialization, or plugin state must preserve user data and avoid silent data loss.

Backward compatibility should be considered when modifying persistent formats.

## Documentation

Write repository documentation and public API descriptions in English. Follow the [documentation style guide](docs/documentation-style.md) for structure, terminology, examples, and verification.

## Reporting bugs

When reporting a bug, provide as much relevant information as possible:

- Haze version or commit.
- Operating system.
- Audio and graphics backends.
- Steps to reproduce.
- Expected and actual behavior.
- Relevant logs, screenshots, or recordings.

For project-specific issues, provide a minimal reproducible project whenever possible.

## Suggesting features

Feature proposals should explain the problem being solved, the intended workflow, and the expected benefit to users.

References to existing DAWs are welcome, but Haze is not required to reproduce their limitations or internal designs.

Original approaches and improvements are encouraged.

## Licensing and clean-room engineering

Haze is licensed under **GPL-3.0-or-later**.

All contributions must comply with the project's licensing requirements.

- Do not introduce proprietary or GPL-incompatible dependencies.
- Do not submit decompiled code, disassembled logic, or implementations derived from decompiled binaries.
- Interoperability features must follow the project's clean-room engineering requirements.
- Third-party assets must have compatible licenses and appropriate attribution in `THIRD-PARTY-NOTICES.txt`.

Contributors are responsible for ensuring that submitted code and assets can legally be included in Haze.

## Community

Be respectful, constructive, and open to technical discussion.

Contributions are evaluated based on their correctness, maintainability, usability, and alignment with the project's goals.

Haze is built collaboratively. Every contribution, from a small documentation correction to a major architectural improvement, can help make it a better digital audio workstation.
