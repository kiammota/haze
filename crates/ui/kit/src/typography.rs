// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared, on-demand font discovery and storage for UI and plugin text.
//!
//! A book stores metadata for each face, including individual faces of collections.
//! Font bytes are loaded on demand and shared through `Arc`; the book retains at most
//! its configured byte budget. Discovery is explicit and never runs at startup.

use std::collections::{HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use swash::{FontDataRef, StringId};

mod layout;
pub use layout::{ShapedGlyph, ShapedLine, TextLayout};
mod raster;
pub use raster::TextRenderer;
pub(crate) use raster::draw_line;

/// The bundled UI face, available to native plugins without a filesystem path.
pub const BUNDLED_UI_FONT: &[u8] = crate::text::CUPRUM;

const MAX_FILE_BYTES: u64 = 64 << 20;
const DEFAULT_CACHE_BYTES: usize = 64 << 20;

/// A face identifier, valid for the book that issued it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontId(usize);

/// A variable font axis in design units.
#[derive(Debug, Clone, PartialEq)]
pub struct FontAxis {
    pub tag: [u8; 4],
    pub min: f32,
    pub default: f32,
    pub max: f32,
}

/// Metadata for a single face in a TTF, OTF, TTC or OTC file.
#[derive(Debug, Clone)]
pub struct FontInfo {
    pub id: FontId,
    /// Empty for fonts registered from memory.
    pub path: PathBuf,
    pub index: usize,
    pub family: String,
    pub style: String,
    pub weight: u16,
    pub italic: bool,
    pub axes: Vec<FontAxis>,
    fingerprint: u64,
    coverage: Vec<(u32, u32)>,
}

impl FontInfo {
    fn covers(&self, text: &str) -> bool {
        text.chars().all(|c| {
            let code = u32::from(c);
            if c.is_control()
                || matches!(code, 0x200c..=0x200d | 0xfe00..=0xfe0f | 0xe0100..=0xe01ef)
            {
                return true;
            }
            let i = self.coverage.partition_point(|&(_, end)| end < code);
            self.coverage
                .get(i)
                .is_some_and(|&(start, _)| start <= code)
        })
    }
}

pub struct FontBook {
    faces: Vec<FontInfo>,
    files: HashMap<PathBuf, Vec<FontId>>,
    memory: HashMap<u64, Arc<[u8]>>,
    memory_bytes: usize,
    cache: VecDeque<(PathBuf, Arc<[u8]>)>,
    cache_bytes: usize,
    budget: usize,
    discovered: bool,
}

impl Default for FontBook {
    fn default() -> Self {
        Self::new(DEFAULT_CACHE_BYTES)
    }
}

impl FontBook {
    pub fn new(cache_bytes: usize) -> Self {
        Self {
            faces: Vec::new(),
            files: HashMap::new(),
            memory: HashMap::new(),
            memory_bytes: 0,
            cache: VecDeque::new(),
            cache_bytes: 0,
            budget: cache_bytes,
            discovered: false,
        }
    }

    pub fn faces(&self) -> &[FontInfo] {
        &self.faces
    }

    pub fn info(&self, id: FontId) -> Option<&FontInfo> {
        self.faces.get(id.0)
    }

    /// Register every face in a file. Re-registering the same path returns the same IDs.
    pub fn register(&mut self, path: impl AsRef<Path>) -> io::Result<Vec<FontId>> {
        let path = path.as_ref().canonicalize()?;
        if let Some(ids) = self.files.get(&path) {
            return Ok(ids.clone());
        }
        let data = self.load(&path)?;
        let ids = self.register_data(&path, &data)?;
        self.files.insert(path, ids.clone());
        Ok(ids)
    }

    /// Register an in-memory font or collection, for example a font embedded in a plugin.
    /// Memory fonts remain available until the book is dropped and share the byte budget
    /// with the file cache. Registration fails if the resident fonts exceed that budget.
    pub fn register_bytes(&mut self, bytes: impl Into<Arc<[u8]>>) -> io::Result<Vec<FontId>> {
        let data = bytes.into();
        if data.len() as u64 > MAX_FILE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "font file exceeds size limit",
            ));
        }
        let key = fingerprint(&data);
        if let Some(existing) = self.memory.get(&key) {
            if existing.as_ref() != data.as_ref() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "font fingerprint collision",
                ));
            }
            return Ok(self
                .faces
                .iter()
                .filter(|f| f.path.as_os_str().is_empty() && f.fingerprint == key)
                .map(|f| f.id)
                .collect());
        }
        if data.len() > self.budget.saturating_sub(self.memory_bytes) {
            return Err(io::Error::new(
                io::ErrorKind::OutOfMemory,
                "resident fonts exceed cache budget",
            ));
        }
        let ids = self.register_data(Path::new(""), &data)?;
        self.memory_bytes += data.len();
        while self.cache_bytes + self.memory_bytes > self.budget {
            let (_, old) = self.cache.pop_front().unwrap();
            self.cache_bytes -= old.len();
        }
        self.memory.insert(key, data);
        Ok(ids)
    }

    fn register_data(&mut self, path: &Path, data: &[u8]) -> io::Result<Vec<FontId>> {
        let fonts = FontDataRef::new(data)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid font file"))?;
        let fingerprint = fingerprint(data);
        let mut ids = Vec::new();
        for (index, font) in fonts.fonts().enumerate() {
            let names = font.localized_strings();
            let name = |id| {
                names
                    .find_by_id(id, Some("en"))
                    .map(|s| s.chars().collect::<String>())
            };
            let family = name(StringId::TypographicFamily)
                .or_else(|| name(StringId::Family))
                .unwrap_or_default();
            let style = name(StringId::TypographicSubFamily)
                .or_else(|| name(StringId::SubFamily))
                .unwrap_or_default();
            let attrs = font.attributes();
            let italic = !matches!(attrs.style(), swash::Style::Normal);
            let axes = font
                .variations()
                .map(|axis| FontAxis {
                    tag: axis.tag().to_be_bytes(),
                    min: axis.min_value(),
                    default: axis.default_value(),
                    max: axis.max_value(),
                })
                .collect();
            let mut codes = Vec::new();
            font.charmap().enumerate(|code, glyph| {
                if glyph != 0 {
                    codes.push(code);
                }
            });
            codes.sort_unstable();
            codes.dedup();
            let mut coverage: Vec<(u32, u32)> = Vec::new();
            for code in codes {
                if let Some((_, end)) = coverage.last_mut()
                    && end.checked_add(1) == Some(code)
                {
                    *end = code;
                } else {
                    coverage.push((code, code));
                }
            }
            let id = FontId(self.faces.len());
            self.faces.push(FontInfo {
                id,
                path: path.to_path_buf(),
                index,
                family,
                style,
                weight: attrs.weight().0,
                italic,
                axes,
                fingerprint,
                coverage,
            });
            ids.push(id);
        }
        if ids.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "font collection is empty",
            ));
        }
        Ok(ids)
    }

    /// Discover installed fonts when requested. Unreadable or unsupported files are skipped.
    pub fn discover_system(&mut self) -> &[FontInfo] {
        if !self.discovered {
            self.discovered = true;
            let mut paths = Vec::new();
            for dir in system_dirs() {
                collect_fonts(&dir, &mut paths);
            }
            paths = paths
                .into_iter()
                .filter_map(|path| path.canonicalize().ok())
                .collect();
            paths.sort();
            paths.dedup();
            for path in paths {
                let _ = self.register(path);
            }
        }
        &self.faces
    }

    /// Load the file containing this face. Returned data survives cache eviction.
    pub fn data(&mut self, id: FontId) -> io::Result<Arc<[u8]>> {
        let info = self
            .info(id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "unknown font"))?;
        if info.path.as_os_str().is_empty() {
            return self
                .memory
                .get(&info.fingerprint)
                .cloned()
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "missing memory font"));
        }
        let path = info.path.clone();
        self.load(&path)
    }

    pub fn cached_bytes(&self) -> usize {
        self.cache_bytes + self.memory_bytes
    }

    fn load(&mut self, path: &Path) -> io::Result<Arc<[u8]>> {
        if let Some(i) = self.cache.iter().position(|(p, _)| p == path) {
            let entry = self.cache.remove(i).unwrap();
            let data = Arc::clone(&entry.1);
            self.cache.push_back(entry);
            return Ok(data);
        }
        if std::fs::metadata(path)?.len() > MAX_FILE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "font file exceeds size limit",
            ));
        }
        let data: Arc<[u8]> = std::fs::read(path)?.into();
        if let Some(ids) = self.files.get(path)
            && ids
                .first()
                .is_some_and(|id| self.faces[id.0].fingerprint != fingerprint(&data))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "registered font file changed",
            ));
        }
        if data.len() <= self.budget.saturating_sub(self.memory_bytes) {
            while self.cache_bytes + self.memory_bytes + data.len() > self.budget {
                let (_, old) = self.cache.pop_front().unwrap();
                self.cache_bytes -= old.len();
            }
            self.cache_bytes += data.len();
            self.cache
                .push_back((path.to_path_buf(), Arc::clone(&data)));
        }
        Ok(data)
    }
}

