# `model` (`project/model`)

## Overview

The project model defines serializable project data without depending on the UI or audio hardware.

## Responsibilities
- Define `Project`, `Channel`, `Pattern`, `Note`, `Clip`, `ClipSource`, `MixerTrack`, `Automation`, and related value types.
- Contain zero UI or audio-hardware dependencies so it can be shared cleanly across every layer.
