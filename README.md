<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/assets/logo-light.png">
  <img alt="Lemon Studio Fork" src="docs/assets/logo-light.png" width="520">
</picture>

<p>A community-driven fork of Lemon Studio — a free and open-source digital audio workstation written in Rust, focused on a faithful classic pattern-based DAW workflow, a restructured GUI, and open collaboration.</p>

<p>
  <a href="https://github.com/kiammota/LemonStudioFork/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/kiammota/LemonStudioFork/ci.yml?branch=main&style=flat-square&label=CI"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue?style=flat-square"></a>
  <img alt="Status: active fork" src="https://img.shields.io/badge/status-active_fork-ffe066?style=flat-square">
  <a href="CONTRIBUTING.md"><img alt="PRs Welcome" src="https://img.shields.io/badge/PRs-welcome-brightgreen?style=flat-square"></a>
</p>

<p>
  <a href="https://github.com/ItsAlphaNeon/Lemon-Studio"><b>Upstream (Original Repo)</b></a> ·
  <a href="CONTRIBUTING.md"><b>Contributing</b></a> ·
  <a href="https://github.com/kiammota/LemonStudioFork/issues"><b>Issues</b></a> ·
  <a href="https://github.com/kiammota/LemonStudioFork/pulls"><b>Pull Requests</b></a>
</p>

<br>

<img alt="Lemon Studio with a song in the arranger, the instrument rack and the piano roll open" src="docs/assets/screenshot.webp" width="900">

</div>

---

## About this Fork

This repository is a fork of **[ItsAlphaNeon/Lemon-Studio](https://github.com/ItsAlphaNeon/Lemon-Studio)** — please go give the original project a ⭐!

While the upstream project is currently closed to outside code contributions during its pre-alpha phase, **this fork exists to move fast with the community** around three core goals:

1. **Faithful DAW workflow reconstruction.** Closer parity with the classic pattern-based DAW experience you already know — from step sequencing and piano roll muscle memory to mixer routing, shortcuts, and `.flp` project interoperability.
2. **GUI restructuring.** A cleaner, more ergonomic, and more responsive interface layout across windows, panels, menus, and high-DPI scaling.
3. **Completely open to Pull Requests.** Bug fixes, UI/UX improvements, workflow parity, and new features are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) to get started.

> [!WARNING]
> **Inherited pre-alpha codebase.** Expect incomplete controls, breaking changes, and rough edges while features are actively rebuilt and polished. Keep backups of any important projects.

## What is Lemon Studio?

Lemon Studio is a pattern-based digital audio workstation written in Rust for Windows, Linux, and macOS. You build patterns in the instrument rack and piano roll, lay them out as a song in the arranger, and mix them in the mixer. It ships with its own built-in instruments and effects and hosts external CLAP, VST3, and VST2 plugins.

## Features

- **Instrument rack.** Click steps to build beats, with per-instrument loops, swing, and mini piano rolls.
- **Piano roll.** Draw notes, edit velocity and control lanes, and quantize, chop, strum, arpeggiate, or randomize them.
- **Arranger.** Paint pattern, audio, and automation clips, mark sections, manage multiple arrangements in one project, and launch clips live in performance mode.
- **Mixer.** Route any track to any other, stack effects in slots, and feed sidechains with plugin delay compensation (PDC).
- **Automation.** Automate instrument, mixer, and plugin parameters with clips or live recording.
- **Recording and audio editing.** Record MIDI/audio and edit samples in Tesla, the built-in audio editor.
- **Time stretching.** Fit samples and audio clips to your project tempo.
- **Export.** Render the full song, patterns, or stems to WAV, FLAC, MP3, and OGG, plus MIDI import/export.
- **MIDI controllers.** Map hardware knobs, faders, and buttons with MIDI learn.
- **Themes.** Pick from 25 built-in themes or customize your own.

