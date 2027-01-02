// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::app::State;
use std::path::{Path, PathBuf};
use std::rc::Rc;

impl App {
    /// Resolves drop destination rect, semantic status (`Valid`/`Replace`/`Invalid`/`Neutral`), and
    /// target Playlist track row for `item` at the current pointer coordinates.
    pub(crate) fn drop_target_info(
        &self,
        item: &Item,
    ) -> (
        Option<(Win, Rect)>,
        crate::views::drag_preview::DropStatus,
        Option<u16>,
    ) {
        use crate::views::drag_preview::DropStatus;
        let (x, y) = self.mouse;
        let Some(hit) = self.top_hit(x, y) else {
            return (None, DropStatus::Neutral, None);
        };
        let Some(win) = hit.win else {
            return (None, DropStatus::Neutral, None);
        };
        let s = &self.state;
        let clip_preview = |track: u16, tick: f64, len_ticks: u32| -> Option<Rect> {
            let grid = self.pl_grid()?;
            let g = pl::PGeom::new(s, grid);
            playlist_drop_rect_precise(&g, grid, track, tick, Some(len_ticks))
        };
        let multi_clip_preview = |target: pl::PlaylistDrop| -> Option<Rect> {
            let mut r = clip_preview(target.track, target.precise_tick, target.len_ticks)?;
            if s.playlist.pick_sel.len() > 1 && s.playlist.pick_sel.contains(&target.source) {
                let items = crate::views::playlist::pick_items(s);
                let selected = s.playlist.pick_selected_ordered(&items, target.source);
                for (i, &src) in selected.iter().enumerate().skip(1) {
                    let tr = target.track.saturating_add(i as u16);
                    if tr >= pl::TRACKS {
                        break;
                    }
                    let len = pl::source_len(&s.session, src).max(1);
                    if let Some(extra) = clip_preview(tr, target.precise_tick, len) {
                        r = r.union(&extra);
                    }
                }
            }
            Some(r)
        };
        let hovered_pl_track = || {
            let grid = self.pl_grid().filter(|grid| grid.contains(x, y))?;
            let track = pl::PGeom::new(s, grid).track_at(y);
            (track < pl::TRACKS).then_some(track)
        };
        let rack_target = || -> Option<(Rect, DropStatus)> {
            if win != Win::ChannelRack || !matches!(item, Item::Sample(_) | Item::Channel(_)) {
                return None;
            }
            let target =
                crate::views::rack::insertion::at(s, x, y, matches!(item, Item::Sample(_)))?;
            let rect = crate::views::rack::insertion::indicator(s, target)?;
            let status = match target {
                crate::views::rack::insertion::Drop::Replace(_) => DropStatus::Replace,
                crate::views::rack::insertion::Drop::Insert(_) => DropStatus::Valid,
            };
            Some((rect, status))
        };
        let mixer_slot = || -> Option<(Rect, DropStatus)> {
            let n_slots = crate::edit::mixer::track(&s.session, s.selected_mixer)
                .map_or(model::DEFAULT_MIXER_SLOTS, |m| m.slots.len());
            let k = match hit.action {
                Action::Mix(crate::mixer::MHit::SlotName(k) | crate::mixer::MHit::SlotArrow(k)) => {
                    k
                }
                _ => (0..n_slots as u8).find(|&k| {
                    crate::edit::mixer::slot_name(&s.session, s.selected_mixer, k).is_none()
                })?,
            };
            let part = |a: Action| {
                self.hits
                    .iter()
                    .rev()
                    .find(|h| h.action == a)
                    .map(|h| h.rect)
            };
            let name = part(Action::Mix(crate::mixer::MHit::SlotName(k)))?;
            let arrow = part(Action::Mix(crate::mixer::MHit::SlotArrow(k)))?;
            let occupied = crate::edit::mixer::slot_name(&s.session, s.selected_mixer, k).is_some();
            let status = if occupied {
                DropStatus::Replace
            } else {
                DropStatus::Valid
            };
            Some((arrow.union(&name), status))
        };
        let mixer_strip = || -> Option<Rect> {
            let n = crate::mixer::slot_drag::strip_at(self, x, y)?;
            self.hits.iter().rev().find_map(|h| match h.action {
                Action::Mix(crate::mixer::MHit::Strip(idx)) if idx == n => Some(h.rect),
                _ => None,
            })
        };
        let hosted_accepts = |row: usize| -> bool { self.hosted_accepts_file_drop(row) };

        if win == Win::Browser {
            return (None, DropStatus::Neutral, None);
        }

        match item {
            Item::Pattern(_) => {
                if win == Win::Playlist {
                    if let Some(t) = self.playlist_transfer_target(item)
                        && let Some(r) = multi_clip_preview(t)
                    {
                        return (Some((win, r)), DropStatus::Valid, Some(t.track));
                    }
                    let track = hovered_pl_track();
                    let status = if track.is_some() {
                        DropStatus::Invalid
                    } else {
                        DropStatus::Neutral
                    };
                    return (None, status, track);
                }
                if win == Win::PianoRoll {
                    return (Some((win, s.win_rect(win))), DropStatus::Valid, None);
                }
                if win == Win::ChannelRack {
                    return (
                        Some((win, crate::views::rack::panel(crate::views::rack::rect(s)))),
                        DropStatus::Valid,
                        None,
                    );
                }
                (None, DropStatus::Invalid, None)
            }
            Item::Sample(_) => {
                if win == Win::Playlist {
                    if let Some((clip_idx, _)) = self.playlist_replace_clip_target() {
                        let track = pl::clips(&s.session).get(clip_idx).map(|c| c.track);
                        return (None, DropStatus::Replace, track);
                    }
                    if let Some(spot) = self.audio_playlist_spot() {
                        return (None, DropStatus::Valid, Some(spot.track));
                    }
                    let track = hovered_pl_track();
                    let status = if track.is_some() {
                        DropStatus::Invalid
                    } else {
                        DropStatus::Neutral
                    };
                    return (None, status, track);
                }
                if win == Win::ChannelRack {
                    if let Some((r, status)) = rack_target() {
                        return (Some((win, r)), status, None);
                    }
                    return (None, DropStatus::Invalid, None);
                }
                if win == Win::Mixer {
                    if let Some(r) = mixer_strip() {
                        return (Some((win, r)), DropStatus::Valid, None);
                    }
                    return (None, DropStatus::Invalid, None);
                }
                if let Win::Hosted(row) = win {
                    if hosted_accepts(row) {
                        return (Some((win, s.win_area(win))), DropStatus::Replace, None);
                    }
                    return (None, DropStatus::Invalid, None);
                }
                (None, DropStatus::Invalid, None)
            }
            Item::Channel(_) => {
                if win == Win::Playlist {
                    if let Some(t) = self.playlist_transfer_target(item)
                        && let Some(r) = multi_clip_preview(t)
                    {
                        return (Some((win, r)), DropStatus::Valid, Some(t.track));
                    }
                    let track = hovered_pl_track();
                    let status = if track.is_some() {
                        DropStatus::Invalid
                    } else {
                        DropStatus::Neutral
                    };
                    return (None, status, track);
                }
                if win == Win::ChannelRack {
                    if let Some((r, status)) = rack_target() {
                        return (Some((win, r)), status, None);
                    }
                    return (None, DropStatus::Invalid, None);
                }
                if win == Win::PianoRoll {
                    return (Some((win, s.win_rect(win))), DropStatus::Valid, None);
                }
                (None, DropStatus::Invalid, None)
            }
            Item::Generator(_) => {
                if win == Win::Playlist {
                    if let Some(spot) = self.playlist_spot()
                        && let Some(grid) = self.pl_grid()
                    {
                        return (Some((win, grid)), DropStatus::Valid, Some(spot.track));
                    }
                    let track = hovered_pl_track();
                    let status = if track.is_some() {
                        DropStatus::Invalid
                    } else {
                        DropStatus::Neutral
                    };
                    return (None, status, track);
                }
                if win == Win::ChannelRack {
                    return (
                        Some((win, crate::views::rack::panel(crate::views::rack::rect(s)))),
                        DropStatus::Valid,
                        None,
                    );
                }
                (None, DropStatus::Invalid, None)
            }
            Item::Param(key, index) => {
                if win == Win::Playlist {
                    if crate::params_ui::automation(s, *key, *index).is_some()
                        && let Some(t) = self.playlist_spot()
                        && let Some(r) =
                            clip_preview(t.track, f64::from(t.tick), pl::parameter_drop_len(s))
                    {
                        return (Some((win, r)), DropStatus::Valid, Some(t.track));
                    }
                    let track = hovered_pl_track();
                    let status = if track.is_some() {
                        DropStatus::Invalid
                    } else {
                        DropStatus::Neutral
                    };
                    return (None, status, track);
                }
                (None, DropStatus::Invalid, None)
            }
            Item::Effect(_) => {
                if win == Win::Mixer {
                    if let Some((r, status)) = mixer_slot() {
                        return (Some((win, r)), status, None);
                    }
                    return (None, DropStatus::Invalid, None);
                }
                (None, DropStatus::Invalid, None)
            }
            Item::Container => match win {
                Win::Mixer => {
                    if let Some((r, status)) = mixer_slot() {
                        let status = if self.shift && status == DropStatus::Replace {
                            DropStatus::Replace
                        } else {
                            status
                        };
                        return (Some((win, r)), status, None);
                    }
                    (None, DropStatus::Invalid, None)
                }
                Win::ChannelRack => (
                    Some((win, crate::views::rack::panel(crate::views::rack::rect(s)))),
                    DropStatus::Valid,
                    None,
                ),
                Win::Playlist => {
                    if let Some(spot) = self.playlist_spot()
                        && let Some(grid) = self.pl_grid()
                    {
                        return (Some((win, grid)), DropStatus::Valid, Some(spot.track));
                    }
                    let track = hovered_pl_track();
                    let status = if track.is_some() {
                        DropStatus::Invalid
                    } else {
                        DropStatus::Neutral
                    };
                    (None, status, track)
                }
                _ => (None, DropStatus::Invalid, None),
            },
            Item::Preset(_) => {
                if matches!(win, Win::ChannelRack | Win::Mixer | Win::Hosted(_)) {
                    (None, DropStatus::Replace, None)
                } else {
                    (None, DropStatus::Invalid, None)
                }
            }
            Item::None | Item::File(_) | Item::History(_) => (None, DropStatus::Neutral, None),
        }
    }

