 <div align="center">

<img src="docs/assets/haze-banner.webp" alt="Haze — Create, arrange, record, and mix in a native cross-platform workspace" width="100%">

# Haze

**Free and open-source music production.**

*Make music. Break things. Fix the mix.*

[![Rust](https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-GPL--3.0--or--later-blue?style=flat-square)](LICENSE)
[![Development](https://img.shields.io/badge/Development-Active-238636?style=flat-square)](docs/release-readiness-1.0.md)

![Windows](https://img.shields.io/badge/Windows-18181B?style=flat-square&logo=windows&logoColor=white)
![Linux](https://img.shields.io/badge/Linux-18181B?style=flat-square&logo=linux&logoColor=white)
![macOS](https://img.shields.io/badge/macOS-18181B?style=flat-square&logo=apple&logoColor=white)

[Features](#features) ·
[Downloads](https://github.com/kiammota/haze/releases) ·
[Release readiness](docs/release-readiness-1.0.md) ·
[Contributing](CONTRIBUTING.md)

[![Glass Current session in Haze](docs/assets/glass-current-haze.webp)](examples/glass-current.hz)

*Glass Current* — an original Haze session. Select the screenshot to download the project.

</div>

---

## What is Haze?

Haze is a free and open-source digital audio workstation written in Rust.

Built for composition, sound design, recording, arrangement and mixing, Haze brings together instruments, effects, sequencing and audio production in a single environment.

No subscriptions. No artificial limitations. No asking permission to make music.

Just software, sound, and an unreasonable amount of engineering.

## Features

| Component | Capabilities |
| :--- | :--- |
| Composition | Pattern sequencing, step sequencer, piano roll |
| Arrangement | Audio, pattern and automation clips |
| Mixing | Channel routing, sends, sidechains and effect chains |
| Instruments | Native synthesizers, samplers and external instruments |
| Audio | Recording, sample editing and time stretching |
| MIDI | Recording, controller mapping, import and export |
| Plugins | CLAP, VST3 and VST2 |
| Graphics | GPU acceleration through Vulkan and OpenGL |
| Export | WAV, FLAC, MP3 and OGG |
| Customization | Themes and interface preferences |

Haze is actively developed. Feature completeness, compatibility and stability vary.

See [feature status](docs/status.md) for implementation details.

## Development status

Haze is working toward its first stable release.

Current engineering priorities include:

- Real-time audio reliability.
- Runtime stabilization and resource management.
- Responsive graphical rendering.
- Native instruments and effects.
- Project integrity and interoperability.
- Interface and workflow refinement.
- Cross-platform reliability.

**Is it production-ready?** Not yet.

Your music deserves backups. So does your sanity.

See the [1.0 release readiness record](docs/release-readiness-1.0.md) for development milestones.

## Project compatibility

Haze uses `.hz` as its native project format.

| Format | Support |
| :--- | :--- |
| `.hz` | Native project format |
| `.flp` | FL Studio project import |
| `.mid` | MIDI import and export |

FL Studio project compatibility is continuously improving. Imported projects may behave differently depending on format versions, plugins, automation and audio processing settings.

Haze does not require FL Studio to operate.

We believe in interoperability. We also believe that reverse engineering someone else's project format is a perfectly reasonable way to spend a weekend.

## Platforms

Haze is designed as a native cross-platform application.

| Platform | Windowing | Audio backends |
| :--- | :--- | :--- |
| Windows | Win32 | WASAPI, ASIO |
| Linux | Wayland, X11 | ALSA, PulseAudio, PipeWire¹, JACK |
| macOS | AppKit | Core Audio |

¹ PipeWire through its PulseAudio compatibility interface.

Platform support and backend availability depend on the current build and development status.

## Getting started

Visit [Releases](https://github.com/kiammota/haze/releases) for available builds.

### Building from source

Requirements:

- Rust toolchain
- Cargo
- Platform-specific audio and graphics development libraries

See [development documentation](docs/development.md) for detailed requirements.

```sh
git clone https://github.com/kiammota/haze.git
cd haze
cargo run -p haze --release
```

### Development builds

To skip rebuilding built-in plugins on Linux or macOS:

```sh
HAZE_NO_PLUGIN_BUILD=1 cargo run -p haze --release
```

On Windows:

```powershell
$env:HAZE_NO_PLUGIN_BUILD = "1"
cargo run -p haze --release
```

## Architecture

Haze is built as a modular Rust workspace, with explicit boundaries between real-time audio processing, application infrastructure and user-facing functionality.

| Layer | Responsibility |
| :--- | :--- |
| Audio | Real-time processing, DSP and audio engine |
| Runtime | Application lifecycle, scheduling and resource management |
| UI | Editors, widgets, visualization and graphical rendering |
| Shell | Window management and native platform integration |
| Project | Sessions, serialization and interoperability |
| Plugins | Native instruments, effects and external plugin hosting |

### Engineering principles

- Real-time audio safety.
- Efficient and predictable resource consumption.
- Responsive graphical interfaces.
- Modular, maintainable implementations.
- Native platform integration.
- Project integrity and long-term compatibility.
- Independent engineering and respect for intellectual property.

We take audio engineering seriously. Ourselves, occasionally.

## Contributing

Haze welcomes developers, musicians, producers, sound designers, testers and anyone interested in making music software better.

You can contribute by:

- Reporting bugs and regressions.
- Suggesting workflow improvements.
- Testing platform and plugin compatibility.
- Improving performance and stability.
- Developing instruments and effects.
- Improving documentation and accessibility.

Start with issues labeled [`good first issue`](https://github.com/kiammota/haze/labels/good%20first%20issue) or [`help wanted`](https://github.com/kiammota/haze/labels/help%20wanted).

Before contributing, read:

- [Contribution Guidelines](CONTRIBUTING.md)
- [Code of Conduct](CODE_OF_CONDUCT.md)
- [Development Documentation](docs/development.md)
- [Documentation Index](docs/README.md)

Pull requests are welcome. Regressions are not. But apparently, they also like submitting themselves.

## Origins and attribution

Haze is maintained by **Kiam Mota**. It originated as a fork of [Lemon Studio](https://github.com/ItsAlphaNeon/Lemon-Studio), created by **ItsAlphaNeon** and its contributors.

Original copyright notices and applicable third-party licenses are preserved. See [AUTHORS](AUTHORS), [contributor history](https://github.com/kiammota/haze/graphs/contributors) and [third-party notices](THIRD-PARTY-NOTICES.txt).

## License

Haze is distributed under the [GNU General Public License v3.0 or later](LICENSE).

All contributions must comply with the project's licensing and clean-room engineering requirements.

Haze is not affiliated with Image-Line Software, Steinberg Media Technologies GmbH or their respective products.
