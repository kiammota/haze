// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Cross-platform external file drops and asynchronous audio validation.
//!
//! The window shell only supplies paths. This module classifies common file containers from their contents (not just
//! their names), then validates audio with the same decoder used by the audio engine. Decoding is serialized on one
//! bounded worker so a large or malformed file cannot stall the UI thread or create an unbounded number of workers.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
#[cfg(not(test))]
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::Arc;

const QUEUE_CAPACITY: usize = 32;
const AUDIO_EXTENSIONS: &[&str] = &[
    "wav", "wave", "flac", "mp3", "ogg", "oga", "opus", "wv", "aif", "aiff", "aifc", "m4a", "mp4",
    "aac",
];

/// Destination captured at the moment the operating-system drag is released. Later mouse movement cannot redirect an
/// import that is still being decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Target {
    Playlist {
        track_id: Option<u32>,
        fallback_track: u16,
        ppq: u16,
        tick: u32,
    },
    /// Replace a Playlist audio clip channel's source sample globally across all linked instances.
    PlaylistReplace {
        channel: u32,
    },
    /// Replace a sampler, or insert before a stable channel ID. No ID means append.
    Rack {
        channel: Option<u32>,
        before: Option<u32>,
    },
    Plugin {
        channel: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Directory,
    Audio,
    Midi,
    Project,
    Archive,
    ChannelState,
    Preset,
    Theme,
    PluginPackage,
    Unsupported,
}

/// Visual placement shown while an audio file is being dragged over the Playlist. The preview uses the same snapped
/// track and tick that the release handler will resolve; its width is deliberately only a placement cue until the
/// file is actually decoded and its true duration is known.
#[derive(Clone, Debug)]
pub(crate) struct Preview {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) track: u16,
    pub(crate) tick: u32,
    pub(crate) precise_tick: f64,
    pub(crate) len_ticks: Option<u32>,
    pub(crate) wave: Option<std::rc::Rc<crate::playlist::Wave>>,
    /// Existing clip index when hovering to replace a clip's linked sample globally.
    pub(crate) replace_clip: Option<usize>,
}

impl PartialEq for Preview {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
            && self.name == other.name
            && self.track == other.track
            && self.tick == other.tick
            && self.precise_tick == other.precise_tick
            && self.len_ticks == other.len_ticks
            && self.wave.is_some() == other.wave.is_some()
            && self.replace_clip == other.replace_clip
    }
}

#[derive(Clone)]
pub(crate) struct PreviewData {
    pub(crate) path: PathBuf,
    pub(crate) generation: u64,
    pub(crate) len_ticks: u32,
    pub(crate) wave: std::rc::Rc<crate::playlist::Wave>,
    /// Held only while this drag preview is visible, so the summary's weak PCM link can draw at close zoom.
    pub(crate) _sample: Arc<engine::Sample>,
}

#[cfg(not(test))]
struct PreviewJob {
    path: PathBuf,
    generation: u64,
}

pub(crate) struct PreviewReady {
    pub(crate) path: PathBuf,
    pub(crate) generation: u64,
    pub(crate) result: Result<(Arc<engine::Sample>, crate::playlist::Wave), String>,
}

/// A pending import is the same path, destination and project generation. Dropping one sample to another position is
/// a separate operation; duplicate notifications for the exact same drop are coalesced.
pub(crate) type ImportKey = (PathBuf, Target, u64);

/// The result sent back from the decoder worker to the UI thread.
pub(crate) struct Completed {
    pub(crate) path: PathBuf,
    pub(crate) target: Target,
    pub(crate) generation: u64,
    pub(crate) key: ImportKey,
    pub(crate) result: Result<Arc<engine::Sample>, String>,
    /// Playlist waveform prepared off the UI thread so a long sample cannot stall clip creation.
    pub(crate) wave: Option<crate::playlist::Wave>,
}

#[cfg(not(test))]
struct Job {
    path: PathBuf,
    target: Target,
    generation: u64,
    key: ImportKey,
}

/// Bounded, single-worker importer. `Receiver` is only consumed by the UI thread; the worker never touches application
/// state, windows, or project data.
pub(crate) struct Imports {
    #[cfg(not(test))]
    tx: Option<SyncSender<Job>>,
    rx: Receiver<Completed>,
    pending: HashSet<ImportKey>,
    #[cfg(not(test))]
    preview_tx: Option<SyncSender<PreviewJob>>,
    preview_rx: Receiver<PreviewReady>,
}

