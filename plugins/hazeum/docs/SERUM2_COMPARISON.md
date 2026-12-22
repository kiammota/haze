# Hazeum and Serum 2

## Overview

This comparison uses the supplied screenshots and the public [Serum 2 product page](https://xferrecords.com/products/serum-2) and [oscillator guide](https://xferrecords.com/web-manual/serum-2/exploring-sound-design-in-serum). It describes the implementation in this repository. It does not establish identical sound, file compatibility, or behavior for proprietary algorithms.

## Interface

The overview places the three oscillators and two filters together, with envelope, LFO, effects, macro and voice panels below. Each panel links to its detailed editor. Modulated knobs display modulation depth arcs directly on the control. The audition keyboard plays the current patch through an independent, preallocated renderer. Controls use the existing host parameter IDs and the active Haze palette.

The supplied Serum 2 screenshot shows a denser arrangement of oscillators, modulation graphs and a keyboard than the previous Hazeum view. The new overview follows that organization while retaining Haze controls and branding. Visual verification and platform-specific screenshots are recorded in the release validation evidence.

## Functional comparison

| Area | Hazeum implementation | Serum 2 reference and remaining gaps |
| --- | --- | --- |
| Oscillators | Three independent oscillators with wavetable (18 built-in band-limited generators), sample, multisample, granular and spectral modes, plus unison, detune, blend, phase and pan | The source algorithms and limits have not been matched exhaustively to Serum 2. Sample slicing supports transient detection and editable slice markers. SFZ import and transient-based resynthesis remain outside the current implementation. |
| Modulation | Two cascaded phase warps (`Bend`, `Asymmetric`, `Fold`, `Sync`, `Shape`), FM, PM and ring modulation, four LFOs, three envelopes with draggable ADSR handles, four macros, Aftertouch, per-note Random and a 16-route matrix with visual knob depth rings | The algorithms, parameter ranges and available modulation destinations have not been matched exhaustively. |
| Filters and effects | Two routed stereo filters with 9 modes (`Bypass`, `LowPass`, `BandPass`, `HighPass`, `Notch`, 24 dB `Ladder`, `Comb`, `Formant`, `AnalogLp`), a direct path that bypasses the effects chain, and a 12-module modular reorderable FX rack (7 core + 5 extended: `Flanger`, `Bitcrusher`, `StereoEnhancer`, `MultibandCompressor`, `FxFilter` with Pre/Post routing) | Filter models and individual effect algorithms have not been matched to Serum 2. Continuous filter morphing and additional parallel FX buses are not implemented. |
| Performance | Polyphonic, mono and legato modes, glide, CC64 sustain pedal, channel & poly aftertouch, musical voice stealing, audition keyboard, arpeggiator and a 16-step clip sequencer | The arpeggiator supports up, down, up/down and played order across up to four octaves. Clip steps have enable, transpose, velocity and gate controls. Timing uses host tempo, division, gate and swing. The clip follows the lowest held note and starts on note input. Transport-synchronized clip launch and full Serum 2 behavior have not been established. |
| Presets | Versioned `.hzum` files, embedded wavetables, browser, favorites, project persistence, and a 200-preset original factory library across 12 musical categories (+ Init) | Serum preset compatibility and its factory library are not provided. |

## Validation

Tests cover parameter bindings, keyboard hit areas, audition audio and release, preset persistence, all 200 factory presets (metadata uniqueness, non-clamping parameter round-trip, finite audio, and safe headroom), all 12 FX modules and permutation codecs, sequencer note ordering, rests, gate, swing and release, and the DSP paths. A rendered screenshot can establish layout and clipping on the tested platform. It cannot establish audio equivalence or native behavior on other platforms.
