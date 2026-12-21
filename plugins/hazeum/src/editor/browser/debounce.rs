// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Debounce catalog filtering without delaying text entry or spawning timer threads.

use std::time::{Duration, Instant};

const SEARCH_DELAY: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct SearchFilter {
    applied: String,
    deadline: Option<Instant>,
}

impl SearchFilter {
    pub fn query(&self) -> &str {
        &self.applied
    }

    pub fn pending(&self) -> bool {
        self.deadline.is_some()
    }

    pub fn edited(&mut self, text: &str, now: Instant) {
        if text.is_empty() {
            // Clearing is a reset and cancels any outstanding query immediately.
            self.applied.clear();
            self.deadline = None;
        } else if text == self.applied {
            self.deadline = None;
        } else {
            // Only the most recent edit is allowed to run.
            self.deadline = Some(now + SEARCH_DELAY);
        }
    }

    pub fn poll(&mut self, text: &str, now: Instant) -> bool {
        if self.deadline.is_none_or(|deadline| now < deadline) {
            return false;
        }
        self.deadline = None;
        if self.applied == text {
            return false;
        }
        self.applied = text.to_owned();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_query_runs_after_the_quiet_period() {
        let start = Instant::now();
        let mut filter = SearchFilter::default();
        filter.edited("b", start);
        filter.edited("ba", start + Duration::from_millis(250));
        assert!(!filter.poll("ba", start + Duration::from_millis(500)));
        assert_eq!(filter.query(), "");
        assert!(!filter.poll("ba", start + Duration::from_millis(749)));
        assert!(filter.poll("ba", start + Duration::from_millis(750)));
        assert_eq!(filter.query(), "ba");
        assert!(!filter.pending());
    }

    #[test]
    fn clearing_or_returning_to_the_applied_query_cancels_pending_work() {
        let start = Instant::now();
        let mut filter = SearchFilter::default();
        filter.edited("bass", start);
        assert!(filter.poll("bass", start + SEARCH_DELAY));
        filter.edited("bass drum", start + SEARCH_DELAY);
        filter.edited("bass", start + SEARCH_DELAY);
        assert!(!filter.pending());
        filter.edited("kick", start + SEARCH_DELAY);
        filter.edited("", start + SEARCH_DELAY);
        assert!(!filter.pending());
        assert_eq!(filter.query(), "");
        assert!(!filter.poll("", start + SEARCH_DELAY * 3));
    }
}
