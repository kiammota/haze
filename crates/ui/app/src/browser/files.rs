use super::*;
use crate::app::State;
use std::path::{Path, PathBuf};
use std::rc::Rc;

impl App {

    /// Sample duration in seconds for the drag placement preview, cached per sample path.
    pub(super) fn sample_drop_secs(&self, path: &str) -> f32 {
        if let Some(play) = self.state.browser_play.as_ref().filter(|p| p.path == path && p.file_secs > 0.0) {
            return play.file_secs;
        }
        let mut cache = self.state.browser_drop_secs.borrow_mut();
        if let Some((cached_path, secs)) = cache.as_ref()
            && cached_path == path
        {
            return *secs;
        }
        let file = crate::plugins::resolve_sample(&self.state.session.settings, path);
        let secs =
            engine::sample::length(std::path::Path::new(&file)).map_or(0.0, |(n, rate)| n as f32 / rate.max(1) as f32);
        *cache = Some((path.to_string(), secs));
        secs
    }

    /// Where `item` would drop if released now, as `browser_drop` goes on to decide: a snapped clip placement
    /// preview on the playlist for clips, the playlist for what becomes a channel, the channel rack's rows, a mixer
    /// slot (the one under the mouse, else the current track's first free one). None: nowhere.
    pub(super) fn drop_target(&self, item: &Item) -> Option<(Win, Rect)> {
        let (x, y) = self.mouse;
        let hit = self.top_hit(x, y)?;
        let win = hit.win?;
        let s = &self.state;
        let grid = self.pl_grid().filter(|g| g.contains(x, y) && win == Win::Playlist);
        let track = grid.map(|grid| {
            let g = pl::PGeom::new(s, grid);
            let t = g.track_at(y);
            let (top, bottom) = (g.y_of(t).max(grid.y), g.y_of(t + 1).min(grid.bottom()));
            Rect::new(grid.x, top, grid.w, (bottom - top).max(0.0))
        });
        let clip_preview = |len_ticks: u32| -> Option<Rect> {
            let grid = grid?;
            let g = pl::PGeom::new(s, grid);
            let t = g.track_at(y);
            let tick = pl::snap_place(s, &g, g.tick_at(x), self.alt);
            playlist_drop_rect_geom(&g, grid, t, tick, Some(len_ticks))
        };
        let rack = (win == Win::ChannelRack).then(|| crate::views::rack::panel(crate::views::rack::rect(s)));
        let slot = || {
            let k = match hit.action {
                Action::Mix(crate::mixer::MHit::SlotName(k) | crate::mixer::MHit::SlotArrow(k)) => k,
                _ => (0..10).find(|&k| crate::edit::mixer::slot_name(&s.session, s.selected_mixer, k).is_none())?,
            };
            let part = |a: Action| self.hits.iter().rev().find(|h| h.action == a).map(|h| h.rect);
            let name = part(Action::Mix(crate::mixer::MHit::SlotName(k)))?;
            let arrow = part(Action::Mix(crate::mixer::MHit::SlotArrow(k)))?;
            Some(arrow.union(&name))
        };
        let r = match item {
            Item::Pattern(n) => {
                let len = crate::edit::playlist::source_len(&s.session, ClipSource::Pattern(*n)).max(1);
                clip_preview(len).or(rack)
            }
            Item::Sample(path) => {
                let ppq = u32::from(s.session.project.ppq.max(1));
                let tempo = s.session.project.tempo.unwrap_or(130.0).max(1.0);
                let secs = self.sample_drop_secs(path);
                let len = if secs > 0.0 {
                    (f64::from(secs) * tempo / 60.0 * f64::from(ppq)).round().max(1.0) as u32
                } else {
                    ppq * 4
                };
                clip_preview(len).or(rack)
            }
            Item::Channel(c) => {
                let ch = s.session.project.channels.get(*c);
                let clip = ch.is_some_and(|ch| matches!(ch.kind, ChannelKind::AudioClip | ChannelKind::Automation));
                let preview = if clip {
                    let idx = ch.map_or(0, |ch| ch.index);
                    let len = crate::edit::playlist::source_len(&s.session, ClipSource::Channel(idx)).max(1);
                    clip_preview(len)
                } else {
                    None
                };
                preview.or(rack)
            }
            Item::Generator(_) => grid.or(rack),
            Item::Param(..) => track,
            Item::Effect(_) => (win == Win::Mixer).then(slot).flatten(),
            Item::Container => match win {
                Win::Mixer => slot(),
                _ => grid.or(rack),
            },
            Item::None | Item::File(_) | Item::History(_) | Item::Preset(_) => None,
        }?;
        Some((win, r))
    }