    /// Release: drop the dragged item on whatever is under the mouse (spec §3).
    pub fn browser_drop(&mut self, item: Item, started: bool) {
        let playlist_target = self.playlist_transfer_target(&item);
        let playlist_spot = if matches!(item, Item::Sample(_)) {
            self.audio_playlist_spot()
        } else {
            self.playlist_spot()
        };
        self.stop_playlist_drag_scroll();
        let release_target = self
            .state
            .drop_on
            .map(|(_, r)| (r.cx(), r.cy()))
            .or_else(|| self.external_drop_preview.as_ref().map(|_| self.mouse));
        let release_win = self.state.drag_on.filter(|&w| self.state.is_detached(w));
        let ghost = self.state.browser_drag.take();
        if matches!(item, Item::Sample(_)) {
            self.cancel_hovered_file();
        }
        crate::browser_pick::release(&mut self.state, started);
        self.state.drag_on = None;
        self.state.drop_on = None;
        self.state.drop_status = Default::default();
        self.state.drop_track = None;
        if started && let Some(ghost) = ghost {
            let cancel = release_target.is_none();
            self.state.motion.get_mut().begin_drag_release(
                ghost,
                release_target,
                release_win,
                cancel,
            );
        } else {
            self.state.motion.get_mut().end_drag();
        }
        self.mark_detached(release_win);
        self.invalidate();
        if !started {
            if let Some(solo) = self.state.playlist.pick_drag_pending_solo.take() {
                self.state.playlist.pick_sel = vec![solo];
                self.state.playlist.pick_anchor = Some(solo);
                self.invalidate();
            }
            return;
        }
        self.state.playlist.pick_drag_pending_solo = None;
        if let Some(target) = playlist_target {
            if self.state.playlist.pick_sel.len() > 1
                && self.state.playlist.pick_sel.contains(&target.source)
            {
                let items = crate::views::playlist::pick_items(&self.state);
                let sources = self
                    .state
                    .playlist
                    .pick_selected_ordered(&items, target.source);
                let spot = pl::PlaylistSpot {
                    track: target.track,
                    tick: target.tick,
                    precise_tick: target.precise_tick,
                };
                pl::commit_transfer_many(&mut self.state, &sources, spot);
            } else {
                pl::commit_transfer(&mut self.state, target);
            }
            return;
        }
        // A preset goes into the plugin under the mouse, or a new instance of its plugin (spec: plugins/presets.md).
        if let Item::Preset(path) = &item {
            self.state.message = crate::presets_ui::dropped(self, std::path::Path::new(path));
            return;
        }
        // Plugin windows float above the main window: a sample released over one goes into that plugin.
        #[cfg(any(windows, target_os = "macos"))]
        if let Item::Sample(path) = &item
            && self.sample_to_plugin_window(path)
        {
            return;
        }
        // A single Browser sample dropped on the Playlist or Channel Rack uses the same bounded validator and stable
        // destination capture as a file received from the operating system. Multi-selection keeps its batch path below
        // so all selected files remain one undo operation.
        if let Item::Sample(path) = &item
            && crate::browser_pick::other_samples(&self.state, path).is_empty()
            && let Some(target) = self.file_drop_target()
        {
            let path = crate::plugins::resolve_sample(&self.state.session.settings, path);
            self.queue_audio_drop(std::path::PathBuf::from(path), target);
            return;
        }
        let (x, y) = self.mouse;
        let win = self.top_hit(x, y).and_then(|h| h.win);
        let s = &mut self.state;
        let spot = playlist_spot.map(|p| (p.track, p.tick));
        match item {
            Item::Pattern(n) => {
                if matches!(win, Some(Win::PianoRoll | Win::ChannelRack)) {
                    s.set_pattern(n);
                } else if spot.is_some() {
                    s.message = Some("This pattern cannot be placed on the selected track".into());
                }
            }
            Item::Channel(c) => {
                let Some(ch) = s.session.project.channels.get(c) else {
                    return;
                };
                let kind = ch.kind;
                if spot.is_some() {
                    s.message = Some(
                        if matches!(kind, ChannelKind::AudioClip | ChannelKind::Automation) {
                            "This clip cannot be placed on the selected track".into()
                        } else {
                            "Only audio and automation channels go on the arranger; drop a pattern instead".into()
                        },
                    );
                } else if win == Some(Win::ChannelRack) {
                    if let Some(crate::views::rack::insertion::Drop::Insert(pos)) =
                        crate::views::rack::insertion::at(s, x, y, false)
                    {
                        if let Some(e) = crate::rack::move_to(s, c, pos) {
                            s.message = Some(e);
                        } else {
                            s.selected_channel = pos.saturating_sub(usize::from(c < pos));
                            s.rack.select_only(s.selected_channel);
                        }
                    }
                } else if win == Some(Win::PianoRoll) {
                    s.selected_channel = c;
                    s.rack.select_only(c);
                }
            }
            Item::Sample(path) => {
                // The other selected samples go along: each on the next track down, or as the next channel (spec §12).
                let more = crate::browser_pick::other_samples(s, &path);
                if let Some((track, tick)) = spot {
                    let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
                    let first = s.session.samples.wave(&s.session.settings, &path).is_some();
                    // All of them one undo step.
                    let mut files = vec![(path.as_str(), track)];
                    files.extend(
                        more.iter()
                            .enumerate()
                            .map(|(k, p)| (p.as_str(), track.saturating_add(k as u16 + 1))),
                    );
                    pl::add_audio_clips(s, &files, tick);
                    s.message = Some(match first {
                        true if more.is_empty() => format!("Added audio clip {name}"),
                        true => format!("Added {} audio clips", more.len() + 1),
                        false => format!("Could not read {name} as audio"),
                    });
                } else if win == Some(Win::ChannelRack) {
                    // A highlighted sampler receives the first file, followed by the rest in order.
                    use crate::views::rack::insertion::Drop;
                    match crate::views::rack::insertion::at(s, x, y, true) {
                        Some(Drop::Replace(row)) => {
                            self.sample_to_channel_at(path, Some(row), None);
                            for (i, p) in more.into_iter().enumerate() {
                                self.sample_to_channel_at(p, None, Some(row + 1 + i));
                            }
                        }
                        Some(Drop::Insert(pos)) => {
                            for (i, p) in std::iter::once(path).chain(more).enumerate() {
                                self.sample_to_channel_at(p, None, Some(pos + i));
                            }
                        }
                        None => {}
                    }
                } else if let Some(n) = crate::mixer::slot_drag::strip_at(self, x, y) {
                    // A sampler channel playing into that track (spec: ui/mixer-selection.md §3).
                    self.state.message = crate::mixer::slot_drag::sample_to_strip(self, path, n);
                }
            }
            // As if picked in the F8 menu (spec: ui/plugin-menu.md §5): a new channel at the bottom of the rack.
            Item::Generator(i) => {
                if (spot.is_some() || win == Some(Win::ChannelRack))
                    && let Some(m) = crate::plugin_menu::add_generator(self, i, None)
                {
                    self.state.message = Some(m);
                }
            }
            // An effect dropped on the mixer goes into the slot under the mouse, else the current track's first free
            // slot (spec §3).
            Item::Effect(i) => {
                if win == Some(Win::Mixer) {
                    let slot = match self.top_hit(x, y).map(|h| &h.action) {
                        Some(Action::Mix(
                            crate::mixer::MHit::SlotName(k) | crate::mixer::MHit::SlotArrow(k),
                        )) => Some(*k),
                        _ => None,
                    };
                    if let Some(m) = crate::plugin_menu::add_effect(self, i, slot) {
                        self.state.message = Some(m);
                    }
                }
            }
            Item::Param(key, index) => {
                if let Some((track, tick)) = spot {
                    let msg = self.params_drop(key, index, track, tick);
                    self.state.message = msg;
                }
            }
            // The container (Haze's Patcher): Shift+dropped on a slot or channel it wraps the plugin there, as
            // the menus' Wrap in container; dropped without Shift it goes there as an effect or a generator would
            // (spec: plugins/patcher/README.md §3.3 "Shift+drop").
            Item::Container => {
                let shift = self.shift;
                let msg = if win == Some(Win::Mixer) {
                    let slot = match self.top_hit(x, y).map(|h| &h.action) {
                        Some(Action::Mix(
                            crate::mixer::MHit::SlotName(k) | crate::mixer::MHit::SlotArrow(k),
                        )) => Some(*k),
                        _ => None,
                    };
                    self.drop_container_on_slot(slot, shift)
                } else if win == Some(Win::ChannelRack) {
                    let row = crate::views::rack::row_at(&self.state, y);
                    self.drop_container_on_rack(row, shift)
                } else if spot.is_some() {
                    self.drop_container_on_rack(None, false)
                } else {
                    None
                };
                if let Some(m) = msg {
                    self.state.message = Some(m);
                }
            }
            Item::None | Item::File(_) | Item::History(_) | Item::Preset(_) => {}
        }
    }

