# project

Project data model, live editing session, and file format I/O.

## Modules
- [`model/`](./model) — Core serializable data structures representing a Haze project.
- [`session/`](./session) — Live session state, undo/redo history, editing operations, plugin wiring, and factory presets.
- [`flp/`](./flp) — Reader and writer for FL Studio `.flp` project files.
- [`smf/`](./smf) — Reader and writer for Standard MIDI Files (`.mid`). Kept as a small standalone leaf crate so it carries no session/engine dependencies.
