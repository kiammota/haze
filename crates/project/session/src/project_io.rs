// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Opening and saving, the session's half: a project file read into the session, and the project as playback and the
//! hosted plugins have it written to a file. The interface adds what is its own (the views, Haze's state, the
//! time spent: `App::open`, `App::write_project`).

use model::Project;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::session::Session;
pub use hz::{ProjectIdentity, TargetIdentity};

/// Adopts the identity of a successfully committed HZ save without changing runtime asset paths.
pub fn adopt_project_identity(session: &mut Session, identity: Option<ProjectIdentity>) {
    if let Some(identity) = identity {
        std::sync::Arc::make_mut(&mut session.hz_metadata).project_identity = Some(identity);
    }
}

/// Adopts the identity of the exact HZ file opened or committed.
pub fn adopt_disk_identity(session: &mut Session, identity: Option<TargetIdentity>) {
    session.disk_identity = identity;
}

/// Only project loading and saving may construct this permit.
pub(crate) struct ProjectIoWrite(());
const PROJECT_IO_WRITE: ProjectIoWrite = ProjectIoWrite(());

/// FLP bytes kept for parsing; larger projects are refused before allocating the read buffer.
pub const MAX_PROJECT_FILE_BYTES: u64 = 64 * 1024 * 1024;

fn project_size_exceeds_limit(size: u64) -> bool {
    size > MAX_PROJECT_FILE_BYTES
}

/// Sampler channels keep their sample and settings in Haze Sampler: copied to the channel so the FLP stores them.
pub fn store_samplers(ses: &mut Session) {
    crate::control::host::host_commands(ses);
    ses.plugins
        .sync_sampler_models(&ses.settings, &ses.project.channels);
    store_samplers_in(
        ses.project.for_project_io(&PROJECT_IO_WRITE),
        &ses.settings,
        &ses.plugins,
        &ses.hosted_rows,
    );
}

fn store_samplers_in(
    project: &mut Project,
    settings: &crate::settings_file::SettingsStore,
    plugins: &crate::plugins::Plugins,
    hosted_rows: &[usize],
) {
    for &row in hosted_rows {
        if project
            .channels
            .get(row)
            .is_some_and(|c| c.kind.is_sampler())
        {
            let lemon = plugins
                .descriptor(row)
                .is_some_and(|d| d.name == crate::plugins::HAZE_SAMPLER);
            if lemon && let Some(st) = plugins.state(row) {
                crate::plugins::store_sampler(settings, &mut project.channels[row], &st);
            }
            if let Some(p) = plugins.sampler_path(row) {
                // A placeholder path that still names the same file is kept as the project wrote it.
                let ch = &mut project.channels[row];
                if ch
                    .sample_path
                    .as_deref()
                    .is_some_and(|old| crate::plugins::resolve_sample(settings, old) == p)
                {
                    continue;
                }
                // An empty path: the sample was taken out (spec: flp/events/channels.md "Loop points (event 251)").
                if !p.is_empty() {
                    ch.sample_path = Some(p);
                } else if ch.sample_path.is_some() {
                    ch.clear_sample();
                }
            }
        }
    }
}

/// Store live container members before an edit, so the undo and save retain their current states.
pub(crate) fn store_container_members(ses: &mut Session) {
    crate::container::store_members(ses.project.for_project_io(&PROJECT_IO_WRITE), &ses.plugins);
}

/// The built-in recreations write their settings into the model as the file's own plugin state: HazEQ as the
/// parametric EQ, HazeWave as Edison, retained FL effect recreations into their slots, and Lemon Trio into its channels.
pub fn store_builtin_states(ses: &mut Session) {
    store_builtin_states_in(
        ses.project.for_project_io(&PROJECT_IO_WRITE),
        &ses.settings,
        &ses.plugins,
    );
}

fn store_builtin_states_in(
    project: &mut Project,
    settings: &crate::settings_file::SettingsStore,
    plugins: &crate::plugins::Plugins,
) {
    use crate::plugins::{EDISON_FILE_NAME, EQ_FILE_NAME};
    for key in plugins
        .hosted
        .keys()
        .copied()
        .filter(|&k| k >= crate::plugins::FX_KEY)
        .collect::<Vec<_>>()
    {
        let Some((t, k)) = crate::plugins::fx_of(key) else {
            continue;
        };
        let Some(slot) = project
            .mixer
            .iter_mut()
            .find(|m| m.index == t)
            .and_then(|m| m.slots.get_mut(usize::from(k))?.as_mut())
        else {
            continue;
        };
        let st = match slot.name.as_str() {
            EQ_FILE_NAME => plugins.eq_file_state(key),
            EDISON_FILE_NAME => plugins.edison_file_state(key),
            file => plugins.recreation_file_state(key, file),
        };
        if let Some(st) = st {
            slot.state = st;
        }
    }
    crate::osc3::store(settings, project, plugins);
    crate::citrus::store(project, plugins);
    crate::smith::store(project, plugins);
    crate::slicer::store(project, plugins);
    crate::drums::store(project, plugins);
    crate::soundfont::store(project, plugins);
}

#[derive(Clone)]
pub struct SaveSnapshot {
    pub revision: u64,
    pub target: PathBuf,
    pub previous_hz: Option<PathBuf>,
    pub backup_dir: Option<PathBuf>,
    pub target_identity: Option<hz::TargetIdentity>,
    pub project_identity: Option<hz::ProjectIdentity>,
    pub hz_metadata: std::sync::Arc<hz::HazeMetadata>,
    pub project: model::Project,
    pub file: Option<flp::FlpFile>,
    pub extra: Vec<flp::Event>,
    pub asset_paths: Vec<(String, PathBuf)>,
}

/// Ordinary saves keep the project identity. Save As creates a new lineage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveMode {
    Save,
    SaveAs,
    SelfContained,
}

fn self_contained(metadata: &hz::HazeMetadata) -> bool {
    metadata.entries.iter().any(|entry| {
        entry.name == hz::SELF_CONTAINED_METADATA && entry.value.as_bool() == Some(true)
    })
}

fn mark_self_contained(metadata: &mut hz::HazeMetadata) {
    if !self_contained(metadata) {
        metadata
            .entries
            .retain(|entry| entry.name != hz::SELF_CONTAINED_METADATA);
        metadata.entries.push(hz::MetadataEntry {
            name: hz::SELF_CONTAINED_METADATA.into(),
            value: serde_json::Value::Bool(true),
        });
    }
}

fn project_identity(
    session: &Session,
    target: &Path,
    mode: SaveMode,
) -> Result<Option<hz::ProjectIdentity>, String> {
    if !crate::project_files::is_hz(target) {
        return Ok(None);
    }
    let identity = match (session.hz_metadata.project_identity.as_ref(), mode) {
        (Some(identity), SaveMode::Save) => identity.next_revision()?,
        (Some(identity), SaveMode::SaveAs | SaveMode::SelfContained) => identity.derived(),
        (None, _) => hz::ProjectIdentity::new(),
    };
    Ok(Some(identity))
}

fn check_target(path: &Path, expected: Option<hz::TargetIdentity>) -> Result<(), String> {
    if hz::target_identity(path)? != expected {
        return Err(format!(
            "Project destination changed externally: {}. Use Save As to choose the file again.",
            path.display()
        ));
    }
    Ok(())
}

/// Protect a project that changed since it was opened or last saved. An explicit
/// Save As may choose an existing destination and uses its current identity.
fn save_target_identity(
    session: &Session,
    target: &Path,
    mode: SaveMode,
) -> Result<Option<TargetIdentity>, String> {
    let current = hz::target_identity(target)?;
    if mode == SaveMode::Save && crate::project_files::is_hz(target) {
        if session
            .disk_identity
            .is_some_and(|known| Some(known) != current)
        {
            return Err(format!(
                "Project destination changed externally: {}. Use Save As to choose a file.",
                target.display()
            ));
        }
        if session.path.as_deref() == Some(target)
            && session.disk_identity.is_none()
            && current.is_some()
        {
            return Err(format!(
                "Project destination identity is unavailable: {}. Use Save As to choose a file.",
                target.display()
            ));
        }
    }
    Ok(current)
}

/// Imported FLP files are sources. Saving must choose another destination.
fn protect_import_source(session: &Session, target: &Path) -> Result<(), String> {
    if is_hz_backup(target) {
        return Err(
            "Project backups cannot be overwritten. Use Save As to choose an HZ file.".into(),
        );
    }
    let Some(source) = session.imported_flp.as_deref() else {
        return Ok(());
    };
    let same_path = source == target
        || std::fs::canonicalize(source)
            .ok()
            .zip(std::fs::canonicalize(target).ok())
            .is_some_and(|(a, b)| a == b);
    if same_path {
        Err("The imported FLP cannot be overwritten. Use Save As to choose an HZ file.".into())
    } else {
        Ok(())
    }
}

/// Captures a coherent save snapshot on the UI thread. Serialization, compression, hashing and disk I/O run outside.
pub fn prepare_save_snapshot(
    ses: &mut Session,
    target: &Path,
    revision: u64,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
) -> Result<SaveSnapshot, String> {
    let mode = if ses.path.as_deref() == Some(target) {
        SaveMode::Save
    } else {
        SaveMode::SaveAs
    };
    prepare_save_snapshot_with_mode(ses, target, revision, extra, edit, mode)
}

/// Captures a snapshot for an explicit Save or Save As action.
pub fn prepare_save_snapshot_with_mode(
    ses: &mut Session,
    target: &Path,
    revision: u64,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
    mode: SaveMode,
) -> Result<SaveSnapshot, String> {
    prepare_snapshot(ses, target, revision, extra, edit, mode, false)
}

pub(crate) fn prepare_recovery_snapshot(
    ses: &mut Session,
    target: &Path,
    revision: u64,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
) -> Result<SaveSnapshot, String> {
    prepare_snapshot(ses, target, revision, extra, edit, SaveMode::SaveAs, true)
}

fn prepare_snapshot(
    ses: &mut Session,
    target: &Path,
    revision: u64,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
    mode: SaveMode,
    cached: bool,
) -> Result<SaveSnapshot, String> {
    protect_import_source(ses, target)?;
    hazelog::info!(
        "Project Save snapshot start target={} revision={}",
        target.display(),
        revision
    );
    // Commands may have been applied to the project just before Save, with plugin edits still queued.
    crate::control::host::host_commands(ses);
    let tempo = ses.tempo();
    ses.plugins
        .sync_sampler_models(&ses.settings, &ses.project.channels);

    let mut project = ses.project.clone();
    store_samplers_in(&mut project, &ses.settings, &ses.plugins, &ses.hosted_rows);
    store_builtin_states_in(&mut project, &ses.settings, &ses.plugins);
    project.tempo = Some(tempo);
    project.song_mode.get_or_insert(false);
    crate::edit::rack::as_saved(&mut project);
    if cached {
        crate::project_plugins::store_hosted_cached(&mut project, &ses.plugins);
    } else {
        crate::project_plugins::store_hosted_for_save(&mut project, &ses.plugins)?;
    }
    edit(&mut project);

    let mut metadata = (*ses.hz_metadata).clone();
    if crate::project_files::is_hz(target) {
        if mode == SaveMode::SelfContained {
            mark_self_contained(&mut metadata);
        }
        crate::project_assets::for_save(&mut project, &mut metadata);
    }
    let file = ses.file.clone();
    let target_identity = save_target_identity(ses, target, mode)?;
    let backup_dir =
        target_identity.and_then(|_| crate::data_folder::backup_folder(ses, Some(target)));
    let project_identity = project_identity(ses, target, mode)?;
    let asset_paths = save_asset_paths(&ses.settings, &project, &metadata);

    Ok(SaveSnapshot {
        revision,
        target: target.to_path_buf(),
        previous_hz: ses
            .path
            .as_deref()
            .filter(|path| is_hz_archive(path))
            .map(Path::to_path_buf),
        backup_dir,
        target_identity,
        project_identity,
        hz_metadata: std::sync::Arc::new(metadata),
        project,
        file,
        extra,
        asset_paths,
    })
}

/// Executes a snapshot entirely outside the UI thread.
pub fn execute_save_snapshot(snapshot: SaveSnapshot) -> Result<u64, String> {
    execute_save_snapshot_cancelled(snapshot, || false)
}

/// Executes a snapshot outside the UI thread. Cancellation before the destination's atomic replacement leaves it intact.
/// Once the replacement succeeds, the save is reported as successful even if cancellation arrives afterward.
pub fn execute_save_snapshot_cancelled(
    snapshot: SaveSnapshot,
    cancelled: impl Fn() -> bool,
) -> Result<u64, String> {
    execute_save_snapshot_with_progress(snapshot, cancelled, |_| {})
}

/// Coarse stages of a save running outside the interface thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveStage {
    Serializing,
    ReadingAssets,
    Writing,
}

/// The size, updated container/metadata, and exact installed file identity of a successful save.
#[derive(Debug)]
pub struct SavedProject {
    pub bytes: u64,
    pub target_identity: Option<TargetIdentity>,
    pub file: flp::FlpFile,
    pub hz_metadata: std::sync::Arc<hz::HazeMetadata>,
    pub project: Box<model::Project>,
}

