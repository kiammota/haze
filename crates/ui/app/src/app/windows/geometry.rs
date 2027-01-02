// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

/// Child windows. The main editors can float, move, resize, minimize and maximize.
/// All windows share one stacking order (`State::z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Win {
    Playlist,
    Mixer,
    ChannelRack,
    PianoRoll,
    Browser,
    Plugin,
    /// The Plugin performance monitor (spec: ui/plugin-performance.md).
    Perf,
    /// The Tempo tapper (spec: ui/tempo-tapper.md).
    Tapper,
    /// The Touch controller (spec: ui/touch-controller.md).
    Touch,
    /// The piano roll's Strum dialog (spec: ui/piano-strum.md).
    Strum,
    /// The piano roll's Note properties window (spec: ui/piano-note-properties.md).
    NoteProps,
    /// The piano roll's Arpeggiate dialog (spec: ui/piano-arpeggiate.md).
    Arp,
    /// The piano roll's Flam, Flip and Scale levels dialogs, one at a time (spec: ui/piano-flam.md, ui/piano-flip.md,
    /// ui/piano-level-scaling.md).
    PianoDlg,
    /// The event editor (spec: ui/event-editor.md).
    Events,
    /// A container's window: its effects with their wet and dry knobs (Haze's design: spec
    /// plugins/patcher/README.md §4.3).
    Container,
    /// The plugin palette: the searchable list of the installed plugins a pick adds from (Haze's design: spec
    /// ui/plugin-menu.md §6).
    PluginPalette,
    /// A docked hosted-plugin window (a native child window; rack row), stacked with the drawn windows.
    Hosted(usize),
}

impl Win {
    /// Windows with a shell surface and a persistent floating rectangle.
    pub fn can_detach(self) -> bool {
        self.slot().is_some()
    }

    /// Index into `State::wins` for the windows with a stored rect, move and resize.
    pub fn slot(self) -> Option<usize> {
        match self {
            Win::Playlist => Some(0),
            Win::Mixer => Some(1),
            Win::PianoRoll => Some(2),
            Win::ChannelRack => Some(3),
            _ => None,
        }
    }

    /// Smallest outer size (the layouts stay intact down to this).
    pub fn min_size(self) -> (f32, f32) {
        match self {
            Win::Playlist => (520.0, 220.0),
            Win::Mixer => (560.0, 400.0),
            Win::PianoRoll => (540.0, 320.0),
            Win::Hosted(_) => (200.0, 120.0),
            _ => (0.0, 0.0),
        }
    }
}

/// The three VIEW > Layout close commands (spec: ui/close-windows.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseAll {
    /// Every window (F12).
    All,
    /// Every window but the focused one (Ctrl+F12).
    Unfocused,
    /// The channel settings window and the hosted plugin windows (Alt+F12).
    Plugins,
}

/// Where a window sits when floating, and its title-bar states.
#[derive(Clone, Copy)]
pub struct WinState {
    pub rect: Rect,
    /// Fills the workspace.
    pub maxed: bool,
    /// Collapsed to its title bar.
    pub mini: bool,
}

/// Resize edge bits for `Action::WinResize`.
pub const EDGE_L: u8 = 1;

pub const EDGE_R: u8 = 2;

pub const EDGE_T: u8 = 4;

pub const EDGE_B: u8 = 8;

/// Title bar height of the three docked-style windows.
pub const TITLE_H: f32 = 23.0;

/// Moves the floating windows `dy` down with the workspace's top, keeping them below it: the toolbar hidden or shown
/// (spec: ui/toolbar-menu.md §5), its band grown or shrunk by Toolbars scaling (spec: ui/ui-scaling.md §1).
pub fn lift_windows(s: &mut State, dy: f32) {
    let top = views::work_y(s);
    let lift = |y: &mut f32| *y = (*y + dy).max(top);
    for w in &mut s.wins {
        lift(&mut w.rect.y);
    }
    for pos in [
        &mut s.plugin_pos,
        &mut s.perf.pos,
        &mut s.tapper.pos,
        &mut s.touch.pos,
        &mut s.strum.pos,
        &mut s.arp.pos,
        &mut s.events.pos,
    ] {
        lift(&mut pos.1);
    }
    for pos in &mut s.piano_dlg.pos {
        lift(&mut pos.1);
    }
}

impl State {
    /// Geometry of a composited window, including in-process plugin editors.
    pub(crate) fn window_state(&self, w: Win) -> Option<WinState> {
        match w {
            Win::Hosted(row) => self
                .editor_host
                .inline(row)
                .map(|e| e.borrow().window().get()),
            _ => w.slot().map(|i| self.wins[i]),
        }
    }

