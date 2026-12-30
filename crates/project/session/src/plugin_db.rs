// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The plugin database: the user's plugin choices (search folders, favourites, hidden plugins, combining formats), the
//! scan cache, finding plugin files, the sweep that scans the files that changed, and the lists the plugin menus and
//! the plugin manager show.
// spec: ui/plugin-manager.md, ui/plugin-menu.md

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use host::{Descriptor, Format, Kind};
use serde::{Deserialize, Serialize};

use crate::plugins::Available;

mod archive;
mod inspect;
mod install;
pub mod wine_bridge;
pub use archive::*;
pub use inspect::*;
pub use install::*;

/// The format listed when a plugin is found in several (spec: ui/plugin-manager.md §3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Prefer {
    #[default]
    Vst3,
    Clap,
    Vst2,
}

impl Prefer {
    pub fn label(self) -> &'static str {
        match self {
            Prefer::Vst3 => "VST3",
            Prefer::Clap => "CLAP",
            Prefer::Vst2 => "VST2",
        }
    }
}

/// How the plugin menus arrange their plugins (spec: ui/plugin-menu.md §3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuView {
    #[default]
    Categories,
    Simple,
    Vendor,
}

/// A search folder the user added (§2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub path: String,
    #[serde(default = "yes")]
    pub on: bool,
}

fn yes() -> bool {
    true
}

/// The user's choices: `plugins.json` (§5). Missing keys take their defaults.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub version: u32,
    pub startup_scan: bool,
    pub rescan_errors: bool,
    pub combine: bool,
    pub prefer: Prefer,
    pub menu_view: MenuView,
    pub folders: Vec<Folder>,
    /// Standard folders switched off (paths as listed).
    pub standard_off: Vec<String>,
    /// Plugin uids (`format:id`).
    pub favorites: Vec<String>,
    pub hidden: Vec<String>,
    /// Exact paths installed/managed directly by Haze (safe for disk removal).
    #[serde(default)]
    pub managed: Vec<String>,
    /// Plugin file path keys quarantined due to scan/load failures or manual isolation.
    #[serde(default)]
    pub quarantined: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            version: 1,
            startup_scan: true,
            rescan_errors: false,
            combine: true,
            prefer: Prefer::Vst3,
            menu_view: MenuView::Categories,
            folders: Vec::new(),
            standard_off: Vec::new(),
            favorites: Vec::new(),
            hidden: Vec::new(),
            managed: Vec::new(),
            quarantined: Vec::new(),
        }
    }
}

const PREFS_FILE: &str = "plugins.json";
const CACHE_FILE: &str = "plugin_cache.json";
/// Version of the scanner's validation contract, independent of user preferences.
const SCAN_VERSION: u32 = 3;

/// Reads a JSON file from the user folder (nothing under test: tests never see the user's files).
fn read_json_at<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes)
        .map_err(|e| eprintln!("haze: {}: {e}", path.display()))
        .ok()
}

fn write_json_at<T: Serialize>(path: &Path, v: &T) {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = path.with_extension("json.tmp");
    match serde_json::to_vec_pretty(v) {
        Ok(text) if std::fs::write(&tmp, &text).is_ok() => {
            if let Err(e) = std::fs::rename(&tmp, path) {
                eprintln!("haze: {}: {e}", path.display());
            }
        }
        _ => eprintln!("haze: could not write {}", path.display()),
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(name: &str) -> Option<T> {
    if cfg!(any(test, feature = "test-util")) {
        return None;
    }
    read_json_at(&paths::user_file(name)?)
}

/// Writes a JSON file into the user folder through a temporary file, so a failed write keeps the old one.
fn write_json<T: Serialize>(name: &str, v: &T) {
    if cfg!(any(test, feature = "test-util")) {
        return;
    }
    let Some(p) = paths::user_file(name) else {
        return;
    };
    write_json_at(&p, v);
}

impl Prefs {
    pub fn load() -> Prefs {
        read_json(PREFS_FILE).unwrap_or_default()
    }

    pub fn save(&self) {
        write_json(PREFS_FILE, self);
    }

    /// Loads `plugins.json` from an explicit directory (used for restart persistence verification).
    pub fn load_from_dir(dir: &Path) -> Prefs {
        read_json_at(&dir.join(PREFS_FILE)).unwrap_or_default()
    }

    /// Atomically writes `plugins.json` into an explicit directory.
    pub fn save_to_dir(&self, dir: &Path) {
        write_json_at(&dir.join(PREFS_FILE), self);
    }

    pub fn is_favorite(&self, uid: &str) -> bool {
        self.favorites
            .iter()
            .any(|u| crate::plugins::same_uid(u, uid))
    }

    pub fn is_hidden(&self, uid: &str) -> bool {
        self.hidden.iter().any(|u| crate::plugins::same_uid(u, uid))
    }

    /// Stars or unstars plugin `uid`.
    pub fn toggle_favorite(&mut self, uid: &str) {
        toggle(&mut self.favorites, uid);
    }

    /// Shows or hides plugin `uid` in the plugin menus.
    pub fn toggle_hidden(&mut self, uid: &str) {
        toggle(&mut self.hidden, uid);
    }

    pub fn is_quarantined(&self, path: &str) -> bool {
        let key = path_key(Path::new(path));
        self.quarantined
            .iter()
            .any(|p| path_key(Path::new(p)) == key)
    }

    pub fn quarantine(&mut self, path: &str) -> bool {
        if path.is_empty() || self.is_quarantined(path) {
            return false;
        }
        self.quarantined.push(path.to_string());
        true
    }

    pub fn unquarantine(&mut self, path: &str) -> bool {
        let key = path_key(Path::new(path));
        let before = self.quarantined.len();
        self.quarantined.retain(|p| path_key(Path::new(p)) != key);
        self.quarantined.len() != before
    }

    pub fn toggle_quarantine(&mut self, path: &str) -> bool {
        if self.is_quarantined(path) {
            self.unquarantine(path);
            false
        } else {
            self.quarantine(path)
        }
    }

    pub fn is_managed(&self, path: &Path) -> bool {
        let key = path_key(path);
        self.managed.iter().any(|p| path_key(Path::new(p)) == key)
    }

    pub fn mark_managed(&mut self, path: &Path) {
        if !self.is_managed(path) {
            self.managed.push(path.to_string_lossy().into_owned());
        }
    }

    pub fn unmark_managed(&mut self, path: &Path) {
        let key = path_key(path);
        self.managed.retain(|p| path_key(Path::new(p)) != key);
    }

    /// Adds search folder `path` (on); false when it is listed already (added or standard).
    pub fn add_folder(&mut self, path: &Path) -> bool {
        if search_dirs(self).iter().any(|d| same_path(&d.path, path)) {
            return false;
        }
        self.folders.push(Folder {
            path: path.to_string_lossy().into_owned(),
            on: true,
        });
        true
    }

    /// Switches search folder `path` on or off (added or standard).
    pub fn toggle_folder(&mut self, path: &Path) {
        if let Some(f) = self
            .folders
            .iter_mut()
            .find(|f| same_path(Path::new(&f.path), path))
        {
            f.on = !f.on;
        } else if let Some(i) = self
            .standard_off
            .iter()
            .position(|o| same_path(Path::new(o), path))
        {
            self.standard_off.remove(i);
        } else {
            self.standard_off.push(path.to_string_lossy().into_owned());
        }
    }

    /// Removes added folder `path` (standard folders stay).
    pub fn remove_folder(&mut self, path: &Path) {
        self.folders
            .retain(|f| !same_path(Path::new(&f.path), path));
    }
}

fn toggle(list: &mut Vec<String>, uid: &str) {
    match list.iter().position(|u| crate::plugins::same_uid(u, uid)) {
        Some(i) => {
            list.remove(i);
        }
        None => list.push(crate::plugins::canonical_uid(uid).into_owned()),
    }
}

/// What scanning a file gave (§4, §5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum Status {
    #[default]
    Ok,
    Error,
    Crashed,
    Timeout,
    /// Loaded, but no instrument or effect in it.
    Empty,
    /// A plugin this program cannot load, as its file tells without loading it (a 32-bit plugin, one built for Intel
    /// Macs only on Apple silicon): listed with the reason, not counted as an error, scanned again only when the file
    /// changes (or Rescan all).
    Unsupported,
}

impl Status {
    /// Scanned again only with "Rescan plugins with errors" (or Rescan all, or when the file changes).
    pub fn failed(self) -> bool {
        matches!(self, Status::Error | Status::Crashed | Status::Timeout)
    }

    /// The plugin table's Status column.
    pub fn text(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Error => "error",
            Status::Crashed => "crashed",
            Status::Timeout => "timed out",
            Status::Empty => "no plugins",
            Status::Unsupported => "not supported",
        }
    }
}

/// A plugin a scanned file offers (a `Descriptor` without its format and path).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub vendor: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub kind: String,
}

impl Record {
    pub fn of(d: &Descriptor) -> Record {
        Record {
            id: d.id.clone(),
            name: d.name.clone(),
            vendor: d.vendor.clone(),
            version: d.version.clone(),
            features: d.features.clone(),
            kind: kind_str(d.kind).into(),
        }
    }

    pub fn descriptor(&self, format: Format, path: &Path) -> Descriptor {
        Descriptor {
            format,
            id: self.id.clone(),
            name: self.name.clone(),
            vendor: self.vendor.clone(),
            version: self.version.clone(),
            features: self.features.clone(),
            kind: kind_of(&self.kind),
            path: path.to_path_buf(),
        }
    }

    /// An instrument or an effect (offered in the menus).
    pub fn usable(&self) -> bool {
        kind_of(&self.kind) != Kind::Other
    }
}

fn kind_str(k: Kind) -> &'static str {
    match k {
        Kind::Instrument => "instrument",
        Kind::Effect => "effect",
        Kind::Other => "other",
    }
}

fn kind_of(s: &str) -> Kind {
    match s {
        "instrument" => Kind::Instrument,
        "effect" => Kind::Effect,
        _ => Kind::Other,
    }
}

/// The table's Type column.
fn kind_label(k: Kind) -> &'static str {
    match k {
        Kind::Instrument => "Instrument",
        Kind::Effect => "Effect",
        Kind::Other => "Other",
    }
}

