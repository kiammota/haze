// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Bounded, allocation-free delivery of linked editor changes to a playing plugin.

use crossbeam_queue::ArrayQueue;

/// The editor writes normalized values and the processor consumes them at block boundaries.
pub struct ParamMailbox(ArrayQueue<(u32, f64)>);

impl Default for ParamMailbox {
    fn default() -> Self {
        Self(ArrayQueue::new(Self::CAPACITY))
    }
}

impl ParamMailbox {
    pub const CAPACITY: usize = 256;

    /// Returns false when the queue is full so the caller can use its normal edit path.
    pub fn send(&self, id: u32, value: f64) -> bool {
        self.0.push((id, value)).is_ok()
    }

    pub fn pop(&self) -> Option<(u32, f64)> {
        self.0.pop()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_fifo_preserves_values() {
        let mailbox = ParamMailbox::default();
        for id in 0..ParamMailbox::CAPACITY as u32 {
            assert!(mailbox.send(id, 0.5));
        }
        assert!(!mailbox.send(999, 1.0));
        for id in 0..ParamMailbox::CAPACITY as u32 {
            assert_eq!(mailbox.pop(), Some((id, 0.5)));
        }
        assert!(mailbox.is_empty());
    }
}