    pub(crate) fn update_window(&mut self, w: Win, update: impl FnOnce(&mut WinState)) {
        if let Win::Hosted(row) = w {
            if let Some(e) = self.editor_host.inline(row) {
                let e = e.borrow();
                let cell = e.window();
                let mut ws = cell.get();
                update(&mut ws);
                cell.set(ws);
            }
        } else if let Some(i) = w.slot() {
            update(&mut self.wins[i]);
        }
    }

    /// Whether this window's editor has declared that it can change content size.
    pub(crate) fn window_can_resize(&self, w: Win) -> bool {
        match w {
            Win::Hosted(row) => self
                .editor_host
                .inline(row)
                .is_some_and(|e| e.borrow().resize_capabilities().is_some()),
            _ => w.slot().is_some(),
        }
    }

    /// Only an editor that can size its content may maximize into the available workspace.
    pub(crate) fn window_can_maximize(&self, w: Win) -> bool {
        match w {
            Win::Hosted(row) => self.editor_host.inline(row).is_some_and(|e| {
                let editor = e.borrow();
                editor.resize_capabilities().is_some_and(|c| {
                    let work = self.work_rect();
                    let content = ((work.w - 14.0).max(1.0), (work.h - 35.0).max(1.0));
                    let min_fits = c.min.0 as f32 <= content.0 && c.min.1 as f32 <= content.1;
                    let max_fits = c
                        .max
                        .is_none_or(|max| max.0 as f32 >= content.0 && max.1 as f32 >= content.1);
                    let aspect_fits = c.aspect_ratio.is_none_or(|ratio| {
                        ratio.is_finite()
                            && ratio > 0.0
                            && (content.0 / content.1 - ratio).abs() <= 0.01
                    });
                    min_fits && max_fits && aspect_fits
                })
            }),
            _ => w.slot().is_some(),
        }
    }

    /// Outer minimum derived from the editor's own content limits and the shared frame decorations.
    pub(crate) fn window_min_size(&self, w: Win) -> (f32, f32) {
        if w == Win::ChannelRack {
            return (views::rack::min_w(self), views::rack::MIN_H);
        }
        if let Win::Hosted(row) = w
            && let Some(editor) = self.editor_host.inline(row)
        {
            let editor = editor.borrow();
            let size = editor.size();
            let content = editor
                .resize_capabilities()
                .map_or(size, |limits| limits.min);
            return (content.0 as f32 + 14.0, content.1 as f32 + 35.0);
        }
        w.min_size()
    }

    /// Outer maximum, when the editor declares one.
    pub(crate) fn window_max_size(&self, w: Win) -> Option<(f32, f32)> {
        let Win::Hosted(row) = w else { return None };
        let editor = self.editor_host.inline(row)?;
        let editor = editor.borrow();
        let max = editor.resize_capabilities()?.max?;
        Some((max.0 as f32 + 14.0, max.1 as f32 + 35.0))
    }

    pub(crate) fn window_aspect_ratio(&self, w: Win) -> Option<f32> {
        let Win::Hosted(row) = w else { return None };
        let editor = self.editor_host.inline(row)?;
        editor
            .borrow()
            .resize_capabilities()?
            .aspect_ratio
            .filter(|r| r.is_finite() && *r > 0.0)
    }

    pub(crate) fn resize_hosted_editor(&mut self, w: Win, size: (u32, u32)) -> Option<(u32, u32)> {
        let Win::Hosted(row) = w else { return None };
        self.editor_host
            .inline(row)?
            .borrow_mut()
            .set_editor_size(size)
    }

    /// Keep maximized hosted content in step with the workspace when the main window changes size. If an editor
    /// cannot accept the workspace size, restore it to its floating geometry and size its frame to the accepted
    /// content dimensions.
    pub(crate) fn sync_maximized_hosted_editors(&mut self) {
        let rows: Vec<_> = self.session.plugins.hosted.keys().copied().collect();
        for row in rows {
            let win = Win::Hosted(row);
            if !self.window_state(win).is_some_and(|ws| ws.maxed) {
                continue;
            }
            if !self.window_can_maximize(win) {
                let floating = self.float_rect(win);
                let requested = (
                    (floating.w - 14.0).round().max(1.0) as u32,
                    (floating.h - 35.0).round().max(1.0) as u32,
                );
                let accepted = self.resize_hosted_editor(win, requested);
                self.update_window(win, |ws| {
                    ws.maxed = false;
                    if let Some((width, height)) = accepted {
                        ws.rect.w = width as f32 + 14.0;
                        ws.rect.h = height as f32 + 35.0;
                    }
                });
                continue;
            }
            let work = self.work_rect();
            let outer = self.constrain_window_size(win, (work.w, work.h), EDGE_R | EDGE_B);
            let requested = (
                (outer.0 - 14.0).round().max(1.0) as u32,
                (outer.1 - 35.0).round().max(1.0) as u32,
            );
            let Some(accepted) = self.resize_hosted_editor(win, requested) else {
                self.update_window(win, |ws| ws.maxed = false);
                continue;
            };
            if accepted != requested {
                self.update_window(win, |ws| {
                    ws.maxed = false;
                    ws.rect.w = accepted.0 as f32 + 14.0;
                    ws.rect.h = accepted.1 as f32 + 35.0;
                });
            }
        }
    }

