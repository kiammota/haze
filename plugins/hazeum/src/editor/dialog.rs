// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! In-editor file picker. It owns its paths and input state and never opens a
//! system dialog or starts a worker that could outlive the plugin.

use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use theme::Palette;
use ui::{Canvas, Font, Rect};

use super::{AUDIO_EXTENSIONS, FileRequest};

const MAX_ENTRIES: usize = 2048;
const MAX_SCAN: usize = 16384;
const MAX_PATH: usize = 4096;
const MAX_NAME: usize = 255;
const ROW: f32 = 23.0;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Action {
    None,
    Choose { path: PathBuf, replace: bool },
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Audio,
    Sample,
    OpenPreset,
    SavePreset,
}

impl Kind {
    fn accepts(self, path: &Path) -> bool {
        let Some(extension) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        match self {
            Self::Audio | Self::Sample => AUDIO_EXTENSIONS
                .iter()
                .any(|ext| extension.eq_ignore_ascii_case(ext)),
            Self::OpenPreset | Self::SavePreset => extension.eq_ignore_ascii_case("hzum"),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Audio => "Import wavetable",
            Self::Sample => "Import sample",
            Self::OpenPreset => "Open Hazeum presets",
            Self::SavePreset => "Save Hazeum preset",
        }
    }

    fn verb(self) -> &'static str {
        if self == Self::SavePreset {
            "Save"
        } else {
            "Open"
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Focus {
    Path,
    Name,
    List,
}

#[derive(Default)]
struct Field {
    text: String,
    cursor: usize,
    anchor: Option<usize>,
}

impl Field {
    fn set(&mut self, text: String) {
        self.cursor = text.chars().count();
        self.text = text;
        self.anchor = None;
    }

    fn selection(&self) -> Option<Range<usize>> {
        let anchor = self.anchor?;
        (anchor != self.cursor).then(|| anchor.min(self.cursor)..anchor.max(self.cursor))
    }

    fn byte(&self, character: usize) -> usize {
        self.text
            .char_indices()
            .nth(character)
            .map_or(self.text.len(), |(i, _)| i)
    }

    fn prefix(&self, character: usize) -> &str {
        &self.text[..self.byte(character)]
    }

    fn remove(&mut self, range: Range<usize>) {
        let bytes = self.byte(range.start)..self.byte(range.end);
        self.text.replace_range(bytes, "");
        self.cursor = range.start;
        self.anchor = None;
    }

    fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.text.chars().count();
    }

    /// Returns true when the text itself changed.
    fn key(&mut self, sym: u32, character: Option<char>, ctrl: bool, limit: usize) -> bool {
        let len = self.text.chars().count();
        if ctrl && (matches!(character, Some('a' | 'A')) || matches!(sym, 0x41 | 0x61)) {
            self.select_all();
            return false;
        }
        match sym {
            0xff50 => {
                self.cursor = 0;
                self.anchor = None;
            }
            0xff57 => {
                self.cursor = len;
                self.anchor = None;
            }
            0xff51 => {
                self.cursor = self
                    .selection()
                    .map_or_else(|| self.cursor.saturating_sub(1), |r| r.start);
                self.anchor = None;
            }
            0xff53 => {
                self.cursor = self
                    .selection()
                    .map_or_else(|| (self.cursor + 1).min(len), |r| r.end);
                self.anchor = None;
            }
            0xff08 | 0xffff => {
                if let Some(range) = self.selection() {
                    self.remove(range);
                    return true;
                }
                let range = if sym == 0xff08 && self.cursor > 0 {
                    self.cursor - 1..self.cursor
                } else if sym == 0xffff && self.cursor < len {
                    self.cursor..self.cursor + 1
                } else {
                    return false;
                };
                self.remove(range);
                return true;
            }
            _ if !ctrl => {
                if let Some(ch) = character.filter(|ch| !ch.is_control()) {
                    if let Some(range) = self.selection() {
                        self.remove(range);
                    }
                    if self.text.chars().count() < limit {
                        self.text.insert(self.byte(self.cursor), ch);
                        self.cursor += 1;
                        self.anchor = None;
                        return true;
                    }
                }
            }
            _ => (),
        }
        false
    }
}

struct Entry {
    name: String,
    path: PathBuf,
    directory: bool,
    sort_name: String,
}

#[derive(Clone, Copy)]
struct Layout {
    path: Rect,
    up: Rect,
    list: Rect,
    scrollbar: Rect,
    name: Rect,
    status: Rect,
    accept: Rect,
    cancel: Rect,
    confirmation: Rect,
    replace: Rect,
    keep: Rect,
}

impl Layout {
    fn new(r: Rect) -> Self {
        let x = r.x + 12.0;
        let width = (r.w - 24.0).max(0.0);
        let path = Rect::new(x + 45.0, r.y + 42.0, (width - 82.0).max(0.0), 30.0);
        let up = Rect::new(path.right() + 4.0, path.y, 33.0, 30.0);
        let list = Rect::new(
            x,
            r.y + 82.0,
            (width - 13.0).max(0.0),
            (r.h - 190.0).max(0.0),
        );
        let scrollbar = Rect::new(list.right() + 2.0, list.y, 11.0, list.h);
        let name = Rect::new(x + 45.0, r.bottom() - 98.0, (width - 45.0).max(0.0), 30.0);
        let status = Rect::new(x, r.bottom() - 64.0, width, 23.0);
        let accept = Rect::new(r.right() - 100.0, r.bottom() - 36.0, 88.0, 26.0);
        let cancel = Rect::new(accept.x - 92.0, accept.y, 84.0, 26.0);
        let confirmation = Rect::new(r.cx() - 160.0, r.cy() - 60.0, 320.0, 120.0);
        let replace = Rect::new(
            confirmation.right() - 101.0,
            confirmation.bottom() - 36.0,
            88.0,
            25.0,
        );
        let keep = Rect::new(replace.x - 83.0, replace.y, 76.0, 25.0);
        Self {
            path,
            up,
            list,
            scrollbar,
            name,
            status,
            accept,
            cancel,
            confirmation,
            replace,
            keep,
        }
    }

