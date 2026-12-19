# `smf` (`project/smf`)

## Overview

The SMF crate reads and writes Standard MIDI Files, including tracks, notes, tempo maps, and meta events.

## Responsibilities
- Parse and encode SMF header and track chunks, tempo maps, notes, and meta events.
- Keep the crate independent of `session` and `engine`.
