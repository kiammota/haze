// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Top-right cascading notification queue (simple FIFO/cascade toast stack).

use std::time::{Duration, Instant};

const MAX_VISIBLE: usize = 5;
const DEFAULT_INFO_TTL: Duration = Duration::from_millis(4500);
const DEFAULT_WARN_TTL: Duration = Duration::from_millis(7500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub id: u64,
    pub kind: NotifyKind,
    pub title: String,
    pub body: String,
    pub created_at: Instant,
    pub expires_at: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct NotificationQueue {
    next_id: u64,
    items: Vec<Notification>,
}

impl NotificationQueue {
    pub fn items(&self) -> &[Notification] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn push(&mut self, kind: NotifyKind, title: impl Into<String>, body: impl Into<String>) -> u64 {
        let ttl = match kind {
            NotifyKind::Info | NotifyKind::Success => Some(DEFAULT_INFO_TTL),
            NotifyKind::Warning | NotifyKind::Error => Some(DEFAULT_WARN_TTL),
        };
        self.push_with_ttl(kind, title, body, ttl)
    }

    pub fn push_with_ttl(
        &mut self,
        kind: NotifyKind,
        title: impl Into<String>,
        body: impl Into<String>,
        ttl: Option<Duration>,
    ) -> u64 {
        let now = Instant::now();
        let title = title.into();
        let body = body.into();
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        // Keep the newest items in a bounded cascade.
        if self.items.len() >= MAX_VISIBLE {
            self.items.remove(0);
        }
        self.items.push(Notification {
            id,
            kind,
            title,
            body,
            created_at: now,
            expires_at: ttl.map(|d| now + d),
        });
        id
    }

    pub fn info(&mut self, title: impl Into<String>, body: impl Into<String>) -> u64 {
        self.push(NotifyKind::Info, title, body)
    }

    pub fn success(&mut self, title: impl Into<String>, body: impl Into<String>) -> u64 {
        self.push(NotifyKind::Success, title, body)
    }

    pub fn warning(&mut self, title: impl Into<String>, body: impl Into<String>) -> u64 {
        self.push(NotifyKind::Warning, title, body)
    }

    pub fn error(&mut self, title: impl Into<String>, body: impl Into<String>) -> u64 {
        self.push(NotifyKind::Error, title, body)
    }

    pub fn dismiss(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|n| n.id != id);
        self.items.len() != before
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Expires finished toasts and returns true when the queue changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let before = self.items.len();
        self.items.retain(|n| n.expires_at.is_none_or(|exp| now < exp));
        self.items.len() != before
    }

    pub fn next_expiry(&self) -> Option<Instant> {
        self.items.iter().filter_map(|n| n.expires_at).min()
    }
}
