# `project`

## Overview

The project layer contains the data model, live editing session, and project and MIDI file formats.

## Modules
- [`hz/`](./hz) — Native HZ archive reader and writer, including assets and opaque entries.
- [`hz/models/`](./hz/models) — Core serializable data structures representing a Haze project.
- [`session/`](./session) — Live session state, undo/redo history, editing operations, plugin wiring, and factory presets.
- [`flpcompat/`](./flpcompat) — External FL Studio `.flp` import through OpenFLP.
- [`smf/`](./smf) — Reader and writer for Standard MIDI Files (`.mid`). Kept as a small standalone leaf crate so it carries no session/engine dependencies.
