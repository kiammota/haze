// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The plugin manager (Settings > Plugins): search folders, scan options, the format preference and the plugin table.
// spec: ui/plugin-manager.md §2, §3

use std::path::Path;

use crate::keys::{Key, NamedKey};

use crate::app::App;
use crate::plugin_db::{self as db, DirKind, Mode, RemoveOutcome};
use crate::views::settings::{self, Plug};

impl App {
    /// The plugin manager's checks (`settings::plugin_check`).
    pub fn plugin_check(&mut self, key: &str) {
        let p = &mut self.state.plugdb.prefs;
        match key {
            settings::STARTUP_CHECK => p.startup_scan = !p.startup_scan,
            settings::ERRORS_CHECK => p.rescan_errors = !p.rescan_errors,
            settings::COMBINE_CHECK => p.combine = !p.combine,
            _ => return,
        }
        self.prefs_changed();
    }

    /// The plugin manager's other controls.
    pub fn plugin_act(&mut self, a: Plug) {
        if a != Plug::Find {
            self.state.plugdb.finding = false;
        }
        let dir = |app: &App, i: usize| db::search_dirs(&app.state.plugdb.prefs).into_iter().nth(i);
        match a {
            // Any folder change starts a scan (§2).
            Plug::Folder(i) => {
                let Some(d) = dir(self, i) else { return };
                self.state.plugdb.prefs.toggle_folder(&d.path);
                self.prefs_changed();
                self.start_scan(Mode::Changed);
            }
            Plug::Remove(i) => {
                let Some(d) = dir(self, i).filter(|d| d.kind == DirKind::Added) else {
                    return;
                };
                self.state.plugdb.prefs.remove_folder(&d.path);
                self.prefs_changed();
                self.start_scan(Mode::Changed);
                self.state.message = Some(format!("Removed search folder {}", d.path.display()));
            }
            Plug::Prefer(p) => {
                self.state.plugdb.prefs.prefer = p;
                self.prefs_changed();
            }
            Plug::Sort(c) => {
                let d = &mut self.state.plugdb;
                d.sort = if d.sort.0 == c {
                    (c, !d.sort.1)
                } else {
                    (c, false)
                };
                d.refilter();
            }
            Plug::Filter(f) => {
                let d = &mut self.state.plugdb;
                d.filter = f;
                d.top = 0;
                d.refilter();
            }
            Plug::Table => {}
            Plug::Row(i) => {
                if i < self.state.plugdb.rows.len() {
                    self.state.plugdb.selected = Some(i);
                }
            }
            Plug::Star(i) | Plug::Show(i) => {
                let d = &mut self.state.plugdb;
                let Some(uid) = d.rows.get(i).filter(|r| r.toggles).map(|r| r.uid.clone()) else {
                    return;
                };
                if matches!(a, Plug::Star(_)) {
                    d.prefs.toggle_favorite(&uid);
                } else {
                    d.prefs.toggle_hidden(&uid);
                }
                self.prefs_changed();
            }
            Plug::Find => {
                self.search_press(crate::line_edit::SearchField::Plugins, true);
                return;
            }
            Plug::ClearFind => {
                let s = &mut self.state;
                s.plugdb.find.clear();
                s.plugdb_find_cursor = 0;
                s.plugdb_find_anchor = None;
                s.plugdb_find_view.reset_scroll();
                s.plugdb.finding = true;
                s.plugdb.top = 0;
                s.plugdb.refilter();
            }
            Plug::CancelScan => self.cancel_scan(),
            Plug::Install => self.install_plugin_dialog(),
            Plug::RescanOne => self.rescan_selected_plugin(),
            Plug::ToggleQuarantine => self.toggle_selected_quarantine(),
            Plug::RemoveSelected => self.remove_selected_plugin(),
        }
        self.invalidate();
    }

    /// Add folder... (§2): a folder dialog; the folder and its sub-folders are searched for every format.
    pub fn add_plugin_folder(&mut self) {
        use crate::filedlg::{FileDlg, Mode};
        self.file_dialog(FileDlg::new(
            Mode::Folder,
            "Add a plugin folder",
            "plugins",
            crate::dialog::Then::PluginFolder,
        ));
    }

    /// The folder chosen in Add folder...
    pub fn plugin_folder_chosen(&mut self, path: std::path::PathBuf) {
        self.state.message = Some(if self.state.plugdb.prefs.add_folder(&path) {
            self.prefs_changed();
            self.start_scan(Mode::Changed);
            format!(
                "Added search folder {}: looking for plugins",
                path.display()
            )
        } else {
            format!("{} is searched already", path.display())
        });
    }

    /// Opens the file picker to install a VST2, VST3, CLAP plugin or archive into Haze's managed plugin directory.
    pub fn install_plugin_dialog(&mut self) {
        use crate::filedlg::{FileDlg, Mode};
        self.file_dialog(
            FileDlg::new(
                Mode::Open,
                "Install plugin (CLAP, VST3, VST2, ZIP, TAR)",
                "plugins",
                crate::dialog::Then::InstallPlugin,
            )
            .filter(
                "Supported plugins & archives",
                &[
                    "clap", "vst3", "vst", "so", "dll", "dylib", "zip", "tar", "gz", "tgz", "zst",
                    "tzst",
                ],
            )
            .filter(
                "Plugin archives",
                &["zip", "tar", "gz", "tgz", "zst", "tzst"],
            )
            .filter("CLAP plugins", &["clap"])
            .filter("VST3 plugins", &["vst3"])
            .filter("VST2 plugins", &["so", "dll", "dylib", "vst"]),
        );
    }

    /// Starts the interactive plugin installer for a plugin file, bundle, or archive.
    pub fn install_plugin_path(&mut self, src: &Path) {
        self.start_plugin_install(src, None);
    }

