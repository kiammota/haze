// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Project loading: an opened project's samples are decoded on worker threads, then its sampler channels get their
//! Haze Sampler instances a few per frame (their played samples are built on build threads), then its plugin
//! channels and mixer effects start a few per frame, while a progress panel shows and the window takes no input.
//! Opening a sampler afterwards never waits for a file.
//!
// spec: ui/project-loading.md

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

use engine::Sample;

/// Time spent starting instances per UI tick, so the window keeps painting the progress.
pub const HOST_BUDGET: std::time::Duration = std::time::Duration::from_millis(12);
/// Bound the decoded source and derived sample data retained while opening one project.
pub const PROJECT_SAMPLE_MEMORY_LIMIT: u64 = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SampleMemoryPlan {
    Preload,
    Stream,
    Skip,
}

struct SampleRequest {
    raw_path: String,
    decode: bool,
    waveform: bool,
}

/// Resolves each raw path only once, even when thousands of channels share a sample.
fn sample_requests(project: &model::Project) -> (usize, Vec<SampleRequest>) {
    let mut rows = 0;
    let mut requests: Vec<SampleRequest> = Vec::new();
    let mut by_path = HashMap::new();
    for ch in project.channels.iter().filter(|ch| ch.kind.is_sampler()) {
        rows += 1;
        let Some(path) = ch.sample_path.as_deref().filter(|path| !path.is_empty()) else {
            continue;
        };
        let flags = ch
            .sound
            .sampler_flags
            .unwrap_or(model::ChannelSound::DEFAULT_FLAGS);
        let waveform = ch.kind == model::ChannelKind::AudioClip;
        let decode = waveform || flags & model::ChannelSound::KEEP_ON_DISK == 0;
        if let Some(&index) = by_path.get(path) {
            let request: &mut SampleRequest = &mut requests[index];
            request.decode |= decode;
            request.waveform |= waveform;
        } else {
            by_path.insert(path, requests.len());
            requests.push(SampleRequest {
                raw_path: path.to_owned(),
                decode,
                waveform,
            });
        }
    }
    (rows, requests)
}

struct SampleJob {
    id: usize,
    path: PathBuf,
    wave_paths: Vec<String>,
    decode: bool,
}

struct ActiveSample {
    path: String,
    name: String,
    stage: &'static str,
    decode: bool,
    wave_paths: Vec<String>,
}

fn plan_sample_memory(cost: u64, streamable: bool, reserved: &mut u64) -> SampleMemoryPlan {
    if cost <= PROJECT_SAMPLE_MEMORY_LIMIT.saturating_sub(*reserved) {
        *reserved += cost;
        SampleMemoryPlan::Preload
    } else if streamable {
        SampleMemoryPlan::Stream
    } else {
        SampleMemoryPlan::Skip
    }
}

enum LoadEvent {
    PlanReady {
        files: usize,
        resolved: usize,
        workers: usize,
        forced_disk: BTreeSet<String>,
        over_budget: BTreeSet<String>,
        resolved_paths: HashMap<String, String>,
        unavailable_waves: Vec<String>,
    },
    PlanFailed(String),
    WorkerFailed {
        jobs: Vec<SampleJob>,
        reason: String,
    },
    WorkersReady(usize),
    WorkerStopped,
    Wave(String, Option<crate::edit::playlist::Wave>),
    WaveFailed {
        id: usize,
        name: String,
        error: String,
    },
    SampleStarted {
        id: usize,
        path: String,
        name: String,
        decode: bool,
        wave_paths: Vec<String>,
    },
    WaveStarted {
        id: usize,
        path: String,
        name: String,
        decode: bool,
        wave_paths: Vec<String>,
    },
    Sample {
        id: usize,
        path: String,
        name: String,
        sample: Option<Arc<Sample>>,
        error: Option<String>,
    },
}

pub struct Loading {
    /// Distinct sample files of the project's sampler channels, and how many are decoded.
    pub files: usize,
    pub decoded: usize,
    /// Sampler channels, and how many have their instance.
    pub rows: usize,
    pub hosted: usize,
    /// Plugin channels and filled mixer slots, and how many have started or failed (`App::loading_tick`).
    pub plugins: usize,
    pub plugins_done: usize,
    /// The samplers are all started: their played samples are being built (`haze_sampler::pending_builds`), and the
    /// most that were waiting at once.
    pub builds: Option<usize>,
    /// What is happening now (file or channel name).
    pub label: String,
    active_samples: BTreeMap<usize, ActiveSample>,
    rx: Receiver<LoadEvent>,
    /// The threads decoding (`workers`).
    pub workers: usize,
    workers_done: usize,
    workers_ready: bool,
    /// Decodes kept alive until the instances took them (`engine::sample::load_shared` hands out live ones).
    held: Vec<Arc<Sample>>,
    queue: Arc<Mutex<Vec<SampleJob>>>,
    /// Samples forced to the sampler's disk streaming path to remain inside the project memory budget.
    forced_disk: BTreeSet<String>,
    /// Non-streamable samples that could not fit in the project memory budget.
    over_budget: BTreeSet<String>,
    failed_samples: BTreeSet<String>,
    /// Project sample paths resolved by the planning worker, so hosting does no filesystem search on the UI thread.
    resolved_paths: HashMap<String, String>,
    sample_errors: Vec<(String, String)>,
    wave_errors: Vec<(String, String)>,
    budget_warning_shown: bool,
    planning_error: Option<String>,
    worker_error: Option<String>,
    wave_paths: Vec<String>,
    ready_waves: Vec<(String, Option<crate::edit::playlist::Wave>)>,
    planned: bool,
    /// The loading window prevents edits while rows are being hosted.
    sampler_cursor: usize,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
}

