// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

pub struct App {
    pub state: State,
    pub theme: Theme,
    pub(in crate::app) opening: Option<ProjectOpening>,
    pub(in crate::app) recovery: crate::app::services::recovery::RecoveryUi,
    pub(in crate::app) plugin_reloads: Vec<crate::app::services::PluginReload>,
    pub(in crate::app) project_save: Option<ProjectSave>,
    pub(in crate::app) project_save_pending: Option<(PathBuf, u64, crate::project_io::SaveMode)>,
    pub(in crate::app) project_save_revision: u64,
    pub(in crate::app) project_save_observed_dirty: bool,
    pub(in crate::app) project_save_status: ProjectSaveStatus,
    pub(in crate::app) project_save_status_until: Option<std::time::Instant>,
    pub(in crate::app) project_save_next: Option<crate::dialog::Next>,
    /// Set after the graphics restart confirmation; the shell exits and launches a new process.
    pub restart_requested: bool,
    #[cfg(all(target_os = "linux", not(any(test, feature = "test-util"))))]
    pub(crate) pending_native_dialog: Option<crate::dialog::PendingNativeDialog>,
    /// The dropout log's watch (`crate::dropout_log`), and whether the transport played at the last tick: a start is
    /// logged.
    #[cfg(target_os = "linux")]
    pub(in crate::app) audio_watch: crate::dropout_log::Watch,
    #[cfg(target_os = "linux")]
    pub(in crate::app) audio_playing: bool,
    pub hits: Vec<Hit>,
    pub(in crate::app) keep: Keep,
    /// Live regions from the last paint.
    pub(in crate::app) live: Vec<(Live, Rect)>,
    /// Playback state the frame shows (see `Shown`).
    pub(in crate::app) shown: Shown,
    /// Rects of last frame's overlays (menus, popups...): docked plugin windows are clipped under them.
    pub(in crate::app) overlays: Vec<Rect>,
    /// Each detached window's own hits, mouse and hover while another surface is active (`on_surface`).
    pub(in crate::app) screens: Vec<(Win, Screen)>,
    /// What the shell is to do with a detached window's native frame: its title bar dragged, its buttons pressed.
    pub native: Vec<(Win, Native)>,
    /// Where the canvas sits in the main window's client area (physical px; the restored window's border).
    pub canvas_off: (i32, i32),
    /// The open popup belongs to this row's detached plugin window: it is shown lifted above that window.
    #[cfg_attr(not(plugin_windows), allow(dead_code))]
    pub(in crate::app) popup_lift: Option<usize>,
    /// The open popup is a menu a hosted plugin asked for (`hosted` key, menu id): closed without a pick, the plugin is
    /// told (`plugin_popup`).
    pub plugin_menu: Option<(usize, u64)>,
    pub bars: Vec<Bar>,
    pub hover: Option<Action>,
    /// Action under the cursor while the left button is held (pressed look of buttons).
    pub pressed: Option<Action>,
    /// A button pressed and not released yet (`acts_on_release`).
    pub(in crate::app) armed: Option<Action>,
    /// Where that press was: its window comes to the front at the release, as the button acts (`mouse_down`).
    pub(in crate::app) raise_at: Option<(f32, f32)>,
    /// A toolbar button right-pressed and not released yet: (its hit, what the release over it runs).
    pub(in crate::app) armed_right: Option<(Action, Action)>,
    pub(in crate::app) hover_rect: Option<Rect>,
    pub(in crate::app) damage: Damage,
    /// Typing keyboard (spec: ui/typing-keyboard.md): keys held now as (physical key, rack row,
    /// note key), the octave shift, and whether the transport has the project for live notes.
    pub typing_held: Vec<(KeyCode, usize, u16)>,
    /// Keys held across a transport transition, ignored until physically released.
    pub(in crate::app) typing_blocked: Vec<KeyCode>,
    /// Keys held now that launched Performance mode slots (spec: ui/performance-mode.md §3), as (physical key, note).
    pub(crate) perf_typed: Vec<(KeyCode, u8)>,
    pub typing_octave: i32,

