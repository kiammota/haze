# `dsp` (`audio/dsp`)

## Overview

`dsp` provides reusable, real-time-safe signal-processing primitives shared by `engine` and Haze's built-in stock plugins.

## Module Structure

- **Smoothing & Gain**: `glide` (one-pole parameter smoothing), `level` (gain/pan laws), `num` (audio math & fixed-point helpers).
- **Curves & Modulation**: `curve` (curve representation & coefficient fitting), `curve/walk` (envelope playback state machine), `curve/lfo` (LFO oscillator & waveform shaping), `curve/map` (mapping curve walker & table lookup), `articulator`.
- **Filtering & EQ**: `channel_filter`, `mixer` (EQ bands, fader/pan/separation matrices, SVF), `parametric` + `parametric/linear` + `parametric/dynamics`.
- **Spectral, Pitch & Time**: `fft`, `spectral`, `pitch`, `tone`, `transients`, `wavetable`, `oversample`, `resample`, `stretch` + `stretch/native` + `stretch/portable`.

## Real-Time Invariants

- Per-sample and per-block `process` routines must perform **zero heap allocations**, **zero locks**, and **zero I/O**.
- Any lookup tables, delay buffers, or FFT scratch buffers are allocated once on construction or `prepare` / `reset` on the control thread.
- Filter and smoother math must guard against NaN/Inf propagation and abrupt state discontinuities.

## Features & Testing

- Default feature `native-stretch` enables high-quality pitch/time stretching via vendored Signalsmith Stretch C++ headers compiled directly with `cc` (requires a C++14 compiler; no `bindgen` or `libclang` needed).
- All core DSP primitives build and test with `--no-default-features` (using the portable WSOLA fallback).

```bash
cargo test -p dsp
cargo test -p dsp --no-default-features
```