/// Adopts the file, origin markers, metadata, and plugin states produced by an asynchronous background save
/// without discarding concurrent live edits made while the save ran.
pub fn adopt_async_save(ses: &mut Session, saved: SavedProject, unchanged: bool) {
    adopt_disk_identity(ses, saved.target_identity);
    ses.hz_metadata = saved.hz_metadata;
    ses.file = Some(saved.file);
    let ch_origins: std::collections::HashMap<u32, u16> = saved
        .project
        .channels
        .iter()
        .enumerate()
        .filter(|(_, c)| c.id != model::Id::NONE)
        .map(|(i, c)| (c.id.0, i as u16))
        .collect();
    let mix_origins: std::collections::HashMap<u32, u16> = saved
        .project
        .mixer
        .iter()
        .enumerate()
        .filter(|(_, m)| m.id != model::Id::NONE)
        .map(|(i, m)| (m.id.0, i as u16))
        .collect();
    let exact_channels = ses.project.channels.len() == saved.project.channels.len()
        && ses
            .project
            .channels
            .iter()
            .zip(&saved.project.channels)
            .all(|(a, b)| a.id == b.id);
    let exact_mixer = ses.project.mixer.len() == saved.project.mixer.len()
        && ses
            .project
            .mixer
            .iter()
            .zip(&saved.project.mixer)
            .all(|(a, b)| a.id == b.id);
    ses.project.write_for_project_io(&PROJECT_IO_WRITE, |p| {
        let mut modified = false;
        for (i, c) in p.channels.iter_mut().enumerate() {
            let next = if c.id != model::Id::NONE {
                ch_origins.get(&c.id.0).copied()
            } else if exact_channels {
                Some(i as u16)
            } else {
                None
            };
            if c.rack.origin != next {
                c.rack.origin = next;
                modified = true;
            }
        }
        for (i, m) in p.mixer.iter_mut().enumerate() {
            let next = if m.id != model::Id::NONE {
                mix_origins.get(&m.id.0).copied()
            } else if exact_mixer {
                Some(i as u16)
            } else {
                None
            };
            if m.origin != next {
                m.origin = next;
                modified = true;
            }
        }
        modified
    });
    if unchanged && exact_channels && exact_mixer {
        crate::project_plugins::adopt_saved(
            ses.project.for_project_io(&PROJECT_IO_WRITE),
            &saved.project,
        );
    }
}

/// Executes a cancellable save, reporting each stage before its work begins.
pub fn execute_save_snapshot_with_progress(
    snapshot: SaveSnapshot,
    cancelled: impl Fn() -> bool,
    progress: impl Fn(SaveStage),
) -> Result<u64, String> {
    execute_save_snapshot_tracked(snapshot, cancelled, progress).map(|saved| saved.bytes)
}

/// Executes a save and returns the identity captured before atomic replacement.
pub fn execute_save_snapshot_tracked(
    snapshot: SaveSnapshot,
    cancelled: impl Fn() -> bool,
    progress: impl Fn(SaveStage),
) -> Result<SavedProject, String> {
    save_not_cancelled(&cancelled)?;
    progress(SaveStage::Serializing);
    hazelog::info!(
        "Project Save worker execute target={} existed={}",
        snapshot.target.display(),
        snapshot.target_identity.is_some()
    );
    check_target(&snapshot.target, snapshot.target_identity)?;
    let mut project = snapshot.project;
    // Keep the original source even when it has no playlist. FLP apply adds a
    // missing playlist after restructuring channels, preserving opaque events.
    let source = snapshot.file;
    save_not_cancelled(&cancelled)?;
    if project.arrangements.is_empty() {
        project
            .arrangements
            .push(flp::project::default_arrangement());
    }
    if source.is_none() {
        // A newly created file already stores blocks in model order.
        settle_origins(&mut project);
    }
    let mut file = if let Some(file) = source {
        file
    } else {
        flp::project::create(&project).map_err(|error| error.to_string())?
    };
    save_not_cancelled(&cancelled)?;
    if crate::project_files::is_hz(&snapshot.target) {
        flp::project::apply_native(&project, &mut file)
    } else {
        flp::project::apply(&project, &mut file)
    }
    .map_err(|error| error.to_string())?;
    save_not_cancelled(&cancelled)?;
    lemon_or_flp(&mut file, &snapshot.target, snapshot.extra).map_err(|error| error.to_string())?;
    let bytes = file.to_bytes().map_err(|error| error.to_string())?;
    save_not_cancelled(&cancelled)?;
    crate::backup::keep_overwritten_checked(
        &snapshot.target,
        snapshot.backup_dir.as_deref(),
        snapshot.target_identity,
        &cancelled,
    )?;
    if crate::project_files::is_hz(&snapshot.target) {
        let plugin_states = hz_plugin_states(&project);
        progress(SaveStage::ReadingAssets);
        let mut metadata = snapshot.hz_metadata;
        let assets = load_hz_assets_with_recovery(
            &snapshot.asset_paths,
            snapshot.previous_hz.as_deref(),
            std::sync::Arc::make_mut(&mut metadata),
            &cancelled,
        )?;
        save_not_cancelled(&cancelled)?;
        progress(SaveStage::Writing);
        check_target(&snapshot.target, snapshot.target_identity)?;
        hazelog::info!(
            "Project Save HZ writer start target={} flp_bytes={}",
            snapshot.target.display(),
            bytes.len()
        );
        let identity = snapshot
            .project_identity
            .as_ref()
            .ok_or_else(|| "Missing HZ project identity".to_string())?;
        let result = hz::write_atomic_complete_with_identity_checked(
            &snapshot.target,
            crate::version::VERSION,
            identity,
            project.ppq,
            project.tempo,
            &bytes,
            &plugin_states,
            &assets,
            &hz_compact_patterns(&project),
            &hz_compact_automations(&project),
            &metadata,
            &cancelled,
            snapshot.target_identity,
        );
        match result {
            Ok(metrics) => {
                let size = std::fs::metadata(&snapshot.target)
                    .ok()
                    .map_or(bytes.len() as u64, |metadata| metadata.len());
                hazelog::info!(
                    "Project Save HZ writer success target={} size={}",
                    snapshot.target.display(),
                    size
                );
                Ok(SavedProject {
                    bytes: size,
                    target_identity: metrics.target_identity,
                    file,
                    hz_metadata: metadata,
                    project: Box::new(project),
                })
            }
            Err(error) => {
                hazelog::error!(
                    "Project Save HZ writer failed target={} error={}",
                    snapshot.target.display(),
                    error
                );
                Err(error)
            }
        }
    } else {
        progress(SaveStage::Writing);
        crate::replace_file::replace_checked(&snapshot.target, &bytes, &cancelled, || {
            check_target(&snapshot.target, snapshot.target_identity).map_err(std::io::Error::other)
        })
        .map(|_| SavedProject {
            bytes: bytes.len() as u64,
            target_identity: None,
            file,
            hz_metadata: snapshot.hz_metadata,
            project: Box::new(project),
        })
        .map_err(|error| error.to_string())
    }
}

fn save_not_cancelled(cancelled: &impl Fn() -> bool) -> Result<(), String> {
    if cancelled() {
        Err("Project saving cancelled".into())
    } else {
        Ok(())
    }
}

/// Writes the project to `target`; `before` is the project before the interface stored its part, `extra` Lemon
/// Studio's own events (`haze_state::events`) and `edit` the interface's change to the copy written. Returns the size
/// written, or why not, and what the status bar says.
pub fn write_in(
    ses: &mut Session,
    target: &Path,
    before: model::Project,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
) -> (Result<u64, String>, String) {
    let mode = if ses.path.as_deref() == Some(target) {
        SaveMode::Save
    } else {
        SaveMode::SaveAs
    };
    write_in_with_mode(ses, target, before, extra, edit, mode)
}

/// Synchronous writer with an explicit Save or Save As action.
pub fn write_in_with_mode(
    ses: &mut Session,
    target: &Path,
    before: model::Project,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
    mode: SaveMode,
) -> (Result<u64, String>, String) {
    if let Err(error) = protect_import_source(ses, target) {
        return (Err(error.clone()), format!("Save failed: {error}"));
    }
    let identity = match project_identity(ses, target, mode) {
        Ok(identity) => identity,
        Err(error) => return (Err(error.clone()), format!("Save failed: {error}")),
    };
    let expected = match save_target_identity(ses, target, mode) {
        Ok(expected) => expected,
        Err(error) => return (Err(error.clone()), format!("Save failed: {error}")),
    };
    let backup_dir = expected.and_then(|_| crate::data_folder::backup_folder(ses, Some(target)));
    store_builtin_states(ses);
    let tempo = ses.tempo();
    ses.project
        .write_for_project_io(&PROJECT_IO_WRITE, |p| p.tempo.replace(tempo) != Some(tempo));
    // Kept as the project says, or pattern mode, as a new project's (an unsaved change of none).
    ses.project.write_for_project_io(&PROJECT_IO_WRITE, |p| {
        let unset = p.song_mode.is_none();
        p.song_mode.get_or_insert(false);
        unset
    });
    if ses.project != before {
        ses.dirty = true;
    }
    // Existing files are patched in place, including files without a playlist.
    // FLP apply adds the missing playlist and mixer without discarding source events.
    let mut file = if ses.file.is_none() {
        // The new file's blocks are the model's channels and mixer tracks in order.
        crate::project_io::settle_origins(ses.project.for_project_io(&PROJECT_IO_WRITE));
        // FL's files always have a playlist, and the mixer is stored after it (spec: flp/events/mixer.md).
        if ses.project.arrangements.is_empty() {
            ses.project
                .for_project_io(&PROJECT_IO_WRITE)
                .arrangements
                .push(flp::project::default_arrangement());
        }
        let mut first = ses.project.clone();
        crate::edit::rack::as_saved(&mut first);
        crate::project_plugins::store_hosted(&mut first, &ses.plugins);
        match flp::project::create(&first) {
            Ok(f) => f,
            Err(e) => return (Err(e.to_string()), format!("Save failed: {e}")),
        }
    } else {
        ses.file.clone().expect("checked")
    };
    // Deleted, cloned and moved channels are written by `apply` (flp `restructure`); it edits a copy so a failed
    // save leaves the loaded file as it was.
    let mut lost = flp::project::unsaved_parts(&ses.project, &file);
    // An FLP file has no place for an audio clip's own pitch, pan and reverse (a `.lemon` file's event 204 does).
    if crate::project_files::is_flp(target) && crate::clip_reverse::used(&ses.project) {
        lost.push("audio clip pitch, pan and reverse");
    }
    if crate::project_files::is_flp(target) && crate::clip_precision::used(&ses.project) {
        lost.push("fractional audio clip positions");
    }
    // Hosted CLAP / VST3 plugins are written as wrapped plugins with their current state (spec: flp/events/plugins.md).
    let mut proj = ses.project.clone();
    crate::edit::rack::as_saved(&mut proj);
    crate::project_plugins::store_hosted(&mut proj, &ses.plugins);
    edit(&mut proj);
    let mut metadata = (*ses.hz_metadata).clone();
    if crate::project_files::is_hz(target) {
        if mode == SaveMode::SelfContained {
            mark_self_contained(&mut metadata);
        }
        crate::project_assets::for_save(&mut proj, &mut metadata);
    }
    let mut committed_identity = None;
    // Added mixer tracks are written before the hidden last track (spec: flp/events/mixer.md "Adding tracks").
    let applied = if crate::project_files::is_hz(target) {
        flp::project::apply_native(&proj, &mut file)
    } else {
        flp::project::apply(&proj, &mut file)
    };
    let result = applied
        .map_err(|e| e.to_string())
        .and_then(|()| crate::project_io::lemon_or_flp(&mut file, target, extra))
        .and_then(|()| file.to_bytes().map_err(|e| e.to_string()))
        .and_then(|b| {
            crate::backup::keep_overwritten_checked(
                target,
                backup_dir.as_deref(),
                expected,
                &|| false,
            )?;
            if crate::project_files::is_hz(target) {
                let plugin_states = hz_plugin_states(&proj);
                let paths = save_asset_paths(&ses.settings, &proj, &metadata);
                let assets = load_hz_assets_with_recovery(
                    &paths,
                    ses.path
                        .as_deref()
                        .filter(|path| crate::project_files::is_hz(path)),
                    &mut metadata,
                    &|| false,
                )?;
                hz::write_atomic_complete_with_identity_checked(
                    target,
                    crate::version::VERSION,
                    identity
                        .as_ref()
                        .ok_or_else(|| "Missing HZ project identity".to_string())?,
                    proj.ppq,
                    proj.tempo,
                    &b,
                    &plugin_states,
                    &assets,
                    &hz_compact_patterns(&proj),
                    &hz_compact_automations(&proj),
                    &metadata,
                    || false,
                    expected,
                )
                .map(|metrics| {
                    committed_identity = metrics.target_identity;
                    std::fs::metadata(target)
                        .ok()
                        .map_or(b.len() as u64, |m| m.len())
                })
                .map_err(|e| e.to_string())
            } else {
                crate::replace_file::replace_checked(
                    target,
                    &b,
                    || false,
                    || check_target(target, expected).map_err(std::io::Error::other),
                )
                .map(|()| b.len() as u64)
                .map_err(|e| e.to_string())
            }
        });
    let message = match &result {
        Ok(_) if lost.is_empty() => format!("Saved {}", target.display()),
        Ok(_) => format!(
            "Saved {} (not stored yet: {})",
            target.display(),
            lost.join(", ")
        ),
        Err(e) => format!("Save failed: {e}"),
    };
    if result.is_ok() {
        adopt_disk_identity(ses, committed_identity);
        if crate::project_files::is_hz(target) {
            ses.hz_metadata = std::sync::Arc::new(metadata);
        }
        if let Some(identity) = identity {
            std::sync::Arc::make_mut(&mut ses.hz_metadata).project_identity = Some(identity);
        }
        // The saved file now holds the channels and mixer tracks in model order, and the plugins as written.
        crate::project_io::settle_origins(ses.project.for_project_io(&PROJECT_IO_WRITE));
        crate::project_plugins::adopt_saved(ses.project.for_project_io(&PROJECT_IO_WRITE), &proj);
        ses.file = Some(file);
        ses.path = Some(target.to_path_buf());
    }
    (result, message)
}

