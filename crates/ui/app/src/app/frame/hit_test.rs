// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

/// Scrollable view axes. Scroll values are in content pixels (see `App::scroll_get`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    PianoX,
    PianoY,
    /// The channel pitch lane's window (content = ±4800 cents).
    PitchY,
    PlaylistX,
    PlaylistY,
    MixerX,
    /// Vertical scroll bar for the active mixer track's effect slots panel.
    MixerSlots,
    RackX,
    RackY,
    /// Playlist picker list.
    PlPick,
    /// The settings window's page (spec: ui/settings.md).
    Settings,
    /// Settings ▸ Plugins: the plugin table (whole rows).
    PlugTable,
    /// A popup menu wider than the window, and its open submenu (whole columns; spec: ui/menus.md "Menus wider than
    /// the window").
    Popup,
    PopupSub,
    /// The plugin palette's list (spec: ui/plugin-menu.md §6.2).
    Palette,
    /// Global Command Palette results list (`Ctrl+Shift+P`).
    CommandPalette,
    /// Interactive plugin installer live log list.
    PluginInstallLogs,
    /// Interactive plugin installer candidate list.
    PluginInstallCandidates,
}

/// A scroll bar painted this frame.
#[derive(Debug, Clone, Copy)]
pub struct Bar {
    pub target: Scroll,
    pub track: Rect,
    pub vertical: bool,
    /// Largest scroll value (content pixels).
    pub max: f32,
    /// Visible extent along the axis (content pixels).
    pub view: f32,
    /// Thumb length in pixels.
    pub thumb: f32,
}

impl Bar {
    pub(in crate::app) fn len(&self) -> f32 {
        if self.vertical {
            self.track.h
        } else {
            self.track.w
        }
    }

    /// Content pixels per pixel of thumb travel.
    pub(in crate::app) fn ratio(&self) -> f32 {
        let travel = self.len() - self.thumb;
        if travel > 0.0 { self.max / travel } else { 0.0 }
    }

    /// Where the thumb starts along the track at scroll `pos`.
    pub(in crate::app) fn thumb_at(&self, pos: f32) -> f32 {
        if self.max > 0.0 {
            pos / self.max * (self.len() - self.thumb)
        } else {
            0.0
        }
    }

    /// The thumb end under `along` (pixels along the track) on a bar whose thumb ends zoom (spec: ui/scroll-bars.md
    /// §4): Some(true) = the right end. The grab zone reaches `BAR_EDGE_PX` outside the end and up to that far inside,
    /// leaving at least half a small thumb to scroll by.
    pub(in crate::app) fn edge_at(&self, pos: f32, along: f32) -> Option<bool> {
        if !matches!(self.target, Scroll::PlaylistX | Scroll::PianoX) {
            return None;
        }
        let (a, b) = (self.thumb_at(pos), self.thumb_at(pos) + self.thumb);
        let inner = BAR_EDGE_PX.min(self.thumb / 4.0);
        if (a - BAR_EDGE_PX..a + inner).contains(&along) {
            Some(false)
        } else if (b - inner..=b + BAR_EDGE_PX).contains(&along) {
            Some(true)
        } else {
            None
        }
    }
}

pub struct Hit {
    pub rect: Rect,
    pub action: Action,
    pub hint: Cow<'static, str>,
    /// The child window the control belongs to (clicking raises it).
    pub win: Option<Win>,
    /// A menu row the wheel steps to (`App::menu_wheel`): which menu it is in, 0 = not a menu row.
    pub menu: u8,
    /// A menu row in a column scrolled out of view (`Ui::hidden_menu_row`): the menu's scroll that shows it.
    pub reveal: Option<usize>,
}

/// A part of the frame that paints independently: skipped by a repaint whose damage misses where it drew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seg {
    Browser,
    Win(Win),
    Toolbar,
    /// The playlist's clip source list (inside `Win(Playlist)`: a scroll of the grid leaves it alone).
    PlPicker,
    /// The Playlist track headers, unaffected by horizontal time zoom.
    PlHeaderStrip,
    PlHeaders,
}