/// One scanned file (§5).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileScan {
    pub path: String,
    pub format: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub size: u64,
    /// Nanoseconds since 1970. The cache version changes if the timestamp unit changes.
    #[serde(default)]
    pub modified: u64,
    pub status: Status,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub plugins: Vec<Record>,
}

/// The scan results: `plugin_cache.json` (§5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cache {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub files: Vec<FileScan>,
}

impl Default for Cache {
    fn default() -> Self {
        Cache {
            version: SCAN_VERSION,
            files: Vec::new(),
        }
    }
}

impl FileScan {
    /// A partially successful scan can still contain classes that failed to initialize.
    fn has_errors(&self) -> bool {
        self.status.failed() || (self.status == Status::Ok && !self.error.is_empty())
    }
}

impl Cache {
    pub fn load() -> Option<Cache> {
        read_json::<Cache>(CACHE_FILE).filter(|cache| cache.version == SCAN_VERSION)
    }

    pub fn save(&self) {
        write_json(CACHE_FILE, self);
    }

    pub fn load_from_dir(dir: &Path) -> Option<Cache> {
        read_json_at::<Cache>(&dir.join(CACHE_FILE)).filter(|cache| cache.version == SCAN_VERSION)
    }

    pub fn save_to_dir(&self, dir: &Path) {
        write_json_at(&dir.join(CACHE_FILE), self);
    }

    /// Unique instruments and effects found.
    fn uids(&self) -> HashSet<String> {
        self.files
            .iter()
            .filter(|f| f.status == Status::Ok)
            .flat_map(|f| {
                f.plugins
                    .iter()
                    .filter(|r| r.usable())
                    .map(move |r| format!("{}:{}", f.format, r.id))
            })
            .collect()
    }

    fn errors(&self) -> usize {
        self.files.iter().filter(|f| f.has_errors()).count()
    }
}

/// Centralized catalog record representing a plugin already present on the machine,
/// synchronized across the Plugin Manager search directories, scanner cache, and installer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledEntry {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub format: Format,
    pub path: PathBuf,
    pub managed_by_haze: bool,
}

fn is_path_managed(path: &Path, prefs: &Prefs, managed_root: Option<&Path>) -> bool {
    if prefs.is_managed(path) {
        return true;
    }
    if let Some(root) = managed_root {
        if path.starts_with(root) {
            return true;
        }
        if let (Ok(cp), Ok(cr)) = (std::fs::canonicalize(path), std::fs::canonicalize(root))
            && cp.starts_with(cr)
        {
            return true;
        }
    }
    false
}

/// Builds a unified snapshot of all plugins currently installed across every configured
/// Plugin Manager directory (`search_dirs(prefs)`) and the centralized `plugin_cache.json`.
pub fn installed_catalog(prefs: &Prefs, managed_root: Option<&Path>) -> Vec<InstalledEntry> {
    let mut entries = Vec::new();
    let mut seen_paths: Vec<PathBuf> = Vec::new();

    if let Some(cache) = Cache::load() {
        for f in cache.files {
            if f.status != Status::Ok {
                continue;
            }
            let Some(fmt) = Format::parse(&f.format) else {
                continue;
            };
            let p = PathBuf::from(&f.path);
            if !p.exists() {
                continue;
            }
            let managed = is_path_managed(&p, prefs, managed_root);
            seen_paths.push(p.clone());
            for rec in f.plugins {
                if !rec.usable() {
                    continue;
                }
                entries.push(InstalledEntry {
                    id: rec.id,
                    name: rec.name,
                    vendor: rec.vendor,
                    version: rec.version,
                    format: fmt,
                    path: p.clone(),
                    managed_by_haze: managed,
                });
            }
        }
    }

    // Also inspect all active Plugin Manager search directories so externally installed plugins
    // that have not been cached yet are still detected and never duplicated or overwritten.
    let dirs = search_dirs(prefs);
    for found in discover(&dirs, Vec::new()) {
        if seen_paths.iter().any(|p| same_path(p, &found.path)) {
            continue;
        }
        let managed = is_path_managed(&found.path, prefs, managed_root);
        let fallback_name = found
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("plugin")
            .to_string();
        seen_paths.push(found.path.clone());
        entries.push(InstalledEntry {
            id: String::new(),
            name: fallback_name,
            vendor: String::new(),
            version: String::new(),
            format: found.format,
            path: found.path,
            managed_by_haze: managed,
        });
    }

    entries
}

/// Synchronizes a freshly scanned/verified plugin directly into `plugin_cache.json`
/// so the installer, scanner, and plugin catalog immediately share the same source of truth.
pub fn merge_scanned_into_cache(path: &Path, format: Format, scanned: &Scanned) {
    let mut cache = Cache::load().unwrap_or_default();
    let (size, modified) = stamp(path, format);
    let arch = detect_arch(path, format);
    let entry = FileScan {
        path: path.to_string_lossy().into_owned(),
        format: format.as_str().to_string(),
        arch,
        size,
        modified,
        status: scanned.status,
        error: scanned.error.clone(),
        plugins: scanned.plugins.clone(),
    };
    if let Some(slot) = cache
        .files
        .iter_mut()
        .find(|f| same_path(Path::new(&f.path), path))
    {
        *slot = entry;
    } else {
        cache.files.push(entry);
    }
    cache.save();
}

/// Where a search folder comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirKind {
    /// A format's documented install folder (or `CLAP_PATH`): searched for that format, can be switched off.
    Standard(Format),
    /// Added by the user: searched for every format.
    Added,
}

/// A folder the scan searches (§2).
#[derive(Clone, Debug, PartialEq)]
pub struct SearchDir {
    pub path: PathBuf,
    pub kind: DirKind,
    pub on: bool,
}

impl SearchDir {
    /// The tag at the row's right end.
    pub fn tag(&self) -> &'static str {
        match self.kind {
            DirKind::Standard(Format::Clap) => "CLAP",
            DirKind::Standard(Format::Vst3) => "VST3",
            DirKind::Standard(Format::Vst2) => "VST2",
            DirKind::Standard(Format::Native) => "native",
            DirKind::Added => "All formats",
        }
    }
}

/// Every search folder: the VST 3, CLAP and VST 2 standard folders, then the added ones.
pub fn search_dirs(p: &Prefs) -> Vec<SearchDir> {
    #[cfg(feature = "vst3")]
    let vst3 = vst3::standard_dirs();
    #[cfg(not(feature = "vst3"))]
    let vst3: Vec<PathBuf> = Vec::new();
    #[cfg(feature = "vst2")]
    let vst2 = vst2::standard_dirs();
    #[cfg(not(feature = "vst2"))]
    let vst2: Vec<PathBuf> = Vec::new();
    let standard = vst3
        .into_iter()
        .map(|d| (d, Format::Vst3))
        .chain(clap::standard_dirs().into_iter().map(|d| (d, Format::Clap)))
        .chain(vst2.into_iter().map(|d| (d, Format::Vst2)));
    let mut v: Vec<SearchDir> = Vec::new();
    for (path, f) in standard {
        if !v
            .iter()
            .any(|d| d.kind == DirKind::Standard(f) && same_path(&d.path, &path))
        {
            let on = !p
                .standard_off
                .iter()
                .any(|o| same_path(Path::new(o), &path));
            v.push(SearchDir {
                path,
                kind: DirKind::Standard(f),
                on,
            });
        }
    }
    v.extend(p.folders.iter().map(|f| SearchDir {
        path: PathBuf::from(&f.path),
        kind: DirKind::Added,
        on: f.on,
    }));
    if let Some(managed) = managed_plugins_dir().filter(|d| d.exists())
        && !v.iter().any(|d| same_path(&d.path, &managed))
    {
        v.push(SearchDir {
            path: managed,
            kind: DirKind::Added,
            on: true,
        });
    }
    v
}

/// A path compared without case and trailing separators on Windows.
fn path_key(p: &Path) -> String {
    let mut s = p.to_string_lossy().into_owned();
    if cfg!(windows) {
        s = s.replace('/', "\\").to_lowercase();
    }
    while s.len() > 1 && (s.ends_with('\\') || s.ends_with('/')) && !s.ends_with(":\\") {
        s.pop();
    }
    s
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

/// A plugin file the search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub format: Format,
}

/// How deep below a search folder plugin files are looked for.
const MAX_DEPTH: u32 = 8;

/// The plugin files in the switched-on folders (§4): `.clap` files (and bundles on macOS), `.vst3` bundles or files and
/// VST 2 plugins (`.vst` bundles on macOS; elsewhere libraries that export a VST 2 entry point: `vst2::is_plugin`); a
/// bundle is not searched inside. Then the `native` files; each file once, files of the built-in Lemon plugins left out.
pub fn discover(dirs: &[SearchDir], native: Vec<PathBuf>) -> Vec<Found> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut walked = HashSet::new();
    for d in dirs.iter().filter(|d| d.on) {
        let formats = match d.kind {
            DirKind::Standard(Format::Clap) => Formats {
                clap: true,
                ..Formats::NONE
            },
            DirKind::Standard(Format::Vst3) => Formats {
                vst3: true,
                ..Formats::NONE
            },
            DirKind::Standard(Format::Vst2) => Formats {
                vst2: true,
                ..Formats::NONE
            },
            DirKind::Standard(Format::Native) => Formats::NONE,
            DirKind::Added => Formats {
                clap: true,
                vst3: true,
                vst2: true,
            },
        };
        walk(&d.path, 0, formats, &mut walked, &mut seen, &mut out);
    }
    for p in native {
        if seen.insert(path_key(&p)) {
            out.push(Found {
                path: p,
                format: Format::Native,
            });
        }
    }
    out.retain(|f| !builtin_file(&f.path));
    out
}

/// The formats a folder is searched for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Formats {
    clap: bool,
    vst3: bool,
    vst2: bool,
}

impl Formats {
    const NONE: Formats = Formats {
        clap: false,
        vst3: false,
        vst2: false,
    };
}

