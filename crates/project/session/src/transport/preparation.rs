// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Prepares hosted plugins away from the render feeder. A stream publishes only plugin handles here,
//! so allocation never holds the stream's engine lock.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use engine::engine::PluginPreparation;

const POLL: Duration = Duration::from_millis(25);

pub(super) struct Worker {
    current: Arc<Mutex<Option<Arc<PluginPreparation>>>>,
    stopped: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub(super) fn new() -> Result<Self, String> {
        let current = Arc::new(Mutex::new(None::<Arc<PluginPreparation>>));
        let stopped = Arc::new(AtomicBool::new(false));
        let (work, stop) = (current.clone(), stopped.clone());
        let thread = thread::Builder::new()
            .name("haze-plugin-prepare".into())
            .spawn(move || {
                let mut reported_delay = None;
                while !stop.load(Ordering::Acquire) {
                    let plugins = work.lock().ok().and_then(|current| current.clone());
                    if let Some(plugins) = plugins {
                        let (pending, delay) = plugins.take_request();
                        if delay != 0 && reported_delay != Some(delay) {
                            hazelog::warn!(
                                "Hosted plugin latency exceeds the supported buffer: {delay} frames"
                            );
                            reported_delay = Some(delay);
                        }
                        if pending {
                            plugins.prepare();
                        }
                    } else {
                        reported_delay = None;
                    }
                    thread::park_timeout(POLL);
                }
            })
            .map_err(|error| format!("Could not start plugin preparation worker: {error}"))?;
        Ok(Self {
            current,
            stopped,
            thread: Some(thread),
        })
    }

    /// Replace the handles when a new engine is handed to the stream.
    pub(super) fn set(&self, plugins: Option<PluginPreparation>) {
        if let Ok(mut current) = self.current.lock() {
            *current = plugins.map(Arc::new);
        }
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Delayed {
        pending: Arc<AtomicBool>,
        prepared: mpsc::Sender<thread::ThreadId>,
    }

    impl engine::Instrument for Delayed {
        fn prepare(&mut self, _: usize, _: usize) {
            if self.pending.swap(false, Ordering::AcqRel) {
                let _ = self.prepared.send(thread::current().id());
            }
        }

        fn needs_prepare(&self) -> bool {
            self.pending.load(Ordering::Acquire)
        }

        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }

    use std::sync::mpsc;

    #[test]
    fn prepares_hosted_plugins_on_a_separate_thread() {
        let pending = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let instrument: engine::SharedInstrument = Arc::new(Mutex::new(Delayed {
            pending: pending.clone(),
            prepared: tx,
        }));
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&settings);
        project.channels[0].kind = model::ChannelKind::Plugin;
        let mut engine = engine::Engine::new(
            &project,
            &mut engine::SampleLibrary::default(),
            48000,
            engine::PlayMode::Pattern(1),
        );
        engine.set_instrument(0, instrument);
        let worker = Worker::new().unwrap();
        worker.set(Some(engine.plugin_preparation()));
        pending.store(true, Ordering::Release);
        assert!(
            rx.recv_timeout(Duration::from_millis(100)).is_err(),
            "idle worker does not lock live plugins"
        );
        for _ in 0..20 {
            engine.next_tick();
        }
        let thread = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_ne!(thread, thread::current().id());
    }
}
