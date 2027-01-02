// Copyright (C) 2026 Haze contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Workspace splits and tabs. Floating and native windows retain their own geometry.
//! Hidden tabs stay in the tree so reopening a panel restores its place.

use ui::Rect;

use crate::app::{State, Win};

pub const DIVIDER: f32 = 5.0;
pub const TAB_HEIGHT: f32 = 24.0;
const MAX_DEPTH: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Left,
    Right,
    Above,
    Below,
    Tab,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Tabs {
        panels: Vec<Win>,
        active: Win,
    },
    Split {
        axis: Axis,
        ratio: f32,
        first: Box<Node>,
        second: Box<Node>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dock {
    pub root: Option<Node>,
}

#[derive(Clone, Debug)]
pub struct Panel {
    pub win: Win,
    pub rect: Rect,
}

#[derive(Clone, Debug)]
pub struct TabBar {
    pub rect: Rect,
    pub panels: Vec<Win>,
    pub active: Win,
}

#[derive(Clone, Debug)]
pub struct Divider {
    pub rect: Rect,
    pub axis: Axis,
    pub path: Vec<bool>,
    pub parent: Rect,
}

#[derive(Default)]
pub struct Geometry {
    pub panels: Vec<Panel>,
    pub tabs: Vec<TabBar>,
    pub dividers: Vec<Divider>,
}

pub fn eligible(win: Win) -> bool {
    matches!(
        win,
        Win::Browser
            | Win::Playlist
            | Win::Mixer
            | Win::PianoRoll
            | Win::ChannelRack
            | Win::Hosted(_)
    )
}

pub(crate) fn key(win: Win) -> Option<&'static str> {
    match win {
        Win::Browser => Some("browser"),
        Win::Playlist => Some("playlist"),
        Win::Mixer => Some("mixer"),
        Win::PianoRoll => Some("piano"),
        Win::ChannelRack => Some("rack"),
        _ => None,
    }
}

pub(crate) fn from_key(key: &str) -> Option<Win> {
    [
        Win::Browser,
        Win::Playlist,
        Win::Mixer,
        Win::PianoRoll,
        Win::ChannelRack,
    ]
    .into_iter()
    .find(|&win| self::key(win) == Some(key))
}

impl Node {
    pub fn panel(win: Win) -> Self {
        Self::Tabs {
            panels: vec![win],
            active: win,
        }
    }

    pub fn contains(&self, win: Win) -> bool {
        match self {
            Self::Tabs { panels, .. } => panels.contains(&win),
            Self::Split { first, second, .. } => first.contains(win) || second.contains(win),
        }
    }