    /// The piano-roll key held with the mouse, sounding as a live note until released: (rack row, key, velocity).
    pub(crate) mouse_note: Option<(usize, u16, u8)>,
    /// The notes the Playback tool's line holds sounding: (rack row, key, velocity).
    pub(in crate::app) scrub_notes: Vec<(usize, u16, u8)>,
    /// When the mixer's cables were last stepped (`None` while they are still).
    pub(in crate::app) cables_at: Option<std::time::Instant>,
    /// Velocity of the next key the mouse sounds (a keyboard click sets it from the click's x; back to the default
    /// after use).
    pub(in crate::app) key_velocity: u8,
    pub remote: crate::remote::Remote,
    /// Step edit's chord being collected from the typing keyboard and MIDI notes (`crate::step_edit`).
    pub step_chord: crate::step_edit::Chord,
    /// Last title-bar press (window, time, position), for double-click maximize / restore.
    pub title_click: Option<(Win, std::time::Instant, (f32, f32))>,
    /// Last channel-rack press (action, time), for double clicks on slots and mixer boxes (§8, §12).
    pub(in crate::app) rack_click: Option<(Action, std::time::Instant)>,
    /// When the wheel last turned (`wheel_pause`).
    pub(in crate::app) wheel_at: Option<std::time::Instant>,
    /// Last press on the CPU panel, for its double click (the Plugin performance monitor).
    pub(in crate::app) cpu_click: Option<std::time::Instant>,
    pub hint: Cow<'static, str>,
    pub mouse: (f32, f32),
    pub drag: Option<Drag>,
    /// A held click that has not moved yet (Click-and-hold & special gesture functions, `crate::hold`).
    pub hold: Option<crate::hold::Hold>,
    /// Views easing to where the wheel sent them (General ▸ Display ▸ Smoothing, `crate::smooth`).
    pub smooth: crate::smooth::Eases,
    /// Where the shell should move the cursor to (a wheel step in a menu, `menu_wheel`).
    pub warp: Option<(f32, f32)>,
    /// TOOLS > Retro audio capture: the last minutes the device played (spec: ui/audio-logger.md).
    pub audio_log: crate::audio_log::Log,
    /// Checking for, downloading and installing a newer build (`crate::update`).
    pub updates: crate::update::Updates,
    /// Wheel movement in an open menu short of a whole notch (trackpads).
    pub(in crate::app) menu_notch: f32,
    /// Alt+wheel movement over the playlist short of a whole notch (`App::wheel_act`).
    pub(in crate::app) row_notch: f32,
    /// Wheel movement over a control that steps once a notch, short of a whole notch, and the control (`App::notches`).
    pub(in crate::app) step_notch: (Option<Action>, f32),
    /// A Shift+press grabbed piano-roll notes: the drag's first move picks up copies of them (`App::pick_up_notes`).
    pub(in crate::app) shift_clone: bool,
    /// Audio ▸ Auto close: whether the output is closed while another program is in front (`crate::auto_close`).
    pub auto_close: crate::auto_close::AutoClose,
    pub want_minimize: bool,
    pub want_maximize: bool,
    pub want_close: bool,
    /// The window may close now (unsaved changes were answered): the shell ends the program.
    pub want_exit: bool,
    /// macOS: the answer to a Quit, for AppKit (`macos::answer_quit`).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub quit_answer: Option<bool>,
    /// Linux: while a dialog is open, detached plugin windows are not kept above the main window (they would cover it).
    #[cfg(all(plugin_windows, target_os = "linux"))]
    pub(in crate::app) unpinned: Option<crate::plugin_window::Unpinned>,
    pub want_drag_window: bool,
    /// Show the horizontal-resize cursor (hovering or dragging a note end).
    pub resize_cursor: bool,
    /// Modifier keys held (set by the shell).
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// The right button is held (`App::tool_wheel`).
    pub right_down: bool,
    /// The piano roll's last right press on a ghost note: its channel's rack row, and when (`App::ghost_double`).
    pub(in crate::app) ghost_right: Option<(usize, std::time::Instant)>,
    /// The right Shift key is held (the playlist's quick slice, ui/playlist.md §3).
    pub rshift: bool,
    /// The key now passed to [`App::key`] is an auto-repeat of a held key (spec: ui/piano-keys.md §4 rule 1).
    pub repeat: bool,
    /// The physical key behind the key now passed to [`App::key`], when known: shortcuts named by a digit key (Shift+4,
    /// Shift+5) go by the key, not by the character the layout gives it with Shift.
    pub code: Option<crate::keys::KeyCode>,
    /// Playlist regions from the last paint (grid, ruler, marker lane).
    pub(in crate::app) pl_grid: Option<Rect>,
    /// Playlist scrolls since the last paint: how far the content moved (logical px, right and down), see
    /// `playlist_scrolled`.
    pub(in crate::app) scrolled: Option<(f64, f64)>,
    /// Canvas areas the next paint moves before it paints: from `take_damage`.
    pub(in crate::app) shifts: Vec<Moved>,
    /// Areas the last paint moved: the shell moves its window buffer the same way (`take_moved`).
    pub(in crate::app) moved: Vec<Moved>,
    /// The canvas scale at the last paint.
    pub(in crate::app) px_scale: f32,
    /// What covered the playlist at the last paint (`playlist_covers`).
    pub(in crate::app) pl_covers: Vec<Cover>,
    /// Bounds and stacking order last painted on the main surface.
    pub(in crate::app) layout_painted: Vec<(crate::app::frame::layout_damage::Part, Rect)>,
    pub(in crate::app) debug_damage_cleanup: Vec<Rect>,
    /// Piano roll regions from the last paint (window, grid, velocity panel).
    pub(in crate::app) piano_win: Option<Rect>,
    pub piano_grid: Option<Rect>,
    pub(in crate::app) piano_panel: Option<Rect>,
    /// The running plugin scan, and the scan asked for while it runs (spec: ui/plugin-manager.md §4).
    pub sweep: Option<crate::plugin_scan::Sweep>,
    pub scan_queued: Option<crate::plugin_db::Mode>,
    /// Active background plugin installer worker (inspecting archive or installing/verifying).
    pub plugin_install_worker: Option<crate::plugin_install_ui::PluginInstallWorker>,
    /// When the Lemon Trio instances were last looked at for a sample they loaded (`follow_osc3_samples`).
    pub osc3_look: Option<std::time::Instant>,
    /// The running export opens the file manager on its first file when done (Open the folder when done).
    pub(in crate::app) export_reveal: bool,
    /// The running export is PATTERNS > Quick render as audio clip / Render and replace's (spec: ui/pattern-render.md):
    /// what to do with its file.
    pub pattern_render: Option<crate::pattern_render::Pending>,
    /// The playlist's Consolidate or Export all playlist tracks, running as an export (`playlist::Render`).
    pub playlist_render: Option<crate::playlist::Render>,
    /// `device::opens` when the hosted plugins last followed the output device's rate (`follow_device`).
    pub(in crate::app) device_opens: u64,
    /// Background validation of files received from the operating system or hosted-plugin windows.
    pub(in crate::app) drop_imports: crate::file_drop::Imports,
    /// OS file currently hovering over the window; retained until cancellation or release.
    pub(in crate::app) external_file_hover: Option<PathBuf>,
    /// Invalidates preview decodes when a drag changes path or leaves the window.
    pub(in crate::app) external_preview_generation: u64,
    /// Decoded duration and peaks for the active external audio drag.
    pub(crate) external_preview_data: Option<crate::file_drop::PreviewData>,
    /// Snapped Playlist destination painted as a non-committing audio-clip ghost.
    pub(crate) external_drop_preview: Option<crate::file_drop::Preview>,
    /// Last edge-scroll update during a Channel Rack drag.
    pub(in crate::app) rack_drag_scroll_at: Option<std::time::Instant>,
    /// Last edge-scroll update during a Playlist drag or transfer.
    pub(in crate::app) playlist_drag_scroll_at: Option<std::time::Instant>,
    /// Smoothed pointer velocity `(vx, vy)` in logical px/s during an active Playlist drag.
    pub(in crate::app) drag_pointer_vel: (f32, f32),
    /// Previous pointer sample `(x, y, time)` used to compute real pointer velocity.
    pub(in crate::app) drag_pointer_at: Option<(f32, f32, std::time::Instant)>,
    /// Incremented whenever the active project is replaced; stale imports must never land in a different project.
    pub(in crate::app) drop_generation: u64,
    /// Finished audio drops wait here while a modal dialog has the project interaction locked.
    pub(in crate::app) deferred_drop_results: Vec<crate::file_drop::Completed>,
    /// True when the Master monitor updated since the last frame was taken (`monitor_dirty`).
    pub(in crate::app) monitor_dirty: bool,
}