impl Loading {
    /// Starts decoding the sample files of `project`'s sampler channels on worker threads.
    pub fn start(st: &crate::settings_file::SettingsStore, project: &model::Project) -> Loading {
        let (rows, sample_paths) = sample_requests(project);
        let wave_paths: BTreeSet<String> = sample_paths
            .iter()
            .filter(|request| request.waveform)
            .map(|request| request.raw_path.clone())
            .collect();
        let queue = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = channel();
        let worker_limit = workers(st, sample_paths.len());
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (worker_queue, worker_tx, worker_cancelled, worker_settings) =
            (queue.clone(), tx.clone(), cancelled.clone(), st.clone());
        let failed_tx = worker_tx.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("project-sample-plan".into())
            .spawn(move || {
                let mut plan_published = false;
                let mut workers_started = 0;
                let mut workers_ready_sent = false;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut files = BTreeSet::new();
                    let mut decode_required = BTreeSet::new();
                    let mut resolved_paths = HashMap::new();
                    let mut wave_paths_by_file = HashMap::<String, Vec<String>>::new();
                    let mut unavailable_waves = Vec::new();
                    for request in sample_paths {
                        if worker_cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                            return;
                        }
                        let path =
                            crate::plugins::resolve_sample(&worker_settings, &request.raw_path);
                        if path.is_empty() {
                            if request.waveform {
                                unavailable_waves.push(request.raw_path);
                            }
                            continue;
                        }
                        if request.decode {
                            decode_required.insert(path.clone());
                        }
                        if request.waveform {
                            wave_paths_by_file
                                .entry(path.clone())
                                .or_default()
                                .push(request.raw_path.clone());
                        }
                        files.insert(path.clone());
                        resolved_paths.insert(request.raw_path, path);
                    }
                    let mut reserved = 0u64;
                    let mut forced_disk = BTreeSet::new();
                    let mut over_budget = BTreeSet::new();
                    let mut queue_paths = Vec::new();
                    for (id, path) in files.iter().enumerate() {
                        if worker_cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                            return;
                        }
                        let file = PathBuf::from(path);
                        let layout = haze_sampler::stream::Layout::of(&file);
                        if !decode_required.contains(path) && layout.is_some() {
                            let wave_paths =
                                wave_paths_by_file.get(path).cloned().unwrap_or_default();
                            if !wave_paths.is_empty() {
                                queue_paths.push(SampleJob {
                                    id,
                                    path: file,
                                    wave_paths,
                                    decode: false,
                                });
                            }
                            continue;
                        }
                        let metadata = std::fs::metadata(&file).ok();
                        let encoded_bytes = metadata.as_ref().map_or(0, |m| m.len());
                        let decoded_bytes = engine::sample::length_from_header(&file)
                            .and_then(|(frames, _)| frames.checked_mul(8))
                            .unwrap_or_else(|| encoded_bytes.saturating_mul(32));
                        let waveform_bytes = decoded_bytes / 32;
                        let cost = decoded_bytes
                            .saturating_mul(2)
                            .saturating_add(encoded_bytes)
                            .saturating_add(waveform_bytes);
                        match plan_sample_memory(cost, layout.is_some(), &mut reserved) {
                            SampleMemoryPlan::Preload => queue_paths.push(SampleJob {
                                id,
                                path: file,
                                wave_paths: wave_paths_by_file
                                    .get(path)
                                    .cloned()
                                    .unwrap_or_default(),
                                decode: true,
                            }),
                            SampleMemoryPlan::Stream => {
                                forced_disk.insert(path.clone());
                                let wave_paths =
                                    wave_paths_by_file.get(path).cloned().unwrap_or_default();
                                if !wave_paths.is_empty() {
                                    queue_paths.push(SampleJob {
                                        id,
                                        path: file,
                                        wave_paths,
                                        decode: false,
                                    });
                                }
                            }
                            SampleMemoryPlan::Skip => {
                                over_budget.insert(path.clone());
                                let wave_paths =
                                    wave_paths_by_file.get(path).cloned().unwrap_or_default();
                                if !wave_paths.is_empty() {
                                    queue_paths.push(SampleJob {
                                        id,
                                        path: file,
                                        wave_paths,
                                        decode: false,
                                    });
                                }
                            }
                        }
                    }
                    let resolved = files.len().saturating_sub(queue_paths.len());
                    let worker_count = worker_limit.min(queue_paths.len());
                    if worker_cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                        return;
                    }
                    *worker_queue.lock().unwrap_or_else(|_| {
                        panic!("sample queue lock was poisoned during planning")
                    }) = queue_paths.into_iter().rev().collect();
                    if worker_tx
                        .send(LoadEvent::PlanReady {
                            files: files.len(),
                            resolved,
                            workers: worker_count,
                            forced_disk,
                            over_budget,
                            resolved_paths,
                            unavailable_waves,
                        })
                        .is_err()
                    {
                        return;
                    }
                    plan_published = true;
                    clap::wake();
                    for _ in 0..worker_count {
                        let (queue, tx, cancelled) = (
                            worker_queue.clone(),
                            worker_tx.clone(),
                            worker_cancelled.clone(),
                        );
                        match std::thread::Builder::new()
                            .name("project-sample".into())
                            .spawn(move || {
                                run_sample_worker(queue, tx, cancelled, process_sample_job);
                            }) {
                            Ok(_) => workers_started += 1,
                            Err(error) => {
                                let jobs = take_queued_jobs(&worker_queue);
                                let _ = worker_tx.send(LoadEvent::WorkerFailed {
                                    jobs,
                                    reason: format!("sample worker could not start: {error}"),
                                });
                                clap::wake();
                                break;
                            }
                        }
                    }
                    let _ = worker_tx.send(LoadEvent::WorkersReady(workers_started));
                    workers_ready_sent = true;
                    clap::wake();
                }));
                if let Err(payload) = result {
                    let reason = format!(
                        "sample planning panicked: {}",
                        panic_reason(payload.as_ref())
                    );
                    if plan_published {
                        let jobs = take_queued_jobs(&worker_queue);
                        let _ = failed_tx.send(LoadEvent::WorkerFailed {
                            jobs,
                            reason: reason.clone(),
                        });
                        if !workers_ready_sent {
                            let _ = failed_tx.send(LoadEvent::WorkersReady(workers_started));
                        }
                    } else {
                        let _ = failed_tx.send(LoadEvent::PlanFailed(reason));
                    }
                    clap::wake();
                }
            })
        {
            let _ = tx.send(LoadEvent::PlanFailed(error.to_string()));
            clap::wake();
        }
        let plugins = project
            .channels
            .iter()
            .filter(|c| c.kind == model::ChannelKind::Plugin)
            .count()
            + project
                .mixer
                .iter()
                .map(|m| m.slots.iter().flatten().count())
                .sum::<usize>();
        haze_sampler::set_deferred_builds(true);
        Loading {
            files: 0,
            decoded: 0,
            rows,
            hosted: 0,
            plugins,
            plugins_done: 0,
            builds: None,
            label: String::new(),
            active_samples: BTreeMap::new(),
            rx,
            workers: 0,
            workers_done: 0,
            workers_ready: false,
            held: Vec::new(),
            queue,
            forced_disk: BTreeSet::new(),
            over_budget: BTreeSet::new(),
            failed_samples: BTreeSet::new(),
            resolved_paths: HashMap::new(),
            sample_errors: Vec::new(),
            wave_errors: Vec::new(),
            budget_warning_shown: false,
            planning_error: None,
            worker_error: None,
            wave_paths: wave_paths.into_iter().collect(),
            ready_waves: Vec::new(),
            planned: false,
            sampler_cursor: 0,
            cancelled,
        }
    }

    /// The played samples still being built, once every instance has started: true when there are none left.
    pub fn builds_done(&mut self) -> bool {
        let left = haze_sampler::pending_builds();
        let most = self.builds.unwrap_or(0).max(left);
        self.builds = Some(most);
        left == 0
    }

    fn builds_left(&self) -> usize {
        self.builds.map_or(0, |_| haze_sampler::pending_builds())
    }

    /// Takes finished decodes; true when every file completed or its worker failure was reported.
    pub fn decode_done(&mut self) -> bool {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                LoadEvent::PlanReady {
                    files,
                    resolved,
                    workers,
                    forced_disk,
                    over_budget,
                    resolved_paths,
                    unavailable_waves,
                } => {
                    self.files = files;
                    self.decoded = resolved;
                    self.workers = workers;
                    self.forced_disk = forced_disk;
                    self.over_budget = over_budget;
                    self.resolved_paths = resolved_paths;
                    self.ready_waves
                        .extend(unavailable_waves.into_iter().map(|path| (path, None)));
                    self.wave_paths.clear();
                    self.planned = true;
                }
                LoadEvent::WorkersReady(workers) => {
                    self.workers = workers;
                    self.workers_ready = true;
                }
                LoadEvent::WorkerStopped => {
                    self.workers_done += 1;
                }
                LoadEvent::PlanFailed(reason) => {
                    self.files = 0;
                    self.decoded = 0;
                    self.planning_error = Some(reason);
                    self.ready_waves
                        .extend(self.wave_paths.drain(..).map(|path| (path, None)));
                    self.planned = true;
                }
                LoadEvent::WorkerFailed { jobs, reason } => {
                    if jobs.is_empty() {
                        self.sample_errors
                            .push(("<sample worker>".into(), reason.clone()));
                    }
                    self.record_worker_failure(jobs, &reason);
                    self.worker_error = Some(reason);
                }
                LoadEvent::Wave(path, wave) => {
                    self.ready_waves.push((path, wave));
                }
                LoadEvent::SampleStarted {
                    id,
                    path,
                    name,
                    decode,
                    wave_paths,
                } => {
                    self.label = name.clone();
                    self.active_samples.insert(
                        id,
                        ActiveSample {
                            path,
                            name,
                            stage: if decode { "decoding" } else { "waveform" },
                            decode,
                            wave_paths,
                        },
                    );
                }
                LoadEvent::WaveStarted {
                    id,
                    path,
                    name,
                    decode,
                    wave_paths,
                } => {
                    self.label = format!("waveform: {name}");
                    self.active_samples
                        .entry(id)
                        .and_modify(|sample| sample.stage = "waveform")
                        .or_insert(ActiveSample {
                            path,
                            name,
                            stage: "waveform",
                            decode,
                            wave_paths,
                        });
                }
                LoadEvent::Sample {
                    id,
                    path,
                    name,
                    sample,
                    error,
                } => {
                    self.decoded += 1;
                    let _ = self.active_samples.remove(&id);
                    self.label = name.clone();
                    self.held.extend(sample);
                    if let Some(error) = error {
                        self.failed_samples.insert(path);
                        self.sample_errors
                            .push((name, format!("task #{}: {error}", id + 1)));
                    }
                }
                LoadEvent::WaveFailed { id, name, error } => {
                    self.wave_errors
                        .push((name, format!("task #{}: {error}", id + 1)));
                }
            }
        }
        if self.workers_ready && self.workers_done >= self.workers && self.decoded < self.files {
            let reason = "all sample workers exited before reporting every task".to_owned();
            let mut jobs = take_queued_jobs(&self.queue);
            jobs.extend(std::mem::take(&mut self.active_samples).into_iter().map(
                |(id, sample)| SampleJob {
                    id,
                    path: PathBuf::from(sample.path),
                    wave_paths: sample.wave_paths,
                    decode: sample.decode,
                },
            ));
            self.record_worker_failure(jobs, &reason);
            if self.decoded < self.files {
                let missing = self.files - self.decoded;
                self.sample_errors
                    .extend((0..missing).map(|_| ("<unknown sample>".into(), reason.clone())));
                self.decoded = self.files;
                self.planning_error = Some(reason.clone());
            }
            self.worker_error = Some(reason);
        }
        self.planned && self.decoded >= self.files
    }

    fn record_worker_failure(&mut self, jobs: Vec<SampleJob>, reason: &str) {
        for job in jobs {
            let _ = self.active_samples.remove(&job.id);
            let path = job.path.to_string_lossy().into_owned();
            let name = job
                .path
                .file_name()
                .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
            if job.decode {
                self.failed_samples.insert(path);
                self.sample_errors.push((
                    name.clone(),
                    format!("worker failed for task #{}: {reason}", job.id + 1),
                ));
            } else if !job.wave_paths.is_empty() {
                self.wave_errors.push((
                    name.clone(),
                    format!("waveform worker failed for task #{}: {reason}", job.id + 1),
                ));
            }
            self.ready_waves
                .extend(job.wave_paths.into_iter().map(|path| (path, None)));
            self.decoded += 1;
        }
    }

    fn take_waves(&mut self) -> Vec<(String, Option<crate::edit::playlist::Wave>)> {
        std::mem::take(&mut self.ready_waves)
    }

    /// Progress 0..=1 over decoding, starting instances, starting plugins and building the played samples.
    pub fn progress(&self) -> f32 {
        let built = self
            .builds
            .map_or(0, |most| most.saturating_sub(self.builds_left()));
        let total = self.files + self.rows + self.plugins + self.builds.unwrap_or(0);
        if total == 0 {
            return 1.0;
        }
        (self.decoded + self.hosted + self.plugins_done.min(self.plugins) + built) as f32
            / total as f32
    }

    /// The panel's text: the step and the item it is on.
    pub fn status(&self) -> String {
        if !self.planned {
            "Checking project samples".into()
        } else if self.decoded < self.files {
            let active: Vec<_> = self
                .active_samples
                .iter()
                .take(2)
                .map(|(id, sample)| format!("#{} {}: {}", id + 1, sample.stage, sample.name))
                .collect();
            let more = self.active_samples.len().saturating_sub(active.len());
            let current = match (active.is_empty(), more) {
                (true, _) => "waiting for workers".to_owned(),
                (false, 0) => active.join(", "),
                (false, more) => format!("{}, +{more} active", active.join(", ")),
            };
            let queued = self
                .queue
                .lock()
                .map_or_else(|_| "?".into(), |queue| queue.len().to_string());
            let live = self.workers.saturating_sub(self.workers_done);
            let failure = self
                .worker_error
                .as_deref()
                .map_or_else(String::new, |error| format!("; {error}"));
            let detail = format!(
                "{current}; {queued} queued, {live}/{} workers{failure}",
                self.workers
            );
            format!(
                "Loading samples  {} / {} - {detail}",
                self.decoded, self.files
            )
        } else if self.hosted < self.rows {
            if self.label.is_empty() {
                format!("Starting samplers  {} / {}", self.hosted, self.rows)
            } else {
                format!(
                    "Starting samplers  {} / {} - {}",
                    self.hosted, self.rows, self.label
                )
            }
        } else if self.builds.is_none() {
            format!("Starting plugins  {}", self.plugins_done)
        } else {
            format!("Preparing samples  {} left", self.builds_left())
        }
    }
}

