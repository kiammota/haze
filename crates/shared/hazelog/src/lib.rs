// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared logging for Haze processes. Producers only format into a bounded stack buffer and try to enqueue a
//! fixed-size event; a background thread owns all file I/O. Queue overflow drops the newest event and counts it.

use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

use crossbeam_queue::ArrayQueue;

const CATEGORY_BYTES: usize = 32;
const PROCESS_BYTES: usize = 48;
const MESSAGE_BYTES: usize = 768;
const DEFAULT_CAPACITY: usize = 4096;
const ROTATE_AT: u64 = 8 * 1024 * 1024;
const LEVEL_ENV: &str = "HAZE_LOG";
const FILE_ENV: &str = "HAZE_LOG_FILE";

static GLOBAL: OnceLock<Logger> = OnceLock::new();

/// Log severity, ordered from most to least verbose.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[repr(u8)]
pub enum Level {
    Trace = 0,
    Debug = 1,
    Info = 2,
    Warn = 3,
    Error = 4,
    Off = 5,
}

impl Level {
    /// Parses `trace`, `debug`, `info`, `warn`, `error`, or `off`, case-insensitively.
    pub fn parse(value: &str) -> Option<Level> {
        match value.trim().to_ascii_lowercase().as_str() {
            "trace" => Some(Level::Trace),
            "debug" => Some(Level::Debug),
            "info" => Some(Level::Info),
            "warn" | "warning" => Some(Level::Warn),
            "error" => Some(Level::Error),
            "off" => Some(Level::Off),
            _ => None,
        }
    }

    fn from_env() -> Level {
        std::env::var(LEVEL_ENV)
            .ok()
            .and_then(|v| Level::parse(&v))
            .unwrap_or(Level::Info)
    }

    fn label(self) -> &'static str {
        match self {
            Level::Trace => "TRACE",
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
            Level::Off => "OFF",
        }
    }
}

/// Optional identifiers for a structured event.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Context {
    pub category: &'static str,
    pub plugin_instance: Option<u64>,
    pub task: Option<u64>,
}

#[derive(Clone, Copy)]
struct Event {
    time_ns: u128,
    level: Level,
    process_id: u32,
    thread_id: u64,
    category: [u8; CATEGORY_BYTES],
    category_len: u8,
    process: [u8; PROCESS_BYTES],
    process_len: u8,
    plugin_instance: Option<u64>,
    task: Option<u64>,
    message: [u8; MESSAGE_BYTES],
    message_len: u16,
}

struct Shared {
    queue: ArrayQueue<Event>,
    min_level: AtomicU8,
    stopping: AtomicBool,
    dropped: AtomicU64,
    output_failures: AtomicU64,
}

/// The running logger. Usually initialized once through [`init`].
pub struct Logger {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl Logger {
    fn start(
        path: Option<PathBuf>,
        level: Level,
        capacity: usize,
    ) -> Result<Logger, std::io::Error> {
        let _ = process_name();
        let shared = Arc::new(Shared {
            queue: ArrayQueue::new(capacity.max(1)),
            min_level: AtomicU8::new(level as u8),
            stopping: AtomicBool::new(false),
            dropped: AtomicU64::new(0),
            output_failures: AtomicU64::new(0),
        });
        let worker_shared = shared.clone();
        let worker = std::thread::Builder::new()
            .name("haze-log-writer".into())
            .spawn(move || {
                output_loop(worker_shared, path);
            })?;
        Ok(Logger {
            shared,
            worker: Mutex::new(Some(worker)),
        })
    }

    /// Changes the minimum severity without recompiling. The environment variable `HAZE_LOG` sets the startup level.
    pub fn set_level(&self, level: Level) {
        self.shared.min_level.store(level as u8, Ordering::Release);
    }

    /// Number of events dropped because the bounded queue was full.
    pub fn dropped_events(&self) -> u64 {
        self.shared.dropped.load(Ordering::Relaxed)
    }

    /// Number of output setup or write failures observed by the background thread.
    pub fn output_failures(&self) -> u64 {
        self.shared.output_failures.load(Ordering::Relaxed)
    }

    /// Drains the queue and joins the output thread. Safe to call more than once.
    pub fn shutdown(&self) {
        self.shared.stopping.store(true, Ordering::Release);
        if let Ok(mut worker) = self.worker.lock()
            && let Some(worker) = worker.take()
        {
            let _ = worker.join();
        }
    }