    fn remove(self, win: Win) -> Option<Self> {
        match self {
            Self::Tabs {
                mut panels,
                mut active,
            } => {
                panels.retain(|&panel| panel != win);
                if panels.is_empty() {
                    return None;
                }
                if !panels.contains(&active) {
                    active = panels[0];
                }
                Some(Self::Tabs { panels, active })
            }
            Self::Split {
                axis,
                ratio,
                first,
                second,
            } => match (first.remove(win), second.remove(win)) {
                (Some(first), Some(second)) => Some(Self::Split {
                    axis,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(node), None) | (None, Some(node)) => Some(node),
                (None, None) => None,
            },
        }
    }

    fn insert(&mut self, target: Win, win: Win, placement: Placement) -> bool {
        match self {
            Self::Tabs { panels, active } if panels.contains(&target) => {
                if placement == Placement::Tab {
                    panels.push(win);
                    *active = win;
                    return true;
                }
                let axis = match placement {
                    Placement::Left | Placement::Right => Axis::Horizontal,
                    Placement::Above | Placement::Below => Axis::Vertical,
                    Placement::Tab => unreachable!(),
                };
                let existing = Self::Tabs {
                    panels: panels.clone(),
                    active: *active,
                };
                let new = Self::panel(win);
                let (first, second) = if matches!(placement, Placement::Left | Placement::Above) {
                    (new, existing)
                } else {
                    (existing, new)
                };
                let ratio = match (axis, win, target, placement) {
                    (Axis::Horizontal, Win::Browser, _, Placement::Left) => 0.2,
                    (Axis::Horizontal, Win::Browser, _, Placement::Right) => 0.8,
                    (Axis::Horizontal, _, Win::Browser, Placement::Left) => 0.8,
                    (Axis::Horizontal, _, Win::Browser, Placement::Right) => 0.2,
                    _ => 0.5,
                };
                *self = Self::Split {
                    axis,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                };
                true
            }
            Self::Tabs { .. } => false,
            Self::Split { first, second, .. } => {
                first.insert(target, win, placement) || second.insert(target, win, placement)
            }
        }
    }

    fn activate(&mut self, win: Win) -> bool {
        match self {
            Self::Tabs { panels, active } if panels.contains(&win) => {
                *active = win;
                true
            }
            Self::Tabs { .. } => false,
            Self::Split { first, second, .. } => first.activate(win) || second.activate(win),
        }
    }

    fn visible_tabs(&self, state: &State) -> Vec<Win> {
        let Self::Tabs { panels, .. } = self else {
            return Vec::new();
        };
        panels
            .iter()
            .copied()
            .filter(|&win| state.dock_visible(win))
            .collect()
    }

    fn minimum(&self, state: &State) -> Option<(f32, f32)> {
        match self {
            Self::Tabs { .. } => {
                let panels = self.visible_tabs(state);
                if panels.is_empty() {
                    return None;
                }
                let (w, h) = panels.iter().fold((0.0_f32, 0.0_f32), |(w, h), &win| {
                    let (pw, ph) = match win {
                        Win::Browser => (180.0, 140.0),
                        Win::Playlist => (300.0, 140.0),
                        Win::Mixer => (330.0, crate::views::mixer::MIN_STRIP_H),
                        Win::PianoRoll => (300.0, 180.0),
                        Win::ChannelRack => (240.0, 140.0),
                        _ => state.window_min_size(win),
                    };
                    (w.max(pw), h.max(ph))
                });
                Some((w, h + if panels.len() > 1 { TAB_HEIGHT } else { 0.0 }))
            }
            Self::Split {
                axis,
                first,
                second,
                ..
            } => match (first.minimum(state), second.minimum(state)) {
                (Some(a), Some(b)) => Some(match axis {
                    Axis::Horizontal => (a.0 + DIVIDER + b.0, a.1.max(b.1)),
                    Axis::Vertical => (a.0.max(b.0), a.1 + DIVIDER + b.1),
                }),
                (a, b) => a.or(b),
            },
        }
    }

    fn browser_only(&self, state: &State) -> bool {
        matches!(self, Self::Tabs { .. }) && self.visible_tabs(state) == [Win::Browser]
    }

    fn geometry(&self, state: &State, rect: Rect, path: &mut Vec<bool>, out: &mut Geometry) {
        match self {
            Self::Tabs { active, .. } => {
                let panels = self.visible_tabs(state);
                let Some(&first) = panels.first() else { return };
                let active = if panels.contains(active) {
                    *active
                } else {
                    first
                };
                let mut content = rect;
                if panels.len() > 1 {
                    let bar = Rect::new(rect.x, rect.y, rect.w, TAB_HEIGHT.min(rect.h));
                    out.tabs.push(TabBar {
                        rect: bar,
                        panels,
                        active,
                    });
                    content.y += bar.h;
                    content.h = (content.h - bar.h).max(0.0);
                }
                out.panels.push(Panel {
                    win: active,
                    rect: content,
                });
            }
            Self::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let (a, b) = (first.minimum(state), second.minimum(state));
                let (Some(a), Some(b)) = (a, b) else {
                    if a.is_some() {
                        first.geometry(state, rect, path, out);
                    } else if b.is_some() {
                        second.geometry(state, rect, path, out);
                    }
                    return;
                };
                let browser = (first.browser_only(state), second.browser_only(state));
                let (one, two, divider) = split_rect(rect, *axis, *ratio, a, b, browser);
                out.dividers.push(Divider {
                    rect: divider,
                    axis: *axis,
                    path: path.clone(),
                    parent: rect,
                });
                path.push(false);
                first.geometry(state, one, path, out);
                path.pop();
                path.push(true);
                second.geometry(state, two, path, out);
                path.pop();
            }
        }
    }
}

