// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 adaster98
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Control-thread FIR design and audio-thread phase switching.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use crossbeam_queue::ArrayQueue;
use dsp::parametric::{Band, LinearKernel, LinearPhase, MAX_BANDS};

#[derive(Clone, Copy)]
struct Request {
    generation: u64,
    epoch: u64,
    rate: f64,
    bands: [Band; MAX_BANDS],
    create: bool,
}

struct Prepared {
    generation: u64,
    kernel: Box<LinearKernel>,
    phase: Option<Box<LinearPhase>>,
}

struct Shared {
    requests: ArrayQueue<Request>,
    result: Mutex<Option<Prepared>>,
    latest: AtomicU64,
    epoch: AtomicU64,
    published: AtomicU64,
    stop: AtomicBool,
}

struct Designer {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Designer {
    fn new() -> Self {
        let shared = Arc::new(Shared {
            requests: ArrayQueue::new(1),
            result: Mutex::new(None),
            latest: AtomicU64::new(0),
            epoch: AtomicU64::new(0),
            published: AtomicU64::new(0),
            stop: AtomicBool::new(false),
        });
        let worker = shared.clone();
        let thread = thread::Builder::new()
            .name("HazeQ2 FIR".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                loop {
                    if worker.stop.load(Ordering::Acquire) {
                        break;
                    }
                    let Some(request) = worker.requests.pop() else {
                        thread::park();
                        continue;
                    };
                    let cancelled = || {
                        worker.stop.load(Ordering::Acquire)
                            || worker.epoch.load(Ordering::Acquire) != request.epoch
                    };
                    if cancelled() {
                        continue;
                    }
                    let Some(kernel) =
                        LinearKernel::design_until(request.rate, &request.bands, cancelled)
                    else {
                        continue;
                    };
                    if cancelled() {
                        continue;
                    }
                    let phase = request.create.then(|| {
                        let mut phase = Box::new(LinearPhase::new(request.rate));
                        phase.snap_kernel(&kernel);
                        phase
                    });
                    if cancelled() {
                        continue;
                    }
                    // Old kernels and phases are released here, on the worker.
                    let mut result = worker.result.lock().unwrap_or_else(|e| e.into_inner());
                    *result = Some(Prepared {
                        generation: request.generation,
                        kernel: Box::new(kernel),
                        phase,
                    });
                    worker
                        .published
                        .store(request.generation, Ordering::Release);
                }
            })
            .ok();
        Self { shared, thread }
    }

    fn invalidate(&self) -> u64 {
        // Cancel work on a mode change or reinitialization. Parameter changes
        // only replace the queued request, allowing the current design to finish.
        self.shared.epoch.fetch_add(1, Ordering::AcqRel);
        self.shared
            .latest
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    fn request(&self, rate: f64, bands: [Band; MAX_BANDS], create: bool) -> Option<u64> {
        let thread = self.thread.as_ref()?;
        let generation = self
            .shared
            .latest
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1);
        let epoch = self.shared.epoch.load(Ordering::Acquire);
        self.shared.requests.force_push(Request {
            generation,
            epoch,
            rate,
            bands,
            create,
        });
        thread.thread().unpark();
        Some(generation)
    }
}

impl Drop for Designer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

pub struct PhaseControl {
    designer: Designer,
    phase: Option<Box<LinearPhase>>,
    rate: f64,
    bands: Option<[Band; MAX_BANDS]>,
    generation: u64,
    applied: u64,
    wanted: bool,
    ready: bool,
    active: bool,
    rendering: bool,
    failed: bool,
    warm: usize,
    gain: f32,
}

impl Default for PhaseControl {
    fn default() -> Self {
        Self {
            designer: Designer::new(),
            phase: None,
            rate: 48000.0,
            bands: None,
            generation: 0,
            applied: 0,
            wanted: false,
            ready: false,
            active: false,
            rendering: false,
            failed: false,
            warm: 0,
            gain: 1.0,
        }
    }
}

