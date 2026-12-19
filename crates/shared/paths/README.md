# `paths` (`shared/paths`)

## Overview

The paths crate resolves platform-specific locations for projects, preferences, caches, presets, and plugins.

## Responsibilities
- Resolve OS-appropriate directories for user projects, preferences, caches, factory data, and plugin search paths on Windows, macOS, and Linux.
- Keep the crate independent of UI and audio dependencies for use by plugins and headless tools.
