// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! State for the settings window and its project information editor.

use std::collections::HashSet;

/// The Info page's text boxes: the project's credits (spec: ui/settings.md "Info", flp/events/project-info.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoField {
    Title,
    Author,
    Genre,
    /// Several lines: Enter starts a new one.
    Comments,
    Url,
}

impl InfoField {
    pub fn multiline(self) -> bool {
        self == InfoField::Comments
    }

    pub fn get(self, i: &model::ProjectInfo) -> &Option<String> {
        match self {
            InfoField::Title => &i.title,
            InfoField::Author => &i.author,
            InfoField::Genre => &i.genre,
            InfoField::Comments => &i.comments,
            InfoField::Url => &i.url,
        }
    }

    pub fn get_mut(self, i: &mut model::ProjectInfo) -> &mut Option<String> {
        match self {
            InfoField::Title => &mut i.title,
            InfoField::Author => &mut i.author,
            InfoField::Genre => &mut i.genre,
            InfoField::Comments => &mut i.comments,
            InfoField::Url => &mut i.url,
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            InfoField::Title => {
                "Project title: the window caption shows it instead of the file name"
            }
            InfoField::Author => "Project author",
            InfoField::Genre => "Project genre",
            InfoField::Comments => "Project comments",
            InfoField::Url => "Project web link",
        }
    }
}

/// The Info box that has the keyboard: its field and the text being typed (the file dialog's text field: caret,
/// selection). Enter, a click elsewhere or another tab writes it into the project; Esc drops it.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoEdit {
    pub field: InfoField,
    pub text: crate::dialog::Field,
}

/// Session state of the window.
#[derive(Debug, Default)]
pub struct SettingsUi {
    /// Live keyboard command overrides and the current capture, if any.
    pub bindings: crate::shortcuts::bindings::Bindings,
    pub open: bool,
    pub tab: usize,
    /// Page scroll in pixels.
    pub scroll: f32,
    /// Groups whose open state differs from their default.
    pub folded: HashSet<&'static str>,
    /// Filled when the window opens: output devices and ASIO drivers, theme files (name, path), selected preset.
    pub devices: Vec<String>,
    pub asio_drivers: Vec<String>,
    pub device: String,
    /// The input devices, and the Input device box's text.
    pub inputs: Vec<String>,
    pub input: String,
    /// Audio page: the audio settings, the rate streams open at, and the status lines (kept up to date while shown).
    pub audio: crate::audio_cfg::AudioCfg,
    pub rate: Option<u32>,
    /// What the chosen Windows device offers for short buffers (`device::periods`; `None` under an ASIO driver, off
    /// Windows, or when Windows does not say).
    pub periods: Option<crate::device::Periods>,
    /// The chosen ASIO driver as it last opened in this session (its rate and buffer length, the rates and lengths it
    /// takes), whether an ASIO driver is open now (Show ASIO panel works), and the device playing in place of the
    /// driver chosen (`DeviceInfo::instead`).
    pub driver: Option<crate::device::DeviceInfo>,
    pub asio_open: bool,
    pub instead: Option<String>,
    pub status: [String; 2],
    /// Theme presets (name, `.flstheme` text): built-ins (spec ui/theme-presets.md), then the user's theme folder.
    pub themes: Vec<(String, String)>,
    /// The chosen Themes tile (`SAct::Preset`; `usize::MAX`: none).
    pub preset: usize,
    /// The theme tiles' previews (`App::sync_preset`).
    pub theme_previews: Vec<theme::Palette>,
    /// Theme ▸ Adjustments' colour picker, while open.
    pub picker: Option<crate::theme_adjust::Picker>,
    /// The Themes tiles from here on are the user's own (`crate::theme_library::user_dir`).
    pub user_from: usize,
    /// The name panel (Save preset..., a tile's Rename... / Delete...), while open.
    pub name_edit: Option<crate::theme_library::NameEdit>,
    /// Theme undo / redo.
    pub history: crate::theme_library::History,
    /// The applied theme's text is hard to read: its readability (`crate::theme_library::readability`).
    pub unreadable: Option<f32>,
    /// The Info page's box being edited.
    pub info_edit: Option<InfoEdit>,
    /// The File page's Browser extra search folders cell being typed into.
    pub folder_edit: Option<crate::search_folders::CellEdit>,
    /// The Plugins page shows the experimental native host toggles: `session::native::settings_shown()` at startup.
    pub native: bool,
    /// Project ▸ Time settings: the last bar (beats per bar, steps per beat) of each "Set as" mode, indexed by
    /// `signature as usize` (0 = time division), kept while the program runs; `None` = 4/4 (spec:
    /// ui/settings-choices.md "Set as time division").
    pub bar_memory: [Option<(u16, u16)>; 2],
    /// General ▸ System: `.flp` files open with this program, as Windows said when the page last opened or was
    /// clicked (`crate::file_assoc`); always false on macOS and Linux, where the check is greyed.
    pub assoc: bool,
    /// Where the window's top-left was dragged to by its title bar (`None`: centred), kept while the program runs.
    pub at: Option<(f32, f32)>,
    /// User-resized `(width, height)` of the Settings window (`None`: default responsive size).
    pub size: Option<(f32, f32)>,
    /// Unified Settings search box text, caret, selection anchor, and focus flag.
    pub find: String,
    pub find_cursor: usize,
    pub find_anchor: Option<usize>,
    pub finding: bool,
    pub find_view: crate::line_edit::SearchView,
    /// Active controlled inline input for a live smooth-tuning parameter:
    /// `(param_index, text_buffer, cursor_char_pos, selection_anchor)`.
    pub motion_edit: Option<(usize, String, usize, Option<usize>)>,
    /// Immediate inline feedback / validation banner inside the Settings window.
    pub feedback: Option<String>,
}
