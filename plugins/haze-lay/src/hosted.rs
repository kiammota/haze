// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

plugkit::linked_editor!(
    crate::params::DelayParams,
    crate::Shared,
    (crate::view::W, crate::view::H),
    |l: &mut crate::editor::Logic, c: &mut ui::Canvas, p: &theme::Palette| l.paint(c, p),
    |l: &crate::editor::Logic| l
        .params
        .raw_version
        .load(std::sync::atomic::Ordering::Acquire),
    |_: &mut crate::editor::Logic| false
);