fn walk(
    dir: &Path,
    depth: u32,
    formats: Formats,
    walked: &mut HashSet<(PathBuf, Formats)>,
    seen: &mut HashSet<String>,
    out: &mut Vec<Found>,
) {
    // A folder reached twice (links, nested search folders) is searched once.
    let canon = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if depth > MAX_DEPTH || !walked.insert((canon, formats)) {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort_by_key(|p| path_key(p));
    for p in entries {
        if install::is_staging_entry(&p) {
            continue;
        }
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase());
        let format = match ext.as_deref() {
            Some("clap") if formats.clap && clap::is_plugin(&p) => Some(Format::Clap),
            Some("vst3")
                if cfg!(feature = "vst3") && formats.vst3 && (p.is_dir() || p.is_file()) =>
            {
                Some(Format::Vst3)
            }
            #[cfg(feature = "vst2")]
            Some(x) if x == vst2::EXTENSION && formats.vst2 && vst2::is_plugin(&p) => {
                Some(Format::Vst2)
            }
            _ => None,
        };
        match format {
            Some(format) => {
                if seen.insert(path_key(&p)) {
                    out.push(Found { path: p, format });
                }
            }
            None if p.is_dir() => walk(&p, depth + 1, formats, walked, seen, out),
            None => {}
        }
    }
}

/// A file named like a built-in Haze plugin, or like one by an earlier name (same plugin id): the built-in copy
/// is used (a second copy in the process would share the built-in one's editor window class).
fn builtin_file(p: &Path) -> bool {
    let builtin = [
        crate::plugins::HAZE_SAMPLER,
        crate::plugins::HAZE_EQ,
        crate::plugins::HAZEUM,
        crate::osc3::LEMON_TRIO,
        crate::citrus::CITRUS,
        crate::smith::SMITH,
        crate::slicer::LEMON_SLICER,
        crate::drums::LEMON_DRUMS,
        crate::soundfont::LEMON_SOUNDFONT,
    ];
    let old = crate::plugins::OLD_NAMES.map(|(old, _)| old);
    p.file_stem().is_some_and(|s| {
        builtin
            .iter()
            .chain(&crate::plugins::LINKED_EFFECTS)
            .chain(&old)
            .any(|b| s.eq_ignore_ascii_case(b))
    })
}

/// A file's size and modification time (§4): a bundle's module inside it (VST 3; CLAP and VST 2 on macOS), else the file
/// itself.
pub fn stamp(path: &Path, format: Format) -> (u64, u64) {
    let module = match format {
        #[cfg(feature = "vst3")]
        Format::Vst3 => vst3::module_file(path),
        Format::Clap => clap::module_file(path),
        #[cfg(feature = "vst2")]
        Format::Vst2 => vst2::module_file(path),
        _ => path.to_path_buf(),
    };
    let file = if module.exists() {
        module
    } else {
        path.to_path_buf()
    };
    let Ok(md) = std::fs::metadata(&file) else {
        return (0, 0);
    };
    let modified = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX));
    (if md.is_dir() { 0 } else { md.len() }, modified)
}

/// Which files a sweep scans.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// New and changed files (Find new plugins).
    Changed,
    /// Every file (Rescan all).
    All,
    /// Rescan one cached file while retaining the other unchanged results.
    One(usize),
}

/// What scanning one file gave.
#[derive(Clone, Debug, PartialEq)]
pub struct Scanned {
    pub status: Status,
    pub error: String,
    pub plugins: Vec<Record>,
}

impl Scanned {
    pub fn ok(plugins: Vec<Record>) -> Scanned {
        Scanned {
            status: Status::Ok,
            error: String::new(),
            plugins,
        }
    }

    pub fn failed(status: Status, error: impl Into<String>) -> Scanned {
        Scanned {
            status,
            error: error.into(),
            plugins: Vec::new(),
        }
    }
}

/// Scans the files of `found` that need it (§4 "Cache") with up to `workers` scans at a time; the others keep their
/// result from `old`. `progress(n, total, file)` is called as each scan starts. Files no longer found drop out.
pub fn sweep(
    found: &[Found],
    old: &Cache,
    mode: Mode,
    rescan_errors: bool,
    workers: usize,
    scan: &(dyn Fn(&Path, Format) -> Scanned + Sync),
    progress: &(dyn Fn(usize, usize, &Path) + Sync),
) -> Cache {
    sweep_cancellable(
        found,
        old,
        mode,
        rescan_errors,
        workers,
        None,
        &[],
        scan,
        progress,
    )
    .0
}

/// Scans `found` incrementally with optional cooperative cancellation and quarantine skipping.
/// Returns `(cache, was_cancelled)`.
#[allow(clippy::too_many_arguments)]
pub fn sweep_cancellable(
    found: &[Found],
    old: &Cache,
    mode: Mode,
    rescan_errors: bool,
    workers: usize,
    cancel: Option<&AtomicBool>,
    quarantined: &[String],
    scan: &(dyn Fn(&Path, Format) -> Scanned + Sync),
    progress: &(dyn Fn(usize, usize, &Path) + Sync),
) -> (Cache, bool) {
    let old_by: HashMap<(String, &str), &FileScan> = old
        .files
        .iter()
        .map(|f| ((path_key(Path::new(&f.path)), f.format.as_str()), f))
        .collect();
    let qkeys: HashSet<String> = quarantined.iter().map(|p| path_key(Path::new(p))).collect();
    let mut files: Vec<Option<FileScan>> = vec![None; found.len()];
    let mut todo = Vec::new();
    for (i, f) in found.iter().enumerate() {
        let (size, modified) = stamp(&f.path, f.format);
        let pkey = path_key(&f.path);
        let prev = old_by.get(&(pkey.clone(), f.format.as_str()));
        let selected = match mode {
            Mode::All => true,
            Mode::Changed => false,
            Mode::One(index) => old.files.get(index).is_some_and(|p| {
                same_path(Path::new(&p.path), &f.path) && p.format == f.format.as_str()
            }),
        };
        let is_quarantined = qkeys.contains(&pkey);
        match prev {
            Some(p)
                if !selected
                    && (mode != Mode::Changed
                        || (p.size == size
                            && p.modified == modified
                            && !(p.has_errors() && rescan_errors && !is_quarantined))) =>
            {
                let mut cloned = (*p).clone();
                if cloned.arch.is_empty() {
                    cloned.arch = detect_arch(&f.path, f.format);
                }
                files[i] = Some(cloned);
            }
            _ if mode == Mode::Changed && is_quarantined && !rescan_errors => {
                if let Some(p) = prev {
                    files[i] = Some((*p).clone());
                } else {
                    files[i] = Some(FileScan {
                        path: f.path.to_string_lossy().into_owned(),
                        format: f.format.as_str().into(),
                        arch: detect_arch(&f.path, f.format),
                        size,
                        modified,
                        status: Status::Error,
                        error: "Quarantined after previous failure (use Rescan to retry)".into(),
                        plugins: Vec::new(),
                    });
                }
            }
            _ => todo.push((i, size, modified)),
        }
    }
    let total = todo.len();
    let next = AtomicUsize::new(0);
    let results = Mutex::new(files);
    let cancelled = AtomicBool::new(false);
    std::thread::scope(|sc| {
        for _ in 0..workers.max(1).min(total) {
            sc.spawn(|| {
                loop {
                    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                        cancelled.store(true, Ordering::Relaxed);
                        break;
                    }
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(i, size, modified)) = todo.get(k) else {
                        break;
                    };
                    let f = &found[i];
                    progress(k + 1, total, &f.path);
                    let r = scan(&f.path, f.format);
                    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                        cancelled.store(true, Ordering::Relaxed);
                        break;
                    }
                    let status = if r.status == Status::Ok && !r.plugins.iter().any(Record::usable)
                    {
                        Status::Empty
                    } else {
                        r.status
                    };
                    let fs = FileScan {
                        path: f.path.to_string_lossy().into_owned(),
                        format: f.format.as_str().into(),
                        arch: detect_arch(&f.path, f.format),
                        size,
                        modified,
                        status,
                        error: r.error,
                        plugins: r.plugins,
                    };
                    if let Ok(mut v) = results.lock() {
                        v[i] = Some(fs);
                    }
                }
            });
        }
    });
    let was_cancelled =
        cancelled.load(Ordering::Relaxed) || cancel.is_some_and(|c| c.load(Ordering::Relaxed));
    let mut final_vec = results.into_inner().unwrap_or_default();
    if was_cancelled {
        for (i, slot) in final_vec.iter_mut().enumerate() {
            if slot.is_none()
                && let Some(prev) =
                    old_by.get(&(path_key(&found[i].path), found[i].format.as_str()))
            {
                *slot = Some((*prev).clone());
            }
        }
    }
    (
        Cache {
            version: SCAN_VERSION,
            files: final_vec.into_iter().flatten().collect(),
        },
        was_cancelled,
    )
}

/// What changed between two scans (§4 "Results").
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub added: usize,
    pub gone: usize,
    pub total: usize,
    pub errors: usize,
    pub old_errors: usize,
}

pub fn compare(old: &Cache, new: &Cache) -> Report {
    let (a, b) = (old.uids(), new.uids());
    Report {
        added: b.difference(&a).count(),
        gone: a.difference(&b).count(),
        total: b.len(),
        errors: new.errors(),
        old_errors: old.errors(),
    }
}

impl Report {
    /// The hint bar's message.
    pub fn message(&self) -> String {
        let mut parts = Vec::new();
        if self.added > 0 {
            parts.push(format!(
                "{} new plugin{}",
                self.added,
                if self.added == 1 { "" } else { "s" }
            ));
        }
        if self.gone > 0 {
            parts.push(format!("{} gone", self.gone));
        }
        if parts.is_empty() && self.errors == self.old_errors {
            return "Plugin scan: no changes".into();
        }
        let mut m = if parts.is_empty() {
            format!("Plugin scan: {} plugins", self.total)
        } else {
            format!("Plugin scan: {} ({} in all)", parts.join(", "), self.total)
        };
        if self.errors > 0 {
            m.push_str(&format!(
                ", {} file{} with errors",
                self.errors,
                if self.errors == 1 { "" } else { "s" }
            ));
        }
        m
    }
}

/// Trailing format markers left out when names are compared (§3), longest first.
const MARKERS: [&str; 10] = [
    " (clap)", " (vst3)", " (vst2)", " (vst)", " (x64)", " clap", " vst3", " vst2", " vst", " x64",
];

