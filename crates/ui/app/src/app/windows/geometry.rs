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