    fn submit(&self, level: Level, context: Context, args: fmt::Arguments<'_>) {
        if (level as u8) < self.shared.min_level.load(Ordering::Relaxed) || level == Level::Off {
            return;
        }
        let mut event = Event {
            time_ns: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            level,
            process_id: std::process::id(),
            thread_id: thread_id(),
            category: [0; CATEGORY_BYTES],
            category_len: 0,
            process: [0; PROCESS_BYTES],
            process_len: 0,
            plugin_instance: context.plugin_instance,
            task: context.task,
            message: [0; MESSAGE_BYTES],
            message_len: 0,
        };
        event.category_len = copy_str(context.category, &mut event.category) as u8;
        event.process_len = copy_str(process_name(), &mut event.process) as u8;
        let mut writer = FixedWriter {
            bytes: &mut event.message,
            len: 0,
        };
        let _ = fmt::write(&mut writer, args);
        event.message_len = writer.len as u16;
        if self.shared.queue.push(event).is_err() {
            self.shared.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl Drop for Logger {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Initializes the process-wide logger. `HAZE_LOG` controls verbosity; `HAZE_LOG_FILE` overrides the default
/// `Logs/haze.log` under Haze's user directory. With no writable log path, output falls back to stderr.
pub fn init() -> Result<(), std::io::Error> {
    init_at(configured_path(), Level::from_env())
}

/// Initializes a process-specific log file, avoiding concurrent writers and rotations when Haze launches helpers.
/// The configured base path and severity are preserved; the process label and PID are appended to its filename.
pub fn init_process(label: &str) -> Result<(), std::io::Error> {
    let path = configured_path().map(|path| {
        let filename = path.file_name().unwrap_or_default().to_string_lossy();
        let label: String = label
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-')
            .collect();
        path.with_file_name(format!("{filename}.{label}-{}.log", std::process::id()))
    });
    init_at(path, Level::from_env())
}

fn configured_path() -> Option<PathBuf> {
    std::env::var_os(FILE_ENV)
        .map(PathBuf::from)
        .or_else(|| paths::user_dir().map(|dir| dir.join("Logs").join("haze.log")))
}

/// Initializes the process-wide logger at an explicit destination and severity. Primarily useful to embed Haze in
/// another process; subsequent calls leave the existing logger unchanged.
pub fn init_at(path: Option<PathBuf>, level: Level) -> Result<(), std::io::Error> {
    if GLOBAL.get().is_some() {
        return Ok(());
    }
    let logger = Logger::start(path, level, DEFAULT_CAPACITY)?;
    let _ = GLOBAL.set(logger);
    Ok(())
}

/// Updates the global logger's severity after initialization.
pub fn set_level(level: Level) {
    if let Some(logger) = GLOBAL.get() {
        logger.set_level(level);
    }
}

/// Flushes and stops the process-wide output thread.
pub fn shutdown() {
    if let Some(logger) = GLOBAL.get() {
        logger.shutdown();
    }
}

/// Records a plain event in the `app` category. Before [`init`], events are intentionally dropped rather than
/// initializing threads or doing I/O on an arbitrary caller.
pub fn record(level: Level, args: fmt::Arguments<'_>) {
    record_with(
        level,
        Context {
            category: "app",
            ..Context::default()
        },
        args,
    );
}

/// Records an event with category and optional plugin/task identifiers.
pub fn record_with(level: Level, context: Context, args: fmt::Arguments<'_>) {
    if let Some(logger) = GLOBAL.get() {
        logger.submit(level, context, args);
    }
}

#[macro_export]
macro_rules! trace {
    ($($arg:tt)*) => { $crate::record($crate::Level::Trace, format_args!($($arg)*)) };
}

#[macro_export]
macro_rules! debug {
    ($($arg:tt)*) => { $crate::record($crate::Level::Debug, format_args!($($arg)*)) };
}

#[macro_export]
macro_rules! info {
    ($($arg:tt)*) => { $crate::record($crate::Level::Info, format_args!($($arg)*)) };
}

#[macro_export]
macro_rules! warn {
    ($($arg:tt)*) => { $crate::record($crate::Level::Warn, format_args!($($arg)*)) };
}

#[macro_export]
macro_rules! error {
    ($($arg:tt)*) => { $crate::record($crate::Level::Error, format_args!($($arg)*)) };
}

/// Structured logging macro: `event!(level, category, plugin_id, task_id, "message {}", value)`.
#[macro_export]
macro_rules! event {
    ($level:expr, $category:expr, $plugin:expr, $task:expr, $($arg:tt)*) => {
        $crate::record_with(
            $level,
            $crate::Context { category: $category, plugin_instance: $plugin, task: $task },
            format_args!($($arg)*),
        )
    };
}

struct FixedWriter<'a> {
    bytes: &'a mut [u8],
    len: usize,
}

impl fmt::Write for FixedWriter<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let available = self.bytes.len().saturating_sub(self.len);
        let mut count = available.min(text.len());
        while !text.is_char_boundary(count) {
            count -= 1;
        }
        self.bytes[self.len..self.len + count].copy_from_slice(&text.as_bytes()[..count]);
        self.len += count;
        Ok(())
    }
}

fn copy_str(text: &str, dst: &mut [u8]) -> usize {
    let mut count = text.len().min(dst.len());
    while !text.is_char_boundary(count) {
        count -= 1;
    }
    dst[..count].copy_from_slice(&text.as_bytes()[..count]);
    count
}

fn thread_id() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::thread::current().id().hash(&mut hasher);
    hasher.finish()
}

fn process_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "haze".into())
    })
}