/// `name` without trailing format markers (its own case).
pub fn strip_marker(name: &str) -> &str {
    let mut s = name.trim();
    'again: loop {
        for m in MARKERS {
            if s.len() > m.len()
                && s.is_char_boundary(s.len() - m.len())
                && s[s.len() - m.len()..].eq_ignore_ascii_case(m)
            {
                s = s[..s.len() - m.len()].trim_end();
                continue 'again;
            }
        }
        return s;
    }
}

/// The name plugins are matched by (§3): without markers, lower case.
fn base_name(name: &str) -> String {
    strip_marker(name).to_lowercase()
}

/// Vendors are compatible when one is empty or, letters and digits only, one starts with the other (§3).
fn vendors_match(a: &str, b: &str) -> bool {
    let k = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let (a, b) = (k(a), k(b));
    a.is_empty() || b.is_empty() || a.starts_with(&b) || b.starts_with(&a)
}

/// Lower ranks are listed first: the built-in plugins, the preferred format, then VST3, CLAP, VST2, native.
fn rank(d: &Descriptor, prefer: Prefer) -> usize {
    if crate::project_plugins::is_builtin(d) {
        return 0;
    }
    let preferred = match prefer {
        Prefer::Vst3 => Some(Format::Vst3),
        Prefer::Clap => Some(Format::Clap),
        Prefer::Vst2 => Some(Format::Vst2),
    };
    if Some(d.format) == preferred {
        return 1;
    }
    match d.format {
        Format::Vst3 => 2,
        Format::Clap => 3,
        Format::Vst2 => 4,
        Format::Native => 5,
    }
}

/// For each plugin of `list` (one kind): `Some(j)` when combining lists `list[j]` instead, a more preferred format of
/// the same plugin among the copies that are neither hidden nor missing (§3). Hidden and missing plugins get `None`.
pub fn combined_into(
    list: &[Available],
    prefs: &Prefs,
    missing: &HashSet<String>,
) -> Vec<Option<usize>> {
    let mut out = vec![None; list.len()];
    if !prefs.combine {
        return out;
    }
    let uid: Vec<String> = list.iter().map(|a| a.desc.uid()).collect();
    let live: Vec<bool> = uid
        .iter()
        .map(|u| !prefs.is_hidden(u) && !missing.contains(u))
        .collect();
    let base: Vec<String> = list.iter().map(|a| base_name(&a.desc.name)).collect();
    let ranks: Vec<usize> = list.iter().map(|a| rank(&a.desc, prefs.prefer)).collect();
    for i in (0..list.len()).filter(|&i| live[i]) {
        let better = (0..list.len())
            .filter(|&j| {
                j != i
                    && live[j]
                    && base[j] == base[i]
                    && list[j].desc.format != list[i].desc.format
            })
            .filter(|&j| {
                ranks[j] < ranks[i] && vendors_match(&list[j].desc.vendor, &list[i].desc.vendor)
            })
            .min_by_key(|&j| (ranks[j], j));
        out[i] = better;
    }
    out
}

/// A format's name as the lists show it.
pub fn format_label(f: Format) -> &'static str {
    crate::plugins::format_name(f)
}

/// Generator categories, then effect categories, in table order (spec: ui/plugin-menu.md §4); "Other" last.
const GEN_CATS: &[(&str, &[&str])] = &[
    ("Drum", &["drum", "drum-machine"]),
    ("Sampler", &["sampler", "granular"]),
    ("Keys", &["piano"]),
    ("Synth", &["synthesizer", "synth"]),
];
const FX_CATS: &[(&str, &[&str])] = &[
    ("Analyzer", &["analyzer"]),
    (
        "Dynamics",
        &[
            "dynamics",
            "compressor",
            "limiter",
            "expander",
            "gate",
            "transient-shaper",
            "de-esser",
        ],
    ),
    ("EQ", &["eq", "equalizer"]),
    ("Filter", &["filter"]),
    ("Distortion", &["distortion"]),
    (
        "Modulation",
        &[
            "modulation",
            "chorus",
            "flanger",
            "phaser",
            "tremolo",
            "frequency-shifter",
        ],
    ),
    ("Delay", &["delay"]),
    ("Reverb", &["reverb"]),
    (
        "Pitch",
        &[
            "pitch shift",
            "pitch-shifter",
            "pitch-correction",
            "phase-vocoder",
        ],
    ),
    ("Spatial", &["spatial", "up-downmix"]),
    (
        "Utility",
        &[
            "tools",
            "utility",
            "mixing",
            "mastering",
            "restoration",
            "multi-effects",
            "glitch",
            "generator",
            "network",
        ],
    ),
];
pub const OTHER: &str = "Other";

/// The categories of the generator (`effects` false) or effect lists, in menu order.
pub fn categories(effects: bool) -> impl Iterator<Item = &'static str> {
    (if effects { FX_CATS } else { GEN_CATS })
        .iter()
        .map(|(c, _)| *c)
        .chain(std::iter::once(OTHER))
}

/// A plugin's category (§4): the first category in table order with a matching feature string.
pub fn category(d: &Descriptor) -> &'static str {
    match d.name.as_str() {
        n if n == crate::plugins::HAZE_SAMPLER
            || n == crate::slicer::LEMON_SLICER
            || n == crate::drums::LEMON_DRUMS
            || n == crate::soundfont::LEMON_SOUNDFONT =>
        {
            return "Sampler";
        }
        n if n == crate::osc3::LEMON_TRIO
            || n == crate::citrus::CITRUS
            || n == crate::smith::SMITH
            || n == crate::plugins::HAZEUM =>
        {
            return "Synth";
        }
        n if n == crate::plugins::HAZE_SATURATE => return "Distortion",
        n if n == crate::plugins::HAZE_EQ || n == crate::plugins::HAZE_Q2 => return "EQ",
        _ => {}
    }
    let feats: Vec<String> = d.features.iter().map(|f| f.trim().to_lowercase()).collect();
    let table = if d.is_effect() { FX_CATS } else { GEN_CATS };
    table
        .iter()
        .find(|(_, keys)| keys.iter().any(|k| feats.iter().any(|f| f == k)))
        .map_or(OTHER, |(c, _)| c)
}

/// The built-in plugins' vendor in the menus.
pub const BUILTIN_VENDOR: &str = "Haze";
pub const NO_VENDOR: &str = "(unknown vendor)";

/// A plugin as the menus list it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Index into `Plugins::available` (generators) or `Plugins::effects`.
    pub index: usize,
    pub name: String,
    /// The name, plus its format when another format of it is listed too.
    pub label: String,
    pub uid: String,
    /// The vendor as "By vendor" groups it.
    pub vendor: String,
    pub format: Format,
    pub category: &'static str,
    pub favorite: bool,
    /// Built into Haze (the browser's Installed ▸ Built-in, spec: ui/browser.md §2).
    pub builtin: bool,
}

/// What the plugin menus list: shown plugins only, alphabetical by label.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lists {
    pub gens: Vec<Entry>,
    pub fx: Vec<Entry>,
}

pub fn lists(
    available: &[Available],
    effects: &[Available],
    prefs: &Prefs,
    missing: &HashSet<String>,
) -> Lists {
    Lists {
        gens: entries(available, prefs, missing),
        fx: entries(effects, prefs, missing),
    }
}

fn entries(list: &[Available], prefs: &Prefs, missing: &HashSet<String>) -> Vec<Entry> {
    let into = combined_into(list, prefs, missing);
    let shown: Vec<usize> = (0..list.len())
        .filter(|&i| into[i].is_none())
        .filter(|&i| {
            let u = list[i].desc.uid();
            !prefs.is_hidden(&u) && !missing.contains(&u)
        })
        .collect();
    let mut v: Vec<Entry> = shown
        .iter()
        .map(|&i| {
            let d = &list[i].desc;
            let twin = shown.iter().any(|&k| {
                k != i
                    && list[k].desc.format != d.format
                    && base_name(&list[k].desc.name) == base_name(&d.name)
            });
            let label = if twin {
                format!("{} ({})", strip_marker(&d.name), format_label(d.format))
            } else {
                d.name.clone()
            };
            let builtin = crate::project_plugins::is_builtin(d);
            let vendor = if builtin {
                BUILTIN_VENDOR.to_string()
            } else if d.vendor.trim().is_empty() {
                NO_VENDOR.to_string()
            } else {
                d.vendor.trim().to_string()
            };
            let uid = d.uid();
            Entry {
                index: i,
                name: d.name.clone(),
                label,
                favorite: prefs.is_favorite(&uid),
                uid,
                vendor,
                format: d.format,
                category: category(d),
                builtin,
            }
        })
        .collect();
    v.sort_by_key(|e| e.label.to_lowercase());
    v
}

/// Plugin table columns (§2 group 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Col {
    Star,
    Show,
    Name,
    Format,
    Type,
    Vendor,
    Status,
    File,
}

impl Col {
    pub const ALL: [Col; 8] = [
        Col::Star,
        Col::Show,
        Col::Name,
        Col::Format,
        Col::Type,
        Col::Vendor,
        Col::Status,
        Col::File,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Col::Star => "★",
            Col::Show => "Show",
            Col::Name => "Name",
            Col::Format => "Format",
            Col::Type => "Type",
            Col::Vendor => "Vendor",
            Col::Status => "Status",
            Col::File => "File",
        }
    }
}

/// Quick filter tabs in the Plugin Manager table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Instruments,
    Effects,
    Favorites,
    Quarantined,
    Duplicates,
    Incompatible,
}

impl Filter {
    pub const ALL: [Filter; 7] = [
        Filter::All,
        Filter::Instruments,
        Filter::Effects,
        Filter::Favorites,
        Filter::Quarantined,
        Filter::Duplicates,
        Filter::Incompatible,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Instruments => "Instruments",
            Filter::Effects => "Effects",
            Filter::Favorites => "Favorites",
            Filter::Quarantined => "Quarantined",
            Filter::Duplicates => "Duplicates",
            Filter::Incompatible => "Incompatible",
        }
    }
}