    /// Apply declared content bounds and aspect ratio to a proposed outer frame size.
    pub(crate) fn constrain_window_size(&self, w: Win, outer: (f32, f32), edges: u8) -> (f32, f32) {
        if w == Win::ChannelRack {
            return views::rack::snap_size(self, outer.0, outer.1);
        }
        let min = self.window_min_size(w);
        let max = self
            .window_max_size(w)
            .unwrap_or((f32::INFINITY, f32::INFINITY));
        let clamp_outer = |v: f32, low: f32, high: f32| v.clamp(low, high.max(low));
        let mut size = (
            clamp_outer(outer.0, min.0, max.0),
            clamp_outer(outer.1, min.1, max.1),
        );
        let Some(ratio) = self.window_aspect_ratio(w) else {
            return size;
        };

        let (min_w, min_h) = (min.0 - 14.0, min.1 - 35.0);
        let (max_w, max_h) = (max.0 - 14.0, max.1 - 35.0);
        let lower_w = min_w.max(min_h * ratio);
        let upper_w = max_w.min(max_h * ratio);
        if upper_w < lower_w {
            return size;
        }
        let horizontal = edges & (EDGE_L | EDGE_R) != 0;
        let vertical = edges & (EDGE_T | EDGE_B) != 0;
        let content_w = if horizontal || !vertical {
            outer.0 - 14.0
        } else {
            (outer.1 - 35.0) * ratio
        };
        let content_w = content_w.clamp(lower_w, upper_w);
        size = (content_w + 14.0, content_w / ratio + 35.0);
        size
    }

    /// Move a supported window onto a native surface, retaining its floating geometry.
    pub(crate) fn detach_window(&mut self, w: Win) {
        if !w.can_detach() || self.is_detached(w) {
            return;
        }
        let r = self.float_rect(w);
        let size = if w == Win::ChannelRack {
            self.rack_area().1
        } else {
            (r.w, r.h)
        };
        if let Some(i) = w.slot() {
            self.wins[i].rect = r;
            self.wins[i].maxed = false;
            self.wins[i].mini = false;
        }
        self.detached.push((w, size));
    }

    /// Whether `w` is maximized and not collapsed (it fills the workspace). A detached window never is.
    pub fn is_max(&self, w: Win) -> bool {
        if self.dock_manages(w) {
            return self.dock_zoom == Some(w);
        }
        let ws = match w {
            Win::Hosted(row) => self
                .editor_host
                .inline(row)
                .map(|e| e.borrow().window().get()),
            _ => w.slot().map(|i| self.wins[i]),
        };
        !self.dock_manages(w)
            && ws.is_some_and(|s| s.maxed && !s.mini)
            && self.window_can_maximize(w)
            && !self.is_detached(w)
    }

    /// Whether `w` is shown in a native window of its own (Options ▸ Detached).
    pub fn is_detached(&self, w: Win) -> bool {
        self.detached.iter().any(|d| d.0 == w)
    }

    /// The size (logical px) of `w`'s own native window, when it is detached. The Channel rack's follows what it paints
    /// (its size and the graph editor hanging below it, `rack_area`); the Mixer's is the native window's.
    pub fn detached_size(&self, w: Win) -> Option<(f32, f32)> {
        let d = self.detached.iter().find(|d| d.0 == w)?;
        Some(if w == Win::ChannelRack {
            self.rack_area().1
        } else {
            d.1
        })
    }

    /// Smallest size (logical px) of `w`'s native window when detached.
    pub fn detached_min(&self, w: Win) -> (f32, f32) {
        match w {
            Win::ChannelRack => {
                let (_, (aw, ah)) = self.rack_area();
                (
                    views::rack::min_w(self) + (aw - self.wins[3].rect.w).max(0.0),
                    views::rack::MIN_H + (ah - self.wins[3].rect.h).max(0.0),
                )
            }
            w => w.min_size(),
        }
    }

