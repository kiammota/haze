# Development notes

## Overview

Build and development notes for Haze. See [installers](installers.md) for packaged builds and
[release details](releasing.md) for the update process.

## Running from source

`cargo run -p haze --release` builds and runs Haze. Before Haze starts, it also rebuilds Haze's
own plugins and installs the ones that changed as VST3 and CLAP plugins, in the folders where other DAWs find them. Haze
itself has every one of them built in and needs no plugin files. A plugin that is new or updated in the repository
shows up in other DAWs at the next run. The first run builds every plugin, which takes a few minutes more; later runs
rebuild only what changed. Set `HAZE_NO_PLUGIN_BUILD=1` to skip the plugin build. A Haze installed with
`cargo install` builds nothing: after pulling changes, either run the command above once, or build and install only the
plugins with `python -m eng.scripts.package.plugins --install`.

Open a project directly by passing its path:

```bash
cargo run -p haze --release -- path/to/project.hz
```

The render that `FILE > Export audio` does also runs without a window, hosting the same plugins the app would and without
opening an audio device:

```bash
cargo run -p haze --release -- --render path/to/project.hz out.wav [--rate 48000] [--seconds 30] [--from TICK] [--builtin-only]
```

`--builtin-only` hosts only Haze's own plugins, for a render that is the same on every machine.

On Windows, `haze.exe` is a GUI program: started from Explorer, the Start menu or a shortcut it opens no console
window. Under `cargo run` its output goes to the terminal as before. Started directly from a terminal it prints there too,
but the terminal does not wait for it: for `--render`, add `| Out-Default` in PowerShell (or use `start /wait` in `cmd`)
to wait until the render is done.

## Where things live

`HAZE_USER_DIR` overrides the folder for settings, themes and presets. By default it is:

| System | Folder |
|---|---|
| Windows | `%APPDATA%\Haze` |
| Linux | `$XDG_CONFIG_HOME/Haze` (usually `~/.config/Haze`) |
| macOS | `~/Library/Application Support/Haze` |

Plugins are found in these folders, plus any added in Settings > Plugins:

| System | Folders |
|---|---|
| Windows | `%LOCALAPPDATA%\Programs\Common\{VST3,CLAP}`, `%COMMONPROGRAMFILES%\{VST3,CLAP}` and `CLAP_PATH`. VST2: the folder installers record (`HKEY_LOCAL_MACHINE\SOFTWARE\VST`, `VSTPluginsPath`) and those of `%PROGRAMFILES%\VSTPlugins`, `%PROGRAMFILES%\Steinberg\VSTPlugins`, `%COMMONPROGRAMFILES%\VST2` and `%COMMONPROGRAMFILES%\Steinberg\VST2` that exist |
| Linux | `~/.clap`, `/usr/lib/clap`, `/usr/local/lib/clap` and `CLAP_PATH`; `~/.vst3`, `/usr/lib/vst3` and `/usr/local/lib/vst3`. VST2: `VST_PATH`, else `~/.vst`, `/usr/lib/vst`, `/usr/local/lib/vst` and the `lxvst` folders that exist |
| macOS | `~/Library/Audio/Plug-Ins/{CLAP,VST3,VST}`, `/Library/Audio/Plug-Ins/{CLAP,VST3,VST}` and `CLAP_PATH` |

On Linux, `HAZE_WAYLAND=1` asks for native Wayland even with an X server. On macOS, `HAZE_FACTORY` overrides
where FL Studio's factory content is looked for (by default the newest `/Applications/FL Studio *.app`).

## Tests

```bash
cargo test --workspace
```

Tests that need an audio device are marked `#[ignore]` and run with `cargo test -p session -p app -- --ignored`. Project-file
corpus tests run when `HAZE_FLP_CORPUS` points to a text file listing `.flp` paths; project files are never
committed to this repository. The watermark test (`python -m eng.scripts.validation.watermark`) checks that every source file opens with its
header: a copyright line for each of its copyright holders, its SPDX licence identifier and the project's name.

Every test binary is compiled and linked on its own, so a crate keeps its integration tests in one:
`tests/integration/main.rs` names each file there as a module (run one with `cargo test -p engine --test integration
fx_null`); a new file goes there, not beside it. The crates have no doc tests (`doctest = false`: code in doc comments is
`text` or `ignore`), and a crate without tests has `test = false`; take that out when adding its first test.

## Scripting and assistants

`--control <socket>` lets scripts, tests and AI assistants read and change the open project over a local socket (JSON-RPC
2.0), and `--serve <socket> [project]` does the same without a window. Each change is an undo step named after the
client; clients can be limited to reading or to proposing changes the user accepts. The protocol and its commands are in
[control-plane.md](control-plane.md).