/// What each part registered and where it drew in the last paint, so a partial repaint can keep the hits of the parts
/// it skips (hits are rebuilt every paint; topmost last).
#[derive(Default)]
pub struct Keep {
    /// Last paint's hits / bars, from which skipped parts take theirs back.
    pub(in crate::app) prev: Vec<Hit>,
    pub(in crate::app) prev_bars: Vec<Bar>,
    pub(in crate::app) prev_live: Vec<(Live, Rect)>,
    pub(in crate::app) parts: Vec<Part>,
    pub(in crate::app) next: Vec<Part>,
    /// Horizontal zoom, vertical scroll, and row height at the last main-window paint.
    pub(in crate::app) playlist_view: Option<(f32, f32, f32)>,
    /// This paint covers the whole frame (drawn bounds are complete, nothing is skipped).
    pub(in crate::app) full: bool,
}

pub(in crate::app) struct Part {
    pub(in crate::app) seg: Seg,
    pub(in crate::app) hits: std::ops::Range<usize>,
    pub(in crate::app) bars: std::ops::Range<usize>,
    pub(in crate::app) live: std::ops::Range<usize>,
    /// Everything the part drew (logical px), or might draw.
    pub(in crate::app) area: Rect,
}

impl Ui<'_> {
    /// Paint a region with another palette while retaining its hit and animation state.
    pub fn with_palette(&mut self, t: &Palette, paint: impl FnOnce(&mut Ui)) {
        let mut ui = Ui {
            c: self.c,
            t,
            hits: self.hits,
            bars: self.bars,
            hover: self.hover,
            pressed: self.pressed,
            mouse: self.mouse,
            menu_at: self.menu_at,
            win: self.win,
            keep: self.keep,
            live: self.live,
            flat: self.flat,
            motion: self.motion,
            k: self.k,
        };
        paint(&mut ui);
    }
    // This code is a part of L e m o n S t u d i o.
    /// Paint one part of the frame, or, when it has painted before and `area` (where it paints now) and where it
    /// drew last time both miss the clip, keep last paint's hits for it instead.
    pub fn part(&mut self, seg: Seg, area: Rect, paint: impl FnOnce(&mut Self)) {
        let (h0, b0, l0) = (self.hits.len(), self.bars.len(), self.live.len());
        let old = self.keep.parts.iter().position(|p| p.seg == seg);
        let keep = !self.keep.full
            && old.is_some_and(|i| {
                let p = &self.keep.parts[i];
                p.hits.end <= self.keep.prev.len()
                    && p.bars.end <= self.keep.prev_bars.len()
                    && p.live.end <= self.keep.prev_live.len()
                    && !self.c.visible(p.area.union(&area))
            });
        let area = match old {
            Some(i) if keep => {
                let (hits, bars, live, area) = {
                    let p = &self.keep.parts[i];
                    (p.hits.clone(), p.bars.clone(), p.live.clone(), p.area)
                };
                let dummy = || Hit {
                    rect: Rect::default(),
                    action: Action::Swallow,
                    hint: Cow::Borrowed(""),
                    win: None,
                    menu: 0,
                    reveal: None,
                };
                let prev = &mut self.keep.prev;
                self.hits
                    .extend(hits.map(|k| std::mem::replace(&mut prev[k], dummy())));
                self.bars.extend_from_slice(&self.keep.prev_bars[bars]);
                self.live.extend_from_slice(&self.keep.prev_live[live]);
                area
            }
            _ => {
                // Parts may sit inside another part: that one learns what this one drew too.
                let before = self.c.begin_drawn();
                paint(self);
                let drawn = self.c.end_drawn(before).map_or(area, |d| d.union(&area));
                // A partial paint only saw part of what the view draws: keep last paint's extent as well.
                match old {
                    Some(i) if !self.keep.full => drawn.union(&self.keep.parts[i].area),
                    _ => drawn,
                }
            }
        };
        self.keep.next.push(Part {
            seg,
            hits: h0..self.hits.len(),
            bars: b0..self.bars.len(),
            live: l0..self.live.len(),
            area,
        });
    }

    /// Register a region whose look follows playback (repainted while playing, see `Live`).
    pub fn live(&mut self, kind: Live, r: Rect) {
        self.live.push((kind, r));
    }

    /// Paints `paint` at display scale `scale` instead of the frame's (popup menus, spec: ui/ui-scaling.md §1). It works
    /// in logical px of that scale: a frame position `x` is `x / k` there (`k`, handed to it, = `scale` / frame scale);
    /// what it registers (hits, bars, live regions) comes back in the frame's px.
    pub fn scaled(&mut self, scale: f32, paint: impl FnOnce(&mut Self, f32)) {
        let k = scale / self.c.scale;
        if !k.is_finite() || k <= 0.0 || (k - 1.0).abs() < 1e-4 {
            return paint(self, 1.0);
        }
        let (h0, b0, l0, mouse) = (
            self.hits.len(),
            self.bars.len(),
            self.live.len(),
            self.mouse,
        );
        self.mouse = (mouse.0 / k, mouse.1 / k);
        let old = self.c.rescale(scale);
        self.k = k;
        paint(self, k);
        self.k = 1.0;
        self.c.unscale(old);
        self.mouse = mouse;
        let up = |r: Rect| Rect::new(r.x * k, r.y * k, r.w * k, r.h * k);
        for h in &mut self.hits[h0..] {
            h.rect = up(h.rect);
        }
        for b in &mut self.bars[b0..] {
            (b.track, b.thumb) = (up(b.track), b.thumb * k);
        }
        for (_, r) in &mut self.live[l0..] {
            *r = up(*r);
        }
    }
}

