// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! CLAP adapter for Haze's unified out-of-process plugin isolation infrastructure (`host::isolation`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use host::isolation::{FormatAdapter, WorkerEditor, WorkerInstance, WorkerRegistry};
use host::{Descriptor, Format, Library as HostLibrary, SharedPlugin};

pub use host::isolation::{is_worker, STOPPED_CODE};

/// Format-specific CLAP adapter plugged into [`WorkerRegistry`].
pub struct ClapAdapter;

impl FormatAdapter for ClapAdapter {
    fn format(&self) -> Format {
        Format::Clap
    }

    fn scan(&self, path: &Path) -> Result<Vec<Descriptor>, String> {
        let library = crate::Library::load_in_process(path)?;
        Ok(library.plugins.clone())
    }

    fn instantiate(&self, path: &Path, id: &str) -> Result<WorkerInstance, String> {
        crate::set_main_thread();
        let library = crate::Library::load_in_process(path)?;
        let (plugin, editor) = library.create_with_editor(id)?;
        let editor = editor.map(|gui| Box::new(gui) as Box<dyn WorkerEditor>);
        Ok(WorkerInstance { plugin, editor })
    }
}

/// Returns the CLAP [`FormatAdapter`] for registration in [`WorkerRegistry`].
pub fn adapter() -> Arc<dyn FormatAdapter> {
    Arc::new(ClapAdapter)
}

/// Backwards-compatible worker entrypoint for CLAP-only executables.
///
/// Full Haze builds should register CLAP, VST2, and VST3 adapters in a shared
/// [`WorkerRegistry`] and invoke [`host::isolation::worker_main`].
pub fn worker_main() -> i32 {
    let mut registry = WorkerRegistry::new();
    registry.register(adapter());
    host::isolation::worker_main(&registry)
}

/// Backwards-compatible wrapper around [`host::isolation::IsolatedLibrary`] for CLAP libraries.
pub struct IsolatedLibrary(Arc<host::isolation::IsolatedLibrary>);

impl IsolatedLibrary {
    pub fn new(path: PathBuf, plugins: Vec<Descriptor>) -> Self {
        Self(Arc::new(host::isolation::IsolatedLibrary::new(
            Format::Clap,
            path,
            plugins,
        )))
    }
}

impl HostLibrary for IsolatedLibrary {
    fn path(&self) -> &Path {
        self.0.path()
    }

    fn plugins(&self) -> &[Descriptor] {
        self.0.plugins()
    }

    fn create(self: Arc<Self>, id: &str) -> Result<SharedPlugin, String> {
        self.0.clone().create(id)
    }
}
