// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Interactive, background plugin installer with safe archive extraction, binary/security inspection,
//! bottom system-install progress bar, live logs, and top-right cascading notifications.

use std::path::{Path, PathBuf};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use host::Format;

use crate::app::App;
use crate::notifications::NotificationKind;
use crate::plugin_db::{self as db, InstallLogEntry, InspectionReport, LogLevel, Mode, Scanned};

const INSTALL_NOTIFY_GROUP: &str = "plugin.install";

enum PendingInstall {
    Native(Option<db::InstallSwap>),
    Bridge(db::wine_bridge::BridgeInstall),
}

impl PendingInstall {
    fn commit(self) -> Result<(), String> {
        match self {
            Self::Native(Some(swap)) => swap.commit(),
            Self::Native(None) => Ok(()),
            Self::Bridge(bridge) => bridge.commit(),
        }
    }

    fn rollback(&mut self, log: &mut dyn FnMut(LogLevel, String)) -> Result<(), String> {
        match self {
            Self::Native(Some(swap)) => swap.rollback(),
            Self::Native(None) => Ok(()),
            Self::Bridge(bridge) => bridge.rollback(log),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginInstallAct {
    ToggleCandidate(usize),
    CandidatesArea,
    LogArea,
    SelectAllCompatible,
    ConfirmInstall,
    CancelOrClose,
    ReopenModal,
    Backdrop,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginInstallStage {
    Inspecting,
    Review,
    Installing,
    Completed {
        installed: usize,
        verified: usize,
        failed: usize,
    },
    Failed(String),
}

impl PluginInstallStage {
    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            PluginInstallStage::Inspecting | PluginInstallStage::Installing
        )
    }
}

#[derive(Debug)]
pub struct PluginInstallState {
    pub open: bool,
    pub source_name: String,
    pub source_path: PathBuf,
    pub dest_root: Option<PathBuf>,
    pub stage: PluginInstallStage,
    pub progress: f32,
    pub status_text: String,
    pub report: Option<InspectionReport>,
    pub logs: Vec<InstallLogEntry>,
    /// Candidate list offset in content pixels.
    pub candidate_scroll: f32,
    pub log_top: usize,
    pub bar_until: Option<Instant>,
}

impl PluginInstallState {
    pub fn selected_count(&self) -> usize {
        self.report.as_ref().map_or(0, |r| {
            r.candidates
                .iter()
                .filter(|c| c.selected && c.status.is_installable())
                .count()
        })
    }

    pub fn push_log(&mut self, level: LogLevel, msg: impl Into<String>) {
        self.logs.push(InstallLogEntry::new(level, msg));
        if self.logs.len() > 250 {
            let excess = self.logs.len() - 250;
            self.logs.drain(0..excess);
        }
    }
}

pub enum InstallWorkerMsg {
    Log {
        level: LogLevel,
        text: String,
        progress: f32,
        status: Option<String>,
    },
    Inspected(Result<InspectionReport, String>),
    InstalledOne {
        name: String,
        format: Format,
        dest: PathBuf,
        arch: String,
        overwritten: bool,
        scan: Option<Scanned>,
    },
    InstallError {
        name: String,
        error: String,
    },
    Done {
        installed: Vec<(PathBuf, Format, Option<Scanned>)>,
        extra_folders: Vec<PathBuf>,
        verified_count: usize,
        failed_count: usize,
        cancelled: bool,
    },
}

pub struct PluginInstallWorker {
    pub rx: mpsc::Receiver<InstallWorkerMsg>,
    pub cancel: Arc<AtomicBool>,
}

impl Drop for PluginInstallWorker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn emit_async_wake() {
    crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::AsyncWork);
}

impl App {
    /// Starts the interactive background plugin installer for a file, bundle, or archive.
    pub fn start_plugin_install(&mut self, src: &Path, dest_root: Option<PathBuf>) {
        if self.plugin_install_worker.is_some() {
            self.state.notifications.warning(
                "Plugin installer busy",
                "Wait for or cancel the active plugin installation before starting another.",
            );
            if let Some(st) = &mut self.state.plugin_install {
                st.open = true;
            }
            self.invalidate();
            return;
        }

        let source_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("plugin")
            .to_string();

        // Fast fail on manufacturer installers with a clear notification + message.
        if let db::InstallClassification::Installer { ext, reason } =
            db::classify_install_source(src)
        {
            self.state.message = Some(reason.clone());
            if self.state.settings.open {
                self.state.settings.feedback = Some(reason.clone());
            }
            self.state
                .notifications
                .warning(format!("External .{ext} installer"), reason);
            self.invalidate();
            return;
        }

        let mut st = PluginInstallState {
            open: true,
            source_name: source_name.clone(),
            source_path: src.to_path_buf(),
            dest_root: dest_root.clone(),
            stage: PluginInstallStage::Inspecting,
            progress: 0.05,
            status_text: format!("Inspecting {source_name}..."),
            report: None,
            logs: Vec::new(),
            candidate_scroll: 0.0,
            log_top: 0,
            bar_until: None,
        };
        st.push_log(
            LogLevel::Info,
            format!("Starting inspection for {}", src.display()),
        );
        self.state.plugin_install = Some(st);
        self.state
            .notifications
            .info("Plugin Installer", format!("Inspecting {source_name}..."));

        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let src_owned = src.to_path_buf();
        let prefs = self.state.plugdb.prefs.clone();
        let managed = dest_root.or_else(db::managed_plugins_dir);

        let spawned = std::thread::Builder::new()
            .name("haze-plugin-inspect".into())
            .spawn(move || {
                let res = db::inspect_install_source(
                    &src_owned,
                    managed.as_deref(),
                    &prefs,
                    Some(&worker_cancel),
                    &mut |level, text, progress| {
                        let status = Some(text.clone());
                        let _ = tx.send(InstallWorkerMsg::Log {
                            level,
                            text,
                            progress,
                            status,
                        });
                        emit_async_wake();
                    },
                );
                let _ = tx.send(InstallWorkerMsg::Inspected(res));
                emit_async_wake();
            });

        if let Err(e) = spawned {
            let err = format!("Could not start background inspector: {e}");
            if let Some(st) = &mut self.state.plugin_install {
                st.stage = PluginInstallStage::Failed(err.clone());
                st.status_text = "Inspection failed".into();
                st.push_log(LogLevel::Error, err.clone());
                st.bar_until = Some(Instant::now() + Duration::from_secs(4));
            }
            self.state.notifications.error("Inspection failed", err);
        } else {
            self.plugin_install_worker = Some(PluginInstallWorker { rx, cancel });
        }
        self.invalidate();
    }

