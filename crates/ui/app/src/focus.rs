// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Centralized keyboard focus hierarchy, input routing, IME integration, and MIDI note guard.
//!
//! Input dispatch follows a strict 5-tier hierarchy:
//! 1. Modal dialogs & active blocking overlays (`ModalOrCapture`)
//! 2. Focused text inputs & active menus/popups (`TextInput` / `MenuOrPopup`)
//! 3. Focused hosted plugin editor (`HostedKeyboard`)
//! 4. Owning window context (`Events`, `ChannelRack`, `Mixer`, `Playlist`, `PianoRoll`, `Browser`)
//! 5. Explicitly permitted global shortcuts & musical typing keyboard (`Workspace`)

use crate::app::{Action, App, Win};
use crate::keys::{Key, NamedKey};

/// Every text input surface in Haze that owns keyboard focus and IME input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFocus {
    Info,
    SearchFolderCell,
    ThemeName,
    CommandPalette,
    PluginPalette,
    PluginManagerFind,
    SettingsFind,
    PerfFind,
    PatternName,
    PlaylistEdit,
    BrowserSearch,
    MixerSearch,
    HostedPlugin,
}

/// Top-level window owner used when no modal or text field captures input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwningWindow {
    Detached(Win),
    Settings,
    Events,
    ChannelRack,
    Mixer,
    Playlist,
    PianoRoll,
    Workspace,
}

/// A canvas window under the pointer. Settings and the browser are painted
/// outside the child-window stacking order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PointerFocus {
    Window(Win),
    Settings,
    PatternName,
    Workspace,
}

impl App {
    pub(crate) fn pointer_keyboard_target(&self) -> Option<PointerFocus> {
        self.state
            .pointer_focus
            .filter(|_| self.state.keyboard_follows_pointer)
    }
    /// Resolve the visible window at the pointer without changing its stacking order.
    pub(crate) fn pointer_target(&self, x: f32, y: f32) -> PointerFocus {
        let s = &self.state;
        if self.modal_open()
            || crate::typein_ui::is_open(s)
            || s.cmd_palette.open
            || s.plugin_install.as_ref().is_some_and(|p| p.open)
        {
            return PointerFocus::Workspace;
        }
        if let Some(win) = s.surface {
            return PointerFocus::Window(win);
        }
        if s.pat_ui.name_box.is_some()
            && self
                .top_hit(x, y)
                .is_some_and(|hit| matches!(hit.action, Action::Pat(_)))
        {
            return PointerFocus::PatternName;
        }
        if s.settings.open && crate::views::settings::rect(s).contains(x, y) {
            return PointerFocus::Settings;
        }
        if let Some(win) = self.top_hit(x, y).and_then(|hit| hit.win) {
            return PointerFocus::Window(win);
        }
        if self.browser_at(x, y) {
            return PointerFocus::Window(Win::Browser);
        }
        PointerFocus::Workspace
    }

    /// The window receiving editing shortcuts. Before the pointer enters a
    /// canvas, keyboard-opened windows retain the existing focus behavior.
    pub(crate) fn keyboard_window(&self) -> Option<Win> {
        match self.pointer_keyboard_target() {
            Some(PointerFocus::Window(win)) => Some(win),
            Some(PointerFocus::Settings | PointerFocus::PatternName | PointerFocus::Workspace) => {
                None
            }
            None => self.state.surface.or_else(|| self.state.z.last().copied()),
        }
    }

    pub(crate) fn settings_has_keyboard(&self) -> bool {
        match self.pointer_keyboard_target() {
            Some(target) => self.state.settings.open && target == PointerFocus::Settings,
            None => self.state.settings.open,
        }
    }

    pub(crate) fn plugin_palette_has_keyboard(&self) -> bool {
        if self.pointer_keyboard_target().is_some() {
            self.keyboard_window() == Some(Win::PluginPalette)
                && self.state.shown(Win::PluginPalette)
                && self.state.menu_open.is_none()
                && self.state.playlist.popup.is_none()
        } else {
            crate::plugin_palette::has_keys(&self.state)
        }
    }

    /// Route shell events to the canvas under the pointer, even if the OS
    /// delivered the key to another Haze window.
    pub fn keyboard_surface(&self, fallback: Option<Win>) -> Option<Win> {
        if self.modal_open()
            || crate::typein_ui::is_open(&self.state)
            || self.state.cmd_palette.open
        {
            return fallback;
        }
        match self.pointer_keyboard_target() {
            Some(PointerFocus::Window(win)) => self.state.is_detached(win).then_some(win),
            Some(PointerFocus::Settings | PointerFocus::PatternName | PointerFocus::Workspace) => {
                None
            }
            None => fallback,
        }
    }

