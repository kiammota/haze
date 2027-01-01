<div align="center">

<img src="docs/assets/haze-banner.webp" alt="Haze — Digital Audio Workstation" width="100%">

# Haze

**A free and open-source digital audio workstation for Windows, Linux and macOS.**

[![CI](https://github.com/kiammota/haze/actions/workflows/ci.yml/badge.svg)](https://github.com/kiammota/haze/actions)
[![License](https://img.shields.io/badge/License-GPL--3.0--or--later-blue?style=flat-square)](LICENSE)
[![Release](https://img.shields.io/github/v/release/kiammota/haze?style=flat-square)](https://github.com/kiammota/haze/releases)

[Download](https://github.com/kiammota/haze/releases) ·
[Features](#features) ·
[Build](#build-from-source) ·
[Documentation](docs/README.md) ·
[Contributing](CONTRIBUTING.md)

[![Glass Current in Haze](docs/assets/glass-current-haze.webp)](examples/glass-current.hz)

*Glass Current — an original Haze project.*

</div>

---

Haze is a digital audio workstation for composing, recording, arranging and mixing music.

Work with patterns, audio clips and automation in the Playlist, write melodies and chords in the Piano Roll, and build instrument and effect chains in the Mixer. Haze supports native instruments and external CLAP, VST3 and VST2 plugins.

Projects are saved in the native `.hz` format. Haze can also import FL Studio projects and MIDI files.

## Features

### Playlist

Arrange songs using audio, pattern and automation clips.

- Move, split, resize, duplicate and group clips.
- Edit multiple clips at once.
- Adjust clip gain, fades, pitch and time stretch.
- Loop selected regions.
- Undo and redo edits.

Audio editing is non-destructive. Multiple clips can reference the same source audio while keeping their own positions, offsets and playback settings.

### Piano Roll

Write and edit MIDI patterns directly in the Piano Roll.

Draw notes, adjust their length and velocity, move selections and work with grid snapping. Play instruments using a MIDI controller or the computer keyboard.

Patterns can be reused throughout the Playlist.

### Audio editing

Import samples, record audio and edit clips in the arrangement.

Use pitch, resampling and time stretching to fit recordings and samples to the project. Clips can be trimmed and rearranged while preserving their source audio.

### Mixer

Route instruments and audio through mixer channels, insert effects and build buses.

The Mixer provides:

- Volume, pan, mute and solo controls.
- Effect slots and plugin editors.
- Sends and channel routing.
- Automation of supported parameters.
- Level meters for monitoring the signal.

### Instruments and effects

Use Haze's native instruments and effects or load external plugins.

| Plugin format | Support |
| :--- | :--- |
| CLAP | Supported |
| VST3 | Supported |
| VST2 | Supported |

Haze includes plugin scanning and an isolated hosting system for external plugins.

Plugin availability depends on the operating system and the formats supported by each plugin.

### Automation

Control project parameters over time with automation clips.

Edit automation in the Playlist and use it to shape volume, panning, instrument parameters and effect settings throughout a song.

### Recording and export

Record audio and MIDI into projects and export finished arrangements.

| Format | Use |
| :--- | :--- |
| WAV | Uncompressed audio |
| FLAC | Lossless audio |
| MP3 | Compressed audio |
| OGG | Compressed audio |
| MIDI | Note and performance data |

Export individual tracks as stems for mixing or further production in another DAW.

### Project files

Haze uses `.hz` for native projects.

| Format | Description |
| :--- | :--- |
| `.hz` | Native Haze project |
| `.flp` | FL Studio project import |
| `.mid` | MIDI import and export |

FLP import uses [OpenFLP](https://github.com/kiammota/openflp) to interpret project data.

Compatibility depends on the FL Studio version, available plugins and supported project features. See [project compatibility](docs/status.md) for current limitations.

## Downloads

Get available builds from [GitHub Releases](https://github.com/kiammota/haze/releases).

Haze targets Windows, Linux and macOS. Available packages and platform support may vary between releases.

## Build from source

### Requirements

- Rust and Cargo
- Platform-specific audio and graphics development libraries

See [development documentation](docs/development.md) for installation instructions and platform requirements.

```sh
git clone https://github.com/kiammota/haze.git
cd haze
cargo run -p haze --release
```

To skip rebuilding native plugins during development on Linux or macOS:

```sh
HAZE_NO_PLUGIN_BUILD=1 cargo run -p haze --release
```

On Windows:

```powershell
$env:HAZE_NO_PLUGIN_BUILD = "1"
cargo run -p haze --release
```

## Architecture

Haze is organized as a modular workspace.

| Component | Responsibility |
| :--- | :--- |
| Audio | Audio processing, DSP and real-time engine |
| Runtime | Application lifecycle and scheduling |
| UI | Playlist, Piano Roll, Mixer and interface components |
| Shell | Native windows and platform integration |
| Project | Project serialization and format import |
| Plugins | Native instruments, effects and external plugin hosting |

The audio engine is separated from the graphical interface and project management to keep real-time processing predictable.

See the [documentation index](docs/README.md) for more details.

## Development status

Haze is approaching its first stable release. Some features are still being refined, and compatibility may vary across platforms.

Current priorities include:

- Audio engine stability and low-latency playback.
- Reliable external plugin hosting.
- Project integrity and recovery.
- FLP import fidelity.
- Recording, editing and automation.
- Cross-platform testing and distribution.

See [1.0 release readiness](docs/release-readiness-1.0.md) and [feature status](docs/status.md) for progress.

Keep backups of important projects while using development builds.

## Contributing

Contributions are welcome from developers, musicians and testers.

You can help by reporting bugs, testing plugins, improving documentation or contributing code.

Before submitting a pull request, read [CONTRIBUTING.md](CONTRIBUTING.md).

For development setup and workspace instructions, see [development documentation](docs/development.md).

## Credits

Haze is maintained by [Kiam Mota](https://github.com/kiammota).

The project originated as a fork of [Lemon Studio](https://github.com/ItsAlphaNeon/Lemon-Studio), created by [ItsAlphaNeon](https://github.com/ItsAlphaNeon) and its contributors.

See [AUTHORS](AUTHORS) and the [contributor history](https://github.com/kiammota/haze/graphs/contributors) for contributions.

Third-party licenses are listed in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

## License

Haze is distributed under the [GNU General Public License v3.0 or later](LICENSE).

Haze is an independent project and is not affiliated with Image-Line or Steinberg.