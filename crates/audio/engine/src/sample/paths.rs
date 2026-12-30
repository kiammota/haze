// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Sample path placeholder expansion, case-insensitive resolution, search folders, and mount reachability.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The placeholders of sample paths: the FL Studio install folder and its `Data` folder (spec: flp/sample-paths.md).
/// `%NAME%` placeholders read from the environment (FL writes files in the user's folder as `%USERPROFILE%\...`); a
/// name the environment does not have, and the rest of the path from it on, is kept as written.
pub fn expand_env(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(a) = rest.find('%') {
        let Some(b) = rest[a + 1..].find('%') else {
            break;
        };
        let name = &rest[a + 1..a + 1 + b];
        match std::env::var(name) {
            Ok(v) if !name.is_empty() && !v.is_empty() => {
                out.push_str(&rest[..a]);
                out.push_str(&v);
                rest = &rest[a + 2 + b..];
            }
            _ => break,
        }
    }
    out.push_str(rest);
    out
}

pub(super) const FACTORY: &str = "%FLStudioFactoryData%";
pub(super) const DATA: &str = "%FLStudioData%";

/// `text` without `prefix`, compared without regard to ASCII case.
pub(super) fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// `path` as it is on disk when its parts match existing ones without regard to case (an exact match first): `None`
/// when a part is not found.
pub(super) fn match_case(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut out = PathBuf::new();
    for part in path.components() {
        let Component::Normal(name) = part else {
            out.push(part.as_os_str());
            continue;
        };
        let want = name.to_string_lossy().to_lowercase();
        let mut found = None;
        let dir = if out.as_os_str().is_empty() {
            Path::new(".")
        } else {
            &out
        };
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let n = e.file_name();
            if n == name {
                found = Some(n);
                break;
            }
            if found.is_none() && n.to_string_lossy().to_lowercase() == want {
                found = Some(n);
            }
        }
        // A name the folder's listing does not show (a short 8.3 name on Windows) that opens all the same.
        let found = found.or_else(|| out.join(name).exists().then(|| name.to_os_string()))?;
        out.push(found);
    }
    Some(out)
}

/// The folders a missing sample is looked for in by its file name (spec: flp/sample-paths.md "Missing samples"): the
/// opened project's folder and data folder, then the folders the user picked for this project.
fn search() -> &'static std::sync::RwLock<Vec<PathBuf>> {
    static SEARCH: OnceLock<std::sync::RwLock<Vec<PathBuf>>> = OnceLock::new();
    SEARCH.get_or_init(Default::default)
}

thread_local! {
    /// The folders as the thread that set them last gave them: a host that opens several projects at once on threads
    /// of their own (tests) keeps each thread's.
    static SEARCH_HERE: std::cell::RefCell<Option<Vec<PathBuf>>> = const { std::cell::RefCell::new(None) };
}

/// The folders missing samples are looked for in, in order (`SampleLibrary::resolve`), for every thread.
pub fn set_search_folders(dirs: Vec<PathBuf>) {
    SEARCH_HERE.with(|h| *h.borrow_mut() = Some(dirs.clone()));
    if let Ok(mut s) = search().write() {
        *s = dirs;
    }
}

/// The folders for this thread only (other threads keep theirs): a test starts its own empty.
pub fn set_thread_search_folders(dirs: Vec<PathBuf>) {
    SEARCH_HERE.with(|h| *h.borrow_mut() = Some(dirs));
}

/// The search folders: this thread's own when it set them, else the last ones set.
pub fn search_folders() -> Vec<PathBuf> {
    if let Some(d) = SEARCH_HERE.with(|h| h.borrow().clone()) {
        return d;
    }
    search().read().map(|s| s.clone()).unwrap_or_default()
}

/// The file of `path`'s name in the first search folder that has one (its name matched without regard to case). A
/// Windows path's name is found off Windows too, where `\` does not separate folders.
pub(super) fn by_name(path: &Path) -> Option<PathBuf> {
    let name = path.to_str().map_or(path.file_name(), |p| {
        p.rsplit(['\\', '/']).next().map(std::ffi::OsStr::new)
    })?;
    if name.is_empty() {
        return None;
    }
    search_folders()
        .iter()
        .filter(|d| reachable(d))
        .find_map(|d| {
            let p = d.join(name);
            if p.is_file() {
                return Some(p);
            }
            match_case(&p).filter(|p| p.is_file())
        })
}

/// How long the first look at a drive or network share may take before its samples count as missing.
pub const REACH_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(1500);
/// How long a drive or share that did not answer in time is skipped before it is tried again.
const UNREACHABLE_FOR: std::time::Duration = std::time::Duration::from_secs(60);

/// The drive or network share a path is on (`C:\`, `\\server\share\`), or `/` off Windows; `None` for a relative path.
fn root_of(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut root = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Prefix(_) | Component::RootDir => root.push(c.as_os_str()),
            _ => break,
        }
    }
    (!root.as_os_str().is_empty()).then_some(root)
}

/// Whether the drive or share `path` is on answers (spec: flp/sample-paths.md "Missing samples"). A sample path names
/// a drive or share of the machine the project was made on, which here can be a network location that is gone or a
/// drive that blocks every look at it for many seconds. Each root is looked at once, on a thread of its own, for at
/// most `REACH_TIMEOUT`; one that did not answer counts as missing for `UNREACHABLE_FOR`, without waiting again.
pub fn reachable(path: &Path) -> bool {
    use std::sync::mpsc;
    use std::time::Instant;
    /// A root's last look: when, and whether it answered (`None`: still looking).
    type Roots = HashMap<PathBuf, (Instant, Option<bool>)>;
    static ROOTS: OnceLock<std::sync::Mutex<Roots>> = OnceLock::new();
    let Some(root) = root_of(path) else {
        return true;
    };
    let roots = ROOTS.get_or_init(Default::default);
    if let Some(&(at, answer)) = roots.lock().ok().as_ref().and_then(|r| r.get(&root)) {
        match answer {
            Some(true) => return true,
            Some(false) if at.elapsed() < UNREACHABLE_FOR => return false,
            // A look still running from before: the root has not answered for that long.
            None if at.elapsed() >= REACH_TIMEOUT => return false,
            _ => {}
        }
    }
    let (tx, rx) = mpsc::channel();
    let probe = root.clone();
    if std::thread::Builder::new()
        .name("sample-root".into())
        .spawn(move || tx.send(probe.exists()).ok())
        .is_err()
    {
        return true;
    }
    if let Ok(mut r) = roots.lock() {
        r.insert(root.clone(), (Instant::now(), None));
    }
    // A root that does not exist answers at once (false): its paths are simply missing, not slow.
    let answer = rx.recv_timeout(REACH_TIMEOUT).ok();
    if let Ok(mut r) = roots.lock() {
        r.insert(root, (Instant::now(), Some(answer.is_some())));
    }
    answer.is_some()
}