/// What views paint with.
pub struct Ui<'a> {
    pub c: &'a mut Canvas,
    pub t: &'a Palette,
    pub(in crate::app) hits: &'a mut Vec<Hit>,
    pub bars: &'a mut Vec<Bar>,
    pub(in crate::app) hover: &'a Option<Action>,
    pub(in crate::app) pressed: &'a Option<Action>,
    pub mouse: (f32, f32),
    /// Origin of the open popup in window coordinates.
    pub(in crate::app) menu_at: Option<(f32, f32)>,
    /// The window being painted (tags hits).
    pub win: Option<Win>,
    pub(in crate::app) keep: &'a mut Keep,
    pub(in crate::app) live: &'a mut Vec<(Live, Rect)>,
    /// Square toolbar buttons are drawn flat (the Toolbars menu, spec: ui/toolbar-menu.md §3).
    pub flat: bool,
    pub motion: &'a std::cell::RefCell<crate::motion::Motion>,
    /// How many of the window's px one of the canvas's is now (`scaled`).
    pub k: f32,
}

impl Ui<'_> {
    /// Whether the popup belongs to this control, including dropdowns anchored just below it.
    pub fn menu_open_at(&self, r: Rect) -> bool {
        let Some((x, y)) = self.menu_at else {
            return false;
        };
        let (x, y) = (x / self.k, y / self.k);
        r.contains(x, y) || ((x - r.x).abs() <= 3.0 && y >= r.bottom() && y <= r.bottom() + 12.0)
    }

    /// Draw a menu indicator with the same linear quarter turn as a mixer slot.
    #[allow(clippy::too_many_arguments)]
    pub fn menu_arrow(
        &mut self,
        x: f32,
        y: f32,
        shape: ui::kit::MenuIndicator,
        area: Rect,
        hover: bool,
        open: bool,
        color: ui::Color,
    ) {
        let angle = self.menu_turn(x, y, area, hover, open);
        ui::kit::menu_indicator(self.c, x, y, shape, angle, color);
    }

    /// Draw the toolbar's original caret with the shared menu rotation.
    pub fn menu_caret(
        &mut self,
        icon: Rect,
        area: Rect,
        hover: bool,
        open: bool,
        color: ui::Color,
    ) {
        let angle = self.menu_turn(icon.cx(), icon.cy(), area, hover, open);
        ui::kit::menu_caret(self.c, icon, angle, color);
    }

    fn menu_turn(&self, x: f32, y: f32, area: Rect, hover: bool, open: bool) -> f32 {
        let key =
            crate::motion::key(("menu arrow", (x * self.k).to_bits(), (y * self.k).to_bits()));
        let damage = Rect::new(
            area.x * self.k,
            area.y * self.k,
            area.w * self.k,
            area.h * self.k,
        );
        let turn = self
            .motion
            .borrow_mut()
            .menu_arrow(key, hover, open, damage);
        turn * std::f32::consts::FRAC_PI_2
    }
    /// Whether `action` is held down by the left button with the cursor still over `rect`.
    pub fn down(&self, rect: Rect, action: &Action) -> bool {
        self.pressed.as_ref() == Some(action) && rect.contains(self.mouse.0, self.mouse.1)
    }

    /// Whether `action` is held down by the left button, wherever the cursor is (a drag that began on it).
    pub fn held(&self, action: &Action) -> bool {
        self.pressed.as_ref() == Some(action)
    }

    /// How far the hover look of what is `key`, drawn in `r`, has come, 0 to 1: it fades in over `times.0` s and out
    /// over `times.1` s (spec: ui/animations.md §4.6), at once at Off.
    pub fn hover_fade(&self, key: u64, on: bool, r: Rect, times: (f64, f64)) -> f32 {
        let k = self.k;
        self.motion.borrow_mut().hover_timed(
            key,
            on,
            Rect::new(r.x * k, r.y * k, r.w * k, r.h * k),
            times,
        )
    }

    /// As `hover_fade`, going at an even pace.
    pub fn hover_linear(&self, key: u64, on: bool, r: Rect, times: (f64, f64)) -> f32 {
        let k = self.k;
        self.motion.borrow_mut().hover_linear(
            key,
            on,
            Rect::new(r.x * k, r.y * k, r.w * k, r.h * k),
            times,
        )
    }

    /// A small button's ink: `off`, going to `on` while the mouse is over it and fading back as a hover helper does
    /// (spec: ui/animations.md §4.6). `r` is what it is known by and painted again in.
    pub fn hover_ink(&self, hov: bool, r: Rect, off: ui::Color, on: ui::Color) -> ui::Color {
        let key = crate::motion::key(("ink", r.x.to_bits(), r.y.to_bits()));
        off.mix(on, self.hover_fade(key, hov, r, crate::motion::SLOT_HOVER))
    }

    /// Whether the mouse is over `rect` and last frame's topmost hit there was registered by this window
    /// (for decorations without their own action, e.g. a knob drawn under its hit region).
    pub fn hovering(&self, rect: Rect) -> bool {
        self.hover.is_some() && rect.contains(self.mouse.0, self.mouse.1)
    }

    /// Hits registered so far this frame.
    pub fn hit_count(&self) -> usize {
        self.hits.len()
    }

    /// Restrict newly registered controls to the same viewport used for painting.
    pub fn clip_hits_since(&mut self, first: usize) {
        let clip = self.c.clip_rect();
        for hit in &mut self.hits[first..] {
            hit.rect = hit.rect.intersect(&clip);
        }
    }

    /// Where the hits and live regions stand now, for `forget`.
    pub fn mark(&self) -> (usize, usize) {
        (self.hits.len(), self.live.len())
    }

    /// Drops the hits and live regions registered since `mark`: a picture of controls that must not answer (the
    /// toolbar editor's panels and palette tiles, spec: ui/toolbar-menu.md §8).
    pub fn forget(&mut self, (hits, live): (usize, usize)) {
        self.hits.truncate(hits);
        self.live.truncate(live);
    }

    /// Register a hit region; returns whether it is hovered (topmost last frame).
    pub fn hit(&mut self, rect: Rect, action: Action, hint: impl Into<Cow<'static, str>>) -> bool {
        let hovered =
            self.hover.as_ref() == Some(&action) && rect.contains(self.mouse.0, self.mouse.1);
        self.hits.push(Hit {
            rect,
            action,
            hint: hint.into(),
            win: self.win,
            menu: 0,
            reveal: None,
        });
        hovered
    }

    /// `hit` for a control in a scrolled area `view` (a track header, a list item): only its part inside `view` takes
    /// the pointer, so a row scrolled part way out of view leaves what is drawn over its hidden part clickable.
    pub fn hit_in(
        &mut self,
        view: Rect,
        rect: Rect,
        action: Action,
        hint: impl Into<Cow<'static, str>>,
    ) -> bool {
        self.hit(rect.intersect(&view), action, hint)
    }

    /// Whether `ui.hit(rect, action, ..)` would say the mouse is over it (without registering it).
    pub fn hovers(&self, rect: Rect, action: &Action) -> bool {
        self.hover.as_ref() == Some(action) && rect.contains(self.mouse.0, self.mouse.1)
    }

    /// Runs `f` painting nothing and registering nothing: what it finds out is all that stays.
    pub fn dry(&mut self, f: impl FnOnce(&mut Self)) {
        let hits = self.hits.len();
        self.c.push_clip(Rect::default());
        f(self);
        self.c.pop_clip();
        self.hits.truncate(hits);
    }

    /// Marks the hit just registered as a row of menu `menu` (1 or more) that the wheel steps to.
    pub fn menu_row(&mut self, menu: u8) {
        if let Some(h) = self.hits.last_mut() {
            h.menu = menu;
        }
    }

    /// A row of menu `menu` in a column scrolled out of view, for the wheel to step to: the menu's scroll `reveal` shows
    /// it at `rect`. Its hit has no height, so the pointer never finds it.
    pub fn hidden_menu_row(&mut self, rect: Rect, action: Action, menu: u8, reveal: usize) {
        let rect = Rect::new(rect.x, rect.cy(), rect.w, 0.0);
        self.hits.push(Hit {
            rect,
            action,
            hint: Cow::Borrowed(""),
            win: self.win,
            menu,
            reveal: Some(reveal),
        });
    }

    /// A control that is drawn but does nothing yet: its hit only explains that (hint and click message), so it never
    /// lights up, toggles or acts. Draw the control greyed out: `kit::State::disabled`, `menu_pop_dim` text, or `veil`.
    pub fn off(&mut self, rect: Rect, name: &'static str) {
        self.hits.push(Hit {
            rect,
            action: Action::Placeholder(name),
            hint: Cow::Owned(off_text(name)),
            win: self.win,
            menu: 0,
            reveal: None,
        });
    }

    /// Greys out what was just drawn in `rect` (a disabled control without a disabled look of its own): a veil of the
    /// background colour `bg` under it.
    pub fn veil(&mut self, rect: Rect, bg: ui::Color) {
        self.c.fill_rect(rect, bg.with_alpha(OFF_VEIL));
    }
}

