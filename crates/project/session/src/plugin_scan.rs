// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Plugin scanning (spec: ui/plugin-manager.md §4): each plugin file is loaded in a separate scanner process (this
//! program started with `--scan-plugin`), so a plugin that crashes, hangs or opens a window while it loads cannot harm
//! the app; the sweep runs on a background thread and hands its results to the UI thread.
// spec: ui/plugin-manager.md

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use host::Format;

use crate::plugin_db::{self as db, Cache, Mode, Record, Scanned, Status};

mod probe;

/// The scanner's command-line switch: `haze --scan-plugin <format> <path>`.
pub const ARG: &str = "--scan-plugin";
/// The scanner's one line on standard output starts with this.
const TAG: &str = "OSSCAN ";
/// A scanner still running after this is ended (status `timed out`).
const TIMEOUT: Duration = Duration::from_secs(30);
/// Scanners running at the same time.
pub const WORKERS: usize = 4;

/// The scanner process: loads one plugin file, prints its plugin list as one `OSSCAN <json>` line and ends at once,
/// without unloading the plugin (its clean-up code never runs).
pub fn child_main(args: &[String]) -> ! {
    if let Some(parent_id) = args.get(2).and_then(|id| id.parse::<u32>().ok()) {
        watch_parent(parent_id);
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        use windows_sys::Win32::System::Diagnostics::Debug::{
            SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX,
        };
        // No error boxes (a missing DLL, a crash): the app reads the outcome from the exit code.
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        // The same thread model as the app's UI thread, where plugins are loaded for use.
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
    }
    let format = args.first().and_then(|f| Format::parse(f));
    let path = args.get(1).map(PathBuf::from);
    let out = match (format, path) {
        (Some(format), Some(path)) => match crate::plugins::load_file(&path, format) {
            Ok(lib) => {
                let result = probe::library(&lib);
                let out = serde_json::json!({
                    "ok": result.status == Status::Ok,
                    "plugins": result.plugins,
                    "error": result.error,
                    "crashed": result.status == Status::Crashed
                });
                // Dropping it would unload the plugin (on Windows), running the clean-up code this process skips.
                std::mem::forget(lib);
                out
            }
            Err(e) => {
                serde_json::json!({ "ok": false, "error": e, "crashed": host::guard::tripped() })
            }
        },
        _ => {
            serde_json::json!({ "ok": false, "error": format!("usage: {ARG} clap|vst3|vst2|native <path>") })
        }
    };
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{TAG}{out}");
    let _ = stdout.flush();
    end_now(0)
}

#[cfg(windows)]
fn watch_parent(parent_id: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, TerminateProcess, WaitForSingleObject, INFINITE,
        PROCESS_SYNCHRONIZE,
    };

    std::thread::Builder::new()
        .name("haze-plugin-scanner-parent-watch".into())
        .spawn(move || {
            let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, parent_id) };
            if process.is_null() {
                unsafe { TerminateProcess(GetCurrentProcess(), 0) };
            }
            let _ = unsafe { WaitForSingleObject(process, INFINITE) };
            unsafe {
                TerminateProcess(GetCurrentProcess(), 0);
                CloseHandle(process);
            }
        })
        .ok();
}

#[cfg(not(windows))]
fn watch_parent(_parent_id: u32) {}

/// Ends this process without running anything else (no plugin clean-up code).
fn end_now(code: u32) -> ! {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), code);
    }
    std::process::exit(code as i32)
}

/// The outcome of a scanner's line.
fn parse(line: &str) -> Scanned {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
        return Scanned::failed(Status::Error, "the scanner's answer was unreadable");
    };
    if v["ok"].as_bool() == Some(true) {
        let Ok(plugins) = serde_json::from_value::<Vec<Record>>(v["plugins"].clone()) else {
            return Scanned::failed(Status::Error, "the scanner returned an invalid plugin list");
        };
        return Scanned {
            status: Status::Ok,
            error: v["error"].as_str().unwrap_or_default().into(),
            plugins,
        };
    }
    let error = v["error"]
        .as_str()
        .unwrap_or("the plugin did not load")
        .to_string();
    Scanned::failed(
        if v["crashed"].as_bool() == Some(true) {
            Status::Crashed
        } else {
            Status::Error
        },
        error,
    )
}

