# `haze`

## Overview

The desktop application starts Haze and connects native windows, audio and MIDI backends, and the application UI.

## Responsibilities
- Create and manage native windows, the event loop, DPI scaling, and detached floating windows.
- Translate platform keyboard, modifier (`Ctrl` on Windows/Linux, `Command` on macOS), pointer, drag-and-drop, and file-drop events into `app` calls.
- Wire the live audio backend, MIDI I/O, splash screen, platform integrations, and startup/shutdown lifecycle.
