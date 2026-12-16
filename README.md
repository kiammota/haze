<div align="center">
<h1>Haze</h1>
<p>A free and open-source pattern-based digital audio workstation written in Rust — focused on a faithful classic DAW workflow, a restructured GUI, and open collaboration.</p>
<p>
<a href="https://github.com/kiammota/LemonStudioFork/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/kiammota/LemonStudioFork/ci.yml?branch=main&style=flat-square&label=CI"></a>
<a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue?style=flat-square"></a>
<img alt="Status: active fork" src="https://img.shields.io/badge/status-active_development-ffe066?style=flat-square">
<a href="CONTRIBUTING.md"><img alt="PRs Welcome" src="https://img.shields.io/badge/PRs-welcome-brightgreen?style=flat-square"></a>
</p>
<p>
<a href="CONTRIBUTING.md"><b>Contributing</b></a> ·
<a href="https://github.com/kiammota/LemonStudioFork/issues"><b>Issues</b></a> ·
<a href="https://github.com/kiammota/LemonStudioFork/pulls"><b>Pull Requests</b></a> ·
<a href="https://github.com/ItsAlphaNeon/Lemon-Studio"><b>Original Upstream</b></a>
</p>
<br>
<img alt="Haze with a song in the arranger, the instrument rack and the piano roll open" src="docs/assets/screenshot.webp" width="900">
</div>
---
About Haze
Haze is an independent, community-open fork of ItsAlphaNeon/Lemon-Studio — if you appreciate the foundation it started from, please go give the original repository a ⭐!
While the upstream project is closed to external code contributions during pre-alpha, Haze exists to evolve fast in the open around three core goals:
Faithful DAW workflow reconstruction. Closer parity with the classic pattern-based DAW experience you already know — from step sequencing and piano roll muscle memory to mixer routing, keyboard shortcuts, and `.flp` project interoperability.
GUI restructuring. A cleaner, more ergonomic, and more responsive interface layout across windows, panels, menus, and high-DPI scaling.
Completely open to Pull Requests. Bug fixes, UI/UX improvements, workflow parity, and new features are welcome. See CONTRIBUTING.md to get started.
> [!WARNING]
> **Pre-alpha codebase.** Expect incomplete controls, breaking changes, and rough edges while Haze is actively rebuilt and polished. Keep backups of any important projects.
Features
Instrument rack. Click steps to build beats, with per-instrument loops, swing, and mini piano rolls.
Piano roll. Draw notes, edit velocity and control lanes, and quantize, chop, strum, arpeggiate, or randomize them.
Arranger. Paint pattern, audio, and automation clips, mark sections, manage multiple arrangements in one project, and launch clips live in performance mode.
Mixer. Route any track to any other, stack effects in slots, and feed sidechains with plugin delay compensation (PDC).
Automation. Automate instrument, mixer, and plugin parameters with clips or live recording.
Recording and audio editing. Record MIDI/audio and edit samples in Tesla, the built-in audio editor.
Time stretching. Fit samples and audio clips to your project tempo.
Export. Render the full song, patterns, or stems to WAV, FLAC, MP3, and OGG, plus MIDI import/export.
MIDI controllers. Map hardware knobs, faders, and buttons with MIDI learn.
Themes. Pick from 25 built-in themes or customize your own.
Plugin hosting. Load external CLAP, VST3, and VST2 instruments and effects.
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
Project files
Haze saves projects in `.lemon` format and can also open `.flp` projects (FL Studio 10 and later) without modifying the original file. Since `.flp` interoperability is still evolving, always work on copies.
Supported Platforms
System	Requirements	Audio backends
Windows	Windows 10 or 11, x64	WASAPI, ASIO
Linux	x64, X11 (or Wayland via XWayland)	PulseAudio / PipeWire, ALSA, JACK
macOS	macOS 11 or newer (Apple Silicon)	Core Audio
Build from source
You need Rust (stable, 1.89 or newer) and platform audio/windowing dependencies (see docs/development.md):
```bash
git clone https://github.com/kiammota/LemonStudioFork.git haze
cd haze
cargo run -p lemonstudio --release
```
The first build compiles both the DAW and its built-in VST3/CLAP plugins, so it takes a few minutes. Subsequent builds only recompile what changed (set `OPENSTUDIO_NO_PLUGIN_BUILD=1` to skip plugin bundling during rapid UI iteration).
Contributing
Pull Requests are completely welcome! Whether you want to fix a bug, improve GUI ergonomics, bring a classic DAW shortcut/workflow closer to muscle memory, or polish DSP/plugin hosting, read CONTRIBUTING.md and open a PR.
For workspace layout, CLI flags, rendering/testing tools, and coding conventions, see docs/development.md and docs/status.md.
License
Copyright (C) 2026 ItsAlphaNeon, the original Lemon Studio contributors, and Haze contributors. Each source file names its copyright holders in its header.
This project is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License, version 3 or (at your option) any later version. Windows builds include the ASIO SDK under its GPLv3 option, making those builds GPLv3. See LICENSE for full terms.
Third-party components keep their respective copyrights and licenses; see THIRD-PARTY-NOTICES.txt.
Trademarks
FL Studio is a trademark of Image-Line Software. Haze is an independent open-source project and is not affiliated with, sponsored by, or endorsed by Image-Line Software. FL Studio and `.flp` are referenced solely to describe interoperability.
<img alt="ASIO Compatible logo" src="crates/os-app/asiosdk/logo/ASIO-compatible-logo-Steinberg-TM-BW.png" width="96">
VST and ASIO are registered trademarks of Steinberg Media Technologies GmbH. All other trademarks are the property of their respective owners.