# Hazeum and Serum 2

## Overview

This comparison uses the supplied screenshots and the public [Serum 2 product page](https://xferrecords.com/products/serum-2) and [oscillator guide](https://xferrecords.com/web-manual/serum-2/exploring-sound-design-in-serum). It describes the implementation in this repository. It does not establish identical sound, file compatibility, or behavior for proprietary algorithms.

## Interface

The overview places the three oscillators and two filters together, with envelope, LFO, effects, macro and voice panels below. Each panel links to its detailed editor. The audition keyboard plays the current patch through an independent, preallocated renderer. Controls use the existing host parameter IDs and the active Haze palette.

The supplied Serum 2 screenshot shows a denser arrangement of oscillators, modulation graphs and a keyboard than the previous Hazeum view. The new overview follows that organization while retaining Haze controls and branding. Visual verification and platform-specific screenshots are recorded in the release validation evidence.

## Functional comparison

| Area | Hazeum implementation | Serum 2 reference and remaining gaps |
| --- | --- | --- |
| Oscillators | Three independent oscillators with wavetable, sample, multisample, granular and spectral modes, plus unison, detune, blend, phase and pan | The source algorithms and limits have not been matched exhaustively to Serum 2. Sample slicing supports transient detection and editable slice markers. SFZ import and transient-based resynthesis remain outside the current implementation. |
| Modulation | Two phase warps, FM, PM and ring modulation, four LFOs, three envelopes with draggable ADSR handles, four macros and a 16-route matrix | The algorithms, parameter ranges and available modulation destinations have not been matched exhaustively. |
| Filters and effects | Two routed stereo filters, a direct path that bypasses the effects chain, and seven reorderable effects | Filter models and individual effect algorithms have not been matched to Serum 2. Continuous filter blending and additional buses are not implemented. |
| Performance | Polyphonic, mono and legato modes, glide, audition keyboard, arpeggiator and a 16-step clip sequencer | The arpeggiator supports up, down, up/down and played order across up to four octaves. Clip steps have enable, transpose, velocity and gate controls. Timing uses host tempo, division, gate and swing. The clip follows the lowest held note and starts on note input. Transport-synchronized clip launch and full Serum 2 behavior have not been established. |
| Presets | Versioned .hzum files, embedded wavetables, browser, favorites and project persistence | Serum preset compatibility and its factory library are not provided. |

## Validation

Tests cover parameter bindings, keyboard hit areas, audition audio and release, preset persistence, sequencer note ordering, rests, gate, swing and release, and the existing DSP paths. A rendered screenshot can establish layout and clipping on the tested platform. It cannot establish audio equivalence or native behavior on other platforms.