/// One row of the plugin table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableRow {
    /// Empty for a file that failed (no ★ / Show).
    pub uid: String,
    pub name: String,
    pub format: &'static str,
    pub kind: &'static str,
    pub vendor: String,
    pub version: String,
    pub arch: String,
    pub isolation: &'static str,
    pub status: String,
    /// File name; `path` is the whole path (the hint).
    pub file: String,
    pub path: String,
    /// Why a file failed, or which format is listed instead.
    pub note: String,
    pub favorite: bool,
    pub shown: bool,
    /// Lost to a preferred format (drawn dim).
    pub dim: bool,
    /// Has ★ and Show (instruments and effects).
    pub toggles: bool,
    pub quarantined: bool,
    pub duplicate: bool,
    pub incompatible: bool,
    pub missing: bool,
    pub managed: bool,
    pub cache_idx: Option<usize>,
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned())
}

fn isolation_label(format: Format, builtin: bool) -> &'static str {
    if builtin {
        "In-process (built-in)"
    } else if format == Format::Clap
        && !std::env::var_os("HAZE_CLAP_IN_PROCESS").is_some_and(|v| v == "1")
    {
        "Out-of-process (isolated)"
    } else {
        "In-process (sandboxed scan)"
    }
}

/// Every row of the plugin table: built-in and scanned plugins, missing entries, then failed/empty/incompatible files.
pub fn table(
    available: &[Available],
    effects: &[Available],
    cache: &Cache,
    prefs: &Prefs,
    missing: &HashSet<String>,
) -> Vec<TableRow> {
    let mut rows = Vec::new();
    let cache_meta: HashMap<(&str, &str), (usize, &FileScan)> = cache
        .files
        .iter()
        .enumerate()
        .map(|(idx, f)| ((f.path.as_str(), f.format.as_str()), (idx, f)))
        .collect();
    // Count base-name occurrences across live instruments and effects for duplicate identification.
    let count_dups = |list: &[Available]| -> Vec<bool> {
        list.iter()
            .enumerate()
            .map(|(i, a)| {
                let bi = base_name(&a.desc.name);
                list.iter().enumerate().any(|(j, b)| {
                    j != i
                        && base_name(&b.desc.name) == bi
                        && vendors_match(&a.desc.vendor, &b.desc.vendor)
                        && !missing.contains(&a.desc.uid())
                        && !missing.contains(&b.desc.uid())
                })
            })
            .collect()
    };
    for (list, kind) in [(available, Kind::Instrument), (effects, Kind::Effect)] {
        let into = combined_into(list, prefs, missing);
        let dups = count_dups(list);
        for (i, a) in list.iter().enumerate() {
            let d = &a.desc;
            let uid = d.uid();
            let is_missing = missing.contains(&uid);
            let builtin = crate::project_plugins::is_builtin(d);
            let path = d.path.to_string_lossy().into_owned();
            let meta = cache_meta.get(&(path.as_str(), d.format.as_str()));
            let arch = if builtin {
                "built in".to_string()
            } else {
                meta.map(|(_, f)| f.arch.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| detect_arch(&d.path, d.format))
            };
            let quarantined = !builtin && prefs.is_quarantined(&path);
            let mut note = if is_missing {
                "Plugin file is missing on disk".into()
            } else {
                into[i]
                    .map(|j| {
                        format!(
                            "Listed as {} ({})",
                            list[j].desc.name,
                            format_label(list[j].desc.format)
                        )
                    })
                    .unwrap_or_default()
            };
            if let Some((_, fs)) = meta
                && fs.status == Status::Ok
                && !fs.error.is_empty()
            {
                if !note.is_empty() {
                    note.push_str(". ");
                }
                note.push_str(&fs.error);
            }
            let status = if is_missing {
                "missing"
            } else if quarantined {
                "quarantined"
            } else if builtin {
                "built in"
            } else {
                "ok"
            };
            rows.push(TableRow {
                name: d.name.clone(),
                format: format_label(d.format),
                kind: kind_label(kind),
                vendor: if builtin {
                    BUILTIN_VENDOR.into()
                } else {
                    d.vendor.clone()
                },
                version: if builtin {
                    "built in".into()
                } else {
                    d.version.clone()
                },
                arch,
                isolation: isolation_label(d.format, builtin),
                status: status.into(),
                file: if builtin {
                    "(built in)".into()
                } else {
                    file_name(&path)
                },
                path: if builtin { String::new() } else { path.clone() },
                note,
                favorite: prefs.is_favorite(&uid),
                shown: !prefs.is_hidden(&uid) && !is_missing,
                dim: into[i].is_some() || is_missing,
                toggles: !is_missing,
                quarantined,
                duplicate: dups[i] || into[i].is_some(),
                incompatible: false,
                missing: is_missing,
                managed: !builtin && prefs.is_managed(&d.path),
                cache_idx: meta.map(|(idx, _)| *idx),
                uid,
            });
        }
    }
    for (idx, f) in cache.files.iter().enumerate() {
        let parsed_format = Format::parse(&f.format);
        let format = parsed_format.map_or("?", format_label);
        let arch = if !f.arch.is_empty() {
            f.arch.clone()
        } else {
            parsed_format.map_or_else(String::new, |fmt| detect_arch(Path::new(&f.path), fmt))
        };
        let quarantined = prefs.is_quarantined(&f.path) || f.status.failed();
        let managed = prefs.is_managed(Path::new(&f.path));
        if f.status == Status::Ok {
            for r in f.plugins.iter().filter(|r| !r.usable()) {
                rows.push(TableRow {
                    uid: String::new(),
                    name: r.name.clone(),
                    format,
                    kind: kind_label(Kind::Other),
                    vendor: r.vendor.clone(),
                    version: r.version.clone(),
                    arch: arch.clone(),
                    isolation: parsed_format.map_or("External", |fmt| isolation_label(fmt, false)),
                    status: if quarantined {
                        "quarantined".into()
                    } else {
                        "ok".into()
                    },
                    file: file_name(&f.path),
                    path: f.path.clone(),
                    note: "Not an instrument or an effect: not listed".into(),
                    favorite: false,
                    shown: false,
                    dim: true,
                    toggles: false,
                    quarantined,
                    duplicate: false,
                    incompatible: false,
                    missing: false,
                    managed,
                    cache_idx: Some(idx),
                });
            }
            continue;
        }
        let status_txt = f.status.text();
        rows.push(TableRow {
            uid: String::new(),
            name: Path::new(&f.path)
                .file_stem()
                .map_or_else(|| f.path.clone(), |s| s.to_string_lossy().into_owned()),
            format,
            kind: "-",
            vendor: String::new(),
            version: String::new(),
            arch,
            isolation: parsed_format.map_or("External", |fmt| isolation_label(fmt, false)),
            status: status_txt.into(),
            file: file_name(&f.path),
            path: f.path.clone(),
            note: f.error.clone(),
            favorite: false,
            shown: false,
            dim: f.status == Status::Unsupported,
            toggles: false,
            quarantined,
            duplicate: false,
            incompatible: f.status == Status::Unsupported,
            missing: false,
            managed,
            cache_idx: Some(idx),
        });
    }
    rows
}

/// The rows whose name, vendor or file contain `find` (any case), sorted by `col` (`rev`: reversed), then by name.
pub fn sort_filter(rows: &[TableRow], col: Col, rev: bool, find: &str) -> Vec<TableRow> {
    sort_filter_with(rows, col, rev, find, Filter::All)
}

/// Computes fuzzy highlight indices for a plugin table row's `(name, vendor)` fields.
pub fn match_row_indices(
    query: &crate::fuzzy::PreparedQuery,
    r: &TableRow,
) -> (Vec<usize>, Vec<usize>) {
    if query.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let name_m = crate::fuzzy::match_query(query, &r.name, "");
    let vendor_m = crate::fuzzy::match_query(query, &r.vendor, "");
    (
        name_m.map_or_else(Vec::new, |m| m.title_indices),
        vendor_m.map_or_else(Vec::new, |m| m.title_indices),
    )
}

fn row_fuzzy_score(query: &crate::fuzzy::PreparedQuery, r: &TableRow) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let name_p = crate::fuzzy::PreparedText::new(&r.name);
    let dn = crate::project_plugins::display_name(&r.name);
    let dn_p = (dn != r.name).then(|| crate::fuzzy::PreparedText::new(&dn));
    let dv = crate::project_plugins::display_name(&r.vendor);
    let vendor_p = crate::fuzzy::PreparedText::new(&r.vendor);
    let dv_p = (dv != r.vendor).then(|| crate::fuzzy::PreparedText::new(&dv));
    let file_p = crate::fuzzy::PreparedText::new(&r.file);
    let status_p = crate::fuzzy::PreparedText::new(&r.status);
    let arch_p = crate::fuzzy::PreparedText::new(&r.arch);
    let note_p = crate::fuzzy::PreparedText::new(&r.note);
    let fmt_p = crate::fuzzy::PreparedText::new(r.format);
    let kind_p = crate::fuzzy::PreparedText::new(r.kind);

    let mut sec: Vec<&crate::fuzzy::PreparedText> = vec![
        &vendor_p, &file_p, &status_p, &arch_p, &note_p, &fmt_p, &kind_p,
    ];
    if let Some(ref dvp) = dv_p {
        sec.push(dvp);
    }
    let mut best = crate::fuzzy::match_fields(query, &name_p, &sec).map(|m| m.score);
    if let Some(ref dnp) = dn_p
        && let Some(m) = crate::fuzzy::match_fields(query, dnp, &sec)
    {
        best = Some(best.map_or(m.score, |b| b.max(m.score)));
    }
    best
}