fn take_queued_jobs(queue: &Mutex<Vec<SampleJob>>) -> Vec<SampleJob> {
    match queue.lock() {
        Ok(mut jobs) => jobs.drain(..).collect(),
        Err(poisoned) => poisoned.into_inner().drain(..).collect(),
    }
}

fn run_sample_worker(
    queue: Arc<Mutex<Vec<SampleJob>>>,
    tx: std::sync::mpsc::Sender<LoadEvent>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    mut process: impl FnMut(&SampleJob, &std::sync::mpsc::Sender<LoadEvent>) -> bool,
) {
    let mut current = None;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        loop {
            if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let job = queue
                .lock()
                .unwrap_or_else(|_| panic!("sample queue lock was poisoned"))
                .pop();
            let Some(job) = job else { break };
            current = Some(job);
            if !process(current.as_ref().expect("current sample job"), &tx) {
                drop(current.take());
                break;
            }
            drop(current.take());
            clap::wake();
        }
    }));
    let error = result
        .err()
        .map(|payload| format!("sample worker panicked: {}", panic_reason(payload.as_ref())));
    if let Some(reason) = &error {
        let mut jobs: Vec<_> = current.into_iter().collect();
        jobs.extend(take_queued_jobs(&queue));
        let _ = tx.send(LoadEvent::WorkerFailed {
            jobs,
            reason: reason.clone(),
        });
    }
    let _ = tx.send(LoadEvent::WorkerStopped);
    clap::wake();
}

