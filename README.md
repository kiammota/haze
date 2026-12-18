
<div align="center">

# Haze

**An open-source, cross-platform digital audio workstation.**

Compose. Arrange. Mix. Create.

[![Rust](https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-GPL--3.0--or--later-blue?style=flat-square)](LICENSE)
[![Version](https://img.shields.io/badge/Version-0.1.0-gray?style=flat-square)](ROADMAP.md)

![Windows](https://img.shields.io/badge/Windows-18181B?style=flat-square&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-18181B?style=flat-square&logo=linux&logoColor=white)
![macOS](https://img.shields.io/badge/macOS-18181B?style=flat-square&logo=apple&logoColor=white)

[Features](#features) ·
[Platforms](#platforms) ·
[Build](#building-from-source) ·
[Roadmap](ROADMAP.md) ·
[Contributing](CONTRIBUTING.md)

</div>

---

## Overview

Haze is a free and open-source digital audio workstation written in Rust, designed for music production, sound design, composition, and audio engineering.

Built around a pattern-based workflow, Haze combines a modular audio engine, a dedicated graphical interface, and an extensible plugin architecture in a unified production environment.

The project prioritizes performance, reliability, usability, and native platform integration.

## Features

| Component | Capabilities |
| :--- | :--- |
| Composition | Pattern sequencing, step sequencer, piano roll |
| Arrangement | Audio, pattern and automation clips |
| Mixing | Channel routing, sends, sidechains and effect chains |
| Instruments | Built-in synthesizers, samplers and external instruments |
| Audio | Recording, sample editing and time stretching |
| MIDI | Recording, controller mapping, import and export |
| Plugins | CLAP, VST3 and VST2 |
| Rendering | GPU acceleration through Vulkan and OpenGL |
| Export | WAV, FLAC, MP3 and OGG |
| Customization | Themes and interface preferences |

Plugin availability and individual capabilities may vary by platform and build configuration.

## Platforms

Haze is developed as a native cross-platform application, without relying on compatibility layers to run on supported operating systems.

| Platform | Windowing | Audio backends |
| :--- | :--- | :--- |
| <img src="https://cdn.simpleicons.org/windows/888888" width="16" /> Windows | Win32 | WASAPI, ASIO |
| <img src="https://cdn.simpleicons.org/linux/888888" width="16" /> Linux | X11, Wayland | ALSA, PulseAudio, PipeWire¹, JACK |
| <img src="https://cdn.simpleicons.org/apple/888888" width="16" /> macOS | AppKit | Core Audio |

¹ PipeWire through its PulseAudio compatibility interface.

Native Wayland integration is under active development.

## Architecture

Haze is organized as a modular Rust workspace, with explicit boundaries between audio processing, application runtime, project management, plugin hosting, and graphical rendering.

| Layer | Responsibility |
| :--- | :--- |
| Runtime | Application lifecycle, scheduling and resource management |
| Audio | Real-time processing, DSP and audio engine |
| UI | Rendering, widgets, editors and interaction |
| Shell | Window management and platform integration |
| Project | Serialization, sessions and project compatibility |
| Plugins | Plugin hosting, communication and built-in instruments |

### Engineering principles

- Real-time audio reliability.
- Predictable resource consumption.
- Responsive, GPU-accelerated interfaces.
- Modular and maintainable architecture.
- Native operating system integration.
- Long-term project compatibility.

## Project compatibility

Haze uses `.hz` as its native project format.

| Format | Description |
| :--- | :--- |
| `.hz` | Native Haze project |
| `.flp` | FL Studio project import |
| `.mid` | MIDI import and export |

FL Studio project import supports projects from FL Studio 10 and later. Compatibility is continuously being improved and may vary depending on project contents, plugins and format versions.

## Building from source

### Requirements

- Stable Rust toolchain
- Cargo
- Platform-specific audio and graphics development libraries

See [Development documentation](docs/development.md) for platform-specific dependencies.

### Build and run

```sh
git clone https://github.com/kiammota/haze.git
cd haze
cargo run -p haze --release
```

### Linux / macOS

To skip rebuilding built-in plugins during development:

```sh
HAZE_NO_PLUGIN_BUILD=1 cargo run -p haze --release
```

### Windows

```powershell
$env:HAZE_NO_PLUGIN_BUILD = "1"
cargo run -p haze --release
```

### Native Wayland

```sh
HAZE_WAYLAND=1 cargo run -p haze --release
```

### Open a project

```sh
cargo run -p haze --release -- project.hz
```

## Development

Haze is currently under active development toward its initial stable release.

Development priorities include:

- Runtime stabilization and resource efficiency.
- Audio engine reliability.
- Project persistence and compatibility.
- Plugin hosting and isolation.
- Interface refinement.
- Cross-platform consistency.

See the [roadmap](ROADMAP.md) and [feature status](docs/status.md) for current progress.

Haze is not yet considered production-ready. Keep backups of important projects.

## Contributing

Contributions are welcome across audio engineering, systems programming, interface development, platform integration, testing and documentation.

```sh
cargo fmt --all
cargo test --workspace
```

Read the [contribution guidelines](CONTRIBUTING.md) before submitting a pull request.

## License

Haze is distributed under the [GNU General Public License v3.0 or later](LICENSE).

Haze is derived from Lemon Studio and is developed independently. Original copyright notices and third-party licenses are preserved.

See [Third-party notices](THIRD-PARTY-NOTICES.txt) for attribution and licensing information.

Haze is not affiliated with Image-Line Software, Steinberg Media Technologies GmbH, or their respective products.

---

<div align="center">

**Haze**

Free software for music creation.

[GitHub](https://github.com/kiammota/haze) ·
[Issues](https://github.com/kiammota/haze/issues) ·
[Roadmap](ROADMAP.md)

</div>
