# haze

Desktop application shell and executable entrypoint for **Haze**.

## Responsibilities
- Creates and manages the native OS window, event loop, DPI scaling, and detached floating windows.
- Translates platform keyboard, modifier (`Ctrl` on Windows/Linux, `Command` on macOS), pointer, drag-and-drop, and file-drop events into `app` calls.
- Wires the live audio backend, MIDI I/O, splash screen, platform integrations, and startup/shutdown lifecycle.
