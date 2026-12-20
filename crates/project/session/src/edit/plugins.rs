// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Store a hosted plugin's state on its channel or mixer slot.

/// Persist the native plugin state in the project without creating a separate undo step.
pub(crate) fn store_native(s: &mut crate::session::Session, key: usize, state: Vec<u8>) {
    crate::project_plugins::store_native(s.project.for_edit(&super::EDIT_WRITE), key, state);
}
