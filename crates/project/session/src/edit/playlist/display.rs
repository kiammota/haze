// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 adaster98
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Background waveform preparation for painting. The UI only polls completed results.

use super::{Samples, Wave};
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{mpsc, Arc, OnceLock};

const PCM_FRAMES: usize = 4_000_000;
const PCM_BYTES: usize = 64 * 1024 * 1024;
const WINDOW_BYTES: usize = 16 * 1024 * 1024;
const WINDOW_BLOCK: usize = 16_384;
const WINDOW_MAX: usize = 262_144;
const QUEUE: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Wave,
    Tones,
    Window { start: usize, frames: usize },
}

#[derive(Debug)]
enum Result {
    Wave(String, Option<Wave>, Option<Arc<engine::Sample>>),
    Tones(String, Option<dsp::tone::Tones>),
    Window(String, usize, usize, Option<Arc<engine::Sample>>),
}

struct Job {
    name: String,
    settings: crate::settings_file::SettingsStore,
    kind: Kind,
    reply: mpsc::Sender<Result>,
}

fn worker() -> Option<&'static mpsc::SyncSender<Job>> {
    static WORKER: OnceLock<Option<mpsc::SyncSender<Job>>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<Job>(QUEUE);
            std::thread::Builder::new()
                .name("waveform-cache".into())
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        // Path lookup may inspect directories, including network mounts.
                        let file =
                            PathBuf::from(crate::plugins::resolve_sample(&job.settings, &job.name));
                        let result = match job.kind {
                            Kind::Wave => {
                                // Keep short files at full resolution. Large recordings use streaming peak decoding.
                                let pcm = engine::sample::load_bounded(&file, PCM_FRAMES)
                                    .ok()
                                    .map(Arc::new);
                                let wave =
                                    pcm.as_ref().map(Wave::from_shared_sample).or_else(|| {
                                        engine::sample::peaks(&file)
                                            .ok()
                                            .map(|p| Wave::new(p.rate, p.frames, p.per, p.values))
                                    });
                                Result::Wave(job.name, wave, pcm)
                            }
                            Kind::Tones => {
                                let tones = engine::sample::load_bounded(&file, PCM_FRAMES)
                                    .ok()
                                    .map(|s| {
                                        dsp::tone::Tones::analyse_stereo(&s.left, &s.right, s.rate)
                                    });
                                Result::Tones(job.name, tones)
                            }
                            Kind::Window { start, frames } => Result::Window(
                                job.name,
                                start,
                                frames,
                                engine::sample::load_window(&file, start, frames)
                                    .ok()
                                    .map(Arc::new),
                            ),
                        };
                        if job.reply.send(result).is_ok() {
                            crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::AsyncWork);
                        }
                    }
                })
                .ok()
                .map(|_| tx)
        })
        .as_ref()
}

#[derive(Debug, Default)]
pub(super) struct Jobs {
    channel: Option<(mpsc::Sender<Result>, mpsc::Receiver<Result>)>,
    pending: HashSet<(String, Kind)>,
    attempted: HashSet<String>,
    pcm: VecDeque<(String, Arc<engine::Sample>)>,
    bytes: usize,
    windows: VecDeque<(String, usize, Arc<engine::Sample>)>,
    window_bytes: usize,
    failed_windows: HashSet<(String, Kind)>,
    changed: bool,
}

impl Jobs {
    fn request(&mut self, name: &str, settings: &crate::settings_file::SettingsStore, kind: Kind) {
        let key = (name.to_owned(), kind);
        if self.pending.contains(&key) {
            return;
        }
        let Some(tx) = worker() else { return };
        let (reply, _) = self.channel.get_or_insert_with(mpsc::channel);
        if tx
            .try_send(Job {
                name: name.to_owned(),
                settings: settings.clone(),
                kind,
                reply: reply.clone(),
            })
            .is_ok()
        {
            self.pending.insert(key);
        }
    }

