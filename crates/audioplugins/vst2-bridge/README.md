# `vst2-bridge` (`audioplugins/vst2-bridge`)

## Overview

The 32-bit VST2 bridge hosts legacy plugins in a separate helper process.

## Responsibilities
- Host 32-bit VST2 plugins in the `haze-bridge32` helper process and communicate audio, MIDI, and parameters over IPC with `audioplugins/vst2`.