    fn rows(self) -> usize {
        (self.list.h / ROW).floor().max(1.0) as usize
    }
}

/// File selection is local to the editor. The caller retains its request and
/// handles a `Choose` action after the picker has been closed.
pub(super) struct Dialog {
    kind: Kind,
    directory: PathBuf,
    entries: Vec<Entry>,
    path: Field,
    name: Field,
    focus: Focus,
    selected: Option<usize>,
    scroll: usize,
    status: String,
    confirm: Option<PathBuf>,
    revision: u64,
}

impl Dialog {
    pub(super) fn new(request: &FileRequest, initial: Option<&Path>) -> Self {
        let kind = match request {
            FileRequest::Audio { .. } => Kind::Audio,
            FileRequest::Source { .. } => Kind::Sample,
            FileRequest::PresetOpen => Kind::OpenPreset,
            FileRequest::PresetSave | FileRequest::PresetExport(_) => Kind::SavePreset,
        };
        let home =
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        let current = std::env::current_dir().ok();
        let directory = initial
            .filter(|p| p.is_dir())
            .map(Path::to_path_buf)
            .or(home.filter(|p| p.is_dir()))
            .or(current)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut dialog = Self {
            kind,
            directory: directory.clone(),
            entries: Vec::new(),
            path: Field::default(),
            name: Field::default(),
            focus: if kind == Kind::SavePreset {
                Focus::Name
            } else {
                Focus::List
            },
            selected: None,
            scroll: 0,
            status: String::new(),
            confirm: None,
            revision: 0,
        };
        dialog.path.set(directory.to_string_lossy().into_owned());
        if kind == Kind::SavePreset {
            dialog.name.set("Hazeum Preset.hzum".into());
            dialog.name.select_all();
        }
        dialog.navigate(&directory);
        if kind == Kind::SavePreset {
            dialog.focus = Focus::Name;
        }
        dialog
    }

