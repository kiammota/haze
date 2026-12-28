// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The edits of the project, by area, on the session alone (specs `roadmap/control-plane.md`, part 2, step 6): each
//! module is the session's half of the interface module of its name.

/// Authority for the low-level edit primitives that maintain project invariants.
/// The constructor and value stay inside `edit`.
pub(crate) struct EditWrite(());

const EDIT_WRITE: EditWrite = EditWrite(());

pub mod patterns;
pub mod rack;
pub mod mixer;
pub mod playlist;
pub mod container;
pub mod notes;
pub mod plugins;
