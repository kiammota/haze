# Haze Roadmap

Haze is an open-source, pattern-based DAW. This document shows where it is going and what each planned feature is meant to do.

## 🚧 In development now: 27.2

**Focus:** interface, docking and equalizers. The current version is 27.1.

### Plugin interface
A richer, consistent design across all plugins: clearer knobs, meters and graphs, resizable windows, presets, A/B comparison and undo/redo.

### Docking
Haze already has windows that float over the workspace. Docking is the next step: **a panel you drop stays there as part of the layout, and everything else rearranges around it**, as in VS Code or Visual Studio.

- **Drag and dock:** grab the Browser, Arranger, Mixer, Piano Roll or a plugin by its title bar and drop it on the left, right, top or bottom
- **Automatic reflow:** neighbouring panels shrink, grow and move to make room, with no overlapping and no empty gaps
- **Drop preview:** the target area lights up before you release, and Esc cancels
- **Splits and tabs:** drop beside a panel to split the space, or on top of it to stack as tabs
- **Resize:** drag the divider between two panels and both adjust
- **Undock:** drag a panel away to turn it back into a floating window
- **Memory:** the layout survives restarts, and "Reset layout" restores the default
- **Toolbar groups:** blocks such as transport, pattern selector and search can be dragged to new positions, and the rest of the bar reorders itself

**Done when:** you can drag the Browser to the other side, it stays there, every other panel adjusts on its own, and it is still there after reopening Haze.

### Theme groundwork
Interface colors move into one place, preparing for custom themes.

### HazeEQ (improved)
The everyday equalizer. Smoother curve animation that stops when playback stops, plus general cleanup.

### HazeEQ 2 (improved)
A surgical and creative EQ, inspired by FabFilter Pro-Q 4.
- Up to 24 bands, each working in Stereo, Mid/Side or Left/Right
- Bell, shelf, cut, notch, band-pass, tilt and all-pass filters, including flat tilt and brickwall
- Slopes up to 96 dB/oct, including fractional values
- Zero-latency and linear-phase modes
- Dynamic EQ per band, with threshold, attack, release and sidechain
- Built-in spectrum analyzer

### HazeEQ 3 (new)
A console-style channel EQ inspired by the SSL 4000 E-Series: high-pass and low-pass filters plus four bands, made for fast, musical decisions.

## Release promise

- **There are no release dates.**
- **Versions ship in order**, each one only when its features are solid and meet our quality bar.
- **Smaller patches may land in between**, with optimizations, technical changes and fixes that are not listed here. They do not change the order.
- Details may be refined along the way, and changes will be recorded in this file.

## Goals

- **Complete:** make a whole track without leaving Haze.
- **Serious tools, easy start:** deep enough for an audio engineer, friendly to a first-time beatmaker.
- **Your workflow:** arrange the interface and make it look the way you like.
- **Safe projects:** older `.hz` files should open and sound the same.

## Overview

| Version | Focus |
|---|---|
| **27.2** (in development) | New plugin UI, docking, equalizers |
| 27.3 | Haze-86 synth, dynamics, saturation, metering, themes |
| 27.4 | Reverbs, de-essing, visual analysis, saved layouts |
| 27.5 | Chorus, flanger, tuner |
| 27.6 | Phaser, tremolo, distortion |
| 27.7 | Bitcrusher, transient shaping, pitch |
| 27.8 | Multiband dynamics, advanced EQ, multi-monitor windows |
| 27.9 | Sound design to picture: video player, timecode, audio export |

## ⏭️ Next: 27.3, synth, dynamics and themes

### Haze-86 (new synthesizer)
A polyphonic synth that brings together the character of 1980s analog polysynths, modelled after instruments such as the Roland Juno-60, Juno-106 and Korg Polysix.
- Vintage mode with period-accurate polyphony (six voices) and voice allocation, plus an extended polyphony mode
- Stable, DCO-style oscillators with pulse width modulation, sub-oscillator and noise
- High-pass filter and resonant 24 dB/oct low-pass filter
- Envelope, LFO, portamento, unison and arpeggiator
- Built-in vintage-style chorus
- Goal: behaviour and tone as close to the original era as we can measure

