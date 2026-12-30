// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Coalesced cross-thread UI wake gate and Unix termination signal handling.
//!
//! All non-UI producers (hosted plugins, audio transport, clipboard worker, Wayland file transfer,
//! macOS menu bar, and the modal-loop watchdog) route through [`wake_ui`] so at most one pending
//! user event is queued in winit's event loop at any time. The coalescing flag is cleared only at
//! the event-loop idle boundary (`about_to_wait`) so a wake racing the boundary is never lost.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use winit::event_loop::EventLoopProxy;

static PROXY: OnceLock<EventLoopProxy<()>> = OnceLock::new();
static WAKE_PENDING: AtomicBool = AtomicBool::new(false);

/// Registers the event loop proxy once during bootstrap.
pub(crate) fn install_proxy(proxy: EventLoopProxy<()>) {
    let _ = PROXY.set(proxy);
}

/// Requests a coalesced UI wake from any thread.
///
/// Safe to call from background workers and real-time-adjacent callbacks: performs a single
/// atomic swap and only enqueues into winit when transitioning from idle to pending.
pub(crate) fn wake_ui() {
    request_ui_wake(&WAKE_PENDING, || {
        PROXY
            .get()
            .is_some_and(|proxy| proxy.send_event(()).is_ok())
    });
}

/// Alias used by non-blocking audio/UI waker hooks.
pub(crate) fn wake_ui_nonblocking() {
    wake_ui();
}

/// Clears the coalescing gate at the event-loop idle boundary (`about_to_wait`).
pub(crate) fn clear_wake() {
    clear_ui_wake(&WAKE_PENDING);
}

fn request_ui_wake(pending: &AtomicBool, send: impl FnOnce() -> bool) {
    if !pending.swap(true, Ordering::AcqRel) && !send() {
        pending.store(false, Ordering::Release);
    }
}

fn clear_ui_wake(pending: &AtomicBool) {
    pending.store(false, Ordering::Release);
}

/// SIGINT (Ctrl+C in the terminal) and SIGTERM: the program closes cleanly within a tick.
/// A second signal terminates immediately in case the first cannot be processed.
#[cfg(unix)]
pub(crate) mod stop_signal {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ASKED: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_signal(_: libc::c_int) {
        if ASKED.swap(true, Ordering::AcqRel) {
            // SAFETY: ends the process; async-signal-safe.
            unsafe { libc::_exit(130) };
        }
    }

    pub(crate) fn install() {
        // SAFETY: installs a handler that only touches an atomic and may call `_exit`.
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as usize;
            libc::sigemptyset(&mut sa.sa_mask);
            libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
            libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
        }
    }

    pub(crate) fn asked() -> bool {
        ASKED.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Barrier};

    #[test]
    fn wake_gate_coalesces_until_the_event_loop_boundary_and_retries_failed_sends() {
        let pending = AtomicBool::new(false);
        let sends = AtomicUsize::new(0);
        request_ui_wake(&pending, || {
            sends.fetch_add(1, Ordering::Relaxed);
            true
        });
        request_ui_wake(&pending, || panic!("a pending wake must coalesce"));
        assert_eq!(sends.load(Ordering::Relaxed), 1);

        clear_ui_wake(&pending);
        request_ui_wake(&pending, || {
            sends.fetch_add(1, Ordering::Relaxed);
            true
        });
        assert_eq!(sends.load(Ordering::Relaxed), 2);

        clear_ui_wake(&pending);
        request_ui_wake(&pending, || false);
        assert!(
            !pending.load(Ordering::Acquire),
            "failed enqueue must not strand the gate"
        );
        request_ui_wake(&pending, || {
            sends.fetch_add(1, Ordering::Relaxed);
            true
        });
        assert_eq!(sends.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn publication_racing_the_idle_boundary_is_processed_or_schedules_a_followup() {
        const ROUNDS: usize = 1_000;

        let pending = Arc::new(AtomicBool::new(true));
        let work = Arc::new(AtomicUsize::new(0));
        let round_sends = Arc::new(AtomicUsize::new(0));
        let processed = Arc::new(AtomicUsize::new(0));
        let start = Arc::new(Barrier::new(3));
        let finished = Arc::new(Barrier::new(3));

        let producer = {
            let (pending, work, round_sends, start, finished) = (
                pending.clone(),
                work.clone(),
                round_sends.clone(),
                start.clone(),
                finished.clone(),
            );
            std::thread::spawn(move || {
                for _ in 0..ROUNDS {
                    start.wait();
                    work.fetch_add(1, Ordering::Release);
                    request_ui_wake(&pending, || {
                        round_sends.fetch_add(1, Ordering::Relaxed);
                        true
                    });
                    finished.wait();
                }
            })
        };
        let consumer = {
            let (pending, work, processed, start, finished) = (
                pending.clone(),
                work.clone(),
                processed.clone(),
                start.clone(),
                finished.clone(),
            );
            std::thread::spawn(move || {
                for _ in 0..ROUNDS {
                    start.wait();
                    clear_ui_wake(&pending);
                    let queued = work.swap(0, Ordering::AcqRel);
                    processed.fetch_add(queued, Ordering::Relaxed);
                    finished.wait();
                }
            })
        };

        let mut every_publication_accounted = true;
        for _ in 0..ROUNDS {
            if work.load(Ordering::Acquire) != 0 {
                assert!(
                    pending.load(Ordering::Acquire),
                    "queued work must retain a wake"
                );
                clear_ui_wake(&pending);
                let queued = work.swap(0, Ordering::AcqRel);
                processed.fetch_add(queued, Ordering::Relaxed);
            }
            pending.store(true, Ordering::Release);
            round_sends.store(0, Ordering::Relaxed);
            start.wait();
            finished.wait();
            every_publication_accounted &=
                work.load(Ordering::Acquire) == 0 || round_sends.load(Ordering::Relaxed) > 0;
        }

        producer.join().unwrap();
        consumer.join().unwrap();
        if work.load(Ordering::Acquire) != 0 {
            assert!(
                pending.load(Ordering::Acquire),
                "queued work must retain its follow-up wake"
            );
            clear_ui_wake(&pending);
            let queued = work.swap(0, Ordering::AcqRel);
            processed.fetch_add(queued, Ordering::Relaxed);
        }
        assert_eq!(processed.load(Ordering::Relaxed), ROUNDS);
        assert!(
            every_publication_accounted,
            "a boundary race lost both work and its wake"
        );
    }
}