    /// A folder dropped on the window becomes an All-tab root, opened and selected (spec §6).
    pub fn add_browser_folder(&mut self, path: std::path::PathBuf) {
        let s = &mut self.state;
        if !s.browser_folders.contains(&path) {
            s.browser_folders.push(path.clone());
            save_folders(s);
        }
        s.browser_tab = 0;
        clear_search(s);
        let key = view::disk_key(&path);
        s.browser_open.insert(key.clone());
        select(s, &key);
        reveal(s);
        s.message = Some(format!("Browser: added {}", path.display()));
        self.invalidate();
    }

    /// Right click on row `i` (spec §8): selects it and opens its menu at the mouse; returns whether there was a row.
    pub fn browser_row_menu(&mut self, i: usize, x: f32, y: f32) -> bool {
        let s = &mut self.state;
        let Some(row) = view::rows(s).into_iter().nth(i) else {
            return false;
        };
        select(s, &row.key);
        s.playlist.popup = Some(Popup {
            x,
            y,
            items: row_menu(s, &row),
            sub: None,
            scroll: [0; 2],
        });
        self.invalidate();
        true
    }

    /// Middle click on row `i` (spec §7): selects it, and a sample goes into the selected channel as the row menu's
    /// "Send to selected channel" sends it (§8). Returns whether there was a row.
    pub fn browser_row_middle(&mut self, i: usize) -> bool {
        let s = &mut self.state;
        let Some(row) = view::rows(s).into_iter().nth(i) else {
            return false;
        };
        select(s, &row.key);
        if let Item::Sample(path) = &row.item {
            s.message = send_sample(s, path, &row.label);
        } else if let Some(path) = crate::browser_pick::openable(&row) {
            // The manual's middle click opens a project (spec §12).
            self.browser_open_file(path);
        }
        self.invalidate();
        true
    }