### Effects, analysis and themes
- **Haze Compressor:** a fast FET compressor inspired by the UREI 1176. Attack from 20 to 800 µs, release from 50 ms to 1.1 s, ratios of 4:1, 8:1, 12:1 and 20:1, an "all buttons in" mode, and input-driven compression with no threshold knob.
- **Haze Limiter:** replaces HazeComp. A transparent mastering limiter inspired by FabFilter Pro-L 2, with limiting styles, lookahead, oversampling, true-peak limiting and loudness metering. Existing projects will be kept compatible.
- **Haze Saturator:** multiband saturation and distortion with modulation, inspired by FabFilter Saturn 2.
- **Spectrum Analyzer:** real-time view of the frequencies in your sound.
- **Loudness Meter:** LUFS and true peak, to check levels before release.
- **Themes:** import and export `.hztheme` packages (a zip with `theme.toml`, `cover.png`, optional assets and author info).

## Later

## 27.4: Space and analysis

- **Haze Verb:** a classic digital reverb inspired by the Lexicon 224, with halls, plates and chambers, and separate decay for lows and mids.
- **Haze Verb 2:** a versatile reverb with vintage color modes, inspired by Valhalla VintageVerb.
- **Haze De-esser:** tames harsh "s" sounds with wideband or split-band processing, lookahead and audition, inspired by FabFilter Pro-DS.
- **Phase Meter:** shows stereo correlation, so you can spot mono problems.
- **Oscilloscope:** view the waveform as it plays.
- **Saved layouts:** switch between setups, such as arranging and mixing.

## 27.5: Movement

- **Haze Chorus:** warm, wide analog-style chorus inspired by TAL-Chorus-LX.
- **Haze Chorus 2:** a pedal-style stereo chorus inspired by the Boss CE-5.
- **Haze Flanger:** sweeping, jet-like modulation with rate, depth and feedback.
- **Tuner:** tune instruments and samples.

## 27.6: Color

- **Haze Phaser:** moving notches for swirling textures, with rate, depth and feedback.
- **Haze Tremolo:** rhythmic volume modulation with selectable shapes and tempo sync.
- **Haze Distortion:** from gentle grit to heavy destruction, with tone and mix controls.

## 27.7: Sound design

- **HazeCrusher:** bit-depth and sample-rate reduction for lo-fi sounds.
- **Haze Transient Shaper:** adjust the punch and sustain of drums, inspired by the Kilohearts Transient Shaper.
- **HazePitch:** shift pitch up or down, in semitones and cents.

## 27.8: Advanced

- **Haze Multiband Compressor:** compression and expansion per frequency range, inspired by FabFilter Pro-MB.
- **HazeEQ 2 advanced:** spectral dynamics and EQ Match.
- **Multi-monitor windows:** drag panels outside the main Haze window onto another screen.

## 27.9: Sound for video

For sound design, Foley, dialogue and scoring to picture.

- **Video player:** load a video inside Haze, synced with play, stop and seek. Dock it or float it.
- **Frame-based timeline:** the ruler follows the video's frame rate (23.976, 24, 25, 29.97 drop and non-drop, 30, 50, 59.94, 60), with timecode.
- **Frame-accurate editing:** step frame by frame and snap clips to frames.
- **Video offset:** choose where the picture starts on the timeline.
- **Audio-only export:** render just the soundtrack, starting and ending exactly with the video, ready to drop into a video editor.
- **Done when:** sound stays in sync from the first to the last frame, and the exported file matches the video's duration.

## Under consideration

- **Comments:** short notes pinned to a moment, clip or mixer channel, such as "snare too loud here".

## How to help

- **Found a bug?** Report it on GitHub Issues or on our Discord.
- **Have an idea?** Share it and tell us what problem it solves.
- **Want to code or design?** Pick an item above and open a discussion before starting, to avoid duplicate work.

---

*Product names mentioned here belong to their respective owners and are used only to describe the kind of sound or behavior we aim for. Haze is not affiliated with or endorsed by them, and its plugins are original implementations.*
