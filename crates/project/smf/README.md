# smf (`project/smf`)

Standard MIDI File (`.mid`) reader and writer.

## Responsibilities
- Parses and encodes SMF header/track chunks, tempo maps, notes, and meta events.
- Kept as a compact leaf crate under `project/` to avoid unnecessary coupling with `session` or `engine`.