    /// Finish inline edits when the pointer enters another window. Modal
    /// dialogs and menus keep their normal capture until dismissed.
    pub(crate) fn follow_pointer_focus(&mut self, x: f32, y: f32) {
        // Inline edits retain keyboard capture until a key or an explicit click ends them.
        if self.state.playlist.edit.is_some() {
            return;
        }
        let target = self.pointer_target(x, y);
        self.set_pointer_focus(target);
    }

    pub(crate) fn set_pointer_focus(&mut self, target: PointerFocus) {
        // The value box shares storage with playlist text edits, but captures
        // input until accepted or cancelled regardless of the pointer position.
        let text = if crate::typein_ui::is_open(&self.state) {
            None
        } else {
            active_text_focus(self)
        };
        let belongs = match text {
            Some(TextFocus::BrowserSearch) => target == PointerFocus::Window(Win::Browser),
            Some(TextFocus::MixerSearch) => true,
            // Search owns text input until an explicit click or dismissal, even if the pointer moves away.
            Some(TextFocus::PluginManagerFind | TextFocus::SettingsFind) => true,
            Some(TextFocus::Info | TextFocus::SearchFolderCell | TextFocus::ThemeName) => {
                target == PointerFocus::Settings
            }
            Some(TextFocus::PerfFind) => target == PointerFocus::Window(Win::Perf),
            Some(TextFocus::PlaylistEdit) => target == PointerFocus::Window(Win::Playlist),
            Some(TextFocus::PatternName) => target == PointerFocus::PatternName,
            Some(TextFocus::HostedPlugin) => self
                .keyboard_window()
                .is_some_and(|w| target == PointerFocus::Window(w)),
            // These are transient overlays with their own dismissal controls.
            _ => true,
        };
        if !belongs {
            match text {
                Some(TextFocus::PlaylistEdit) => crate::playlist::commit_edit(&mut self.state),
                Some(TextFocus::PatternName) => {
                    crate::patterns::accept(&mut self.state);
                    if self.state.pat_ui.name_box.is_some() {
                        // An invalid colour is cancelled before accepting the name.
                        crate::patterns::key(
                            &mut self.state,
                            &Key::Named(NamedKey::Escape),
                            false,
                            false,
                            false,
                        );
                        crate::patterns::accept(&mut self.state);
                    }
                }
                Some(TextFocus::HostedPlugin) => {
                    self.release_hosted_keyboard();
                }
                Some(TextFocus::ThemeName) => self.name_close(),
                _ => blur_inline_text_inputs_except(self, None),
            }
            self.invalidate();
        }
        if self.state.pointer_focus != Some(target)
            || !self.state.keyboard_follows_pointer
            || !belongs
        {
            let previous = self.state.pointer_focus;
            self.state.pointer_focus = Some(target);
            self.state.keyboard_follows_pointer = true;
            self.damage_pointer_borders(previous, Some(target));
        }
    }

    /// Remove the outline when the pointer leaves a canvas surface.
    pub fn pointer_left_surface(&mut self, surface: Option<Win>) {
        let previous = self.state.pointer_focus;
        let on_surface = match previous {
            Some(PointerFocus::Window(win)) => {
                if matches!(win, Win::Hosted(row) if self.state.editor_host.inline(row).is_none()) {
                    false
                } else {
                    self.state.is_detached(win).then_some(win) == surface
                }
            }
            Some(PointerFocus::Settings | PointerFocus::PatternName | PointerFocus::Workspace) => {
                surface.is_none()
            }
            None => false,
        };
        if on_surface {
            self.state.pointer_focus = None;
            self.state.keyboard_follows_pointer = false;
            self.damage_pointer_borders(previous, None);
        }
    }

    fn damage_pointer_borders(
        &mut self,
        previous: Option<PointerFocus>,
        next: Option<PointerFocus>,
    ) {
        if previous == next {
            return;
        }
        for target in [previous, next].into_iter().flatten() {
            match target {
                PointerFocus::Window(win) if win != Win::Browser => self.damage_win(win),
                PointerFocus::Settings => {
                    self.damage_rect(crate::views::settings::rect(&self.state).outset(5.0))
                }
                _ => {}
            }
        }
    }
}

/// Canonical focus layer determining how keyboard, IME, and typing-MIDI events route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusLayer {
    ModalOrCapture,
    TextInput(TextFocus),
    MenuOrPopup,
    HostedKeyboard(usize),
    OwningWindow(OwningWindow),
}