    /// Confirms installation of all currently selected plugin candidates in the background.
    pub fn confirm_plugin_install(&mut self) {
        let Some(st) = &mut self.state.plugin_install else {
            return;
        };
        if st.stage != PluginInstallStage::Review || self.plugin_install_worker.is_some() {
            return;
        }
        let mut seen = HashSet::new();
        let mut selected = Vec::new();
        let mut skipped = Vec::new();
        if let Some(report) = &st.report {
            for candidate in report
                .candidates
                .iter()
                .filter(|c| c.selected && c.status.is_installable())
            {
                let allowed = match &candidate.relation {
                    db::InstallRelation::NewInstall => true,
                    db::InstallRelation::UpdateAvailable {
                        existing_path,
                        managed_by_haze: true,
                        ..
                    } => existing_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|existing| {
                            candidate
                                .source_path
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .is_some_and(|source| source.eq_ignore_ascii_case(existing))
                        }),
                    _ => false,
                };
                let identity = if candidate.plugin_id.is_empty() {
                    format!(
                        "{}:{}",
                        candidate.vendor.to_lowercase(),
                        candidate.name.to_lowercase()
                    )
                } else {
                    candidate.plugin_id.clone()
                };
                if !allowed || !seen.insert((candidate.format.as_str().to_string(), identity)) {
                    skipped.push(candidate.name.clone());
                    continue;
                }
                let bridge = matches!(
                    candidate.status,
                    db::ValidationStatus::WineBridgeable { .. }
                );
                selected.push((
                    candidate.name.clone(),
                    candidate.source_path.clone(),
                    candidate.format,
                    candidate.arch.clone(),
                    bridge,
                ));
            }
        }
        for name in skipped {
            st.push_log(
                LogLevel::Warning,
                format!(
                    "Skipped {name}: already installed, duplicated, or a different destination."
                ),
            );
        }