    /// A row menu command on the selected row (spec §8); returns a message.
    pub(super) fn browser_row_cmd(&mut self, c: RowCmd) -> Option<String> {
        let s = &mut self.state;
        let row = view::rows(s)
            .into_iter()
            .find(|r| s.browser_sel.as_ref() == Some(&r.key))?;
        let sample = match &row.item {
            Item::Sample(p) => Some(p.clone()),
            _ => None,
        };
        match c {
            RowCmd::Toggle => {
                if !s.browser_open.remove(&row.key) {
                    s.browser_open.insert(row.key);
                }
                s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
            }
            // What a click on the row does, without the click's open / close.
            RowCmd::Activate => match row.item {
                Item::Pattern(n) => s.set_pattern(n),
                Item::Channel(c) => {
                    s.selected_channel = c;
                    s.rack.select_only(c);
                }
                Item::History(e) => return crate::history_ui::go_to(s, e),
                _ => {}
            },
            RowCmd::Pattern(pc) => {
                let Item::Pattern(n) = row.item else {
                    return None;
                };
                s.set_pattern(n);
                return self.pattern_cmd(pc);
            }
            RowCmd::ChannelWindow => {
                let Item::Channel(i) = row.item else {
                    return None;
                };
                if s.session.hosted_rows.contains(&i) {
                    s.session.pending_open = Some(i);
                } else {
                    self.open_channel_window(i);
                }
            }
            RowCmd::Preview => self.preview_sample_full(&sample?),
            RowCmd::Send => return send_sample(s, &sample?, &row.label),
            RowCmd::NewChannel => self.sample_to_channel(sample?, None),
            RowCmd::OpenFolder => open_folder(&row.path?),
            RowCmd::ShowInFolder => crate::theme_library::show_in_folder(&row.path?),
            // File ▸ Browser extra search folders, the root's Browser name selected for typing.
            RowCmd::Rename => {
                let i = s
                    .browser_folders
                    .iter()
                    .position(|f| Some(f) == row.path.as_ref())?;
                self.open_settings(crate::views::settings::FILE);
                self.search_folder_cell(i, crate::search_folders::Col::Name);
            }
            RowCmd::Remove => return Some(remove_root(s, &row.path?)),
            RowCmd::Favorite => return self.toggle_favorite(&row),
            RowCmd::OpenFile => self.browser_open_file(crate::browser_pick::openable(&row)?),
        }
        None
    }
}

/// One directory entry of a dropped folder (spec §6).
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
    /// When the file was made: Sort files by ▸ Date (`crate::browser_pick`).
    pub created: Option<std::time::SystemTime>,
}

/// The listing of `dir`: subfolders, then files, each sorted by name, hidden/system entries left out
/// (spec §6). Cached until the structure is reread (Ctrl+R).
pub fn list_dir(s: &State, dir: &Path) -> Rc<Vec<Entry>> {
    if let Some(v) = s.browser_dirs.borrow().get(dir) {
        return v.clone();
    }
    let mut v: Vec<Entry> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let md = crate::browser_index::listed_metadata(&e)?;
                    let name = e.file_name().to_string_lossy().into_owned();
                    Some(Entry {
                        name,
                        path: e.path(),
                        dir: md.is_dir(),
                        size: md.len(),
                        modified: md.modified().ok(),
                        created: md.created().ok(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    crate::browser_pick::sort(s, &mut v);
    let v = Rc::new(v);
    s.browser_dirs
        .borrow_mut()
        .insert(dir.to_path_buf(), v.clone());
    v
}
