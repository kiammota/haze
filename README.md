&lt;div align=&quot;center&quot;&gt;

&lt;h1&gt;Haze&lt;/h1&gt;

&lt;p&gt;A free and open-source pattern-based digital audio workstation written in Rust — focused on a faithful classic DAW workflow, a restructured GUI, and open collaboration.&lt;/p&gt;

&lt;p&gt;
&lt;a href=&quot;https://github.com/kiammota/LemonStudioFork/actions/workflows/ci.yml&quot;&gt;&lt;img alt=&quot;CI&quot; src=&quot;https://img.shields.io/github/actions/workflow/status/kiammota/LemonStudioFork/ci.yml?branch=main&amp;style=flat-square&amp;label=CI&quot;&gt;&lt;/a&gt;
&lt;a href=&quot;LICENSE&quot;&gt;&lt;img alt=&quot;License: GPL-3.0-or-later&quot; src=&quot;https://img.shields.io/badge/license-GPL--3.0--or--later-blue?style=flat-square&quot;&gt;&lt;/a&gt;
&lt;img alt=&quot;Status: active fork&quot; src=&quot;https://img.shields.io/badge/status-active_development-ffe066?style=flat-square&quot;&gt;
&lt;a href=&quot;CONTRIBUTING.md&quot;&gt;&lt;img alt=&quot;PRs Welcome&quot; src=&quot;https://img.shields.io/badge/PRs-welcome-brightgreen?style=flat-square&quot;&gt;&lt;/a&gt;
&lt;/p&gt;

&lt;p&gt;
&lt;a href=&quot;CONTRIBUTING.md&quot;&gt;&lt;b&gt;Contributing&lt;/b&gt;&lt;/a&gt; ·
&lt;a href=&quot;https://github.com/kiammota/LemonStudioFork/issues&quot;&gt;&lt;b&gt;Issues&lt;/b&gt;&lt;/a&gt; ·
&lt;a href=&quot;https://github.com/kiammota/LemonStudioFork/pulls&quot;&gt;&lt;b&gt;Pull Requests&lt;/b&gt;&lt;/a&gt; ·
&lt;a href=&quot;https://github.com/ItsAlphaNeon/Lemon-Studio&quot;&gt;&lt;b&gt;Original Upstream&lt;/b&gt;&lt;/a&gt;
&lt;/p&gt;

&lt;img alt=&quot;Haze with a song in the arranger, the instrument rack and the piano roll open&quot; src=&quot;docs/assets/screenshot.webp&quot; width=&quot;900&quot;&gt;

&lt;/div&gt;

## About Haze

**Haze** is an independent, community-open fork of [ItsAlphaNeon/Lemon-Studio](https://github.com/ItsAlphaNeon/Lemon-Studio) — if you appreciate the foundation it started from, please go give the original repository a ⭐!

While the upstream project is closed to external code contributions during pre-alpha, **Haze** exists to evolve fast in the open around three core goals:

1. **Faithful DAW workflow reconstruction.** Closer parity with the classic pattern-based DAW experience you already know — from step sequencing and piano roll muscle memory to mixer routing, keyboard shortcuts, and `.flp` project interoperability.

2. **GUI restructuring.** A cleaner, more ergonomic, and more responsive interface layout across windows, panels, menus, and high-DPI scaling.

3. **Completely open to Pull Requests.** Bug fixes, UI/UX improvements, workflow parity, and new features are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) to get started.

> \[!WARNING\]
> **Pre-alpha codebase.** Expect incomplete controls, breaking changes, and rough edges while Haze is actively rebuilt and polished. Keep backups of any important projects.

## Features

* **Instrument rack.** Click steps to build beats, with per-instrument loops, swing, and mini piano rolls.

* **Piano roll.** Draw notes, edit velocity and control lanes, and quantize, chop, strum, arpeggiate, or randomize them.

* **Arranger.** Paint pattern, audio, and automation clips, mark sections, manage multiple arrangements in one project, and launch clips live in performance mode.

* **Mixer.** Route any track to any other, stack effects in slots, and feed sidechains with plugin delay compensation (PDC).

* **Automation.** Automate instrument, mixer, and plugin parameters with clips or live recording.

* **Recording and audio editing.** Record MIDI/audio and edit samples in Tesla, the built-in audio editor.

* **Time stretching.** Fit samples and audio clips to your project tempo.

* **Export.** Render the full song, patterns, or stems to WAV, FLAC, MP3, and OGG, plus MIDI import/export.

* **MIDI controllers.** Map hardware knobs, faders, and buttons with MIDI learn.

* **Themes.** Pick from 25 built-in themes or customize your own.

* **Plugin hosting.** Load external CLAP, VST3, and VST2 instruments and effects.

