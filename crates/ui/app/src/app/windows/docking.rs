// Copyright (C) 2026 Haze contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;
use crate::dock::{self, Axis, Dock, Node, Placement};

impl State {
    pub fn dock_visible(&self, win: Win) -> bool {
        if win == Win::Browser {
            self.browser_shown()
        } else {
            self.shown(win) && !self.is_detached(win)
        }
    }

    pub fn dock_manages(&self, win: Win) -> bool {
        self.dock.contains(win)
    }

    pub fn browser_legacy(&self) -> bool {
        self.browser_float.is_none() && !self.dock_manages(Win::Browser)
    }

    /// Browser space belongs to the tree once the browser has been docked.
    pub fn dock_workspace(&self) -> Rect {
        let left = if self.browser_shown() && self.browser_legacy() {
            views::browser_w(self)
        } else {
            0.0
        };
        let top = views::work_y(self);
        Rect::new(
            left,
            top,
            (self.screen.0 - left).max(0.0),
            (self.screen.1 - top).max(0.0),
        )
    }

    pub fn dock_rect(&self, win: Win) -> Option<Rect> {
        if let Some(zoom) = self.dock_zoom {
            return (zoom == win).then(|| self.dock_workspace());
        }
        self.dock
            .geometry(self)
            .panels
            .into_iter()
            .find(|p| p.win == win)
            .map(|p| p.rect)
    }

    pub fn browser_rect(&self) -> Rect {
        self.dock_rect(Win::Browser)
            .or(self.browser_float)
            .unwrap_or_else(|| {
                let top = views::work_y(self);
                Rect::new(
                    0.0,
                    top,
                    views::browser_w(self),
                    (self.screen.1 - top).max(0.0),
                )
            })
    }

    /// Only inline editors can be composed into the workspace. Native child windows keep
    /// their platform-specific ownership, clipping and input handling.
    pub fn can_dock(&self, win: Win) -> bool {
        dock::eligible(win)
            && !self.is_detached(win)
            && match win {
                Win::Hosted(row) => self.editor_host.inline(row).is_some(),
                _ => true,
            }
    }

    /// Find a target under the pointer, including a previously floating or maximized panel.
    fn dock_target(&self, dragged: Win, x: f32, y: f32) -> Option<(Win, Placement)> {
        if !self.dock_workspace().contains(x, y)
            && !(self.browser_shown() && self.browser_rect().contains(x, y))
        {
            return None;
        }
        let geometry = self.dock.geometry(self);
        // Floating windows obscure the workspace beneath them.
        for &win in self.z.iter().rev() {
            if win == dragged || self.is_detached(win) || self.dock_manages(win) {
                continue;
            }
            if self.can_dock(win) {
                let rect = self.win_rect(win);
                if let Some(place) = dock::placement_at(rect, x, y) {
                    return Some((win, place));
                }
            } else if self.win_rect(win).contains(x, y) {
                return None;
            }
            if self.is_max(win) {
                break;
            }
        }
        if self.browser_shown() && self.browser_legacy() && dragged != Win::Browser {
            if let Some(place) = dock::placement_at(self.browser_rect(), x, y) {
                return Some((Win::Browser, place));
            }
        }
        geometry
            .panels
            .into_iter()
            .filter(|p| p.win != dragged)
            .find_map(|p| dock::placement_at(p.rect, x, y).map(|place| (p.win, place)))
    }

    /// Build the same layout for preview and commit. A first drop promotes the target
    /// into the workspace; subsequent drops edit the existing tree.
    pub fn dock_drop_layout(&self, win: Win, x: f32, y: f32) -> Option<Dock> {
        if !self.can_dock(win) {
            return None;
        }
        let (target, placement) = self.dock_target(win, x, y)?;
        let mut next = self.dock.clone();
        if !next.contains(target) {
            let target_node = Node::panel(target);
            next.root = Some(match next.root.take() {
                None => target_node,
                Some(root) => Node::Split {
                    axis: Axis::Horizontal,
                    ratio: 0.25,
                    first: Box::new(target_node),
                    second: Box::new(root),
                },
            });
        }
        // A previously maximized panel must join the workspace when a panel is
        // docked beside the Browser or another floating window.
        if let Some(maximized) = self.docked()
            && maximized != win
            && !next.contains(maximized)
            && self.can_dock(maximized)
        {
            let ratio = if next.contains(Win::Browser) {
                0.25
            } else {
                0.5
            };
            if let Some(root) = next.root.take() {
                next.root = Some(Node::Split {
                    axis: Axis::Horizontal,
                    ratio,
                    first: Box::new(root),
                    second: Box::new(Node::panel(maximized)),
                });
            }
        }
        next.place(win, target, placement).then_some(next)
    }