    fn keep(&mut self, name: String, sample: Arc<engine::Sample>) {
        let size = (sample.left.capacity() + sample.right.capacity()) * size_of::<f32>();
        if size > PCM_BYTES {
            return;
        }
        while self.bytes + size > PCM_BYTES {
            let Some((_, old)) = self.pcm.pop_back() else {
                break;
            };
            self.bytes -= (old.left.capacity() + old.right.capacity()) * size_of::<f32>();
        }
        self.bytes += size;
        self.pcm.push_front((name, sample));
    }

    fn keep_window(&mut self, name: String, start: usize, sample: Arc<engine::Sample>) {
        let size = sample.decoded_bytes();
        if size > WINDOW_BYTES || size == 0 {
            return;
        }
        while self.window_bytes + size > WINDOW_BYTES {
            let Some((_, _, old)) = self.windows.pop_back() else {
                break;
            };
            self.window_bytes -= old.decoded_bytes();
        }
        self.window_bytes += size;
        self.windows.push_front((name, start, sample));
    }

    pub(super) fn invalidate_paths(&mut self, keys: &[&str]) {
        let matches = |name: &str| keys.iter().any(|&k| !k.is_empty() && k == name);
        for &key in keys {
            if !key.is_empty() {
                self.attempted.remove(key);
            }
        }
        self.pcm.retain(|(name, _)| !matches(name));
        self.bytes = self
            .pcm
            .iter()
            .map(|(_, s)| (s.left.capacity() + s.right.capacity()) * size_of::<f32>())
            .sum();
        self.windows.retain(|(name, _, _)| !matches(name));
        self.window_bytes = self.windows.iter().map(|(_, _, s)| s.decoded_bytes()).sum();
        self.failed_windows.retain(|(name, _)| !matches(name));
        self.changed = true;
    }
}

impl Samples {
    fn poll_display(&self) {
        let mut jobs = self.display.borrow_mut();
        let mut results = Vec::new();
        if let Some((_, rx)) = &jobs.channel {
            while let Ok(result) = rx.try_recv() {
                results.push(result);
            }
        }
        for result in results {
            jobs.changed = true;
            match result {
                Result::Wave(name, wave, pcm) => {
                    jobs.pending.remove(&(name.clone(), Kind::Wave));
                    jobs.attempted.insert(name.clone());
                    if let Some(pcm) = pcm {
                        jobs.keep(name.clone(), pcm);
                    }
                    // A failed detail request must not discard an existing project summary.
                    if wave.is_some() || !self.waves.borrow().contains_key(&name) {
                        self.waves.borrow_mut().insert(name, wave.map(Rc::new));
                    }
                }
                Result::Tones(name, tones) => {
                    jobs.pending.remove(&(name.clone(), Kind::Tones));
                    self.tones.borrow_mut().insert(name, tones.map(Rc::new));
                }
                Result::Window(name, start, frames, sample) => {
                    let key = (name.clone(), Kind::Window { start, frames });
                    if jobs.pending.remove(&key) {
                        if let Some(sample) = sample {
                            jobs.keep_window(name, start, sample);
                        } else {
                            if jobs.failed_windows.len() >= QUEUE {
                                jobs.failed_windows.clear();
                            }
                            jobs.failed_windows.insert(key);
                        }
                    }
                }
            }
        }
    }

    /// Collect finished waveform jobs and report whether any view needs to redraw.
    pub fn take_display_updates(&self) -> bool {
        self.poll_display();
        std::mem::take(&mut self.display.borrow_mut().changed)
    }

    /// A nonblocking waveform lookup for paint paths.
    pub fn display_wave(
        &self,
        st: &crate::settings_file::SettingsStore,
        path: &str,
    ) -> Option<Rc<Wave>> {
        self.poll_display();
        let existing = self.waves.borrow().get(path).cloned();
        if !self.wait
            && existing
                .as_ref()
                .is_none_or(|w| w.as_ref().is_some_and(|w| w.pcm().is_none()))
        {
            let mut jobs = self.display.borrow_mut();
            if !jobs.attempted.contains(path) {
                jobs.request(path, st, Kind::Wave);
            }
        }
        existing.flatten()
    }