        if selected.is_empty() {
            self.state.notifications.warning(
                "Nothing selected",
                "Select at least one valid plugin to install.",
            );
            return;
        }

        let managed_root = match st.dest_root.clone().or_else(db::managed_plugins_dir) {
            Some(root) => root,
            None => {
                let err = "Haze's managed plugin directory is unavailable in this environment"
                    .to_string();
                st.stage = PluginInstallStage::Failed(err.clone());
                st.push_log(LogLevel::Error, err.clone());
                self.state.notifications.error("Install failed", err);
                self.invalidate();
                return;
            }
        };

        st.stage = PluginInstallStage::Installing;
        st.progress = 0.05;
        st.status_text = format!("Installing {} plugin(s) to system...", selected.len());
        st.bar_until = None;
        st.push_log(
            LogLevel::Info,
            format!(
                "Installing {} selected plugin(s) to {}",
                selected.len(),
                managed_root.display()
            ),
        );
        self.state.notifications.upsert_progress(
            INSTALL_NOTIFY_GROUP,
            "Installing plugins",
            format!(
                "Installing {} plugin(s) into Haze managed folder...",
                selected.len()
            ),
            Some(0.05),
            None,
        );

        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let mut prefs_clone = self.state.plugdb.prefs.clone();

        let spawned = std::thread::Builder::new()
            .name("haze-plugin-install".into())
            .spawn(move || {
                let total = selected.len();
                let mut installed_list = Vec::new();
                let mut extra_folders: Vec<PathBuf> = Vec::new();
                let mut verified_count = 0usize;
                let mut failed_count = 0usize;
                let mut cancelled = false;

                for (idx, (name, src_path, format, arch, bridge_via_wine)) in
                    selected.into_iter().enumerate()
                {
                    if worker_cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        break;
                    }
                    let base_frac = idx as f32 / total.max(1) as f32;
                    let step_msg = if bridge_via_wine {
                        format!(
                            "Bridging Windows plugin {name} ({}) via Wine/yabridge [{}/{}]...",
                            format.as_str().to_uppercase(),
                            idx + 1,
                            total
                        )
                    } else {
                        format!(
                            "Copying {name} ({}) [{}/{}]...",
                            format.as_str().to_uppercase(),
                            idx + 1,
                            total
                        )
                    };
                    let _ = tx.send(InstallWorkerMsg::Log {
                        level: LogLevel::Info,
                        text: step_msg,
                        progress: (base_frac + 0.25 / total as f32).clamp(0.05, 0.98),
                        status: Some(format!("Installing {name} ({}/{total})...", idx + 1)),
                    });
                    emit_async_wake();

                    let mut candidate_prefs = prefs_clone.clone();
                    let install_res = if bridge_via_wine {
                        match db::wine_bridge::detect() {
                            Some(env) => {
                                let mut on_bridge_log = |level: LogLevel, text: String| {
                                    let _ = tx.send(InstallWorkerMsg::Log {
                                        level,
                                        text,
                                        progress: (base_frac + 0.45 / total as f32)
                                            .clamp(0.05, 0.98),
                                        status: Some(format!(
                                            "Bridging {name} via yabridge ({}/{total})...",
                                            idx + 1
                                        )),
                                    });
                                    emit_async_wake();
                                };
                                db::wine_bridge::install_and_sync_staged(
                                    &src_path,
                                    format,
                                    &env,
                                    &mut candidate_prefs,
                                    &mut on_bridge_log,
                                )
                                .map(|(installed, bridge)| {
                                    (installed, PendingInstall::Bridge(bridge))
                                })
                            }
                            None => Err(format!(
                                "Wine/yabridge bridge unavailable: {}",
                                db::wine_bridge::missing_tools_hint()
                            )),
                        }
                    } else {
                        db::install_plugin_to_staged(&src_path, &managed_root, &mut candidate_prefs)
                            .map(|(installed, swap)| (installed, PendingInstall::Native(swap)))
                    };

                    match install_res {
                        Ok((inst, mut transaction)) => {
                            let _ = tx.send(InstallWorkerMsg::Log {
                                level: LogLevel::Info,
                                text: format!(
                                    "{} {} -> {}; verifying in isolated scanner...",
                                    if bridge_via_wine { "Bridged" } else { "Copied" },
                                    name,
                                    inst.path.display()
                                ),
                                progress: (base_frac + 0.65 / total as f32).clamp(0.05, 0.98),
                                status: Some(format!("Verifying {name} ({}/{total})...", idx + 1)),
                            });
                            emit_async_wake();

                            let scan = if cfg!(any(test, feature = "test-util")) {
                                Some(crate::plugin_scan::scan_here(&inst.path, inst.format))
                            } else {
                                Some(crate::plugin_scan::scan_in_child_cancellable(
                                    &inst.path,
                                    inst.format,
                                    Some(&worker_cancel),
                                ))
                            };

                            if !scan.as_ref().is_some_and(|s| s.status == db::Status::Ok) {
                                let error = scan.as_ref().map_or_else(
                                    || "Scanner did not return a result".to_string(),
                                    |s| format!("Verification {}: {}", s.status.text(), s.error),
                                );
                                let mut bridge_log = |level, text| {
                                    let _ = tx.send(InstallWorkerMsg::Log {
                                        level,
                                        text,
                                        progress: (base_frac + 0.8 / total as f32)
                                            .clamp(0.05, 0.98),
                                        status: Some(format!("Rolling back {name}...")),
                                    });
                                };
                                let error = match transaction.rollback(&mut bridge_log) {
                                    Ok(()) => format!("{error}; installation rolled back"),
                                    Err(rollback) => {
                                        format!("{error}; rollback failed: {rollback}")
                                    }
                                };
                                failed_count += 1;
                                let _ = tx.send(InstallWorkerMsg::InstallError { name, error });
                                if worker_cancel.load(Ordering::Relaxed) {
                                    cancelled = true;
                                    break;
                                }
                                continue;
                            }
                            if let Err(error) = transaction.commit() {
                                let _ = tx.send(InstallWorkerMsg::Log {
                                    level: LogLevel::Warning,
                                    text: error,
                                    progress: (base_frac + 0.9 / total as f32).clamp(0.05, 0.98),
                                    status: None,
                                });
                            }
                            prefs_clone = candidate_prefs;
                            verified_count += 1;
                            if bridge_via_wine {
                                if let Some(out_dir) =
                                    db::wine_bridge::yabridge_output_dir(inst.format)
                                {
                                    extra_folders.push(out_dir);
                                } else if let Some(parent) = inst.path.parent() {
                                    extra_folders.push(parent.to_path_buf());
                                }
                            }
                            installed_list.push((inst.path.clone(), inst.format, scan.clone()));
                            let _ = tx.send(InstallWorkerMsg::InstalledOne {
                                name,
                                format: inst.format,
                                dest: inst.path,
                                arch,
                                overwritten: inst.overwritten,
                                scan,
                            });
                        }
                        Err(error) => {
                            failed_count += 1;
                            let _ = tx.send(InstallWorkerMsg::InstallError { name, error });
                        }
                    }
                    emit_async_wake();
                }

                let _ = tx.send(InstallWorkerMsg::Done {
                    installed: installed_list,
                    extra_folders,
                    verified_count,
                    failed_count,
                    cancelled,
                });
                emit_async_wake();
            });

