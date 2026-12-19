// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared analysis and drawing for audio visualizations.
//!
//! Analysis runs on the UI thread using snapshots supplied by the caller.
//! Drawing uses the same canvas commands as the rest of the toolkit.

mod plot;
mod spectrum;
mod spectrogram;

pub use plot::{oscilloscope, plot_curve, plot_series, spectrum_db};
pub use spectrum::{log_frequency, Spectrum};
pub use spectrogram::Spectrogram;
