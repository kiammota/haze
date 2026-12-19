use std::path::PathBuf;
use std::sync::atomic::Ordering;

use super::{engine, Instruments, Shared};
use engine::{PlayMode, SampleLibrary};
use model::Project;

/// An export renders at most this long past the song's end (instruments that never report silence).
const EXPORT_TAIL_MAX_SECS: u64 = 30;

/// Renders a whole song (or one pass of a pattern, or a span of either) with the hosted plugins and writes the files of
/// `job`; returns the written length in seconds and the files. Runs on the audio thread with no stream open.
// spec: audio/export.md
pub(super) fn export(
    project: &Project,
    mode: PlayMode,
    rate: u32,
    job: &crate::export::Job,
    library: &mut SampleLibrary,
    inst: &Instruments,
    shared: &Shared,
) -> Result<(f64, Vec<PathBuf>), String> {
    let o = &job.options;
    let mut e = engine(project, library, rate, mode, inst, true);
    e.set_interpolation(o.points);
    e.set_effects(o.insert_fx, o.master_fx);
    match job.span {
        Some((a, b)) => e.set_span(a, b),
        // A whole song follows its start and skip markers (spec: audio/song-structure.md "Time markers").
        None if mode == PlayMode::Song => e.follow_markers(),
        None => {}
    }
    e.set_track_capture(o.split);
    let len = e.frames_left().max(1);
    // Cut needs nothing past the song's end.
    let cap = if o.tail == crate::export::Tail::Cut { len } else { len + u64::from(rate) * EXPORT_TAIL_MAX_SECS };
    let mut audio: Vec<f32> = Vec::with_capacity(2 * (len as usize + rate as usize));
    let mut aborted = false;
    loop {
        let done = e.render_ticks(32, &mut audio);
        let frames = audio.len() as u64 / 2;
        shared.export_permille.store((frames * 1000 / len).min(999) as u32, Ordering::Relaxed);
        if done || frames >= cap {
            break;
        }
        if shared.export_abort.swap(false, Ordering::AcqRel) {
            aborted = true;
            break;
        }
    }
    let tracks = e.take_track_audio();
    drop(e);
    if aborted {
        // What was rendered, cut there (spec: audio/export.md §1d).
        let frames = audio.len() as u64 / 2;
        let files = crate::export::write(job, rate, audio, tracks, frames.max(1))?;
        let secs = frames as f64 / f64::from(rate);
        let names: Vec<String> =
            files.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
        let of = len as f64 / f64::from(rate);
        return Err(format!("{}: {secs:.1} s of {of:.1} s kept in {}", crate::export::ABORTED, names.join(", ")));
    }
    // The file's length: the song, plus the tail when it rings out.
    let frames = if o.tail == crate::export::Tail::Ring { audio.len() as u64 / 2 } else { len };
    let files = crate::export::write(job, rate, audio, tracks, len)?;
    Ok((frames as f64 / f64::from(rate), files))
}