fn process_sample_job(job: &SampleJob, tx: &std::sync::mpsc::Sender<LoadEvent>) -> bool {
    let name = job
        .path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let sample_path = job.path.to_string_lossy().into_owned();
    let started = if job.decode {
        LoadEvent::SampleStarted {
            id: job.id,
            path: sample_path.clone(),
            name: name.clone(),
            decode: job.decode,
            wave_paths: job.wave_paths.clone(),
        }
    } else {
        LoadEvent::WaveStarted {
            id: job.id,
            path: sample_path.clone(),
            name: name.clone(),
            decode: job.decode,
            wave_paths: job.wave_paths.clone(),
        }
    };
    if tx.send(started).is_err() {
        return false;
    }
    clap::wake();
    let result = worker_result(|| {
        if job.decode {
            let sample = engine::sample::load_shared(&job.path).map_err(|e| e.to_string())?;
            let wave = if job.wave_paths.is_empty() {
                None
            } else {
                tx.send(LoadEvent::WaveStarted {
                    id: job.id,
                    path: sample_path.clone(),
                    name: name.clone(),
                    decode: job.decode,
                    wave_paths: job.wave_paths.clone(),
                })
                .map_err(|e| e.to_string())?;
                clap::wake();
                Some(crate::edit::playlist::Wave::from_sample(&sample))
            };
            Ok((Some(sample), wave))
        } else {
            let peaks = engine::sample::peaks(&job.path).map_err(|e| e.to_string())?;
            let wave =
                crate::edit::playlist::Wave::new(peaks.rate, peaks.frames, peaks.per, peaks.values);
            Ok((None, Some(wave)))
        }
    });
    let (sample, wave, error) = match result {
        Ok((sample, wave)) => (sample, wave, None),
        Err(error) if job.decode => (None, None, Some(error)),
        Err(error) => {
            let _ = tx.send(LoadEvent::WaveFailed {
                id: job.id,
                name: name.clone(),
                error,
            });
            (None, None, None)
        }
    };
    for raw_path in &job.wave_paths {
        if tx
            .send(LoadEvent::Wave(raw_path.clone(), wave.clone()))
            .is_err()
        {
            return false;
        }
    }
    tx.send(LoadEvent::Sample {
        id: job.id,
        path: sample_path,
        name,
        sample,
        error,
    })
    .is_ok()
}

fn worker_result<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|payload| {
        Err(format!(
            "sample worker panicked: {}",
            panic_reason(payload.as_ref())
        ))
    })
}

fn panic_reason(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|message| (*message).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

/// Threads to decode `files` files on: General ▸ Advanced ▸ Threaded project sample loading on by default, up to 4 (as
/// many as the machine runs at once); off, one, a file at a time. Either way off the UI thread, behind the progress panel.
/// Spec: ui/settings-choices.md "Advanced: Fast sample preview, Auto keep long audio on disk, Threaded project sample
/// loading (2026-10-16)".
pub fn workers(st: &crate::settings_file::SettingsStore, files: usize) -> usize {
    let most = if st.check(&crate::prefs::THREADED_SAMPLE_LOADING) {
        std::thread::available_parallelism()
            .map_or(2, |n| n.get())
            .clamp(1, 4)
    } else {
        1
    };
    most.min(files)
}

impl Drop for Loading {
    /// A project opened or closed meanwhile: the workers stop after their current file. Samplers started from now on
    /// build their played sample as they start.
    fn drop(&mut self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut q) = self.queue.lock() {
            q.clear();
        }
        haze_sampler::set_deferred_builds(false);
    }
}

/// Project loading on each tick (spec: ui/project-loading.md): samples decode on worker threads first, then the sampler
/// instances, the plugin channels and the mixer effects start a few per tick (`HOST_BUDGET`) so the progress panel keeps
/// moving. Without a loading project, new sampler rows are hosted at once (`None`). `Some(true)`: the project has just
/// finished loading; `Some(false)`: it is still loading.
pub fn tick(ses: &mut crate::session::Session, scanning: bool) -> Option<bool> {
    let Some((decoded, waves, sample_errors, wave_errors)) = ses.loading.as_mut().map(|l| {
        let decoded = l.decode_done();
        let errors = if decoded {
            std::mem::take(&mut l.sample_errors)
        } else {
            Vec::new()
        };
        let wave_errors = if decoded {
            std::mem::take(&mut l.wave_errors)
        } else {
            Vec::new()
        };
        (decoded, l.take_waves(), errors, wave_errors)
    }) else {
        sync_samplers(ses, None);
        return None;
    };
    if let Some((name, error)) = sample_errors.first() {
        let more = sample_errors.len().saturating_sub(1);
        let additional = if more == 0 {
            String::new()
        } else {
            format!(" (and {more} more failed)")
        };
        ses.touched.views.push(crate::session::View::Message(format!(
            "Could not decode project sample {name}{additional}: {error}. Affected clips may be silent."
        )));
    }
    if let Some((name, error)) = wave_errors.first() {
        let more = wave_errors.len().saturating_sub(1);
        let additional = if more == 0 {
            String::new()
        } else {
            format!(" (and {more} more failed)")
        };
        ses.touched.views.push(crate::session::View::Message(format!(
            "Could not prepare the waveform for project sample {name}{additional}: {error}. Audio playback may still work."
        )));
    }
    for (path, wave) in waves {
        ses.samples
            .waves
            .borrow_mut()
            .insert(path, wave.map(std::rc::Rc::new));
    }
    let deadline = std::time::Instant::now() + HOST_BUDGET;
    // Then the plugin channels and mixer effects, under the same budget, then the samplers' played samples.
    if decoded
        && sync_samplers(ses, Some(deadline))
        && host_plugins(ses, deadline, scanning)
        && ses.loading.as_mut().is_some_and(|l| l.builds_done())
    {
        ses.loading = None;
        ses.samples.wait = false;
        ses.dirty = false;
        let _ = ses.project.take_written();
        ses.sync_live();
        return Some(true);
    }
    Some(false)
}