    pub(super) fn directory(&self) -> &Path {
        &self.directory
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn resolve(&self, text: &str) -> PathBuf {
        let path = Path::new(text);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.directory.join(path)
        }
    }

    /// A failed navigation leaves the current listing and directory intact.
    fn navigate(&mut self, path: &Path) {
        let resolved = match fs::canonicalize(path) {
            Ok(path) => path,
            Err(error) => {
                self.status = format!("Cannot open folder: {error}");
                self.touch();
                return;
            }
        };
        let listing = match fs::read_dir(&resolved) {
            Ok(listing) => listing,
            Err(error) => {
                self.status = format!("Cannot read folder: {error}");
                self.touch();
                return;
            }
        };
        let mut entries = Vec::new();
        let mut truncated = false;
        for (index, entry) in listing.enumerate() {
            if index >= MAX_SCAN {
                truncated = true;
                break;
            }
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let directory = if file_type.is_symlink() {
                path.is_dir()
            } else {
                file_type.is_dir()
            };
            if !directory && !self.kind.accepts(&path) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            entries.push(Entry {
                sort_name: name.to_lowercase(),
                name,
                path,
                directory,
            });
        }
        entries.sort_by(|a, b| {
            b.directory
                .cmp(&a.directory)
                .then_with(|| a.sort_name.cmp(&b.sort_name))
                .then_with(|| a.name.cmp(&b.name))
        });
        if entries.len() > MAX_ENTRIES {
            entries.truncate(MAX_ENTRIES);
            truncated = true;
        }
        self.directory = resolved;
        self.path.set(self.directory.to_string_lossy().into_owned());
        self.entries = entries;
        self.selected = None;
        self.scroll = 0;
        if self.kind != Kind::SavePreset {
            self.name.set(String::new());
        }
        self.status = if truncated {
            "Folder listing is limited. Enter a path to open another folder.".into()
        } else {
            String::new()
        };
        self.focus = Focus::List;
        self.touch();
    }

    fn select(&mut self, index: usize, rows: usize) {
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        self.selected = Some(index);
        if !entry.directory {
            self.name.set(entry.name.clone());
        }
        self.focus = Focus::List;
        if index < self.scroll {
            self.scroll = index;
        } else if index >= self.scroll + rows {
            self.scroll = index + 1 - rows;
        }
        self.touch();
    }

    fn choose(&mut self) -> Action {
        if self.focus == Focus::Path && self.path.text != self.directory.to_string_lossy() {
            let path = self.resolve(&self.path.text);
            self.navigate(&path);
            return Action::None;
        }
        if let Some(entry) = self.selected.and_then(|index| self.entries.get(index))
            && entry.directory
        {
            let path = entry.path.clone();
            self.navigate(&path);
            return Action::None;
        }
        if self.name.text.trim().is_empty() {
            self.status = "Enter a file name.".into();
            self.touch();
            return Action::None;
        }
        // Keep the original OS string for a selected entry, including non-UTF-8 names.
        let mut path = self
            .selected
            .and_then(|index| self.entries.get(index))
            .filter(|entry| entry.name == self.name.text)
            .map_or_else(|| self.resolve(&self.name.text), |entry| entry.path.clone());
        if path.is_dir() {
            self.navigate(&path);
            return Action::None;
        }
        if self.kind == Kind::SavePreset && path.extension().is_none() {
            path.set_extension("hzum");
        }
        if !self.kind.accepts(&path) {
            self.status = if self.kind == Kind::Audio {
                "Choose a supported audio file.".into()
            } else {
                "Choose a .hzum file.".into()
            };
            self.touch();
            return Action::None;
        }
        match fs::metadata(&path) {
            Ok(metadata) if metadata.is_file() => {
                if self.kind == Kind::SavePreset {
                    self.confirm = Some(path);
                    self.touch();
                    Action::None
                } else {
                    Action::Choose {
                        path,
                        replace: false,
                    }
                }
            }
            Ok(_) => {
                self.status = "The selected path is not a regular file.".into();
                self.touch();
                Action::None
            }
            Err(error)
                if error.kind() == io::ErrorKind::NotFound && self.kind == Kind::SavePreset =>
            {
                if path.parent().is_some_and(|parent| parent.is_dir()) && path.file_name().is_some()
                {
                    Action::Choose {
                        path,
                        replace: false,
                    }
                } else {
                    self.status = "The destination folder does not exist.".into();
                    self.touch();
                    Action::None
                }
            }
            Err(error) => {
                self.status = format!("Cannot access file: {error}");
                self.touch();
                Action::None
            }
        }
    }