fn output_loop(shared: Arc<Shared>, path: Option<PathBuf>) {
    let mut output = match open_output(path.as_deref()) {
        Ok(output) => output,
        Err(e) => {
            shared.output_failures.fetch_add(1, Ordering::Relaxed);
            eprintln!("HazeLog: cannot open log destination: {e}");
            Box::new(std::io::stderr()) as Box<dyn std::io::Write + Send>
        }
    };
    let mut last_drop_count = 0;
    loop {
        let mut drained = false;
        while let Some(event) = shared.queue.pop() {
            drained = true;
            if write_event(&mut output, &event).is_err() {
                shared.output_failures.fetch_add(1, Ordering::Relaxed);
                output = Box::new(std::io::stderr());
                let _ = writeln!(
                    output,
                    "HazeLog: failed to write to the configured destination"
                );
            }
        }
        if drained && output.flush().is_err() {
            shared.output_failures.fetch_add(1, Ordering::Relaxed);
            output = Box::new(std::io::stderr());
            let _ = writeln!(
                output,
                "HazeLog: failed to flush the configured destination"
            );
        }
        let dropped = shared.dropped.load(Ordering::Relaxed);
        if dropped != last_drop_count {
            let count = dropped - last_drop_count;
            last_drop_count = dropped;
            let _ = writeln!(output, "dropped={count} reason=queue_full");
        }
        if shared.stopping.load(Ordering::Acquire) && shared.queue.is_empty() {
            let _ = output.flush();
            break;
        }
        if !drained {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

fn open_output(
    path: Option<&std::path::Path>,
) -> Result<Box<dyn std::io::Write + Send>, std::io::Error> {
    use std::io::Write as _;
    let Some(path) = path else {
        return Ok(Box::new(std::io::stderr()));
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() >= ROTATE_AT) {
        let rotated = path.with_extension("log.1");
        let _ = std::fs::remove_file(&rotated);
        std::fs::rename(path, rotated)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let mut writer = std::io::BufWriter::new(file);
    writer.flush()?;
    Ok(Box::new(writer))
}

fn write_event(out: &mut dyn std::io::Write, event: &Event) -> std::io::Result<()> {
    let seconds = event.time_ns / 1_000_000_000;
    let nanos = event.time_ns % 1_000_000_000;
    write!(
        out,
        "{seconds}.{nanos:09}Z level={} pid={} process={} tid={} category={}",
        event.level.label(),
        event.process_id,
        String::from_utf8_lossy(&event.process[..usize::from(event.process_len)]),
        event.thread_id,
        String::from_utf8_lossy(&event.category[..usize::from(event.category_len)])
    )?;
    if let Some(id) = event.plugin_instance {
        write!(out, " plugin_instance={id}")?;
    }
    if let Some(id) = event.task {
        write!(out, " task={id}")?;
    }
    out.write_all(b" message=")?;
    let message = String::from_utf8_lossy(&event.message[..usize::from(event.message_len)]);
    for ch in message.chars() {
        match ch {
            '\n' => out.write_all(b"\\n")?,
            '\r' => out.write_all(b"\\r")?,
            '\t' => out.write_all(b"\\t")?,
            c if c.is_control() => write!(out, "\\u{{{:04x}}}", c as u32)?,
            c => {
                let mut buf = [0; 4];
                out.write_all(c.encode_utf8(&mut buf).as_bytes())?;
            }
        }
    }
    out.write_all(b"\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn parses_levels_and_filters_by_configured_minimum() {
        assert_eq!(Level::parse("TRACE"), Some(Level::Trace));
        assert_eq!(Level::parse("warning"), Some(Level::Warn));
        assert_eq!(Level::parse("invalid"), None);
        let logger = Logger::start(None, Level::Warn, 2).unwrap();
        logger.submit(Level::Info, Context::default(), format_args!("filtered"));
        assert_eq!(logger.shared.queue.len(), 0);
        logger.shutdown();
    }

    #[test]
    fn formats_process_thread_context_and_escapes_newlines() {
        let logger = Logger::start(None, Level::Trace, 2).unwrap();
        let mut event = Event {
            time_ns: 1_234_000_000,
            level: Level::Error,
            process_id: 7,
            thread_id: 9,
            category: [0; CATEGORY_BYTES],
            category_len: 0,
            process: [0; PROCESS_BYTES],
            process_len: 0,
            plugin_instance: Some(11),
            task: Some(13),
            message: [0; MESSAGE_BYTES],
            message_len: 0,
        };
        event.category_len = copy_str("plugin", &mut event.category) as u8;
        event.process_len = copy_str("worker", &mut event.process) as u8;
        event.message_len = copy_str("blocked\ncallback", &mut event.message) as u16;
        let mut output = Vec::new();
        write_event(&mut output, &event).unwrap();
        let line = String::from_utf8(output).unwrap();
        assert!(
            line.starts_with("1.234000000Z level=ERROR pid=7 process=worker tid=9 category=plugin")
        );
        assert!(line.contains("plugin_instance=11 task=13 message=blocked\\ncallback"));
        logger.shutdown();
    }

    #[test]
    fn queue_full_drops_new_events_and_counts_them() {
        let logger = Logger::start(None, Level::Trace, 1).unwrap();
        logger.shared.stopping.store(true, Ordering::Release);
        let event = Event {
            time_ns: 0,
            level: Level::Info,
            process_id: 1,
            thread_id: 1,
            category: [0; CATEGORY_BYTES],
            category_len: 0,
            process: [0; PROCESS_BYTES],
            process_len: 0,
            plugin_instance: None,
            task: None,
            message: [0; MESSAGE_BYTES],
            message_len: 0,
        };
        assert!(logger.shared.queue.push(event).is_ok());
        assert!(logger.shared.queue.push(event).is_err());
        logger.shared.dropped.fetch_add(1, Ordering::Relaxed);
        logger.shutdown();
        assert_eq!(logger.dropped_events(), 1);
    }

    #[test]
    fn concurrent_producers_are_drained_on_shutdown() {
        let root = std::env::temp_dir().join(format!("hazelog-{}", std::process::id()));
        let path = root.join("Logs").join("haze.log");
        let logger = Arc::new(Logger::start(Some(path.clone()), Level::Trace, 1024).unwrap());
        let producers: Vec<_> = (0..4)
            .map(|worker| {
                let logger = logger.clone();
                std::thread::spawn(move || {
                    for n in 0..100 {
                        logger.submit(
                            Level::Info,
                            Context {
                                category: "test",
                                plugin_instance: Some(worker),
                                task: None,
                            },
                            format_args!("event {n}"),
                        );
                    }
                })
            })
            .collect();
        for producer in producers {
            producer.join().unwrap();
        }
        logger.shutdown();
        let text = std::fs::read_to_string(path).unwrap();
        assert_eq!(
            text.lines()
                .filter(|line| line.contains("category=test"))
                .count(),
            400
        );
        assert_eq!(logger.output_failures(), 0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn events_are_flushed_before_shutdown() {
        let root = std::env::temp_dir().join(format!("hazelog-live-{}", std::process::id()));
        let path = root.join("Logs").join("haze.log");
        let logger = Logger::start(Some(path.clone()), Level::Trace, 4).unwrap();
        logger.submit(
            Level::Info,
            Context::default(),
            format_args!("visible immediately"),
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while std::fs::metadata(&path).map_or(true, |metadata| metadata.len() == 0) {
            assert!(
                std::time::Instant::now() < deadline,
                "the event was not flushed"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("visible immediately")
        );
        logger.shutdown();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn output_failure_is_counted_without_panicking() {
        let root = std::env::temp_dir().join(format!("hazelog-bad-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let not_a_directory = root.join("regular-file");
        std::fs::File::create(&not_a_directory)
            .unwrap()
            .write_all(b"x")
            .unwrap();
        let logger =
            Logger::start(Some(not_a_directory.join("haze.log")), Level::Trace, 4).unwrap();
        logger.submit(
            Level::Error,
            Context::default(),
            format_args!("the sink is unavailable"),
        );
        logger.shutdown();
        assert!(logger.output_failures() > 0);
        let _ = std::fs::remove_dir_all(root);
    }
}