/// Returns whether a blocking modal dialog or modal capture box currently owns input (Tier 1).
pub fn has_modal_or_capture(app: &App) -> bool {
    app.modal_open()
        || crate::remote_ui::is_open(&app.state)
        || app.state.rack.fill.is_some()
        || app.state.pat_ui.confirm
        || app.hold.is_some()
}

/// Returns the active text input component that owns character, arrow, editing, and IME events (Tier 2).
pub fn active_text_focus(app: &App) -> Option<TextFocus> {
    let s = &app.state;
    if app.modal_open() || crate::remote_ui::is_open(s) || s.rack.fill.is_some() || s.pat_ui.confirm
    {
        return None;
    }
    if s.playlist.edit.is_some() {
        return Some(TextFocus::PlaylistEdit);
    }
    if s.cmd_palette.open {
        return Some(TextFocus::CommandPalette);
    }
    if app.plugin_palette_has_keyboard() {
        return Some(TextFocus::PluginPalette);
    }
    // Open dropdown menus / context popups take Esc/Arrows/Enter ahead of background inline fields.
    if s.menu_open.is_some()
        || s.playlist.popup.is_some()
        || s.lane_menu
        || s.settings.picker.is_some()
    {
        return None;
    }
    if app.info_editing() {
        return Some(TextFocus::Info);
    }
    if app.folder_cell_editing() {
        return Some(TextFocus::SearchFolderCell);
    }
    if app.name_editing() {
        return Some(TextFocus::ThemeName);
    }
    if s.settings.open && s.settings.tab == crate::views::settings::PLUGINS && s.plugdb.finding {
        return Some(TextFocus::PluginManagerFind);
    }
    if s.settings.open && (s.settings.finding || s.settings.motion_edit.is_some()) {
        return Some(TextFocus::SettingsFind);
    }
    if s.perf.finding {
        return Some(TextFocus::PerfFind);
    }
    if s.pat_ui.name_box.is_some() {
        return Some(TextFocus::PatternName);
    }
    if app.focused_hosted_text() {
        return Some(TextFocus::HostedPlugin);
    }
    if s.browser_search_focus {
        return Some(TextFocus::BrowserSearch);
    }
    if s.mixer.finding {
        return Some(TextFocus::MixerSearch);
    }
    None
}

/// Computes the active [`FocusLayer`] across the full application state.
pub fn focus_layer(app: &App) -> FocusLayer {
    if has_modal_or_capture(app) || crate::typein_ui::is_open(&app.state) {
        return FocusLayer::ModalOrCapture;
    }
    if let Some(tf) = active_text_focus(app) {
        return FocusLayer::TextInput(tf);
    }
    let s = &app.state;
    if s.menu_open.is_some()
        || s.playlist.popup.is_some()
        || s.lane_menu
        || s.settings.picker.is_some()
    {
        return FocusLayer::MenuOrPopup;
    }
    if let Some(row) = app.focused_hosted_keyboard() {
        return FocusLayer::HostedKeyboard(row);
    }
    if let Some(win) = app.keyboard_surface(s.surface) {
        return FocusLayer::OwningWindow(OwningWindow::Detached(win));
    }
    if app.settings_has_keyboard() {
        return FocusLayer::OwningWindow(OwningWindow::Settings);
    }
    let owner = match app.keyboard_window() {
        Some(Win::Events) => OwningWindow::Events,
        Some(Win::ChannelRack) => OwningWindow::ChannelRack,
        Some(Win::Mixer) => OwningWindow::Mixer,
        _ if app.pl_focus() => OwningWindow::Playlist,
        _ if app.piano_keys() => OwningWindow::PianoRoll,
        _ => OwningWindow::Workspace,
    };
    FocusLayer::OwningWindow(owner)
}

/// Returns whether the typing-to-piano MIDI keyboard may consume physical note keys right now.
/// Blocked whenever any modal, menu, popup, text field, Settings overlay, or browser type-to-filter owns focus.
pub fn allows_typing_midi(app: &App) -> bool {
    let s = &app.state;
    app.typing_on()
        && !has_modal_or_capture(app)
        && !crate::typein_ui::is_open(s)
        && active_text_focus(app).is_none()
        && !app.settings_has_keyboard()
        && !app.browser_takes_typing()
        && s.menu_open.is_none()
        && s.playlist.popup.is_none()
        && !s.lane_menu
}

/// Returns whether OS IME composition should be enabled for the current focus state.
pub fn allows_ime(app: &App) -> bool {
    active_text_focus(app).is_some() || app.modal_open()
}