impl Imports {
    pub(crate) fn new() -> Self {
        let (tx_done, rx_done) = mpsc::sync_channel::<Completed>(QUEUE_CAPACITY);
        let (preview_done_tx, preview_rx) = mpsc::sync_channel::<PreviewReady>(1);

        #[cfg(test)]
        {
            // Unit tests validate the decoder directly without creating a worker per App.
            drop(tx_done);
            drop(preview_done_tx);
        }

        #[cfg(not(test))]
        let sender = {
            let (tx, rx_jobs) = mpsc::sync_channel::<Job>(QUEUE_CAPACITY);
            let worker = std::thread::Builder::new()
                .name("haze-file-import".into())
                .spawn(move || {
                    while let Ok(job) = rx_jobs.recv() {
                        // A malformed media container must not kill the sole worker and strand every queued import.
                        let imported =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                let result = validate_audio(&job.path);
                                let wave = match (&result, job.target) {
                                    (
                                        Ok(sample),
                                        Target::Playlist { .. } | Target::PlaylistReplace { .. },
                                    ) => Some(waveform_shared(sample)),
                                    _ => None,
                                };
                                (result, wave)
                            }));
                        let (result, wave) = imported.unwrap_or_else(|_| {
                            (Err("The audio decoder failed unexpectedly".into()), None)
                        });
                        let done = Completed {
                            path: job.path,
                            target: job.target,
                            generation: job.generation,
                            key: job.key,
                            result,
                            wave,
                        };
                        if tx_done.send(done).is_err() {
                            break;
                        }
                        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::AsyncWork);
                    }
                });
            worker.ok().map(|_| tx)
        };

        #[cfg(not(test))]
        let preview_sender = {
            let (preview_tx, preview_jobs) = mpsc::sync_channel::<PreviewJob>(1);
            std::thread::Builder::new()
                .name("haze-file-preview".into())
                .spawn(move || {
                    while let Ok(job) = preview_jobs.recv() {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            validate_audio(&job.path).map(|sample| {
                                let wave = waveform_shared(&sample);
                                (sample, wave)
                            })
                        }))
                        .unwrap_or_else(|_| {
                            Err("The audio preview decoder failed unexpectedly".into())
                        });
                        if preview_done_tx
                            .send(PreviewReady {
                                path: job.path,
                                generation: job.generation,
                                result,
                            })
                            .is_err()
                        {
                            break;
                        }
                        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::AsyncWork);
                    }
                })
                .ok()
                .map(|_| preview_tx)
        };

        Self {
            #[cfg(not(test))]
            tx: sender,
            rx: rx_done,
            pending: HashSet::new(),
            #[cfg(not(test))]
            preview_tx: preview_sender,
            preview_rx,
        }
    }

    /// Queues a path without blocking. Duplicate notifications for the same path, target and project are coalesced.
    #[cfg(not(test))]
    pub(crate) fn submit(
        &mut self,
        path: PathBuf,
        target: Target,
        generation: u64,
    ) -> Result<(), &'static str> {
        let key = import_key(&path, target, generation);
        if self.pending.contains(&key) {
            return Err("This file is already being checked");
        }
        if self.pending.len() >= QUEUE_CAPACITY {
            return Err(
                "Too many file imports are pending; wait for the current imports to finish",
            );
        }
        let Some(tx) = &self.tx else {
            return Err("The background file-import worker is unavailable");
        };
        let job = Job {
            path,
            target,
            generation,
            key: key.clone(),
        };
        match tx.try_send(job) {
            Ok(()) => {
                self.pending.insert(key);
                Ok(())
            }
            Err(TrySendError::Full(_)) => {
                Err("The file-import queue is full; wait for the current imports to finish")
            }
            Err(TrySendError::Disconnected(_)) => {
                Err("The background file-import worker has stopped")
            }
        }
    }

    /// Takes completed imports. Their keys remain reserved until the UI actually commits or rejects each result; this
    /// also coalesces duplicate drops while a modal dialog is deferring the completed work.
    pub(crate) fn drain(&mut self) -> Vec<Completed> {
        let mut done = Vec::new();
        while let Ok(item) = self.rx.try_recv() {
            done.push(item);
        }
        done
    }

    /// Releases the duplicate-suppression key after the result has been consumed by the application.
    pub(crate) fn finish(&mut self, key: &ImportKey) {
        self.pending.remove(key);
    }

    /// Decode hover media on a persistent worker so identifying a drag never opens or reads the file on the UI thread.
    #[cfg(not(test))]
    pub(crate) fn preview(&self, path: PathBuf, generation: u64) -> Result<(), &'static str> {
        let Some(tx) = &self.preview_tx else {
            return Err("The background preview worker is unavailable");
        };
        tx.try_send(PreviewJob { path, generation })
            .map_err(|error| match error {
                TrySendError::Full(_) => "The background preview worker is busy",
                TrySendError::Disconnected(_) => "The background preview worker has stopped",
            })
    }

    #[cfg(test)]
    pub(crate) fn preview(&self, _path: PathBuf, _generation: u64) -> Result<(), &'static str> {
        Err("The background preview worker is unavailable")
    }

    pub(crate) fn drain_previews(&self) -> Vec<PreviewReady> {
        self.preview_rx.try_iter().collect()
    }
}

