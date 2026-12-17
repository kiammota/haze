# engine (`audio/engine`)

Real-time audio engine responsible for producing and mixing sound.

## Responsibilities
- Evaluates the mixer graph, inserts, sends, sidechains, and master bus per audio buffer.
- Schedules pattern clips, audio clips, automation clips, and MIDI events sample-accurately.
- Handles sample decoding/length inspection, pitch/time stretching, voice allocation, and gain/pan laws.
- Runs offline rendering and export pipelines without requiring a UI.
