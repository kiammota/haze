// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Runtime constants, resource retention policies, and environment configuration.

use std::time::Duration;

/// Application id on Linux: Wayland's app id and X11's `WM_CLASS`, matching `assets/haze.desktop`
/// (and `haze-nightly.desktop` on nightly builds).
pub(crate) const APP_ID: &str = if ::app::version::NIGHTLY {
    "haze-nightly"
} else {
    "haze"
};

/// Border of the restored main window (spec `ui/main-window.md` §12), logical px: left, top, right, bottom.
pub(crate) const BORDER: (f32, f32, f32, f32) = (6.0, 2.0, 6.0, 6.0);

/// Depth of the resize zone along the top edge and the size of the corner squares (logical px).
pub(crate) const TOP_GRIP: f32 = 4.0;
pub(crate) const CORNER: f32 = 14.0;

/// Minimum idle duration without user interaction before trimming cached surfaces and scratch buffers.
pub(crate) const CACHE_IDLE_TRIM_DELAY: Duration = Duration::from_secs(120);

/// Maximum in-flight async clipboard paste requests tracked simultaneously.
pub(crate) const MAX_PENDING_PASTE: usize = 16;

/// Minimum interval between macOS native menu bar model rebuilds during continuous ticks
/// (prevents allocating a fresh `Vec<BarMenu>` on every 60–240 Hz frame).
#[cfg(target_os = "macos")]
pub(crate) const MENU_BAR_SYNC_INTERVAL: Duration = Duration::from_millis(250);

/// Threshold above which a single event-loop `step()` is logged as slow when frame diagnostics are active.
pub(crate) const SLOW_TICK_MS: f64 = 2.0;

/// Environment variable that enables per-frame and per-second runtime telemetry output to a file.
pub(crate) const ENV_FRAMES_LOG: &str = "OS_FRAMES";

/// Environment variable that prints startup stage timings and shutdown resource summaries to stderr.
pub(crate) const ENV_DIAGNOSTICS: &str = "HAZE_DIAG";

/// Runtime diagnostic options parsed once at startup.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RuntimeConfig {
    pub diagnostics_stderr: bool,
}

impl RuntimeConfig {
    pub(crate) fn from_env() -> Self {
        let diagnostics_stderr =
            std::env::var_os(ENV_DIAGNOSTICS).is_some_and(|v| !v.is_empty() && v != "0");
        Self { diagnostics_stderr }
    }
}
