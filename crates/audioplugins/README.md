# `audioplugins`

## Overview

The plugin layer hosts external formats and provides shared infrastructure for Haze's built-in plugins.

## Modules
- [`host/`](./host) — Unified plugin instance trait and audio/MIDI/parameter buffer abstractions.
- [`hostlink/`](./hostlink) — Lightweight bridge traits connecting plugin editors to the host.
- [`plugkit/`](./plugkit) — Shared UI widget toolkit for Haze's built-in plugin editors.
- [`native/`](./native) — Host/registry for native built-in DSP plugins.
- [`clap/`](./clap) — CLAP plugin hosting and built-in CLAP exports.
- [`vst2/`](./vst2) — VST2 plugin hosting.
- [`vst2-bridge/`](./vst2-bridge) — Out-of-process 32-bit VST2 bridge executable and IPC protocol.
- [`vst3/`](./vst3) — VST3 plugin hosting.