    /// The Channel rack's place in what it paints (`views::rack::paint_area`, with the graph editor hanging below it):
    /// its offset in that area, and the area's size.
    pub fn rack_area(&self) -> ((f32, f32), (f32, f32)) {
        let (r, a) = (views::rack::rect(self), views::rack::paint_area(self));
        ((r.x - a.x, r.y - a.y), (a.w, a.h))
    }

    /// The workspace: right of the browser, below the toolbar.
    pub fn work_rect(&self) -> Rect {
        self.dock_workspace()
    }

    /// Keeps floating auxiliary windows and dialogs reachable inside the workspace whenever the main
    /// window is resized or moved across monitors with different resolutions/scales.
    pub(crate) fn adapt_layout_to_viewport(&mut self) {
        let work = self.work_rect();
        if work.w <= 1.0 || work.h <= 1.0 {
            return;
        }
        let clamp_pos = |pos: &mut (f32, f32)| {
            let max_x = (work.right() - 120.0).max(work.x);
            let max_y = (work.bottom() - TITLE_H).max(work.y);
            pos.0 = pos.0.clamp(work.x, max_x);
            pos.1 = pos.1.clamp(work.y, max_y);
        };
        for pos in [
            &mut self.plugin_pos,
            &mut self.perf.pos,
            &mut self.tapper.pos,
            &mut self.touch.pos,
            &mut self.strum.pos,
            &mut self.arp.pos,
            &mut self.events.pos,
        ] {
            clamp_pos(pos);
        }
        for pos in &mut self.piano_dlg.pos {
            clamp_pos(pos);
        }
    }

    /// The window's floating rect, kept at least its minimum size and at most the screen's, with its part in the
    /// workspace (`win_clamp::keep`).
    pub fn float_rect(&self, w: Win) -> Rect {
        if let (Some(_), Some((dw, dh))) = (w.slot(), self.detached_size(w)) {
            return Rect::new(0.0, 0.0, dw, dh);
        }
        let Some(ws) = self.window_state(w) else {
            return Rect::new(0.0, 0.0, 0.0, 0.0);
        };
        let r = ws.rect;
        if let Win::Hosted(row) = w
            && let (Some(editor), Some(ws)) = (self.editor_host.inline(row), self.window_state(w))
            && editor.borrow().resize_capabilities().is_none()
        {
            let (ew, eh) = editor.borrow().size();
            let width = ew as f32 + 14.0;
            let height = eh as f32 + 35.0;
            let (x, y) = crate::win_clamp::keep(ws.rect.x, ws.rect.y, width, self.work_rect());
            return Rect::new(x, y, width, height);
        }
        let (mw, mh) = self.window_min_size(w);
        let density = views::responsive_scale(self);
        let (sw, sh) = (self.screen.0.max(1.0), self.screen.1.max(1.0));
        let available_h = (sh - views::work_y(self)).max(1.0);
        let min_w = (mw * density).min(sw);
        let min_h = (mh * density).min(available_h);
        let max = self.window_max_size(w).unwrap_or((sw, available_h));
        let rw = r.w.min(sw).max(min_w).min(sw).min(max.0);
        let rh = r.h.min(available_h).max(min_h).min(available_h).min(max.1);
        let (x, y) = crate::win_clamp::keep(r.x, r.y, rw, self.work_rect());
        Rect::new(x, y, rw, rh)
    }

    /// Where window `w` paints and takes clicks: its rect plus, while it floats, the resize zones past its edges.
    pub fn win_area(&self, w: Win) -> Rect {
        let r = self.win_rect(w);
        if self.dock_manages(w) {
            return r;
        }
        if self.window_state(w).is_some_and(|s| !s.maxed && !s.mini) {
            r.outset(4.0)
        } else {
            r
        }
    }

    /// Where the window is painted: the workspace when maximized, a title bar when minimized.
    pub fn win_rect(&self, w: Win) -> Rect {
        if w == Win::Browser {
            return self.browser_rect();
        }
        if self.dock_manages(w) && !self.is_detached(w) {
            if let Some(rect) = self.dock_rect(w) {
                return rect;
            }
        }
        // Detached: its whole native window (`App::on_surface`).
        if let (Some(_), Some((dw, dh))) = (w.slot(), self.detached_size(w)) {
            return Rect::new(0.0, 0.0, dw, dh);
        }
        let Some(ws) = self.window_state(w) else {
            return Rect::new(0.0, 0.0, 0.0, 0.0);
        };
        let f = self.float_rect(w);
        if ws.mini {
            Rect::new(f.x, f.y, f.w, TITLE_H)
        } else if ws.maxed && self.window_can_maximize(w) {
            self.work_rect()
        } else {
            f
        }
    }
}
