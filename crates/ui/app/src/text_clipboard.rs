// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Text clipboard requests used by single-line editor fields.
//! Desktop transfers are handed to `shell` and completed by the app event loop.

#[cfg(not(test))]
use std::collections::VecDeque;
#[cfg(not(test))]
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};

#[cfg(test)]
thread_local! {
    static OWN: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

#[cfg(not(test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopRequest {
    ReadText(u64),
    WriteText(String),
}

#[cfg(not(test))]
fn requests() -> &'static Mutex<VecDeque<DesktopRequest>> {
    static REQUESTS: OnceLock<Mutex<VecDeque<DesktopRequest>>> = OnceLock::new();
    REQUESTS.get_or_init(|| Mutex::new(VecDeque::new()))
}

#[cfg(not(test))]
fn next_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(not(test))]
fn ready() -> &'static Mutex<VecDeque<(u64, Option<String>)>> {
    static READY: OnceLock<Mutex<VecDeque<(u64, Option<String>)>>> = OnceLock::new();
    READY.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// The clipboard's text, if it holds any. A desktop read is queued instead of waiting here.
pub fn get() -> Option<String> {
    #[cfg(test)]
    {
        return OWN.with(|c| c.borrow().clone()).filter(|s| !s.is_empty());
    }

    #[cfg(not(test))]
    {
        if let Some((_, value)) = ready().lock().expect("clipboard result lock").pop_front() {
            return value.filter(|s| !s.is_empty());
        }
        let id = next_id();
        requests().lock().expect("clipboard request lock").push_back(DesktopRequest::ReadText(id));
        None
    }
}

/// Publishes text asynchronously to the system clipboard.
pub fn set(text: &str) {
    #[cfg(test)]
    {
        OWN.with(|c| *c.borrow_mut() = Some(text.to_string()));
    }
    #[cfg(not(test))]
    {
        requests().lock().expect("clipboard request lock").push_back(DesktopRequest::WriteText(text.to_string()));
    }
}

/// Requests queued by key handlers; the shell executes these outside the UI thread.
#[cfg(not(test))]
pub fn take_requests() -> Vec<DesktopRequest> {
    requests().lock().expect("clipboard request lock").drain(..).collect()
}

/// Completes a pending paste. The runtime replays Ctrl+V only after checking its focus token.
#[cfg(not(test))]
pub fn complete_read(id: u64, value: Option<String>) {
    ready().lock().expect("clipboard result lock").push_back((id, value));
}

/// The text a one-line box takes from a paste: its first nonblank line, without a trailing line break.
pub fn one_line(text: &str) -> &str {
    text.lines().find(|l| !l.trim().is_empty()).unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clipboard_round_trip_and_single_line_normalization() {
        set("copied");
        assert_eq!(get().as_deref(), Some("copied"));
        assert_eq!(one_line("\r\nC:\\Samples\r\nmore"), "C:\\Samples");
        assert_eq!(one_line(""), "");
    }
}