    pub fn dock_preview(&self, win: Win, x: f32, y: f32) -> Option<Rect> {
        let next = self.dock_drop_layout(win, x, y)?;
        // Browser changes the workspace's left edge when it enters the tree.
        let workspace = if next.contains(Win::Browser) {
            let top = views::work_y(self);
            Rect::new(0.0, top, self.screen.0, (self.screen.1 - top).max(0.0))
        } else {
            self.dock_workspace()
        };
        next.geometry_in(self, workspace)
            .panels
            .into_iter()
            .find(|p| p.win == win)
            .map(|p| p.rect)
    }
}

impl App {
    #[cfg(plugin_windows)]
    pub(crate) fn restore_project_dock(&mut self) {
        let Some((dock, open)) = crate::layout::project_dock(&self.state) else {
            return;
        };
        let rows: Vec<_> = dock
            .windows()
            .into_iter()
            .filter_map(|win| match win {
                Win::Hosted(row) => Some(row),
                _ => None,
            })
            .collect();
        let mut opened = Vec::new();
        for row in rows {
            if self.state.editor_host.inline(row).is_some() {
                continue;
            }
            let plugins = &self.state.session.plugins;
            let result = if plugins
                .hosted
                .get(&row)
                .is_some_and(|hosted| hosted.inline.is_none())
            {
                self.state.editor_host.open_fallback(
                    plugins,
                    row,
                    "Restored parameter editor".into(),
                )
            } else {
                self.state.editor_host.open_inline(plugins, row)
            };
            if let Err(error) = result {
                for opened_row in opened {
                    self.state
                        .editor_host
                        .close_if_open(&mut self.state.session.plugins, opened_row);
                }
                self.state.message = Some(format!("Could not restore plugin layout: {error}"));
                return;
            }
            opened.push(row);
        }
        let managed = dock.windows();
        let covered: Vec<_> = self
            .state
            .z
            .iter()
            .copied()
            .filter(|&win| self.state.is_max(win) && !managed.contains(&win))
            .collect();
        for win in covered {
            self.state.hide(win);
        }
        self.state
            .z
            .retain(|win| !matches!(win, Win::Hosted(_)) || !managed.contains(win));
        self.state.dock = dock;
        self.state.dock_zoom = None;
        for row in open {
            let win = Win::Hosted(row);
            if !self.state.z.contains(&win) {
                self.state.z.push(win);
            }
        }
        self.invalidate();
    }