    pub(super) fn down(&mut self, bounds: Rect, x: f32, y: f32, double: bool) -> Action {
        let layout = Layout::new(bounds);
        if let Some(path) = &self.confirm {
            if layout.replace.contains(x, y) {
                return Action::Choose {
                    path: path.clone(),
                    replace: true,
                };
            }
            if layout.keep.contains(x, y) {
                self.confirm = None;
                self.touch();
            }
            return Action::None;
        }
        if layout.cancel.contains(x, y) {
            return Action::Cancel;
        }
        if layout.accept.contains(x, y) {
            return self.choose();
        }
        if layout.up.contains(x, y) {
            if let Some(parent) = self.directory.parent().map(Path::to_path_buf) {
                self.navigate(&parent);
            }
            return Action::None;
        }
        if layout.path.contains(x, y) || layout.name.contains(x, y) {
            let focus = if layout.path.contains(x, y) {
                Focus::Path
            } else {
                Focus::Name
            };
            let field = if focus == Focus::Path {
                &mut self.path
            } else {
                &mut self.name
            };
            if self.focus != focus || double {
                field.select_all();
            } else {
                let rect = if focus == Focus::Path {
                    layout.path
                } else {
                    layout.name
                };
                field.cursor =
                    (((x - rect.x - 7.0).max(0.0) / 7.0) as usize).min(field.text.chars().count());
                field.anchor = None;
            }
            self.focus = focus;
            self.touch();
            return Action::None;
        }
        if layout.list.contains(x, y) {
            let index = self.scroll + ((y - layout.list.y) / ROW) as usize;
            if index < self.entries.len() {
                self.select(index, layout.rows());
                if double {
                    return self.choose();
                }
            } else {
                self.focus = Focus::List;
                self.touch();
            }
        } else if layout.scrollbar.contains(x, y) && self.entries.len() > layout.rows() {
            let position = ((y - layout.scrollbar.y) / layout.scrollbar.h.max(1.0)).clamp(0.0, 1.0);
            self.scroll = (position * (self.entries.len() - layout.rows()) as f32).round() as usize;
            self.touch();
        }
        Action::None
    }

    pub(super) fn wheel(&mut self, bounds: Rect, x: f32, y: f32, delta: f32) {
        let layout = Layout::new(bounds);
        if !delta.is_finite()
            || delta == 0.0
            || !(layout.list.contains(x, y) || layout.scrollbar.contains(x, y))
        {
            return;
        }
        let steps = (delta.abs().ceil() as usize).clamp(1, 16) * 3;
        let max = self.entries.len().saturating_sub(layout.rows());
        self.scroll = if delta > 0.0 {
            self.scroll.saturating_sub(steps)
        } else {
            self.scroll.saturating_add(steps).min(max)
        };
        self.touch();
    }