/// Scans file `path` in a scanner process (§4), polling `cancel` if provided so cancellation kills active processes cleanly.
pub fn scan_in_child(path: &Path, format: Format) -> Scanned {
    scan_in_child_cancellable(path, format, None)
}

pub fn scan_in_child_cancellable(
    path: &Path,
    format: Format,
    cancel: Option<&AtomicBool>,
) -> Scanned {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Scanned::failed(Status::Error, "Scan cancelled");
    }
    let Ok(exe) = std::env::current_exe() else {
        return Scanned::failed(Status::Error, "no scanner program");
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(ARG)
        .arg(format.as_str())
        .arg(path)
        .arg(std::process::id().to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Scanned::failed(Status::Error, format!("the scanner did not start: {e}")),
    };
    let (tx, rx) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        // Plugins may print anything while they load: only the tagged line counts.
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Some(rest) = line.strip_prefix(TAG) {
                    let _ = tx.send(rest.to_string());
                    break;
                }
            }
        });
    }
    let stderr_handle = child.stderr.take().map(|err| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = Vec::new();
            let _ = err.take(4096).read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).trim().to_string()
        })
    });
    let deadline = Instant::now() + TIMEOUT;
    let line = loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            let _ = child.kill();
            let _ = child.wait();
            return Scanned::failed(Status::Error, "Scan cancelled");
        }
        let step = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(50));
        match rx.recv_timeout(step) {
            Ok(l) => break Some(l),
            Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => continue,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = child.kill();
                let _ = child.wait();
                return Scanned::failed(
                    Status::Timeout,
                    format!("still loading after {} s", TIMEOUT.as_secs()),
                );
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break None,
        }
    };
    // The scanner ends itself after its line; one that does not is ended.
    let end = Instant::now() + Duration::from_secs(5);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                break child.wait().ok();
            }
        }
    };
    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    match line {
        Some(l) => {
            let mut res = parse(&l);
            if res.status != Status::Ok {
                res.error = classify_loader_error(&res.error, &stderr_text);
            }
            res
        }
        None => {
            let code = status.and_then(|s| s.code()).map_or(0, |c| c as u32);
            let base = format!(
                "the scanner ended with {} while loading it",
                host::guard::describe(code)
            );
            Scanned::failed(Status::Crashed, classify_loader_error(&base, &stderr_text))
        }
    }
}

/// Scans a file in this process. Production scans use the child process.
pub fn scan_here(path: &Path, format: Format) -> Scanned {
    match crate::plugins::load_file(path, format) {
        Ok(lib) => probe::library(&lib),
        Err(e) => Scanned::failed(Status::Error, e),
    }
}

/// Files known to be incompatible are not loaded. Other files are probed in a scanner process.
fn scan_file_with(path: &Path, format: Format, cancel: Option<&AtomicBool>) -> Scanned {
    if let Some(why) = unsupported(path, format) {
        return Scanned::failed(Status::Unsupported, why);
    }
    // Tests scan in this process (a test program is no scanner).
    if cfg!(any(test, feature = "test-util")) {
        scan_here(path, format)
    } else {
        scan_in_child_cancellable(path, format, cancel)
    }
}

#[cfg(test)]
fn scan_file(path: &Path, format: Format) -> Scanned {
    scan_file_with(path, format, None)
}

/// Why plugin file `path` cannot load in this program, when its file tells without loading it (`vst2::unsupported`).
#[cfg_attr(not(feature = "vst2"), allow(unused_variables))]
fn unsupported(path: &Path, format: Format) -> Option<String> {
    match format {
        #[cfg(feature = "vst2")]
        Format::Vst2 => vst2::unsupported(path),
        _ => None,
    }
}