/// Every sampler channel is played and edited by Haze Sampler (owner, 2026-10-10; spec: plugins/lemon-sampler.md §7):
/// a channel without an instance gets one, started from the channel's sample and envelopes. Without Haze Sampler
/// (plugin not found) sampler channels keep the engine's own sample playback.
/// With a `deadline` it stops after the instance that passes it; returns whether every sampler row is done.
pub fn sync_samplers(
    ses: &mut crate::session::Session,
    deadline: Option<std::time::Instant>,
) -> bool {
    let Some(index) = ses.plugins.index_of(crate::plugins::HAZE_SAMPLER) else {
        return true;
    };
    // These lists grow with the project. Membership checks in the channel loop must stay constant-time.
    let hosted: HashSet<_> = ses.hosted_rows.iter().copied().collect();
    let failed: HashSet<_> = ses.plugins.sampler_failed.iter().copied().collect();
    let mut added = false;
    let mut done = true;
    let start = ses
        .loading
        .as_ref()
        .map_or(0, |loading| loading.sampler_cursor)
        .min(ses.project.channels.len());
    let mut cursor = start;
    let mut attempted = false;
    for row in start..ses.project.channels.len() {
        let ch = &ses.project.channels[row];
        if !ch.kind.is_sampler() || hosted.contains(&row) || failed.contains(&row) {
            cursor = row + 1;
            continue;
        }
        // Starting one pending row guarantees progress even if an earlier stage
        // consumed this tick's entire time budget.
        if attempted && deadline.is_some_and(|d| std::time::Instant::now() >= d) {
            done = false;
            break;
        }
        attempted = true;
        cursor = row + 1;
        let planning_error = ses.loading.as_ref().and_then(|l| l.planning_error.clone());
        if let Some(error) = planning_error {
            ses.plugins.sampler_failed.push(row);
            if let Some(l) = &mut ses.loading {
                l.hosted += 1;
                l.label = ch.name.clone().unwrap_or_default();
                if !l.budget_warning_shown {
                    l.budget_warning_shown = true;
                    ses.touched.views.push(crate::session::View::Message(format!(
                        "Could not prepare project samples: {error}. Sampler samples were skipped so Haze can continue \
                         safely."
                    )));
                }
            }
            continue;
        }
        let raw_path = ch.sample_path.as_deref().unwrap_or("");
        let path = ses
            .loading
            .as_ref()
            .and_then(|l| l.resolved_paths.get(raw_path).cloned())
            .unwrap_or_else(|| crate::plugins::resolve_sample(&ses.settings, raw_path));
        let (force_disk, over_budget) = ses.loading.as_ref().map_or((false, false), |l| {
            (l.forced_disk.contains(&path), l.over_budget.contains(&path))
        });
        if let Some(l) = &mut ses.loading {
            l.hosted += 1;
            l.label = ch.name.clone().unwrap_or_default();
        }
        if over_budget {
            ses.plugins.sampler_failed.push(row);
            if let Some(l) = &mut ses.loading
                && !l.budget_warning_shown
            {
                l.budget_warning_shown = true;
                let name = std::path::Path::new(&path)
                    .file_name()
                    .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
                let reason = format!(
                    "project samples exceeded the {} MiB memory limit and this format cannot stream from disk. \
                         Replace it with a streamable WAV or AIFF sample.",
                    PROJECT_SAMPLE_MEMORY_LIMIT >> 20
                );
                ses.touched
                    .views
                    .push(crate::session::View::Message(format!(
                        "Could not load {name}: {reason}."
                    )));
            }
            continue;
        }
        if ses
            .loading
            .as_ref()
            .is_some_and(|l| l.failed_samples.contains(&path))
        {
            ses.plugins.sampler_failed.push(row);
            continue;
        }
        let st = crate::plugins::sampler_state_with_resolved_path_and_tempo(
            &ses.settings,
            ch,
            force_disk,
            Some(&path),
            ses.tempo(),
        );
        match ses.plugins.create_with(row, index, Some(&st)) {
            Ok(_) => {
                ses.plugins.remember_sampler(row, ch);
                ses.hosted_rows.push(row);
                added = true;
                // A channel just added (ADD ▸ Haze Sampler): its window is about to open (spec:
                // ui/settings-choices.md "Miscellaneous: naming, detached plugins and startup").
                if ses.pending_open == Some(row) {
                    ses.plugins.added(&ses.settings, row);
                }
            }
            Err(e) => {
                ses.plugins.sampler_failed.push(row);
                ses.touched
                    .views
                    .push(crate::session::View::Message(format!("Haze Sampler: {e}")));
            }
        }
    }
    if let Some(loading) = &mut ses.loading {
        loading.sampler_cursor = cursor;
    }
    if added {
        ses.dirty = true;
        // A new instance starts without its reversed copy: an opened project's reversed clips need it before they
        // play (spec: ui/audio-clip-pitch-reverse.md "How it plays").
        if ses
            .project
            .arrangements
            .iter()
            .flat_map(|arrangement| &arrangement.clips)
            .any(|clip| clip.reversed())
        {
            crate::clip_reverse::sync(ses);
        }
    }
    if (added && ses.loading.is_none()) || (done && ses.loading.is_some()) {
        ses.transport.set_instruments(ses.plugins.instruments());
    }
    done
}