impl Default for Imports {
    fn default() -> Self {
        Self::new()
    }
}

/// Identifies common formats from the file header before falling back to known extensions. Audio has priority over a
/// misleading extension: a WAV renamed to `.bin` is still audio, while a text file renamed to `.wav` is only a
/// candidate and must still pass the real decoder before it is imported.
pub(crate) fn classify(path: &Path) -> Kind {
    match crate::plugin_db::classify_install_source(path) {
        crate::plugin_db::InstallClassification::Plugin(_)
        | crate::plugin_db::InstallClassification::Installer { .. } => return Kind::PluginPackage,
        crate::plugin_db::InstallClassification::Archive(crate::plugin_db::ArchiveKind::Zip) => {
            return if crate::plugin_db::zip_looks_like_plugin_package(path) {
                Kind::PluginPackage
            } else {
                Kind::Archive
            };
        }
        crate::plugin_db::InstallClassification::Archive(_) => return Kind::PluginPackage,
        crate::plugin_db::InstallClassification::Unsupported(_) => {}
    }
    if path.is_dir() {
        return Kind::Directory;
    }
    // Never open FIFOs, sockets, devices or other special paths while handling a UI event: opening a FIFO can block
    // indefinitely. Symlinks to regular files still pass this check.
    if !path.is_file() {
        return Kind::Unsupported;
    }

    // Preserve established project/plugin/theme handling before probing generic media headers. A file with a special
    // Haze/FL project or preset extension must not be redirected merely because its first bytes resemble audio.
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default();
    if crate::project_files::is_project(path) {
        return Kind::Project;
    }
    if crate::channel_states::is_state_file(path) {
        return Kind::ChannelState;
    }
    if crate::presets::is_preset_file(path) {
        return Kind::Preset;
    }
    if ext.eq_ignore_ascii_case("flstheme")
        || ext.eq_ignore_ascii_case("txt") && path.file_name().is_some_and(|n| n == "theme.txt")
    {
        return Kind::Theme;
    }
    if ext.eq_ignore_ascii_case("zip") {
        return Kind::Archive;
    }

    let mut head = [0u8; 16];
    let read = std::fs::File::open(path)
        .map(|mut file| {
            let mut count = 0;
            while count < head.len() {
                match file.read(&mut head[count..]) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => count += n,
                }
            }
            count
        })
        .unwrap_or(0);
    let b = &head[..read];

    if is_audio_header(b) {
        Kind::Audio
    } else if b.starts_with(b"MThd")
        || ext.eq_ignore_ascii_case("mid")
        || ext.eq_ignore_ascii_case("midi")
    {
        Kind::Midi
    } else if b.starts_with(b"PK\x03\x04")
        || b.starts_with(b"PK\x05\x06")
        || b.starts_with(b"PK\x07\x08")
    {
        Kind::Archive
    } else if has_audio_extension(path) {
        // An extension makes this a candidate only; `validate_audio` must still decode it successfully.
        Kind::Audio
    } else {
        Kind::Unsupported
    }
}

/// A filename-only audio hint for drag batches. The full content sniff and decoder validation stay on the normal
/// import path; this helper performs no filesystem I/O while handling a pointer release.
pub(crate) fn has_audio_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

fn is_audio_header(b: &[u8]) -> bool {
    (b.len() >= 12
        && (&b[..4] == b"RIFF" || &b[..4] == b"RF64" || &b[..4] == b"BW64")
        && &b[8..12] == b"WAVE")
        || (b.len() >= 12 && &b[..4] == b"FORM" && (&b[8..12] == b"AIFF" || &b[8..12] == b"AIFC"))
        || b.starts_with(b"fLaC")
        || b.starts_with(b"OggS")
        || b.starts_with(b"wvpk")
        || b.starts_with(b"ID3")
        || b.get(4..8).is_some_and(|four| four == b"ftyp")
        || (b.len() >= 2 && b[0] == 0xFF && b[1] & 0xE0 == 0xE0)
}

