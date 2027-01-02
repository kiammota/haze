// Copyright (C) 2026 Haze contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) enum Part {
    Window(Win),
    DockPanel(Win),
    Divider(Vec<bool>),
    Tabs(Win),
    Preview,
}

type Layout = Vec<(Part, Rect)>;

impl App {
    /// The compositor's layout in paint order, including elements outside window bodies.
    fn layout_parts(&self) -> Layout {
        let s = &self.state;
        let mut parts = Vec::new();
        if s.browser_shown() && s.browser_legacy() {
            parts.push((Part::Window(Win::Browser), s.browser_rect()));
        }
        if s.docked().is_none() && s.dock_zoom.is_none() {
            let geometry = s.dock.geometry(s);
            for divider in geometry.dividers {
                parts.push((Part::Divider(divider.path), divider.rect));
            }
            for tabs in geometry.tabs {
                parts.push((Part::Tabs(tabs.active), tabs.rect));
            }
        }
        for (_, win) in s.internal_windows() {
            let part = if s.dock_manages(win) {
                Part::DockPanel(win)
            } else {
                Part::Window(win)
            };
            parts.push((part, views::paint_area(s, win)));
        }
        let drag = match self.drag {
            Some(Drag::Panel {
                win,
                start,
                original,
            }) => Some((win, start, original)),
            _ => None,
        };
        if let Some(rect) = crate::dock::preview_rect(s, drag, self.mouse) {
            parts.push((Part::Preview, rect));
        }
        parts
    }

    /// Record only after painting. A move, resize, tab change, or close must erase the old
    /// pixels as well as paint the new ones, even when the two bounds do not overlap.
    pub(in crate::app) fn remember_layout(&mut self) {
        self.layout_painted = self.layout_parts();
    }

    pub(in crate::app) fn dock_layout_is_painted(&self) -> bool {
        // Floating windows are handled by playlist covers. Dock chrome and the
        // translucent drag preview cannot be moved safely with the playlist.
        let dock_parts = |parts: Layout| {
            parts
                .into_iter()
                .filter(|(part, _)| !matches!(part, Part::Window(_)))
                .collect::<Layout>()
        };
        dock_parts(self.layout_parts()) == dock_parts(self.layout_painted.clone())
    }

    pub(in crate::app) fn damage_layout(&mut self) {
        // Detached surfaces have their own paint state and do not move the main layout.
        if self.state.surface.is_some() {
            return;
        }
        let next = self.layout_parts();
        if next == self.layout_painted {
            return;
        }
        let mut damage = Vec::new();
        for (index, (part, rect)) in self.layout_painted.iter().enumerate() {
            let position = next.iter().position(|(other, _)| other == part);
            if position.is_none_or(|i| next[i].1 != *rect) {
                damage.push(rect.outset(2.0));
                if let Some(i) = position {
                    damage.push(next[i].1.outset(2.0));
                }
            } else if let Some(i) = position {
                // Only overlapping parts need repainting when their stacking order changes.
                for (other, other_rect) in &self.layout_painted[..index] {
                    if next
                        .iter()
                        .position(|(p, _)| p == other)
                        .is_some_and(|j| j > i)
                    {
                        let overlap = rect.intersect(other_rect);
                        if !overlap.is_empty() {
                            damage.push(overlap.outset(2.0));
                        }
                    }
                }
            }
        }
        for (part, rect) in &next {
            if !self.layout_painted.iter().any(|(old, _)| old == part) {
                damage.push(rect.outset(2.0));
            }
        }
        for rect in damage {
            self.damage_rect(rect);
        }
    }
}

/// Enable with HAZE_DEBUG_DAMAGE=1. Outlines are removed on the next damaged frame.
pub(in crate::app) fn debug_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("HAZE_DEBUG_DAMAGE").is_some_and(|v| v == "1"))
}

pub(in crate::app) fn outline_regions(
    canvas: &mut Canvas,
    color: ui::Color,
    damage: Option<&[Rect]>,
) -> Vec<Rect> {
    let (w, h) = canvas.size();
    let whole = [Rect::new(0.0, 0.0, w, h)];
    let mut cleanup = Vec::new();
    for rect in damage.unwrap_or(&whole) {
        if rect.w < 4.0 || rect.h < 4.0 {
            continue;
        }
        canvas.stroke_rrect(rect.inset(1.0), 0.0, 1.0, color);
        // Keep only the outline strips, so debug cleanup stays local.
        cleanup.extend([
            Rect::new(rect.x, rect.y, rect.w, 3.0),
            Rect::new(rect.x, rect.bottom() - 3.0, rect.w, 3.0),
            Rect::new(rect.x, rect.y, 3.0, rect.h),
            Rect::new(rect.right() - 3.0, rect.y, 3.0, rect.h),
        ]);
    }
    cleanup
}
