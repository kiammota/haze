// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Opening and saving, the session's half: a project file read into the session, and the project as playback and the
//! hosted plugins have it written to a file. The interface adds what is its own (the views, Haze's state, the
//! time spent: `App::open`, `App::write_project`).

use model::Project;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::session::Session;

/// Only project loading and saving may construct this permit.
pub(crate) struct ProjectIoWrite(());
const PROJECT_IO_WRITE: ProjectIoWrite = ProjectIoWrite(());

/// FLP bytes kept for parsing; larger projects are refused before allocating the read buffer.
pub const MAX_PROJECT_FILE_BYTES: u64 = 64 * 1024 * 1024;

fn project_size_exceeds_limit(size: u64) -> bool {
    size > MAX_PROJECT_FILE_BYTES
}

/// Sampler channels keep their sample and settings in Lemon Sampler: copied to the channel so the FLP stores them.
pub fn store_samplers(ses: &mut Session) {
    crate::control::host::host_commands(ses);
    ses.plugins.sync_sampler_models(&ses.settings, &ses.project.channels);
    store_samplers_in(ses.project.for_project_io(&PROJECT_IO_WRITE), &ses.settings, &ses.plugins, &ses.hosted_rows);
}

fn store_samplers_in(
    project: &mut Project,
    settings: &crate::settings_file::SettingsStore,
    plugins: &crate::plugins::Plugins,
    hosted_rows: &[usize],
) {
    for &row in hosted_rows {
        if project.channels.get(row).is_some_and(|c| c.kind.is_sampler()) {
            let lemon = plugins.descriptor(row).is_some_and(|d| d.name == crate::plugins::LEMON_SAMPLER);
            if lemon && let Some(st) = plugins.state(row) {
                crate::plugins::store_sampler(settings, &mut project.channels[row], &st);
            }
            if let Some(p) = plugins.sampler_path(row) {
                // A placeholder path that still names the same file is kept as the project wrote it.
                let ch = &mut project.channels[row];
                if ch.sample_path.as_deref().is_some_and(|old| crate::plugins::resolve_sample(settings, old) == p) {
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
    store_builtin_states_in(ses.project.for_project_io(&PROJECT_IO_WRITE), &ses.settings, &ses.plugins);
}

fn store_builtin_states_in(
    project: &mut Project,
    settings: &crate::settings_file::SettingsStore,
    plugins: &crate::plugins::Plugins,
) {
    use crate::plugins::{EDISON_FILE_NAME, EQ_FILE_NAME};
    for key in plugins.hosted.keys().copied().filter(|&k| k >= crate::plugins::FX_KEY).collect::<Vec<_>>() {
        let Some((t, k)) = crate::plugins::fx_of(key) else { continue };
        let Some(slot) = project.mixer.iter_mut().find(|m| m.index == t).and_then(|m| m.slots[usize::from(k)].as_mut())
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
    pub target_identity: Option<hz::TargetIdentity>,
    pub hz_metadata: std::sync::Arc<hz::HazeMetadata>,
    pub project: model::Project,
    pub file: Option<flp::FlpFile>,
    pub extra: Vec<flp::Event>,
    pub asset_paths: Vec<(String, PathBuf)>,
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

/// Captures a coherent save snapshot on the UI thread. Serialization, compression, hashing and disk I/O run outside.
pub fn prepare_save_snapshot(
    ses: &mut Session,
    target: &Path,
    revision: u64,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
) -> Result<SaveSnapshot, String> {
    hazelog::info!("Project Save snapshot start target={} revision={}", target.display(), revision);
    // Commands may have been applied to the project just before Save, with plugin edits still queued.
    crate::control::host::host_commands(ses);
    let tempo = ses.tempo();
    ses.plugins.sync_sampler_models(&ses.settings, &ses.project.channels);

    let lacks_playlist =
        ses.file.as_ref().and_then(|f| flp::project::load(f).ok()).is_some_and(|p| p.arrangements.is_empty())
            && !ses.project.arrangements.is_empty();
    let mut project = ses.project.clone();
    store_samplers_in(&mut project, &ses.settings, &ses.plugins, &ses.hosted_rows);
    store_builtin_states_in(&mut project, &ses.settings, &ses.plugins);
    project.tempo = Some(tempo);
    project.song_mode.get_or_insert(false);
    settle_origins(&mut project);
    if project.arrangements.is_empty() {
        project.arrangements.push(flp::project::default_arrangement());
    }
    crate::edit::rack::as_saved(&mut project);
    crate::project_plugins::store_hosted(&mut project, &ses.plugins);
    edit(&mut project);

    let file = if ses.file.is_none() || lacks_playlist { None } else { ses.file.clone() };
    let target_identity = hz::target_identity(target)?;
    let asset_paths = asset_paths(&ses.settings, &project);

    Ok(SaveSnapshot {
        revision,
        target: target.to_path_buf(),
        target_identity,
        hz_metadata: ses.hz_metadata.clone(),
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
pub fn execute_save_snapshot_cancelled(snapshot: SaveSnapshot, cancelled: impl Fn() -> bool) -> Result<u64, String> {
    execute_save_snapshot_with_progress(snapshot, cancelled, |_| {})
}

/// Coarse stages of a save running outside the interface thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveStage {
    Serializing,
    ReadingAssets,
    Writing,
}

/// Executes a cancellable save, reporting each stage before its work begins.
pub fn execute_save_snapshot_with_progress(
    snapshot: SaveSnapshot,
    cancelled: impl Fn() -> bool,
    progress: impl Fn(SaveStage),
) -> Result<u64, String> {
    save_not_cancelled(&cancelled)?;
    progress(SaveStage::Serializing);
    hazelog::info!(
        "Project Save worker execute target={} existed={}",
        snapshot.target.display(),
        snapshot.target_identity.is_some()
    );
    check_target(&snapshot.target, snapshot.target_identity)?;
    let project = snapshot.project;
    let mut file = if let Some(file) = snapshot.file {
        file
    } else {
        flp::project::create(&project).map_err(|error| error.to_string())?
    };
    save_not_cancelled(&cancelled)?;
    flp::project::apply(&project, &mut file).map_err(|error| error.to_string())?;
    save_not_cancelled(&cancelled)?;
    lemon_or_flp(&mut file, &snapshot.target, snapshot.extra).map_err(|error| error.to_string())?;
    let bytes = file.to_bytes().map_err(|error| error.to_string())?;
    save_not_cancelled(&cancelled)?;
    if crate::project_files::is_hz(&snapshot.target) {
        let plugin_states = hz_plugin_states(&project);
        progress(SaveStage::ReadingAssets);
        let assets = load_hz_assets_cancelled(&snapshot.asset_paths, &cancelled)?;
        save_not_cancelled(&cancelled)?;
        progress(SaveStage::Writing);
        check_target(&snapshot.target, snapshot.target_identity)?;
        hazelog::info!("Project Save HZ writer start target={} flp_bytes={}", snapshot.target.display(), bytes.len());
        let result = hz::write_atomic_complete_with_metadata_checked(
            &snapshot.target,
            crate::version::VERSION,
            snapshot.target.file_stem().unwrap_or_default().to_string_lossy().as_ref(),
            project.ppq,
            project.tempo,
            &bytes,
            &plugin_states,
            &assets,
            &hz_compact_patterns(&project),
            &hz_compact_automations(&project),
            &snapshot.hz_metadata,
            &cancelled,
            snapshot.target_identity,
        );
        match result {
            Ok(_) => {
                let size =
                    std::fs::metadata(&snapshot.target).ok().map_or(bytes.len() as u64, |metadata| metadata.len());
                hazelog::info!("Project Save HZ writer success target={} size={}", snapshot.target.display(), size);
                Ok(size)
            }
            Err(error) => {
                hazelog::error!("Project Save HZ writer failed target={} error={}", snapshot.target.display(), error);
                Err(error)
            }
        }
    } else {
        progress(SaveStage::Writing);
        crate::replace_file::replace_checked(&snapshot.target, &bytes, &cancelled, || {
            check_target(&snapshot.target, snapshot.target_identity).map_err(std::io::Error::other)
        })
        .map(|_| bytes.len() as u64)
        .map_err(|error| error.to_string())
    }
}

fn save_not_cancelled(cancelled: &impl Fn() -> bool) -> Result<(), String> {
    if cancelled() { Err("Project saving cancelled".into()) } else { Ok(()) }
}

/// Writes the project to `target`; `before` is the project before the interface stored its part, `extra` Lemon
/// Studio's own events (`lemon_state::events`) and `edit` the interface's change to the copy written. Returns the size
/// written, or why not, and what the status bar says.
pub fn write_in(
    ses: &mut Session,
    target: &Path,
    before: model::Project,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
) -> (Result<u64, String>, String) {
    store_builtin_states(ses);
    let tempo = ses.tempo();
    ses.project.write_for_project_io(&PROJECT_IO_WRITE, |p| p.tempo.replace(tempo) != Some(tempo));
    // Kept as the project says, or pattern mode, as a new project's (an unsaved change of none).
    ses.project.write_for_project_io(&PROJECT_IO_WRITE, |p| {
        let unset = p.song_mode.is_none();
        p.song_mode.get_or_insert(false);
        unset
    });
    if ses.project != before {
        ses.dirty = true;
    }
    // A file Haze made before the project had a playlist has no arrangement block (FL's files always have
    // one): build it again from the model, which holds everything that file stored.
    let lacks_playlist =
        ses.file.as_ref().and_then(|f| flp::project::load(f).ok()).is_some_and(|p| p.arrangements.is_empty())
            && !ses.project.arrangements.is_empty();
    // A project that was not opened from a file gets a new FLP built from the model.
    let mut file = if ses.file.is_none() || lacks_playlist {
        // The new file's blocks are the model's channels and mixer tracks in order.
        crate::project_io::settle_origins(ses.project.for_project_io(&PROJECT_IO_WRITE));
        // FL's files always have a playlist, and the mixer is stored after it (spec: flp/events/mixer.md).
        if ses.project.arrangements.is_empty() {
            ses.project.for_project_io(&PROJECT_IO_WRITE).arrangements.push(flp::project::default_arrangement());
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
    // Hosted CLAP / VST3 plugins are written as wrapped plugins with their current state (spec: flp/events/plugins.md).
    let mut proj = ses.project.clone();
    crate::edit::rack::as_saved(&mut proj);
    crate::project_plugins::store_hosted(&mut proj, &ses.plugins);
    edit(&mut proj);
    // Added mixer tracks are written before the hidden last track (spec: flp/events/mixer.md "Adding tracks").
    let result = flp::project::apply(&proj, &mut file)
        .map_err(|e| e.to_string())
        .and_then(|()| crate::project_io::lemon_or_flp(&mut file, target, extra))
        .and_then(|()| file.to_bytes().map_err(|e| e.to_string()))
        .and_then(|b| {
            if crate::project_files::is_hz(target) {
                let plugin_states = hz_plugin_states(&proj);
                let assets = load_hz_assets(&asset_paths(&ses.settings, &proj))?;
                hz::write_atomic_complete_with_metadata(
                    target,
                    crate::version::VERSION,
                    target.file_stem().unwrap_or_default().to_string_lossy().as_ref(),
                    proj.ppq,
                    proj.tempo,
                    &b,
                    &plugin_states,
                    &assets,
                    &hz_compact_patterns(&proj),
                    &hz_compact_automations(&proj),
                    &ses.hz_metadata,
                )
                .map(|_| std::fs::metadata(target).ok().map_or(b.len() as u64, |m| m.len()))
                .map_err(|e| e.to_string())
            } else {
                crate::replace_file::replace(target, &b).map(|()| b.len() as u64).map_err(|e| e.to_string())
            }
        });
    let message = match &result {
        Ok(_) if lost.is_empty() => format!("Saved {}", target.display()),
        Ok(_) => format!("Saved {} (not stored yet: {})", target.display(), lost.join(", ")),
        Err(e) => format!("Save failed: {e}"),
    };
    if result.is_ok() {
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
    ses.rec.forget();
    ses.perform = crate::perform::Perform::default();
    ses.pat_pos = 0;
    ses.song_pos = 0;
    ses.history.reset();
    ses.control.reset();
}

/// `project`, read from `file` at `path`, becomes the session's, after `leave_in`. The interface then sets its views
/// (`App::open`) and starts the loading (`start_loading`).
pub fn open_in(ses: &mut Session, file: flp::FlpFile, project: model::Project, path: std::path::PathBuf) {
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
    ses.project.for_project_io(&PROJECT_IO_WRITE).work_time.get_or_insert_with(crate::project_info::work_time_now);
    ses.file = Some(file);
    ses.path = Some(path);
    ses.control.event(
        &crate::control::By::User,
        "opened",
        ses.path.as_ref().map_or(String::new(), |p| p.display().to_string()),
        Vec::new(),
    );
    // Live notes use the new project.
    ses.dirty = true;
    // Ids for what the file holds, before Haze's own state (which names channels by position) is applied.
    ses.control.settle(ses.project.for_project_io(&PROJECT_IO_WRITE));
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
    pub warning: Option<String>,
}

pub fn read_with_metadata(path: &Path) -> Result<OpenedProject, (String, Option<String>)> {
    read_with_metadata_cancelled(path, None, |_, _| {}, || false)
}

pub fn read_with_metadata_cancelled(
    path: &Path,
    associated_hz: Option<&Path>,
    mut progress: impl FnMut(&str, f32),
    cancelled: impl Fn() -> bool,
) -> Result<OpenedProject, (String, Option<String>)> {
    let (file, project, converted) = read_with_progress_cancelled(path, &mut progress, &cancelled)?;
    if cancelled() {
        return Err(("Project opening cancelled".into(), None));
    }
    let mut adopted_hz = None;
    let mut warning = None;
    let metadata = if crate::project_files::is_hz(path) {
        progress("Reading project metadata", 0.98);

        hz::read_metadata_cancelled(path, &cancelled)
            .map_err(|error| (format!("Could not read HZ metadata: {error}"), None))?
    } else if let Some(associated) = associated_hz.filter(|_| crate::project_files::is_flp(path)) {
        progress("Reading associated HZ metadata", 0.98);
        match hz::read_metadata_cancelled(associated, &cancelled) {
            Ok(metadata) => {
                adopted_hz = Some(associated.to_path_buf());
                metadata
            }
            Err(error) => {
                warning = Some(format!("Could not use associated HZ {}: {error}", associated.display()));
                Default::default()
            }
        }
    } else {
        Default::default()
    };
    if !metadata.opaque_entries.is_empty() {
        hazelog::warn!(
            "HZ contains {} invalid metadata entries, preserving their bytes",
            metadata.opaque_entries.len()
        );
    }
    if cancelled() {
        return Err(("Project opening cancelled".into(), None));
    }
    Ok(OpenedProject { file, project, converted, metadata, associated_hz: adopted_hz, warning })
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
    mut progress: impl FnMut(&str, f32),
    cancelled: impl Fn() -> bool,
) -> Result<(flp::FlpFile, model::Project, bool), (String, Option<String>)> {
    let native = if crate::project_files::is_hz(path) {
        progress("Reading HZ container", 0.0);
        hz::read_project(path).map_err(|e| (e, None))?
    } else {
        let mut file = std::fs::File::open(path).map_err(|e| (e.to_string(), None))?;
        let size = file.metadata().ok().map(|m| m.len());
        if size.is_some_and(project_size_exceeds_limit) {
            return Err((
                format!("Project file exceeds the safe loading limit of {} MiB", MAX_PROJECT_FILE_BYTES >> 20),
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
                    format!("Project file exceeds the safe loading limit of {} MiB", MAX_PROJECT_FILE_BYTES >> 20),
                    None,
                ));
            }
            bytes.try_reserve(n).map_err(|e| (format!("Could not allocate memory for project: {e}"), None))?;
            bytes.extend_from_slice(&chunk[..n]);
            read = read.saturating_add(n as u64);
            let p = size.filter(|&s| s > 0).map_or(0.1, |s| (read as f32 / s as f32).clamp(0.0, 1.0));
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
    let mut f = flp::FlpFile::parse(&native).map_err(|e| (e.to_string(), None))?;
    if cancelled() {
        return Err(("Project opening cancelled".into(), None));
    }
    progress("Checking project layout", 0.55);
    let upgraded = flp::project::upgrade(&mut f);
    if cancelled() {
        return Err(("Project opening cancelled".into(), None));
    }
    progress("Building project", 0.75);
    let result = match upgraded.and_then(|converted| Ok((flp::project::load(&f)?, converted))) {
        Ok((mut p, converted)) => {
            if crate::project_files::is_hz(path) {
                progress("Restoring embedded samples", 0.9);
                crate::project_assets::restore(path, &mut p, &crate::project_assets::cache_dir(), &cancelled)
                    .map_err(|error| (error, None))?;
            }
            #[cfg(feature = "stock-vocal-tune")]
            let p = if !crate::project_files::is_hz(path) { crate::pitcher::convert(p) } else { p };
            Ok((f, p, converted))
        }
        Err(flp::project::ProjectError::LegacyLayout(v)) => {
            Err((flp::project::ProjectError::LegacyLayout(v.clone()).to_string(), Some(v)))
        }
        Err(e) => Err((e.to_string(), None)),
    };
    if result.is_ok() {
        progress("Project ready", 1.0);
    }
    result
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
/// interface's choices is what a new interface starts with (`lemon_state::Looks::none`), and the time spent is the
/// project's. On success the project counts as saved. Returns the size written, or why not, and what was said.
pub fn save(ses: &mut Session, target: &Path) -> (Result<u64, String>, String) {
    store_samplers(ses);
    let before = ses.project.clone();
    let looks = crate::lemon_state::Looks::none();
    let extra = crate::lemon_state::events_in(ses, &ses.plugins, &looks);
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
pub fn mark_saved(ses: &mut Session, looks: &crate::lemon_state::Looks) {
    // New things get their ids before the copy, so ids alone are no unsaved change.
    let control = &mut ses.control;
    ses.project.write_for_project_io(&PROJECT_IO_WRITE, |p| control.settle(p));
    ses.saved = (ses.project.clone(), ses.tempo(), crate::lemon_state::saved_form_in(ses, &ses.plugins, looks));
    ses.plugin_edited = false;
}

/// Opens the project file at `path` without an interface (`--render`, `--serve`): read, made the session's with what a
/// `.lemon` file keeps of the project, Patcher slots as containers, counted as saved, and loading. Returns what an
/// interface would say, or why it could not open.
pub fn open_headless(ses: &mut Session, path: &Path) -> Result<String, String> {
    let OpenedProject { file, project, metadata, .. } =
        read_with_metadata(path).map_err(|(e, _)| format!("Could not open {}: {e}", path.display()))?;
    open_in_with_metadata(ses, file, project, path.to_path_buf(), metadata);
    if let Some(f) = ses.file.take() {
        crate::lemon_state::apply_session(ses, &f);
        ses.file = Some(f);
    }
    let effects = ses.plugins.effects.clone();
    let patchers = crate::container::open_patchers(ses, &effects);
    mark_saved(ses, &crate::lemon_state::Looks::none());
    start_loading(ses);
    Ok(format!("Opened {}{}", path.display(), patchers.map_or(String::new(), |m| format!(". {m}"))))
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
            saved: ses.saved.clone(),
            plugin_edited: ses.plugin_edited,
        }
    }

    pub fn put(self, ses: &mut Session) {
        (ses.path, ses.file, ses.saved, ses.plugin_edited) = (self.path, self.file, self.saved, self.plugin_edited);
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
    let extra = crate::lemon_state::events_in(ses, &ses.plugins, &crate::lemon_state::Looks::none());
    let (result, message) = write_in(ses, target, before, extra, &mut |_| {});
    kept.put(ses);
    result.map(|_| ()).map_err(|_| message.trim_start_matches("Save failed: ").to_string())
}

/// Whether the project changed since it was last opened, saved or made, with the interface's choices `looks`: the
/// session's half of `App::unsaved`.
pub fn unsaved(ses: &Session, looks: &crate::lemon_state::Looks) -> bool {
    !crate::projects::same_as_saved(&ses.saved.0, &ses.project)
        || ses.saved.1 != ses.tempo()
        || ses.saved.2 != crate::lemon_state::saved_form_in(ses, &ses.plugins, looks)
        || ses.plugin_edited
}

/// The file just written holds the model's channels and mixer tracks in order: each one's file block is its position
/// (flp `apply` follows moved channels and the effect slots of moved mixer tracks by these).
/// Makes the file written to `target` a `.lemon` file (Haze's chunks around the FLP's, saved by this version,
/// with `extra`: Haze's own state, `crate::lemon_state`), or a plain FLP for a target named `.flp`, which has no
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
    extra.insert(0, flp::lemon::saved_by(&format!("Haze {}", crate::version::VERSION)));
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

fn asset_paths(settings: &crate::settings_file::SettingsStore, project: &Project) -> Vec<(String, PathBuf)> {
    let mut seen = std::collections::HashSet::new();
    project
        .channels
        .iter()
        .filter_map(|channel| channel.sample_path.as_deref().filter(|path| !path.is_empty()))
        .filter(|path| seen.insert(*path))
        .map(|raw| (raw.to_owned(), PathBuf::from(crate::plugins::resolve_sample(settings, raw))))
        .collect()
}

/// An HZ save must retain every referenced sample. Fail before replacing the destination if one cannot be read.
fn load_hz_assets(paths: &[(String, PathBuf)]) -> Result<Vec<hz::Asset>, String> {
    load_hz_assets_cancelled(paths, &|| false)
}

fn load_hz_assets_cancelled(
    paths: &[(String, PathBuf)],
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<hz::Asset>, String> {
    paths
        .iter()
        .map(|(raw, resolved)| {
            save_not_cancelled(cancelled)?;
            let mut file = std::fs::File::open(resolved)
                .map_err(|error| format!("Could not embed sample {}: {error}", resolved.display()))?;
            let mut data = Vec::new();
            let mut chunk = [0u8; 64 * 1024];
            loop {
                save_not_cancelled(cancelled)?;
                let n = file
                    .read(&mut chunk)
                    .map_err(|error| format!("Could not embed sample {}: {error}", resolved.display()))?;
                if n == 0 {
                    break;
                }
                data.extend_from_slice(&chunk[..n]);
            }
            Ok(hz::Asset {
                source_path: raw.clone(),
                data,
                private_source_path: Some(raw.clone()),
                portable_name: Some(crate::missing::file_name(raw).to_owned()),
                relative_path: None,
                embedded: true,
            })
        })
        .collect()
}

pub fn settle_origins(p: &mut Project) {
    for (i, c) in p.channels.iter_mut().enumerate() {
        c.rack.origin = Some(i as u16);
    }
    for (i, m) in p.mixer.iter_mut().enumerate() {
        m.origin = Some(i as u16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hz_save_deduplicates_sample_paths_and_rejects_unreadable_assets() {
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
        let error = load_hz_assets(&paths).unwrap_err();
        assert!(error.contains("Could not embed sample") && error.contains("voice.wav"));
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
        project.arrangements = vec![model::Arrangement { clips: vec![clip], ..Default::default() }];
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
        let dir = std::env::temp_dir().join(format!("haze-project-save-snapshot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("snapshot.hz");
        let mut project = model::Project { ppq: 96, tempo: Some(140.0), ..model::Project::default() };
        project.channels.push(crate::projects::sampler_channel(0, "Snapshot", 1));
        let snapshot = SaveSnapshot {
            revision: 7,
            target: target.clone(),
            target_identity: None,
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
    fn preparing_and_cancelling_a_save_does_not_change_the_live_project() {
        use std::cell::{Cell, RefCell};

        let dir = std::env::temp_dir().join(format!("haze-save-snapshot-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for extension in ["hz", "flp"] {
            let target = dir.join(format!("existing.{extension}"));
            std::fs::write(&target, b"original").unwrap();
            let settings = crate::settings_file::SettingsStore::memory();
            let mut project = crate::projects::default_project(&settings);
            project.tempo = None;
            project.song_mode = None;
            let mut session = crate::session::Session::new(project, crate::transport::Transport::new(None), settings);
            let before = (*session.project).clone();
            let written_at = session.project.written_at().map(ToString::to_string);
            let dirty = session.dirty;
            let snapshot = prepare_save_snapshot(&mut session, &target, 1, Vec::new(), &mut |copy| {
                copy.tempo = Some(151.0);
            })
            .unwrap();
            assert_eq!(snapshot.project.tempo, Some(151.0));
            assert!(snapshot.project.song_mode.is_some());
            assert_eq!(*session.project, before);
            assert_eq!(session.project.written_at().map(ToString::to_string), written_at);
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
            assert_eq!(session.project.written_at().map(ToString::to_string), written_at);
            assert_eq!(session.dirty, dirty);
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no temporary or backup files left");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reading_embedded_assets_can_be_cancelled_between_chunks() {
        use std::cell::Cell;

        let dir = std::env::temp_dir().join(format!("haze-save-assets-cancel-{}", std::process::id()));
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

    #[test]
    fn external_changes_during_serialization_are_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("haze-save-external-change-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for extension in ["hz", "flp"] {
            let target = dir.join(format!("project.{extension}"));
            std::fs::write(&target, b"original").unwrap();
            let settings = crate::settings_file::SettingsStore::memory();
            let project = crate::projects::default_project(&settings);
            let mut session = crate::session::Session::new(project, crate::transport::Transport::new(None), settings);
            let snapshot = prepare_save_snapshot(&mut session, &target, 1, Vec::new(), &mut |_| {}).unwrap();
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
        let dir = std::env::temp_dir().join(format!("haze-hz-metadata-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.hz");
        let target = dir.join("copy.hz");
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let file = flp::project::create(&project).unwrap();
        let bytes = file.to_bytes().unwrap();
        let metadata = hz::HazeMetadata {
            entries: vec![
                hz::MetadataEntry { name: "meta/rights.json".into(), value: serde_json::json!({"license": "test"}) },
                hz::MetadataEntry { name: "meta/custom/tag.json".into(), value: serde_json::json!({"tag": [1, 2]}) },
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
        let OpenedProject { file, project, metadata, .. } = read_with_metadata(&source).unwrap();
        std::fs::remove_file(&source).unwrap();
        let settings = crate::settings_file::SettingsStore::memory();
        let mut session =
            crate::session::Session::new(project.clone(), crate::transport::Transport::new(None), settings);
        open_in_with_metadata(&mut session, file, project, source, metadata);
        let snapshot = prepare_save_snapshot(&mut session, &target, 1, Vec::new(), &mut |_| {}).unwrap();
        execute_save_snapshot(snapshot).unwrap();
        let metadata = hz::read_metadata(&target).unwrap();
        let entries: std::collections::BTreeMap<_, _> =
            metadata.entries.into_iter().map(|entry| (entry.name, entry.value)).collect();
        assert_eq!(entries["meta/rights.json"]["license"], "test");
        assert_eq!(entries["meta/custom/tag.json"]["tag"], serde_json::json!([1, 2]));
        assert_eq!(entries["meta/content.json"]["extension"], true);
        assert_ne!(entries["meta/content.json"]["source_sha256"], "old");
        assert_eq!(metadata.opaque_entries[0].bytes, b"{broken json");
        assert!(hz::read_project(&target).is_ok());
        let flp_path = dir.join("other.flp");
        std::fs::write(&flp_path, bytes).unwrap();
        let OpenedProject { file, project, metadata, .. } = read_with_metadata(&flp_path).unwrap();
        open_in_with_metadata(&mut session, file, project, flp_path, metadata);
        assert!(session.hz_metadata.entries.is_empty());
        assert!(session.hz_metadata.opaque_entries.is_empty());
        leave_in(&mut session);
        assert!(session.hz_metadata.entries.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn associated_hz_metadata_is_loaded_before_adopting_the_save_target() {
        let dir = std::env::temp_dir().join(format!("haze-associated-metadata-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.flp");
        let associated = dir.join("associated.hz");
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let bytes = flp::project::create(&project).unwrap().to_bytes().unwrap();
        std::fs::write(&source, &bytes).unwrap();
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
            &bytes,
            &[],
            &[],
            &[],
            &[],
            &metadata,
        )
        .unwrap();
        let opened = read_with_metadata_cancelled(&source, Some(&associated), |_, _| {}, || false).unwrap();
        assert_eq!(opened.associated_hz.as_deref(), Some(associated.as_path()));
        assert!(opened.warning.is_none());
        assert!(
            opened
                .metadata
                .entries
                .iter()
                .any(|entry| { entry.name == "meta/rights.json" && entry.value["license"] == "associated" })
        );
        std::fs::write(&associated, b"not an HZ project").unwrap();
        let opened = read_with_metadata_cancelled(&source, Some(&associated), |_, _| {}, || false).unwrap();
        assert!(opened.associated_hz.is_none());
        assert!(opened.warning.is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn async_save_snapshot_rejects_external_destination_change() {
        let dir = std::env::temp_dir().join(format!("haze-project-save-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("race.hz");
        std::fs::write(&target, b"existing").unwrap();
        let target_identity = hz::target_identity(&target).unwrap();
        let mut project = model::Project { ppq: 96, tempo: Some(140.0), ..model::Project::default() };
        project.channels.push(crate::projects::sampler_channel(0, "Race", 1));
        let snapshot = SaveSnapshot {
            revision: 8,
            target: target.clone(),
            target_identity,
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
        hz::write_atomic(&path, "Haze test", "hz-test", 96, Some(140.0), &flp_bytes, &[], &[]).unwrap();
        let (_read_file, project, _converted) = read(&path).unwrap();
        assert_eq!(project.ppq, 96);
    }

    #[test]
    fn project_file_size_limit_accepts_boundary_and_rejects_larger_files() {
        assert!(!project_size_exceeds_limit(MAX_PROJECT_FILE_BYTES));
        assert!(project_size_exceeds_limit(MAX_PROJECT_FILE_BYTES + 1));
    }

    #[test]
    fn hz_over_64_mib_is_not_subject_to_legacy_file_size_limit() {
        let dir = std::env::temp_dir().join(format!("haze-project-io-large-hz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("large.hz");
        let mut project = vec![0u8; (MAX_PROJECT_FILE_BYTES as usize).saturating_add(1024 * 1024)];
        let mut state = 0x1234_5678u32;
        for byte in &mut project {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *byte = (state >> 24) as u8;
        }
        hz::write_atomic(&path, "Haze test", "large-hz-test", 96, Some(140.0), &project, &[], &[]).unwrap();
        assert_eq!(hz::read_project(&path).unwrap(), project);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
