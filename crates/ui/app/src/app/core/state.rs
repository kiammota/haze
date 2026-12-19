use crate::app::*;

impl State {
    // The session's views, for the interface's many readers (`crate::session::Session`).
    pub fn song_mode(&self) -> bool {
        self.session.song_mode()
    }

    pub fn set_song_mode(&mut self, on: bool) {
        self.session.set_song_mode(on);
    }

    pub fn pattern(&self) -> u16 {
        self.session.pattern()
    }

    pub fn set_pattern(&mut self, n: u16) {
        self.session.set_pattern(n);
    }

    pub fn tempo(&self) -> f64 {
        self.session.tempo()
    }

    pub fn set_tempo(&mut self, bpm: f64) {
        self.session.set_tempo(bpm);
    }
}

pub struct State {
    /// The open project and what goes with it (`crate::session`).
    pub session: crate::session::Session,
    /// The parameters tweaked last, newest first ("Most recent", "Second most recent": Tools and Add menus).
    pub tweaks: Vec<crate::params_ui::Tweak>,
    /// The plugin editor windows (`crate::editor_host`): the interface's, apart from the instances.
    pub editor_host: crate::editor_host::EditorHost,
    /// The rack's view an undo step puts back, by step (`crate::follow`).
    pub rack_views: std::collections::HashMap<u64, crate::follow::RackView>,
    /// The toolbar's scope / analyzer and peak bars (fed from the audio tap in `App::tick`).
    pub monitor: crate::monitor::Monitor,
    /// The plugin database: choices, last scan, the plugin menus' lists, the plugin manager's table (spec:
    /// ui/plugin-manager.md, ui/plugin-menu.md).
    pub plugdb: crate::plugin_db::Db,
    /// The toolbar's CPU panel (read in `App::tick`).
    pub cpu: crate::cpu::Cpu,
    /// The Plugin performance monitor's readings and options (read with the CPU panel while it is shown).
    pub perf: crate::perf::Perf,
    /// The Tempo tapper: where it is, the count of taps, the pad's flash.
    pub tapper: crate::tapper::TapperUi,
    /// The container's window: where it is, which container it shows, the levels its chain plays.
    pub container: crate::container::ContainerUi,
    /// The plugin palette: where it is, what it adds, its search (spec: ui/plugin-menu.md §6).
    pub palette: crate::plugin_palette::PaletteUi,
    pub touch: crate::touch::TouchUi,
    /// The event editor: the control it shows, its view, tool and selection.
    pub events: crate::events::EventsUi,
    /// Edit automation in a window: the second event editor, behind `events` (spec: ui/event-editor.md §3a).
    pub events_back: Option<crate::events::EventsUi>,
    /// The piano roll's Strum dialog: where it is, its settings and its preview session.
    pub strum: crate::strum::StrumUi,
    /// The piano roll's Note properties window (spec: ui/piano-note-properties.md).
    pub note_props: crate::note_props::NotePropsUi,
    /// The piano roll's Arpeggiate dialog: where it is, its settings and pattern, its preview session.
    pub arp: crate::arpeggiate::ArpUi,
    /// The piano roll's Flam, Flip and Scale levels dialogs: where each was, their settings, the preview session.
    pub piano_dlg: crate::piano_dlg::Ui,
    /// Mixer selection, slot requests, meters (spec: ui/mixer.md).
    pub mixer: crate::mixer::MixerUi,
    /// Open child windows, bottom to top.
    pub z: Vec<Win>,
    /// The empty workspace took the last click: no window has the focus (Ctrl+F12 closes them all,
    /// spec: ui/close-windows.md §2).
    pub no_focus: bool,
    pub show_browser: bool,
    /// The chord the keys held on the MIDI devices and the typing and touch keyboards make, if they make one
    /// (`App::typing_lit_changed`; shown by Show detected MIDI chords near the status bar).
    pub chord_held: Option<String>,
    /// Browser options > Auto-hide put the browser away (spec: ui/browser.md §4): it comes back at the window's left
    /// edge (`crate::browser::autohide_move`).
    pub browser_tucked: bool,
    pub rack_pos: (f32, f32),
    pub rack_size: (f32, f32),
    /// Horizontal step scroll of the rack, pixels.
    pub rack_scroll_x: f32,
    /// Channel rack selection, filters, view options, graph editor, loops (spec: ui/channel-rack.md §7-22).
    pub rack: crate::rack::RackUi,
    /// Rows show mini piano rolls instead of steps.
    pub rack_roll_view: bool,
    /// Channel shown in the plugin window, and where that window is.
    pub plugin_channel: usize,
    /// The plugin window was moved by hand: it reopens there instead of next to the rack (spec: ui/channel-rack.md
    /// "Left click").
    pub plugin_moved: bool,
    pub plugin_pos: (f32, f32),
    pub selected_channel: usize,
    pub selected_mixer: u16,
    pub menu_open: Option<usize>,
    /// The open dropdown's submenu, shown as `playlist.popup`: the flat index of its ▸ entry.
    pub menu_sub: Option<usize>,
    /// Piano roll event panel Control menu.
    pub lane_menu: bool,
    /// Settings window (OPTIONS > ... settings, F10 / F11).
    pub settings: views::settings::SettingsUi,
    /// The `.flstheme` that colours the Classic design, as its file holds it; `None`: none (the stock Dark look, or a
    /// Haze `theme.txt`). Theme ▸ Options rewrite it (spec: ui/settings-choices.md "Light mode and clip note
    /// colours").
    pub fl_text: Option<String>,
    /// The theme as it was chosen (a Themes tile, Load theme..., the one kept from the last session), before Theme ▸
    /// Adjustments changed it: their middle clicks restore its values and its tile stays framed (`None`: Default).
    pub theme_base: Option<String>,
    pub playlist_scroll: (f32, f32),
    /// Playlist horizontal zoom, pixels per bar.
    pub playlist_bar_w: f32,
    pub mixer_scroll: f32,
    pub rack_scroll: f32,
    /// Browser (spec: ui/browser.md): active tab, opened node keys, list scroll (px), selected row key,
    /// and the drag label with the mouse position while an item is dragged.
    pub browser_tab: usize,
    pub browser_open: std::collections::HashSet<String>,
    /// Folders dropped on the window: All-tab roots (spec: ui/browser.md §6).
    pub browser_folders: Vec<PathBuf>,
    /// Their Browser names (File ▸ Browser extra search folders, `crate::search_folders`): a root's label in place of
    /// the folder's name.
    pub browser_names: std::collections::BTreeMap<PathBuf, String>,
    /// Directory listings of dropped folders, until reread.
    pub browser_dirs: std::cell::RefCell<std::collections::HashMap<PathBuf, std::rc::Rc<Vec<views::browser::Entry>>>>,
    /// The mixer's routing cables, hung by the mixer view as it paints and swung on the tick.
    pub cables: std::cell::RefCell<crate::cable::Cables>,
    /// The interface's motions between frames (menus appearing, the drag tag, hover fades, flashes), moved as they
    /// are painted (`crate::motion`).
    pub motion: std::cell::RefCell<crate::motion::Motion>,
    pub browser_scroll: f32,
    pub browser_sel: Option<String>,
    /// The other selected rows, Shift's anchor, the last click (`crate::browser_pick`).
    pub browser_pick: crate::browser_pick::Pick,
    pub browser_drag: Option<(String, f32, f32)>,
    /// Search text and whether the search box has keyboard focus (spec: ui/browser.md §5).
    pub browser_search: String,
    pub browser_search_focus: bool,
    /// Caret position and optional selection anchor (in Unicode scalar values) in `browser_search`.
    pub browser_search_cursor: usize,
    pub browser_search_anchor: Option<usize>,
    /// Caret and selection anchor for Performance Monitor and Plugin Manager find boxes (`crate::line_edit`).
    pub perf_find_cursor: usize,
    pub perf_find_anchor: Option<usize>,
    pub plugdb_find_cursor: usize,
    pub plugdb_find_anchor: Option<usize>,
    /// Last painted search box geometry, horizontal scroll, and per-character x-offsets for hit-testing.
    pub browser_search_rect: std::cell::Cell<Option<ui::Rect>>,
    pub browser_search_scroll: std::cell::Cell<f32>,
    pub browser_search_xs: std::cell::RefCell<Vec<f32>>,
    /// Last click time and char offset in the search box for double-click word selection.
    pub browser_search_click: Option<(std::time::Instant, usize)>,
    /// Options-menu toggles that are on (`views::browser::OPT_*`).
    pub browser_opts: std::collections::HashSet<&'static str>,
    /// Navigation history of selected row keys and the position in it.
    pub browser_hist: Vec<String>,
    pub browser_hist_pos: usize,
    /// Width of the docked browser incl. its splitter, as dragged (`views::browser_w` keeps it in range), kept between
    /// runs, and the last press on the splitter, for its double click (spec: ui/browser.md §9).
    pub browser_w: f32,
    pub browser_split_click: Option<std::time::Instant>,
    /// The hovered row whose label is scrolling, as last painted (spec: ui/browser.md §9).
    pub browser_marquee: std::cell::RefCell<Option<views::browser::Marquee>>,
    /// The browser's sample preview while it sounds, for the waveform panel's cursor and button (spec: ui/browser.md
    /// §7b), and the panel's place as last painted.
    pub browser_play: Option<crate::browser::Play>,
    pub browser_fade: Option<crate::browser::Play>,
    pub browser_wave_rect: std::cell::Cell<Option<Rect>>,
    /// The WAV facts of the sample the waveform panel last showed (its path, read once).
    pub browser_facts: std::cell::RefCell<Option<(String, std::rc::Rc<crate::wav_facts::WavFacts>)>>,
    /// Cached sample length in seconds for the browser drag placement preview on the playlist.
    pub browser_drop_secs: std::cell::RefCell<Option<(String, f32)>>,
    /// Favorite files (spec: ui/browser.md §10) and the index of the browser's disk folders (§11).
    pub browser_favs: Vec<crate::browser::Fav>,
    pub browser_index: crate::browser_index::Index,
    /// "Copy value": a normalized value for "Paste value", one for every control and automation point, as in FL
    /// (spec: ui/playlist.md §8 "Point menu").
    pub value_clip: Option<f64>,
    /// Where the tempo box's tenths, hundredths and thousandths digits start (x), as last painted: a drag from a digit
    /// steps the tempo by that digit (views/toolbar.rs).
    pub tempo_digits: std::cell::Cell<[f32; 3]>,
    /// The time display's mode and middle unit (spec: ui/time-display.md): app-wide, for the session.
    pub clock: crate::clock::Clock,
    /// The Toolbars menu's switches (spec: ui/toolbar-menu.md §8): app-wide, for the session.
    pub toolbar: views::toolbar::Opts,
    /// The toolbar's layout, its editor and the user's presets (spec: ui/toolbar-menu.md §8).
    pub bar: crate::toolbar::Bar,
    pub message: Option<String>,
    pub toggles: Vec<&'static str>,
    /// Settings > MIDI's devices and status (`crate::midi_play`; spec: ui/midi-settings.md).
    pub midi: crate::midi_play::Page,
    /// The Remote control settings box, while open, and Multilink to controllers (`crate::remote`).
    pub link_box: Option<crate::remote::LinkBox>,
    pub multilink: crate::remote::Multi,
    /// An automation clip window's Target links list: Add on, the selected row (`crate::auto_targets`).
    pub auto_links: crate::auto_targets::Links,
    pub maximized: bool,
    pub piano: PianoState,
    pub playlist: crate::playlist::PlaylistState,
    /// The main toolbar's snap, which the editors' Main follows (spec: ui/global-snap.md).
    pub global_snap: crate::snap::Global,
    pub pat_ui: crate::patterns::PatternUi,
    /// Playlist, Mixer, Piano roll (see `Win::slot`).
    pub wins: [WinState; 3],
    /// Latest platform-neutral snapshot of the main native window.
    pub viewport: crate::viewport::WindowMetrics,
    /// Size of the canvas in logical pixels (updated on native resize and confirmed at each paint).
    pub screen: (f32, f32),
    /// The main window's monitor's own scale (device pixels per logical one, whatever Main GUI scaling says; set at
    /// every window event): General ▸ Display's PPI ruler follows it (`crate::ppi`).
    pub display_scale: f32,
    /// The UI's scale at the last paint (the canvas's device px per logical one, Main GUI scaling applied): the top
    /// band's own scale is reckoned against it (`views::band_k`).
    pub ui_scale: f32,
    /// Open message boxes and file dialogs, bottom to top (spec: ui/dialogs.md).
    pub dialogs: Vec<crate::dialog::Modal>,
    /// The working time's clock and the Song info box (Settings > Info, `project_info`).
    pub credits: crate::project_info::Credits,
    /// Windows shown in a native window of their own (Options ▸ Detached; spec: ui/mixer.md §6.2, ui/channel-rack.md
    /// §17; Haze's design), each with that window's size in logical px. Being in `z` still says whether one is
    /// shown; detached, it is drawn there at (0, 0) and the main window leaves it out (`App::on_surface`).
    pub detached: Vec<(Win, (f32, f32))>,
    /// The detached windows' native frames as the window system places them (outer x, y, inner w, h: points on macOS,
    /// pixels elsewhere), kept for opening them there again (`layout`).
    pub detached_frames: Vec<(Win, [i32; 4])>,
    /// The surface being painted or taking input: `None` the main window, else that detached window.
    pub surface: Option<Win>,
    /// The surface the last press came from: the popups and boxes it opens are drawn there (`App::on_surface`).
    pub overlay_on: Option<Win>,
    /// The surface a drag between windows is over (`App::cross_drag`): its ghost is drawn there and it drops there.
    pub drag_on: Option<Win>,
    /// Where a browser drag would drop now: a window and a part of it (window px), which glows (spec: ui/animations.md
    /// §4.6).
    pub drop_on: Option<(Win, Rect)>,
}

