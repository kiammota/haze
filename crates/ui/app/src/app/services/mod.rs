// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

pub(super) mod plugins;

pub(super) mod project_io;

pub(super) mod audio;

mod file_drop;

mod plugin_files;

mod settings;

mod toolbar;

mod project_open;

pub(in crate::app) mod recovery;

mod project_save;

mod session;
pub(in crate::app) use session::PluginReload;

mod updates;
