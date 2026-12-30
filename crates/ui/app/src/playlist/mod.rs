// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Playlist state and editing: tools, clips, tracks, time markers, automation points, undo.
// spec: ui/playlist.md; flp/events/playlist.md (clips, windows, markers); flp/events/automation.md

use std::borrow::Cow;
#[cfg(test)]
use std::collections::HashMap;
pub use crate::edit::playlist::*;
pub use crate::icon::ICONS;
use std::path::{Path, PathBuf};

use model::{
    target, AutoMode, AutoPoint, ChannelKind, Clip, ClipSource, PlaylistTrack, Rgb, TimeMarker,
};
use ui::Rect;

use crate::app::{App, Drag, State};
use crate::snap::EditorSnap;
use crate::control::command::Command;
#[cfg(test)]
mod tests;

mod arrangements;
use self::arrangements::*;
pub(crate) use self::arrangements::{clip_ids};
pub use self::arrangements::{
    arr_edit, arr_begin, arr_commit, auto_begin, auto_commit, track_cmd, ROW_H, PICK_ROW,
    PICK_ROW_MAX, ROW_MIN, TRACK_MIN_H, ROW_MAX, ROW_STEP, TITLE_H, MARKER_H, EDGE, grid_ticks,
};

mod types;
pub use self::types::{
    PlTool, Snap, Overlay, Mark, Cmd, PItem, Popup, ThemeCmd, EditTarget, TextEdit, PickCmd,
    PlDrag, Handle, Xfade,
};

mod render_index;
pub(crate) use self::render_index::{OverviewCache, OverviewKey, OverviewSpan, RenderIndex};

mod state;
pub use self::state::{PlaylistState};

mod clips;
mod clip_edits;
use self::clip_edits::*;
use self::clips::*;
pub use self::clips::{
    TRACK_ICON_KEY, window_icon, display_clip, STRIP_H, scroll_extent, snap64, snap, source,
    source_for, selected_tracks, is_track_selected, select_track_only, select_track_range,
    clip_flash_key, grid_snap, grid_unit, grid_interval, snap_ticks, snap_ticks_at, snap_unit,
    snap_place, snap_place_precise, snap_delta, place, brush, brush_len, set_brush, pick_source,
};
pub use self::clip_edits::{
    delete, targets, group_clips, ungroup_clips, zoom_rows, set_row_h, set_pick_row, load_view,
    saved_view, store_view, next_snap, stretch_clip, glide_key, duplicate, copy, paste,
    insert_space, delete_space, shift_tracks, delete_track, toggle_track, toggle_solo, make_unique,
    make_unique_audio, make_unique_sample, free_track,
};
#[cfg(test)]
pub use self::clips::{icons};

mod geometry;
pub use self::geometry::{Rows, PGeom};
mod selection;
pub use self::selection::{clips_in_selection, selection_bounds};
mod transfer;
pub(crate) use self::transfer::{
    PlaylistDrop, PlaylistSpot, audio_spot, commit_transfer, commit_transfer_many,
    parameter_drop_len,
};

mod automation;
pub use self::automation::{
    track_after_used, create_automation, create_automation_over, create_automation_at,
    automation_channel, automation_span, add_clip_channel, add_layer_channel,
};

mod menus;
mod plugin_menus;
use self::menus::*;
pub(crate) use self::menus::jump_items;
pub use self::menus::{
    add_audio_clip, add_audio_clip_as, add_audio_clips, add_audio_clip_in, value_y, value_at_y,
    auto_tempo, value_text, options_menu, jump_unit, key_items, snap_menu, reveal_source,
    icon_items, clip_at, with_edges, point_x, beat_at, point_near, handle_near, curve_dist,
    clip_menu, pick_menu, perf_items, marker_menu, is_audio_clip, ms_px, fade_xs, crossfade,
    tool_menu,
};
pub use self::plugin_menus::{plugin_window_menu, flip_plugin_cpu, fill_plugin_window_menu, fill_cpu};

mod handles;
use self::handles::*;
pub use self::handles::{
    point_menu, paste_label, track_menu, MARKER_ACTIONS, lane_items, lane_menu, knob_menu,
    xfade_handle, XFADE_R, fade_mid, gain_handle_pos, gain_tooltip_rect, handle_at, handle_hint,
};

mod interaction;
mod dragging;
use self::interaction::*;
pub use self::interaction::{press_grid, zoom_on, show_arrangement, arrangement_menu};
pub use self::dragging::{drag_move, drag_end};

mod markers;
pub use self::markers::{
    press_ruler, marker_at, marker_w, marker_icon, press_markers, press_header, press_led,
    group_span, start_edit, commit_edit,
};

mod commands;
pub use self::commands::{run, hsl_rgb};

mod render_jobs;
use self::render_jobs::*;
pub use self::render_jobs::{
    quantize_starts, Render, Part, export_tracks, file_safe, start_parts, consolidate, key,
    key_with_binding, edit_key, rescale,
};
#[cfg(test)]
pub(crate) use self::render_jobs::render_job;
pub(crate) use self::render_jobs::render_dir;

mod integration;

pub(crate) mod waveform;

/// Default pixels per bar (the zoom is `State::playlist_bar_w`).
pub const BAR_W: f32 = 60.0;
/// Horizontal zoom bounds in logical pixels per bar.
pub const MIN_BAR_W: f32 = 1.0;
pub const MAX_BAR_W: f32 = 61440.0;

/// Display name of a song-jump quantization unit.
pub fn jump_quantize_label(index: u8) -> &'static str {
    menus::JUMP_UNITS
        .get(usize::from(index))
        .copied()
        .unwrap_or("Off")
}
