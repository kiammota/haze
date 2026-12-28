// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Channel rack behaviour: the selection set, channel commands (fill, rotate, copy / paste, clone, delete, move,
//! sort, filter groups, colours, mute / solo / lock, zip, free mixer tracks), the rack's popup menus, its keyboard,
//! the graph editor values and the per-channel loop lengths.
// spec: ui/channel-rack.md

use std::collections::BTreeSet;
#[cfg(test)]
use std::collections::BTreeMap;
pub use crate::edit::rack::*;

use model::{ChannelKind, Note, Project, Rgb};
#[cfg(test)]
use model::{target, ClipSource};

use crate::app::{App, State, Win};
use crate::knobs::KnobId;
use crate::playlist::{Cmd, Mark, PItem, Popup};

use crate::control::command::{color_text, Command};

/// `Command::SetChannel` for row `r` with the settings given (`set_channel!(s, r, color: c)`); `None` without the row.
/// The channels need their ids first (`crate::mixer::track_ids`).
macro_rules! set_channel {
    ($s:expr, $r:expr, $($f:ident: $v:expr),+ $(,)?) => {{
        // The values first: the fields' names may be the caller's variables.
        let values = ($(Some($v),)+);
        ch_id($s, $r).map(move |id| {
            let mut c = Command::set_channel(id);
            if let Command::SetChannel { $($f,)+ .. } = &mut c {
                ($(*$f,)+) = values;
            }
            c
        })
    }};
}
#[cfg(test)]
mod tests;

mod editing;
use self::editing::*;
pub use self::editing::MIXER_TRACK;
pub use self::editing::toggle_loop_mode;
pub use self::editing::loop_box;
pub use self::editing::set_length;
pub use self::editing::grow_for_step;
pub use self::editing::NAME_W;
pub use self::editing::FL_NAME_W;
pub use self::editing::MIX_W;
pub use self::editing::LOOP_W;
pub use self::editing::NAME_PCT_MIN;
pub use self::editing::NAME_PCT_MAX;
pub use self::editing::ZIP_H;
pub use self::editing::LEN_DRAG;
pub use self::editing::MIXER_DRAG;
pub use self::editing::KEY_LO;
pub use self::editing::KEY_HI;
pub use self::editing::key_name;

mod types;
pub use self::types::AutoResize;
pub use self::types::Tab;
pub use self::types::SortBy;
pub use self::types::RBox;
pub use self::types::NoteSrc;
pub use self::types::FillType;
pub use self::types::FillDlg;
pub use self::types::RCmd;
pub use self::types::FillHit;

mod state;
pub use self::state::RackUi;

mod geometry;
use self::geometry::*;
pub use self::geometry::euclid;
pub use self::geometry::add_group;
pub use self::geometry::join_group_cmd;
pub use self::geometry::show_filter;
pub use self::geometry::zip_rows;
pub use self::geometry::delete_group;
pub use self::geometry::ALWAYS_ADVANCED;
pub use self::geometry::FOCUS_ON_PLAY;
pub use self::geometry::MUTE_REMOVED;
pub use self::geometry::COMPLETE_PREVIEW;
pub use self::geometry::PREVIEW_MUTE;
pub use self::geometry::AUTO_FILTER;
pub use self::geometry::filter_tick;
pub use self::geometry::focus_tick;
pub use self::geometry::scroll_to_row;
pub use self::geometry::loop_boxes;
pub use self::geometry::step_on;
pub use self::geometry::set_step;
pub use self::geometry::toggle_step;
pub use self::geometry::join_group;
pub use self::geometry::gradient;
pub use self::geometry::gradient_colors;
pub use self::geometry::solo;
pub use self::geometry::MUTE_SOLO;
pub use self::geometry::toggle_on;

mod integration;

mod operations;
pub use self::operations::locked_rows;
pub use self::operations::zipped_rows;
pub use self::operations::toggle_mute;
pub use self::operations::lock;
pub use self::operations::set_mixer_track;
pub use self::operations::swing_selected;
pub use self::operations::transpose_selected;
pub use self::operations::auto_height;
pub use self::operations::autosize;
pub use self::operations::relayout;
pub use self::operations::remap_view;
pub use self::operations::clone_rows;
pub use self::operations::ask_delete;
pub use self::operations::ask_purge;
pub use self::operations::delete_step;
pub use self::operations::move_selected;
pub use self::operations::move_to;
pub use self::operations::wheel_move;
pub use self::operations::sort;
pub use self::operations::box_text;
pub use self::operations::box_caption;
pub use self::operations::box_accept;
pub use self::operations::box_color;
pub use self::operations::open_box;

mod menus;
use self::menus::*;
pub use self::menus::it;
pub use self::menus::options_menu;
pub use self::menus::add_one_items;
pub use self::menus::declick_items;
pub use self::menus::editor_items;
pub use self::menus::key_focus_items;
pub use self::menus::stretch_items;
pub use self::menus::set_stretch;
pub use self::menus::channel_menu;
pub use self::menus::wave_preview;
pub use self::menus::through;

mod settings;
use self::settings::*;
pub(crate) use self::settings::value_groups;
pub use self::settings::knob_menu;
pub use self::settings::mixer_menu;
pub use self::settings::led_menu;
pub use self::settings::loop_menu;
pub use self::settings::sample_chosen;

mod commands;
pub use self::commands::run;

mod interaction;
use self::interaction::*;
pub use self::interaction::open_fill;
pub use self::interaction::play_project;
pub use self::interaction::key;
pub use self::interaction::key_with_binding;
pub use self::interaction::fill_accept;
pub use self::interaction::fill_hit;
pub use self::interaction::LOOP_MODE_STEP;
pub use self::interaction::LOOP_POINT_STEP;
pub use self::interaction::graph_step;
pub use self::interaction::graph_set;
pub use self::interaction::filter_menu;
pub use self::interaction::filter_edit_menu;
pub use self::interaction::length_menu;
pub use self::interaction::outputs;
pub use self::interaction::outputs_menu;

pub const ROW_H: f32 = 30.0;
pub const STEP_W: f32 = 16.0;
/// Default outer size (§1): 16 steps, FL's 499 px plus Haze's wider name button (§17).
pub const DEFAULT_SIZE: (f32, f32) = (499.0 + NAME_W - FL_NAME_W, 246.0);
/// Smallest height: one row (§5).
pub const MIN_H: f32 = 96.0 + ROW_H;
