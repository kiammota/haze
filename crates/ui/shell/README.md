# `shell` (`ui/shell`)

## Overview

The shell crate provides window-system services independently of application state and rendering.

## Responsibilities

- Connect portable window and event handling to platform-specific services.
- Translate input events and manage semantic cursors shared by window surfaces.
- Provide display, surface, and embedding operations used by the desktop application.

## Verification

See [Haze QA](../../../eng/QA.md) for native window smoke tests and platform limitations.
