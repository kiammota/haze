use crate::app::*;

/// Child windows. Playlist, Mixer and Piano roll float by default and can be moved, resized,
/// minimized (title bar only) and maximized (filling the workspace); the Channel rack and the
/// channel plugin window float. All share one stacking order (`State::z`).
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
        self.slot().is_some() || self == Self::ChannelRack
    }

    /// Index into `State::wins` for the windows with a stored rect, move and resize.
    pub fn slot(self) -> Option<usize> {
        match self {
            Win::Playlist => Some(0),
            Win::Mixer => Some(1),
            Win::PianoRoll => Some(2),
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

/// Where a Playlist / Mixer / Piano roll window sits when floating, and its title-bar states.
#[derive(Clone, Copy)]
pub struct WinState {
    pub rect: Rect,
    /// Fills the workspace.
    pub maxed: bool,
    /// Collapsed to its title bar.
    pub mini: bool,
}

/// Toolbar utility buttons whose left and right clicks differ (spec: ui/toolbar-buttons.md §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Util {
    Undo,
    Help,
    Save,
    /// The audio editor button: Tesla on the master track; `NewAudioEditor` is its right click.
    AudioEditor,
    NewAudioEditor,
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
        &mut s.rack_pos,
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
            Win::Hosted(row) => self.editor_host.inline(row).map(|e| e.borrow().window().get()),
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

    /// Move a supported window onto a native surface, retaining its floating geometry.
    pub(crate) fn detach_window(&mut self, w: Win) {
        if !w.can_detach() || self.is_detached(w) {
            return;
        }
        let r = self.float_rect(w);
        let size = if w == Win::ChannelRack { self.rack_area().1 } else { (r.w, r.h) };
        if let Some(i) = w.slot() {
            self.wins[i].rect = r;
            self.wins[i].maxed = false;
            self.wins[i].mini = false;
        }
        self.detached.push((w, size));
    }

    /// Whether `w` is maximized and not collapsed (it fills the workspace). A detached window never is.
    pub fn is_max(&self, w: Win) -> bool {
        let ws = match w {
            Win::Hosted(row) => self.editor_host.inline(row).map(|e| e.borrow().window().get()),
            _ => w.slot().map(|i| self.wins[i]),
        };
        ws.is_some_and(|s| s.maxed && !s.mini) && !self.is_detached(w)
    }

    /// Whether `w` is shown in a native window of its own (Options ▸ Detached).
    pub fn is_detached(&self, w: Win) -> bool {
        self.detached.iter().any(|d| d.0 == w)
    }

    /// The size (logical px) of `w`'s own native window, when it is detached. The Channel rack's follows what it paints
    /// (its size and the graph editor hanging below it, `rack_area`); the Mixer's is the native window's.
    pub fn detached_size(&self, w: Win) -> Option<(f32, f32)> {
        let d = self.detached.iter().find(|d| d.0 == w)?;
        Some(if w == Win::ChannelRack { self.rack_area().1 } else { d.1 })
    }

    /// Smallest size (logical px) of `w`'s native window when detached.
    pub fn detached_min(&self, w: Win) -> (f32, f32) {
        match w {
            Win::ChannelRack => {
                let (_, (aw, ah)) = self.rack_area();
                (
                    views::rack::min_w(self) + (aw - self.rack_size.0).max(0.0),
                    views::rack::MIN_H + (ah - self.rack_size.1).max(0.0),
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
        let left = if self.browser_shown() { views::browser_w(self) } else { 0.0 };
        let top = views::work_y(self);
        Rect::new(left, top, (self.screen.0 - left).max(0.0), (self.screen.1 - top).max(0.0))
    }

    /// The window's floating rect, kept at least its minimum size and at most the screen's, with its part in the
    /// workspace (`win_clamp::keep`).
    pub fn float_rect(&self, w: Win) -> Rect {
        if let (Some(_), Some((dw, dh))) = (w.slot(), self.detached_size(w)) {
            return Rect::new(0.0, 0.0, dw, dh);
        }
        let Some(ws) = self.window_state(w) else { return Rect::new(0.0, 0.0, 0.0, 0.0) };
        let r = ws.rect;
        let (mw, mh) = w.min_size();
        let density = views::responsive_scale(self);
        let (sw, sh) = (self.screen.0.max(1.0), self.screen.1.max(1.0));
        let available_h = (sh - views::work_y(self)).max(1.0);
        let min_w = (mw * density).min(sw);
        let min_h = (mh * density).min(available_h);
        let rw = r.w.min(sw).max(min_w).min(sw);
        let rh = r.h.min(available_h).max(min_h).min(available_h);
        let (x, y) = crate::win_clamp::keep(r.x, r.y, rw, self.work_rect());
        Rect::new(x, y, rw, rh)
    }

    /// Where window `w` paints and takes clicks: its rect plus, while it floats, the resize zones past its edges.
    pub fn win_area(&self, w: Win) -> Rect {
        let r = self.win_rect(w);
        if self.window_state(w).is_some_and(|s| !s.maxed && !s.mini) { r.outset(4.0) } else { r }
    }

    /// Where the window is painted: the workspace when maximized, a title bar when minimized.
    pub fn win_rect(&self, w: Win) -> Rect {
        // Detached: its whole native window (`App::on_surface`).
        if let (Some(_), Some((dw, dh))) = (w.slot(), self.detached_size(w)) {
            return Rect::new(0.0, 0.0, dw, dh);
        }
        let Some(ws) = self.window_state(w) else { return Rect::new(0.0, 0.0, 0.0, 0.0) };
        let f = self.float_rect(w);
        if ws.mini {
            Rect::new(f.x, f.y, f.w, TITLE_H)
        } else if ws.maxed {
            self.work_rect()
        } else {
            f
        }
    }

}
