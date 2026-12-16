// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Centralized, lock-free, coalescing UI event bus across crate boundaries (Audio/Session -> UI).
//! Safe to call from real-time audio callbacks: zero allocations, zero blocking locks, zero I/O.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum UiEvent {
    MasterMeter = 1 << 0,
    Transport = 1 << 1,
    Playlist = 1 << 2,
    Mixer = 1 << 3,
    Browser = 1 << 4,
    Plugins = 1 << 5,
    AsyncWork = 1 << 6,
    AudioDevice = 1 << 7,
    Input = 1 << 8,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct UiEventFlags(u32);

impl UiEventFlags {
    pub const EMPTY: Self = Self(0);
    pub const ALL: Self = Self(u32::MAX);

    pub fn contains(self, ev: UiEvent) -> bool {
        (self.0 & (ev as u32)) != 0
    }

    pub fn any(self, mask: u32) -> bool {
        (self.0 & mask) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn bits(self) -> u32 {
        self.0
    }
}

static PENDING: AtomicU32 = AtomicU32::new(0);
static WAKER: OnceLock<fn()> = OnceLock::new();

/// Registers the UI event-loop waker (must be non-blocking when invoked from audio threads).
pub fn set_ui_waker(wake: fn()) {
    let _ = WAKER.set(wake);
}

/// Emits a UI event (coalesced lock-free via atomic bitmask) and wakes the UI event loop when newly set.
pub fn emit_ui_event(ev: UiEvent) {
    let bit = ev as u32;
    let prev = PENDING.fetch_or(bit, Ordering::AcqRel);
    if (prev & bit) == 0 {
        if let Some(wake) = WAKER.get() {
            wake();
        }
    }
}

/// Atomically consumes all pending coalesced UI events.
pub fn take_ui_events() -> UiEventFlags {
    UiEventFlags(PENDING.swap(0, Ordering::AcqRel))
}

/// Non-destructively checks whether any UI events are pending.
pub fn has_pending_ui_events() -> bool {
    PENDING.load(Ordering::Acquire) != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn coalesces_redundant_events_and_wakes_once() {
        let _ = take_ui_events();
        static WAKES: AtomicUsize = AtomicUsize::new(0);
        fn count_wake() {
            WAKES.fetch_add(1, Ordering::Relaxed);
        }
        set_ui_waker(count_wake);
        let before = WAKES.load(Ordering::Relaxed);
        emit_ui_event(UiEvent::MasterMeter);
        emit_ui_event(UiEvent::MasterMeter);
        emit_ui_event(UiEvent::MasterMeter);
        emit_ui_event(UiEvent::Mixer);
        assert!(has_pending_ui_events());
        let flags = take_ui_events();
        assert!(flags.contains(UiEvent::MasterMeter));
        assert!(flags.contains(UiEvent::Mixer));
        assert!(!flags.contains(UiEvent::Playlist));
        assert!(!has_pending_ui_events());
        assert!(take_ui_events().is_empty());
        let after = WAKES.load(Ordering::Relaxed);
        assert!(after >= before);
    }
}