/// Every hosted instance goes and nothing is loading (a project opens, the program ends).
pub fn reset_hosted(ses: &mut Session) {
    ses.plugins.clear();
    ses.loading = None;
    ses.samples.wait = false;
    ses.hosted_rows.clear();
    ses.plugins.sampler_failed.clear();
    ses.plugins.fx_failed.clear();
    ses.plugins.wrap_failed.clear();
    ses.plugins.native_failed.clear();
    ses.transport.set_instruments(Vec::new());
    ses.transport.set_effects(Vec::new());
}

/// Another project replaces the session's (open, New, a MIDI file opened as a project): playback and the hosted
/// plugins stop, and what the session remembers of the old project goes: a recording take (unwritten), what
/// performance mode launched, the playback positions, the history and the control plane.
pub fn leave_in(ses: &mut Session) {
    if let Err(error) = crate::recovery::clear(ses) {
        hazelog::warn!("Could not clear project recovery: {error}");
    }
    crate::midi_notes::release_all_in(ses);
    ses.transport.leave_project();
    ses.live_synced = false;
    reset_hosted(ses);
    ses.samples = Default::default();
    ses.hz_metadata = Default::default();
    ses.imported_flp = None;
    ses.disk_identity = None;
    ses.rec.forget();
    ses.perform = crate::perform::Perform::default();
    ses.pat_pos = 0;
    ses.song_pos = 0;
    ses.history.reset();
    ses.control.reset();
}

/// `project`, read from `file` at `path`, becomes the session's, after `leave_in`. The interface then sets its views
/// (`App::open`) and starts the loading (`start_loading`).
pub fn open_in(
    ses: &mut Session,
    file: flp::FlpFile,
    project: model::Project,
    path: std::path::PathBuf,
) {
    open_in_with_metadata(ses, file, project, path, Default::default());
}

/// Adopts the metadata read by the project-loading worker along with the project.
pub fn open_in_with_metadata(
    ses: &mut Session,
    file: flp::FlpFile,
    mut project: model::Project,
    path: std::path::PathBuf,
    metadata: hz::HazeMetadata,
) {
    leave_in(ses);
    // Callers with a checked read replace this with the identity captured during
    // that read. Direct callers still protect subsequent saves to this path.
    ses.disk_identity = if crate::project_files::is_hz(&path) {
        hz::target_identity(&path).ok().flatten()
    } else {
        None
    };
    ses.imported_flp = crate::project_files::is_flp(&path).then(|| path.clone());
    ses.hz_metadata = std::sync::Arc::new(metadata);
    // As saved (event 9); a file without it opens in song mode, as in FL 26 (spec: flp/engine-events.md "Project").
    project.song_mode = Some(project.song_mode.unwrap_or(true));
    project.current_pattern = Some(project.current_pattern.unwrap_or(1).max(1));
    project.tempo = Some(project.tempo.unwrap_or(130.0));
    ses.project = crate::locked::Locked::new(project);
    // Opening in song mode sets the initial values, as FL 26 does (spec: flp/engine-events.md "Event 216"); the project
    // is opened with them, not changed.
    crate::init::apply(ses);
    // One whose file has no start is started now, as a writer creating a project does (spec:
    // flp/events/project-info.md "Writer notes").
    ses.project
        .for_project_io(&PROJECT_IO_WRITE)
        .work_time
        .get_or_insert_with(crate::project_info::work_time_now);
    ses.file = Some(file);
    ses.path = Some(path);
    ses.control.event(
        &crate::control::By::User,
        "opened",
        ses.path
            .as_ref()
            .map_or(String::new(), |p| p.display().to_string()),
        Vec::new(),
    );
    // Live notes use the new project.
    ses.dirty = true;
    // Ids for what the file holds, before Haze's own state (which names channels by position) is applied.
    ses.control
        .settle(ses.project.for_project_io(&PROJECT_IO_WRITE));
}

/// The opened project's samples start decoding and its plugins starting (`loading::tick`).
pub fn start_loading(ses: &mut Session) {
    ses.loading = Some(crate::loading::Loading::start(&ses.settings, &ses.project));
    ses.samples.wait = true;
}

/// Reads the project file at `path`: its file and project, and whether it was converted. A project in the layout used
/// before version 24.2 is converted to the current one (spec: flp/layouts.md "Converting to the newer layout"); one the
/// conversion cannot handle is refused with the version it was saved by (the second part of the error).
pub fn read(path: &Path) -> Result<(flp::FlpFile, model::Project, bool), (String, Option<String>)> {
    read_with_progress(path, |_, _| {})
}

/// A project and the metadata that must accompany it into the session.
pub struct OpenedProject {
    pub file: flp::FlpFile,
    pub project: model::Project,
    pub converted: bool,
    pub metadata: hz::HazeMetadata,
    pub associated_hz: Option<PathBuf>,
    /// Identity of the HZ archive used for every part of the open.
    pub disk_identity: Option<TargetIdentity>,
    pub warning: Option<String>,
}

type OpenError = (String, Option<String>);
type LoadedProject = (
    flp::FlpFile,
    model::Project,
    bool,
    Vec<hz::AssetProvenance>,
    Option<String>,
);

pub fn read_with_metadata(path: &Path) -> Result<OpenedProject, (String, Option<String>)> {
    read_with_metadata_cancelled(path, None, |_, _| {}, || false)
}

/// A rolling backup is an HZ container even though its last extension is `.bak`.
pub fn is_hz_backup(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("bak"))
        && path.file_stem().is_some_and(|stem| {
            Path::new(stem)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("hz"))
        })
}

fn is_hz_archive(path: &Path) -> bool {
    crate::project_files::is_hz(path) || is_hz_backup(path) || hz::has_container_signature(path)
}

/// A project and all metadata read from a single, unchanged archive.
struct CheckedProject {
    file: flp::FlpFile,
    project: model::Project,
    converted: bool,
    metadata: hz::HazeMetadata,
    identity: Option<TargetIdentity>,
    warning: Option<String>,
}

/// Reads all parts of an HZ project only if the destination remains unchanged.
fn read_checked_project(
    path: &Path,
    progress: &mut impl FnMut(&str, f32),
    cancelled: &impl Fn() -> bool,
) -> Result<CheckedProject, OpenError> {
    let identity = if is_hz_archive(path) {
        Some(
            hz::target_identity(path)
                .map_err(|error| (error, None))?
                .ok_or_else(|| ("Project file is missing".to_string(), None))?,
        )
    } else {
        None
    };
    let loaded: Result<_, OpenError> = (|| {
        let (file, project, converted, provenance, warning) =
            read_with_progress_and_assets(path, &mut *progress, cancelled)?;
        let mut metadata = if identity.is_some() {
            progress("Reading project metadata", 0.98);
            hz::read_metadata_cancelled(path, cancelled)
                .map_err(|error| (format!("Could not read HZ metadata: {error}"), None))?
        } else {
            Default::default()
        };
        metadata.asset_provenance = provenance;
        Ok(CheckedProject {
            file,
            project,
            converted,
            metadata,
            identity,
            warning,
        })
    })();
    // Check even if a read failed, so a replaced associated HZ is never
    // silently treated as an unusable file and replaced with its FLP source.
    if let Some(before) = identity
        && hz::target_identity(path).map_err(|error| (error, None))? != Some(before)
    {
        return Err((
            format!("Project changed while opening: {}", path.display()),
            None,
        ));
    }
    if cancelled() {
        return Err(("Project opening cancelled".into(), None));
    }
    let loaded = loaded?;
    progress("Project ready", 1.0);
    Ok(loaded)
}

pub fn read_with_metadata_cancelled(
    path: &Path,
    associated_hz: Option<&Path>,
    mut progress: impl FnMut(&str, f32),
    cancelled: impl Fn() -> bool,
) -> Result<OpenedProject, (String, Option<String>)> {
    // A failed associated HZ can fall back to its FLP after reporting substantial progress.
    // Keep the panel moving forward through that fallback and through metadata loading.
    let mut highest = 0.0f32;
    let mut report = |stage: &str, amount: f32| {
        highest = highest.max(amount);
        progress(stage, highest);
    };
    let mut warning = None;
    if let Some(associated) = associated_hz.filter(|_| crate::project_files::is_flp(path)) {
        if crate::project_files::is_hz(associated) {
            report("Reading associated HZ project", 0.0);
            match read_checked_project(associated, &mut report, &cancelled) {
                Ok(CheckedProject {
                    file,
                    project,
                    converted,
                    metadata,
                    identity,
                    warning,
                }) => {
                    return Ok(OpenedProject {
                        file,
                        project,
                        converted,
                        metadata,
                        associated_hz: Some(associated.to_path_buf()),
                        disk_identity: identity,
                        warning,
                    });
                }
                Err(error)
                    if cancelled() || error.0.starts_with("Project changed while opening") =>
                {
                    return Err(error);
                }
                Err((error, _)) => {
                    warning = Some(format!(
                        "Could not use associated HZ {}: {error}",
                        associated.display()
                    ));
                }
            }
        } else {
            warning = Some(format!(
                "Could not use associated HZ {}: not an HZ project",
                associated.display()
            ));
        }
    }
    let CheckedProject {
        file,
        project,
        converted,
        metadata,
        identity,
        warning: import_warning,
    } = read_checked_project(path, &mut report, &cancelled)?;
    if !metadata.opaque_entries.is_empty() {
        hazelog::warn!(
            "HZ contains {} invalid metadata entries, preserving their bytes",
            metadata.opaque_entries.len()
        );
    }
    Ok(OpenedProject {
        file,
        project,
        converted,
        metadata,
        associated_hz: None,
        disk_identity: identity,
        warning: match (warning, import_warning) {
            (Some(previous), Some(import)) => Some(format!(
                "{previous}
{import}"
            )),
            (previous, import) => previous.or(import),
        },
    })
}

/// Reads and prepares a project, reporting the current stage and its overall progress (0..=1).
pub fn read_with_progress(
    path: &Path,
    progress: impl FnMut(&str, f32),
) -> Result<(flp::FlpFile, model::Project, bool), (String, Option<String>)> {
    read_with_progress_cancelled(path, progress, || false)
}

/// Reads and prepares a project, returning early when `cancelled` becomes true.
pub fn read_with_progress_cancelled(
    path: &Path,
    progress: impl FnMut(&str, f32),
    cancelled: impl Fn() -> bool,
) -> Result<(flp::FlpFile, model::Project, bool), (String, Option<String>)> {
    let mut progress = progress;
    read_checked_project(path, &mut progress, &cancelled)
        .map(|checked| (checked.file, checked.project, checked.converted))
}