/// The cache without the files it lists as not supported that this program can load now (a 32-bit plugin once the
/// 32-bit bridge is here): they are scanned again as new files.
pub fn forget_now_loadable(old: Cache) -> Cache {
    // Without VST 2 hosting in this build, no VST 2 file loads now that did not before.
    #[cfg(feature = "vst2")]
    let old = {
        let mut old = old;
        old.files.retain(|f| {
            !(f.status == Status::Unsupported
                && f.format == Format::Vst2.as_str()
                && vst2::unsupported(Path::new(&f.path)).is_none())
        });
        old
    };
    old
}

/// What the sweep thread tells the UI thread.
pub enum Msg {
    Progress {
        done: usize,
        total: usize,
        file: String,
    },
    Done(Cache),
    Cancelled(Cache),
}

/// A running sweep with cooperative cancellation.
pub struct Sweep {
    pub rx: mpsc::Receiver<Msg>,
    cancel: Arc<AtomicBool>,
}

impl Sweep {
    /// Signals the background scanner workers to abort cooperatively.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// A sweep that never reports (tests: "a scan is running").
    #[cfg(any(test, feature = "test-util"))]
    pub fn idle() -> Sweep {
        let (tx, rx) = mpsc::channel();
        std::mem::forget(tx);
        Sweep {
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// Starts a sweep on a background thread: finds the plugin files of `prefs`' folders, scans what `mode` asks for
/// (keeping `old`'s results for the rest) and sends the new cache (or `Msg::Cancelled` on abort).
pub fn start(prefs: &db::Prefs, old: Cache, mode: Mode) -> Sweep {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let mut dirs = db::search_dirs(prefs);
    let rescan_errors = prefs.rescan_errors;
    let quarantined = prefs.quarantined.clone();
    let mut native = crate::plugins::native_files();
    // Tests never search the machine's own plugin folders, only the folders a test added.
    if cfg!(any(test, feature = "test-util")) {
        dirs.retain(|d| d.kind == db::DirKind::Added);
        native.clear();
    }
    std::thread::Builder::new()
        .name("plugin scan".into())
        .spawn(move || {
            let found = db::discover(&dirs, native);
            let _ = tx.send(Msg::Progress {
                done: 0,
                total: 0,
                file: String::new(),
            });
            let progress = |done: usize, total: usize, p: &Path| {
                if worker_cancel.load(Ordering::Relaxed) {
                    return;
                }
                let file = p.file_name().map_or_else(
                    || p.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                let _ = tx.send(Msg::Progress { done, total, file });
                host::wake();
            };
            let old = forget_now_loadable(old);
            let (cache, cancelled) = db::sweep_cancellable(
                &found,
                &old,
                mode,
                rescan_errors,
                WORKERS,
                Some(&worker_cancel),
                &quarantined,
                &|p, f| scan_file_with(p, f, Some(&worker_cancel)),
                &progress,
            );
            let msg = if cancelled {
                Msg::Cancelled(cache)
            } else {
                Msg::Done(cache)
            };
            let _ = tx.send(msg);
            host::wake();
        })
        .expect("plugin scan thread");
    Sweep { rx, cancel }
}

/// Classifies dynamic-linker, ABI, and initialization errors from scanner output and stderr
/// so missing shared libraries or incompatible ABIs are clearly distinguished from generic crashes.
pub fn classify_loader_error(error: &str, stderr: &str) -> String {
    let combined = if stderr.is_empty() {
        error.to_string()
    } else if error.is_empty() {
        stderr.to_string()
    } else if error.contains(stderr) {
        error.to_string()
    } else {
        format!("{error} — {stderr}")
    };
    let lower = combined.to_ascii_lowercase();
    if lower.contains("cannot open shared object file")
        || lower.contains("library not loaded")
        || lower.contains("image not found")
        || lower.contains("the specified module could not be found")
        || lower.contains("error_mod_not_found")
    {
        format!("Missing dynamic dependency: {combined}")
    } else if lower.contains("undefined symbol")
        || lower.contains("glibc_")
        || lower.contains("glibcxx_")
        || lower.contains("symbol not found")
        || lower.contains("wrong elf class")
        || lower.contains("exec format error")
        || lower.contains("bad cpu type")
        || lower.contains("not a valid win32 application")
    {
        format!("ABI / binary compatibility failure: {combined}")
    } else {
        combined
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_lines_parse() {
        let ok = parse(
            r#"{"ok":true,"plugins":[{"id":"a","name":"A","vendor":"V","version":"1","features":["instrument"],"kind":"instrument"}]}"#,
        );
        assert_eq!(ok.status, Status::Ok);
        assert_eq!(ok.plugins[0].name, "A");
        let bad = parse(r#"{"ok":false,"error":"no clap_entry","crashed":false}"#);
        assert_eq!(
            (bad.status, bad.error.as_str()),
            (Status::Error, "no clap_entry")
        );
        assert_eq!(
            parse(r#"{"ok":false,"error":"x","crashed":true}"#).status,
            Status::Crashed
        );
        assert_eq!(parse("garbage").status, Status::Error);
    }

    /// A VST2 file the cache lists as not supported is scanned again once this program can load it (a 32-bit plugin
    /// with the 32-bit bridge here): a file it still cannot load, and other results, stay.
    #[cfg(feature = "vst2")]
    #[test]
    fn files_that_load_now_are_scanned_again() {
        let d = std::env::temp_dir().join(format!("os_scan_now_loadable_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // Tells nothing about its machine: loadable as far as its file says.
        std::fs::write(d.join("Was32.dll"), b"plugin").unwrap();
        let rec = |name: &str, format: Format, status: Status| db::FileScan {
            path: d.join(name).to_string_lossy().into_owned(),
            format: format.as_str().into(),
            size: 6,
            modified: 0,
            status,
            error: String::new(),
            plugins: Vec::new(),
            ..db::FileScan::default()
        };
        let old = Cache {
            files: vec![
                rec("Was32.dll", Format::Vst2, Status::Unsupported),
                rec("Fine.clap", Format::Clap, Status::Ok),
                rec("Bad.dll", Format::Vst2, Status::Error),
            ],
            ..Cache::default()
        };
        let kept: Vec<String> = forget_now_loadable(old)
            .files
            .iter()
            .map(|f| f.path.clone())
            .collect();
        assert_eq!(kept.len(), 2);
        assert!(!kept.iter().any(|p| p.ends_with("Was32.dll")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A VST2 plugin built for Intel Macs only is listed as not supported on Apple silicon without being tried; a file
    /// that tells nothing is scanned as usual.
    #[cfg(feature = "vst2")]
    #[test]
    fn plugins_that_cannot_load_here_are_not_tried() {
        let d = std::env::temp_dir().join(format!("os_scan_unsupported_{}", std::process::id()));
        let bundle = d.join("Old.vst");
        std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        let mut intel = 0xFEED_FACFu32.to_le_bytes().to_vec();
        intel.extend(vst2::CPU_X86_64.to_le_bytes());
        intel.extend([0; 32]);
        std::fs::write(bundle.join("Contents/MacOS/Old"), intel).unwrap();
        let r = scan_file(&bundle, Format::Vst2);
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            assert_eq!(r.status, Status::Unsupported);
            assert!(r.error.contains("Intel Macs only"), "{}", r.error);
        } else {
            assert_ne!(r.status, Status::Unsupported);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file that is not a plugin fails in this process without harm.
    #[test]
    fn a_broken_file_scans_as_an_error() {
        let p = std::env::temp_dir().join(format!("os_scan_broken_{}.clap", std::process::id()));
        std::fs::write(&p, b"not a plugin").unwrap();
        let r = scan_here(&p, Format::Clap);
        assert_eq!(r.status, Status::Error);
        let _ = std::fs::remove_file(p);
    }
}