/// Filters `rows` by `filter` pill and `find` query using shared fuzzy search, then sorts by `col` (`rev`: reversed)
/// or relevance when searching by default name order.
pub fn sort_filter_with(
    rows: &[TableRow],
    col: Col,
    rev: bool,
    find: &str,
    filter: Filter,
) -> Vec<TableRow> {
    let query = crate::fuzzy::PreparedQuery::new(find);
    let mut scored: Vec<(i32, TableRow)> = rows
        .iter()
        .filter(|r| match filter {
            Filter::All => true,
            Filter::Instruments => r.kind == "Instrument",
            Filter::Effects => r.kind == "Effect",
            Filter::Favorites => r.favorite,
            Filter::Quarantined => r.quarantined,
            Filter::Duplicates => r.duplicate,
            Filter::Incompatible => r.incompatible || r.missing,
        })
        .filter_map(|r| row_fuzzy_score(&query, r).map(|sc| (sc, r.clone())))
        .collect();
    if !query.is_empty() && col == Col::Name && !rev {
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
                .then_with(|| a.1.format.cmp(b.1.format))
        });
        return scored.into_iter().map(|(_, r)| r).collect();
    }
    let mut v: Vec<TableRow> = scored.into_iter().map(|(_, r)| r).collect();
    let text = |r: &TableRow| -> String {
        match col {
            Col::Star => (if r.favorite { "0" } else { "1" }).into(),
            Col::Show => (if r.shown { "0" } else { "1" }).into(),
            Col::Name => String::new(),
            Col::Format => r.format.to_lowercase(),
            Col::Type => r.kind.to_lowercase(),
            Col::Vendor => r.vendor.to_lowercase(),
            Col::Status => r.status.to_lowercase(),
            Col::File => r.file.to_lowercase(),
        }
    };
    v.sort_by_cached_key(|r| (text(r), r.name.to_lowercase(), r.format));
    if rev {
        v.reverse();
    }
    v
}

/// Scan progress, for the status line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub file: String,
    /// No cache yet: the hint bar says "Looking for plugins...".
    pub first: bool,
}

/// What the views read (`State::plugdb`): the choices, the last scan, the lists, the table and its view.
#[derive(Debug)]
pub struct Db {
    pub prefs: Prefs,
    pub cache: Cache,
    pub lists: Lists,
    /// Every table row (`table`); `rows` = these sorted and filtered.
    pub all_rows: Vec<TableRow>,
    pub rows: Vec<TableRow>,
    pub sort: (Col, bool),
    pub filter: Filter,
    pub find: String,
    /// Typing goes into the Find box.
    pub finding: bool,
    /// First table row shown.
    pub top: usize,
    /// Currently selected row index in `rows` for the detail inspector.
    pub selected: Option<usize>,
    /// While a scan runs.
    pub progress: Option<Progress>,
}

impl Default for Db {
    fn default() -> Db {
        Db {
            prefs: Prefs::default(),
            cache: Cache::default(),
            lists: Lists::default(),
            all_rows: Vec::new(),
            rows: Vec::new(),
            sort: (Col::Name, false),
            filter: Filter::All,
            find: String::new(),
            finding: false,
            top: 0,
            selected: None,
            progress: None,
        }
    }
}

impl Db {
    /// Rebuilds the lists and the table from the plugins the host knows.
    pub fn rebuild(&mut self, plugins: &crate::plugins::Plugins) {
        self.lists = lists(
            &plugins.available,
            &plugins.effects,
            &self.prefs,
            &plugins.missing,
        );
        self.all_rows = table(
            &plugins.available,
            &plugins.effects,
            &self.cache,
            &self.prefs,
            &plugins.missing,
        );
        self.refilter();
    }

    /// Re-sorts and re-filters the table (sort column, filter pill, Find text).
    pub fn refilter(&mut self) {
        let sel_key = self
            .selected_row()
            .map(|r| (r.path.clone(), r.uid.clone(), r.name.clone()));
        self.rows = sort_filter_with(
            &self.all_rows,
            self.sort.0,
            self.sort.1,
            &self.find,
            self.filter,
        );
        self.top = self.top.min(self.rows.len().saturating_sub(1));
        self.selected = sel_key.and_then(|(p, u, n)| {
            self.rows
                .iter()
                .position(|r| r.path == p && r.uid == u && r.name == n)
        });
    }

    /// Currently selected table row, if any.
    pub fn selected_row(&self) -> Option<&TableRow> {
        self.selected.and_then(|i| self.rows.get(i))
    }

    /// Item count for each `Filter` pill across `all_rows`.
    pub fn filter_count(&self, f: Filter) -> usize {
        self.all_rows
            .iter()
            .filter(|r| match f {
                Filter::All => true,
                Filter::Instruments => r.kind == "Instrument",
                Filter::Effects => r.kind == "Effect",
                Filter::Favorites => r.favorite,
                Filter::Quarantined => r.quarantined,
                Filter::Duplicates => r.duplicate,
                Filter::Incompatible => r.incompatible || r.missing,
            })
            .count()
    }

    /// The Scanning group's status line (§2).
    pub fn status_line(&self) -> String {
        if let Some(p) = &self.progress {
            return if p.total == 0 {
                "Looking for plugin files...".into()
            } else {
                format!("Scanning {} of {}: {}", p.done, p.total, p.file)
            };
        }
        let files = self.cache.files.len();
        let plugins = self.cache.uids().len();
        let errors = self.cache.errors();
        let mut s = format!(
            "{plugins} plugin{} in {files} file{}",
            if plugins == 1 { "" } else { "s" },
            if files == 1 { "" } else { "s" }
        );
        if errors > 0 {
            s.push_str(&format!(", {errors} with errors"));
        }
        s
    }
}

/// A library that only lists descriptors (nothing is loaded): plugin lists for tests.
#[cfg(any(test, feature = "test-util"))]
pub struct Listed(PathBuf, Vec<Descriptor>);

#[cfg(any(test, feature = "test-util"))]
impl host::Library for Listed {
    fn path(&self) -> &Path {
        &self.0
    }
    fn plugins(&self) -> &[Descriptor] {
        &self.1
    }
    fn create(self: std::sync::Arc<Self>, _: &str) -> Result<host::SharedPlugin, String> {
        Err("not loadable".into())
    }
}

