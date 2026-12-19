# `session` (`project/session`)

## Overview

The session crate manages live project edits, history, transport state, samples, and plugin instances.

## Responsibilities
- Wrap `model::Project` with undo/redo history, clipboard state, transport state, sample cache, and parameter automation.
- Host and coordinate plugin instances (CLAP, VST3, VST2, and native) and factory presets.
- Provide the headless API consumed by `ui/app` and CLI tools (`haze-render`, `haze-play`).