/// Grab zone at each end of a zooming scroll bar's thumb, in pixels (spec: ui/scroll-bars.md §4).
pub(in crate::app) const BAR_EDGE_PX: f32 = 4.0;

/// Hint over a zooming thumb end.
pub(in crate::app) const BAR_EDGE_HINT: &str = "Drag to zoom - the other end stays put";

/// Right-drag sideways on a vertical scroll bar: the rows grow by this factor per [`BAR_ROW_PX`] moved right
/// (the piano roll's Ctrl+middle-drag rate, spec: ui/scroll-bars.md).
pub(in crate::app) const BAR_ROW_STEP: f32 = 1.15;

pub(in crate::app) const BAR_ROW_PX: f32 = 12.0;

/// The window a scroll target scrolls (`None`: the settings window, repainted whole).
pub fn scroll_win(t: Scroll) -> Option<Win> {
    match t {
        Scroll::PianoX | Scroll::PianoY | Scroll::PitchY => Some(Win::PianoRoll),
        Scroll::PlaylistX | Scroll::PlaylistY | Scroll::PlPick => Some(Win::Playlist),
        Scroll::MixerX | Scroll::MixerSlots => Some(Win::Mixer),
        Scroll::RackX | Scroll::RackY => Some(Win::ChannelRack),
        Scroll::Palette => Some(Win::PluginPalette),
        Scroll::Settings
        | Scroll::PlugTable
        | Scroll::Popup
        | Scroll::PopupSub
        | Scroll::CommandPalette
        | Scroll::PluginInstallLogs
        | Scroll::PluginInstallCandidates => None,
    }
}