impl State {
    /// Tells the motions which menus are closed now (Motion::menus_closed): on every tick and before every paint, so
    /// what closed is known while the canvas still shows it.
    pub fn note_closed_menus(&mut self) {
        let popup = self.playlist.popup.as_ref();
        let closed = [
            popup.is_none(),
            popup.is_none_or(|p| p.sub.is_none()),
            self.menu_open.is_none(),
            !self.shown(Win::PluginPalette),
        ];
        self.motion.get_mut().menus_closed(closed);
    }

    /// The applied `.flstheme` (the stock Dark theme when there is none): its option `override_clips` ("Audio and
    /// automation clips use note colors"; spec: ui/settings-choices.md "Light mode and clip note colours").
    pub fn fl_theme(&self) -> theme::FlTheme {
        self.fl_text.as_deref().map_or_else(theme::FlTheme::dark, theme::FlTheme::parse)
    }

    pub fn shown(&self, w: Win) -> bool {
        self.z.contains(&w)
    }

    /// Whether `w` is maximized and not collapsed (it fills the workspace). A detached window never is.
    pub fn is_max(&self, w: Win) -> bool {
        w.slot().is_some_and(|i| self.wins[i].maxed && !self.wins[i].mini) && !self.is_detached(w)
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

    /// The maximized window in front (the one filling the workspace), if any.
    pub fn docked(&self) -> Option<Win> {
        self.z.iter().rev().copied().find(|&w| self.is_max(w))
    }

    /// Whether the browser panel is on screen: switched on, and not put away by Auto-hide.
    pub fn browser_shown(&self) -> bool {
        self.show_browser && !self.browser_tucked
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
        let Some(i) = w.slot() else { return Rect::new(0.0, 0.0, 0.0, 0.0) };
        let r = self.wins[i].rect;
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
        match w.slot() {
            Some(i) if !self.wins[i].maxed && !self.wins[i].mini => r.outset(4.0),
            _ => r,
        }
    }

    /// Where the window is painted: the workspace when maximized, a title bar when minimized.
    pub fn win_rect(&self, w: Win) -> Rect {
        // Detached: its whole native window (`App::on_surface`).
        if let (Some(_), Some((dw, dh))) = (w.slot(), self.detached_size(w)) {
            return Rect::new(0.0, 0.0, dw, dh);
        }
        let Some(i) = w.slot() else { return Rect::new(0.0, 0.0, 0.0, 0.0) };
        let f = self.float_rect(w);
        let ws = self.wins[i];
        if ws.mini {
            Rect::new(f.x, f.y, f.w, TITLE_H)
        } else if ws.maxed {
            self.work_rect()
        } else {
            f
        }
    }

    /// Show `w` and bring it to the front.
    pub fn raise(&mut self, w: Win) {
        self.z.retain(|&o| o != w);
        self.z.push(w);
        self.no_focus = false;
    }

    pub fn hide(&mut self, w: Win) {
        self.z.retain(|&o| o != w);
    }

    /// Whether `w` is in front of everything that could cover it: the top window for floating
    /// windows, the top maximized window for maximized ones (floating windows never cover them fully).
    pub fn in_front(&self, w: Win) -> bool {
        if self.is_max(w) { self.docked() == Some(w) } else { self.z.last() == Some(&w) }
    }
}