/// Windows paths are case-insensitive; coalesce repeated drops that differ only by letter case. Avoid canonicalize
/// here because resolving a network or removable path on the UI thread could block.
fn dedup_key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    return PathBuf::from(path.to_string_lossy().to_lowercase());
    #[cfg(not(windows))]
    path.to_owned()
}

pub(crate) fn import_key(path: &Path, target: Target, generation: u64) -> ImportKey {
    (dedup_key(path), target, generation)
}

/// Builds the same 64-frame min/max waveform summary used by `Samples::wave`, but on the import worker rather than the
/// UI thread. This keeps dropping a long recording responsive all the way through clip creation.
#[cfg(test)]
pub(crate) fn waveform(sample: &engine::Sample) -> crate::playlist::Wave {
    crate::playlist::Wave::from_sample(sample)
}

pub(crate) fn waveform_shared(sample: &Arc<engine::Sample>) -> crate::playlist::Wave {
    crate::playlist::Wave::from_shared_sample(sample)
}

/// Fully decodes the file and verifies that it contains usable, finite audio frames. A metadata stamp before and after
/// the decode prevents importing a file that was being replaced while it was read. One retry is allowed for a file
/// that changed during the first attempt.
pub(crate) fn validate_audio(path: &Path) -> Result<Arc<engine::Sample>, String> {
    for attempt in 0..2 {
        let before = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if !before.is_file() {
            return Err("The dropped path is not a regular file".into());
        }
        if before.len() == 0 {
            return Err("The file is empty".into());
        }
        let stamp = (before.len(), before.modified().ok());

        let sample = match engine::sample::load_shared(path) {
            Ok(sample) => sample,
            Err(error) => {
                // A file copied into place while being dropped can be temporarily incomplete. Retry once only when
                // the metadata proves that the file changed during the failed decode; preserve genuine decoder errors.
                let changed = std::fs::metadata(path)
                    .ok()
                    .is_some_and(|after| (after.len(), after.modified().ok()) != stamp);
                if changed && attempt == 0 {
                    continue;
                }
                return Err(error.to_string());
            }
        };
        if sample.rate == 0 || sample.frames() == 0 || sample.left.len() != sample.right.len() {
            return Err("The file contains no valid stereo audio frames".into());
        }
        if sample
            .left
            .iter()
            .chain(&sample.right)
            .any(|v| !v.is_finite())
        {
            return Err("The audio contains invalid non-finite sample values".into());
        }

        let after = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if stamp == (after.len(), after.modified().ok()) {
            return Ok(sample);
        }
        if attempt == 1 {
            return Err(
                "The file changed while it was being read; drop it again after the copy finishes"
                    .into(),
            );
        }
    }
    Err("Could not validate the audio file".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("haze-file-drop-{}-{name}", std::process::id()))
    }

    #[test]
    fn recognizes_audio_by_content_even_when_extension_is_wrong() {
        let path = temp_path("audio-renamed.bin");
        let sample = haze_wave::sample::Sample::from_channels(
            44100,
            vec![vec![0.25; 441]],
            haze_wave::sample::Format::Int16,
        );
        std::fs::write(
            &path,
            haze_wave::wav::write(&sample, haze_wave::wav::Depth::Own),
        )
        .unwrap();
        assert_eq!(classify(&path), Kind::Audio);
        assert!(
            validate_audio(&path).is_ok(),
            "a genuine WAV must pass the engine decoder"
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn extension_only_is_not_enough_to_accept_audio() {
        let path = temp_path("fake.wav");
        std::fs::write(&path, b"this is not an audio file").unwrap();
        assert_eq!(classify(&path), Kind::Audio);
        assert!(validate_audio(&path).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn recognizes_midi_from_content_without_extension() {
        let path = temp_path("midi-renamed.bin");
        std::fs::write(&path, b"MThd\0\0\0\x06\0\x01\0\x01\xE0").unwrap();
        assert_eq!(classify(&path), Kind::Midi);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn duplicate_suppression_does_not_merge_distinct_drop_positions() {
        let path = temp_path("same-sample.wav");
        let first = Target::Playlist {
            track_id: Some(4),
            fallback_track: 0,
            ppq: 96,
            tick: 0,
        };
        let second = Target::Playlist {
            track_id: Some(4),
            fallback_track: 0,
            ppq: 96,
            tick: 96,
        };
        assert_eq!(import_key(&path, first, 2), import_key(&path, first, 2));
        assert_ne!(import_key(&path, first, 2), import_key(&path, second, 2));
        assert_ne!(import_key(&path, first, 2), import_key(&path, first, 3));
    }
}