/// Keep both children at their minimum when possible. On a smaller viewport, share the
/// available space proportionally without producing negative or overlapping rectangles.
fn split_rect(
    rect: Rect,
    axis: Axis,
    ratio: f32,
    a: (f32, f32),
    b: (f32, f32),
    browser: (bool, bool),
) -> (Rect, Rect, Rect) {
    let (length, min_a, min_b) = match axis {
        Axis::Horizontal => (rect.w, a.0, b.0),
        Axis::Vertical => (rect.h, a.1, b.1),
    };
    let gap = DIVIDER.min(length.max(0.0));
    let available = (length - gap).max(0.0);
    // On small screens both panels can shrink below their preferred minimum. Leave
    // some travel for the divider instead of pinning it to a single position.
    let minimum = min_a + min_b;
    let shrink = if minimum <= available {
        1.0
    } else {
        available * 0.75 / minimum.max(1.0)
    };
    let mut lower = min_a * shrink;
    let mut upper = available - min_b * shrink;
    if axis == Axis::Horizontal && browser.0 != browser.1 {
        let browser_limit = (available * 0.4).max(180.0);
        if browser.0 && browser_limit >= lower {
            upper = upper.min(browser_limit);
        } else if browser.1 && available - browser_limit <= upper {
            lower = lower.max(available - browser_limit);
        }
    }
    let first = (available * ratio).clamp(lower, upper.max(lower));
    match axis {
        Axis::Horizontal => (
            Rect::new(rect.x, rect.y, first, rect.h),
            Rect::new(rect.x + first + gap, rect.y, available - first, rect.h),
            Rect::new(rect.x + first, rect.y, gap, rect.h),
        ),
        Axis::Vertical => (
            Rect::new(rect.x, rect.y, rect.w, first),
            Rect::new(rect.x, rect.y + first + gap, rect.w, available - first),
            Rect::new(rect.x, rect.y + first, rect.w, gap),
        ),
    }
}

impl Dock {
    pub fn contains(&self, win: Win) -> bool {
        self.root.as_ref().is_some_and(|root| root.contains(win))
    }

    pub fn windows(&self) -> Vec<Win> {
        fn collect(node: &Node, windows: &mut Vec<Win>) {
            match node {
                Node::Tabs { panels, .. } => windows.extend(panels),
                Node::Split { first, second, .. } => {
                    collect(first, windows);
                    collect(second, windows);
                }
            }
        }
        let mut windows = Vec::new();
        if let Some(root) = &self.root {
            collect(root, &mut windows);
        }
        windows
    }

    pub fn remove(&mut self, win: Win) {
        self.root = self.root.take().and_then(|root| root.remove(win));
    }

    pub fn place(&mut self, win: Win, target: Win, placement: Placement) -> bool {
        if win == target || !eligible(win) || !self.contains(target) {
            return false;
        }
        let mut next = self.clone();
        next.remove(win);
        if next
            .root
            .as_mut()
            .is_some_and(|root| root.insert(target, win, placement))
        {
            *self = next;
            true
        } else {
            false
        }
    }

    pub fn activate(&mut self, win: Win) -> bool {
        self.root.as_mut().is_some_and(|root| root.activate(win))
    }

    pub fn resize(&mut self, path: &[bool], ratio: f32) {
        if !ratio.is_finite() {
            return;
        }
        let Some(mut node) = self.root.as_mut() else {
            return;
        };
        for &second in path {
            let Node::Split {
                first,
                second: other,
                ..
            } = node
            else {
                return;
            };
            node = if second { other } else { first };
        }
        if let Node::Split { ratio: current, .. } = node {
            *current = ratio.clamp(0.0, 1.0);
        }
    }

    pub fn geometry(&self, state: &State) -> Geometry {
        self.geometry_in(state, state.dock_workspace())
    }

    pub fn geometry_in(&self, state: &State, workspace: Rect) -> Geometry {
        let mut out = Geometry::default();
        if let Some(root) = &self.root {
            root.geometry(state, workspace, &mut Vec::new(), &mut out);
        }
        out
    }

    /// Store only stable workspace panels. Plugin instances are session-local and cannot be
    /// identified by their rack row after restart.
    pub fn encode(&self) -> String {
        self.encode_with(|win| key(win).map(str::to_owned))
    }

    /// A project-aware caller can additionally identify hosted editors by their owner IDs.
    pub fn encode_with(&self, key: impl Fn(Win) -> Option<String>) -> String {
        fn encode(node: &Node, key: &impl Fn(Win) -> Option<String>) -> Option<serde_json::Value> {
            match node {
                Node::Tabs { panels, active } => {
                    let keys: Vec<_> = panels.iter().filter_map(|&win| key(win)).collect();
                    if keys.is_empty() {
                        return None;
                    }
                    let active = key(*active)
                        .filter(|k| keys.contains(k))
                        .unwrap_or_else(|| keys[0].clone());
                    Some(serde_json::json!({"tabs": keys, "active": active}))
                }
                Node::Split {
                    axis,
                    ratio,
                    first,
                    second,
                } => match (encode(first, key), encode(second, key)) {
                    (Some(first), Some(second)) => Some(serde_json::json!({
                        "axis": if *axis == Axis::Horizontal { "h" } else { "v" },
                        "ratio": ratio, "first": first, "second": second
                    })),
                    (first, second) => first.or(second),
                },
            }
        }
        self.root
            .as_ref()
            .and_then(|root| encode(root, &key))
            .map_or_else(String::new, |v| v.to_string())
    }

