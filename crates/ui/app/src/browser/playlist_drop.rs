// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Adapt Browser and picker rows to Playlist transfers.

use model::{ChannelKind, ClipSource};

use crate::app::{App, Drag, Win};
use crate::playlist as pl;
use crate::views::browser::Item;

impl App {
    /// Arm a picker row for the same transfer used by Browser rows, with FL Studio-style multi-selection
    /// (Click: single, Ctrl+click: toggle, Shift+click: range) across all 3 Picker Panel tabs.
    pub(crate) fn picker_transfer(&mut self, source: ClipSource) {
        let items = crate::views::playlist::pick_items(&self.state);
        let cur = pl::source(&self.state);
        if self.shift {
            let anchor = self.state.playlist.pick_anchor.unwrap_or(cur);
            if let (Some(a), Some(b)) = (
                items.iter().position(|&x| x == anchor),
                items.iter().position(|&x| x == source),
            ) {
                self.state.playlist.pick_sel = items[a.min(b)..=a.max(b)].to_vec();
            } else {
                self.state.playlist.pick_sel = vec![source];
                self.state.playlist.pick_anchor = Some(source);
            }
            self.state.playlist.pick_drag_pending_solo = None;
            pl::pick_source(&mut self.state, source);
        } else if self.ctrl {
            if self.state.playlist.pick_sel.is_empty() {
                self.state.playlist.pick_sel.push(cur);
            }
            if let Some(pos) = self
                .state
                .playlist
                .pick_sel
                .iter()
                .position(|&x| x == source)
            {
                if self.state.playlist.pick_sel.len() > 1 {
                    self.state.playlist.pick_sel.remove(pos);
                }
            } else {
                self.state.playlist.pick_sel.push(source);
            }
            self.state.playlist.pick_anchor = Some(source);
            self.state.playlist.pick_drag_pending_solo = None;
            pl::pick_source(&mut self.state, source);
        } else if self.state.playlist.pick_sel.len() > 1
            && self.state.playlist.pick_sel.contains(&source)
        {
            // Keep multi-selection intact so dragging immediately drags all selected items; collapse on click-release.
            self.state.playlist.pick_drag_pending_solo = Some(source);
            pl::pick_source(&mut self.state, source);
        } else {
            self.state.playlist.pick_sel = vec![source];
            self.state.playlist.pick_anchor = Some(source);
            self.state.playlist.pick_drag_pending_solo = None;
            pl::pick_source(&mut self.state, source);
        }
        self.invalidate();
        let item = match source {
            ClipSource::Pattern(number) => Item::Pattern(number),
            ClipSource::Channel(index) => {
                let Some(row) = self
                    .state
                    .session
                    .project
                    .channels
                    .iter()
                    .position(|c| c.index == index)
                else {
                    return;
                };
                Item::Channel(row)
            }
        };
        let selected = self.state.playlist.pick_selected_ordered(&items, source);
        let base_name = pl::source_name(&self.state.session, source);
        let label = if selected.len() > 1 {
            format!("{base_name} (+{} more)", selected.len() - 1)
        } else {
            base_name
        };
        self.drag = Some(Drag::Transfer {
            item,
            label,
            m0: self.mouse,
            started: false,
        });
    }

    /// Resolve only the unobscured grid. The Playlist owns snapping and destination rules.
    pub(crate) fn playlist_spot(&self) -> Option<pl::PlaylistSpot> {
        let (x, y) = self.mouse;
        if self.top_hit(x, y)?.win != Some(Win::Playlist) {
            return None;
        }
        pl::PlaylistSpot::at(&self.state, self.pl_grid()?, x, y, self.alt)
    }

    pub(crate) fn audio_playlist_spot(&self) -> Option<pl::PlaylistSpot> {
        pl::audio_spot(&self.state, self.playlist_spot()?)
    }

    /// Convert a list item to a project source before resolving its Playlist destination.
    pub(crate) fn playlist_transfer_target(&self, item: &Item) -> Option<pl::PlaylistDrop> {
        let source = match item {
            Item::Pattern(number) => ClipSource::Pattern(*number),
            Item::Channel(row) => {
                let channel = self.state.session.project.channels.get(*row)?;
                if !matches!(
                    channel.kind,
                    ChannelKind::AudioClip | ChannelKind::Automation
                ) {
                    return None;
                }
                ClipSource::Channel(channel.index)
            }
            _ => return None,
        };
        pl::PlaylistDrop::resolve(&self.state, source, self.playlist_spot()?)
    }
}