impl PhaseControl {
    /// Called during host initialization, before audio processing.
    pub fn initialize(&mut self, rate: f64, bands: [Band; MAX_BANDS], wanted: bool) {
        self.generation = self.designer.invalidate();
        self.applied = self.generation;
        self.rate = rate;
        self.bands = wanted.then_some(bands);
        self.phase = if wanted {
            let kernel = LinearKernel::design(rate, &bands);
            let mut phase = Box::new(LinearPhase::new(rate));
            phase.snap_kernel(&kernel);
            Some(phase)
        } else {
            None
        };
        self.wanted = wanted;
        self.ready = wanted;
        self.active = wanted;
        self.rendering = wanted;
        self.failed = false;
        self.warm = 0;
        self.gain = 1.0;
    }

    /// Called at block boundaries. Design and allocation stay on the worker.
    pub fn update(&mut self, bands: [Band; MAX_BANDS], wanted: bool) {
        if self.wanted && !wanted {
            // Keep a completed design for fast re-entry when it already matches
            // the last request. An unfinished request must be designed again.
            let cached = self.ready && self.applied == self.generation;
            self.generation = self.designer.invalidate();
            self.applied = self.generation;
            if !cached {
                self.bands = None;
            }
            self.ready = cached;
        }
        self.wanted = wanted;
        if !wanted {
            self.failed = false;
        }
        if wanted && self.bands.as_ref() != Some(&bands) {
            let Some(generation) = self
                .designer
                .request(self.rate, bands, self.phase.is_none())
            else {
                self.failed = true;
                self.wanted = false;
                return;
            };
            self.generation = generation;
            self.failed = false;
            self.bands = Some(bands);
        }
        if !wanted || self.designer.shared.published.load(Ordering::Acquire) <= self.applied {
            return;
        }
        // Never wait for the worker on the audio thread.
        let Ok(mut result) = self.designer.shared.result.try_lock() else {
            return;
        };
        let Some(prepared) = result.as_mut().filter(|p| p.generation > self.applied) else {
            return;
        };
        if let Some(phase) = &mut self.phase {
            if !phase.swap_kernel(&mut prepared.kernel) {
                return;
            }
            if !self.active && !self.ready {
                self.warm = self.warm.max(6 * phase.block_size());
            }
        } else if let Some(phase) = prepared.phase.take() {
            self.warm = 2 * phase.latency();
            self.phase = Some(phase);
        } else {
            return;
        }
        self.applied = prepared.generation;
        self.ready = true;
    }

    pub fn reset(&mut self) {
        if let Some(phase) = &mut self.phase {
            phase.reset();
        }
        self.active = self.wanted && self.ready && self.phase.is_some();
        self.rendering = self.active;
        self.warm = 0;
        self.gain = 1.0;
    }

    pub fn latency(&self) -> usize {
        if self.active {
            self.phase.as_ref().map_or(0, |p| p.latency())
        } else {
            0
        }
    }

    pub fn has_phase(&self) -> bool {
        self.phase.is_some()
    }

    #[cfg(feature = "editor")]
    pub fn status(&self) -> u32 {
        if self.failed {
            3
        } else if self.active {
            2
        } else if self.wanted {
            1
        } else {
            0
        }
    }