/// A CLAP plugin `name` that can be listed but not loaded (tests).
#[cfg(any(test, feature = "test-util"))]
pub fn fake(name: &str, kind: Kind) -> Available {
    let d = Descriptor {
        format: Format::Clap,
        id: format!("test.{}", name.to_lowercase().replace(' ', "-")),
        name: name.into(),
        vendor: "Test".into(),
        version: "1.0".into(),
        features: Vec::new(),
        kind,
        path: PathBuf::from(format!("C:/Plugins/{name}.clap")),
    };
    Available {
        lib: std::sync::Arc::new(Listed(d.path.clone(), vec![d.clone()])),
        desc: d,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn external_legacy_sampler_remains_identifiable_and_searchable_by_its_display_name() {
        let plugin = fake("Lemon Sampler", Kind::Instrument);
        let uid = plugin.desc.uid();
        let rows = table(
            &[plugin],
            &[],
            &Cache::default(),
            &Prefs::default(),
            &HashSet::new(),
        );
        let found = sort_filter(&rows, Col::Name, false, "Lemon Sampler");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Lemon Sampler");
        assert_eq!(found[0].uid, uid);
        assert_eq!(
            crate::project_plugins::display_name(&found[0].name),
            "Haze Sampler"
        );
        assert_eq!(
            sort_filter(&rows, Col::Name, false, "Lemon Sampler").len(),
            1
        );
    }

    fn desc(
        format: Format,
        id: &str,
        name: &str,
        vendor: &str,
        kind: Kind,
        features: &[&str],
    ) -> Descriptor {
        Descriptor {
            format,
            id: id.into(),
            name: name.into(),
            vendor: vendor.into(),
            version: "1.0".into(),
            features: features.iter().map(|s| s.to_string()).collect(),
            kind,
            path: PathBuf::from(format!("C:/Plugins/{name}.{}", format.as_str())),
        }
    }

    pub fn avail(d: Descriptor) -> Available {
        Available {
            lib: Arc::new(Listed(d.path.clone(), vec![d.clone()])),
            desc: d,
        }
    }

    fn fx(format: Format, id: &str, name: &str, vendor: &str) -> Available {
        avail(desc(
            format,
            id,
            name,
            vendor,
            Kind::Effect,
            &["audio-effect", "reverb"],
        ))
    }

    fn labels(l: &[Entry]) -> Vec<&str> {
        l.iter().map(|e| e.label.as_str()).collect()
    }

    #[test]
    fn markers_and_vendors() {
        assert_eq!(strip_marker("Serum (x64) VST3"), "Serum");
        assert_eq!(strip_marker("Vital (CLAP)"), "Vital");
        assert_eq!(strip_marker("VST"), "VST");
        assert_eq!(strip_marker("Surge XT"), "Surge XT");
        assert!(vendors_match("FabFilter", "Fabfilter Software Instruments"));
        assert!(vendors_match("", "Anyone"));
        assert!(!vendors_match("Xfer Records", "Vital Audio"));
    }

    /// Installed bundles of built-in plugins are not scanned: the built-in copy is used, but retired effects are not.
    #[test]
    fn installed_copies_of_built_in_plugins_are_skipped() {
        for name in [
            "Haze Sampler.clap",
            "Lemon Sampler.vst3",
            "HazEQ.vst3",
            "HazeComp.clap",
            "HazeVerb.vst3",
            "HazeWave.clap",
        ] {
            assert!(
                builtin_file(Path::new(&format!("/Library/Audio/Plug-Ins/{name}"))),
                "{name}"
            );
        }
        assert!(!builtin_file(Path::new(
            "/Library/Audio/Plug-Ins/Lemon Chorus.vst3"
        )));
        assert!(!builtin_file(Path::new(
            "/Library/Audio/Plug-Ins/Lemon Stereo Shaper.clap"
        )));
        assert!(!builtin_file(Path::new(
            "/Library/Audio/Plug-Ins/Surge XT.clap"
        )));
    }

    /// Combining (spec: ui/plugin-manager.md §3): one entry per plugin in the preferred format, the next format when the
    /// preferred copy is hidden, format labels when combining is off.
    #[test]
    fn formats_combine_by_preference() {
        let list = vec![
            fx(Format::Clap, "com.u.verb", "Verb", "U Audio"),
            fx(Format::Vst3, "AAAA", "Verb", "U Audio Inc."),
            fx(Format::Clap, "com.x.other", "Other Verb", "X"),
            fx(Format::Vst3, "BBBB", "Verb", "Somebody Else"),
        ];
        let mut prefs = Prefs::default();
        let none = HashSet::new();
        let l = lists(&[], &list, &prefs, &none);
        // VST3 first: the U Audio CLAP copy goes; another vendor's "Verb" stays (same format: no format labels).
        assert_eq!(
            l.fx.iter().map(|e| e.index).collect::<Vec<_>>(),
            vec![2, 1, 3]
        );
        assert_eq!(labels(&l.fx), vec!["Other Verb", "Verb", "Verb"]);
        assert_eq!(
            combined_into(&list, &prefs, &none),
            vec![Some(1), None, None, None]
        );
        prefs.prefer = Prefer::Clap;
        let l = lists(&[], &list, &prefs, &none);
        assert!(l.fx.iter().any(|e| e.index == 0) && !l.fx.iter().any(|e| e.index == 1));
        // Hiding the preferred copy lists the next one.
        prefs.toggle_hidden("clap:com.u.verb");
        let l = lists(&[], &list, &prefs, &none);
        assert!(l.fx.iter().any(|e| e.index == 1) && !l.fx.iter().any(|e| e.index == 0));
        // Off: every format, labelled.
        prefs = Prefs {
            combine: false,
            ..Prefs::default()
        };
        let l = lists(&[], &list, &prefs, &none);
        assert_eq!(
            labels(&l.fx),
            vec!["Other Verb", "Verb (CLAP)", "Verb (VST3)", "Verb (VST3)"]
        );
        // Missing plugins are not listed and do not win.
        let gone: HashSet<String> = ["vst3:AAAA".to_string()].into();
        let l = lists(&[], &list, &Prefs::default(), &gone);
        assert!(l.fx.iter().any(|e| e.index == 0) && !l.fx.iter().any(|e| e.index == 1));
    }

    /// A VST2 copy of a plugin is listed after its VST3 and CLAP copies, unless VST2 is the preferred format.
    #[test]
    fn vst2_copies_rank_after_vst3_and_clap_unless_preferred() {
        let list = vec![
            fx(Format::Vst2, "56657262", "Verb", "U Audio"),
            fx(Format::Clap, "com.u.verb", "Verb", "U Audio"),
            fx(Format::Vst3, "AAAA", "Verb", "U Audio"),
        ];
        let none = HashSet::new();
        let mut prefs = Prefs::default();
        assert_eq!(
            combined_into(&list, &prefs, &none),
            vec![Some(2), Some(2), None]
        );
        prefs.prefer = Prefer::Clap;
        assert_eq!(
            combined_into(&list, &prefs, &none),
            vec![Some(1), None, Some(1)]
        );
        prefs.prefer = Prefer::Vst2;
        assert_eq!(
            combined_into(&list, &prefs, &none),
            vec![None, Some(0), Some(0)]
        );
        // Without the CLAP and VST3 copies, the VST2 one is listed whatever the preference.
        prefs.prefer = Prefer::Vst3;
        prefs.toggle_hidden("clap:com.u.verb");
        prefs.toggle_hidden("vst3:AAAA");
        assert_eq!(combined_into(&list, &prefs, &none), vec![None, None, None]);
        let off = Prefs {
            combine: false,
            ..Prefs::default()
        };
        assert_eq!(
            labels(&lists(&[], &list, &off, &none).fx),
            vec!["Verb (CLAP)", "Verb (VST2)", "Verb (VST3)"]
        );
    }

    #[test]
    fn categories_follow_the_feature_tables() {
        let c = |kind, f: &[&str]| category(&desc(Format::Clap, "x", "X", "", kind, f));
        assert_eq!(
            c(Kind::Instrument, &["instrument", "synthesizer", "stereo"]),
            "Synth"
        );
        assert_eq!(c(Kind::Instrument, &["Instrument", "Drum"]), "Drum");
        assert_eq!(c(Kind::Instrument, &["instrument"]), "Other");
        assert_eq!(c(Kind::Effect, &["Fx", "EQ"]), "EQ");
        assert_eq!(
            c(Kind::Effect, &["audio-effect", "compressor", "limiter"]),
            "Dynamics"
        );
        assert_eq!(c(Kind::Effect, &["Fx", "Pitch Shift"]), "Pitch");
        assert_eq!(c(Kind::Effect, &["audio-effect", "mono"]), "Other");
        assert_eq!(categories(true).last(), Some("Other"));
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("os_plugdb_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Discovery (§4): .clap files (bundles on macOS) and .vst3 bundles, recursively, not inside bundles; standard folders only for their
    /// format; switched-off folders and built-in Lemon plugin files (also by their earlier "Open" names) are skipped.
    #[test]
    fn discovery_finds_plugin_files() {
        let d = temp("discover");
        let w = |p: &str| {
            let p = d.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        };
        w("added/Vendor/Synth.clap");
        w("added/Vendor/Deep/Er/Fx.vst3");
        w("added/Bundle.vst3/Contents/x86_64-win/Bundle.vst3");
        w("added/Bundle.vst3/Contents/x86_64-win/Inner.clap");
        w("added/Haze Sampler.clap");
        w("added/Open Parametric EQ 2.vst3/Contents/x86_64-win/Open Parametric EQ 2.vst3");
        w("added/readme.txt");
        // A macOS CLAP bundle: a plugin on macOS, a plain folder elsewhere.
        w("added/Mac/Keys.clap/Contents/MacOS/Keys");
        w("clap/OnlyClap.clap");
        w("clap/NotHere.vst3");
        w("off/Hidden.clap");
        let dirs = vec![
            SearchDir {
                path: d.join("clap"),
                kind: DirKind::Standard(Format::Clap),
                on: true,
            },
            SearchDir {
                path: d.join("added"),
                kind: DirKind::Added,
                on: true,
            },
            SearchDir {
                path: d.join("off"),
                kind: DirKind::Added,
                on: false,
            },
            SearchDir {
                path: d.join("added").join("Vendor"),
                kind: DirKind::Added,
                on: true,
            },
        ];
        let found = discover(&dirs, Vec::new());
        let names: Vec<(String, Format)> = found
            .iter()
            .map(|f| {
                (
                    f.path
                        .strip_prefix(&d)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                    f.format,
                )
            })
            .collect();
        let mut want = vec![
            ("clap/OnlyClap.clap".to_string(), Format::Clap),
            ("added/Bundle.vst3".to_string(), Format::Vst3),
        ];
        if cfg!(target_os = "macos") {
            want.push(("added/Mac/Keys.clap".to_string(), Format::Clap));
        }
        want.extend([
            ("added/Vendor/Deep/Er/Fx.vst3".to_string(), Format::Vst3),
            ("added/Vendor/Synth.clap".to_string(), Format::Clap),
        ]);
        assert_eq!(names, want);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// VST2 plugins: `.vst` bundles on macOS; elsewhere libraries with the plugin extension only when they export a VST2
    /// entry point (`vst2::is_plugin` reads the export table: an ordinary library gets no scanner).
    #[cfg(feature = "vst2")]
    #[test]
    fn discovery_finds_vst2_plugins() {
        let d = temp("discover_vst2");
        let ext = vst2::EXTENSION;
        let bundle =
            |p: &str| std::fs::create_dir_all(d.join(p).join("Contents").join("MacOS")).unwrap();
        let file = |p: &str| {
            std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            std::fs::write(d.join(p), b"not a library").unwrap();
        };
        if cfg!(target_os = "macos") {
            bundle("vst2/Synth.vst");
            bundle("added/Vendor/Fx.vst");
            bundle("vst3/NotHere.vst");
        } else {
            file(&format!("vst2/Support.{ext}"));
            file(&format!("added/Helper.{ext}"));
        }
        file("vst2/readme.txt");
        let dirs = vec![
            SearchDir {
                path: d.join("vst2"),
                kind: DirKind::Standard(Format::Vst2),
                on: true,
            },
            SearchDir {
                path: d.join("vst3"),
                kind: DirKind::Standard(Format::Vst3),
                on: true,
            },
            SearchDir {
                path: d.join("added"),
                kind: DirKind::Added,
                on: true,
            },
        ];
        let found: Vec<(String, Format)> = discover(&dirs, Vec::new())
            .iter()
            .map(|f| {
                (
                    f.path
                        .strip_prefix(&d)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                    f.format,
                )
            })
            .collect();
        let want: Vec<(String, Format)> = if cfg!(target_os = "macos") {
            vec![
                ("vst2/Synth.vst".into(), Format::Vst2),
                ("added/Vendor/Fx.vst".into(), Format::Vst2),
            ]
        } else {
            vec![]
        };
        assert_eq!(found, want);
        // The standard VST2 folders are listed, tagged.
        let dirs = search_dirs(&Prefs::default());
        assert!(
            dirs.iter()
                .any(|s| s.kind == DirKind::Standard(Format::Vst2) && s.tag() == "VST2")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A plugin this program cannot load (a 32-bit one) is listed as not supported, dimmed and with its reason: not
    /// an error in the scan's report, and not tried again by "Rescan plugins with errors".
    #[test]
    fn plugins_that_cannot_load_here_are_not_errors() {
        let d = temp("unsupported");
        std::fs::write(d.join("Old.dll"), b"plugin").unwrap();
        let found = vec![Found {
            path: d.join("Old.dll"),
            format: Format::Vst2,
        }];
        let tries = AtomicUsize::new(0);
        let scan = |_: &Path, _: Format| {
            tries.fetch_add(1, Ordering::Relaxed);
            Scanned::failed(
                Status::Unsupported,
                "a 32-bit plugin, which a 64-bit program cannot load",
            )
        };
        let progress = |_: usize, _: usize, _: &Path| {};
        let first = sweep(
            &found,
            &Cache::default(),
            Mode::Changed,
            false,
            1,
            &scan,
            &progress,
        );
        assert_eq!(first.files[0].status, Status::Unsupported);
        assert_eq!(compare(&Cache::default(), &first).errors, 0);
        sweep(&found, &first, Mode::Changed, true, 1, &scan, &progress);
        assert_eq!(
            tries.load(Ordering::Relaxed),
            1,
            "not scanned again with the errors"
        );
        let rows = table(&[], &[], &first, &Prefs::default(), &HashSet::new());
        assert_eq!(
            (rows[0].status.as_str(), rows[0].format, rows[0].dim),
            ("not supported", "VST2", true)
        );
        assert!(rows[0].note.contains("32-bit"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The sweep (§4 "Cache"): unchanged files keep their result, changed and new ones are scanned, failed ones only
    /// with the option, Rescan all scans everything, gone files drop out; the report counts the changes.
    #[test]
    fn sweep_reuses_unchanged_files() {
        let d = temp("sweep");
        for f in ["A.clap", "B.clap", "Bad.clap"] {
            std::fs::write(d.join(f), b"plugin").unwrap();
        }
        let found = |names: &[&str]| {
            names
                .iter()
                .map(|n| Found {
                    path: d.join(n),
                    format: Format::Clap,
                })
                .collect::<Vec<_>>()
        };
        let scanned = Mutex::new(Vec::<String>::new());
        let scan = |p: &Path, _: Format| -> Scanned {
            let n = p.file_stem().unwrap().to_string_lossy().into_owned();
            scanned.lock().unwrap().push(n.clone());
            if n == "Bad" {
                return Scanned::failed(Status::Crashed, "ended with error 0xC0000005");
            }
            Scanned::ok(vec![Record {
                id: format!("id.{n}"),
                name: n,
                vendor: String::new(),
                version: String::new(),
                features: vec![],
                kind: "effect".into(),
            }])
        };
        let progress = |_: usize, _: usize, _: &Path| {};
        let take = || std::mem::take(&mut *scanned.lock().unwrap());
        let first = sweep(
            &found(&["A.clap", "B.clap", "Bad.clap"]),
            &Cache::default(),
            Mode::Changed,
            false,
            4,
            &scan,
            &progress,
        );
        let mut s = take();
        s.sort();
        assert_eq!(s, vec!["A", "B", "Bad"]);
        assert_eq!(
            first.files.iter().map(|f| f.status).collect::<Vec<_>>(),
            vec![Status::Ok, Status::Ok, Status::Crashed]
        );
        let r = compare(&Cache::default(), &first);
        assert_eq!((r.added, r.total, r.errors), (2, 2, 1));
        assert_eq!(
            r.message(),
            "Plugin scan: 2 new plugins (2 in all), 1 file with errors"
        );
        // Nothing changed: nothing scanned.
        let again = sweep(
            &found(&["A.clap", "B.clap", "Bad.clap"]),
            &first,
            Mode::Changed,
            false,
            4,
            &scan,
            &progress,
        );
        assert!(take().is_empty());
        assert_eq!(again, first);
        assert_eq!(compare(&first, &again).message(), "Plugin scan: no changes");
        // With the option the failed file is tried again; a changed file is scanned; a gone file drops out.
        std::fs::write(d.join("B.clap"), b"plugin, a newer version").unwrap();
        let next = sweep(
            &found(&["B.clap", "Bad.clap"]),
            &first,
            Mode::Changed,
            true,
            2,
            &scan,
            &progress,
        );
        let mut s = take();
        s.sort();
        assert_eq!(s, vec!["B", "Bad"]);
        assert_eq!(next.files.len(), 2);
        assert_eq!(compare(&first, &next).gone, 1);
        // Rescan all.
        sweep(
            &found(&["B.clap", "Bad.clap"]),
            &next,
            Mode::All,
            false,
            1,
            &scan,
            &progress,
        );
        assert_eq!(take().len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rescan_one_keeps_other_files_and_rechecks_the_selected_file() {
        let d = temp("rescan_one");
        let found: Vec<_> = ["A.clap", "B.clap"]
            .into_iter()
            .map(|name| {
                let path = d.join(name);
                std::fs::write(&path, b"plugin").unwrap();
                Found {
                    path,
                    format: Format::Clap,
                }
            })
            .collect();
        let scanned = Mutex::new(Vec::new());
        let scan = |path: &Path, _: Format| {
            scanned.lock().unwrap().push(path.to_path_buf());
            Scanned::failed(Status::Error, "test")
        };
        let progress = |_: usize, _: usize, _: &Path| {};
        let first = sweep(
            &found,
            &Cache::default(),
            Mode::All,
            false,
            1,
            &scan,
            &progress,
        );
        scanned.lock().unwrap().clear();
        let next = sweep(&found, &first, Mode::One(1), true, 1, &scan, &progress);
        assert_eq!(*scanned.lock().unwrap(), vec![found[1].path.clone()]);
        assert_eq!(next.files[0], first.files[0]);
        assert_eq!(next.version, SCAN_VERSION);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn partial_scan_errors_are_retried_only_when_requested() {
        let d = temp("partial_scan");
        let path = d.join("Multi.clap");
        std::fs::write(&path, b"plugin").unwrap();
        let found = [Found {
            path,
            format: Format::Clap,
        }];
        let attempts = AtomicUsize::new(0);
        let scan = |_: &Path, _: Format| {
            attempts.fetch_add(1, Ordering::Relaxed);
            Scanned {
                status: Status::Ok,
                error: "Second class: activation failed".into(),
                plugins: vec![Record {
                    id: "working".into(),
                    name: "Working".into(),
                    vendor: String::new(),
                    version: String::new(),
                    features: Vec::new(),
                    kind: "instrument".into(),
                }],
            }
        };
        let progress = |_: usize, _: usize, _: &Path| {};
        let first = sweep(
            &found,
            &Cache::default(),
            Mode::Changed,
            false,
            1,
            &scan,
            &progress,
        );
        assert_eq!(compare(&Cache::default(), &first).errors, 1);
        sweep(&found, &first, Mode::Changed, false, 1, &scan, &progress);
        assert_eq!(attempts.load(Ordering::Relaxed), 1);
        sweep(&found, &first, Mode::Changed, true, 1, &scan, &progress);
        assert_eq!(attempts.load(Ordering::Relaxed), 2);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn same_size_plugin_changed_within_a_second_is_rescanned() {
        use std::fs::{File, FileTimes};
        use std::time::{Duration, UNIX_EPOCH};

        let d = temp("precise_stamp");
        let path = d.join("Changed.clap");
        std::fs::write(&path, b"first").unwrap();
        let set_time = |millis| {
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_times(
                    FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_millis(millis)),
                )
                .unwrap();
        };
        set_time(1_700_000_000_100);
        let found = [Found {
            path: path.clone(),
            format: Format::Clap,
        }];
        let attempts = AtomicUsize::new(0);
        let scan = |_: &Path, _: Format| {
            attempts.fetch_add(1, Ordering::Relaxed);
            Scanned::failed(Status::Error, "test")
        };
        let progress = |_: usize, _: usize, _: &Path| {};
        let first = sweep(
            &found,
            &Cache::default(),
            Mode::Changed,
            false,
            1,
            &scan,
            &progress,
        );
        std::fs::write(&path, b"other").unwrap();
        set_time(1_700_000_000_900);
        sweep(&found, &first, Mode::Changed, false, 1, &scan, &progress);
        assert_eq!(attempts.load(Ordering::Relaxed), 2);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn files_round_trip_and_take_defaults() {
        let p: Prefs =
            serde_json::from_str(r#"{"prefer":"clap","folders":[{"path":"D:\\Plugins"}]}"#)
                .unwrap();
        assert_eq!(p.prefer, Prefer::Clap);
        assert!(p.combine && p.startup_scan && p.folders[0].on);
        let text = serde_json::to_string(&p).unwrap();
        assert!(text.contains("\"menu_view\":\"categories\""));
        assert_eq!(serde_json::from_str::<Prefs>(&text).unwrap(), p);
        let c = Cache {
            version: 1,
            files: vec![FileScan {
                path: "a.clap".into(),
                format: "clap".into(),
                size: 3,
                modified: 4,
                status: Status::Timeout,
                error: "x".into(),
                plugins: vec![],
                ..FileScan::default()
            }],
        };
        let text = serde_json::to_string(&c).unwrap();
        assert!(text.contains("\"status\":\"timeout\""));
        assert_eq!(serde_json::from_str::<Cache>(&text).unwrap(), c);
    }

    #[test]
    fn folders_toggle_and_table_sorts() {
        let mut p = Prefs::default();
        let d = PathBuf::from("D:/My Plugins");
        assert!(p.add_folder(&d));
        // The same folder spelled another way: case and separators count only on Windows.
        let again = if cfg!(windows) {
            "d:\\my plugins\\"
        } else {
            "D:/My Plugins/"
        };
        assert!(!p.add_folder(Path::new(again)), "the same folder once");
        p.toggle_folder(&d);
        assert!(!p.folders[0].on);
        if let Some(std) = search_dirs(&p)
            .into_iter()
            .find(|s| s.kind != DirKind::Added)
        {
            p.toggle_folder(&std.path);
            assert!(
                !search_dirs(&p)
                    .iter()
                    .find(|s| s.path == std.path)
                    .unwrap()
                    .on
            );
            p.toggle_folder(&std.path);
            assert!(p.standard_off.is_empty());
        }
        p.remove_folder(&d);
        assert!(p.folders.is_empty());

        let gens = vec![
            avail(desc(
                Format::Vst3,
                "S1",
                "Zeta",
                "B",
                Kind::Instrument,
                &["Instrument", "Synth"],
            )),
            avail(desc(
                Format::Clap,
                "s2",
                "alpha",
                "A",
                Kind::Instrument,
                &[],
            )),
        ];
        let mut prefs = Prefs::default();
        prefs.toggle_favorite("clap:s2");
        let cache = Cache {
            version: 1,
            files: vec![FileScan {
                path: "C:/x/Broken.vst3".into(),
                format: "vst3".into(),
                size: 0,
                modified: 0,
                status: Status::Error,
                error: "no factory".into(),
                plugins: vec![],
                ..FileScan::default()
            }],
        };
        let rows = table(&gens, &[], &cache, &prefs, &HashSet::new());
        assert_eq!(rows.len(), 3);
        let by_name = sort_filter(&rows, Col::Name, false, "");
        assert_eq!(
            by_name.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            vec!["alpha", "Broken", "Zeta"]
        );
        let starred = sort_filter(&rows, Col::Star, false, "");
        assert_eq!(starred[0].name, "alpha");
        let found = sort_filter(&rows, Col::Name, true, "BROK");
        assert_eq!(found.len(), 1);
        assert_eq!(
            (
                found[0].status.as_str(),
                found[0].note.as_str(),
                found[0].toggles,
                found[0].quarantined
            ),
            ("error", "no factory", false, true)
        );
    }
}