```bash
cargo run -p haze --release -- --control /tmp/haze.sock path/to/project.hz
```

## Command-line tools

| Tool | Purpose |
|---|---|
| `flp-dump` | Print a project file's event stream and verify that it round-trips |
| `haze-render` | Render a project or pattern offline to a WAV file with the engine alone (no hosted plugins, so it does not sound like the app; `--render` above does) |
| `haze-play` | Play a project through the default audio output |
| `eng.scripts.package.plugins` | Build Haze's own plugins as VST3 and CLAP bundles, and optionally install them (`python -m eng.scripts.package.plugins --install`) |
| `eng.scripts.package.app` | Build Haze as a macOS app, and optionally install it |
| `notices` | Generate the last section of [THIRD-PARTY-NOTICES.txt](../THIRD-PARTY-NOTICES.txt) (below) |
| `updater` | `haze-updater`, which release builds carry to update themselves (built by the release workflow only; [releasing.md](releasing.md)) |

## Code layout

Haze is a Cargo workspace of focused crates:

| Crate | Responsibility |
|---|---|
| [`model`](../crates/project/hz/models) | Project data model, free of I/O |
| [`flp`](../crates/project/flpcompat) | Lossless project event-stream reader and writer, and model mapping |
| [`smf`](../crates/project/smf) | Standard MIDI files |
| [`engine`](../crates/audio/engine) | Audio engine: sampler, mixer, routing, effects, envelopes, automation |
| [`dsp`](../crates/audio/dsp) | DSP building blocks: level curve, pan split, gain glides, mixer matrix and equaliser |
| [`theme`](../crates/ui/theme) | Colour palette, skins (Lemon, Citrus), theme files and the HSL adjustment model |
| [`ui`](../crates/ui/kit) | CPU canvas, text rendering and the shared widget kit |
| [`shell`](../crates/ui/shell) | Platform-neutral window, input, display, event, surface and plugin-embedding services; native operations are isolated by backend |
| [`session`](../crates/project/session) | The session, with no window: the project, transport, devices, MIDI, plugins, recording, loading and saving, history, settings, the control server |
| [`app`](../crates/ui/app) | The interface: editors, views, menus and dialogs, drawn with `ui` on `session` (which it re-exports under the module names it had); no window system |
| [`haze`](../crates/haze) | The program: composition and coordination around `shell`, plugin editor frame windows, detached windows, the startup splash and the macOS menu bar |
| [`host`](../crates/audioplugins/host) | Format-neutral plugin hosting layer (CLAP, VST3, VST2) |
| [`clap`](../crates/audioplugins/clap) | CLAP plugin host |
| [`vst3`](../crates/audioplugins/vst3) | VST3 plugin host |
| [`vst2`](../crates/audioplugins/vst2) | VST2 plugin host, on a clean-room description of the interface (no Steinberg SDK) |
| [`hostlink`](../crates/audioplugins/hostlink) | Host link protocol between Haze and its own plugins |
| [`plugkit`](../crates/audioplugins/plugkit) | Shared editor pieces of Haze's own plugins |
| [`paths`](../crates/shared/paths) | Where Haze keeps its settings, themes and presets on each platform |

Each built-in plugin is a crate in [`plugins/`](../plugins), built into Haze and also as a VST3 and CLAP plugin.

`shell` owns the boundary around winit: platform/backend detection, window operations, input helpers, event
classification, presentation surfaces and native parent handles. It does not depend on `app`, `session`, the audio
engine or renderer policy. The `haze` executable remains the application adapter and retains app-specific event handling,
plugin-frame composition, detached-window policy, splash screen and macOS menu UI. Contract tests do not replace native
runtime checks: validate Win32 on Windows, X11 and Wayland on Linux, and AppKit on macOS.
The retained effects use the `haze-*` crate names and Haze display names; `lemon-small-fx` remains an internal shared
implementation for HazeClip, HazeFilter and HazePeak. Instrument crates and their Lemon names are unchanged.

### Optional parts

Some parts are cargo features, on by default, so a build can leave them out:

| Feature | Of | What it leaves out when off |
|---|---|---|
| `vst3`, `vst2` | `session` (passed on by `app` and `haze`) | VST 3 and VST 2 hosting: those plugins are not found, and a saved one does not load |
| `export-flac`, `export-mp3`, `export-ogg` | `session` (passed on likewise) | That export format: exporting to it says it is not in this build |
| `midi-io` | `session` (passed on likewise) | The system's MIDI ports: none are listed or opened |
| `rpc` | `session` (passed on likewise) | Listening for control-plane clients: `--control` and `--serve` say the socket is not in this build |
| `editor` | each built-in plugin | Its editor (the session builds its plugins without them; the interface turns them on) |
| `gui` | `plugkit` | The plugin editors' native windows, popups and type-in boxes |

`cargo check -p haze --no-default-features` builds the program with the session's features off; CI builds that, each
of them alone, and the session without its plugins' editors (`cargo check -p session`).

## Plugin-name compatibility

The retained effects are displayed as HazEQ, HazeComp, HazeClip, HazeFilter, HazeVerb, HazeLay, HazePeak and HazeWave.
Project loading accepts their earlier Lemon/Tesla names and the corresponding FL Studio identifiers; their plugin IDs
remain stable. Installing bundles removes copies using the previous names. Lemon Trio and the other instrument names
remain unchanged.

## Copyright headers

Contributors keep the copyright of their work and license it under the GPL, version 3 or later, like the rest of Haze.
In each file you write or substantially change, add a line with your name or username to the copyright lines at
the top of the header, `Copyright (C) <year> <name>`, and keep the lines already there. The two source files that hold
others' work (`crates/audioplugins/vst2/src/abi.rs`, `crates/ui/kit/src/tabler.rs`) name it in their header.

## Third-party components

| Component | Use | License |
|---|---|---|
| [Cuprum](https://fonts.google.com/specimen/Cuprum) by Jovanny Lemonad | Interface typeface | [SIL Open Font License 1.1](../crates/ui/kit/fonts/Cuprum/OFL.txt) |
| [Barlow](https://github.com/jpt/barlow) by The Barlow Project Authors | Interface typeface on Linux and macOS | [SIL Open Font License 1.1](../crates/ui/kit/fonts/Barlow/OFL.txt) |
| [Tabler Icons](https://tabler.io/icons) | Interface icons | [MIT](../crates/ui/kit/icons/TABLER-LICENSE.txt) |
| [NIH-plug](https://github.com/robbert-vdh/nih-plug) | Plugin framework for Haze's plugins | ISC |
| [vst3-sys](https://github.com/RustAudio/vst3-sys) | VST3 interface bindings (plugin hosting and Haze's plugins) | GPLv3 or later (its com crate MIT) |
| [vst2sdk](https://github.com/Xaymar/vst2sdk) by Xaymar | Clean-room description of the VST2 interface, which `vst2`'s bindings are written from | [BSD 3-Clause](../crates/audioplugins/vst2/LICENSE-vst2sdk.txt) |
| [FST](https://git.iem.at/zmoelnig/FST) by IOhannes m zmölnig | Reverse-engineered VST2 interface: the parts vst2sdk leaves out (time info, edit gestures) | GPLv3 or later |
| [Signalsmith Stretch](https://github.com/Signalsmith-Audio/signalsmith-stretch) by Geraint Luff / Signalsmith Audio Ltd, with Signalsmith Linear | Time stretching and pitch shifting | MIT |
| [signalsmith-stretch](https://github.com/colinmarc/signalsmith-stretch-rs) by Colin Marc | Rust bindings to Signalsmith Stretch | MIT |
| [ASIO SDK](https://www.steinberg.net/asiosdk) by Steinberg Media Technologies GmbH (host files) | ASIO output on Windows | [GPLv3](../crates/ui/app/asiosdk/LICENSE.txt) (its GPL option); a Windows build with it is GPLv3 |
| [Cantarell](https://gitlab.gnome.org/GNOME/cantarell-fonts), built into the sctk-adwaita crate | Window title bars on Wayland (Linux) | SIL Open Font License 1.1 |
| [LAME](https://lame.sourceforge.io) 4.0, built by the mp3lame-sys crate | MP3 export | LGPL version 2 or later |
| Rust crates listed in `Cargo.lock` | Various | Their respective licenses |

Their copyright notices and licence texts are collected in [THIRD-PARTY-NOTICES.txt](../THIRD-PARTY-NOTICES.txt), which
goes with every copy of Haze next to [LICENSE](../LICENSE). Its last section, the Rust crates with their licence
texts, is generated by `python -m eng.scripts.validation.notices --generate` (with [cargo-about](https://github.com/EmbarkStudios/cargo-about):
`cargo install cargo-about --locked --features cli`); `python -m eng.scripts.validation.notices --check` fails while a crate that goes into a build is missing
from it, so run it after changing a dependency.