    pub(super) fn key(
        &mut self,
        bounds: Rect,
        sym: u32,
        character: Option<char>,
        ctrl: bool,
    ) -> Action {
        if self.confirm.is_some() {
            return match sym {
                0xff1b => {
                    self.confirm = None;
                    self.touch();
                    Action::None
                }
                0xff0d | 0xff8d => Action::Choose {
                    path: self.confirm.clone().expect("confirmation exists"),
                    replace: true,
                },
                _ => Action::None,
            };
        }
        match sym {
            0xff1b => return Action::Cancel,
            0xff09 => {
                self.focus = match self.focus {
                    Focus::Path => Focus::List,
                    Focus::List => Focus::Name,
                    Focus::Name => Focus::Path,
                };
                self.touch();
                return Action::None;
            }
            0xff0d | 0xff8d if self.focus == Focus::Path => {
                let path = self.resolve(&self.path.text);
                self.navigate(&path);
                return Action::None;
            }
            0xff0d | 0xff8d => return self.choose(),
            _ => (),
        }
        if self.focus == Focus::List {
            let rows = Layout::new(bounds).rows();
            let index = match sym {
                0xff52 => Some(self.selected.unwrap_or(0).saturating_sub(1)),
                0xff54 => Some(self.selected.map_or(0, |i| i.saturating_add(1))),
                0xff50 => Some(0),
                0xff57 => Some(self.entries.len().saturating_sub(1)),
                _ => None,
            };
            if let Some(index) = index.filter(|_| !self.entries.is_empty()) {
                self.select(index.min(self.entries.len() - 1), rows);
            }
            return Action::None;
        }
        let changed = match self.focus {
            Focus::Path => self.path.key(sym, character, ctrl, MAX_PATH),
            Focus::Name => self.name.key(sym, character, ctrl, MAX_NAME),
            Focus::List => false,
        };
        if changed && self.focus == Focus::Name {
            self.selected = None;
        }
        self.touch();
        Action::None
    }

    fn field(c: &mut Canvas, t: &Palette, rect: Rect, field: &Field, focused: bool) {
        c.fill_rrect(
            rect,
            4.0,
            if focused { t.accent_dim } else { t.window_body },
        );
        let inner = rect.inset(4.0);
        let font = Font::new(12);
        let caret = c.text_width(font, field.prefix(field.cursor));
        let offset = (caret - (inner.w - 4.0).max(0.0)).max(0.0);
        let x = inner.x + 2.0 - offset;
        c.push_clip(inner);
        if focused && let Some(range) = field.selection() {
            let left = c.text_width(font, field.prefix(range.start));
            let right = c.text_width(font, field.prefix(range.end));
            c.fill_rect(
                Rect::new(
                    x + left,
                    inner.y + 2.0,
                    (right - left).max(0.0),
                    (inner.h - 4.0).max(0.0),
                ),
                t.accent_dim,
            );
        }
        c.text(font, x, inner.cy() - 7.0, t.text, &field.text);
        if focused {
            c.line(
                x + caret,
                inner.y + 2.0,
                x + caret,
                inner.bottom() - 2.0,
                1.0,
                t.accent,
            );
        }
        c.pop_clip();
    }

    fn button(c: &mut Canvas, t: &Palette, rect: Rect, label: &str, primary: bool) {
        c.fill_rrect(
            rect,
            4.0,
            if primary { t.accent_dim } else { t.window_body },
        );
        c.text_center(
            Font::new(11).bold(),
            rect,
            if primary { t.text } else { t.text_dim },
            label,
        );
    }