<table>
  <tr>
    <td width="50%"><a href="docs/assets/screenshot-instrument-rack.webp"><img alt="The instrument rack: a column of named instruments, each with a row of steps" src="docs/assets/screenshot-instrument-rack.webp"></a></td>
    <td width="50%"><a href="docs/assets/screenshot-piano-roll.webp"><img alt="The piano roll with a melody over chords, and a velocity lane below" src="docs/assets/screenshot-piano-roll.webp"></a></td>
  </tr>
  <tr>
    <td align="center"><sub>Instrument rack</sub></td>
    <td align="center"><sub>Piano roll</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/assets/screenshot-arranger.webp"><img alt="The arranger holding a 64-bar song of pattern, audio and automation clips under section markers" src="docs/assets/screenshot-arranger.webp"></a></td>
    <td width="50%"><a href="docs/assets/screenshot-mixer.webp"><img alt="The mixer with named tracks, faders and a column of effect slots for the selected track" src="docs/assets/screenshot-mixer.webp"></a></td>
  </tr>
  <tr>
    <td align="center"><sub>Arranger</sub></td>
    <td align="center"><sub>Mixer</sub></td>
  </tr>
</table>

### Built-in plugins

30 built-in plugins are included (all except Lemon MIDI Out and Lemon Container can also be built as standalone VST3 and CLAP plugins for other DAWs):

| Kind | Plugins |
|---|---|
| Instruments | Lemon Sampler, Lemon Trio, Citrus, Smith, Lemon Slicer, Lemon Drum Sampler, Lemon SoundFont Player |
| Effects | Lemon Parametric EQ, Lemon Limiter, Lemon Reverb, Lemon Delay, Lemon Chorus, Lemon Flanger, Lemon Phaser, Lemon Filter, Lemon Vocoder, Lemon Soft Clipper, Lemon Fast Distortion, Lemon Transient Processor, Lemon Balance, Lemon Stereo Enhancer, Lemon Stereo Shaper, Pulp Filter, Press, Lemon Drop |
| Controllers | Lemon Peak Controller, Lemon Formula Controller |
| Tools | Tesla, Lemon MIDI Out, Lemon Container |

### Project files

Projects are saved in the `.lemon` format. The DAW can also open `.flp` projects saved by FL Studio 10 and later and convert them to `.lemon` without modifying the original file. Since `.flp` interoperability is still evolving, always work on copies.

## Supported Platforms

| System | Requirements | Audio backends |
|---|---|---|
| Windows | Windows 10 or 11, x64 | WASAPI, ASIO |
| Linux | x64, X11 (or Wayland via XWayland) | PulseAudio / PipeWire, ALSA, JACK |
| macOS | macOS 11 or newer (Apple Silicon) | Core Audio |

## Build from source

You need [Rust](https://rustup.rs/) (stable, **1.89 or newer**) and platform audio/windowing dependencies (see [docs/development.md](docs/development.md)):

```bash
git clone https://github.com/kiammota/LemonStudioFork.git
cd LemonStudioFork
cargo run -p lemonstudio --release
```

The first build compiles both the DAW and its built-in VST3/CLAP plugins, so it takes a few minutes. Subsequent builds only recompile what changed (set `OPENSTUDIO_NO_PLUGIN_BUILD=1` to skip plugin bundling during rapid UI iteration).

## Contributing

**Pull Requests are completely welcome!** Whether you want to fix a bug, improve GUI ergonomics, bring a classic DAW shortcut/workflow closer to muscle memory, or polish DSP/plugin hosting, read [CONTRIBUTING.md](CONTRIBUTING.md) and open a PR.

For workspace layout, CLI flags, rendering/testing tools, and coding conventions, see [docs/development.md](docs/development.md) and [docs/status.md](docs/status.md).

## License

Copyright (C) 2026 ItsAlphaNeon, the Lemon Studio contributors, and LemonStudioFork contributors. Each source file names its copyright holders in its header.

This project is free software: you can redistribute it and/or modify it under the terms of the [GNU General Public License](LICENSE), version 3 or (at your option) any later version. Windows builds include the ASIO SDK under its GPLv3 option, making those builds GPLv3. See [LICENSE](LICENSE) for full terms.

Third-party components keep their respective copyrights and licenses; see [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

**Upstream author's request (not a license term):** ItsAlphaNeon requested that Lemon Studio's code not be used in ArtCraft. This is a courtesy request only and adds no restriction to the GPL.

## Trademarks

FL Studio is a trademark of Image-Line Software. This project is an independent open-source fork and is not affiliated with, sponsored by, or endorsed by Image-Line Software. FL Studio and `.flp` are referenced solely to describe interoperability.

<img alt="ASIO Compatible logo" src="crates/os-app/asiosdk/logo/ASIO-compatible-logo-Steinberg-TM-BW.png" width="96">

VST and ASIO are registered trademarks of Steinberg Media Technologies GmbH. All other trademarks are the property of their respective owners.