fn fingerprint(data: &[u8]) -> u64 {
    let mut hash = DefaultHasher::new();
    data.hash(&mut hash);
    hash.finish()
}

fn collect_fonts(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect_fonts(&path, out);
        } else if (kind.is_file() || (kind.is_symlink() && path.is_file()))
            && path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
                ["ttf", "otf", "ttc", "otc"]
                    .iter()
                    .any(|ext| s.eq_ignore_ascii_case(ext))
            })
        {
            out.push(path);
        }
    }
}

fn system_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    fn add(dirs: &mut Vec<PathBuf>, var: &str, suffix: &str) {
        if let Some(base) = std::env::var_os(var) {
            dirs.push(PathBuf::from(base).join(suffix));
        }
    }
    #[cfg(windows)]
    {
        add(&mut dirs, "WINDIR", "Fonts");
        add(&mut dirs, "LOCALAPPDATA", "Microsoft/Windows/Fonts");
    }
    #[cfg(target_os = "macos")]
    {
        dirs.extend(["/System/Library/Fonts", "/Library/Fonts"].map(PathBuf::from));
        add(&mut dirs, "HOME", "Library/Fonts");
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        dirs.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from));
        add(&mut dirs, "HOME", ".fonts");
        add(&mut dirs, "HOME", ".local/share/fonts");
        add(&mut dirs, "XDG_DATA_HOME", "fonts");
        if let Some(paths) = std::env::var_os("XDG_DATA_DIRS") {
            dirs.extend(std::env::split_paths(&paths).map(|p| p.join("fonts")));
        }
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "haze-font-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
        fn write(&self, name: &str, data: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, data).unwrap();
            path
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn registers_faces_and_bounds_shared_file_cache() {
        let dir = Temp::new();
        let font = crate::text::CUPRUM;
        let paths = ["a.ttf", "b.otf", "c.ttf"].map(|n| dir.write(n, font));
        let mut book = FontBook::new(font.len() * 2);
        let a = book.register(&paths[0]).unwrap()[0];
        assert_eq!(book.register(&paths[0]).unwrap(), [a]);
        assert!(!book.info(a).unwrap().family.is_empty());
        let held = book.data(a).unwrap();
        let b = book.register(&paths[1]).unwrap()[0];
        book.data(a).unwrap(); // a is more recent than b
        book.register(&paths[2]).unwrap();
        assert_eq!(book.cached_bytes(), font.len() * 2);
        assert!(
            !book
                .cache
                .iter()
                .any(|(p, _)| p == &book.info(b).unwrap().path)
        );
        assert_eq!(&*held, font);
        assert_eq!(&*book.data(b).unwrap(), font);
        assert_eq!(book.cached_bytes(), font.len() * 2);
    }

    #[test]
    fn collection_faces_share_bytes_and_invalid_files_are_rejected() {
        let dir = Temp::new();
        let font = crate::text::CUPRUM;
        let mut ttc = b"ttcf\0\x01\0\0\0\0\0\x02\0\0\0\x14\0\0\0\x14".to_vec();
        ttc.extend_from_slice(font);
        let tables = u16::from_be_bytes([font[4], font[5]]) as usize;
        for i in 0..tables {
            let at = 20 + 12 + i * 16 + 8;
            let offset = u32::from_be_bytes(ttc[at..at + 4].try_into().unwrap());
            ttc[at..at + 4].copy_from_slice(&(offset + 20).to_be_bytes());
        }
        let path = dir.write("collection.ttc", &ttc);
        let mut book = FontBook::default();
        let ids = book.register(path).unwrap();
        assert_eq!(ids.len(), 2);
        assert_eq!(book.info(ids[1]).unwrap().index, 1);
        assert!(Arc::ptr_eq(
            &book.data(ids[0]).unwrap(),
            &book.data(ids[1]).unwrap()
        ));
        assert!(book.register(dir.write("bad.ttf", b"invalid")).is_err());
        let mut no_cache = FontBook::new(0);
        no_cache.register(dir.write("valid.ttf", font)).unwrap();
        assert_eq!(no_cache.cached_bytes(), 0);
    }

    #[test]
    fn memory_fonts_share_budget_and_remain_available_after_file_eviction() {
        let dir = Temp::new();
        let bytes = crate::text::CUPRUM;
        let mut book = FontBook::new(bytes.len());
        let file = book.register(dir.write("file.ttf", bytes)).unwrap()[0];
        let data: Arc<[u8]> = bytes.into();
        let embedded = book.register_bytes(Arc::clone(&data)).unwrap()[0];
        assert_eq!(book.register_bytes(Arc::clone(&data)).unwrap(), [embedded]);
        assert_eq!(book.cached_bytes(), bytes.len());
        assert!(Arc::ptr_eq(&book.data(embedded).unwrap(), &data));
        assert_eq!(&*book.data(file).unwrap(), bytes);
        assert_eq!(book.cached_bytes(), bytes.len());
        assert!(book.register_bytes(&b"invalid"[..]).is_err());
        assert!(
            FontBook::new(bytes.len() - 1)
                .register_bytes(bytes)
                .is_err()
        );
        let mut renderer = TextRenderer::default();
        let font = renderer.fonts_mut().register_bytes(data).unwrap()[0];
        assert!(
            renderer
                .line(font, "Embedded AV", 24.0, &[])
                .unwrap()
                .advance
                > 0.0
        );
    }

    #[test]
    fn discovery_filters_extensions_and_skips_non_fonts() {
        let dir = Temp::new();
        dir.write("yes.OTC", b"");
        dir.write("no.txt", b"");
        std::fs::create_dir(dir.0.join("nested")).unwrap();
        std::fs::write(dir.0.join("nested/yes.ttf"), b"").unwrap();
        let mut paths = Vec::new();
        collect_fonts(&dir.0, &mut paths);
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn changed_files_cannot_reuse_a_registered_face() {
        let dir = Temp::new();
        let path = dir.write("font.ttf", crate::text::CUPRUM);
        let mut book = FontBook::new(0);
        let id = book.register(&path).unwrap()[0];
        std::fs::write(path, b"changed").unwrap();
        assert_eq!(
            book.data(id).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[cfg(unix)]
    #[test]
    fn discovery_accepts_file_links_without_following_directory_cycles() {
        let dir = Temp::new();
        let file = dir.write("original.ttf", crate::text::CUPRUM);
        std::os::unix::fs::symlink(&file, dir.0.join("linked.ttf")).unwrap();
        std::os::unix::fs::symlink(&dir.0, dir.0.join("cycle")).unwrap();
        let mut paths = Vec::new();
        collect_fonts(&dir.0, &mut paths);
        assert_eq!(paths.len(), 2);
        assert_eq!(
            paths[0].canonicalize().unwrap(),
            paths[1].canonicalize().unwrap()
        );
    }
}