/// Actions whose hover state has no visual feedback (large background regions).
pub(in crate::app) fn hover_is_visible(a: &Action) -> bool {
    !matches!(
        a,
        Action::DragWindow
            | Action::PlaylistArea
            | Action::MixerArea
            | Action::Mix(
                crate::mixer::MHit::Strip(_)
                    | crate::mixer::MHit::Scale
                    | crate::mixer::MHit::SlotsArea
            )
            | Action::Swallow
            | Action::PianoGrid
            | Action::PianoNote(_)
            | Action::PianoKeys
            | Action::PianoVelocity
            | Action::PianoRuler
            | Action::PlRuler
            | Action::PlMarkers
            | Action::PlHeader(_)
            | Action::Scrollbar(_)
            | Action::RackGraphArea
            | Action::WinDrag(_)
            | Action::WinResize(..)
            | Action::Tapper(crate::tapper::TapAct::Pad)
    )
}

/// Pixels from a note's edge that grab the edge for resizing (spec: ui/piano-roll.md §8).
pub(in crate::app) fn resize_zone(note_w: f32) -> f32 {
    (note_w / 3.0).clamp(3.0, 11.0)
}

/// Which resize edge of note rect `nr` contains pointer `x` (right edge always; left edge when enabled and wide enough).
pub(in crate::app) fn note_resize_edge(s: &State, nr: Rect, x: f32) -> Option<piano::NoteEdge> {
    let z = resize_zone(nr.w);
    if x >= nr.right() - z {
        Some(piano::NoteEdge::Right)
    } else if s.piano.allow_left_resize && nr.w >= 10.0 && x <= nr.x + z {
        Some(piano::NoteEdge::Left)
    } else {
        None
    }
}