/// Starts the opened project's plugin channels and mixer effects until `deadline` (`project_plugins::sync_wrapped`
/// and the other hosts stop after the instance that passes it): true when none is left to start. `scanning`: a plugin
/// scan is running (`project_plugins::host_native`).
fn host_plugins(
    ses: &mut crate::session::Session,
    deadline: std::time::Instant,
    scanning: bool,
) -> bool {
    ses.plugins.host_deadline = Some(deadline);
    ses.plugins.host_more = false;
    ses.plugins.host_attempted = false;
    crate::project_plugins::sync_effects(ses);
    crate::project_plugins::sync_wrapped(ses);
    crate::osc3::sync_osc3(ses);
    crate::citrus::sync_citrus(ses);
    crate::smith::sync_smith(ses);
    crate::slicer::sync_slicer(ses);
    crate::drums::sync_drums(ses);
    crate::soundfont::sync_soundfont(ses);
    if crate::native::enabled() {
        crate::project_plugins::host_native(ses, scanning);
    }
    ses.plugins.host_deadline = None;
    let samplers = ses
        .hosted_rows
        .iter()
        .filter(|&&r| {
            ses.project
                .channels
                .get(r)
                .is_some_and(|c| c.kind.is_sampler())
        })
        .count();
    let done = (ses.plugins.hosted.len()
        + ses.plugins.wrap_failed.len()
        + ses.plugins.fx_failed.len()
        + ses.plugins.native_failed.len())
    .saturating_sub(samplers);
    let more = ses.plugins.host_more;
    if let Some(l) = &mut ses.loading {
        l.label.clear();
        l.plugins_done = done;
        // Plugins no host plays (FL's own effects without a recreation) are not waited for.
        if !more {
            l.plugins = done;
        }
    }
    !more
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[cfg(feature = "stock-parametric-eq-2")]
    #[test]
    fn plugin_loading_makes_progress_when_tick_budget_is_already_expired() {
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::test_project();
        project.mixer[0].slots[0] = Some(crate::plugins::new_slot(crate::plugins::HAZE_EQ));
        let mut ses =
            crate::session::Session::new(project, crate::transport::Transport::new(None), settings);
        ses.plugins = crate::plugins::Plugins::builtins();
        crate::project_plugins::NATIVE_FIRST.with(|v| v.set(Some(false)));
        let expired = std::time::Instant::now() - std::time::Duration::from_secs(1);
        for _ in 0..3 {
            host_plugins(&mut ses, expired, false);
        }
        assert!(
            ses.plugins
                .hosted
                .contains_key(&crate::plugins::fx_key(0, 0)),
            "a pending plugin must start"
        );
        crate::project_plugins::NATIVE_FIRST.with(|v| v.set(None));
    }

    #[test]
    fn hz_restores_sample_audio_before_first_play_without_an_editor() {
        let dir = std::env::temp_dir().join(format!("haze-hz-sample-state-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("ramp.wav");
        let hz = dir.join("project.hz");
        let samples: Vec<f32> = (0..96000)
            .flat_map(|i| {
                let t = i as f64 / 48000.0;
                let x = ((std::f64::consts::TAU * 220.0 * t).sin() * (0.05 + 0.15 * t)) as f32;
                [x, x]
            })
            .collect();
        engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &samples)
            .unwrap();
        let settings = crate::settings_file::SettingsStore::memory();
        let mut p = crate::projects::preview_project(&settings, wav.to_str().unwrap());
        p.patterns[0].notes[0].length = 384;
        p.channels[0].pitch_cents = 1200;
        p.channels[0].sound.set_stretch_multiplier(2.0);
        p.channels[0].sound.fx.flags |= model::SampleFx::REVERSE;
        let mut ses =
            crate::session::Session::new(p, crate::transport::Transport::new(None), settings);
        ses.plugins = crate::plugins::Plugins::builtins();
        // The test renders at 48 kHz regardless of the host's audio device rate.
        ses.plugins.set_rate(48_000);
        crate::project_io::save(&mut ses, &hz).0.unwrap();
        crate::project_io::open_headless(&mut ses, &hz).unwrap();
        let start = std::time::Instant::now();
        while tick(&mut ses, false) != Some(true) {
            assert!(start.elapsed() < std::time::Duration::from_secs(10));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(ses.project.channels[0].pitch_cents, 1200);
        assert!((ses.project.channels[0].sound.stretch_multiplier() - 2.0).abs() < 0.001);
        assert_ne!(
            ses.project.channels[0].sound.fx.flags & model::SampleFx::REVERSE,
            0
        );
        let instruments = ses.plugins.instruments();
        assert!(instruments.iter().any(|(row, _)| *row == 0));
        let mut e = engine::Engine::with_instruments(
            &ses.project,
            &mut engine::sample::SampleLibrary::new(None),
            48000,
            engine::PlayMode::Pattern(1),
            &instruments,
        );
        let mut out = Vec::new();
        for _ in 0..20 {
            let (tick, ..) = e.next_tick().expect("playing");
            out.extend_from_slice(tick);
        }
        let rms = |a: &[f32]| {
            (a.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / a.len() as f64).sqrt()
        };
        let level = rms(&out[1000..9000]);
        assert!(
            level > 0.08,
            "restored reversed sample should sound immediately: {level}"
        );
        let crossings = out[1000..9000]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| s[0])
            .collect::<Vec<_>>()
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count();
        assert!(
            (17..=20).contains(&crossings),
            "220 Hz with 2x stretch and octave pitch: {crossings}"
        );
        ses.project.project_mut_for_test().channels[0]
            .sound
            .fx
            .flags &= !model::SampleFx::REVERSE;
        ses.dirty = true;
        crate::edit::rack::sync_playback(&mut ses);
        let mut changed = false;
        let mut levels = Vec::new();
        for _ in 0..60 {
            let Some((tick, ..)) = e.next_tick() else {
                break;
            };
            levels.push(rms(tick));
            if tick.len() > 100 && (0.015..0.055).contains(&rms(tick)) {
                changed = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(
            changed,
            "the running voice must reflect the edited sample without restarting playback: {levels:?}"
        );
        let state = ses.plugins.state(0).expect("sampler state");
        let mut restored = ses.project.channels[0].clone();
        restored.sound.fx.flags |= model::SampleFx::REVERSE;
        crate::plugins::store_sampler(&ses.settings, &mut restored, &state);
        assert_eq!(
            restored.sound.fx.flags & model::SampleFx::REVERSE,
            0,
            "model edits reach the hosted sampler"
        );
        drop(e);
        drop(instruments);
        ses.project.project_mut_for_test().channels[0]
            .sound
            .fx
            .flags |= model::SampleFx::REVERSE;
        ses.dirty = true;
        crate::edit::rack::sync_playback(&mut ses);
        ses.plugins.set_offline(true);
        // The last block can still be inside the protected post-processing window after the engine is dropped.
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(100);
        let state = loop {
            if let Some(state) = ses.plugins.state(0) {
                break state;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "sampler state remained busy after playback stopped"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        let mut check = ses.project.channels[0].clone();
        check.sound.fx.flags &= !model::SampleFx::REVERSE;
        crate::plugins::store_sampler(&ses.settings, &mut check, &state);
        assert_ne!(
            check.sound.fx.flags & model::SampleFx::REVERSE,
            0,
            "pending edits must be applied before export"
        );
        let instruments = ses.plugins.instruments();
        let mut export = engine::Engine::with_instruments(
            &ses.project,
            &mut engine::sample::SampleLibrary::new(None),
            48000,
            engine::PlayMode::Pattern(1),
            &instruments,
        );
        let rendered = export.render_all(480);
        let export_level = rms(&rendered[1000..9000]);
        assert!(
            (export_level - level).abs() < 0.005,
            "export must use the restored sample settings: {export_level} vs {level}"
        );
        drop(export);
        drop(instruments);
        ses.plugins.set_offline(false);
        ses.project.project_mut_for_test().channels[0]
            .sound
            .fx
            .flags &= !model::SampleFx::REVERSE;
        ses.dirty = true;
        crate::edit::rack::sync_playback(&mut ses);
        // Saving immediately after an edit must include it, even before another audio block.
        crate::project_io::save(&mut ses, &hz).0.unwrap();
        crate::project_io::open_headless(&mut ses, &hz).unwrap();
        let start = std::time::Instant::now();
        while tick(&mut ses, false) != Some(true) {
            assert!(start.elapsed() < std::time::Duration::from_secs(10));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(
            ses.project.channels[0].sound.fx.flags & model::SampleFx::REVERSE,
            0
        );
        let instruments = ses.plugins.instruments();
        let mut reopened = engine::Engine::with_instruments(
            &ses.project,
            &mut engine::sample::SampleLibrary::new(None),
            48000,
            engine::PlayMode::Pattern(1),
            &instruments,
        );
        let rendered = reopened.render_all(480);
        assert!(
            rms(&rendered[1000..9000]) < 0.055,
            "the saved edit must play after reopening"
        );
        drop(reopened);
        drop(instruments);
        drop(ses);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saved_stretch_settings_reach_the_first_render_after_open() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../target")
            .join(format!("sampler-stretch-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("tone.wav");
        let project_path = dir.join("project.hz");
        let samples: Vec<f32> = (0..96_000)
            .flat_map(|i| {
                let x = (std::f64::consts::TAU * 220.0 * i as f64 / 48_000.0).sin() as f32 * 0.4;
                [x, x]
            })
            .collect();
        engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48_000, &samples)
            .unwrap();

        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::preview_project(&settings, wav.to_str().unwrap());
        project.tempo = Some(90.0);
        project.channels[0].pitch_cents = 700;
        let sound = &mut project.channels[0].sound;
        sound.set_stretch_time(4.0);
        sound.stretch[1] = 500i32 as u32;
        sound.stretch[2] = (2.0f64.log2() * 10_000.0).round() as i32 as u32;
        sound.stretch[3] = model::stretch_mode::E3_GENERIC as u32;
        sound.sampler_flags = Some(model::ChannelSound::DEFAULT_FLAGS);

        let mut ses =
            crate::session::Session::new(project, crate::transport::Transport::new(None), settings);
        ses.plugins = crate::plugins::Plugins::builtins();
        // Match the renderer's rate rather than the machine's device rate.
        ses.plugins.set_rate(48_000);
        crate::project_io::save(&mut ses, &project_path).0.unwrap();
        crate::project_io::open_headless(&mut ses, &project_path).unwrap();
        let start = std::time::Instant::now();
        while tick(&mut ses, false) != Some(true) {
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "sample settings finish loading"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        let ch = &ses.project.channels[0];
        assert_eq!(ch.pitch_cents, 700);
        assert_eq!(ch.sound.stretch_mode(), model::stretch_mode::E3_GENERIC);
        assert_eq!(ch.sound.stretch_cents(), 500.0);
        assert_eq!(ch.sound.stretch_multiplier(), 2.0);
        assert_eq!(ch.sound.stretch_time(), Some(4.0));
        assert_eq!(
            ch.sound.sampler_flags.unwrap() & model::ChannelSound::RESAMPLE,
            0
        );

        let state = ses.plugins.state(0).expect("hosted sampler state");
        let length = u64::from_le_bytes(state[..8].try_into().unwrap()) as usize;
        let state: serde_json::Value = serde_json::from_slice(&state[8..8 + length]).unwrap();
        let saved_tempo = state["fields"]["project-tempo"].as_str().unwrap();
        assert_eq!(serde_json::from_str::<String>(saved_tempo).unwrap(), "90");
        let inline = ses.plugins.hosted[&0]
            .inline
            .as_ref()
            .expect("linked sampler state");
        let sampler = inline
            .downcast_ref::<haze_sampler::HostState>()
            .expect("sampler startup state");
        let (params, shared) = (&sampler.params, &sampler.shared);
        assert_eq!(
            shared.tempo(),
            90.0,
            "initialization sees the saved project's tempo"
        );
        assert!(
            !shared.stale(params),
            "the processed sample is built for that tempo before playback"
        );

        // The UI's first parameter poll runs before the first Play in the open window.
        crate::params::params_in(&mut ses);
        let params = ses.plugins.param_infos(0);
        let value = |name: &str| {
            let info = params.iter().find(|p| p.name == name).unwrap();
            ses.plugins.param_value(0, info.id).unwrap()
        };
        assert!((value("Pitch shift") - 500.0f64 / 2400.0 - 0.5).abs() < 0.01);
        assert!((value("Time stretch (multiplicator)") - 0.75).abs() < 0.01);
        assert!(
            (value("Time stretch (time)") - f64::from(haze_sampler::params::time_norm(16.0))).abs()
                < 0.01
        );
        assert!((value("Stretching method") - 3.0 / 11.0).abs() < 0.01);
        assert!(value("Resample").abs() < 0.01);

        let instruments = ses.plugins.instruments();
        let mut engine = engine::Engine::with_instruments(
            &ses.project,
            &mut engine::sample::SampleLibrary::new(None),
            48_000,
            engine::PlayMode::Pattern(1),
            &instruments,
        );
        let (first, ..) = engine.next_tick().expect("the first play has a tick");
        assert!(first.iter().all(|sample| sample.is_finite()));
        let first_peak = first
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        // At 8x stretch Signalsmith randomizes phase. The first short tick can
        // be quieter than the following audio even when the sample is ready.
        assert!(
            first_peak > 0.01,
            "the first render already plays the sample: {first_peak}"
        );
        let mut peak = 0.0f32;
        for _ in 0..16 {
            let (tick, ..) = engine.next_tick().expect("the note continues");
            assert!(tick.iter().all(|sample| sample.is_finite()));
            peak = tick
                .iter()
                .fold(peak, |peak, sample| peak.max(sample.abs()));
        }
        assert!(
            peak > 0.05,
            "the restored sample continues at an audible level: {peak}"
        );

        drop(engine);
        drop(instruments);
        drop(ses);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "stock-parametric-eq-2")]
    #[test]
    fn native_hz_finishes_loading_with_its_plugin() {
        let path = std::env::temp_dir().join(format!("haze-plugin-load-{}.hz", std::process::id()));
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::test_project();
        for channel in &mut project.channels {
            channel.sample_path = None;
        }
        project.mixer[0].slots[0] = Some(crate::plugins::new_slot(crate::plugins::HAZE_EQ));
        let mut ses =
            crate::session::Session::new(project, crate::transport::Transport::new(None), settings);
        ses.plugins = crate::plugins::Plugins::builtins();
        crate::project_plugins::NATIVE_FIRST.with(|v| v.set(Some(false)));
        let (saved, _) = crate::project_io::save(&mut ses, &path);
        saved.unwrap();
        crate::project_io::open_headless(&mut ses, &path).unwrap();
        let start = std::time::Instant::now();
        loop {
            if tick(&mut ses, false) == Some(true) {
                break;
            }
            assert!(
                start.elapsed() < std::time::Duration::from_secs(10),
                "HZ loading must finish"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(
            ses.plugins
                .hosted
                .contains_key(&crate::plugins::fx_key(0, 0)),
            "the saved plugin was started"
        );
        assert!(
            !ses.plugins
                .fx_failed
                .contains(&crate::plugins::fx_key(0, 0))
        );
        crate::project_plugins::NATIVE_FIRST.with(|v| v.set(None));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn project_sample_memory_is_bounded_and_streamable_files_can_fall_back_to_disk() {
        let mut reserved = 0;
        assert_eq!(
            plan_sample_memory(PROJECT_SAMPLE_MEMORY_LIMIT, false, &mut reserved),
            SampleMemoryPlan::Preload
        );
        assert_eq!(reserved, PROJECT_SAMPLE_MEMORY_LIMIT);
        assert_eq!(
            plan_sample_memory(1, true, &mut reserved),
            SampleMemoryPlan::Stream
        );
        assert_eq!(
            plan_sample_memory(1, false, &mut reserved),
            SampleMemoryPlan::Skip
        );
    }

    #[test]
    fn project_loading_streams_or_skips_samples_that_exceed_the_budget() {
        let wav = std::env::temp_dir().join(format!("haze-budget-{}.wav", std::process::id()));
        let unknown = std::env::temp_dir().join(format!("haze-budget-{}.bin", std::process::id()));
        let frames = 8_000_000u32;
        let data_bytes = frames * 2;
        let mut header = Vec::new();
        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        header.extend_from_slice(b"WAVEfmt ");
        header.extend_from_slice(&16u32.to_le_bytes());
        header.extend_from_slice(&1u16.to_le_bytes());
        header.extend_from_slice(&1u16.to_le_bytes());
        header.extend_from_slice(&44_100u32.to_le_bytes());
        header.extend_from_slice(&88_200u32.to_le_bytes());
        header.extend_from_slice(&2u16.to_le_bytes());
        header.extend_from_slice(&16u16.to_le_bytes());
        header.extend_from_slice(b"data");
        header.extend_from_slice(&data_bytes.to_le_bytes());
        let mut file = std::fs::File::create(&wav).unwrap();
        file.write_all(&header).unwrap();
        file.set_len(44 + u64::from(data_bytes)).unwrap();
        std::fs::File::create(&unknown)
            .unwrap()
            .set_len(8 * 1024 * 1024)
            .unwrap();

        let st = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&st);
        for ch in project
            .channels
            .iter_mut()
            .filter(|ch| ch.kind.is_sampler())
        {
            ch.sample_path = None;
        }
        for path in [&wav, &unknown] {
            let row = crate::projects::add_channel(&mut project);
            project.channels[row].sample_path = Some(path.to_string_lossy().into_owned());
        }

        let mut loading = Loading::start(&st, &project);
        let started = std::time::Instant::now();
        while !loading.planned {
            loading.decode_done();
            assert!(
                started.elapsed() < std::time::Duration::from_secs(10),
                "sample planning completes"
            );
            std::thread::yield_now();
        }
        assert_eq!(loading.forced_disk.len(), 1);
        assert!(
            loading
                .forced_disk
                .contains(&wav.to_string_lossy().into_owned())
        );
        assert_eq!(loading.over_budget.len(), 1);
        assert!(
            loading
                .over_budget
                .contains(&unknown.to_string_lossy().into_owned())
        );
        assert_eq!(
            loading.workers, 0,
            "oversized files never start decode workers"
        );
        drop(loading);
        let _ = std::fs::remove_file(wav);
        let _ = std::fs::remove_file(unknown);
    }

    #[test]
    fn decoder_panics_are_reported_as_load_errors() {
        let error =
            worker_result(|| -> Result<(), String> { panic!("decoder failed") }).unwrap_err();
        assert_eq!(error, "sample worker panicked: decoder failed");
    }

    #[test]
    fn unreadable_project_samples_finish_loading_with_a_visible_error() {
        let sample =
            std::env::temp_dir().join(format!("haze-invalid-sample-{}.bin", std::process::id()));
        std::fs::write(&sample, b"not an audio sample").unwrap();
        let st = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&st);
        for ch in project
            .channels
            .iter_mut()
            .filter(|ch| ch.kind.is_sampler())
        {
            ch.sample_path = None;
        }
        let row = crate::projects::add_channel(&mut project);
        project.channels[row].sample_path = Some(sample.to_string_lossy().into_owned());

        let mut loading = Loading::start(&st, &project);
        let started = std::time::Instant::now();
        while !loading.decode_done() {
            assert!(
                started.elapsed() < std::time::Duration::from_secs(10),
                "sample error advances progress"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(loading.files, 1);
        assert_eq!(loading.decoded, 1);
        assert_eq!(loading.sample_errors.len(), 1);
        assert!(loading.sample_errors[0].0.contains("haze-invalid-sample"));
        assert!(
            loading
                .failed_samples
                .contains(&sample.to_string_lossy().into_owned())
        );
        drop(loading);
        let _ = std::fs::remove_file(sample);
    }

    #[test]
    fn audio_clip_waveforms_are_prepared_during_background_sample_loading() {
        let wav = std::env::temp_dir().join(format!("haze-wave-{}.wav", std::process::id()));
        engine::wav::write_f32_stereo(
            &mut std::fs::File::create(&wav).unwrap(),
            48_000,
            &vec![0.25; 960],
        )
        .unwrap();
        let st = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&st);
        for ch in project
            .channels
            .iter_mut()
            .filter(|ch| ch.kind.is_sampler())
        {
            ch.sample_path = None;
        }
        let row = crate::projects::add_channel(&mut project);
        project.channels[row].kind = model::ChannelKind::AudioClip;
        project.channels[row].sample_path = Some(wav.to_string_lossy().into_owned());

        let mut loading = Loading::start(&st, &project);
        let started = std::time::Instant::now();
        while !loading.decode_done() {
            let queued = loading.queue.lock().map_or(usize::MAX, |queue| queue.len());
            let held = engine::sample::held(&wav);
            assert!(
                started.elapsed() < std::time::Duration::from_secs(10),
                "waveform worker finishes: planned={}, files={}, decoded={}, workers={}, queue={}, held={}, error={:?}",
                loading.planned,
                loading.files,
                loading.decoded,
                loading.workers,
                queued,
                held,
                loading.worker_error
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let waves = loading.take_waves();
        assert_eq!(waves.len(), 1);
        let wave = waves.into_iter().next().unwrap().1.unwrap();
        assert_eq!((wave.rate, wave.frames, wave.per), (48_000, 480, 64));
        assert_eq!(wave.peaks.as_ref(), vec![(0.25, 0.25); 8]);
        drop(loading);
        let _ = std::fs::remove_file(wav);
    }

    #[test]
    fn over_budget_streamable_audio_keeps_its_waveform_without_a_full_decode() {
        let wav =
            std::env::temp_dir().join(format!("haze-streamed-wave-{}.wav", std::process::id()));
        let frames = 7_000_000u32;
        let data_bytes = frames * 4;
        let mut header = Vec::with_capacity(44);
        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        header.extend_from_slice(b"WAVEfmt ");
        header.extend_from_slice(&16u32.to_le_bytes());
        header.extend_from_slice(&1u16.to_le_bytes());
        header.extend_from_slice(&2u16.to_le_bytes());
        header.extend_from_slice(&48_000u32.to_le_bytes());
        header.extend_from_slice(&192_000u32.to_le_bytes());
        header.extend_from_slice(&4u16.to_le_bytes());
        header.extend_from_slice(&16u16.to_le_bytes());
        header.extend_from_slice(b"data");
        header.extend_from_slice(&data_bytes.to_le_bytes());
        let mut file = std::fs::File::create(&wav).unwrap();
        use std::io::Write;
        file.write_all(&header).unwrap();
        file.set_len(44 + u64::from(data_bytes)).unwrap();

        let st = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&st);
        for ch in project
            .channels
            .iter_mut()
            .filter(|ch| ch.kind.is_sampler())
        {
            ch.sample_path = None;
        }
        let row = crate::projects::add_channel(&mut project);
        project.channels[row].kind = model::ChannelKind::AudioClip;
        project.channels[row].sample_path = Some(wav.to_string_lossy().into_owned());

        let mut loading = Loading::start(&st, &project);
        let started = std::time::Instant::now();
        while !loading.decode_done() {
            assert!(
                started.elapsed() < std::time::Duration::from_secs(30),
                "streamed waveform worker finishes"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(
            loading
                .forced_disk
                .contains(&wav.to_string_lossy().into_owned())
        );
        let waves = loading.take_waves();
        assert_eq!(waves.len(), 1);
        let wave = waves
            .into_iter()
            .next()
            .unwrap()
            .1
            .expect("waveform is still available");
        assert_eq!(wave.frames, frames as usize);
        assert_eq!(
            wave.peaks.len(),
            frames as usize / engine::sample::WAVEFORM_PEAK_FRAMES
        );
        assert!(
            wave.peaks
                .iter()
                .all(|&(low, high)| low == 0.0 && high == 0.0)
        );
        assert!(
            !engine::sample::held(&wav),
            "waveform analysis does not retain the decoded sample"
        );
        drop(loading);
        let _ = std::fs::remove_file(wav);
    }
}
