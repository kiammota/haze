// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Centralized, compact, theme-aware notification system.
//!
//! Reuses Haze's shared animation engine (`crate::anim`) so enter/exit fades, subtle offset
//! slides, and stack-reposition transitions respect the user's `Off`, `Subtle`, `Polished`, and
//! `Playful` animation setting with zero idle repaint loops and zero audio-thread interference.

use std::time::{Duration, Instant};

use crate::anim;

pub const MAX_VISIBLE: usize = 4;
pub const DEFAULT_INFO_TTL: Duration = Duration::from_millis(2600);
pub const DEFAULT_SUCCESS_TTL: Duration = Duration::from_millis(2800);
pub const DEFAULT_WARN_TTL: Duration = Duration::from_millis(4800);
pub const DEFAULT_ERROR_TTL: Duration = Duration::from_millis(6000);

pub const CARD_H: f32 = 44.0;
pub const DETAILS_H: f32 = 58.0;
pub const CARD_GAP: f32 = 6.0;

pub type NotifyKind = NotificationKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationKind {
    Info,
    Success,
    Warning,
    Error,
    Progress,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationAction {
    OpenHazeUpdate,
}

#[derive(Clone, Debug)]
pub struct Notification {
    pub id: u64,
    pub kind: NotificationKind,
    pub title: String,
    pub message: String,
    pub group_key: Option<String>,
    pub progress: Option<f32>,
    pub details: Option<String>,
    pub details_expanded: bool,
    pub count: u32,
    pub created_at: Instant,
    pub ttl: Option<Duration>,
    /// Animated presence factor in `0.0..=1.0` (0 = invisible/off, 1 = fully visible).
    pub presence: f32,
    /// Animated vertical position (px from stack top) for smooth stack repositioning.
    pub y_pos: f32,
    /// True once dismissed or expired and smoothly animating out.
    pub exiting: bool,
    pub action: Option<NotificationAction>,
}

impl Notification {
    pub fn card_height(&self) -> f32 {
        if self.details_expanded && self.details.is_some() {
            CARD_H + DETAILS_H
        } else {
            CARD_H
        }
    }

    pub fn auto_dismiss_at(&self) -> Option<Instant> {
        if self.exiting || self.details_expanded || self.kind == NotificationKind::Progress {
            return None;
        }
        self.ttl.map(|ttl| self.created_at + ttl)
    }

    pub fn remaining_frac(&self, now: Instant) -> Option<f32> {
        if self.exiting || self.kind == NotificationKind::Progress {
            return None;
        }
        let ttl = self.ttl?;
        let total = ttl.as_secs_f32().max(0.001);
        if self.details_expanded {
            return Some(1.0);
        }
        let elapsed = now.saturating_duration_since(self.created_at).as_secs_f32();
        Some((1.0 - elapsed / total).clamp(0.0, 1.0))
    }
}

#[derive(Debug, Default)]
pub struct NotificationQueue {
    next_id: u64,
    entries: Vec<Notification>,
    last_tick: Option<Instant>,
    /// Set to true when the last visible toast finishes exiting so the caller can clear its rect.
    just_emptied: bool,
}

fn enter_tau(level: anim::Level) -> f64 {
    match level {
        anim::Level::Off => 0.0,
        anim::Level::Subtle => 0.045,
        anim::Level::Polished => 0.065,
        anim::Level::Playful => 0.075,
    }
}

fn exit_tau(level: anim::Level) -> f64 {
    match level {
        anim::Level::Off => 0.0,
        anim::Level::Subtle => 0.035,
        anim::Level::Polished => 0.050,
        anim::Level::Playful => 0.055,
    }
}

fn stack_tau(level: anim::Level) -> f64 {
    match level {
        anim::Level::Off => 0.0,
        anim::Level::Subtle => 0.045,
        anim::Level::Polished => 0.060,
        anim::Level::Playful => 0.070,
    }
}

fn default_ttl(kind: NotificationKind) -> Option<Duration> {
    match kind {
        NotificationKind::Info => Some(DEFAULT_INFO_TTL),
        NotificationKind::Success => Some(DEFAULT_SUCCESS_TTL),
        NotificationKind::Warning => Some(DEFAULT_WARN_TTL),
        NotificationKind::Error => Some(DEFAULT_ERROR_TTL),
        NotificationKind::Progress => None,
    }
}

impl NotificationQueue {
    fn target_y_for_index(&self, idx: usize) -> f32 {
        let mut y = 0.0f32;
        for item in self.entries.iter().take(idx) {
            if !item.exiting {
                y += item.card_height() + CARD_GAP;
            }
        }
        y
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.next_id
    }

    fn enforce_cap(&mut self) {
        let instant = anim::instant();
        let active_count = self.entries.iter().filter(|n| !n.exiting).count();
        if active_count <= MAX_VISIBLE {
            return;
        }
        let mut to_drop = active_count - MAX_VISIBLE;
        for n in &mut self.entries {
            if to_drop == 0 {
                break;
            }
            if !n.exiting && n.kind != NotificationKind::Progress {
                if instant {
                    n.presence = 0.0;
                }
                n.exiting = true;
                to_drop -= 1;
            }
        }
        if instant {
            self.entries.retain(|n| !n.exiting);
        }
    }

    pub fn push(
        &mut self,
        kind: NotificationKind,
        title: impl Into<String>,
        message: impl Into<String>,
        ttl: Duration,
    ) -> u64 {
        self.push_with_details(kind, title, message, None, Some(ttl))
    }

    pub fn push_with_details(
        &mut self,
        kind: NotificationKind,
        title: impl Into<String>,
        message: impl Into<String>,
        details: Option<String>,
        ttl: Option<Duration>,
    ) -> u64 {
        let now = Instant::now();
        let id = self.alloc_id();
        let target_y = self.target_y_for_index(self.entries.len());
        let initial_presence = if anim::instant() { 1.0 } else { 0.01 };
        self.entries.push(Notification {
            id,
            kind,
            title: title.into(),
            message: message.into(),
            group_key: None,
            progress: (kind == NotificationKind::Progress).then_some(0.0),
            details: details.filter(|d| !d.trim().is_empty()),
            details_expanded: false,
            count: 1,
            created_at: now,
            ttl,
            presence: initial_presence,
            y_pos: target_y,
            exiting: false,
            action: None,
        });
        self.last_tick = Some(now);
        self.enforce_cap();
        id
    }

    /// Groups related notifications under `group_key` so repeated/parallel events update a single
    /// compact toast in place instead of flooding the screen.
    pub fn upsert_group(
        &mut self,
        group_key: impl Into<String>,
        kind: NotificationKind,
        title: impl Into<String>,
        message: impl Into<String>,
        details: Option<String>,
    ) -> u64 {
        let key = group_key.into();
        let now = Instant::now();
        let ttl = default_ttl(kind);
        let details = details.filter(|d| !d.trim().is_empty());
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|n| !n.exiting && n.group_key.as_deref() == Some(key.as_str()))
        {
            existing.kind = kind;
            existing.title = title.into();
            existing.message = message.into();
            if details.is_some() {
                existing.details = details;
            }
            existing.progress = None;
            existing.count = existing.count.saturating_add(1);
            existing.created_at = now;
            existing.ttl = ttl;
            self.last_tick = Some(now);
            return existing.id;
        }
        let id = self.alloc_id();
        let target_y = self.target_y_for_index(self.entries.len());
        let initial_presence = if anim::instant() { 1.0 } else { 0.01 };
        self.entries.push(Notification {
            id,
            kind,
            title: title.into(),
            message: message.into(),
            group_key: Some(key),
            progress: None,
            details,
            details_expanded: false,
            count: 1,
            created_at: now,
            ttl,
            presence: initial_presence,
            y_pos: target_y,
            exiting: false,
            action: None,
        });
        self.last_tick = Some(now);
        self.enforce_cap();
        id
    }

    /// Creates or updates a single progress notification that can later evolve into success/error.
    pub fn upsert_progress(
        &mut self,
        group_key: impl Into<String>,
        title: impl Into<String>,
        message: impl Into<String>,
        progress: Option<f32>,
        details: Option<String>,
    ) -> u64 {
        let key = group_key.into();
        let now = Instant::now();
        let progress = progress.map(|p| p.clamp(0.0, 1.0));
        let details = details.filter(|d| !d.trim().is_empty());
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|n| !n.exiting && n.group_key.as_deref() == Some(key.as_str()))
        {
            existing.kind = NotificationKind::Progress;
            existing.title = title.into();
            existing.message = message.into();
            existing.progress = progress;
            if details.is_some() {
                existing.details = details;
            }
            existing.created_at = now;
            existing.ttl = None;
            self.last_tick = Some(now);
            return existing.id;
        }
        let id = self.alloc_id();
        let target_y = self.target_y_for_index(self.entries.len());
        let initial_presence = if anim::instant() { 1.0 } else { 0.01 };
        self.entries.push(Notification {
            id,
            kind: NotificationKind::Progress,
            title: title.into(),
            message: message.into(),
            group_key: Some(key),
            progress,
            details,
            details_expanded: false,
            count: 1,
            created_at: now,
            ttl: None,
            presence: initial_presence,
            y_pos: target_y,
            exiting: false,
            action: None,
        });
        self.last_tick = Some(now);
        self.enforce_cap();
        id
    }

    /// Evolves an active progress notification into a final outcome (Success, Warning, Error, Info)
    /// without spawning a second toast.
    pub fn finish_progress(
        &mut self,
        group_key: impl Into<String>,
        kind: NotificationKind,
        title: impl Into<String>,
        message: impl Into<String>,
        details: Option<String>,
    ) -> u64 {
        let key = group_key.into();
        let now = Instant::now();
        let ttl = default_ttl(kind);
        let details = details.filter(|d| !d.trim().is_empty());
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|n| !n.exiting && n.group_key.as_deref() == Some(key.as_str()))
        {
            existing.kind = kind;
            existing.title = title.into();
            existing.message = message.into();
            existing.progress = None;
            if details.is_some() {
                existing.details = details;
            }
            existing.created_at = now;
            existing.ttl = ttl;
            self.last_tick = Some(now);
            return existing.id;
        }
        self.upsert_group(key, kind, title, message, details)
    }

    /// Keep a single update offer visible until the user opens or dismisses it.
    pub fn haze_update_available(&mut self, version: &str) -> u64 {
        let message = format!("Haze {version} is ready to review.");
        if let Some(existing) = self
            .entries
            .iter_mut()
            .find(|item| !item.exiting && item.action == Some(NotificationAction::OpenHazeUpdate))
        {
            existing.message = message;
            return existing.id;
        }
        let id = self.push_with_details(
            NotificationKind::Info,
            "Haze update available!",
            message,
            None,
            None,
        );
        if let Some(item) = self.entries.iter_mut().find(|item| item.id == id) {
            item.action = Some(NotificationAction::OpenHazeUpdate);
        }
        id
    }

    pub fn info(&mut self, title: impl Into<String>, message: impl Into<String>) -> u64 {
        self.push(NotificationKind::Info, title, message, DEFAULT_INFO_TTL)
    }

    pub fn success(&mut self, title: impl Into<String>, message: impl Into<String>) -> u64 {
        self.push(
            NotificationKind::Success,
            title,
            message,
            DEFAULT_SUCCESS_TTL,
        )
    }

    pub fn warning(&mut self, title: impl Into<String>, message: impl Into<String>) -> u64 {
        self.push(NotificationKind::Warning, title, message, DEFAULT_WARN_TTL)
    }

    pub fn error(&mut self, title: impl Into<String>, message: impl Into<String>) -> u64 {
        self.push(NotificationKind::Error, title, message, DEFAULT_ERROR_TTL)
    }

    pub fn dismiss(&mut self, id: u64) -> bool {
        let Some(pos) = self.entries.iter().position(|n| n.id == id && !n.exiting) else {
            return false;
        };
        if anim::instant() {
            self.entries.remove(pos);
            if self.entries.is_empty() {
                self.just_emptied = true;
            }
        } else {
            self.entries[pos].exiting = true;
            self.last_tick = Some(Instant::now());
        }
        true
    }

    pub fn toggle_details(&mut self, id: u64) -> bool {
        let Some(n) = self
            .entries
            .iter_mut()
            .find(|n| n.id == id && !n.exiting && n.details.is_some())
        else {
            return false;
        };
        n.details_expanded = !n.details_expanded;
        if !n.details_expanded {
            // Give the user a fresh short window after collapsing details.
            n.created_at = Instant::now();
        }
        self.last_tick = Some(Instant::now());
        true
    }

    /// Active (non-exiting) notifications in chronological order.
    pub fn items(&self) -> Vec<&Notification> {
        self.entries.iter().filter(|n| !n.exiting).collect()
    }

    /// All notifications currently drawn (including those smoothly fading out).
    pub fn visible_items(&self) -> &[Notification] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// True ONLY while an enter, exit, or stack-reposition transition is actively moving.
    /// Returns `false` when notifications are resting so the UI loop stays in `ControlFlow::Wait`.
    pub fn is_animating(&self) -> bool {
        if self.entries.is_empty() || anim::instant() {
            return false;
        }
        let mut target_y = 0.0f32;
        for n in &self.entries {
            if n.exiting {
                if n.presence > 0.01 {
                    return true;
                }
            } else {
                if (1.0 - n.presence).abs() > 0.01 || (target_y - n.y_pos).abs() > 0.4 {
                    return true;
                }
                target_y += n.card_height() + CARD_GAP;
            }
        }
        false
    }

    /// Advances expiry and active animations; returns true only when a repaint is needed.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.entries.is_empty() {
            self.last_tick = None;
            return std::mem::take(&mut self.just_emptied);
        }

        let level = anim::level();
        let instant = level == anim::Level::Off;
        let dt = self
            .last_tick
            .map(|prev| {
                now.saturating_duration_since(prev)
                    .as_secs_f64()
                    .clamp(0.001, 0.05)
            })
            .unwrap_or(1.0 / 60.0);
        self.last_tick = Some(now);

        let mut changed = std::mem::take(&mut self.just_emptied);

        // 1. Trigger expiry for timed notifications.
        for n in &mut self.entries {
            if let Some(deadline) = n.auto_dismiss_at()
                && now >= deadline
            {
                n.exiting = true;
                changed = true;
            }
        }

        // 2. Advance presence (fade/slide) and vertical stack position via `crate::anim::follow`.
        let mut target_y = 0.0f32;
        for n in &mut self.entries {
            if n.exiting {
                if instant {
                    n.presence = 0.0;
                    changed = true;
                } else {
                    let next = anim::follow(f64::from(n.presence), 0.0, dt, exit_tau(level)) as f32;
                    let next = if next < 0.015 { 0.0 } else { next };
                    if (next - n.presence).abs() > 1e-4 {
                        n.presence = next;
                        changed = true;
                    }
                }
            } else {
                if instant {
                    if (n.presence - 1.0).abs() > 1e-4 || (n.y_pos - target_y).abs() > 1e-3 {
                        n.presence = 1.0;
                        n.y_pos = target_y;
                        changed = true;
                    }
                } else {
                    let next_p =
                        anim::follow(f64::from(n.presence), 1.0, dt, enter_tau(level)) as f32;
                    let next_p = if (1.0 - next_p).abs() < 0.01 {
                        1.0
                    } else {
                        next_p
                    };
                    if (next_p - n.presence).abs() > 1e-4 {
                        n.presence = next_p;
                        changed = true;
                    }
                    let next_y = anim::follow(
                        f64::from(n.y_pos),
                        f64::from(target_y),
                        dt,
                        stack_tau(level),
                    ) as f32;
                    let next_y = if (target_y - next_y).abs() < 0.35 {
                        target_y
                    } else {
                        next_y
                    };
                    if (next_y - n.y_pos).abs() > 1e-3 {
                        n.y_pos = next_y;
                        changed = true;
                    }
                }
                target_y += n.card_height() + CARD_GAP;
            }
        }

        // 3. Remove fully faded-out notifications.
        let before = self.entries.len();
        self.entries.retain(|n| !(n.exiting && n.presence <= 0.0));
        if self.entries.len() != before {
            changed = true;
            if self.entries.is_empty() {
                self.last_tick = None;
            }
        }

        changed
    }

    pub fn next_expiry(&self) -> Option<Instant> {
        self.entries
            .iter()
            .filter_map(Notification::auto_dismiss_at)
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_notification_is_persistent_and_deduplicated() {
        let mut center = NotificationQueue::default();
        let id = center.haze_update_available("1.2.0");
        assert_eq!(center.haze_update_available("1.3.0"), id);
        assert_eq!(center.items().len(), 1);
        let notification = &center.items()[0];
        assert_eq!(
            notification.action,
            Some(NotificationAction::OpenHazeUpdate)
        );
        assert!(notification.ttl.is_none());
        assert!(notification.message.contains("1.3.0"));
    }

    #[test]
    fn groups_related_events_into_single_notification() {
        anim::set_level(anim::Level::Off);
        let mut center = NotificationQueue::default();
        let id1 =
            center.upsert_progress("plugin.install", "Installing", "1/3 CLAP", Some(0.33), None);
        let id2 =
            center.upsert_progress("plugin.install", "Installing", "2/3 VST3", Some(0.66), None);
        let id3 = center.finish_progress(
            "plugin.install",
            NotificationKind::Success,
            "Installed",
            "3 plugins verified",
            Some("CLAP, VST3, VST2".into()),
        );
        assert_eq!(id1, id2);
        assert_eq!(id2, id3);
        assert_eq!(center.items().len(), 1);
        assert_eq!(center.items()[0].kind, NotificationKind::Success);
        assert!(center.items()[0].details.is_some());
    }

    #[test]
    fn info_ttl_is_compact_two_to_three_seconds() {
        assert!(DEFAULT_INFO_TTL >= Duration::from_secs(2));
        assert!(DEFAULT_INFO_TTL <= Duration::from_secs(3));
        assert!(DEFAULT_SUCCESS_TTL >= Duration::from_secs(2));
        assert!(DEFAULT_SUCCESS_TTL <= Duration::from_secs(3));
    }

    #[test]
    fn toggle_details_pauses_auto_expiry() {
        anim::set_level(anim::Level::Off);
        let mut center = NotificationQueue::default();
        let id = center.push_with_details(
            NotificationKind::Error,
            "Failed",
            "Could not load",
            Some("Missing libfoo.so".into()),
            Some(DEFAULT_ERROR_TTL),
        );
        assert!(center.next_expiry().is_some());
        assert!(center.toggle_details(id));
        assert!(center.next_expiry().is_none());
        assert!(center.toggle_details(id));
        assert!(center.next_expiry().is_some());
    }
}
