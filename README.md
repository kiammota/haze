<div align="center">

# Haze

### A digital audio workstation shaped around the creative workflow.

**An independent, open-source evolution of Lemon Studio — with a deliberate focus on interface design, usability, responsiveness, and a coherent cross-platform experience.**

<p>
  <a href="https://github.com/kiammota/haze/actions/workflows/ci.yml">
    <img src="https://img.shields.io/github/actions/workflow/status/kiammota/haze/ci.yml?branch=main&style=flat-square&label=CI" alt="CI status">
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue?style=flat-square" alt="GPL-3.0-or-later license">
  </a>
  <a href="https://github.com/kiammota/haze/issues">
    <img src="https://img.shields.io/github/issues/kiammota/haze?style=flat-square&label=issues" alt="GitHub issues">
  </a>
  <a href="https://github.com/kiammota/haze/pulls">
    <img src="https://img.shields.io/badge/contributions-open-brightgreen?style=flat-square" alt="Contributions welcome">
  </a>
</p>

[Explore the project](#about-haze) · [Build from source](#building-from-source) · [Contribute](CONTRIBUTING.md) · [Original project](https://github.com/ItsAlphaNeon/Lemon-Studio)

</div>

---

## About Haze

**Haze** is a free and open-source digital audio workstation written in Rust. It is an independent fork of [Lemon Studio](https://github.com/ItsAlphaNeon/Lemon-Studio), developed to take that foundation in a distinct direction.

Haze is not intended to be just a re-skin. Its goal is to preserve the expressive, pattern-based workflow and the capabilities of the original project while giving the interface and the user's day-to-day experience a much more deliberate role in the software's evolution.

That means clearer visual hierarchy, more consistent interactions, adaptable workspaces, responsive window behavior, and controls that feel like parts of one cohesive instrument. The aim is simple: spend less time working around the application and more time making music.

Haze is developed in the open. Its direction, implementation, and priorities can evolve independently, and contributions from the community are welcome.

## Design direction

Haze is being shaped around a few principles:

- **Workflow before decoration.** Interface changes should make real tasks easier to understand and perform, not add visual complexity for its own sake.
- **A coherent interface.** Editors, panels, menus, toolbars, and controls should share consistent behavior and visual language.
- **Responsive by design.** The workspace should adapt to window size, display scale, and available space instead of assuming one fixed arrangement.
- **Native to its environment.** Window behavior should respect the conventions and capabilities of the operating system and window manager, including Linux desktop environments and compositors.
- **A strong keyboard workflow.** Shortcuts and direct interactions should make common operations quick without making the interface difficult to discover.
- **Open development.** Improvements to UX, audio, project compatibility, stability, and platform integration should be reviewable and approachable by contributors.

These are ongoing development goals, not a claim that every part of the interface has already reached its intended state.

## The foundation

Haze is based on the Lemon Studio source at commit [`6fae274`](https://github.com/ItsAlphaNeon/Lemon-Studio/commit/6fae274b5c2d4edf058bf7042fc51ef1ee426cd5).

That same upstream revision was published as the [Lemon Studio Nightly `2026.12.11.1`](https://github.com/ItsAlphaNeon/Lemon-Studio/releases/tag/nightly-2026.12.11.1), whose release notes identify `6fae274b` as the source revision. This is the starting point for Haze; the fork may diverge as its own changes are developed.

Haze is an independent community project. It is not the official Lemon Studio distribution, and it is not affiliated with or endorsed by the original maintainers.

## What Haze brings together

Haze inherits a broad music-production foundation and continues to develop it. The main areas include:

| Area | Capabilities |
| --- | --- |
| **Composition** | Pattern-based sequencing, step programming, piano roll editing, and song arrangement. |
| **Arranger** | Pattern, audio, and automation clips; markers; multiple arrangements; and performance-oriented workflows. |
| **Instruments** | Built-in instruments and samplers, alongside support for external instrument plugins. |
| **Mixing** | Mixer tracks, routing, sends, effect chains, sidechains, and automation. |
| **Audio** | Audio clips, sample playback, recording tools, editing workflows, and time stretching. |
| **MIDI** | MIDI editing, recording, controller mapping, and MIDI file import/export. |
| **Plugins** | CLAP, VST 3, and VST 2 plugin hosting, subject to platform and build configuration. |
| **Export** | Audio export to WAV, FLAC, MP3, and OGG, depending on the build configuration. |
| **Customization** | Themes and interface preferences. |

The underlying feature set is still being refined. See [the feature status and development notes](docs/status.md) for a more detailed view of what is complete, partial, or not yet available.

### Project compatibility

Haze uses `.lemon` as its native project format and can open `.flp` projects from FL Studio 10 and later. `.flp` compatibility is an ongoing area of work; keep backups and use copies of important projects when testing interoperability.

## Platform direction

Haze is developed with Windows, Linux, and macOS in mind. Platform integration is an active part of the project, and exact behavior depends on the operating system, window system, audio backend, and build configuration.

| Platform | Windowing and desktop integration | Audio |
| --- | --- | --- |
| **Windows** | Native Windows window behavior | WASAPI and ASIO |
| **Linux** | X11 and Wayland environments; native Wayland behavior and compositor integration continue to evolve | PulseAudio-compatible servers (including PipeWire), ALSA, and JACK |
| **macOS** | Native macOS integration | Core Audio |

Linux users can set `OPENSTUDIO_WAYLAND=1` to request the native Wayland path when available. For current platform caveats and build requirements, see [the development notes](docs/development.md).

## Building from source

Haze is a Rust workspace. You will need a current stable Rust toolchain and the native development dependencies required by your platform and enabled audio/plugin features.

```bash
git clone https://github.com/kiammota/haze.git
cd haze
cargo run -p lemonstudio --release
```

The first run also builds Haze's built-in plugins. To skip that step during rapid application or interface development:

**Linux / macOS**

```bash
OPENSTUDIO_NO_PLUGIN_BUILD=1 cargo run -p lemonstudio --release
```

**Windows PowerShell**

```powershell
$env:OPENSTUDIO_NO_PLUGIN_BUILD = "1"
cargo run -p lemonstudio --release
```

To open a project directly:

```bash
cargo run -p lemonstudio --release -- path/to/project.lemon
```

For platform-specific dependencies, tests, workspace layout, command-line options, and development conventions, see [`docs/development.md`](docs/development.md).

## Contributing

Contributions are welcome. Useful areas include interface and workflow improvements, platform integration, audio reliability, plugin hosting, project compatibility, documentation, and bug fixes.

Before opening a pull request, please:

1. Read [CONTRIBUTING.md](CONTRIBUTING.md).
2. Format the workspace with `cargo fmt --all`.
3. Run the relevant tests with `cargo test` (or `cargo test --workspace` when practical).
4. Describe the environment used for testing, especially the operating system and audio backend. Screenshots or short recordings are helpful for interface changes.

Please keep changes compatible with the project's license and follow the clean-room and attribution requirements in the contribution guide.

## Project status

Haze is under active development. Parts of the inherited DAW workflow are already usable, while other areas remain incomplete or are being reworked. Interfaces, project behavior, and internal architecture may change as the project develops.

Do not treat the current codebase as a finished production release. Keep backups of important sessions and project files, particularly when testing project-file compatibility or new builds.

## License and acknowledgements

Haze is licensed under the [GNU General Public License v3.0 or later](LICENSE). Third-party components retain their own licenses; see [`THIRD-PARTY-NOTICES.txt`](THIRD-PARTY-NOTICES.txt).

Haze builds on the work of [ItsAlphaNeon and the Lemon Studio contributors](https://github.com/ItsAlphaNeon/Lemon-Studio). Please visit and support the original project as well.

FL Studio is a trademark of Image-Line Software. Haze is independent and is not affiliated with, sponsored by, or endorsed by Image-Line. VST and ASIO are trademarks of Steinberg Media Technologies GmbH. Other names and marks belong to their respective owners.

---

<div align="center">

**Haze** · An independent DAW project, built in the open.

</div>
