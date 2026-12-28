// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Piano roll state and note editing (view geometry, selection, undo).
// spec: ui/piano-roll.md Â§3, Â§5, Â§7a, Â§7b, Â§8, Â§9; flp/events/patterns.md (note records, control points)

use model::{ControlPoint, Note};
use ui::Rect;
pub use crate::edit::notes::*;

use crate::app::State;
#[cfg(test)]
mod tests;

mod geometry;
mod selection;
pub use self::selection::notes_in_selection;
mod note_layout;
pub use self::note_layout::NoteLayout;
pub use self::geometry::ROW;
pub use self::geometry::KEYBOARD_OFFSET;
pub use self::geometry::BLACK_KEY_WIDTH;
pub use self::geometry::is_black_key;
pub use self::geometry::TOP_KEY;
pub use self::geometry::Geom;
pub use self::geometry::Lane;
pub use self::geometry::PITCH_RANGE;
pub use self::geometry::PITCH_STEP;
pub use self::geometry::clamp_pitch_center;
pub use self::geometry::velocity_y;

mod types;
pub use self::types::Tool;
pub use self::types::Overlay;
pub use self::types::NoteEdge;

mod state;
pub use self::state::PianoState;

mod editing;
pub use self::editing::velocity_at;
pub use self::editing::channel;
#[cfg(test)]
pub use self::editing::undo;
pub use self::editing::rescale;
pub use self::editing::add_note;
pub use self::editing::paint_mono;
pub use self::editing::copy_controls;
pub use self::editing::new_type;
pub use self::editing::toggle_new_type;
pub use self::editing::delete;
pub use self::editing::finish_edit;
pub use self::editing::note_at;
pub use self::editing::notes_in;
pub use self::editing::select_range;
pub use self::editing::targets;
pub use self::editing::shift;
pub use self::editing::slice;
pub use self::editing::slice_range;
pub use self::editing::insert_space;
pub use self::editing::delete_space;
pub use self::editing::paste_tick;
pub use self::editing::rotate;
pub use self::editing::paste;
pub use self::editing::center_keys;

mod display;
pub use self::display::open_tick;
pub use self::display::auto_zoom;
pub use self::display::clamp_scroll;
pub use self::display::MIN_ROW;
pub use self::display::MAX_ROW;
pub use self::display::ROW_ZOOM_STEP;
pub use self::display::ROW_ZOOM_PX;
pub use self::display::set_rows;
pub use self::display::zoom_time;
pub use self::display::highlight_spans;
pub use self::display::scale_spans;
pub use self::display::automatic;
pub use self::display::label_root;

pub mod tools;
pub mod menus;

pub mod snap;

pub mod groups;

pub mod scale_snap;

pub mod note_props;

pub mod chord_stamp;

pub mod dialogs;

pub mod chord_tool;
