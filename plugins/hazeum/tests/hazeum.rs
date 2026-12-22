// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Headless integration tests for the synthesizer, its parameters and its state.

#[path = "integration/audio.rs"]
mod audio;
#[path = "integration/common.rs"]
mod common;
#[path = "integration/effects.rs"]
mod effects;
#[path = "integration/legacy.rs"]
mod legacy;
#[path = "integration/phase2.rs"]
mod phase2;
#[path = "integration/presets.rs"]
mod presets;
#[path = "integration/routing.rs"]
mod routing;
#[path = "integration/realtime.rs"]
mod realtime;
