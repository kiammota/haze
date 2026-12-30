// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Sample caching, placeholder resolution, and prepared buffer reuse across engine builds.

use super::*;

/// Resolves project sample paths (with `%FLStudioFactoryData%` / `%FLStudioData%`
/// placeholders) and caches decoded samples.
#[derive(Debug, Default)]
pub struct SampleLibrary {
    /// The user's FL Studio install folder; `None` = placeholder paths can't be resolved.
    pub factory_dir: Option<PathBuf>,
    pub(super) cache: HashMap<String, Option<Decoded>>,
    pub(super) decoded_order: VecDeque<String>,
    pub(super) decoded_bytes: usize,
    /// Built-in tones by output rate (the engine's empty-sampler fallback), built once.
    pub(crate) tones: HashMap<u32, Arc<Sample>>,
    /// Paths that couldn't be resolved or decoded, with the reason.
    pub failures: Vec<(String, String)>,
    /// Recently prepared copies, oldest first. Playing engines retain their own Arcs.
    prepared: VecDeque<PreparedSample>,
    prepared_bytes: usize,
    /// Engines built from this library play every stretch method by resampling, at the stretched length: for a host
    /// whose sampler plugin stretches for itself (spec: audio/time-stretch.md "Haze").
    pub resample_stretches: bool,
    /// Reads a file's length in frames and its rate from its headers, the frames exactly those decoding gives, for the
    /// files it knows (`None` for the others): for a host whose sampler plugin plays the channels' samples itself
    /// (Haze gives Lemon Sampler's, which knows the files it can play from disk). Engines built with hosted
    /// instruments then keep only that of a sample one of them plays, not its decoded frames (`length`,
    /// `Engine::with_instruments`).
    pub length_reader: Option<SampleLengthReader>,
    /// Lengths read so far, by project path, with the stamp of the file they were read from.
    lengths: HashMap<String, (Stamp, Option<(usize, u32)>)>,
    /// Tells whether the host's sampler plugin plays a file with a sustain loop of its own (a WAV `smpl` loop), for a
    /// host whose sampler plays the channels' samples itself (Haze gives Lemon Sampler's): such a channel's
    /// voices sound until their notes end, so the note rules must hand them their note ends (`file_loops`).
    pub loop_reader: Option<fn(&Path) -> bool>,
    /// Loops read so far, by project path, with the stamp of the file they were read from.
    loops: HashMap<String, (Stamp, bool)>,
}

#[derive(Debug, PartialEq, Eq)]
enum Preparation {
    Stretch(usize, u64),
    Reverse,
}

#[derive(Debug)]
struct PreparedSample {
    source: std::sync::Weak<Sample>,
    preparation: Preparation,
    sample: Arc<Sample>,
}

const PREPARED_SAMPLE_BUDGET: usize = 64 * 1024 * 1024;
const DECODED_CACHE_BUDGET: usize = 64 * 1024 * 1024;

/// A bounded second-chance queue. Each hit buys another pass, and each pass ages
/// untouched entries. Even a formerly popular sample expires within four passes.
#[derive(Debug)]
pub(super) struct Decoded {
    sample: Arc<Sample>,
    chances: u8,
}

impl Decoded {
    pub(super) fn new(sample: Arc<Sample>, elapsed: std::time::Duration) -> Self {
        // Protect slow decodes (>= 5 ms/MiB). Ignore sub-millisecond timing noise.
        let units = sample.decoded_bytes().div_ceil(1024 * 1024).max(1);
        let chances = u8::from(elapsed.as_millis() >= 5 * units as u128);
        Self { sample, chances }
    }

    fn hit(&mut self) -> Arc<Sample> {
        self.chances = (self.chances + 1).min(3);
        self.sample.clone()
    }
}

impl SampleLibrary {
    pub fn new(factory_dir: Option<PathBuf>) -> Self {
        SampleLibrary {
            factory_dir,
            ..Default::default()
        }
    }

