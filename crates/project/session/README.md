# session (`project/session`)

Live project session, command execution, and editing state.

## Responsibilities
- Wraps `model::Project` with undo/redo history, clipboard state, transport state, sample cache, and parameter automation.
- Hosts and coordinates plugin instances (CLAP, VST3, VST2, native) and factory presets.
- Provides the headless API consumed by `ui/app` and CLI tools (`haze-render`, `haze-play`).