&lt;table&gt;
&lt;tr&gt;
&lt;td width=&quot;50%&quot;&gt;&lt;a href=&quot;docs/assets/screenshot-instrument-rack.webp&quot;&gt;&lt;img alt=&quot;The instrument rack: a column of named instruments, each with a row of steps&quot; src=&quot;docs/assets/screenshot-instrument-rack.webp&quot;&gt;&lt;/a&gt;&lt;/td&gt;
&lt;td width=&quot;50%&quot;&gt;&lt;a href=&quot;docs/assets/screenshot-piano-roll.webp&quot;&gt;&lt;img alt=&quot;The piano roll with a melody over chords, and a velocity lane below&quot; src=&quot;docs/assets/screenshot-piano-roll.webp&quot;&gt;&lt;/a&gt;&lt;/td&gt;
&lt;/tr&gt;
&lt;tr&gt;
&lt;td align=&quot;center&quot;&gt;&lt;sub&gt;Instrument rack&lt;/sub&gt;&lt;/td&gt;
&lt;td align=&quot;center&quot;&gt;&lt;sub&gt;Piano roll&lt;/sub&gt;&lt;/td&gt;
&lt;/tr&gt;
&lt;tr&gt;
&lt;td width=&quot;50%&quot;&gt;&lt;a href=&quot;docs/assets/screenshot-arranger.webp&quot;&gt;&lt;img alt=&quot;The arranger holding a 64-bar song of pattern, audio and automation clips under section markers&quot; src=&quot;docs/assets/screenshot-arranger.webp&quot;&gt;&lt;/a&gt;&lt;/td&gt;
&lt;td width=&quot;50%&quot;&gt;&lt;a href=&quot;docs/assets/screenshot-mixer.webp&quot;&gt;&lt;img alt=&quot;The mixer with named tracks, faders and a column of effect slots for the selected track&quot; src=&quot;docs/assets/screenshot-mixer.webp&quot;&gt;&lt;/a&gt;&lt;/td&gt;
&lt;/tr&gt;
&lt;tr&gt;
&lt;td align=&quot;center&quot;&gt;&lt;sub&gt;Arranger&lt;/sub&gt;&lt;/td&gt;
&lt;td align=&quot;center&quot;&gt;&lt;sub&gt;Mixer&lt;/sub&gt;&lt;/td&gt;
&lt;/tr&gt;
&lt;/table&gt;

### Project files

Haze saves projects in `.lemon` format and can also open `.flp` projects (FL Studio 10 and later) without modifying the original file. Since `.flp` interoperability is still evolving, always work on copies.

## Supported Platforms

| System | Requirements | Audio backends | 
| ----- | ----- | ----- | 
| Windows | Windows 10 or 11, x64 | WASAPI, ASIO | 
| Linux | x64, X11 (or Wayland via XWayland) | PulseAudio / PipeWire, ALSA, JACK | 
| macOS | macOS 11 or newer (Apple Silicon) | Core Audio | 

## Build from source

You need [Rust](https://www.google.com/search?q=https%3A%2F%2Frustup.rs%2F) (stable, **1.89 or newer**) and platform audio/windowing dependencies (see [docs/development.md](https://www.google.com/search?q=docs%2Fdevelopment.md)):

```
git clone https://github.com/kiammota/LemonStudioFork.git haze
cd haze
cargo run --bin haze --release

```

The first build compiles both the DAW and its built-in VST3/CLAP plugins, so it takes a few minutes. Subsequent builds only recompile what changed (set `OPENSTUDIO_NO_PLUGIN_BUILD=1` to skip plugin bundling during rapid UI iteration).

## Contributing

**Pull Requests are completely welcome!** Whether you want to fix a bug, improve GUI ergonomics, bring a classic DAW shortcut/workflow closer to muscle memory, or polish DSP/plugin hosting, read [CONTRIBUTING.md](CONTRIBUTING.md) and open a PR.

For workspace layout, CLI flags, rendering/testing tools, and coding conventions, see [docs/development.md](https://www.google.com/search?q=docs%2Fdevelopment.md) and [docs/status.md](https://www.google.com/search?q=docs%2Fstatus.md).

## License

Copyright (C) 2026 ItsAlphaNeon, the original Lemon Studio contributors, and Haze contributors. Each source file names its copyright holders in its header.

This project is free software: you can redistribute it and/or modify it under the terms of the [GNU General Public License](https://www.google.com/search?q=LICENSE), version 3 or (at your option) any later version. Windows builds include the ASIO SDK under its GPLv3 option, making those builds GPLv3. See [LICENSE](https://www.google.com/search?q=LICENSE) for full terms.

Third-party components keep their respective copyrights and licenses; see [THIRD-PARTY-NOTICES.txt](https://www.google.com/search?q=THIRD-PARTY-NOTICES.txt).

## Trademarks

FL Studio is a trademark of Image-Line Software. Haze is an independent open-source project and is not affiliated with, sponsored by, or endorsed by Image-Line Software. FL Studio and `.flp` are referenced solely to describe interoperability.

&lt;img alt=&quot;ASIO Compatible logo&quot; src=&quot;crates/app/asiosdk/logo/ASIO-compatible-logo-Steinberg-TM-BW.png&quot; width=&quot;96&quot;&gt;

VST and ASIO are registered trademarks of Steinberg Media Technologies GmbH. All other trademarks are the property of their respective owners.