    pub(super) fn paint(&self, c: &mut Canvas, t: &Palette, bounds: Rect) {
        if bounds.is_empty() {
            return;
        }
        let l = Layout::new(bounds);
        c.fill_rrect(bounds, 7.0, t.sunken_dark);
        c.text(
            Font::new(15).bold(),
            bounds.x + 12.0,
            bounds.y + 12.0,
            t.text,
            self.kind.title(),
        );
        let small = Font::new(11).bold();
        c.text(
            small,
            bounds.x + 12.0,
            l.path.cy() - 6.0,
            t.text_dim,
            "Path",
        );
        Self::field(c, t, l.path, &self.path, self.focus == Focus::Path);
        Self::button(c, t, l.up, "Up", false);
        c.fill_rrect(l.list, 4.0, t.window_body);
        c.push_clip(l.list);
        for (row, entry) in self
            .entries
            .iter()
            .skip(self.scroll)
            .take(l.rows())
            .enumerate()
        {
            let index = self.scroll + row;
            let rect = Rect::new(l.list.x, l.list.y + row as f32 * ROW, l.list.w, ROW);
            if self.selected == Some(index) {
                c.fill_rrect(rect, 3.0, t.accent_dim);
            }
            let icon = Rect::new(rect.x + 7.0, rect.cy() - 5.0, 12.0, 10.0);
            c.fill_rrect(
                icon,
                if entry.directory { 2.0 } else { 4.0 },
                if entry.directory {
                    t.accent
                } else {
                    t.text_dim
                },
            );
            c.text(
                Font::new(12),
                rect.x + 26.0,
                rect.cy() - 7.0,
                t.text,
                &entry.name,
            );
        }
        c.pop_clip();
        c.fill_rrect(l.scrollbar, 4.0, t.window_body);
        if self.entries.len() > l.rows() {
            let size = (l.scrollbar.h * l.rows() as f32 / self.entries.len() as f32)
                .max(12.0)
                .min(l.scrollbar.h);
            let amount = self.scroll as f32 / (self.entries.len() - l.rows()) as f32;
            let thumb = Rect::new(
                l.scrollbar.x + 2.0,
                l.scrollbar.y + amount * (l.scrollbar.h - size),
                (l.scrollbar.w - 4.0).max(0.0),
                size,
            );
            c.fill_rrect(thumb, 3.0, t.text_dim);
        }
        c.text(
            small,
            bounds.x + 12.0,
            l.name.cy() - 6.0,
            t.text_dim,
            "Name",
        );
        Self::field(c, t, l.name, &self.name, self.focus == Focus::Name);
        c.push_clip(l.status);
        c.text(
            Font::new(11),
            l.status.x,
            l.status.y + 3.0,
            t.text_dim,
            &self.status,
        );
        c.pop_clip();
        Self::button(c, t, l.cancel, "Cancel", false);
        Self::button(c, t, l.accept, self.kind.verb(), true);
        if self.confirm.is_some() {
            c.fill_rect(bounds, t.sunken_dark.with_alpha(175));
            c.fill_rrect(l.confirmation, 7.0, t.window_body);
            c.text(
                Font::new(14).bold(),
                l.confirmation.x + 13.0,
                l.confirmation.y + 13.0,
                t.text,
                "Replace existing file?",
            );
            c.text(
                Font::new(11),
                l.confirmation.x + 13.0,
                l.confirmation.y + 37.0,
                t.text_dim,
                "The existing file will be replaced.",
            );
            Self::button(c, t, l.keep, "Cancel", false);
            Self::button(c, t, l.replace, "Replace", true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Self {
            static ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "haze-picker-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }

        fn file(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, b"test").unwrap();
            path
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn bounds() -> Rect {
        Rect::new(18.0, 94.0, 624.0, 584.0)
    }

    fn enter_text(dialog: &mut Dialog, text: &str) {
        dialog.key(bounds(), 0, Some('a'), true);
        for c in text.chars() {
            dialog.key(bounds(), 0, Some(c), false);
        }
    }

    #[test]
    fn navigation_filters_sorts_and_preserves_unicode_paths() {
        let root = Temp::new();
        let folder = root.0.join("Áudio 音");
        fs::create_dir(&folder).unwrap();
        let audio = root.file("Piano [coração].WAV");
        root.file("ignore.txt");
        let mut picker = Dialog::new(
            &FileRequest::Audio {
                slot: 0,
                revision: 0,
                frame_size: 1024,
            },
            Some(&root.0),
        );
        assert_eq!(picker.entries.len(), 2);
        assert!(picker.entries[0].directory);
        assert_eq!(picker.entries[1].path, audio);
        picker.select(0, Layout::new(bounds()).rows());
        assert_eq!(picker.key(bounds(), 0xff0d, None, false), Action::None);
        assert_eq!(picker.directory(), folder);
        picker.focus = Focus::Path;
        enter_text(&mut picker, &root.0.to_string_lossy());
        assert_eq!(picker.key(bounds(), 0xff0d, None, false), Action::None);
        assert_eq!(picker.directory(), root.0);
        picker.select(1, Layout::new(bounds()).rows());
        assert_eq!(
            picker.key(bounds(), 0xff0d, None, false),
            Action::Choose {
                path: audio,
                replace: false
            }
        );
    }

    #[test]
    fn save_adds_extension_and_requires_explicit_replacement() {
        let root = Temp::new();
        let existing = root.file("Café.hzum");
        let mut picker = Dialog::new(&FileRequest::PresetSave, Some(&root.0));
        assert!(picker.focus == Focus::Name);
        enter_text(&mut picker, "Café");
        assert_eq!(picker.key(bounds(), 0xff0d, None, false), Action::None);
        assert!(picker.confirm.is_some());
        assert_eq!(picker.key(bounds(), 0xff1b, None, false), Action::None);
        assert!(picker.confirm.is_none());
        assert_eq!(picker.key(bounds(), 0xff0d, None, false), Action::None);
        assert_eq!(
            picker.key(bounds(), 0xff0d, None, false),
            Action::Choose {
                path: existing,
                replace: true
            }
        );
        let mut fresh = Dialog::new(&FileRequest::PresetSave, Some(&root.0));
        enter_text(&mut fresh, "Novo 音");
        assert_eq!(
            fresh.key(bounds(), 0xff0d, None, false),
            Action::Choose {
                path: root.0.join("Novo 音.hzum"),
                replace: false
            }
        );
    }

    #[test]
    fn invalid_files_and_folders_do_not_close_or_lose_listing() {
        let root = Temp::new();
        let mut picker = Dialog::new(&FileRequest::PresetSave, Some(&root.0));
        enter_text(&mut picker, "song.wav");
        assert_eq!(picker.key(bounds(), 0xff0d, None, false), Action::None);
        assert!(!picker.status.is_empty());
        picker.focus = Focus::Path;
        enter_text(&mut picker, &root.0.join("missing").to_string_lossy());
        assert_eq!(picker.key(bounds(), 0xff0d, None, false), Action::None);
        assert_eq!(picker.directory(), root.0);
        assert_eq!(picker.key(bounds(), 0xff1b, None, false), Action::Cancel);
    }

    #[test]
    fn text_editing_uses_unicode_character_boundaries_and_limits() {
        let mut field = Field::default();
        field.set("Aé音".into());
        field.key(0xff51, None, false, 3);
        assert!(field.key(0xff08, None, false, 3));
        assert_eq!(field.text, "A音");
        assert!(field.key(0, Some('🙂'), false, 3));
        assert_eq!(field.text, "A🙂音");
        assert!(!field.key(0, Some('x'), false, 3));
        field.key(0, Some('a'), true, 3);
        assert!(field.key(0, Some('é'), false, 3));
        assert_eq!(field.text, "é");
    }

    #[test]
    fn keyboard_and_mouse_scroll_only_visible_rows() {
        let root = Temp::new();
        for n in 0..60 {
            root.file(&format!("{n:02}.hzum"));
        }
        let mut picker = Dialog::new(&FileRequest::PresetOpen, Some(&root.0));
        let layout = Layout::new(bounds());
        picker.key(bounds(), 0xff57, None, false);
        assert_eq!(picker.selected, Some(59));
        assert_eq!(picker.scroll, 60 - layout.rows());
        picker.wheel(bounds(), layout.list.cx(), layout.list.cy(), 100.0);
        assert!(picker.scroll < 60 - layout.rows());
        let old = picker.scroll;
        picker.wheel(bounds(), -1.0, -1.0, -1.0);
        assert_eq!(picker.scroll, old);
    }
}