/// Clears inline search/text focus boxes except the widget clicked by `action`, keeping single focus ownership.
pub fn blur_inline_text_inputs_except(app: &mut App, action: Option<&Action>) {
    use crate::views::settings::{Plug, SAct};
    if app
        .state
        .settings
        .info_edit
        .as_ref()
        .is_some_and(|e| action != Some(&Action::Settings(SAct::Info(e.field))))
    {
        crate::project_info_ui::accept_info(&mut app.state);
    }
    if app
        .state
        .settings
        .folder_edit
        .as_ref()
        .is_some_and(|e| action != Some(&Action::Settings(SAct::FolderCell(e.row, e.col))))
    {
        crate::search_folders::commit(&mut app.state);
    }
    if action != Some(&Action::BrowserSearch) {
        app.state.browser_search_focus = false;
        app.state.browser_search_anchor = None;
    }
    if !matches!(action, Some(Action::MixerSearch | Action::MixerSearchClear)) {
        app.state.mixer.finding = false;
    }
    if action != Some(&Action::Perf(crate::perf::PerfAct::Find)) {
        app.state.perf.finding = false;
    }
    if action != Some(&Action::Settings(SAct::Find)) {
        app.state.settings.finding = false;
    }
    if !matches!(action, Some(Action::Settings(SAct::MotionEdit(_))))
        && app.state.settings.motion_edit.is_some()
    {
        app.commit_motion_edit();
    }
    if action != Some(&Action::Settings(SAct::Plug(Plug::Find))) {
        app.state.plugdb.finding = false;
    }
    if !matches!(action, Some(Action::CmdPalette(_))) && app.state.cmd_palette.open {
        // Palette handles its own backdrop/close actions explicitly; leaving click handling intact.
    }
}

/// Returns true when a held key repeat is valid for the active [`TextFocus`].
pub fn text_repeat_allowed(app: &App, key: &Key, ctrl: bool, alt: bool) -> bool {
    let Some(tf) = active_text_focus(app) else {
        return false;
    };
    if matches!(
        tf,
        TextFocus::Info
            | TextFocus::SearchFolderCell
            | TextFocus::ThemeName
            | TextFocus::HostedPlugin
    ) {
        return true;
    }
    match key {
        Key::Named(
            NamedKey::Backspace
            | NamedKey::Delete
            | NamedKey::ArrowLeft
            | NamedKey::ArrowRight
            | NamedKey::ArrowUp
            | NamedKey::ArrowDown
            | NamedKey::Home
            | NamedKey::End
            | NamedKey::PageUp
            | NamedKey::PageDown,
        ) => !alt || matches!(tf, TextFocus::BrowserSearch | TextFocus::MixerSearch),
        Key::Named(NamedKey::Space) => !ctrl && !alt,
        Key::Character(c) => (!ctrl || alt) && !c.chars().any(char::is_control),
        _ => false,
    }
}

/// Dispatches a keyboard event strictly to the active [`TextFocus`].
/// When focused, consumes characters, Space, Arrows, Backspace, Delete, and editing shortcuts
/// so nothing leaks to Playlist, Piano Roll, Channel Rack, Mixer, or global transport.
pub fn dispatch_active_text_key(
    app: &mut App,
    key: &Key,
    ctrl: bool,
    alt: bool,
    shift: bool,
) -> bool {
    let Some(tf) = active_text_focus(app) else {
        return false;
    };
    match tf {
        TextFocus::Info => app.info_key(key, ctrl, alt),
        TextFocus::SearchFolderCell => app.folder_cell_key(key, ctrl, alt),
        TextFocus::ThemeName => app.name_key(key, ctrl, alt),
        TextFocus::PlaylistEdit => crate::playlist::edit_key(app, key, ctrl, alt),
        TextFocus::CommandPalette => app.command_palette_key(key, ctrl, alt, shift),
        TextFocus::PluginPalette => {
            if matches!(key, Key::Named(NamedKey::F8))
                && crate::shortcuts::f8(shift, ctrl, alt).is_some()
            {
                return false;
            }
            let _ = app.palette_key(key, ctrl, alt);
            true
        }
        TextFocus::PluginManagerFind => {
            let _ = app.plugin_find_key(key, ctrl, alt, shift);
            true
        }
        TextFocus::SettingsFind => {
            let _ = app.settings_find_key(key, ctrl, alt, shift);
            true
        }
        TextFocus::PerfFind => {
            let _ = app.perf_key(key, ctrl, alt, shift);
            true
        }
        TextFocus::PatternName => {
            if crate::patterns::key(&mut app.state, key, ctrl, alt, shift) {
                app.rack_pending();
            }
            true
        }
        TextFocus::HostedPlugin => {
            if matches!(key, Key::Named(NamedKey::Escape)) && !ctrl && !alt {
                return app.release_hosted_keyboard();
            }
            app.hosted_key(key, ctrl, alt)
        }
        TextFocus::BrowserSearch => {
            let _ = app.browser_key(key, ctrl, alt);
            true
        }
        TextFocus::MixerSearch => {
            crate::mixer::find_key(app, key, ctrl, alt, shift);
            true
        }
    }
}

