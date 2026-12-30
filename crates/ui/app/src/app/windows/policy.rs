// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Window placement policy, shared by the UI and plugin frame manager.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowManagement {
    Automatic,
    Internal,
    Native,
}

impl WindowManagement {
    pub fn configured() -> Self {
        match crate::prefs::index(&crate::prefs::WINDOW_MANAGEMENT) {
            1 => Self::Internal,
            2 => Self::Native,
            _ => Self::Automatic,
        }
    }

    /// Whether a window may be detached from the main surface.
    pub fn allows_native(self, tiling: bool) -> bool {
        match self {
            Self::Automatic => !tiling,
            Self::Internal => false,
            Self::Native => true,
        }
    }

    pub fn native_allowed() -> bool {
        #[cfg(test)]
        if let Some(allowed) = NATIVE_ALLOWED_OVERRIDE.with(std::cell::Cell::get) {
            return allowed;
        }
        Self::configured().allows_native(tiling_session())
    }
}

#[cfg(test)]
thread_local! {
    static NATIVE_ALLOWED_OVERRIDE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) struct NativeAllowedOverride;

#[cfg(test)]
impl NativeAllowedOverride {
    pub(crate) fn force(allowed: bool) -> Self {
        NATIVE_ALLOWED_OVERRIDE.with(|value| value.set(Some(allowed)));
        Self
    }
}

#[cfg(test)]
impl Drop for NativeAllowedOverride {
    fn drop(&mut self) {
        NATIVE_ALLOWED_OVERRIDE.with(|value| value.set(None));
    }
}

/// Recognize tiling sessions from both compositor-specific sockets and desktop names.
fn is_tiling_session(mut var: impl FnMut(&str) -> Option<String>) -> bool {
    for key in [
        "HYPRLAND_INSTANCE_SIGNATURE",
        "SWAYSOCK",
        "I3SOCK",
        "NIRI_SOCKET",
        "RIVER_SOCKET",
    ] {
        if var(key).is_some_and(|v| !v.trim().is_empty()) {
            return true;
        }
    }
    for key in [
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "DESKTOP_SESSION",
    ] {
        if let Some(value) = var(key)
            && value.split([':', ';', ',', ' ']).any(|part| {
                matches!(
                    part.to_ascii_lowercase().as_str(),
                    "hyprland" | "sway" | "i3" | "i3wm" | "river" | "niri"
                )
            })
        {
            return true;
        }
    }
    false
}

fn tiling_session() -> bool {
    static TILING: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TILING
        .get_or_init(|| cfg!(target_os = "linux") && is_tiling_session(|k| std::env::var(k).ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_respects_explicit_modes_and_tiling_sessions() {
        assert!(!WindowManagement::Automatic.allows_native(true));
        assert!(WindowManagement::Automatic.allows_native(false));
        assert!(!WindowManagement::Internal.allows_native(false));
        assert!(WindowManagement::Native.allows_native(true));
    }

    #[test]
    fn detects_wayland_and_x11_tiling_sessions() {
        for (key, value) in [
            ("HYPRLAND_INSTANCE_SIGNATURE", "abc"),
            ("SWAYSOCK", "/run/sway.sock"),
            ("I3SOCK", "/tmp/i3.sock"),
            ("NIRI_SOCKET", "/run/niri.sock"),
            ("XDG_CURRENT_DESKTOP", "wayland:River"),
            ("DESKTOP_SESSION", "i3"),
        ] {
            assert!(is_tiling_session(|k| (k == key).then(|| value.to_owned())));
        }
        assert!(!is_tiling_session(
            |k| (k == "XDG_CURRENT_DESKTOP").then(|| "GNOME".to_owned())
        ));
    }
}
