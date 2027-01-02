// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Haze: the application. The binary (`main.rs`) only calls [`run`].

// The interface changes the project through commands only (control-plane part 2, steps 3 and 14): a call of
// `locked::Locked::get_mut` or `write_if` here fails to build. Tests set their projects up directly.
#![cfg_attr(not(test), deny(deprecated))]

pub mod activity;
pub mod anim;
pub mod editor_settings;
pub mod app;
pub mod arrange;
pub mod audio_clipboard;
pub mod audio_log_ui;
pub mod help_links;
pub mod diagnostics;
pub use ::session::audio_cfg;
pub use ::session::midi_notes;
pub mod auto_close;
pub mod auto_targets;
pub use ::session::autoscroll;
pub use ::session::backup;
pub mod backup_ui;
#[cfg(test)]
pub mod audio_bench;
#[cfg(target_os = "linux")]
pub use ::session::dropout_log;
pub mod editor_host;
pub use ::session::effect_ports;
pub use ::session::time;
pub use ::session::projects;
pub use ::session::user_dir;
#[cfg(test)]
pub mod checks;
#[cfg(test)]
pub mod equiv;
#[cfg(test)]
pub mod open_bench;
#[cfg(test)]
mod sound_ledger;
pub mod browser;
pub use browser::pick as browser_pick;
pub use browser::index as browser_index;
pub mod wav_facts;
pub mod burn_midi;
pub mod cable;
pub use ::session::capture;
pub use ::session::panic_log;
#[cfg(target_os = "linux")]
pub use ::session::rt;
pub use ::session::one_click;
pub mod one_click_ui;
pub use ::session::track_rec;
pub mod track_rec_ui;
pub mod disk_rec_menu;
pub mod group_export;
pub mod export_abort;
pub mod export_safety;
pub use ::session::audio_log;
pub use ::session::score_log;
pub mod score_log_ui;
pub use ::session::clip_colors;
pub mod clip_colors_ui;
pub mod clock;
pub mod command_palette;
pub mod control;
pub mod control_ui;
pub mod cpu;
pub use ::session::data_folder;
pub mod data_folder_ui;
pub use ::session::device;
pub mod dialog;
pub mod dock;
pub mod floating;
pub mod focus;
pub mod filedlg;
pub mod file_system;
pub(crate) mod file_drop;
pub use ::session::enable_groups;
pub use ::session::export;
pub mod export_form;
pub use ::session::factory_folder;
pub mod factory_folder_ui;
pub mod high_visibility;
pub use ::session::fuzzy;
pub use ::session::history;
pub mod history_ui;
pub mod hold;
pub use ::session::keep_on_disk;
pub mod keep_on_disk_ui;
pub use ::session::icon;
pub mod icons;
pub use ::session::init;
pub mod init_ui;
pub use ::session::knob_id;
pub mod keys;
pub mod knobs;
pub mod layout;
pub mod line_edit;
pub use ::session::haze_state;
pub mod haze_state_ui;
pub use ::session::loading;
pub mod loading_ui;
pub use ::session::missing;
pub mod missing_ui;
pub use ::session::mix_threads;
pub mod mix_threads_ui;
pub use ::session::zipped;
pub mod zipped_ui;
pub use ::session::logo;
pub mod messages;
pub use ::session::meters;
pub use ::session::metronome;
pub use ::session::midi_cfg;
pub mod midi_file;
pub use ::session::midi_in;
pub use ::session::midi_out;
pub use ::session::lemon_midi_out;
pub mod lemon_midi_out_ui;
pub use ::session::track_links;
pub mod track_links_ui;
pub mod midi_play;
pub use ::session::container;
pub mod container_ui;
pub mod mixer;
pub use ::session::mixer_state;
pub use ::session::osc3;
pub mod osc3_ui;
pub use ::session::citrus;
pub mod citrus_ui;
pub use ::session::smith;
pub mod smith_ui;
pub use piano::chord_tool;
pub use ::session::slicer;
pub mod slicer_ui;
pub use ::session::drums;
pub mod drums_ui;
pub use ::session::soundfont;
pub mod soundfont_ui;
pub use ::session::monitor;
pub mod motion;
pub mod notifications;
pub use ::session::params;
pub mod params_ui;
pub mod piano;
pub mod timeline_selection;
pub use piano::snap as piano_snap;
pub use ::session::piano_split;
pub use piano::tools as piano_tools;
pub use piano::groups as note_groups;
pub use piano::scale_snap;
pub use piano::note_props;
pub use piano::chord_stamp;
pub mod rack;
pub use ::session::remote;
pub mod remote_ui;
pub mod render;
pub use ::session::pattern_render;
pub mod pattern_render_ui;
pub mod patterns;
pub use ::session::perf;
pub use ::session::perform;
pub mod perform_ui;
pub mod playlist;
pub use ::session::plugin_db;
pub mod plugin_install_ui;
pub mod plugin_manager;
pub mod plugin_menu;
pub mod plugin_palette;
pub mod plugin_popup;
pub use ::session::plugin_scan;
pub mod plugin_scan_ui;
pub mod plugin_window;
pub mod plugins;
pub mod plugins_ui;
pub mod ppi;
pub mod prefs;
pub mod settings_window;
pub use ::session::locked;
pub use ::session::session;
pub use ::session::project_io;
pub use ::session::edit;
pub mod follow;
pub use ::session::preview_track;
pub mod preview_track_ui;
pub use ::session::project_files;
pub mod project_files_ui;
pub mod project_forms;
pub use ::session::project_info;
pub mod project_info_ui;
pub mod project_picker;
pub use ::session::project_plugins;
pub mod project_plugins_ui;
pub use ::session::presets;
pub mod presets_ui;
pub use ::session::misc;
pub mod misc_ui;
pub mod misc_page;
pub use ::session::note_names;
pub mod note_names_ui;
pub mod save_form;
pub mod scroll_speed;
pub mod search_folders;
pub mod settings_file;
pub mod update;
pub use ::session::version;
pub mod shortcuts;
pub mod smooth;
pub mod snap;
pub use ::session::song_pos;
pub mod song_pos_ui;
pub mod toolbar;
pub use ::session::stall;
pub use ::session::step_edit;
pub mod step_edit_ui;
pub mod strum;
pub use ::session::flam;
pub use ::session::flip;
pub mod levels;
pub mod channel_states;
pub use ::session::chords;
pub use ::session::claw;
pub mod limit;
pub mod lfo;
pub mod quantize;
pub mod randomize;
pub mod chop;
pub mod clip_chop;
pub mod clip_handles;
pub mod clip_props;
pub mod playlist_merge;
// The cursor hook is available in all window tests. Slicer tests within it require `stock-slicer`.
#[cfg(all(test, any(windows, target_os = "macos")))]
mod plugin_drop_tests;
pub use piano::dialogs as piano_dlg;
pub mod arpeggiate;
pub mod tapper;
pub mod tempo_menu;
pub mod touch;
pub mod events;
pub use ::session::record;
pub use ::session::recovery;
pub mod record_ui;
pub mod recent;
pub mod theme_adjust;
pub mod theme_library;
pub mod templates;
pub mod text_clipboard;
pub mod timesig;
pub use ::session::transport;
pub use ::session::ui_events;
pub use ::session::typein;
pub mod typein_ui;
pub mod views;
pub mod viewport;
pub mod wallpaper;
pub mod waves;
pub mod win_clamp;
#[cfg(windows)]
pub mod file_assoc;

/// The UI's scale (device pixels per logical one) on a monitor whose own is `system`: Settings > General > Display >
/// Main GUI scaling keeps it (System) or replaces it with a percentage (spec: ui/ui-scaling.md Ã‚Â§1).
pub fn gui_scale(system: f64) -> f64 {
    let pct = prefs::choice(&prefs::MAIN_GUI_SCALING)
        .strip_suffix('%')
        .and_then(|p| p.parse::<f64>().ok());
    pct.map_or(system, |p| p / 100.0)
}

/// The program's way to wake its event loop from any thread (`set_waker`); nothing until it sets one.
static WAKER: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// The program gives the interface its wake: hosted plugins and the updater call it to have the next tick come now.
pub fn set_waker(wake: fn()) {
    let _ = WAKER.set(wake);
    ::session::plugins::inline_editor::set_waker(wake);
}

/// Wakes the program's event loop (`set_waker`).
pub fn wake_ui() {
    if let Some(w) = WAKER.get() {
        w();
    }
}