        if let Err(e) = spawned {
            let err = format!("Could not start install worker: {e}");
            if let Some(st) = &mut self.state.plugin_install {
                st.stage = PluginInstallStage::Failed(err.clone());
                st.push_log(LogLevel::Error, err.clone());
                st.bar_until = Some(Instant::now() + Duration::from_secs(4));
            }
            self.state.notifications.error("Install failed", err);
        } else {
            self.plugin_install_worker = Some(PluginInstallWorker { rx, cancel });
        }
        self.invalidate();
    }

    pub fn plugin_install_act(&mut self, act: PluginInstallAct) {
        match act {
            PluginInstallAct::CandidatesArea | PluginInstallAct::LogArea => {}
            PluginInstallAct::ToggleCandidate(idx) => {
                if let Some(st) = &mut self.state.plugin_install
                    && st.stage == PluginInstallStage::Review
                    && let Some(report) = &mut st.report
                    && let Some(c) = report.candidates.get_mut(idx)
                    && c.status.is_installable()
                {
                    c.selected = !c.selected;
                }
            }
            PluginInstallAct::SelectAllCompatible => {
                if let Some(st) = &mut self.state.plugin_install
                    && st.stage == PluginInstallStage::Review
                    && let Some(report) = &mut st.report
                {
                    for c in &mut report.candidates {
                        c.selected = c.status.is_recommended();
                    }
                }
            }
            PluginInstallAct::ConfirmInstall => {
                self.confirm_plugin_install();
                return;
            }
            PluginInstallAct::ReopenModal => {
                if let Some(st) = &mut self.state.plugin_install {
                    st.open = true;
                }
            }
            PluginInstallAct::Backdrop => {
                if let Some(st) = &mut self.state.plugin_install {
                    if st.stage.is_busy() {
                        // Minimize modal while keeping bottom loading bar active.
                        st.open = false;
                    } else {
                        self.state.plugin_install = None;
                    }
                }
            }
            PluginInstallAct::CancelOrClose => {
                if let Some(w) = &self.plugin_install_worker {
                    w.cancel.store(true, Ordering::Relaxed);
                    if let Some(st) = &mut self.state.plugin_install {
                        st.status_text = "Cancelling installation...".into();
                        st.push_log(LogLevel::Warning, "Cancellation requested...");
                    }
                } else {
                    self.state.plugin_install = None;
                }
            }
        }
        self.invalidate();
    }

    pub fn plugin_install_tick(&mut self) {
        // Auto-hide bottom bar after completion TTL when modal itself is closed.
        if let Some(st) = &mut self.state.plugin_install
            && let Some(until) = st.bar_until
            && Instant::now() >= until
        {
            st.bar_until = None;
            if !st.open {
                self.state.plugin_install = None;
            }
            self.invalidate();
        }

        let Some(worker) = &self.plugin_install_worker else {
            return;
        };
        let mut msgs = Vec::new();
        while let Ok(m) = worker.rx.try_recv() {
            msgs.push(m);
        }
        if msgs.is_empty() {
            return;
        }

        let mut finish_worker = false;
        let mut trigger_scan = false;

        for msg in msgs {
            match msg {
                InstallWorkerMsg::Log {
                    level,
                    text,
                    progress,
                    status,
                } => {
                    if let Some(st) = &mut self.state.plugin_install {
                        st.progress = progress.clamp(0.0, 1.0);
                        if let Some(s) = status {
                            st.status_text = s;
                        }
                        st.push_log(level, text);
                    }
                }
                InstallWorkerMsg::Inspected(res) => {
                    finish_worker = true;
                    match res {
                        Ok(report) => {
                            let valid = report
                                .candidates
                                .iter()
                                .filter(|c| c.status.is_recommended())
                                .count();
                            let total = report.candidates.len();
                            let blocked = report
                                .candidates
                                .iter()
                                .filter(|c| {
                                    matches!(c.status, db::ValidationStatus::Blocked { .. })
                                })
                                .count();

                            let mut details_lines = Vec::new();
                            for w in &report.warnings {
                                details_lines.push(format!("Warning: {w}"));
                            }
                            if blocked > 0 {
                                details_lines.push(format!(
                                    "{blocked} suspicious/invalid candidate(s) blocked."
                                ));
                            }
                            let runtime_failed = report
                                .candidates
                                .iter()
                                .filter(|c| {
                                    matches!(c.status, db::ValidationStatus::RuntimeFailed { .. })
                                })
                                .count();
                            if runtime_failed > 0 {
                                details_lines
                                    .push(format!("{runtime_failed} candidate(s) failed isolated runtime validation."));
                            }
                            let details =
                                (!details_lines.is_empty()).then(|| details_lines.join("\n"));

                            let bridged = report
                                .candidates
                                .iter()
                                .filter(|c| {
                                    matches!(c.status, db::ValidationStatus::WineBridgeable { .. })
                                })
                                .count();
                            if valid > 0 {
                                let ready_msg = if bridged > 0 {
                                    format!(
                                        "{valid} plugin(s) ready ({bridged} via Wine/yabridge) of {total} candidate(s)"
                                    )
                                } else {
                                    format!("{valid} verified plugin(s) of {total} candidate(s)")
                                };
                                self.state.notifications.finish_progress(
                                    INSTALL_NOTIFY_GROUP,
                                    if blocked > 0 || !report.warnings.is_empty() {
                                        NotificationKind::Warning
                                    } else {
                                        NotificationKind::Info
                                    },
                                    "Ready to install",
                                    ready_msg,
                                    details,
                                );
                            } else {
                                self.state.notifications.finish_progress(
                                    INSTALL_NOTIFY_GROUP,
                                    NotificationKind::Warning,
                                    "No verified plugins",
                                    "No compatible runtime-verified plugins found for this system.",
                                    details,
                                );
                            }

                            if let Some(st) = &mut self.state.plugin_install {
                                st.progress = 1.0;
                                st.stage = PluginInstallStage::Review;
                                st.status_text =
                                    format!("{valid} valid plugin(s) ready to install");
                                st.report = Some(report);
                            }
                        }
                        Err(err) => {
                            self.state.message = Some(err.clone());
                            if self.state.settings.open {
                                self.state.settings.feedback = Some(err.clone());
                            }
                            self.state.notifications.finish_progress(
                                INSTALL_NOTIFY_GROUP,
                                NotificationKind::Error,
                                "Plugin inspection failed",
                                "Could not validate package",
                                Some(err.clone()),
                            );
                            if let Some(st) = &mut self.state.plugin_install {
                                st.progress = 1.0;
                                st.stage = PluginInstallStage::Failed(err.clone());
                                st.status_text = "Inspection failed".into();
                                st.push_log(LogLevel::Error, err);
                                st.bar_until = Some(Instant::now() + Duration::from_secs(4));
                            }
                        }
                    }
                }
                InstallWorkerMsg::InstalledOne {
                    name,
                    format,
                    dest,
                    arch,
                    overwritten,
                    scan,
                } => {
                    let action = if overwritten { "Updated" } else { "Installed" };
                    let fmt_label = db::format_label(format);
                    let (log_level, log_msg) = match &scan {
                        Some(sc) if sc.status == db::Status::Ok => {
                            let count = sc.plugins.len();
                            (
                                LogLevel::Success,
                                format!(
                                    "{action} {name} ({fmt_label}, {arch}) -> {} [Verified: {count} plugin(s)]",
                                    dest.display()
                                ),
                            )
                        }
                        Some(sc) if !sc.error.is_empty() => (
                            LogLevel::Warning,
                            format!(
                                "{action} {name} ({fmt_label}, {arch}) -> {} [Validation failed: {}]",
                                dest.display(),
                                sc.error
                            ),
                        ),
                        _ => (
                            LogLevel::Warning,
                            format!(
                                "{action} {name} ({fmt_label}, {arch}) -> {} [Runtime validation not completed]",
                                dest.display()
                            ),
                        ),
                    };
                    let progress = self.state.plugin_install.as_ref().map(|st| st.progress);
                    if let Some(st) = &mut self.state.plugin_install {
                        st.push_log(log_level, log_msg.clone());
                    }
                    self.state.notifications.upsert_progress(
                        INSTALL_NOTIFY_GROUP,
                        "Installing plugins",
                        format!("{action} {name} ({fmt_label})"),
                        progress,
                        Some(log_msg),
                    );
                }
                InstallWorkerMsg::InstallError { name, error } => {
                    let progress = self.state.plugin_install.as_ref().map(|st| st.progress);
                    if let Some(st) = &mut self.state.plugin_install {
                        st.push_log(
                            LogLevel::Error,
                            format!("Failed installing {name}: {error}"),
                        );
                    }
                    self.state.notifications.upsert_progress(
                        INSTALL_NOTIFY_GROUP,
                        "Installing plugins",
                        format!("Failed: {name}"),
                        progress,
                        Some(error),
                    );
                }
                InstallWorkerMsg::Done {
                    installed,
                    extra_folders,
                    verified_count,
                    failed_count,
                    cancelled,
                } => {
                    finish_worker = true;
                    let installed_count = installed.len();
                    let managed_root = self
                        .state
                        .plugin_install
                        .as_ref()
                        .and_then(|s| s.dest_root.clone())
                        .or_else(db::managed_plugins_dir);

                    if let Some(root) = &managed_root {
                        self.state.plugdb.prefs.add_folder(root);
                    }
                    for dir in &extra_folders {
                        self.state.plugdb.prefs.add_folder(dir);
                    }
                    for (dest, fmt, scan) in &installed {
                        self.state.plugdb.prefs.mark_managed(dest);
                        if let Some(sc) = scan
                            && sc.status == db::Status::Ok
                        {
                            self.state
                                .plugdb
                                .prefs
                                .unquarantine(&dest.to_string_lossy());
                            db::merge_scanned_into_cache(dest, *fmt, sc);
                        }
                    }

                    if installed_count > 0 {
                        if let Some(fresh) = db::Cache::load() {
                            self.state.plugdb.cache = fresh;
                        }
                        self.state.session.plugins.merge(&self.state.plugdb.cache);
                        self.prefs_changed();
                        trigger_scan = true;
                    }

                    let summary = if cancelled {
                        format!(
                            "Installation cancelled ({installed_count} installed before cancel)"
                        )
                    } else if failed_count == 0 {
                        format!(
                            "Installed {installed_count} plugin(s) ({verified_count} verified in isolated scanner)"
                        )
                    } else {
                        format!("Installed {installed_count} plugin(s), {failed_count} failed")
                    };

                    self.state.message = Some(summary.clone());
                    if self.state.settings.open {
                        self.state.settings.feedback = Some(summary.clone());
                    }

                    let details = self.state.plugin_install.as_ref().map(|st| {
                        st.logs
                            .iter()
                            .rev()
                            .take(3)
                            .map(|l| l.message.as_str())
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .collect::<Vec<_>>()
                            .join("\n")
                    });
                    if cancelled {
                        self.state.notifications.finish_progress(
                            INSTALL_NOTIFY_GROUP,
                            NotificationKind::Warning,
                            "Install cancelled",
                            summary.clone(),
                            details,
                        );
                    } else if failed_count == 0
                        && installed_count > 0
                        && verified_count == installed_count
                    {
                        self.state.notifications.finish_progress(
                            INSTALL_NOTIFY_GROUP,
                            NotificationKind::Success,
                            "Plugins installed",
                            summary.clone(),
                            details,
                        );
                    } else if failed_count == 0 && installed_count > 0 {
                        self.state.notifications.finish_progress(
                            INSTALL_NOTIFY_GROUP,
                            NotificationKind::Warning,
                            "Installed with warnings",
                            summary.clone(),
                            details,
                        );
                    } else {
                        self.state.notifications.finish_progress(
                            INSTALL_NOTIFY_GROUP,
                            NotificationKind::Error,
                            "Installation finished with errors",
                            summary.clone(),
                            details,
                        );
                    }

                    if let Some(st) = &mut self.state.plugin_install {
                        st.progress = 1.0;
                        st.status_text = summary.clone();
                        st.stage = if cancelled {
                            PluginInstallStage::Failed(summary)
                        } else {
                            PluginInstallStage::Completed {
                                installed: installed_count,
                                verified: verified_count,
                                failed: failed_count,
                            }
                        };
                        st.bar_until = Some(Instant::now() + Duration::from_secs(4));
                    }
                }
            }
        }

        if finish_worker {
            self.plugin_install_worker = None;
        }
        if trigger_scan {
            self.start_scan(Mode::Changed);
        }
        self.invalidate();
    }
}