/// Inserts OS IME committed text into whichever [`TextFocus`] is currently active.
pub fn commit_ime_text(app: &mut App, text: &str) -> bool {
    if text.is_empty() || text.chars().all(char::is_control) {
        return false;
    }
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    if clean.is_empty() {
        return false;
    }
    let Some(tf) = active_text_focus(app) else {
        return false;
    };
    let s = &mut app.state;
    match tf {
        TextFocus::CommandPalette => {
            let p = &mut s.cmd_palette;
            crate::line_edit::insert_text(&mut p.query, &mut p.cursor, &mut p.anchor, &clean);
            p.selected = 0;
            p.top = 0;
        }
        TextFocus::PluginPalette => {
            let p = &mut s.palette;
            crate::line_edit::insert_text(
                &mut p.query,
                &mut p.query_cursor,
                &mut p.query_anchor,
                &clean,
            );
            s.palette.sel = 0;
            s.palette.scroll = 0.0;
        }
        TextFocus::SettingsFind => {
            let st = &mut s.settings;
            if let Some((idx, ref mut text, ref mut cur, ref mut anc)) = st.motion_edit {
                crate::line_edit::insert_text(text, cur, anc, &clean);
                if let Some(v) = crate::motion::parse_tuning_input(text) {
                    crate::motion::tuning_set(idx, v);
                }
            } else {
                crate::line_edit::insert_text(
                    &mut st.find,
                    &mut st.find_cursor,
                    &mut st.find_anchor,
                    &clean,
                );
                st.scroll = 0.0;
            }
        }
        TextFocus::PluginManagerFind => {
            crate::line_edit::insert_text(
                &mut s.plugdb.find,
                &mut s.plugdb_find_cursor,
                &mut s.plugdb_find_anchor,
                &clean,
            );
            s.plugdb.top = 0;
            s.plugdb.refilter();
        }
        TextFocus::PerfFind => {
            crate::line_edit::insert_text(
                &mut s.perf.find,
                &mut s.perf_find_cursor,
                &mut s.perf_find_anchor,
                &clean,
            );
            s.perf.scroll = 0;
        }
        TextFocus::BrowserSearch => {
            crate::line_edit::insert_text(
                &mut s.browser_search,
                &mut s.browser_search_cursor,
                &mut s.browser_search_anchor,
                &clean,
            );
            s.browser_scroll = 0.0;
        }
        TextFocus::MixerSearch => {
            crate::line_edit::insert_text(
                &mut s.mixer.find,
                &mut s.mixer.find_cursor,
                &mut s.mixer.find_anchor,
                &clean,
            );
            crate::mixer::select_find_match(s);
        }
        TextFocus::PlaylistEdit => {
            if let Some(e) = s.playlist.edit.as_mut() {
                if e.sel {
                    let len = crate::line_edit::char_len(&e.text);
                    e.cursor = len;
                    e.anchor = (len > 0).then_some(0);
                    e.sel = false;
                }
                crate::line_edit::insert_text(&mut e.text, &mut e.cursor, &mut e.anchor, &clean);
            }
        }
        TextFocus::PatternName => {
            if let Some(b) = s.pat_ui.name_box.as_mut() {
                if b.fresh {
                    let len = crate::line_edit::char_len(&b.text);
                    b.cursor = len;
                    b.anchor = (len > 0).then_some(0);
                    b.fresh = false;
                }
                crate::line_edit::insert_text(&mut b.text, &mut b.cursor, &mut b.anchor, &clean);
            }
            crate::patterns::sync_color_edit(s);
        }
        TextFocus::Info
        | TextFocus::SearchFolderCell
        | TextFocus::ThemeName
        | TextFocus::HostedPlugin => {
            for ch in clean.chars() {
                let k = Key::Character(ch.to_string());
                let _ = dispatch_active_text_key(app, &k, false, false, false);
            }
            return true;
        }
    }
    app.invalidate();
    true
}