    /// A nonblocking colour analysis lookup for paint paths.
    pub fn display_tones(
        &self,
        st: &crate::settings_file::SettingsStore,
        path: &str,
    ) -> Option<Rc<dsp::tone::Tones>> {
        self.poll_display();
        if let Some(tones) = self.tones.borrow().get(path) {
            return tones.clone();
        }
        if !self.wait {
            self.display.borrow_mut().request(path, st, Kind::Tones);
        }
        None
    }

    /// Request exact PCM for a visible source window of a long recording. The UI never decodes the file.
    /// Returned samples are indexed relative to the returned source-frame offset.
    pub fn display_window(
        &self,
        st: &crate::settings_file::SettingsStore,
        path: &str,
        first: usize,
        end: usize,
        total: usize,
    ) -> Option<(usize, Arc<engine::Sample>)> {
        self.poll_display();
        let end = end.min(total);
        if first >= end || end - first > WINDOW_MAX - 2 * WINDOW_BLOCK {
            return None;
        }
        let mut jobs = self.display.borrow_mut();
        if let Some(i) = jobs.windows.iter().position(|(p, start, s)| {
            p == path && *start <= first && start.saturating_add(s.frames()) >= end
        }) {
            let entry = jobs.windows.remove(i).unwrap();
            let result = (entry.1, Arc::clone(&entry.2));
            jobs.windows.push_front(entry);
            return Some(result);
        }
        if self.wait
            || jobs
                .pending
                .iter()
                .filter(|(p, k)| p == path && matches!(k, Kind::Window { .. }))
                .count()
                >= 2
        {
            return None;
        }
        let start = (first / WINDOW_BLOCK) * WINDOW_BLOCK;
        let end = end
            .div_ceil(WINDOW_BLOCK)
            .saturating_mul(WINDOW_BLOCK)
            .min(total);
        let kind = Kind::Window {
            start,
            frames: end - start,
        };
        if !jobs.failed_windows.contains(&(path.to_owned(), kind)) {
            jobs.request(path, st, kind);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn long_sample_windows_are_loaded_off_thread_and_reused() {
        let file =
            std::env::temp_dir().join(format!("haze-wave-window-{}.wav", std::process::id()));
        let pcm: Vec<f32> = (0..50_000)
            .flat_map(|i| [(i % 101) as f32 / 100.0, -((i % 79) as f32 / 80.0)])
            .collect();
        engine::wav::write_f32_stereo(&mut std::fs::File::create(&file).unwrap(), 48_000, &pcm)
            .unwrap();
        let path = file.to_string_lossy().into_owned();
        let settings = crate::settings_file::SettingsStore::memory();
        let samples = Samples::default();
        let deadline = Instant::now() + Duration::from_secs(15);
        let (offset, window) = loop {
            if let Some(window) = samples.display_window(&settings, &path, 20_000, 21_000, 50_000) {
                break window;
            }
            assert!(
                Instant::now() < deadline,
                "waveform window worker timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(offset, WINDOW_BLOCK);
        let i = 20_123 - offset;
        assert_eq!(window.left[i], pcm[20_123 * 2]);
        assert_eq!(window.right[i], pcm[20_123 * 2 + 1]);
        let (_, reused) = samples
            .display_window(&settings, &path, 20_010, 20_020, 50_000)
            .unwrap();
        assert!(Arc::ptr_eq(&window, &reused));
        assert!(
            samples
                .display_window(&settings, &path, 0, WINDOW_MAX, 2 * WINDOW_MAX)
                .is_none()
        );
        let _ = std::fs::remove_file(file);
    }
}
