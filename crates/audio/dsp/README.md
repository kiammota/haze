# `dsp` (`audio/dsp`)

## Overview

The DSP crate provides reusable, allocation-free signal-processing routines for the audio engine and built-in plugins.

## Responsibilities
- Provide reusable filters, parametric EQ frequency/gain helpers, biquads, dynamics, saturation, and modulation math.
- Keep shared routines allocation-free for use on the real-time audio thread.
