// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Predicts the byte ranges of nearby PCM clips and warms the operating system's file cache.
//! Playback owns its current voice rings. Predictions carry only filenames and offsets and can be
//! dropped freely. This subsystem never waits for a prediction on the audio or transport thread.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant};

use model::{ChannelKind, ClipSource, Project};

const INTERVAL: Duration = Duration::from_millis(350);
const LOOKAHEAD_SECONDS: f64 = 2.5;
const QUEUE: usize = 12;
const HISTORY: usize = 64;
const WARM_FOR: Duration = Duration::from_secs(8);
const OS_READ_BYTES: usize = 128 * 1024;

struct Request {
    path: String,
    factory: Option<PathBuf>,
    source_ms: u64,
    generation: u64,
}

#[derive(Default)]
pub(super) struct Prefetch {
    tx: Option<SyncSender<Request>>,
    last: Option<Instant>,
    recent: VecDeque<(String, u64, Instant)>,
    generation: Arc<AtomicU64>,
}

impl Prefetch {
    pub(super) fn reset(&mut self) {
        self.last = None;
        self.recent.clear();
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub(super) fn schedule(&mut self, project: &Project, tick: f64, factory: Option<&PathBuf>) {
        let now = Instant::now();
        if self.last.is_some_and(|last| now - last < INTERVAL) {
            return;
        }
        self.last = Some(now);
        let Some(arrangement) = project.arrangement() else {
            return;
        };
        let tempo = project
            .tick_tempo(project.tempo.unwrap_or(120.0))
            .clamp(10.0, 522.0);
        let ticks_per_second = tempo * f64::from(project.ppq.max(1)) / 60.0;
        let end = tick + LOOKAHEAD_SECONDS * ticks_per_second;
        let mut clips = arrangement
            .clips
            .iter()
            .filter(|c| {
                !c.muted
                    && f64::from(c.position) < end
                    && f64::from(c.position.saturating_add(c.length)) > tick
                    && matches!(c.source, ClipSource::Channel(_))
            })
            .collect::<Vec<_>>();
        clips.sort_unstable_by_key(|clip| clip.position.max(tick as u32));
        self.recent.retain(|(_, _, at)| now - *at < WARM_FOR);
        let mut sent = 0;
        for clip in clips {
            let ClipSource::Channel(ch) = clip.source else {
                continue;
            };
            let Some(channel) = project
                .channel(ch)
                .filter(|c| c.enabled && c.kind == ChannelKind::AudioClip)
            else {
                continue;
            };
            let Some(path) = channel.sample_path.as_ref() else {
                continue;
            };
            let played_ms = (tick - f64::from(clip.position)).max(0.0) * 1000.0 / ticks_per_second;
            let source = (clip.window.map_or(0.0, |w| w.0) + played_ms).max(0.0) as u64;
            // Quantize hints to coalesce overlapping clips. The actual reader's calculations remain exact.
            let source_ms = source / 500 * 500;
            if self
                .recent
                .iter()
                .any(|(prior, offset, _)| prior == path && *offset == source_ms)
            {
                continue;
            }
            if self.tx.is_none() {
                self.tx = start_prefetch(self.generation.clone());
            }
            let Some(tx) = self.tx.as_ref() else { break };
            if !send(
                tx,
                path,
                factory,
                source_ms,
                self.generation.load(Ordering::Relaxed),
            ) {
                break;
            }
            self.remember(path, source_ms, now);
            sent += 1;
            if sent == QUEUE {
                break;
            }
        }
    }

    fn remember(&mut self, path: &str, source_ms: u64, now: Instant) {
        if self.recent.len() >= HISTORY {
            self.recent.pop_front();
        }
        self.recent.push_back((path.to_owned(), source_ms, now));
    }
}

fn start_prefetch(generation: Arc<AtomicU64>) -> Option<SyncSender<Request>> {
    let (tx, rx) = mpsc::sync_channel::<Request>(QUEUE);
    std::thread::Builder::new()
        .name("clip-prefetch".into())
        .spawn(move || {
            let mut scratch = vec![0; OS_READ_BYTES];
            let mut resolver = engine::SampleLibrary::default();
            let mut pressure = false;
            let mut checked = None;
            while let Ok(request) = rx.recv() {
                if request.generation != generation.load(Ordering::Acquire) {
                    continue;
                }
                let now = Instant::now();
                if checked.is_none_or(|at| now - at >= Duration::from_secs(2)) {
                    if let Some(percent) = haze_sampler::stream::memory_load_percent() {
                        pressure = haze_sampler::stream::under_memory_pressure(pressure, percent);
                    }
                    checked = Some(now);
                }
                if pressure {
                    continue;
                }
                resolver.set_factory_dir(request.factory);
                if let Some(file) = resolver.resolve(&request.path) {
                    haze_sampler::stream::prefetch_pcm(&file, request.source_ms, &mut scratch);
                }
            }
        })
        .ok()?;
    Some(tx)
}

fn send(
    tx: &SyncSender<Request>,
    path: &str,
    factory: Option<&PathBuf>,
    source_ms: u64,
    generation: u64,
) -> bool {
    tx.try_send(Request {
        path: path.to_owned(),
        factory: factory.cloned(),
        source_ms,
        generation,
    })
    .is_ok()
}
