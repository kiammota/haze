// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Mixer behaviour: track selection, mute / solo, routing and send levels, the track / options / layout menus,
//! adding / moving / deleting tracks, the effect slots that host plugins, and the tracks' audio device inputs and
//! outputs (the input / output combos, the record menu, arming).
//!
// spec: ui/mixer.md (every interaction), flp/events/mixer.md (what is stored), audio/gain-laws.md (fader law),
// audio/track-io.md (audio inputs and outputs)

#[cfg(test)]
use std::collections::HashMap;
pub use crate::edit::mixer::*;

use model::Rgb;

use crate::app::{App, State};

use crate::control::command::{color_text, Command};

/// `Command::SetTrack` for track `t` with the settings given (`set_track!(s, t, color: c)`); `None` without the track.
macro_rules! set_track {
    ($s:expr, $t:expr, $($f:ident: $v:expr),+ $(,)?) => {{
        // The values first: the fields' names may be the caller's variables.
        let values = ($(Some($v),)+);
        id_of($s, $t).map(move |id| {
            let mut c = Command::set_track(id);
            if let Command::SetTrack { $($f,)+ .. } = &mut c {
                ($(*$f,)+) = values;
            }
            c
        })
    }};
}

mod selection;
pub mod slot_drag;
pub mod view_opts;
pub use selection::{create_submix, name_submix, route_from, Submix};
use crate::knobs::KnobId;
use crate::playlist::{Cmd, EditTarget, Mark, PItem, Popup};
#[cfg(test)]
mod tests;

mod editing;
use self::editing::*;
pub use self::editing::track_ids;
pub use self::editing::LAYOUTS;
pub use self::editing::WIDE;
pub use self::editing::WIDE_2;
pub use self::editing::WIDE_3;
pub use self::editing::WIDE_ALT;
pub use self::editing::WAVE_LEN;
pub use self::editing::WAVE_SECONDS;
pub use self::editing::selected;
pub use self::editing::is_selected;
pub use self::editing::in_group;
pub use self::editing::group_levels;
pub use self::editing::group_fader;
#[cfg(test)]
pub use self::editing::slot_names_of;
#[cfg(test)]
pub use self::editing::slot_colors_of;
pub use self::editing::level_text;

mod types;
pub use self::types::MHit;
pub use self::types::MCmd;

mod state;
pub use self::state::MixerUi;
pub use self::state::FaderGroup;

mod interaction;
use self::interaction::*;
pub(crate) use self::interaction::set_waveforms;
pub use self::interaction::sep_text;
pub use self::interaction::slot_help;
pub use self::interaction::SCALES;
pub use self::interaction::AUTO_BYPASS_ALL_LABEL;
pub use self::interaction::select;
pub use self::interaction::hit;
pub use self::interaction::REC_SOURCES;
pub use self::interaction::MONITOR_MODES;
pub use self::interaction::latency_text;
pub use self::interaction::set_latency;
pub use self::interaction::set_latency_check;
pub use self::interaction::LATENCY;
pub use self::interaction::eq_graph_pos;
pub use self::interaction::eq_graph_db;
pub use self::interaction::eq_band_at;
pub use self::interaction::eq_graph_hint;
pub use self::interaction::eq_graph_drag;
pub use self::interaction::right;
pub use self::interaction::middle;
pub use self::interaction::slot_wheel;
pub use self::interaction::create_group;
pub use self::interaction::solo;

mod routing;
use self::routing::*;
pub use self::routing::solo_with;
pub use self::routing::solo_set;
pub use self::routing::solo_active;
pub use self::routing::refresh_solo;
pub use self::routing::route_channels;
pub use self::routing::route_free;
pub use self::routing::route;
pub use self::routing::add_track;
pub use self::routing::INSERT_MAX;
pub use self::routing::insert_many;
pub use self::routing::wheel_move;
pub use self::routing::delete_track;
pub use self::routing::color_items;
pub use self::routing::track_menu;

mod menus;
use self::menus::*;
pub use self::menus::options_menu;
pub use self::menus::layout_menu;
pub use self::menus::slot_menu;

mod commands;
use self::commands::*;
pub use self::commands::run;
pub use self::commands::external_only;

mod operations;
mod search;
pub use self::search::{clear_find, find_key, select_find_match};
pub(crate) use self::search::open_find;
use self::operations::*;
pub use self::operations::key;
pub use self::operations::feed_meters;
pub use self::operations::waves_active;
pub use self::operations::feed_waveforms;

mod integration;

mod plugins;
#[cfg(plugin_windows)]
pub use self::plugins::fx_info;
pub use self::plugins::input_items;
pub use self::plugins::latency_menu;
pub use self::plugins::trim_items;