    /// Installs `src` synchronously when an explicit `dest_root` is provided (tests), or launches the interactive
    /// installer into the user managed plugin directory (`None`).
    pub fn install_plugin_in_dir(&mut self, src: &Path, dest_root: Option<&Path>) {
        let Some(root) = dest_root else {
            self.start_plugin_install(src, None);
            return;
        };
        let res = db::install_plugin_to(src, root, &mut self.state.plugdb.prefs);
        match res {
            Ok(installed) => {
                let arch = db::detect_arch(&installed.path, installed.format);
                self.prefs_changed();
                let msg = format!(
                    "Installed {} plugin '{}' ({}) to {}",
                    db::format_label(installed.format),
                    installed
                        .path
                        .file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                    arch,
                    installed.path.display()
                );
                self.state.message = Some(msg.clone());
                if self.state.settings.open {
                    self.state.settings.feedback = Some(msg.clone());
                }
                self.state.notifications.success("Plugin installed", msg);
                self.start_scan(Mode::Changed);
            }
            Err(err) => {
                self.state.message = Some(err.clone());
                if self.state.settings.open {
                    self.state.settings.feedback = Some(err.clone());
                }
                self.state.notifications.error("Install failed", err);
                self.invalidate();
            }
        }
    }

    fn rescan_selected_plugin(&mut self) {
        let Some(row) = self.state.plugdb.selected_row().cloned() else {
            return;
        };
        if row.path.is_empty() {
            self.state.message = Some("Built-in Haze plugins do not require rescanning".into());
            return;
        }
        let cache_idx = row.cache_idx.or_else(|| {
            self.state
                .plugdb
                .cache
                .files
                .iter()
                .position(|f| f.path == row.path)
        });
        if let Some(idx) = cache_idx {
            self.state.message = Some(format!("Rescanning {}...", row.name));
            self.start_scan(Mode::One(idx));
        } else {
            self.state.message = Some(format!("Scanning for {}...", row.file));
            self.start_scan(Mode::Changed);
        }
    }

    fn toggle_selected_quarantine(&mut self) {
        let Some(row) = self.state.plugdb.selected_row().cloned() else {
            return;
        };
        if row.path.is_empty() {
            self.state.message = Some("Built-in Haze plugins cannot be quarantined".into());
            return;
        }
        let now_q = self.state.plugdb.prefs.toggle_quarantine(&row.path);
        let msg = if now_q {
            format!(
                "Quarantined '{}' — skipped in scans and hidden from menus",
                row.name
            )
        } else {
            format!(
                "Restored '{}' from quarantine — click Rescan to re-probe",
                row.name
            )
        };
        self.state.message = Some(msg.clone());
        if self.state.settings.open {
            self.state.settings.feedback = Some(msg);
        }
        self.prefs_changed();
    }

    fn remove_selected_plugin(&mut self) {
        let Some(row) = self.state.plugdb.selected_row().cloned() else {
            return;
        };
        if row.path.is_empty() {
            self.state.message = Some("Built-in Haze plugins cannot be removed".into());
            return;
        }
        let path = Path::new(&row.path);
        let outcome = {
            let d = &mut self.state.plugdb;
            db::safe_remove_plugin(path, &mut d.prefs, &mut d.cache)
        };
        match outcome {
            Ok(out) => {
                self.state.plugdb.cache.save();
                let same = |a: &Path, b: &Path| {
                    std::fs::canonicalize(a)
                        .ok()
                        .zip(std::fs::canonicalize(b).ok())
                        .map_or(a == b, |(x, y)| x == y)
                };
                self.state
                    .session
                    .plugins
                    .available
                    .retain(|a| !same(&a.desc.path, path));
                self.state
                    .session
                    .plugins
                    .effects
                    .retain(|a| !same(&a.desc.path, path));
                self.prefs_changed();
                let msg = match out {
                    RemoveOutcome::DeletedManaged => {
                        format!(
                            "Uninstalled Haze-managed plugin '{}' ({})",
                            row.name, row.path
                        )
                    }
                    RemoveOutcome::UnlistedExternal => {
                        format!(
                            "Removed '{}' from Haze's index (external file preserved at {})",
                            row.name, row.path
                        )
                    }
                };
                self.state.message = Some(msg.clone());
                if self.state.settings.open {
                    self.state.settings.feedback = Some(msg);
                }
            }
            Err(err) => {
                self.state.message = Some(err.clone());
                if self.state.settings.open {
                    self.state.settings.feedback = Some(err);
                }
            }
        }
    }

    /// Typing into the plugin table's Find box (§2). True when the key was taken.
    pub fn plugin_find_key(&mut self, key: &Key, ctrl: bool, alt: bool, shift: bool) -> bool {
        let s = &mut self.state;
        if !(s.settings.open && s.settings.tab == settings::PLUGINS && s.plugdb.finding) {
            s.plugdb.finding = false;
            return false;
        }
        let d = &mut s.plugdb;
        let mut changed = false;
        match key {
            Key::Named(NamedKey::Enter) => d.finding = false,
            Key::Named(NamedKey::Escape) => {
                d.finding = false;
                d.find.clear();
                s.plugdb_find_cursor = 0;
                s.plugdb_find_anchor = None;
                changed = true;
            }
            _ => {
                let outcome = crate::line_edit::handle_key(
                    &mut d.find,
                    &mut s.plugdb_find_cursor,
                    &mut s.plugdb_find_anchor,
                    key,
                    ctrl,
                    alt,
                    shift,
                );
                changed = outcome == crate::line_edit::KeyOutcome::Changed;
            }
        }
        if changed {
            d.top = 0;
            d.refilter();
        }
        self.invalidate();
        true
    }
}