    /// The FL Studio install folder on this machine, if one is found: the folder named by the environment
    /// variable `HAZE_FACTORY`, else the default install location (on macOS the newest
    /// `/Applications/FL Studio ....app`, whose install folder is `Contents/Resources/FL`), else (off Windows)
    /// the newest "FL Studio ..." folder in the Wine prefix (`WINEPREFIX`, or `~/.wine`).
    pub fn default_factory_dir() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("HAZE_FACTORY").map(PathBuf::from) {
            return p.is_dir().then_some(p);
        }
        let p = PathBuf::from(r"C:\Program Files\Image-Line\FL Studio 2026");
        if p.is_dir() {
            return Some(p);
        }
        #[cfg(windows)]
        if let Some(p) = Self::win_factory_dir() {
            return Some(p);
        }
        #[cfg(target_os = "macos")]
        if let Some(p) = Self::mac_factory_dir() {
            return Some(p);
        }
        Self::wine_factory_dir()
    }

    #[cfg(windows)]
    fn win_factory_dir() -> Option<PathBuf> {
        let mut bases = Vec::new();
        for env in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(v) = std::env::var_os(env) {
                let p = PathBuf::from(v).join("Image-Line");
                if !bases.contains(&p) {
                    bases.push(p);
                }
            }
        }
        for fallback in [
            r"C:\Program Files\Image-Line",
            r"C:\Program Files (x86)\Image-Line",
        ] {
            let p = PathBuf::from(fallback);
            if !bases.contains(&p) {
                bases.push(p);
            }
        }
        let mut found: Vec<PathBuf> = bases
            .into_iter()
            .filter_map(|b| std::fs::read_dir(b).ok())
            .flatten()
            .flatten()
            .map(|e| e.path())
            // (Image-Line's ASIO driver installs to "FL Studio ASIO": an install has the factory data.)
            .filter(|p| {
                p.join("Data").join("Patches").is_dir()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("FL Studio"))
            })
            .collect();
        found.sort();
        found.pop()
    }

    #[cfg(target_os = "macos")]
    fn mac_factory_dir() -> Option<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir("/Applications")
            .ok()?
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with("FL Studio") && n.ends_with(".app"))
            })
            .map(|e| e.path().join("Contents/Resources/FL"))
            .filter(|p| p.join("Data/Patches").is_dir())
            .collect();
        found.sort();
        found.pop()
    }

    #[cfg(windows)]
    fn wine_factory_dir() -> Option<PathBuf> {
        None
    }
    #[cfg(not(windows))]
    fn wine_factory_dir() -> Option<PathBuf> {
        let prefix = std::env::var_os("WINEPREFIX")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".wine")))?;
        let mut found: Vec<PathBuf> =
            std::fs::read_dir(prefix.join("drive_c/Program Files/Image-Line"))
                .ok()?
                .flatten()
                .map(|e| e.path())
                // (Image-Line's ASIO driver installs to "FL Studio ASIO": an install has the factory data.)
                .filter(|p| {
                    p.join("Data/Patches").is_dir()
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("FL Studio"))
                })
                .collect();
        found.sort();
        found.pop()
    }

    /// The file a project's sample path names: a placeholder resolved against the install folder (`None` while it is
    /// not set), else the path itself. Paths are matched without regard to case and take either slash as a separator
    /// (spec: flp/layouts.md "Older files", flp/sample-paths.md): where the path as written does not exist, each part
    /// is looked for ignoring case.
    pub fn resolve(&self, project_path: &str) -> Option<PathBuf> {
        let rel = |rest: &str| {
            rest.trim_start_matches(['\\', '/'])
                .replace(['\\', '/'], std::path::MAIN_SEPARATOR_STR)
        };
        let path = if let Some(rest) = strip_prefix_ignoring_case(project_path, FACTORY) {
            self.factory_dir.as_ref()?.join(rel(rest))
        } else if let Some(rest) = strip_prefix_ignoring_case(project_path, DATA) {
            self.factory_dir.as_ref()?.join("Data").join(rel(rest))
        } else {
            Self::local_path(&expand_env(project_path))
        };
        if !reachable(&path) {
            return Some(by_name(&path).unwrap_or(path));
        }
        if path.exists() {
            return Some(path);
        }
        if let Some(factory) = &self.factory_dir {
            let lower = project_path.to_ascii_lowercase();
            if let Some(pos) = lower
                .find("\\data\\patches\\")
                .or_else(|| lower.find("/data/patches/"))
            {
                let mapped = factory.join("Data").join(rel(&project_path[pos + 6..]));
                if mapped.exists() {
                    return Some(mapped);
                }
                if let Some(m) = match_case(&mapped) {
                    return Some(m);
                }
            }
        }
        Some(match_case(&path).or_else(|| by_name(&path)).unwrap_or(path))
    }

    /// Whether a project's sample path starts with one of the install folder's placeholders (in any case).
    pub fn has_placeholder(project_path: &str) -> bool {
        [FACTORY, DATA]
            .iter()
            .any(|p| strip_prefix_ignoring_case(project_path, p).is_some())
    }

    /// The install folder becomes `dir`: samples found through the old one are looked for again.
    pub fn set_factory_dir(&mut self, dir: Option<PathBuf>) {
        if dir == self.factory_dir {
            return;
        }
        self.factory_dir = dir;
        self.cache.retain(|k, _| !Self::has_placeholder(k));
        self.decoded_order.retain(|k| self.cache.contains_key(k));
        self.decoded_bytes = self
            .cache
            .values()
            .flatten()
            .map(|s| s.sample.decoded_bytes())
            .sum();
        self.failures.retain(|(k, _)| !Self::has_placeholder(k));
    }

    /// An absolute path as stored in a project. Projects store Windows paths; off Windows a path on drive Z:
    /// (where Wine shows the whole file system) is the same path from the root, with forward slashes.
    #[cfg(windows)]
    fn local_path(project_path: &str) -> PathBuf {
        PathBuf::from(project_path)
    }
    #[cfg(not(windows))]
    fn local_path(project_path: &str) -> PathBuf {
        let b = project_path.as_bytes();
        if b.len() >= 3
            && b[0].eq_ignore_ascii_case(&b'z')
            && b[1] == b':'
            && (b[2] == b'\\' || b[2] == b'/')
        {
            return PathBuf::from(project_path[2..].replace('\\', "/"));
        }
        PathBuf::from(project_path)
    }

    /// Prepared project audio is released when the transport replaces its project. Retain only
    /// library configuration and generic fallback tones, never old per-project paths or buffers.
    pub fn clear_project(&mut self) {
        self.cache = HashMap::new();
        self.decoded_order = VecDeque::new();
        self.decoded_bytes = 0;
        self.prepared = VecDeque::new();
        self.prepared_bytes = 0;
        self.lengths = HashMap::new();
        self.loops = HashMap::new();
        self.failures = Vec::new();
    }

    pub fn get(&mut self, project_path: &str) -> Option<Arc<Sample>> {
        if let Some(s) = self.cache.get_mut(project_path) {
            return s.as_mut().map(Decoded::hit);
        }
        let _io = crate::play_trace::Span::new(crate::play_trace::Work::SampleIo);
        let started = std::time::Instant::now();
        let loaded = match self.resolve(project_path) {
            None => {
                self.failures
                    .push((project_path.into(), "factory folder not set".into()));
                None
            }
            // Shared with the other users of the file (plugin instances, playlist waveforms).
            Some(p) => match load_shared(&p) {
                Ok(s) => Some(s),
                Err(e) => {
                    self.failures.push((project_path.into(), e.to_string()));
                    None
                }
            },
        };
        if let Some(sample) = &loaded {
            let bytes = sample.decoded_bytes();
            if bytes <= DECODED_CACHE_BUDGET {
                let entry = Decoded::new(sample.clone(), started.elapsed());
                self.trim_decodes(DECODED_CACHE_BUDGET - bytes);
                self.decoded_bytes += bytes;
                self.decoded_order.push_back(project_path.into());
                self.cache.insert(project_path.into(), Some(entry));
            }
        } else {
            self.cache.insert(project_path.into(), None);
        }
        loaded
    }

    pub(super) fn trim_decodes(&mut self, budget: usize) {
        while self.decoded_bytes > budget {
            let Some(key) = self.decoded_order.pop_front() else {
                break;
            };
            if let Some(Some(entry)) = self.cache.get_mut(&key)
                && entry.chances > 0
            {
                entry.chances -= 1;
                self.decoded_order.push_back(key);
            } else {
                self.drop_decode(&key);
            }
        }
    }

    fn drop_decode(&mut self, path: &str) {
        if let Some(Some(sample)) = self.cache.remove(path) {
            self.decoded_bytes -= sample.sample.decoded_bytes();
        }
    }

    /// Drop stale decoded and prepared audio after playback tails finish. Voice engines and
    /// plugin instances own their hot buffers independently of this library.
    pub fn cool(&mut self) {
        while let Some(key) = self.decoded_order.pop_front() {
            self.drop_decode(&key);
        }
        self.prepared.clear();
        self.prepared_bytes = 0;
    }

    /// The length in frames and the rate of the sample at `project_path`, read by `length_reader` without decoding
    /// the file: all an engine needs of a sample a hosted instrument plays (spec: plugins/lemon-sampler.md "Keep on
    /// disk (Haze)"). The library lets go of its own decode of the file, if it made one (an engine that still
    /// plays it keeps its copy until it goes). `None` without a reader, or for a file the reader does not know: the
    /// file is decoded then (`get`).
    pub fn length(&mut self, project_path: &str) -> Option<(usize, u32)> {
        let read = self.length_reader?;
        let path = self.resolve(project_path)?;
        let st = stamp(&path)?;
        let n = match self.lengths.get(project_path) {
            Some(&(s, n)) if s == st => n,
            _ => {
                let n = read(&path);
                self.lengths.insert(project_path.into(), (st, n));
                n
            }
        };
        if n.is_some() {
            self.decoded_order.retain(|key| key != project_path);
            self.drop_decode(project_path);
        }
        n
    }

    /// Whether the sample at `project_path` has a loop of its own the host's sampler plugin plays (`loop_reader`, read
    /// once per version of the file). False without a reader, or for a file that is not found.
    pub fn file_loops(&mut self, project_path: &str) -> bool {
        let Some(read) = self.loop_reader else {
            return false;
        };
        let Some(path) = self.resolve(project_path) else {
            return false;
        };
        let Some(st) = stamp(&path) else { return false };
        match self.loops.get(project_path) {
            Some(&(s, l)) if s == st => l,
            _ => {
                let l = read(&path);
                self.loops.insert(project_path.into(), (st, l));
                l
            }
        }
    }

    /// `raw` stretched to `frames` frames with its pitch multiplied by `transpose` (spec: audio/time-stretch.md).
    pub fn stretched(&mut self, raw: &Arc<Sample>, frames: usize, transpose: f64) -> Arc<Sample> {
        self.prepare(raw, Preparation::Stretch(frames, transpose.to_bits()))
    }

    /// `raw` played backwards.
    pub fn reversed(&mut self, raw: &Arc<Sample>) -> Arc<Sample> {
        self.prepare(raw, Preparation::Reverse)
    }

    fn prepare(&mut self, raw: &Arc<Sample>, preparation: Preparation) -> Arc<Sample> {
        let source = Arc::downgrade(raw);
        if let Some(index) = self
            .prepared
            .iter()
            .position(|entry| entry.source.ptr_eq(&source) && entry.preparation == preparation)
        {
            let entry = self
                .prepared
                .remove(index)
                .expect("located prepared sample");
            let result = entry.sample.clone();
            self.prepared.push_back(entry);
            return result;
        }
        let (left, right) = match preparation {
            Preparation::Stretch(frames, ratio) => dsp::stretch::whole(
                &raw.left,
                &raw.right,
                raw.rate,
                frames,
                f64::from_bits(ratio),
            ),
            Preparation::Reverse => (
                raw.left.iter().rev().copied().collect(),
                raw.right.iter().rev().copied().collect(),
            ),
        };
        let sample = Arc::new(Sample {
            rate: raw.rate,
            left,
            right,
        });
        let bytes = sample.decoded_bytes();
        if bytes <= PREPARED_SAMPLE_BUDGET {
            while self.prepared_bytes > PREPARED_SAMPLE_BUDGET - bytes {
                let Some(evicted) = self.prepared.pop_front() else {
                    break;
                };
                self.prepared_bytes -= evicted.sample.decoded_bytes();
            }
            self.prepared_bytes += bytes;
            self.prepared.push_back(PreparedSample {
                source,
                preparation,
                sample: sample.clone(),
            });
        }
        sample
    }
}