    /// Release: drop the dragged item on whatever is under the mouse (spec §3).
    pub fn browser_drop(&mut self, item: Item, started: bool) {
        crate::browser_pick::release(&mut self.state, started);
        self.state.browser_drag = None;
        self.state.drag_on = None;
        self.state.drop_on = None;
        self.invalidate();
        if !started {
            return;
        }
        // A preset goes into the plugin under the mouse, or a new instance of its plugin (spec: plugins/presets.md).
        if let Item::Preset(path) = &item {
            self.state.message = crate::presets_ui::dropped(self, std::path::Path::new(path));
            return;
        }
        // Plugin windows float above the main window: a sample released over one goes into that plugin.
        #[cfg(any(windows, target_os = "macos"))]
        if let Item::Sample(path) = &item {
            if self.sample_to_plugin_window(path) {
                return;
            }
        }
        // A single Browser sample dropped on the Playlist or Channel Rack uses the same bounded validator and stable
        // destination capture as a file received from the operating system. Multi-selection keeps its batch path below
        // so all selected files remain one undo operation.
        if let Item::Sample(path) = &item
            && crate::browser_pick::other_samples(&self.state, path).is_empty()
            && let Some(target) = self.file_drop_target()
        {
            self.queue_audio_drop(std::path::PathBuf::from(path), target);
            return;
        }
        let (x, y) = self.mouse;
        let win = self.top_hit(x, y).and_then(|h| h.win);
        let grid = self.pl_grid().filter(|g| g.contains(x, y) && win == Some(Win::Playlist));
        let alt = self.alt;
        let s = &mut self.state;
        // Snapped playlist position under the mouse.
        let spot = grid.map(|grid| {
            let g = pl::PGeom::new(s, grid);
            (g.track_at(y), pl::snap_place(s, &g, g.tick_at(x), alt))
        });
        match item {
            Item::Pattern(n) => {
                if let Some((track, tick)) = spot {
                    pl::snapshot(&mut s.session);
                    s.playlist.source = Some(ClipSource::Pattern(n));
                    s.playlist.picker = PickKind::Pattern;
                    let i = pl::place(s, track, tick);
                    s.playlist.sel = vec![i];
                } else if matches!(win, Some(Win::PianoRoll | Win::ChannelRack)) {
                    s.set_pattern(n);
                }
            }
            Item::Channel(c) => {
                let Some(ch) = s.session.project.channels.get(c) else { return };
                let (kind, index) = (ch.kind, ch.index);
                if let Some((track, tick)) = spot {
                    if matches!(kind, ChannelKind::AudioClip | ChannelKind::Automation) {
                        pl::snapshot(&mut s.session);
                        s.playlist.source = Some(ClipSource::Channel(index));
                        s.playlist.picker =
                            if kind == ChannelKind::AudioClip { PickKind::Audio } else { PickKind::Automation };
                        let i = pl::place(s, track, tick);
                        s.playlist.sel = vec![i];
                    } else {
                        s.message = Some(
                            "Only audio and automation channels go on the arranger; drop a pattern instead".into(),
                        );
                    }
                } else if matches!(win, Some(Win::PianoRoll | Win::ChannelRack)) {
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
                    files
                        .extend(more.iter().enumerate().map(|(k, p)| (p.as_str(), track.saturating_add(k as u16 + 1))));
                    pl::add_audio_clips(s, &files, tick);
                    s.message = Some(match first {
                        true if more.is_empty() => format!("Added audio clip {name}"),
                        true => format!("Added {} audio clips", more.len() + 1),
                        false => format!("Could not read {name} as audio"),
                    });
                } else if win == Some(Win::ChannelRack) {
                    self.sample_to_rack(path, y);
                    for p in more {
                        self.sample_to_rack(p, y);
                    }
                } else if let Some(n) = crate::mixer::slot_drag::strip_at(self, x, y) {
                    // A sampler channel playing into that track (spec: ui/mixer-selection.md §3).
                    self.state.message = crate::mixer::slot_drag::sample_to_strip(self, path, n);
                }
            }
            // As if picked in the F8 menu (spec: ui/plugin-menu.md §5): a new channel at the bottom of the rack.
            Item::Generator(i) => {
                if spot.is_some() || win == Some(Win::ChannelRack) {
                    if let Some(m) = crate::plugin_menu::add_generator(self, i, None) {
                        self.state.message = Some(m);
                    }
                }
            }
            // An effect dropped on the mixer goes into the slot under the mouse, else the current track's first free
            // slot (spec §3).
            Item::Effect(i) => {
                if win == Some(Win::Mixer) {
                    let slot = match self.top_hit(x, y).map(|h| &h.action) {
                        Some(Action::Mix(crate::mixer::MHit::SlotName(k) | crate::mixer::MHit::SlotArrow(k))) => {
                            Some(*k)
                        }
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
                        Some(Action::Mix(crate::mixer::MHit::SlotName(k) | crate::mixer::MHit::SlotArrow(k))) => {
                            Some(*k)
                        }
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
        let Some(row) = view::rows(s).into_iter().nth(i) else { return false };
        select(s, &row.key);
        s.playlist.popup = Some(Popup { x, y, items: row_menu(s, &row), sub: None, scroll: [0; 2] });
        self.invalidate();
        true
    }

    /// Middle click on row `i` (spec §7): selects it, and a sample goes into the selected channel as the row menu's
    /// "Send to selected channel" sends it (§8). Returns whether there was a row.
    pub fn browser_row_middle(&mut self, i: usize) -> bool {
        let s = &mut self.state;
        let Some(row) = view::rows(s).into_iter().nth(i) else { return false };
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
        let row = view::rows(s).into_iter().find(|r| s.browser_sel.as_ref() == Some(&r.key))?;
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
                let Item::Pattern(n) = row.item else { return None };
                s.set_pattern(n);
                return self.pattern_cmd(pc);
            }
            RowCmd::ChannelWindow => {
                let Item::Channel(i) = row.item else { return None };
                if s.session.hosted_rows.contains(&i) {
                    s.session.pending_open = Some(i);
                } else {
                    self.open_channel_window(i);
                }
            }
            RowCmd::Preview => self.preview_sample(&sample?),
            RowCmd::Send => return send_sample(s, &sample?, &row.label),
            RowCmd::NewChannel => self.sample_to_channel(sample?, None),
            RowCmd::OpenFolder => open_folder(&row.path?),
            RowCmd::ShowInFolder => crate::theme_library::show_in_folder(&row.path?),
            // File ▸ Browser extra search folders, the root's Browser name selected for typing.
            RowCmd::Rename => {
                let i = s.browser_folders.iter().position(|f| Some(f) == row.path.as_ref())?;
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
    s.browser_dirs.borrow_mut().insert(dir.to_path_buf(), v.clone());
    v
}
