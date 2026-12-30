// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Stable command IDs and the keys understood by the existing editor dispatchers.

use super::{Command, Scope};

macro_rules! command {
    ($scope:ident, $id:literal, $label:literal, $($key:literal),+) => {
        Command { scope: Scope::$scope, id: $id, label: $label, defaults: &[$($key),+] }
    };
}

pub const COMMANDS: &[Command] = &[
    command!(Global, "global_recent_1", "Open recent project 1", "Alt+1"),
    command!(Global, "global_recent_2", "Open recent project 2", "Alt+2"),
    command!(Global, "global_recent_3", "Open recent project 3", "Alt+3"),
    command!(Global, "global_recent_4", "Open recent project 4", "Alt+4"),
    command!(Global, "global_recent_5", "Open recent project 5", "Alt+5"),
    command!(Global, "global_recent_6", "Open recent project 6", "Alt+6"),
    command!(Global, "global_recent_7", "Open recent project 7", "Alt+7"),
    command!(Global, "global_recent_8", "Open recent project 8", "Alt+8"),
    command!(Global, "global_recent_9", "Open recent project 9", "Alt+9"),
    command!(
        Global,
        "global_recent_10",
        "Open recent project 10",
        "Alt+0"
    ),
    command!(Global, "global_save", "Save project", "Ctrl+S"),
    command!(Global, "global_save_as", "Save project as", "Ctrl+Shift+S"),
    command!(Global, "global_save_version", "Save new version", "Ctrl+N"),
    command!(Global, "global_open", "Open project", "Ctrl+O"),
    command!(Global, "global_export", "Export audio", "Ctrl+R"),
    command!(Global, "global_export_mp3", "Export MP3", "Ctrl+Shift+R"),
    command!(Global, "global_export_midi", "Export MIDI", "Ctrl+Shift+M"),
    command!(Global, "global_undo", "Undo", "Ctrl+Z"),
    command!(
        Global,
        "global_redo",
        "Redo",
        "Ctrl+Y",
        "Ctrl+Shift+Z",
        "Ctrl+Alt+Z"
    ),
    command!(
        Global,
        "global_command_palette",
        "Command palette",
        "Ctrl+Shift+P"
    ),
    command!(Global, "global_settings", "Open settings", "Ctrl+,"),
    command!(Global, "global_play_stop", "Play / stop", "Space"),
    command!(Global, "global_play_pause", "Play / pause", "Ctrl+Space"),
    command!(Global, "global_record", "Record", "R"),
    command!(Global, "global_mode", "Pattern / Song mode", "L"),
    command!(Global, "global_typing", "Typing keyboard", "Ctrl+T"),
    command!(Global, "global_metronome", "Metronome", "Ctrl+M"),
    command!(Global, "global_wait", "Wait for input", "Ctrl+I"),
    command!(Global, "global_precount", "Recording countdown", "Ctrl+P"),
    command!(Global, "global_blend", "Blend recording", "Ctrl+B"),
    command!(Global, "global_step_edit", "Step editing", "Ctrl+E"),
    command!(
        Global,
        "global_multilink",
        "Multilink to controllers",
        "Ctrl+J"
    ),
    command!(Global, "global_groups", "Enable groups", "Shift+Alt+G"),
    command!(Global, "global_realign", "Realign windows", "Ctrl+Shift+H"),
    command!(Global, "global_stop_sound", "Stop sound", "Ctrl+H"),
    command!(Global, "global_browser_find", "Browser find", "Ctrl+F"),
    command!(Global, "global_playlist", "Toggle Playlist", "F5"),
    command!(Global, "global_rack", "Toggle Channel Rack", "F6"),
    command!(Global, "global_piano", "Toggle Piano Roll", "F7"),
    command!(Global, "global_mixer", "Toggle Mixer", "F9"),
    command!(Global, "global_tapper", "Toggle tempo tapper", "Ctrl+F5"),
    command!(Global, "global_touch", "Toggle Touch Controller", "Alt+F7"),
    command!(Global, "global_browser", "Toggle browser", "Alt+F8"),
    command!(
        Global,
        "global_plugin_picker",
        "Toggle plugin palette",
        "F8"
    ),
    command!(
        Global,
        "global_project_picker",
        "Toggle clip palette",
        "Ctrl+F8"
    ),
    command!(
        Global,
        "global_plugin_database",
        "Show plugin library",
        "Shift+F8"
    ),
    command!(Global, "global_midi_settings", "MIDI settings", "F10"),
    command!(Global, "global_project_info", "Project info", "F11"),
    command!(Global, "global_hide_toolbars", "Hide toolbars", "Ctrl+F11"),
    command!(Global, "global_close_windows", "Close all windows", "F12"),
    command!(
        Global,
        "global_close_plugins",
        "Close plugin windows",
        "Alt+F12"
    ),
    command!(
        Global,
        "global_close_unfocused",
        "Close unfocused windows",
        "Ctrl+F12"
    ),
    command!(
        Global,
        "global_align_editors",
        "Align channel editors",
        "Shift+F12"
    ),
    command!(Global, "global_pattern_next", "Next pattern", "F4"),
    command!(
        Global,
        "global_pattern_find",
        "Find first pattern",
        "Shift+F4"
    ),
    command!(
        Global,
        "global_pattern_find_next",
        "Find next pattern",
        "Ctrl+F4"
    ),
    command!(Global, "global_pattern_rename", "Rename pattern", "F2"),
    command!(
        Global,
        "global_pattern_insert",
        "Insert pattern",
        "Ctrl+Shift+Insert"
    ),
    command!(
        Global,
        "global_pattern_clone",
        "Clone pattern",
        "Ctrl+Shift+C"
    ),
    command!(
        Global,
        "global_pattern_delete",
        "Delete pattern",
        "Ctrl+Shift+Delete"
    ),
    command!(
        Global,
        "global_pattern_up",
        "Move pattern up",
        "Ctrl+Shift+Up"
    ),
    command!(
        Global,
        "global_pattern_down",
        "Move pattern down",
        "Ctrl+Shift+Down"
    ),
    command!(
        Global,
        "global_pattern_browser",
        "Open pattern in browser",
        "Shift+Alt+P"
    ),
    command!(Playlist, "playlist_select_all", "Select all", "Ctrl+A"),
    command!(Playlist, "playlist_deselect", "Deselect", "Ctrl+D"),
    command!(Playlist, "playlist_copy", "Copy", "Ctrl+C"),
    command!(Playlist, "playlist_cut", "Cut", "Ctrl+X"),
    command!(Playlist, "playlist_paste", "Paste", "Ctrl+V"),
    command!(
        Playlist,
        "playlist_clone_tracks",
        "Clone tracks",
        "Ctrl+Shift+B"
    ),
    command!(
        Playlist,
        "playlist_merge_automation",
        "Merge automation",
        "Ctrl+Alt+G"
    ),
    command!(Playlist, "playlist_merge", "Merge clips", "Ctrl+G"),
    command!(
        Playlist,
        "playlist_merge_unique",
        "Merge as unique",
        "Ctrl+Shift+G"
    ),
    command!(Playlist, "playlist_duplicate", "Duplicate", "Ctrl+B"),
    command!(
        Playlist,
        "playlist_consolidate",
        "Consolidate",
        "Ctrl+Alt+C"
    ),
    command!(
        Playlist,
        "playlist_consolidate_start",
        "Consolidate from start",
        "Ctrl+Alt+Shift+C"
    ),
    command!(Playlist, "playlist_unique", "Make unique", "Ctrl+Shift+C"),
    command!(
        Playlist,
        "playlist_performance",
        "Performance mode",
        "Ctrl+P"
    ),
    command!(Playlist, "playlist_mute", "Mute clips", "Alt+M"),
    command!(Playlist, "playlist_unmute", "Unmute clips", "Shift+Alt+M"),
    command!(
        Playlist,
        "playlist_signature",
        "Add time signature",
        "Shift+Alt+T"
    ),
    command!(Playlist, "playlist_marker", "Add marker", "Alt+T"),
    command!(Playlist, "playlist_loop", "Place loop", "Shift+T"),
    command!(
        Playlist,
        "playlist_zoom_selection",
        "Zoom to selection",
        "Shift+Z",
        "End"
    ),
    command!(Playlist, "playlist_stretch", "Stretch mode", "Shift+M"),
    command!(Playlist, "playlist_invert", "Invert selection", "Shift+I"),
    command!(Playlist, "playlist_source", "Select source", "Shift+C"),
    command!(Playlist, "playlist_quantize", "Quantize starts", "Shift+Q"),
    command!(Playlist, "playlist_group", "Group clips", "Shift+G"),
    command!(
        Playlist,
        "playlist_ungroup",
        "Ungroup clips",
        "Alt+G",
        "Alt+U"
    ),
    command!(Playlist, "playlist_pitch_down", "Pitch down", "7"),
    command!(Playlist, "playlist_pitch_up", "Pitch up", "8"),
    command!(
        Playlist,
        "playlist_cent_down",
        "Pitch down one cent",
        "Alt+7"
    ),
    command!(Playlist, "playlist_cent_up", "Pitch up one cent", "Alt+8"),
    command!(Playlist, "playlist_reverse", "Reverse clips", "9"),
    command!(Playlist, "playlist_cycle_snap", "Cycle snap", "Shift+Tab"),
    command!(Playlist, "playlist_snap", "Toggle snap", "Backspace"),
    command!(
        Playlist,
        "playlist_delete_space",
        "Delete time",
        "Ctrl+Delete"
    ),
    command!(
        Playlist,
        "playlist_insert_space",
        "Insert time",
        "Ctrl+Insert"
    ),
    command!(Playlist, "playlist_slice", "Slice at cursor", "Insert"),
    command!(Playlist, "playlist_start", "Go to start", "Home"),
    command!(Playlist, "playlist_delete", "Delete clips", "Delete"),
    command!(Playlist, "playlist_zoom_in", "Zoom in", "PageUp"),
    command!(Playlist, "playlist_zoom_out", "Zoom out", "PageDown"),
    command!(
        Playlist,
        "playlist_shift_left",
        "Shift clips left",
        "Shift+Left"
    ),
    command!(
        Playlist,
        "playlist_shift_right",
        "Shift clips right",
        "Shift+Right"
    ),
    command!(Playlist, "playlist_shift_up", "Shift tracks up", "Shift+Up"),
    command!(
        Playlist,
        "playlist_shift_down",
        "Shift tracks down",
        "Shift+Down"
    ),
    command!(
        Playlist,
        "playlist_track_up",
        "Select previous track",
        "Ctrl+Up"
    ),
    command!(
        Playlist,
        "playlist_track_down",
        "Select next track",
        "Ctrl+Down"
    ),
    command!(
        Playlist,
        "playlist_select_time",
        "Select time",
        "Ctrl+Enter"
    ),
    command!(Playlist, "playlist_tool_draw", "Draw tool", "P"),
    command!(Playlist, "playlist_tool_paint", "Paint tool", "B"),
    command!(Playlist, "playlist_tool_delete", "Delete tool", "D"),
    command!(Playlist, "playlist_tool_mute", "Mute tool", "T"),
    command!(Playlist, "playlist_tool_slip", "Slip tool", "S"),
    command!(Playlist, "playlist_tool_slice", "Slice tool", "C"),
    command!(Playlist, "playlist_tool_select", "Select tool", "E"),
    command!(Playlist, "playlist_tool_zoom", "Zoom tool", "Z"),
    command!(Playlist, "playlist_tool_playback", "Playback tool", "Y"),
    command!(Piano, "piano_zoom_1", "Zoom preset 1", "Shift+1"),
    command!(Piano, "piano_zoom_2", "Zoom preset 2", "Shift+2"),
    command!(Piano, "piano_zoom_3", "Zoom preset 3", "Shift+3"),
    command!(Piano, "piano_zoom_fit", "Fit notes", "Shift+4"),
    command!(
        Piano,
        "piano_zoom_selection",
        "Zoom to selection",
        "Shift+5",
        "End"
    ),
    command!(Piano, "piano_insert_space", "Insert time", "Ctrl+Insert"),
    command!(Piano, "piano_delete_space", "Delete time", "Ctrl+Delete"),
    command!(Piano, "piano_cycle_snap", "Cycle snap", "Shift+Tab"),
    command!(Piano, "piano_start", "Go to start", "Home"),
    command!(Piano, "piano_quantize", "Quantize", "Ctrl+Q"),
    command!(Piano, "piano_quantize_starts", "Quantize starts", "Shift+Q"),
    command!(Piano, "piano_legato", "Legato", "Ctrl+L"),
    command!(Piano, "piano_quick_chop", "Quick chop", "Ctrl+U"),
    command!(Piano, "piano_glue", "Glue notes", "Ctrl+G"),
    command!(Piano, "piano_duplicate", "Duplicate notes", "Ctrl+B"),
    command!(Piano, "piano_discard_lengths", "Discard lengths", "Shift+D"),
    command!(Piano, "piano_mute", "Mute notes", "Alt+M"),
    command!(Piano, "piano_unmute", "Unmute notes", "Shift+Alt+M"),
    command!(Piano, "piano_quantize_dialog", "Quantize dialog", "Alt+Q"),
    command!(Piano, "piano_chop", "Chop", "Alt+U"),
    command!(Piano, "piano_strum", "Strum", "Alt+S"),
    command!(Piano, "piano_arpeggiate", "Arpeggiate", "Alt+A"),
    command!(Piano, "piano_flam", "Flam", "Alt+F"),
    command!(Piano, "piano_claw", "Claw", "Alt+W"),
    command!(Piano, "piano_limit", "Limit", "Alt+K"),
    command!(Piano, "piano_flip", "Flip", "Alt+Y"),
    command!(Piano, "piano_levels", "Levels", "Alt+X"),
    command!(Piano, "piano_lfo", "LFO", "Alt+O"),
    command!(Piano, "piano_randomize", "Randomize", "Alt+R"),
    command!(Piano, "piano_ghosts", "Ghost notes", "Alt+V"),
    command!(Piano, "piano_highlights", "Note highlights", "Alt+B"),
    command!(Piano, "piano_marker", "Add marker", "Alt+T"),
    command!(Piano, "piano_group", "Group notes", "Shift+G"),
    command!(Piano, "piano_ungroup", "Ungroup notes", "Alt+G"),
    command!(Piano, "piano_stamp", "Stamp chord", "Shift+N"),
    command!(Piano, "piano_slide", "New slide note", "S"),
    command!(Piano, "piano_porta", "New portamento note", "O"),
    command!(Piano, "piano_deselect", "Deselect", "Ctrl+D"),
    command!(Piano, "piano_cut", "Cut notes", "Ctrl+X"),
    command!(Piano, "piano_copy", "Copy notes", "Ctrl+C"),
    command!(Piano, "piano_paste", "Paste notes", "Ctrl+V"),
    command!(Piano, "piano_select_all", "Select all notes", "Ctrl+A"),
    command!(Piano, "piano_delete", "Delete notes", "Delete"),
    command!(Piano, "piano_span", "Select note time span", "Ctrl+Enter"),
    command!(Piano, "piano_previous_channel", "Previous channel", "G"),
    command!(
        Piano,
        "piano_next_channel",
        "Next channel",
        "K",
        "Shift+K",
        "Ctrl+K"
    ),
    command!(
        Piano,
        "piano_previous_notes",
        "Previous channel with notes",
        "H"
    ),
    command!(
        Piano,
        "piano_next_notes",
        "Next channel with notes",
        "J",
        "Shift+H"
    ),
    command!(Piano, "piano_zoom_in", "Zoom in", "PageUp"),
    command!(Piano, "piano_zoom_out", "Zoom out", "PageDown"),
    command!(Piano, "piano_snap", "Toggle snap", "Backspace"),
    command!(Piano, "piano_tool_draw", "Draw tool", "P"),
    command!(Piano, "piano_tool_paint", "Paint tool", "B"),
    command!(Piano, "piano_tool_delete", "Delete tool", "D"),
    command!(Piano, "piano_tool_mute", "Mute tool", "T"),
    command!(Piano, "piano_tool_slice", "Slice tool", "C"),
    command!(Piano, "piano_tool_select", "Select tool", "E"),
    command!(Piano, "piano_tool_zoom", "Zoom tool", "Z"),
    command!(Piano, "piano_tool_playback", "Playback tool", "Y"),
    command!(Piano, "piano_pick_invert", "Invert selection", "Shift+I"),
    command!(Piano, "piano_pick_random", "Random selection", "Shift+R"),
    command!(Piano, "piano_pick_mute", "Select muted notes", "Shift+M"),
    command!(Piano, "piano_pick_color", "Select by color", "Shift+C"),
    command!(Piano, "piano_move_left", "Move notes left", "Shift+Left"),
    command!(Piano, "piano_move_right", "Move notes right", "Shift+Right"),
    command!(Piano, "piano_move_up", "Move notes up", "Shift+Up"),
    command!(Piano, "piano_move_down", "Move notes down", "Shift+Down"),
    command!(
        Piano,
        "piano_octave_up",
        "Transpose up an octave",
        "Alt+Up",
        "Ctrl+Up"
    ),
    command!(
        Piano,
        "piano_octave_down",
        "Transpose down an octave",
        "Alt+Down",
        "Ctrl+Down"
    ),
    command!(Piano, "piano_nudge_left", "Nudge notes left", "Alt+Left"),
    command!(Piano, "piano_nudge_right", "Nudge notes right", "Alt+Right"),
    command!(
        Piano,
        "piano_rotate_left",
        "Rotate notes left",
        "Ctrl+Shift+Left"
    ),
    command!(
        Piano,
        "piano_rotate_right",
        "Rotate notes right",
        "Ctrl+Shift+Right"
    ),
    command!(Mixer, "mixer_find", "Find tracks", "Ctrl+F"),
    command!(Mixer, "mixer_sources", "Select sources", "Ctrl+Alt+L"),
    command!(Mixer, "mixer_route", "Route selected channels", "Ctrl+L"),
    command!(Mixer, "mixer_spread", "Spread routes", "Ctrl+Shift+L"),
    command!(Mixer, "mixer_select_all", "Select all tracks", "Ctrl+A"),
    command!(Mixer, "mixer_solo", "Solo track", "S"),
    command!(Mixer, "mixer_alt_solo", "Alternate solo", "Alt+S"),
    command!(Mixer, "mixer_select_channels", "Select channels", "Alt+L"),
    command!(Mixer, "mixer_waveforms", "View waveforms", "Alt+W"),
    command!(Mixer, "mixer_render_armed", "Render armed tracks", "Alt+R"),
    command!(
        Mixer,
        "mixer_render_selected",
        "Render selected track",
        "Shift+Alt+R"
    ),
    command!(Mixer, "mixer_audio_editor", "Open audio editor", "Ctrl+E"),
    command!(
        Mixer,
        "mixer_audio_record",
        "Open audio editor and record",
        "Shift+E"
    ),
    command!(Mixer, "mixer_rename", "Rename track", "F2"),
    command!(Mixer, "mixer_delete", "Delete track", "Delete"),
    command!(Mixer, "mixer_previous", "Previous track", "Left"),
    command!(Mixer, "mixer_next", "Next track", "Right"),
    command!(
        Mixer,
        "mixer_move_left",
        "Move track left",
        "Shift+Left",
        "Alt+Left"
    ),
    command!(
        Mixer,
        "mixer_move_right",
        "Move track right",
        "Shift+Right",
        "Alt+Right"
    ),
    command!(Rack, "rack_move_up", "Move channels up", "Alt+Up"),
    command!(Rack, "rack_move_down", "Move channels down", "Alt+Down"),
    command!(Rack, "rack_previous", "Previous channel", "Up"),
    command!(Rack, "rack_next", "Next channel", "Down"),
    command!(
        Rack,
        "rack_rotate_left",
        "Rotate steps left",
        "Ctrl+Shift+Left"
    ),
    command!(
        Rack,
        "rack_rotate_right",
        "Rotate steps right",
        "Ctrl+Shift+Right"
    ),
    command!(Rack, "rack_filter_previous", "Previous filter", "PageUp"),
    command!(Rack, "rack_filter_next", "Next filter", "PageDown"),
    command!(Rack, "rack_delete", "Delete channels", "Alt+Delete"),
    command!(Rack, "rack_gradient", "Color gradient", "Shift+Alt+C"),
    command!(Rack, "rack_random", "Random colors", "Ctrl+Alt+C"),
    command!(Rack, "rack_clone", "Clone channels", "Alt+C"),
    command!(Rack, "rack_group", "Group channels", "Alt+G"),
    command!(Rack, "rack_zip", "Zip channels", "Alt+Z"),
    command!(Rack, "rack_unzip", "Unzip channels", "Alt+U"),
    command!(Rack, "rack_mixer", "Show mixer", "Alt+M"),
    command!(Rack, "rack_assign", "Assign free mixer tracks", "Ctrl+L"),
    command!(Rack, "rack_restretch", "Restretch", "Ctrl+Alt+R"),
    command!(Rack, "rack_cut", "Cut channels", "Ctrl+X"),
    command!(Rack, "rack_copy", "Copy channels", "Ctrl+C"),
    command!(Rack, "rack_paste", "Paste channels", "Ctrl+V"),
    command!(Rack, "rack_graph", "Graph editor", "Ctrl+K"),
    command!(Events, "events_previous", "Previous event", "Ctrl+Left"),
    command!(Events, "events_next", "Next event", "Ctrl+Right"),
    command!(Events, "events_zoom_in", "Zoom in", "PageUp"),
    command!(Events, "events_zoom_out", "Zoom out", "PageDown"),
    command!(
        Events,
        "events_zoom_selection",
        "Zoom to selection",
        "Shift+5"
    ),
    command!(Events, "events_delete", "Delete events", "Delete"),
    command!(Events, "events_delete_space", "Delete time", "Ctrl+Delete"),
    command!(Events, "events_insert_space", "Insert time", "Ctrl+Insert"),
    command!(Events, "events_duplicate", "Duplicate events", "Ctrl+B"),
    command!(Events, "events_cut", "Cut events", "Ctrl+X"),
    command!(Events, "events_copy", "Copy events", "Ctrl+C"),
    command!(Events, "events_paste", "Paste events", "Ctrl+V"),
    command!(Events, "events_select_all", "Select all events", "Ctrl+A"),
    command!(Events, "events_insert", "Insert value", "Ctrl+I"),
    command!(Events, "events_lfo", "LFO", "Ctrl+L"),
    command!(Events, "events_zoom_tool", "Zoom tool", "Z"),
    command!(Browser, "browser_find_previous", "Find previous item", "F2"),
    command!(Browser, "browser_find_next", "Find next item", "F3"),
    command!(Browser, "browser_collapse", "Collapse folders", "Ctrl+Up"),
    command!(
        Browser,
        "browser_send_previous",
        "Send to previous channel",
        "Shift+Up"
    ),
    command!(
        Browser,
        "browser_send_next",
        "Send to next channel",
        "Shift+Down"
    ),
    command!(Browser, "browser_refresh", "Refresh browser", "Ctrl+R"),
    command!(Browser, "browser_open", "Open selected item", "Enter"),
    command!(Settings, "settings_find", "Search settings", "Ctrl+F"),
    command!(Rack, "rack_mute_0", "Mute channel 10", "0"),
    command!(Rack, "rack_solo_0", "Solo channel 10", "Ctrl+0"),
    command!(Rack, "rack_mute_1", "Mute channel 1", "1"),
    command!(Rack, "rack_solo_1", "Solo channel 1", "Ctrl+1"),
    command!(Rack, "rack_mute_2", "Mute channel 2", "2"),
    command!(Rack, "rack_solo_2", "Solo channel 2", "Ctrl+2"),
    command!(Rack, "rack_mute_3", "Mute channel 3", "3"),
    command!(Rack, "rack_solo_3", "Solo channel 3", "Ctrl+3"),
    command!(Rack, "rack_mute_4", "Mute channel 4", "4"),
    command!(Rack, "rack_solo_4", "Solo channel 4", "Ctrl+4"),
    command!(Rack, "rack_mute_5", "Mute channel 5", "5"),
    command!(Rack, "rack_solo_5", "Solo channel 5", "Ctrl+5"),
    command!(Rack, "rack_mute_6", "Mute channel 6", "6"),
    command!(Rack, "rack_solo_6", "Solo channel 6", "Ctrl+6"),
    command!(Rack, "rack_mute_7", "Mute channel 7", "7"),
    command!(Rack, "rack_solo_7", "Solo channel 7", "Ctrl+7"),
    command!(Rack, "rack_mute_8", "Mute channel 8", "8"),
    command!(Rack, "rack_solo_8", "Solo channel 8", "Ctrl+8"),
    command!(Rack, "rack_mute_9", "Mute channel 9", "9"),
    command!(Rack, "rack_solo_9", "Solo channel 9", "Ctrl+9"),
];
