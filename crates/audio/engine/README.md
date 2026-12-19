# `engine` (`audio/engine`)

## Overview

The audio engine renders the project graph, schedules events, and mixes audio for live playback and offline export.

## Responsibilities
- Evaluate the mixer graph, inserts, sends, sidechains, and master bus per audio buffer.
- Schedule pattern clips, audio clips, automation clips, and MIDI events sample-accurately.
- Handle sample decoding/length inspection, pitch/time stretching, voice allocation, and gain/pan laws.
- Run offline rendering and export pipelines without requiring a UI.