    pub(in crate::app) fn finish_panel_drag(
        &mut self,
        win: Win,
        start: (f32, f32),
        original: Rect,
    ) {
        let (x, y) = self.mouse;
        if (x - start.0).abs() + (y - start.1).abs() < 5.0 {
            self.damage_layout();
            return;
        }
        let next = self.state.dock_drop_layout(win, x, y);
        self.state.dock_zoom = None;
        if let Some(next) = next {
            // Older maximized windows were already covered by the frontmost one.
            // Keep them from covering the newly docked workspace.
            let covered: Vec<_> = self
                .state
                .z
                .iter()
                .copied()
                .filter(|&panel| self.state.is_max(panel) && !next.contains(panel))
                .collect();
            for panel in covered {
                self.state.hide(panel);
            }
            self.state.dock = next;
            if win == Win::Browser {
                self.state.browser_float = None;
                self.state.show_browser = true;
                self.state.z.retain(|&w| w != Win::Browser);
                self.damage_layout();
                return;
            }
            if let Some(slot) = win.slot() {
                self.state.wins[slot].maxed = false;
                self.state.wins[slot].mini = false;
            }
            self.state.raise(win);
        } else if self.state.dock_manages(win) {
            let work = self.state.dock_workspace();
            self.state.dock.remove(win);
            if win == Win::Browser {
                let width = views::browser_w(&self.state)
                    .max(180.0)
                    .min(work.w.max(180.0));
                let height = original.h.min((work.h * 0.7).max(160.0));
                let (left, top) = crate::win_clamp::keep(x - 40.0, y - 12.0, width, work);
                self.state.browser_float = Some(Rect::new(left, top, width, height));
                self.state.raise(win);
            } else if let Some(slot) = win.slot() {
                let width = original.w.max(win.min_size().0);
                let height = original.h.max(win.min_size().1);
                self.state.wins[slot] = WinState {
                    rect: Rect::new(
                        x - (start.0 - original.x).clamp(0.0, width),
                        y - 12.0,
                        width,
                        height,
                    ),
                    maxed: false,
                    mini: false,
                };
            } else if let Win::Hosted(_) = win {
                self.state.update_window(win, |ws| {
                    ws.rect.x = x - 30.0;
                    ws.rect.y = y - 12.0;
                });
            }
        } else if win == Win::Browser {
            let work = self.state.dock_workspace();
            let height = if self.state.browser_legacy() {
                original.h.min((work.h * 0.7).max(160.0))
            } else {
                original.h
            };
            let (left, top) = crate::win_clamp::keep(
                x - (start.0 - original.x).clamp(0.0, original.w),
                y - (start.1 - original.y),
                original.w,
                self.state.dock_workspace(),
            );
            self.state.browser_float = Some(Rect::new(left, top, original.w, height));
            self.state.raise(win);
        } else if let Some(slot) = win.slot() {
            let r = self.state.float_rect(win);
            self.state.wins[slot].maxed = false;
            self.state.wins[slot].rect = Rect::new(
                x - (start.0 - original.x).clamp(0.0, r.w),
                (y - (start.1 - original.y)).max(views::work_y(&self.state)),
                r.w,
                r.h,
            );
        }
        self.damage_layout();
    }

    pub(in crate::app) fn dock_action(&mut self, action: &Action) -> bool {
        match action {
            Action::DockTab(win) => {
                self.state.dock_zoom = None;
                self.state.dock.activate(*win);
                let original = self.state.win_rect(*win);
                if *win != Win::Browser {
                    self.state.raise(*win);
                }
                self.drag = Some(Drag::Panel {
                    win: *win,
                    start: self.mouse,
                    original,
                });
                self.invalidate();
                true
            }
            Action::DockDivider(path) => {
                if let Some(divider) = self
                    .state
                    .dock
                    .geometry(&self.state)
                    .dividers
                    .into_iter()
                    .find(|d| d.path == *path)
                {
                    self.drag = Some(Drag::DockDivider {
                        path: path.clone(),
                        axis: divider.axis,
                        parent: divider.parent,
                        grab_offset: match divider.axis {
                            Axis::Horizontal => self.mouse.0 - divider.rect.x,
                            Axis::Vertical => self.mouse.1 - divider.rect.y,
                        },
                    });
                }
                true
            }
            _ => false,
        }
    }

    pub(in crate::app) fn dock_resize(
        &mut self,
        path: &[bool],
        axis: Axis,
        parent: Rect,
        x: f32,
        y: f32,
    ) -> Option<f32> {
        let ratio = match axis {
            Axis::Horizontal => (x - parent.x) / (parent.w - dock::DIVIDER).max(1.0),
            Axis::Vertical => (y - parent.y) / (parent.h - dock::DIVIDER).max(1.0),
        };
        self.state.dock.resize(path, ratio);
        // The layout may clamp the requested split to the panels' minimum
        // sizes. Store the visible position so a saved split has no hidden
        // travel beyond that limit.
        let divider = self
            .state
            .dock
            .geometry(&self.state)
            .dividers
            .into_iter()
            .find(|divider| divider.path == path)?;
        let (position, start, length) = match axis {
            Axis::Horizontal => (divider.rect.x, parent.x, parent.w),
            Axis::Vertical => (divider.rect.y, parent.y, parent.h),
        };
        let visible_ratio = (position - start) / (length - dock::DIVIDER).max(1.0);
        self.state.dock.resize(path, visible_ratio);
        self.damage_layout();
        Some(position)
    }
}
