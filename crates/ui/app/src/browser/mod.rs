// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Browser behaviour: tabs, tree open/close, selection, scrolling and drag and drop into the project, favorites, the
//! folder index, and the menu bar's ways in.
// spec: ui/browser.md, ui/browser-commands.md

use model::ChannelKind;
use ui::Rect;

use crate::app::{Action, App, Drag, Win};
use crate::playlist::{Cmd, Mark, PItem, Popup};
use crate::playlist as pl;
use crate::views::browser as view;

pub use crate::line_edit::{
    byte_at as search_byte_at, char_len as search_char_len, insert_text as insert_search_text,
    selection as search_selection, word_bounds,
};
#[cfg(test)]
mod tests;

mod navigation;
use self::navigation::*;
pub use self::navigation::load_opts;
pub use self::navigation::load_width;
pub use self::navigation::save_width;
pub use self::navigation::load_favs;
pub use self::navigation::index_roots;
pub use self::navigation::load_folders;
pub use self::navigation::load_names;
pub use self::navigation::save_folders;

pub(crate) mod row_model;
pub use self::row_model::*;

pub(crate) mod tree;
pub use self::tree::*;

mod state;
pub use self::state::Play;
pub use self::state::Fav;
pub use self::state::{default_open, Marquee};

mod integration;

mod types;
pub use self::types::Jump;
pub use self::types::BCmd;
pub use self::types::RowCmd;

mod menus;
use self::menus::*;
pub use self::menus::row_menu;

mod interaction;
use self::interaction::*;
pub use self::interaction::autohide_move;
pub use self::interaction::options_menu;
pub use self::interaction::select;
pub use self::interaction::show_history;
pub use self::interaction::reveal;
pub use self::interaction::DROP_PREVIEW_MIN_W;
pub use self::interaction::DROP_PREVIEW_MAX_W;
pub use self::interaction::playlist_drop_rect_geom;
pub use self::interaction::playlist_drop_rect_precise;
pub use self::interaction::clear_search;
pub use self::interaction::search_hit_char;

mod preview;

mod input;

mod files;
pub use self::files::{list_dir, Entry};

pub(crate) mod playlist_drop;

pub mod pick;
pub mod index;
