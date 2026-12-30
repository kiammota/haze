// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Validate advertised classes inside the scanner process before caching them.
//! Opening a graphical editor is deliberately left to the host's UI thread.

use std::collections::HashSet;
use std::sync::Arc;

use host::Library;

use crate::plugin_db::{Record, Scanned, Status};

const PROBE_RATE: u32 = 48_000;

pub(super) fn library(lib: &Arc<dyn Library>) -> Scanned {
    if lib.plugins().is_empty() {
        return Scanned::failed(Status::Error, "the library advertised no plugin classes");
    }
    let mut ids = HashSet::new();
    let mut plugins = Vec::new();
    let mut errors = Vec::new();
    for desc in lib.plugins() {
        if desc.id.is_empty() || !ids.insert(desc.id.clone()) {
            errors.push(format!("{}: missing or duplicate plugin ID", desc.name));
            continue;
        }
        match instantiate(lib, &desc.id) {
            Ok(()) => plugins.push(Record::of(desc)),
            Err(error) => errors.push(format!("{}: {error}", desc.name)),
        }
    }
    let error = errors.join("; ");
    let status = if plugins.is_empty() && !error.is_empty() {
        Status::Error
    } else {
        Status::Ok
    };
    Scanned {
        status,
        error,
        plugins,
    }
}

fn instantiate(lib: &Arc<dyn Library>, id: &str) -> Result<(), String> {
    let instance = lib
        .clone()
        .create(id)
        .map_err(|error| format!("initialization failed: {error}"))?;
    let mut plugin = instance
        .lock()
        .map_err(|_| "initialization lock failed".to_string())?;
    if !plugin.activate(PROBE_RATE) {
        return Err(format!("activation at {PROBE_RATE} Hz failed"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use host::{Descriptor, SharedPlugin};
    use std::path::Path;

    struct Broken {
        descriptors: Vec<Descriptor>,
    }

    impl Library for Broken {
        fn path(&self) -> &Path {
            Path::new("broken")
        }
        fn plugins(&self) -> &[Descriptor] {
            &self.descriptors
        }
        fn create(self: Arc<Self>, _: &str) -> Result<SharedPlugin, String> {
            Err("factory rejected the class".into())
        }
    }

    #[test]
    fn rejects_uninitializable_and_duplicate_classes() {
        let descriptor = crate::plugins::builtin().remove(0).desc;
        let lib: Arc<dyn Library> = Arc::new(Broken {
            descriptors: vec![descriptor.clone(), descriptor],
        });
        let result = library(&lib);
        assert_eq!(result.status, Status::Error);
        assert!(result.plugins.is_empty());
        assert!(result.error.contains("factory rejected"));
        assert!(result.error.contains("duplicate"));
    }

    #[test]
    fn rejects_a_library_without_classes() {
        let lib: Arc<dyn Library> = Arc::new(Broken {
            descriptors: Vec::new(),
        });
        let result = library(&lib);
        assert_eq!(result.status, Status::Error);
        assert!(result.error.contains("no plugin classes"));
    }

    #[test]
    fn validates_a_real_linked_instrument() {
        let available = crate::plugins::builtin().remove(0);
        let result = library(&available.lib);
        assert_eq!(result.status, Status::Ok, "{}", result.error);
        assert!(result.plugins.iter().any(|p| p.id == available.desc.id));
    }
}