    /// Reject malformed, duplicate, or excessively deep layouts as a whole.
    pub fn decode(text: &str) -> Option<Self> {
        Self::decode_with(text, from_key)
    }

    pub fn decode_with(text: &str, resolve: impl Fn(&str) -> Option<Win>) -> Option<Self> {
        fn decode_node(
            value: &serde_json::Value,
            depth: usize,
            seen: &mut Vec<Win>,
            resolve: &impl Fn(&str) -> Option<Win>,
        ) -> Option<Node> {
            if depth > MAX_DEPTH {
                return None;
            }
            if let Some(tabs) = value.get("tabs").and_then(|v| v.as_array()) {
                let mut panels = Vec::new();
                for tab in tabs {
                    let win = resolve(tab.as_str()?)?;
                    if seen.contains(&win) {
                        return None;
                    }
                    seen.push(win);
                    panels.push(win);
                }
                let active = resolve(value.get("active")?.as_str()?)?;
                if !panels.contains(&active) {
                    return None;
                }
                return Some(Node::Tabs { panels, active });
            }
            let axis = match value.get("axis")?.as_str()? {
                "h" => Axis::Horizontal,
                "v" => Axis::Vertical,
                _ => return None,
            };
            let ratio = value.get("ratio")?.as_f64()? as f32;
            if !ratio.is_finite() || !(0.0..=1.0).contains(&ratio) {
                return None;
            }
            Some(Node::Split {
                axis,
                ratio,
                first: Box::new(decode_node(value.get("first")?, depth + 1, seen, resolve)?),
                second: Box::new(decode_node(value.get("second")?, depth + 1, seen, resolve)?),
            })
        }
        if text.len() > 16_384 {
            return None;
        }
        let value = serde_json::from_str(text).ok()?;
        Some(Self {
            root: Some(decode_node(&value, 0, &mut Vec::new(), &resolve)?),
        })
    }
}

/// The middle of a panel stacks tabs; its edges split along the nearest axis.
pub fn placement_at(rect: Rect, x: f32, y: f32) -> Option<Placement> {
    if !rect.contains(x, y) || rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    let dx = (x - rect.x) / rect.w;
    let dy = (y - rect.y) / rect.h;
    let edges = [
        (dx, Placement::Left),
        (1.0 - dx, Placement::Right),
        (dy, Placement::Above),
        (1.0 - dy, Placement::Below),
    ];
    let (distance, edge) = edges.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(if distance < 0.25 {
        edge
    } else {
        Placement::Tab
    })
}

fn title(win: Win, state: &State) -> String {
    match win {
        Win::Browser => "Browser".into(),
        Win::Playlist => "Playlist".into(),
        Win::Mixer => "Mixer".into(),
        Win::PianoRoll => "Piano Roll".into(),
        Win::ChannelRack => "Channel rack".into(),
        Win::Hosted(row) => state
            .session
            .plugins
            .hosted
            .get(&row)
            .map_or_else(|| "Plugin".into(), |plugin| plugin.name.clone()),
        _ => "Panel".into(),
    }
}

pub fn paint_chrome(ui: &mut crate::app::Ui, state: &State) {
    if state.dock_zoom.is_some() {
        return;
    }
    use crate::app::Action;
    let geometry = state.dock.geometry(state);
    for divider in geometry.dividers {
        ui.c.fill_rect(divider.rect, ui.t.splitter);
        ui.hit(
            divider.rect,
            Action::DockDivider(divider.path),
            "Drag to resize panels",
        );
    }
    for bar in geometry.tabs {
        ui.c.fill_rect(bar.rect, ui.t.window_title);
        let width = (bar.rect.w / bar.panels.len() as f32).min(180.0);
        for (i, win) in bar.panels.into_iter().enumerate() {
            let rect = Rect::new(bar.rect.x + i as f32 * width, bar.rect.y, width, bar.rect.h);
            if win == bar.active {
                ui.c.fill_rect(rect, ui.t.window_body);
                ui.c.fill_rect(Rect::new(rect.x, rect.y, rect.w, 2.0), ui.t.accent);
            }
            ui.c.text_clip(
                ui::Font::new(14),
                rect.x + 7.0,
                rect.y + 3.0,
                (rect.w - 14.0).max(0.0),
                if win == bar.active {
                    ui.t.text
                } else {
                    ui.t.text_dim
                },
                &title(win, state),
            );
            ui.hit(rect, Action::DockTab(win), "Select or drag tab");
        }
    }
}

pub fn paint_preview(
    ui: &mut crate::app::Ui,
    state: &State,
    drag: Option<(Win, (f32, f32), Rect)>,
) {
    if let Some(rect) = preview_rect(state, drag, ui.mouse) {
        ui.c.fill_rect(rect, ui.t.accent.with_alpha(42));
        ui.c.stroke_rrect(rect, 0.0, 2.0, ui.t.accent.with_alpha(210));
    }
}