fn read_with_progress_and_assets(
    path: &Path,
    mut progress: impl FnMut(&str, f32),
    cancelled: impl Fn() -> bool,
) -> Result<LoadedProject, OpenError> {
    let native = if is_hz_archive(path) {
        progress("Reading HZ container", 0.0);
        hz::read_project_cancelled(path, &cancelled).map_err(|e| (e, None))?
    } else {
        let mut file = std::fs::File::open(path).map_err(|e| (e.to_string(), None))?;
        let size = file.metadata().ok().map(|m| m.len());
        if size.is_some_and(project_size_exceeds_limit) {
            return Err((
                format!(
                    "Project file exceeds the safe loading limit of {} MiB",
                    MAX_PROJECT_FILE_BYTES >> 20
                ),
                None,
            ));
        }
        let mut bytes = Vec::new();
        let mut chunk = [0; 256 * 1024];
        let mut read = 0u64;
        progress("Reading file", 0.0);
        loop {
            if cancelled() {
                return Err(("Project opening cancelled".into(), None));
            }
            let n = file.read(&mut chunk).map_err(|e| (e.to_string(), None))?;
            if n == 0 {
                break;
            }
            if project_size_exceeds_limit(read.saturating_add(n as u64)) {
                return Err((
                    format!(
                        "Project file exceeds the safe loading limit of {} MiB",
                        MAX_PROJECT_FILE_BYTES >> 20
                    ),
                    None,
                ));
            }
            bytes
                .try_reserve(n)
                .map_err(|e| (format!("Could not allocate memory for project: {e}"), None))?;
            bytes.extend_from_slice(&chunk[..n]);
            read = read.saturating_add(n as u64);
            let p = size
                .filter(|&s| s > 0)
                .map_or(0.1, |s| (read as f32 / s as f32).clamp(0.0, 1.0));
            progress("Reading file", p * 0.2);
        }
        if cancelled() {
            return Err(("Project opening cancelled".into(), None));
        }
        bytes
    };
    if cancelled() {
        return Err(("Project opening cancelled".into(), None));
    }
    progress("Parsing project", 0.22);
    let is_native = is_hz_archive(path) || native.starts_with(b"LMhd");
    let (file, mut project, converted, warnings) = if is_native {
        // Native projects use Haze's lossless codec and retain HZ/LEMON metadata.
        let mut file = flp::FlpFile::parse(&native).map_err(|error| (error.to_string(), None))?;
        let converted = flp::project::upgrade(&mut file).map_err(project_open_error)?;
        let project = flp::project::load(&file).map_err(project_open_error)?;
        (file, project, converted, Vec::new())
    } else {
        // OpenFLP is the only semantic parser for external FL Studio files.
        let imported =
            flp::openflp_adapter::import_bytes(&native).map_err(|error| (error, None))?;
        (
            imported.file,
            imported.project,
            imported.converted,
            imported.warnings,
        )
    };
    if cancelled() {
        return Err(("Project opening cancelled".into(), None));
    }
    progress("Building project", 0.75);
    let provenance = if is_hz_archive(path) {
        progress("Restoring embedded samples", 0.9);
        crate::project_assets::restore(
            path,
            &mut project,
            &crate::project_assets::cache_dir(),
            &cancelled,
        )
        .map_err(|error| (error, None))?
    } else {
        Vec::new()
    };
    #[cfg(feature = "stock-vocal-tune")]
    let project = if !is_hz_archive(path) {
        crate::pitcher::convert(project)
    } else {
        project
    };
    let warning = (!warnings.is_empty()).then(|| warnings.join("\n"));
    Ok((file, project, converted, provenance, warning))
}

fn project_open_error(error: flp::project::ProjectError) -> OpenError {
    match error {
        flp::project::ProjectError::LegacyLayout(version) => {
            let message = flp::project::ProjectError::LegacyLayout(version.clone()).to_string();
            (message, Some(version))
        }
        other => (other.to_string(), None),
    }
}

/// The plugin host's work on one tick without an interface (`--render`, `--serve`): the opened project's loading, the
/// stock plugins kept in step with the project, the mixer's effects and containers, the commands' plugins, samples into
/// the samplers, and the instances' housekeeping. What it would show is dropped.
pub fn host_tick(ses: &mut Session) {
    // Instances follow their channels and slots by id (a client's move, an undo), as the window's tick does first.
    let plan = crate::control::host::follow_plan(ses, true, true);
    crate::control::host::follow_apply(ses, plan);
    crate::loading::tick(ses, false);
    crate::lemon_midi_out::sync_midi_outs(ses);
    let _ = crate::edit::mixer::fx_requests_in(ses);
    let _ = crate::container::sync_containers_in(ses);
    if ses.loading.is_none() {
        crate::project_plugins::sync_effects(ses);
        crate::project_plugins::sync_wrapped(ses);
        crate::osc3::sync_osc3(ses);
        crate::citrus::sync_citrus(ses);
        crate::smith::sync_smith(ses);
        crate::slicer::sync_slicer(ses);
        crate::drums::sync_drums(ses);
        crate::soundfont::sync_soundfont(ses);
        if crate::native::enabled() {
            crate::project_plugins::host_native(ses, false);
        }
    }
    crate::control::host::host_commands(ses);
    crate::control::host::sample_loads(ses);
    ses.plugins.idle_headless();
    ses.touched = Default::default();
}

/// Saves the project to `target` without an interface (a client of `--serve`): what a `.lemon` file keeps of the
/// interface's choices is what a new interface starts with (`haze_state::Looks::none`), and the time spent is the
/// project's. On success the project counts as saved. Returns the size written, or why not, and what was said.
pub fn save(ses: &mut Session, target: &Path) -> (Result<u64, String>, String) {
    store_samplers(ses);
    let before = ses.project.clone();
    let looks = crate::haze_state::Looks::none();
    let extra = crate::haze_state::events_in(ses, &ses.plugins, &looks);
    let (result, message) = write_in(ses, target, before, extra, &mut |_| {});
    if result.is_ok() {
        mark_saved(ses, &looks);
        if let Err(error) = crate::recovery::clear(ses) {
            hazelog::warn!("Could not clear project recovery: {error}");
        }
    }
    (result, message)
}

/// The project as it is now counts as saved (or opened, or made), with the interface's choices `looks`: what unsaved
/// changes are measured against (`App::unsaved`).
pub fn mark_saved(ses: &mut Session, looks: &crate::haze_state::Looks) {
    // New things get their ids before the copy, so ids alone are no unsaved change.
    let control = &mut ses.control;
    ses.project
        .write_for_project_io(&PROJECT_IO_WRITE, |p| control.settle(p));
    ses.saved = (
        ses.project.clone(),
        ses.tempo(),
        crate::haze_state::saved_form_in(ses, &ses.plugins, looks),
    );
    ses.plugin_edited = false;
}

/// Opens the project file at `path` without an interface (`--render`, `--serve`): read, made the session's with what a
/// `.lemon` file keeps of the project, Patcher slots as containers, counted as saved, and loading. Returns what an
/// interface would say, or why it could not open.
pub fn open_headless(ses: &mut Session, path: &Path) -> Result<String, String> {
    let OpenedProject {
        file,
        project,
        metadata,
        disk_identity,
        ..
    } = read_with_metadata(path)
        .map_err(|(e, _)| format!("Could not open {}: {e}", path.display()))?;
    open_in_with_metadata(ses, file, project, path.to_path_buf(), metadata);
    if crate::project_files::is_hz(path) {
        adopt_disk_identity(ses, disk_identity);
    } else if is_hz_backup(path) {
        // A recovered backup is a source, never the destination of the next save.
        ses.path = None;
    }
    if let Some(f) = ses.file.take() {
        crate::haze_state::apply_session(ses, &f);
        ses.file = Some(f);
    }
    let effects = ses.plugins.effects.clone();
    let patchers = crate::container::open_patchers(ses, &effects);
    mark_saved(ses, &crate::haze_state::Looks::none());
    start_loading(ses);
    Ok(format!(
        "Opened {}{}",
        path.display(),
        patchers.map_or(String::new(), |m| format!(". {m}"))
    ))
}

/// The plugins the program offers without an interface: the built-in ones and those the last scan found.
pub fn last_scan() -> crate::plugins::Plugins {
    let mut p = crate::plugins::Plugins::builtins();
    if let Some(cache) = crate::plugin_db::Cache::load() {
        p.merge(&cache);
    }
    p
}

/// What a copy of the project (`App::save_copy`, a backup) leaves as it was: the project, its file and name, its saved
/// point and its unsaved plugin edits.
pub struct Kept {
    project: model::Project,
    written: crate::locked::WriteMark,
    path: Option<std::path::PathBuf>,
    file: Option<flp::FlpFile>,
    hz_metadata: std::sync::Arc<hz::HazeMetadata>,
    disk_identity: Option<TargetIdentity>,
    saved: (model::Project, f64, Vec<u8>),
    plugin_edited: bool,
}

impl Kept {
    pub fn of(ses: &Session) -> Kept {
        Kept {
            project: ses.project.clone(),
            written: ses.project.write_mark(),
            path: ses.path.clone(),
            file: ses.file.clone(),
            hz_metadata: ses.hz_metadata.clone(),
            disk_identity: ses.disk_identity,
            saved: ses.saved.clone(),
            plugin_edited: ses.plugin_edited,
        }
    }

    pub fn put(self, ses: &mut Session) {
        (ses.path, ses.file, ses.saved, ses.plugin_edited) =
            (self.path, self.file, self.saved, self.plugin_edited);
        ses.hz_metadata = self.hz_metadata;
        ses.disk_identity = self.disk_identity;
        ses.project = crate::locked::Locked::restored(self.project, self.written);
    }
}

/// Writes a copy of the project to `target` without an interface (a backup of a served session): as `save`, but the
/// project keeps its file, name and saved point.
pub fn copy(ses: &mut Session, target: &Path) -> Result<(), String> {
    crate::control::host::host_commands(ses);
    let kept = Kept::of(ses);
    store_samplers(ses);
    let before = ses.project.clone();
    let extra = crate::haze_state::events_in(ses, &ses.plugins, &crate::haze_state::Looks::none());
    let (result, message) = write_in(ses, target, before, extra, &mut |_| {});
    kept.put(ses);
    result
        .map(|_| ())
        .map_err(|_| message.trim_start_matches("Save failed: ").to_string())
}

/// Whether the project changed since it was last opened, saved or made, with the interface's choices `looks`: the
/// session's half of `App::unsaved`.
pub fn unsaved(ses: &Session, looks: &crate::haze_state::Looks) -> bool {
    !crate::projects::same_as_saved(&ses.saved.0, &ses.project)
        || ses.saved.1 != ses.tempo()
        || ses.saved.2 != crate::haze_state::saved_form_in(ses, &ses.plugins, looks)
        || ses.plugin_edited
}

/// The file just written holds the model's channels and mixer tracks in order: each one's file block is its position
/// (flp `apply` follows moved channels and the effect slots of moved mixer tracks by these).
/// Makes the file written to `target` a `.lemon` file (Haze's chunks around the FLP's, saved by this version,
/// with `extra`: Haze's own state, `crate::haze_state`), or a plain FLP for a target named `.flp`, which has no
/// place for `extra` (spec: flp/lemon-format.md).
pub fn lemon_or_flp(
    file: &mut flp::FlpFile,
    target: &std::path::Path,
    mut extra: Vec<flp::Event>,
) -> Result<(), String> {
    if crate::project_files::is_flp(target) {
        flp::lemon::to_flp(file);
        return Ok(());
    }
    extra.insert(
        0,
        flp::lemon::saved_by(&format!("Haze {}", crate::version::VERSION)),
    );
    flp::lemon::to_lemon(file, &extra).map_err(|e| e.to_string())
}

fn hz_compact_automations(proj: &Project) -> Vec<hz::CompactAutomation> {
    proj.automations
        .iter()
        .map(|automation| hz::CompactAutomation {
            channel: automation.channel,
            targets: automation.targets.clone(),
            points: automation
                .points
                .iter()
                .map(|point| hz::CompactAutomationPoint {
                    beat: point.beat,
                    value: point.value,
                    tension: point.tension,
                    mode: point.mode.byte(),
                    flag: point.flag,
                })
                .collect(),
        })
        .collect()
}

fn hz_compact_patterns(proj: &Project) -> Vec<hz::CompactPattern> {
    proj.patterns
        .iter()
        .map(|pattern| hz::CompactPattern {
            number: pattern.number,
            name: pattern.name.clone(),
            notes: pattern
                .notes
                .iter()
                .map(|note| hz::CompactNote {
                    position: note.position,
                    length: note.length,
                    channel: note.channel,
                    key: note.key,
                    fine_pitch: note.fine_pitch,
                    release: note.release,
                    pan: note.pan,
                    velocity: note.velocity,
                    mod_x: note.mod_x,
                    mod_y: note.mod_y,
                    flags: note.flags,
                    group: note.group,
                    unk14: note.unk14,
                    repeat: note.repeat,
                })
                .collect(),
        })
        .collect()
}

fn hz_plugin_states(proj: &Project) -> Vec<hz::PluginState> {
    let mut states = Vec::new();
    for channel in &proj.channels {
        if let (Some(plugin), Some(state)) = (&channel.plugin, &channel.plugin_state)
            && plugin == flp::wrapper::WRAPPER
            && let Some(reference) = flp::wrapper::decode(state)
        {
            states.push(hz::PluginState {
                plugin_id: reference.id,
                format: reference.format,
                name: reference.name,
                vendor: reference.vendor,
                version: String::new(),
                architecture: String::new(),
                data: reference.state,
            });
        }
    }
    for track in &proj.mixer {
        for slot in track.slots.iter().flatten() {
            if slot.name == flp::wrapper::WRAPPER
                && let Some(reference) = flp::wrapper::decode(&slot.state)
            {
                states.push(hz::PluginState {
                    plugin_id: reference.id,
                    format: reference.format,
                    name: reference.name,
                    vendor: reference.vendor,
                    version: String::new(),
                    architecture: String::new(),
                    data: reference.state,
                });
            }
        }
    }
    states
}

fn asset_paths(
    settings: &crate::settings_file::SettingsStore,
    project: &Project,
) -> Vec<(String, PathBuf)> {
    let mut seen = std::collections::HashSet::new();
    project
        .channels
        .iter()
        .filter_map(|channel| {
            channel
                .sample_path
                .as_deref()
                .filter(|path| !path.is_empty())
        })
        .filter(|path| seen.insert(*path))
        .map(|raw| {
            (
                raw.to_owned(),
                PathBuf::from(crate::plugins::resolve_sample(settings, raw)),
            )
        })
        .collect()
}