    /// Fade to zero around a change of delay. Hosts are notified of the new
    /// latency at the following block boundary.
    pub fn frame(&mut self, minimum: [f32; 2], linear_input: [f32; 2]) -> [f32; 2] {
        let mut linear = [0.0; 2];
        if let Some(phase) = &mut self.phase {
            let render = self.active || (self.wanted && self.warm <= 2 * phase.block_size());
            if render && !self.rendering && !self.active {
                // Capture keeps the input history, but the output block is
                // empty. Fill it before fading to the linear path.
                self.warm = self.warm.max(2 * phase.block_size());
            }
            if render {
                linear = phase.process(linear_input);
            } else {
                phase.capture(linear_input);
            }
            self.rendering = render;
            self.warm = self.warm.saturating_sub(1);
        }
        let target = if self.active {
            self.wanted
        } else {
            self.wanted && self.ready && self.phase.is_some() && self.warm == 0
        };
        if target != self.active {
            self.gain = (self.gain - 1.0 / 128.0).max(0.0);
            if self.gain == 0.0 {
                self.active = target;
            }
        } else {
            self.gain = (self.gain + 1.0 / 128.0).min(1.0);
        }
        let signal = if self.active { linear } else { minimum };
        [signal[0] * self.gain, signal[1] * self.gain]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn runtime_switch_waits_for_design_and_warm_history() {
        let mut phase = PhaseControl::default();
        let bands = [Band::default(); MAX_BANDS];
        phase.initialize(48000.0, bands, false);
        phase.update(bands, true);
        assert_eq!(phase.latency(), 0);
        let deadline = Instant::now() + Duration::from_secs(10);
        while phase.phase.is_none() {
            assert!(Instant::now() < deadline, "FIR worker did not complete");
            thread::sleep(Duration::from_millis(1));
            phase.update(bands, true);
        }
        let warm = phase.warm;
        assert!(warm > 0);
        for _ in 0..warm {
            phase.frame([0.1; 2], [0.1; 2]);
        }
        assert_eq!(phase.latency(), 0);
        for _ in 0..128 {
            phase.frame([0.1; 2], [0.1; 2]);
        }
        assert!(phase.latency() > 0);
        phase.update(bands, false);
        for _ in 0..256 {
            phase.frame([0.1; 2], [0.1; 2]);
        }
        assert_eq!(phase.latency(), 0);
    }

    #[test]
    fn newer_requests_replace_obsolete_designs() {
        let mut phase = PhaseControl::default();
        let mut bands = [Band::default(); MAX_BANDS];
        phase.initialize(48000.0, bands, false);
        bands[0] = Band {
            enabled: true,
            gain_db: 12.0,
            ..Band::default()
        };
        phase.update(bands, true);
        bands[0].gain_db = -12.0;
        phase.update(bands, true);
        let deadline = Instant::now() + Duration::from_secs(10);
        while phase.applied != phase.generation {
            assert!(
                Instant::now() < deadline,
                "latest FIR design did not complete"
            );
            thread::sleep(Duration::from_millis(1));
            phase.update(bands, true);
        }
        assert_eq!(phase.bands.unwrap()[0].gain_db, -12.0);
    }

    #[test]
    fn continuous_automation_makes_progress_and_disabling_cancels_work() {
        let mut phase = PhaseControl::default();
        let mut bands = [Band::default(); MAX_BANDS];
        bands[0].enabled = true;
        phase.initialize(48000.0, bands, false);
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut n = 0;
        while !phase.ready {
            assert!(
                Instant::now() < deadline,
                "continuous automation starved FIR design"
            );
            bands[0].gain_db = (n % 20) as f64;
            phase.update(bands, true);
            n += 1;
            thread::sleep(Duration::from_millis(1));
        }
        assert!(
            phase.applied < phase.generation,
            "the active design must complete while newer requests are queued"
        );
        let frames = phase.warm + 256;
        for i in 0..frames {
            if i % 1024 == 0 {
                bands[0].gain_db = (n % 20) as f64;
                n += 1;
                phase.update(bands, true);
            }
            phase.frame([0.1; 2], [0.1; 2]);
        }
        assert!(phase.latency() > 0, "linear mode never became active");
        phase.update(bands, false);
        let cancelled = phase.applied;
        assert!(!phase.wanted);
        for _ in 0..300 {
            phase.update(bands, false);
            phase.frame([0.1; 2], [0.1; 2]);
        }
        assert_eq!(phase.applied, cancelled);
        assert_eq!(phase.latency(), 0);
    }

    #[test]
    fn unavailable_worker_preserves_minimum_phase_output() {
        let mut phase = PhaseControl::default();
        phase.designer.shared.stop.store(true, Ordering::Release);
        let worker = phase.designer.thread.take().unwrap();
        worker.thread().unpark();
        worker.join().unwrap();
        phase.update([Band::default(); MAX_BANDS], true);
        assert_eq!(phase.latency(), 0);
        assert_eq!(phase.frame([0.2, -0.2], [0.0; 2]), [0.2, -0.2]);
        assert!(phase.failed);
    }
}