pub(crate) fn preview_rect(
    state: &State,
    drag: Option<(Win, (f32, f32), Rect)>,
    mouse: (f32, f32),
) -> Option<Rect> {
    let Some((win, start, original)) = drag else {
        return None;
    };
    let (x, y) = mouse;
    let (dx, dy) = (x - start.0, y - start.1);
    if dx.abs() + dy.abs() < 5.0 {
        return None;
    }
    let rect = state
        .dock_preview(win, x, y)
        .unwrap_or_else(|| Rect::new(original.x + dx, original.y + dy, original.w, original.h));
    let rect = rect.intersect(&Rect::new(
        0.0,
        crate::views::work_y(state),
        state.screen.0,
        (state.screen.1 - crate::views::work_y(state)).max(0.0),
    ));
    Some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Action, App};

    fn workspace() -> App {
        let mut app = App::new(None);
        app.state.screen = (1800.0, 1000.0);
        app.state.z = vec![Win::Playlist, Win::Mixer, Win::PianoRoll];
        app.state.show_browser = true;
        app.state.dock.root = Some(Node::panel(Win::Browser));
        assert!(
            app.state
                .dock
                .place(Win::Playlist, Win::Browser, Placement::Right)
        );
        assert!(
            app.state
                .dock
                .place(Win::Mixer, Win::Playlist, Placement::Below)
        );
        assert!(
            app.state
                .dock
                .place(Win::PianoRoll, Win::Mixer, Placement::Tab)
        );
        app
    }

    #[test]
    fn splits_cover_the_workspace_and_keep_active_tabs() {
        let app = workspace();
        let state = &app.state;
        let geometry = state.dock.geometry(state);
        assert_eq!(geometry.panels.len(), 3);
        assert_eq!(geometry.tabs.len(), 1);
        assert_eq!(geometry.tabs[0].active, Win::PianoRoll);
        assert_eq!(geometry.dividers.len(), 2);
        for (i, panel) in geometry.panels.iter().enumerate() {
            assert!(panel.rect.w > 0.0 && panel.rect.h > 0.0);
            for other in &geometry.panels[i + 1..] {
                let overlap = panel.rect.intersect(&other.rect);
                assert!(overlap.w <= 0.0 || overlap.h <= 0.0);
            }
        }
        assert_eq!(
            state.win_rect(Win::Playlist).right(),
            state.dock_workspace().right()
        );
    }

    #[test]
    fn hidden_tabs_restore_and_empty_splits_collapse() {
        let mut app = workspace();
        let state = &mut app.state;
        state.hide(Win::PianoRoll);
        assert!(
            state
                .dock
                .geometry(state)
                .panels
                .iter()
                .any(|p| p.win == Win::Mixer)
        );
        state.hide(Win::Mixer);
        assert_eq!(state.dock.geometry(state).dividers.len(), 1);
        state.raise(Win::PianoRoll);
        assert!(
            state
                .dock
                .geometry(state)
                .panels
                .iter()
                .any(|p| p.win == Win::PianoRoll)
        );
        assert!(state.dock_manages(Win::Mixer));
    }

    #[test]
    fn layout_round_trip_rejects_invalid_and_duplicate_panels() {
        let app = workspace();
        let text = app.state.dock.encode();
        assert_eq!(Dock::decode(&text), Some(app.state.dock.clone()));
        assert!(Dock::decode(r#"{"tabs":["browser","browser"],"active":"browser"}"#).is_none());
        assert!(Dock::decode(r#"{"tabs":["missing"],"active":"missing"}"#).is_none());
        assert!(Dock::decode(r#"{"axis":"h","ratio":2,"first":{},"second":{}}"#).is_none());
    }

    #[test]
    fn divider_and_tab_actions_use_the_visible_geometry() {
        let mut app = workspace();
        let geometry = app.state.dock.geometry(&app.state);
        let divider = &geometry.dividers[0];
        app.mouse_move(divider.rect.cx(), divider.rect.cy());
        app.act(Action::DockDivider(divider.path.clone()));
        assert!(matches!(
            app.drag,
            Some(crate::app::Drag::DockDivider { .. })
        ));
        app.mouse_move(
            divider.parent.x + divider.parent.w * 0.35,
            divider.parent.cy(),
        );
        app.mouse_up();
        let before = app.state.dock.geometry(&app.state).dividers[0].rect.x;
        assert!(before > divider.rect.x);
        app.act(Action::DockTab(Win::Mixer));
        assert!(
            app.state
                .dock
                .geometry(&app.state)
                .panels
                .iter()
                .any(|p| p.win == Win::Mixer)
        );
        app.key(
            &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
            false,
            false,
        );
        assert!(app.drag.is_none());
    }

    #[test]
    fn visible_dividers_resize_with_the_pointer() {
        let mut app = workspace();
        let mut canvas = ui::Canvas::new(1800, 1000, 1.0).unwrap();
        app.paint(&mut canvas, None);
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let divider = app
                .state
                .dock
                .geometry(&app.state)
                .dividers
                .into_iter()
                .find(|d| d.axis == axis)
                .expect("divider");
            app.mouse_move(divider.rect.cx(), divider.rect.cy());
            assert_eq!(
                app.top_hit(app.mouse.0, app.mouse.1).map(|h| &h.action),
                Some(&Action::DockDivider(divider.path.clone()))
            );
            assert_eq!(
                app.cursor(),
                match axis {
                    Axis::Horizontal => shell::cursor::Cursor::ResizeHorizontal,
                    Axis::Vertical => shell::cursor::Cursor::ResizeVertical,
                }
            );
            app.mouse_down();
            assert!(matches!(
                app.drag,
                Some(crate::app::Drag::DockDivider { .. })
            ));
            let (x, y) = match axis {
                Axis::Horizontal => (divider.rect.cx() - 100.0, divider.rect.cy()),
                Axis::Vertical => (divider.rect.cx(), divider.rect.cy() + 60.0),
            };
            app.mouse_move(x, y);
            app.mouse_up();
            let moved = app
                .state
                .dock
                .geometry(&app.state)
                .dividers
                .into_iter()
                .find(|d| d.path == divider.path)
                .unwrap();
            assert_ne!(moved.rect, divider.rect);
            app.paint(&mut canvas, None);
        }
    }

    #[test]
    fn divider_grab_margin_preserves_the_pointer_offset() {
        let mut app = workspace();
        let mut canvas = ui::Canvas::new(1800, 1000, 1.25).unwrap();
        app.paint(&mut canvas, None);
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let divider = app
                .state
                .dock
                .geometry(&app.state)
                .dividers
                .into_iter()
                .find(|divider| divider.axis == axis)
                .unwrap();
            let (x, y) = match axis {
                Axis::Horizontal => (divider.rect.x - 2.0, divider.rect.cy()),
                Axis::Vertical => (divider.rect.cx(), divider.rect.y - 2.0),
            };
            app.mouse_move(x, y);
            assert_eq!(
                app.top_hit(x, y).map(|hit| &hit.action),
                Some(&Action::DockDivider(divider.path.clone()))
            );
            app.mouse_down();
            let (next_x, next_y) = match axis {
                Axis::Horizontal => (x - 40.0, y),
                Axis::Vertical => (x, y + 40.0),
            };
            app.mouse_move(next_x, next_y);
            app.mouse_up();
            let moved = app
                .state
                .dock
                .geometry(&app.state)
                .dividers
                .into_iter()
                .find(|other| other.path == divider.path)
                .unwrap();
            let displacement = match axis {
                Axis::Horizontal => moved.rect.x - divider.rect.x,
                Axis::Vertical => moved.rect.y - divider.rect.y,
            };
            let expected = match axis {
                Axis::Horizontal => -40.0,
                Axis::Vertical => 40.0,
            };
            assert!((displacement - expected).abs() < 0.01);
            app.paint(&mut canvas, None);
        }
    }

    #[test]
    fn divider_reverses_immediately_at_a_panel_size_limit() {
        let mut app = workspace();
        let mut canvas = ui::Canvas::new(1800, 1000, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let divider = app
            .state
            .dock
            .geometry(&app.state)
            .dividers
            .into_iter()
            .find(|divider| divider.axis == Axis::Vertical)
            .unwrap();
        app.mouse_move(divider.rect.cx(), divider.rect.cy());
        app.mouse_down();
        assert!(matches!(
            app.drag,
            Some(crate::app::Drag::DockDivider { .. })
        ));
        let pointer_y = divider.parent.bottom() + 100.0;
        app.mouse_move(divider.rect.cx(), pointer_y);
        let at_limit = app.state.dock.geometry(&app.state).dividers[1].rect.y;
        app.mouse_move(divider.rect.cx(), pointer_y - 10.0);
        let reversed = app.state.dock.geometry(&app.state).dividers[1].rect.y;
        assert!((at_limit - reversed - 10.0).abs() < 0.01);
        app.mouse_up();
    }

    #[test]
    fn oversized_saved_browser_and_small_workspaces_remain_resizable() {
        let mut app = workspace();
        let saved = r#"{"axis":"h","ratio":0.99,"first":{"tabs":["browser"],"active":"browser"},"second":{"tabs":["playlist"],"active":"playlist"}}"#;
        app.state.dock = Dock::decode(saved).unwrap();
        app.state.z = vec![Win::Playlist];
        for size in [(1800.0, 1000.0), (500.0, 350.0)] {
            let mut canvas = ui::Canvas::new(size.0 as u32, size.1 as u32, 1.0).unwrap();
            app.paint(&mut canvas, None);
            let geometry = app.state.dock.geometry(&app.state);
            let browser = geometry
                .panels
                .iter()
                .find(|p| p.win == Win::Browser)
                .unwrap();
            assert!(browser.rect.w <= size.0 * 0.4 + DIVIDER);
            let divider = &geometry.dividers[0];
            let before = divider.rect.x;
            app.mouse_move(divider.rect.cx(), divider.rect.cy());
            app.mouse_down();
            assert!(
                matches!(app.drag, Some(crate::app::Drag::DockDivider { .. })),
                "size {size:?}, divider {:?}, hit {:?}",
                divider.rect,
                app.top_hit(divider.rect.cx(), divider.rect.cy())
                    .map(|h| &h.action)
            );
            app.mouse_move(before - 30.0, divider.rect.cy());
            app.mouse_up();
            let after = app.state.dock.geometry(&app.state).dividers[0].rect.x;
            assert!(after < before, "divider must move in a {size:?} workspace");
            let encoded = app.state.dock.encode();
            assert_eq!(Dock::decode(&encoded), Some(app.state.dock.clone()));
        }
    }

    #[test]
    fn dragging_a_panel_previews_docks_and_can_float_again() {
        let mut app = App::new(None);
        app.state.screen = (1800.0, 1000.0);
        app.state.z = vec![Win::Playlist];
        app.state.wins[0].maxed = true;
        app.state.show_browser = true;
        let browser = app.state.browser_rect();
        app.mouse_move(browser.x + 90.0, browser.y + 10.0);
        app.act(Action::WinDrag(Win::Browser));
        app.mouse_move(1770.0, 450.0);
        let preview = app.state.dock_preview(Win::Browser, 1770.0, 450.0);
        assert!(preview.is_some());
        app.mouse_up();
        assert!(app.state.dock_manages(Win::Browser));
        assert!(app.state.dock_manages(Win::Playlist));
        assert_eq!(app.state.browser_rect(), preview.unwrap());

        let original = app.state.browser_rect();
        app.mouse_move(original.x + 90.0, original.y + 10.0);
        app.act(Action::WinDrag(Win::Browser));
        app.mouse_move(100.0, 30.0);
        app.mouse_up();
        assert!(!app.state.dock_manages(Win::Browser));
        assert!(app.state.browser_float.is_some());
    }

    #[test]
    fn canceling_a_panel_drag_does_not_change_the_layout() {
        let mut app = workspace();
        let before = app.state.dock.clone();
        let browser = app.state.browser_rect();
        app.mouse_move(browser.x + 90.0, browser.y + 10.0);
        app.act(Action::WinDrag(Win::Browser));
        app.mouse_move(1000.0, 450.0);
        app.key(
            &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
            false,
            false,
        );
        app.mouse_up();
        assert_eq!(app.state.dock, before);
        assert!(app.drag.is_none());
    }

    #[test]
    fn docking_onto_browser_keeps_the_maximized_workspace_visible() {
        let mut app = App::new(None);
        app.state.screen = (1800.0, 1000.0);
        app.state.z = vec![Win::PianoRoll, Win::Playlist, Win::Mixer];
        app.state.wins[0].maxed = true;
        app.state.wins[1].maxed = false;
        app.state.wins[2].maxed = true;
        app.state.show_browser = true;
        let mixer = app.state.win_rect(Win::Mixer);
        app.mouse_move(mixer.x + 80.0, mixer.y + 10.0);
        app.act(Action::WinDrag(Win::Mixer));
        let browser = app.state.browser_rect();
        app.mouse_move(browser.cx(), browser.cy());
        app.mouse_up();
        assert!(app.state.dock_manages(Win::Browser));
        assert!(app.state.dock_manages(Win::Playlist));
        assert!(app.state.dock_manages(Win::Mixer));
        assert!(app.state.docked().is_none());
        let geometry = app.state.dock.geometry(&app.state);
        assert_eq!(geometry.panels.len(), 2);
        assert_eq!(geometry.tabs[0].panels, [Win::Browser, Win::Mixer]);
    }

    #[test]
    fn changing_projects_removes_session_local_editor_rows() {
        let mut app = workspace();
        assert!(
            app.state
                .dock
                .place(Win::Hosted(42), Win::Mixer, Placement::Tab)
        );
        app.forget_project_ui();
        assert!(!app.state.dock.contains(Win::Hosted(42)));
        assert!(app.state.dock.contains(Win::Mixer));
    }

    #[cfg(plugin_windows)]
    #[test]
    fn inline_plugin_tabs_keep_the_same_editor_instances() {
        let mut app = App::new(None);
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        let index = app
            .state
            .session
            .plugins
            .available
            .iter()
            .position(|plugin| plugin.desc.name == crate::plugins::HAZE_SAMPLER)
            .unwrap();
        for row in 0..2 {
            app.state.session.plugins.create(row, index).unwrap();
            app.state
                .editor_host
                .open_inline(&app.state.session.plugins, row)
                .unwrap();
            app.state.raise(Win::Hosted(row));
        }
        let first = app.state.editor_host.inline(0).unwrap();
        let second = app.state.editor_host.inline(1).unwrap();
        app.state.dock.root = Some(Node::panel(Win::Hosted(0)));
        assert!(
            app.state
                .dock
                .place(Win::Hosted(1), Win::Hosted(0), Placement::Tab)
        );
        assert!(app.state.dock.activate(Win::Hosted(0)));
        assert!(std::ptr::eq(
            first,
            app.state.editor_host.inline(0).unwrap()
        ));
        assert!(std::ptr::eq(
            second,
            app.state.editor_host.inline(1).unwrap()
        ));
        assert_eq!(
            app.state.dock.geometry(&app.state).tabs[0].active,
            Win::Hosted(0)
        );
    }

    #[cfg(plugin_windows)]
    #[test]
    fn project_editor_tabs_restore_by_owner_id() {
        let mut app = workspace();
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        let index = app
            .state
            .session
            .plugins
            .available
            .iter()
            .position(|plugin| plugin.desc.name == crate::plugins::HAZE_SAMPLER)
            .unwrap();
        app.state.session.plugins.create(0, index).unwrap();
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, 0)
            .unwrap();
        app.state.raise(Win::Hosted(0));
        assert!(
            app.state
                .dock
                .place(Win::Hosted(0), Win::Mixer, Placement::Tab)
        );
        app.state.session.path = Some(std::path::PathBuf::from("/tmp/dock-project-test.hz"));
        crate::layout::save(&app.state);
        let (saved, open) = crate::layout::project_dock(&app.state).unwrap();
        assert_eq!(saved, app.state.dock);
        assert_eq!(open, [0]);
        app.state.dock = Dock::default();
        app.state.hide(Win::Hosted(0));
        app.state
            .editor_host
            .close_if_open(&mut app.state.session.plugins, 0);
        app.restore_project_dock();
        assert_eq!(app.state.dock, saved);
        assert!(app.state.editor_host.inline(0).is_some());
        assert!(app.state.shown(Win::Hosted(0)));
        app.state.session.path = Some(std::path::PathBuf::from("/tmp/another-project.hz"));
        assert!(crate::layout::project_dock(&app.state).is_none());
    }

    #[test]
    fn placements_and_small_viewports_remain_bounded() {
        let mut app = workspace();
        let rect = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(placement_at(rect, 2.0, 50.0), Some(Placement::Left));
        assert_eq!(placement_at(rect, 50.0, 98.0), Some(Placement::Below));
        assert_eq!(placement_at(rect, 50.0, 50.0), Some(Placement::Tab));
        assert_eq!(placement_at(rect, 110.0, 50.0), None);
        app.state.screen = (320.0, 240.0);
        let workspace = app.state.dock_workspace();
        for panel in app.state.dock.geometry(&app.state).panels {
            assert!(panel.rect.w >= 0.0 && panel.rect.h >= 0.0);
            assert!(panel.rect.x >= workspace.x && panel.rect.right() <= workspace.right() + 0.01);
            assert!(
                panel.rect.y >= workspace.y && panel.rect.bottom() <= workspace.bottom() + 0.01
            );
        }
    }

    #[test]
    fn workspace_settings_restore_open_panels_and_reset() {
        let mut app = workspace();
        app.state.hide(Win::Mixer);
        crate::layout::save(&app.state);
        let mut restored = App::new(None);
        crate::layout::restore(&mut restored.state);
        assert_eq!(restored.state.dock, app.state.dock);
        assert!(!restored.state.shown(Win::Mixer));
        assert!(restored.state.shown(Win::PianoRoll));
        restored.arrange(crate::arrange::Layout::Realign);
        assert!(restored.state.dock.root.is_none());
    }
}
