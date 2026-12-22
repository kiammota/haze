// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! VST 2 adapter for Haze's unified out-of-process plugin isolation infrastructure (`host::isolation`).

use std::path::Path;
use std::sync::Arc;

use ::host::isolation::{FormatAdapter, GenericWorkerEditor, WorkerInstance};
use ::host::{Descriptor, Format, Library as HostLibrary};

/// Format-specific VST 2 adapter plugged into [`::host::isolation::WorkerRegistry`].
pub struct Vst2Adapter;

impl FormatAdapter for Vst2Adapter {
    fn format(&self) -> Format {
        Format::Vst2
    }

    fn scan(&self, path: &Path) -> Result<Vec<Descriptor>, String> {
        let module = crate::Module::load_in_process(path)?;
        Ok(module.plugins().to_vec())
    }

    fn instantiate(&self, path: &Path, id: &str) -> Result<WorkerInstance, String> {
        let module = crate::Module::load_in_process(path)?;
        let plugin = <crate::Module as HostLibrary>::create(module, id)?;
        let editor = GenericWorkerEditor::try_new(plugin.clone());
        Ok(WorkerInstance { plugin, editor })
    }
}

/// Returns the VST 2 [`FormatAdapter`] for registration in [`::host::isolation::WorkerRegistry`].
pub fn adapter() -> Arc<dyn FormatAdapter> {
    Arc::new(Vst2Adapter)
}
