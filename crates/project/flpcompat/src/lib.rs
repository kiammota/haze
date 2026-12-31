// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Import of external FL Studio projects through OpenFLP.

mod compatibility;
mod openflp_adapter;

pub use openflp_adapter::{ImportedFlp, import_bytes};