/// Resolve the runtime file for every saved reference. The worker checks its content before deciding
/// whether the preserved payload can be reused. A restored sample can live at a cache or relocated path.
fn save_asset_paths(
    settings: &crate::settings_file::SettingsStore,
    project: &Project,
    metadata: &hz::HazeMetadata,
) -> Vec<(String, PathBuf)> {
    let mut provenance = std::collections::HashMap::new();
    for entry in &metadata.asset_provenance {
        provenance
            .entry(entry.source_path.as_str())
            .or_insert(entry);
    }
    asset_paths(settings, project)
        .into_iter()
        .map(|(source, resolved)| {
            let path = provenance.get(source.as_str()).map_or(resolved, |entry| {
                PathBuf::from(crate::plugins::resolve_sample(
                    settings,
                    &entry.runtime_path,
                ))
            });
            (source, path)
        })
        .collect()
}

/// Unavailable new samples remain linked by path in the project so they can be relinked later.
#[cfg(test)]
fn load_hz_assets(paths: &[(String, PathBuf)]) -> Result<Vec<hz::Asset>, String> {
    load_hz_assets_cancelled(paths, &|| false)
}

#[cfg(test)]
fn load_hz_assets_cancelled(
    paths: &[(String, PathBuf)],
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<hz::Asset>, String> {
    load_hz_assets_with_recovery(paths, None, &mut hz::HazeMetadata::default(), cancelled)
}

fn load_hz_assets_with_recovery(
    paths: &[(String, PathBuf)],
    previous: Option<&Path>,
    metadata: &mut hz::HazeMetadata,
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<hz::Asset>, String> {
    use std::collections::{HashMap, HashSet, VecDeque};

    let mut assets = Vec::new();
    let mut unavailable = Vec::new();
    let require_embedded = self_contained(metadata);
    let mut by_source: HashMap<String, VecDeque<usize>> = HashMap::new();
    for (index, entry) in metadata.asset_provenance.iter().enumerate() {
        by_source
            .entry(entry.source_path.clone())
            .or_default()
            .push_back(index);
    }
    let mut replaced = HashSet::new();
    for (raw, resolved) in paths {
        save_not_cancelled(cancelled)?;
        let previous = by_source
            .get(raw)
            .and_then(|indices| indices.front())
            .copied();
        let existing = previous.map(|index| &metadata.asset_provenance[index]);
        if let Some(entry) = existing {
            // A linked-only reference must remain linked-only. A cache contains the
            // stored representation rather than the original source bytes.
            if (!entry.reference.embedded && !require_embedded)
                || (entry.reference.embedded && crate::project_assets::cached(entry))
            {
                continue;
            }
            // The stored FLAC hash can differ from the source WAV hash. Compare against
            // the original bytes, never the compressed payload's hash when it is a FLAC.
            let original = entry.reference.original_sha256.as_deref().or_else(|| {
                (entry.reference.codec.as_deref() != Some("flac"))
                    .then_some(entry.reference.sha256.as_str())
            });
            if entry.chunk.is_some()
                && entry.preservation_error.is_none()
                && let Some(hash) = original
                && hz::asset_file_matches_cancelled(resolved, hash, cancelled)
                    .map_err(|_| "Project saving cancelled".to_string())?
            {
                continue;
            }
            save_not_cancelled(cancelled)?;
        }
        let mut file = match std::fs::File::open(resolved) {
            Ok(file) => file,
            Err(_) => {
                unavailable.push((raw.clone(), resolved.clone()));
                continue;
            }
        };
        let mut data = Vec::new();
        let mut chunk = [0u8; 64 * 1024];
        loop {
            save_not_cancelled(cancelled)?;
            let n = file.read(&mut chunk).map_err(|error| {
                format!("Could not embed sample {}: {error}", resolved.display())
            })?;
            if n == 0 {
                break;
            }
            if (data.len() as u64).saturating_add(n as u64) > hz::MAX_ASSET_BYTES {
                return Err(format!(
                    "Sample exceeds the safe HZ asset limit: {}",
                    resolved.display()
                ));
            }
            data.try_reserve(n).map_err(|error| {
                format!("Could not allocate sample {}: {error}", resolved.display())
            })?;
            data.extend_from_slice(&chunk[..n]);
        }
        // Only discard the old index entry after the replacement has been read successfully.
        if let Some(index) = previous {
            by_source.get_mut(raw).expect("indexed asset").pop_front();
            replaced.insert(index);
        }
        let reference = previous.map(|index| &metadata.asset_provenance[index].reference);
        assets.push(hz::Asset {
            source_path: raw.clone(),
            data,
            private_source_path: Some(
                reference
                    .and_then(|entry| entry.source_path.clone())
                    .unwrap_or_else(|| raw.clone()),
            ),
            portable_name: Some(
                reference
                    .and_then(|entry| entry.portable_name.clone())
                    .unwrap_or_else(|| crate::missing::file_name(raw).to_owned()),
            ),
            relative_path: reference.and_then(|entry| entry.relative_path.clone()),
            embedded: true,
        });
    }
    let mut index = 0;
    metadata.asset_provenance.retain(|_| {
        let keep = !replaced.contains(&index);
        index += 1;
        keep
    });
    crate::project_assets::recover_missing_assets(previous, &mut unavailable, metadata, cancelled)?;
    if require_embedded {
        if let Some((_, path)) = unavailable.first() {
            return Err(format!(
                "Cannot save a self-contained project: missing audio file {}",
                path.display()
            ));
        }
        let reused = metadata
            .asset_provenance
            .iter()
            .filter(|entry| paths.iter().any(|(source, _)| *source == entry.source_path));
        let mut reader = None;
        let mut verified = HashSet::new();
        for entry in reused {
            if !entry.reference.embedded
                || entry.chunk.is_none()
                || entry.preservation_error.is_some()
            {
                return Err(format!(
                    "Cannot save a self-contained project: audio is not embedded for {}",
                    entry.source_path
                ));
            }
            if verified.insert(entry.reference.sha256.clone()) {
                if reader.is_none() {
                    let path = previous.ok_or("Cannot verify the previous embedded audio")?;
                    reader = Some(hz::AssetReader::open_cancelled(path, cancelled)?);
                }
                let reader = reader.as_mut().expect("previous archive opened");
                reader.read_cancelled(&entry.reference.sha256, cancelled)?;
            }
        }
    }
    for (_, path) in unavailable {
        hazelog::warn!("Could not embed sample {}", path.display());
    }
    Ok(assets)
}

pub fn settle_origins(p: &mut Project) {
    for (i, c) in p.channels.iter_mut().enumerate() {
        c.rack.origin = Some(i as u16);
    }
    for (i, m) in p.mixer.iter_mut().enumerate() {
        m.origin = Some(i as u16);
    }
}

/// Mark a synthetic test FLP as belonging to the supported import family.
#[cfg(test)]
pub(crate) fn test_flp_for_import(file: &mut flp::FlpFile) {
    for chunk in &mut file.chunks {
        if let flp::ChunkBody::Events(events) = &mut chunk.body {
            for event in events.iter_mut().filter(|event| event.id == 199) {
                event.value = flp::Value::var(b"26.2.0.0\0".to_vec());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_contained_project_survives_relocation_and_later_saves() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original.wav");
        let mut bytes = Vec::new();
        engine::wav::write_f32_stereo(&mut bytes, 48_000, &[0.25; 960]).unwrap();
        std::fs::write(&original, &bytes).unwrap();
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&settings);
        project.channels[0].sample_path = Some(original.to_string_lossy().into_owned());
        let mut session =
            crate::session::Session::new(project, crate::transport::Transport::new(None), settings);
        let target = dir.path().join("Song (self-contained).hz");
        let snapshot = prepare_save_snapshot_with_mode(
            &mut session,
            &target,
            1,
            Vec::new(),
            &mut |_| {},
            SaveMode::SelfContained,
        )
        .unwrap();
        execute_save_snapshot(snapshot).unwrap();
        let moved = dir.path().join("moved.hz");
        std::fs::copy(&target, &moved).unwrap();
        let renamed = dir.path().join("renamed.data");
        std::fs::copy(&target, &renamed).unwrap();
        assert!(read_with_metadata(&renamed).is_ok());
        std::fs::remove_file(&original).unwrap();

        let opened = read_with_metadata(&moved).unwrap();
        assert!(self_contained(&opened.metadata));
        let restored = opened.project.channels[0].sample_path.as_ref().unwrap();
        assert_eq!(std::fs::read(restored).unwrap(), bytes);
        let settings = crate::settings_file::SettingsStore::memory();
        let mut session = crate::session::Session::new(
            opened.project,
            crate::transport::Transport::new(None),
            settings,
        );
        session.file = Some(opened.file);
        session.path = Some(moved.clone());
        session.hz_metadata = std::sync::Arc::new(opened.metadata);
        session.disk_identity = opened.disk_identity;
        let added = dir.path().join("added.wav");
        std::fs::write(&added, &bytes).unwrap();
        session.project.project_mut_for_test().channels[0].sample_path =
            Some(added.to_string_lossy().into_owned());
        let snapshot = prepare_save_snapshot_with_mode(
            &mut session,
            &moved,
            2,
            Vec::new(),
            &mut |_| {},
            SaveMode::Save,
        )
        .unwrap();
        let saved = execute_save_snapshot_tracked(snapshot, || false, |_| {}).unwrap();
        adopt_async_save(&mut session, saved, true);
        let reader = hz::AssetReader::open(&moved).unwrap();
        assert!(reader.references().iter().all(|asset| asset.embedded));
        std::fs::remove_file(&added).unwrap();
        let snapshot = prepare_save_snapshot_with_mode(
            &mut session,
            &moved,
            3,
            Vec::new(),
            &mut |_| {},
            SaveMode::Save,
        )
        .unwrap();
        let saved = execute_save_snapshot_tracked(snapshot, || false, |_| {}).unwrap();
        adopt_async_save(&mut session, saved, true);
        let previous = std::fs::read(&moved).unwrap();
        session.project.project_mut_for_test().channels[0].sample_path = Some(
            dir.path()
                .join("missing.wav")
                .to_string_lossy()
                .into_owned(),
        );
        let snapshot = prepare_save_snapshot_with_mode(
            &mut session,
            &moved,
            4,
            Vec::new(),
            &mut |_| {},
            SaveMode::Save,
        )
        .unwrap();
        assert!(execute_save_snapshot(snapshot).is_err());
        assert_eq!(std::fs::read(&moved).unwrap(), previous);
    }

    #[test]
    fn hz_save_deduplicates_sample_paths_and_keeps_missing_references() {
        let dir = std::env::temp_dir().join(format!("haze-hz-save-assets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sample = dir.join("voice.wav");
        std::fs::write(&sample, b"sample data").unwrap();
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&settings);
        let raw = sample.to_string_lossy().into_owned();
        project.channels[0].sample_path = Some(raw.clone());
        let mut second = project.channels[0].clone();
        second.index = 1;
        project.channels.push(second);
        let paths = asset_paths(&settings, &project);
        assert_eq!(paths.len(), 1);
        assert_eq!(load_hz_assets(&paths).unwrap()[0].data, b"sample data");
        std::fs::remove_file(&sample).unwrap();
        assert!(load_hz_assets(&paths).unwrap().is_empty());
        assert_eq!(
            project.channels[0].sample_path.as_deref(),
            Some(raw.as_str())
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saved_assets_refresh_when_the_original_changes_and_recover_after_it_disappears() {
        fn wave(frames: usize) -> Vec<u8> {
            let data_len = (frames * 2) as u32;
            let mut bytes = Vec::new();
            bytes.extend_from_slice(b"RIFF");
            bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
            bytes.extend_from_slice(b"WAVEfmt ");
            bytes.extend_from_slice(&16u32.to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes());
            bytes.extend_from_slice(&48_000u32.to_le_bytes());
            bytes.extend_from_slice(&96_000u32.to_le_bytes());
            bytes.extend_from_slice(&2u16.to_le_bytes());
            bytes.extend_from_slice(&16u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&data_len.to_le_bytes());
            for i in 0..frames {
                bytes.extend_from_slice(&(((i % 97) as i16 - 48) * 400).to_le_bytes());
            }
            bytes
        }
        let dir =
            std::env::temp_dir().join(format!("haze-hz-refresh-assets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("voice.wav");
        let first = dir.join("first.hz");
        let second = dir.join("second.hz");
        let third = dir.join("third.hz");
        let original = wave(8192);
        let updated = wave(9000);
        std::fs::write(&source, &original).unwrap();
        let raw = source.to_string_lossy().into_owned();
        let asset = hz::Asset {
            source_path: raw.clone(),
            data: original,
            private_source_path: Some(raw.clone()),
            embedded: true,
            ..Default::default()
        };
        hz::write_atomic(&first, "test", "first", 96, None, b"project", &[], &[asset]).unwrap();
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&settings);
        project.channels[0].sample_path = Some(raw.clone());
        let provenance =
            crate::project_assets::restore(&first, &mut project, &dir.join("cache"), || false)
                .unwrap();
        let mut metadata = hz::HazeMetadata {
            asset_provenance: provenance,
            ..Default::default()
        };
        crate::project_assets::for_save(&mut project, &mut metadata);
        let paths = save_asset_paths(&settings, &project, &metadata);
        assert!(
            load_hz_assets_with_recovery(&paths, Some(&first), &mut metadata, &|| false)
                .unwrap()
                .is_empty()
        );
        let stale_metadata = metadata.clone();
        std::fs::write(&source, &updated).unwrap();
        let assets =
            load_hz_assets_with_recovery(&paths, Some(&first), &mut metadata, &|| false).unwrap();
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].data, updated);
        assert!(metadata.asset_provenance.is_empty());
        hz::write_atomic_complete_with_metadata(
            &second,
            "test",
            "second",
            96,
            None,
            b"project",
            &[],
            &assets,
            &[],
            &[],
            &metadata,
        )
        .unwrap();
        let reader = hz::AssetReader::open(&second).unwrap();
        let hash = reader.references()[0].original_sha256.as_deref().unwrap();
        assert!(hz::asset_file_matches(&source, hash));
        let refreshed_hash = hash.to_owned();

        // The session still has its opening provenance. If the source disappears
        // after saving, recover the newly committed version from the previous HZ.
        std::fs::remove_file(&source).unwrap();
        let mut metadata = stale_metadata;
        let assets =
            load_hz_assets_with_recovery(&paths, Some(&second), &mut metadata, &|| false).unwrap();
        assert!(assets.is_empty());
        assert_eq!(
            metadata.asset_provenance[0]
                .reference
                .original_sha256
                .as_deref(),
            Some(refreshed_hash.as_str())
        );
        hz::write_atomic_complete_with_metadata(
            &third,
            "test",
            "third",
            96,
            None,
            b"project",
            &[],
            &assets,
            &[],
            &[],
            &metadata,
        )
        .unwrap();
        let mut reader = hz::AssetReader::open(&third).unwrap();
        let stored_hash = reader.references()[0].sha256.clone();
        assert!(!reader.read(&stored_hash).unwrap().is_empty());

        // A restored cache contains the stored codec, so it must keep the original reference.
        let mut cached_project = crate::projects::default_project(&settings);
        cached_project.channels[0].sample_path = Some(raw);
        let provenance = crate::project_assets::restore(
            &second,
            &mut cached_project,
            &dir.join("cache"),
            || false,
        )
        .unwrap();
        assert!(crate::project_assets::cached(&provenance[0]));
        let mut cached_metadata = hz::HazeMetadata {
            asset_provenance: provenance,
            ..Default::default()
        };
        crate::project_assets::for_save(&mut cached_project, &mut cached_metadata);
        let paths = save_asset_paths(&settings, &cached_project, &cached_metadata);
        assert!(
            load_hz_assets_with_recovery(&paths, Some(&second), &mut cached_metadata, &|| false)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            cached_metadata.asset_provenance[0]
                .reference
                .original_sha256
                .as_deref(),
            Some(refreshed_hash.as_str())
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn audio_clip_gain_survives_hz_round_trip() {
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&settings);
        project.channels[0].kind = model::ChannelKind::AudioClip;
        let channel = project.channels[0].index;
        let mut clip = model::Clip::new(0, 384, 0, model::ClipSource::Channel(channel));
        clip.set_gain(2.0);
        project.arrangements = vec![model::Arrangement {
            clips: vec![clip],
            ..Default::default()
        }];
        let mut file = flp::project::create(&project).unwrap();
        flp::project::apply(&project, &mut file).unwrap();
        let path = std::env::temp_dir().join(format!("haze-clip-gain-{}.hz", std::process::id()));
        hz::write_atomic(
            &path,
            "Haze test",
            "clip-gain",
            project.ppq,
            project.tempo,
            &file.to_bytes().unwrap(),
            &[],
            &[],
        )
        .unwrap();
        let bytes = hz::read_project(&path).unwrap();
        let restored = flp::project::load(&flp::FlpFile::parse(&bytes).unwrap()).unwrap();
        assert!((restored.arrangements[0].clips[0].gain() - 2.0).abs() < 1e-6);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn async_save_snapshot_executes_hz_outside_session() {
        let dir =
            std::env::temp_dir().join(format!("haze-project-save-snapshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("snapshot.hz");
        let mut project = model::Project {
            ppq: 96,
            tempo: Some(140.0),
            ..model::Project::default()
        };
        project
            .channels
            .push(crate::projects::sampler_channel(0, "Snapshot", 1));
        let snapshot = SaveSnapshot {
            revision: 7,
            target: target.clone(),
            previous_hz: None,
            backup_dir: None,
            target_identity: None,
            project_identity: Some(hz::ProjectIdentity::new()),
            hz_metadata: Default::default(),
            project,
            file: None,
            extra: Vec::new(),
            asset_paths: Vec::new(),
        };
        let bytes = execute_save_snapshot(snapshot).unwrap();
        assert!(bytes > 0);
        assert!(target.is_file());
        match hz::read_project(&target) {
            Ok(_) => {}
            Err(error) => panic!("saved snapshot cannot be reread: {error}"),
        }
    }

    #[test]
    fn background_save_preserves_the_previous_destination() {
        let dir =
            std::env::temp_dir().join(format!("haze-background-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("song.hz");
        let backups = dir.join("backups");
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let mut session =
            crate::session::Session::new(project, crate::transport::Transport::new(None), settings);
        let first =
            prepare_save_snapshot(&mut session, &target, 1, Vec::new(), &mut |_| {}).unwrap();
        execute_save_snapshot(first).unwrap();
        let original = std::fs::read(&target).unwrap();

        session.path = Some(target.clone());
        adopt_disk_identity(&mut session, hz::target_identity(&target).unwrap());
        session.set_tempo(151.0);
        let mut next =
            prepare_save_snapshot(&mut session, &target, 2, Vec::new(), &mut |_| {}).unwrap();
        next.backup_dir = Some(backups.clone());
        execute_save_snapshot(next).unwrap();
        let copies: Vec<_> = std::fs::read_dir(&backups)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(copies.len(), 1);
        assert_eq!(std::fs::read(&copies[0]).unwrap(), original);
        assert_ne!(std::fs::read(&target).unwrap(), original);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn preparing_and_cancelling_a_save_does_not_change_the_live_project() {
        use std::cell::{Cell, RefCell};

        let dir =
            std::env::temp_dir().join(format!("haze-save-snapshot-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for extension in ["hz", "flp"] {
            let target = dir.join(format!("existing.{extension}"));
            std::fs::write(&target, b"original").unwrap();
            let settings = crate::settings_file::SettingsStore::memory();
            let mut project = crate::projects::default_project(&settings);
            project.tempo = None;
            project.song_mode = None;
            let mut session = crate::session::Session::new(
                project,
                crate::transport::Transport::new(None),
                settings,
            );
            let before = (*session.project).clone();
            let written_at = session.project.written_at().map(ToString::to_string);
            let dirty = session.dirty;
            let snapshot =
                prepare_save_snapshot(&mut session, &target, 1, Vec::new(), &mut |copy| {
                    copy.tempo = Some(151.0);
                })
                .unwrap();
            assert_eq!(snapshot.project.tempo, Some(151.0));
            assert!(snapshot.project.song_mode.is_some());
            assert_eq!(*session.project, before);
            assert_eq!(
                session.project.written_at().map(ToString::to_string),
                written_at
            );
            assert_eq!(session.dirty, dirty);

            let cancelled = Cell::new(false);
            let stages = RefCell::new(Vec::new());
            let error = execute_save_snapshot_with_progress(
                snapshot,
                || cancelled.get(),
                |stage| {
                    stages.borrow_mut().push(stage);
                    if stage == SaveStage::Writing {
                        cancelled.set(true);
                    }
                },
            )
            .unwrap_err();
            assert_eq!(error, "Project saving cancelled");
            assert_eq!(stages.borrow()[0], SaveStage::Serializing);
            assert_eq!(stages.borrow().last(), Some(&SaveStage::Writing));
            assert_eq!(std::fs::read(&target).unwrap(), b"original");
            assert_eq!(*session.project, before);
            assert_eq!(
                session.project.written_at().map(ToString::to_string),
                written_at
            );
            assert_eq!(session.dirty, dirty);
        }
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            2,
            "no temporary or backup files left"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reading_embedded_assets_can_be_cancelled_between_chunks() {
        use std::cell::Cell;

        let dir =
            std::env::temp_dir().join(format!("haze-save-assets-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sample = dir.join("sample.wav");
        std::fs::write(&sample, vec![1; 256 * 1024]).unwrap();
        let checks = Cell::new(0);
        let error = load_hz_assets_cancelled(&[("sample.wav".into(), sample)], &|| {
            let current = checks.get();
            checks.set(current + 1);
            current >= 3
        })
        .unwrap_err();
        assert_eq!(error, "Project saving cancelled");
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn write_identity_test_hz(path: &Path, name: &str) {
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let file = flp::project::create(&project).unwrap();
        hz::write_atomic(
            path,
            "test",
            name,
            project.ppq,
            project.tempo,
            &file.to_bytes().unwrap(),
            &[],
            &[],
        )
        .unwrap();
    }

    #[test]
    fn saving_an_open_project_does_not_overwrite_an_external_replacement() {
        let dir = std::env::temp_dir().join(format!("haze-open-identity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("song.hz");
        let copy = dir.join("copy.hz");
        write_identity_test_hz(&target, "original");

        let opened = read_with_metadata(&target).unwrap();
        let identity = opened.disk_identity;
        assert_eq!(identity, hz::target_identity(&target).unwrap());
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let mut session =
            crate::session::Session::new(project, crate::transport::Transport::new(None), settings);
        open_in_with_metadata(
            &mut session,
            opened.file,
            opened.project,
            target.clone(),
            opened.metadata,
        );
        adopt_disk_identity(&mut session, identity);

        std::fs::write(&target, b"external replacement").unwrap();
        assert!(
            prepare_save_snapshot_with_mode(
                &mut session,
                &target,
                1,
                Vec::new(),
                &mut |_| {},
                SaveMode::Save
            )
            .err()
            .unwrap()
            .contains("changed externally")
        );
        assert!(save(&mut session, &target).0.is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"external replacement");

        // Save As to a different file remains available after a conflict.
        let snapshot = prepare_save_snapshot_with_mode(
            &mut session,
            &copy,
            2,
            Vec::new(),
            &mut |_| {},
            SaveMode::SaveAs,
        )
        .unwrap();
        let saved = execute_save_snapshot_tracked(snapshot, || false, |_| {}).unwrap();
        assert_eq!(saved.target_identity, hz::target_identity(&copy).unwrap());
        assert_eq!(std::fs::read(&target).unwrap(), b"external replacement");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn opening_rejects_a_project_replaced_between_archive_reads() {
        let dir = std::env::temp_dir().join(format!("haze-read-identity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("song.hz");
        let replacement = dir.join("replacement.hz");
        write_identity_test_hz(&target, "first");
        write_identity_test_hz(&replacement, "second-project-with-a-different-identity");
        // Ensure the two files also differ in size on filesystems with coarse timestamps.
        assert_ne!(
            std::fs::metadata(&target).unwrap().len(),
            std::fs::metadata(&replacement).unwrap().len()
        );
        let mut replaced = false;
        let result = read_with_metadata_cancelled(
            &target,
            None,
            |stage, _| {
                if stage == "Reading project metadata" {
                    std::fs::remove_file(&target).unwrap();
                    std::fs::rename(&replacement, &target).unwrap();
                    replaced = true;
                }
            },
            || false,
        );
        assert!(replaced);
        let error = result.err().unwrap().0;
        assert!(error.contains("changed while opening"), "{error}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn external_changes_during_serialization_are_not_overwritten() {
        let dir =
            std::env::temp_dir().join(format!("haze-save-external-change-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for extension in ["hz", "flp"] {
            let target = dir.join(format!("project.{extension}"));
            std::fs::write(&target, b"original").unwrap();
            let settings = crate::settings_file::SettingsStore::memory();
            let project = crate::projects::default_project(&settings);
            let mut session = crate::session::Session::new(
                project,
                crate::transport::Transport::new(None),
                settings,
            );
            let snapshot =
                prepare_save_snapshot(&mut session, &target, 1, Vec::new(), &mut |_| {}).unwrap();
            let error = execute_save_snapshot_with_progress(
                snapshot,
                || false,
                |stage| {
                    if stage == SaveStage::Writing {
                        std::fs::write(&target, b"externally changed").unwrap();
                    }
                },
            )
            .unwrap_err();
            assert!(error.contains("changed externally"), "{error}");
            assert_eq!(std::fs::read(&target).unwrap(), b"externally changed");
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hz_save_as_preserves_optional_metadata_and_refreshes_derived_fields() {
        let dir =
            std::env::temp_dir().join(format!("haze-hz-metadata-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.hz");
        let target = dir.join("copy.hz");
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let mut file = flp::project::create(&project).unwrap();
        test_flp_for_import(&mut file);
        let bytes = file.to_bytes().unwrap();
        let metadata = hz::HazeMetadata {
            entries: vec![
                hz::MetadataEntry {
                    name: "meta/rights.json".into(),
                    value: serde_json::json!({"license": "test"}),
                },
                hz::MetadataEntry {
                    name: "meta/custom/tag.json".into(),
                    value: serde_json::json!({"tag": [1, 2]}),
                },
                hz::MetadataEntry {
                    name: "meta/content.json".into(),
                    value: serde_json::json!({"source_sha256": "old", "extension": true}),
                },
            ],
            opaque_entries: vec![hz::OpaqueMetadataEntry {
                name: "meta/custom/invalid.json".into(),
                bytes: b"{broken json".to_vec(),
            }],
            ..Default::default()
        };
        hz::write_atomic_complete_with_metadata(
            &source,
            "test",
            "metadata-test",
            project.ppq,
            project.tempo,
            &bytes,
            &[],
            &[],
            &[],
            &[],
            &metadata,
        )
        .unwrap();
        let OpenedProject {
            file,
            project,
            metadata,
            ..
        } = read_with_metadata(&source).unwrap();
        std::fs::remove_file(&source).unwrap();
        let settings = crate::settings_file::SettingsStore::memory();
        let mut session = crate::session::Session::new(
            project.clone(),
            crate::transport::Transport::new(None),
            settings,
        );
        open_in_with_metadata(&mut session, file, project, source, metadata);
        let snapshot =
            prepare_save_snapshot(&mut session, &target, 1, Vec::new(), &mut |_| {}).unwrap();
        execute_save_snapshot(snapshot).unwrap();
        let metadata = hz::read_metadata(&target).unwrap();
        let entries: std::collections::BTreeMap<_, _> = metadata
            .entries
            .into_iter()
            .map(|entry| (entry.name, entry.value))
            .collect();
        assert_eq!(entries["meta/rights.json"]["license"], "test");
        assert_eq!(
            entries["meta/custom/tag.json"]["tag"],
            serde_json::json!([1, 2])
        );
        assert_eq!(entries["meta/content.json"]["extension"], true);
        assert_ne!(entries["meta/content.json"]["source_sha256"], "old");
        assert_eq!(metadata.opaque_entries[0].bytes, b"{broken json");
        assert!(hz::read_project(&target).is_ok());
        let flp_path = dir.join("other.flp");
        std::fs::write(&flp_path, bytes).unwrap();
        let OpenedProject {
            file,
            project,
            metadata,
            ..
        } = read_with_metadata(&flp_path).unwrap();
        open_in_with_metadata(&mut session, file, project, flp_path, metadata);
        assert!(session.hz_metadata.entries.is_empty());
        assert!(session.hz_metadata.opaque_entries.is_empty());
        leave_in(&mut session);
        assert!(session.hz_metadata.entries.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn associated_hz_project_is_loaded_before_adopting_the_save_target() {
        let dir =
            std::env::temp_dir().join(format!("haze-associated-metadata-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.flp");
        let associated = dir.join("associated.hz");
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let mut file = flp::project::create(&project).unwrap();
        test_flp_for_import(&mut file);
        let bytes = file.to_bytes().unwrap();
        std::fs::write(&source, &bytes).unwrap();
        let mut edited = project.clone();
        edited.tempo = Some(173.0);
        let edited_bytes = flp::project::create(&edited).unwrap().to_bytes().unwrap();
        let metadata = hz::HazeMetadata {
            entries: vec![hz::MetadataEntry {
                name: "meta/rights.json".into(),
                value: serde_json::json!({"license": "associated"}),
            }],
            ..Default::default()
        };
        hz::write_atomic_complete_with_metadata(
            &associated,
            "test",
            "associated",
            project.ppq,
            project.tempo,
            &edited_bytes,
            &[],
            &[],
            &[],
            &[],
            &metadata,
        )
        .unwrap();
        let opened =
            read_with_metadata_cancelled(&source, Some(&associated), |_, _| {}, || false).unwrap();
        assert_eq!(opened.associated_hz.as_deref(), Some(associated.as_path()));
        assert_eq!(
            opened.project.tempo,
            Some(173.0),
            "the native copy contains the edits"
        );
        assert!(opened.warning.is_none());
        assert!(opened.metadata.entries.iter().any(|entry| {
            entry.name == "meta/rights.json" && entry.value["license"] == "associated"
        }));
        std::fs::write(&associated, b"not an HZ project").unwrap();
        let opened =
            read_with_metadata_cancelled(&source, Some(&associated), |_, _| {}, || false).unwrap();
        assert!(opened.associated_hz.is_none());
        assert!(opened.warning.is_some());
        assert_eq!(
            opened.project.tempo, project.tempo,
            "a broken association falls back to the FLP"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_a_file_without_a_playlist_preserves_opaque_channel_events() {
        let dir =
            std::env::temp_dir().join(format!("haze-save-no-playlist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&settings);
        project
            .channels
            .push(crate::projects::sampler_channel(1, "Second", 2));
        assert!(project.arrangements.is_empty());

        for with_mixer in [false, true] {
            let source = dir.join(if with_mixer { "mixer.flp" } else { "bare.flp" });
            let mut original = project.clone();
            if with_mixer {
                original
                    .arrangements
                    .push(flp::project::default_arrangement());
            }
            let mut file = flp::project::create(&original).unwrap();
            test_flp_for_import(&mut file);
            let events = file
                .chunks
                .iter_mut()
                .find_map(|chunk| match &mut chunk.body {
                    flp::ChunkBody::Events(events) => Some(events),
                    _ => None,
                })
                .unwrap();
            if with_mixer {
                // A mixer can be present in a project with no playlist.
                let start = events.iter().position(|event| event.id == 99).unwrap();
                let mixer = events.iter().position(|event| event.id == 103).unwrap();
                events.drain(start..mixer);
            }
            let end = events.iter().position(|event| event.id == 51).unwrap();
            events.insert(end, flp::Event::new(63, flp::Value::U8(42)));
            events.push(flp::Event::new(62, flp::Value::U8(99)));
            std::fs::write(&source, file.to_bytes().unwrap()).unwrap();

            for background in [false, true] {
                let target = dir.join(format!("saved-{with_mixer}-{background}.hz"));
                let opened = read_with_metadata(&source).unwrap();
                assert!(opened.project.arrangements.is_empty());
                assert_eq!(opened.project.mixer.is_empty(), !with_mixer);
                let mut session = crate::session::Session::new(
                    opened.project.clone(),
                    crate::transport::Transport::new(None),
                    settings.clone(),
                );
                open_in_with_metadata(
                    &mut session,
                    opened.file,
                    opened.project,
                    source.clone(),
                    opened.metadata,
                );
                let mut arrangement = flp::project::default_arrangement();
                arrangement
                    .clips
                    .push(model::Clip::new(0, 96, 1, model::ClipSource::Channel(0)));
                session
                    .project
                    .project_mut_for_test()
                    .arrangements
                    .push(arrangement);
                if !with_mixer {
                    session.project.project_mut_for_test().mixer = project.mixer.clone();
                }
                session
                    .project
                    .project_mut_for_test()
                    .reorder_channels(&[1, 0]);
                if background {
                    let snapshot =
                        prepare_save_snapshot(&mut session, &target, 1, Vec::new(), &mut |_| {})
                            .unwrap();
                    execute_save_snapshot(snapshot).unwrap();
                } else {
                    save(&mut session, &target).0.unwrap();
                }
                let saved = flp::FlpFile::parse(&hz::read_project(&target).unwrap()).unwrap();
                let restored = flp::project::load(&saved).unwrap();
                assert_eq!(restored.arrangements.len(), 1);
                assert_eq!(restored.mixer.len(), project.mixer.len());
                assert_eq!(
                    restored.arrangements[0].clips[0].source,
                    model::ClipSource::Channel(1)
                );
                assert!(
                    saved
                        .events()
                        .any(|event| event.id == 62 && event.value == flp::Value::U8(99))
                );
                let mut channel = None;
                let mut found = None;
                for event in saved.events() {
                    if event.id == 64 {
                        channel = match event.value {
                            flp::Value::U16(index) => Some(index),
                            _ => None,
                        };
                    }
                    if event.id == 63 && event.value == flp::Value::U8(42) {
                        found = channel;
                    }
                }
                assert_eq!(found, Some(1), "opaque events follow the original channel");
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn background_save_moves_opaque_channel_events_with_their_source() {
        let dir =
            std::env::temp_dir().join(format!("haze-save-channel-origins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.flp");
        let target = dir.join("saved.hz");
        let settings = crate::settings_file::SettingsStore::memory();
        let mut project = crate::projects::default_project(&settings);
        project
            .channels
            .push(crate::projects::sampler_channel(1, "Second", 2));
        project
            .arrangements
            .push(flp::project::default_arrangement());
        let mut file = flp::project::create(&project).unwrap();
        test_flp_for_import(&mut file);
        let events = file
            .chunks
            .iter_mut()
            .find_map(|chunk| match &mut chunk.body {
                flp::ChunkBody::Events(events) => Some(events),
                _ => None,
            })
            .unwrap();
        let end = events.iter().position(|event| event.id == 51).unwrap();
        events.insert(end, flp::Event::new(63, flp::Value::U8(42)));
        std::fs::write(&source, file.to_bytes().unwrap()).unwrap();
        let opened = read_with_metadata(&source).unwrap();
        let mut session = crate::session::Session::new(
            opened.project.clone(),
            crate::transport::Transport::new(None),
            settings,
        );
        open_in_with_metadata(
            &mut session,
            opened.file,
            opened.project,
            source,
            opened.metadata,
        );
        session
            .project
            .project_mut_for_test()
            .reorder_channels(&[1, 0]);
        let snapshot =
            prepare_save_snapshot(&mut session, &target, 1, Vec::new(), &mut |_| {}).unwrap();
        execute_save_snapshot(snapshot).unwrap();
        let saved = flp::FlpFile::parse(&hz::read_project(&target).unwrap()).unwrap();
        let mut channel = None;
        let mut found = None;
        for event in saved.events() {
            if event.id == 64 {
                channel = match event.value {
                    flp::Value::U16(index) => Some(index),
                    _ => None,
                };
            }
            if event.id == 63 && event.value == flp::Value::U8(42) {
                found = channel;
            }
        }
        assert_eq!(
            found,
            Some(1),
            "opaque events must follow the original first channel"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn imported_flp_is_never_overwritten_by_save() {
        let dir =
            std::env::temp_dir().join(format!("haze-save-import-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.flp");
        let target = dir.join("copy.hz");
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let mut file = flp::project::create(&project).unwrap();
        test_flp_for_import(&mut file);
        let bytes = file.to_bytes().unwrap();
        std::fs::write(&source, &bytes).unwrap();
        let opened = read_with_metadata(&source).unwrap();
        let mut session = crate::session::Session::new(
            opened.project.clone(),
            crate::transport::Transport::new(None),
            settings,
        );
        open_in_with_metadata(
            &mut session,
            opened.file,
            opened.project,
            source.clone(),
            opened.metadata,
        );
        assert!(prepare_save_snapshot(&mut session, &source, 1, Vec::new(), &mut |_| {}).is_err());
        assert!(save(&mut session, &source).0.is_err());
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        let snapshot =
            prepare_save_snapshot(&mut session, &target, 2, Vec::new(), &mut |_| {}).unwrap();
        execute_save_snapshot(snapshot).unwrap();
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        assert!(hz::read_project(&target).is_ok());
        // Adopting the HZ destination must not unprotect the imported source.
        session.path = Some(target.clone());
        assert!(prepare_save_snapshot(&mut session, &source, 3, Vec::new(), &mut |_| {}).is_err());
        assert!(save(&mut session, &source).0.is_err());
        let export = dir.join("separate.flp");
        assert!(prepare_save_snapshot(&mut session, &export, 4, Vec::new(), &mut |_| {}).is_ok());
        assert_eq!(std::fs::read(&source).unwrap(), bytes);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn background_saves_advance_identity_and_save_as_creates_lineage() {
        let dir = std::env::temp_dir().join(format!("haze-save-identity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("song.hz");
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let mut session =
            crate::session::Session::new(project, crate::transport::Transport::new(None), settings);
        let snapshot = prepare_save_snapshot_with_mode(
            &mut session,
            &target,
            1,
            Vec::new(),
            &mut |_| {},
            SaveMode::SaveAs,
        )
        .unwrap();
        let first = snapshot.project_identity.clone().unwrap();
        execute_save_snapshot(snapshot).unwrap();
        adopt_project_identity(&mut session, Some(first.clone()));
        session.path = Some(target.clone());
        adopt_disk_identity(&mut session, hz::target_identity(&target).unwrap());
        let snapshot = prepare_save_snapshot_with_mode(
            &mut session,
            &target,
            2,
            Vec::new(),
            &mut |_| {},
            SaveMode::Save,
        )
        .unwrap();
        let second = snapshot.project_identity.clone().unwrap();
        assert_eq!(second.project_id, first.project_id);
        assert_eq!(second.revision, first.revision + 1);
        execute_save_snapshot(snapshot).unwrap();
        adopt_project_identity(&mut session, Some(second.clone()));
        adopt_disk_identity(&mut session, hz::target_identity(&target).unwrap());
        let snapshot = prepare_save_snapshot_with_mode(
            &mut session,
            &target,
            3,
            Vec::new(),
            &mut |_| {},
            SaveMode::SaveAs,
        )
        .unwrap();
        let copy = snapshot.project_identity.clone().unwrap();
        assert_ne!(copy.project_id, second.project_id);
        assert_eq!(
            copy.derived_from.as_deref(),
            Some(second.project_id.as_str())
        );
        assert_eq!(copy.revision, 1);
        execute_save_snapshot(snapshot).unwrap();
        assert_eq!(
            read_with_metadata(&target)
                .unwrap()
                .metadata
                .project_identity,
            Some(copy)
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn async_save_snapshot_rejects_external_destination_change() {
        let dir =
            std::env::temp_dir().join(format!("haze-project-save-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("race.hz");
        std::fs::write(&target, b"existing").unwrap();
        let target_identity = hz::target_identity(&target).unwrap();
        let mut project = model::Project {
            ppq: 96,
            tempo: Some(140.0),
            ..model::Project::default()
        };
        project
            .channels
            .push(crate::projects::sampler_channel(0, "Race", 1));
        let snapshot = SaveSnapshot {
            revision: 8,
            target: target.clone(),
            previous_hz: None,
            backup_dir: None,
            target_identity,
            project_identity: Some(hz::ProjectIdentity::new()),
            hz_metadata: Default::default(),
            project,
            file: None,
            extra: Vec::new(),
            asset_paths: Vec::new(),
        };
        std::fs::write(&target, b"externally replaced").unwrap();
        let error = execute_save_snapshot(snapshot).unwrap_err();
        assert!(error.contains("changed externally"));
        assert_eq!(std::fs::read(&target).unwrap(), b"externally replaced");
    }

    #[test]
    fn hz_project_is_read_through_project_io() {
        let dir = std::env::temp_dir().join(format!("haze-project-io-hz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("roundtrip.hz");
        let file = flp::FlpFile::parse(&{
            let mut bytes = Vec::new();
            bytes.extend_from_slice(b"FLhd");
            bytes.extend_from_slice(&6u32.to_le_bytes());
            bytes.extend_from_slice(&[0, 0, 0, 0, 96, 0]);
            bytes.extend_from_slice(b"FLdt");
            bytes.extend_from_slice(&3u32.to_le_bytes());
            bytes.extend_from_slice(&[64, 0x8c, 0]);
            bytes
        })
        .unwrap();
        let flp_bytes = file.to_bytes().unwrap();
        hz::write_atomic(
            &path,
            "Haze test",
            "hz-test",
            96,
            Some(140.0),
            &flp_bytes,
            &[],
            &[],
        )
        .unwrap();
        let (_read_file, project, _converted) = read(&path).unwrap();
        assert_eq!(project.ppq, 96);
        let backup = path.with_extension("hz.bak");
        std::fs::copy(&path, &backup).unwrap();
        assert!(is_hz_backup(&backup));
        assert_eq!(read_with_metadata(&backup).unwrap().project.ppq, 96);
        let settings = crate::settings_file::SettingsStore::memory();
        let mut session =
            crate::session::Session::new(project, crate::transport::Transport::new(None), settings);
        open_headless(&mut session, &backup).unwrap();
        assert_eq!(
            session.path, None,
            "a backup must not become the save destination"
        );
        let original = std::fs::read(&backup).unwrap();
        assert!(save(&mut session, &backup).0.is_err());
        assert_eq!(std::fs::read(&backup).unwrap(), original);
    }

    #[test]
    fn project_file_size_limit_accepts_boundary_and_rejects_larger_files() {
        assert!(!project_size_exceeds_limit(MAX_PROJECT_FILE_BYTES));
        assert!(project_size_exceeds_limit(MAX_PROJECT_FILE_BYTES + 1));
    }

    #[test]
    fn hz_over_64_mib_is_not_subject_to_legacy_file_size_limit() {
        let dir =
            std::env::temp_dir().join(format!("haze-project-io-large-hz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("large.hz");
        let mut project = vec![0u8; (MAX_PROJECT_FILE_BYTES as usize).saturating_add(1024 * 1024)];
        let mut state = 0x1234_5678u32;
        for byte in &mut project {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *byte = (state >> 24) as u8;
        }
        hz::write_atomic(
            &path,
            "Haze test",
            "large-hz-test",
            96,
            Some(140.0),
            &project,
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(hz::read_project(&path).unwrap(), project);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn consecutive_save_close_reopen_edit_save_preserves_full_project_integrity() {
        let dir =
            std::env::temp_dir().join(format!("haze-multi-cycle-integrity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let hz_path = dir.join("song.hz");
        let wav_path = dir.join("tone.wav");
        let wav_samples: Vec<u8> = (0..1000u32)
            .flat_map(|i| (((i as f32 * 0.1).sin() * 12_000.0) as i16).to_le_bytes())
            .collect();
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + wav_samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&[1, 0, 1, 0]);
        wav.extend_from_slice(&44100u32.to_le_bytes());
        wav.extend_from_slice(&88200u32.to_le_bytes());
        wav.extend_from_slice(&[2, 0, 16, 0]);
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(wav_samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(&wav_samples);
        std::fs::write(&wav_path, &wav).unwrap();

        // Cycle 1: build rich initial project and save via async snapshot path.
        let st1 = crate::settings_file::SettingsStore::memory();
        let mut s1 = crate::session::Session::new(
            crate::projects::default_project(&st1),
            crate::transport::Transport::new(None),
            st1,
        );
        {
            let tpl = crate::projects::test_project().channels[0].clone();
            let p = s1.project.project_mut_for_test();
            p.ppq = 192;
            p.tempo = Some(128.5);
            // Channels: 0 sampler, 1 audio clip, 2 automation.
            let mut audio_ch = model::Channel {
                index: 1,
                kind: model::ChannelKind::AudioClip,
                sample_path: Some(wav_path.to_string_lossy().into_owned()),
                mixer_track: 2,
                ..tpl.clone()
            };
            audio_ch.sound.stretch = [0x0010_0000, 300, 6, 0];
            let auto_ch = model::Channel {
                index: 2,
                kind: model::ChannelKind::Automation,
                name: Some("VolAuto".into()),
                ..tpl
            };
            p.channels.push(audio_ch);
            p.channels.push(auto_ch);
            p.mixer[1].routes = vec![2, 0];
            p.mixer[1].send_levels = vec![(2, 0.5), (0, 0.8)]; // sidechain/send + main
            p.mixer[2].routes = vec![0];
            p.mixer[2].volume = Some(0.65);
            p.mixer[2].pan = Some(-0.25);

            // Unsorted notes & controls in pattern 1.
            let mut n_late = model::Note::step(0, 384);
            n_late.key = 64;
            n_late.velocity = 90;
            let mut n_early = model::Note::step(0, 48);
            n_early.key = 60;
            n_early.velocity = 110;
            p.patterns[0].notes.extend([n_late, n_early]);
            p.patterns[0]
                .controls
                .push(model::ControlPoint::new(192, 0, 0, 120));
            p.patterns[0]
                .controls
                .push(model::ControlPoint::new(48, 0, 0, 80));

            // Audio clip with fades, gain, window, pitch, pan, reverse, and subticks.
            let mut clip = model::Clip::new(192, 384, 1, model::ClipSource::Channel(1));
            clip.set_fade_in(Some((12.5, 0.2)));
            clip.set_fade_out(Some((18.0, -0.3)));
            clip.set_gain(0.75);
            clip.window = Some((10.0, 220.0));
            clip.set_pitch_semitones(-2);
            clip.set_fine_cents(15);
            clip.set_clip_pan(0.35);
            clip.set_reversed(true);
            clip.set_precise_range(192.25, 576.75);
            if p.arrangements.is_empty() {
                p.arrangements.push(flp::project::default_arrangement());
            }
            p.arrangements[0].clips.push(clip);

            let auto = flp::project::new_automation(
                2,
                model::target::mixer(2, model::target::MIXER_VOLUME),
                0.65,
                8.0,
            );
            p.automations.push(auto);
        }
        crate::control::settle_in(&mut s1);
        let extra1 =
            crate::haze_state::events_in(&s1, &s1.plugins, &crate::haze_state::Looks::none());
        let snap1 = prepare_save_snapshot_with_mode(
            &mut s1,
            &hz_path,
            1,
            extra1,
            &mut |_| {},
            SaveMode::SaveAs,
        )
        .unwrap();
        let saved1 = execute_save_snapshot_tracked(snap1, || false, |_| {}).unwrap();
        adopt_async_save(&mut s1, saved1, true);
        s1.path = Some(hz_path.clone());
        assert_eq!(
            s1.project
                .channels
                .iter()
                .map(|c| c.rack.origin)
                .collect::<Vec<_>>(),
            [Some(0), Some(1), Some(2)]
        );

        // Reorder channels (swap 1 & 2) + delete mixer track 1 -> save AGAIN from live session via async worker!
        let map = [Some(0), Some(2), Some(1)];
        crate::edit::rack::remap_in(&mut s1, &map);
        let _ = crate::edit::mixer::delete_track_in(&mut s1, 1);
        crate::control::settle_in(&mut s1);
        let extra2 =
            crate::haze_state::events_in(&s1, &s1.plugins, &crate::haze_state::Looks::none());
        let snap2 = prepare_save_snapshot_with_mode(
            &mut s1,
            &hz_path,
            2,
            extra2,
            &mut |_| {},
            SaveMode::Save,
        )
        .unwrap();
        let saved2 = execute_save_snapshot_tracked(snap2, || false, |_| {}).unwrap();
        adopt_async_save(&mut s1, saved2, true);
        drop(s1);

        // Close & reopen into a brand new Session, verify everything survived channel swap & mixer delete!
        let st2 = crate::settings_file::SettingsStore::memory();
        let mut s2 = crate::session::Session::new(
            crate::projects::default_project(&st2),
            crate::transport::Transport::new(None),
            st2,
        );
        open_headless(&mut s2, &hz_path).unwrap();
        assert_eq!(s2.project.ppq, 192);
        assert_eq!(s2.project.tempo, Some(128.5));
        assert_eq!(s2.project.channels.len(), 3);
        assert_eq!(s2.project.channels[1].kind, model::ChannelKind::Automation);
        assert_eq!(s2.project.channels[2].kind, model::ChannelKind::AudioClip);
        // After deleting mixer track 1, track 2 shifted to mixer track 1.
        assert_eq!(s2.project.channels[2].mixer_track, 1);
        assert_eq!(
            s2.project.channels[2].sound.stretch,
            [0x0010_0000, 300, 6, 0]
        );
        assert!((s2.project.mixer[1].volume.unwrap_or_default() - 0.65).abs() < 1e-3);
        assert!((s2.project.mixer[1].pan.unwrap_or_default() + 0.25).abs() < 1e-3);
        let auto = s2
            .project
            .automation(1)
            .expect("automation channel shifted from 2 to 1");
        assert_eq!(
            auto.targets,
            vec![model::target::mixer(1, model::target::MIXER_VOLUME)]
        );
        let clip = s2.project.arrangements[0].clips[0];
        assert_eq!(clip.source, model::ClipSource::Channel(2));
        assert_eq!(clip.props.semitones, -2);
        assert_eq!(clip.props.cents, 15);
        assert_eq!(clip.props.pan, 35);
        assert!(clip.props.reverse);
        assert!((clip.fade_in().unwrap().0 - 12.5).abs() < 0.01);
        assert!((clip.fade_out().unwrap().0 - 18.0).abs() < 0.01);
        assert!((clip.gain() - 0.75).abs() < 1e-4);
        assert_eq!(clip.window, Some((10.0, 220.0)));
        assert!((clip.precise_range().0 - 192.25).abs() < 1e-3);
        assert!((clip.precise_range().1 - 576.75).abs() < 1e-3);

        // Edit reopened project (add a clip, change tempo, delete channel 0) -> save cycle 3 -> reopen again!
        s2.set_tempo(142.0);
        crate::edit::rack::remap_in(&mut s2, &[None, Some(0), Some(1)]);
        crate::control::settle_in(&mut s2);
        let (res3, msg3) = save(&mut s2, &hz_path);
        assert!(res3.is_ok(), "{msg3}");
        drop(s2);

        let st3 = crate::settings_file::SettingsStore::memory();
        let mut s3 = crate::session::Session::new(
            crate::projects::default_project(&st3),
            crate::transport::Transport::new(None),
            st3,
        );
        open_headless(&mut s3, &hz_path).unwrap();
        assert_eq!(s3.project.tempo, Some(142.0));
        assert_eq!(s3.project.channels.len(), 2);
        assert_eq!(s3.project.channels[0].kind, model::ChannelKind::Automation);
        assert_eq!(s3.project.channels[1].kind, model::ChannelKind::AudioClip);
        assert!(
            s3.project.patterns[0].notes.is_empty(),
            "deleted channel 0's notes dropped"
        );
        assert_eq!(
            s3.project.arrangements[0].clips[0].source,
            model::ClipSource::Channel(1)
        );
        assert!(s3.project.arrangements[0].clips[0].props.reverse);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
