// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Ctrl+Alt+C: render the selection (or the time selection) to a WAV file and put it on a new track as an audio
/// clip; the rendered clips are muted so the song sounds the same (OS choice, §5).
/// Tools > Quick quantize start times (§10, OS): every selected clip (every clip when none is selected) starts on the
/// nearest snap step (on the nearest beat when snapping is off); lengths stay. One undo step.
pub fn quantize_starts(s: &mut State) -> String {
    let p = ppq(&s.session);
    let unit = match snap_unit(s, s.playlist_bar_w) {
        0 | 1 => p,
        u => u,
    };
    let idx: Vec<usize> = if s.playlist.sel.is_empty() {
        (0..clips(&s.session).len()).collect()
    } else {
        s.playlist.sel.clone()
    };
    let moved = idx
        .iter()
        .filter(|&&i| {
            clips(&s.session)
                .get(i)
                .is_some_and(|c| c.position % unit != 0)
        })
        .count();
    if moved == 0 {
        return "Quick quantize: every clip already starts on the grid".into();
    }
    arr_edit(s, ARRANGER_EDIT, |s| {
        let a = arr_mut(&mut s.session);
        for &i in &idx {
            if let Some(c) = a.clips.get_mut(i) {
                c.position = (c.position + unit / 2) / unit * unit;
            }
        }
    });
    format!(
        "Quick quantize: moved {moved} clip start{}",
        if moved == 1 { "" } else { "s" }
    )
}

/// A playlist render under way on the audio thread (`App::playlist_render`): what to do with the file(s) once written.
/// Both go through the export's path (`App::start_export_of`), so hosted instruments and effects play.
#[derive(Debug, Clone)]
pub enum Render {
    /// Consolidate: the clips `used` (arranger indices) over `a..b` render to `file` (claimed empty beforehand,
    /// `claim_consolidated`); they are muted and a clip of it goes on `track` at `a`.
    Consolidate {
        a: u32,
        b: u32,
        used: Vec<usize>,
        track: u16,
        file: PathBuf,
    },
    /// Export all playlist tracks (and FILE ▸ Export all playlist track groups, `crate::group_export`): `todo` files
    /// are still to render, one at a time, from `audible` clips, into `dir`.
    Tracks {
        todo: Vec<Part>,
        audible: Vec<Clip>,
        dir: PathBuf,
        written: usize,
    },
    /// Disk recording ▸ Render armed tracks: the files go on the playlist at `at` (`crate::disk_rec_menu::place`).
    Armed { at: u32 },
}

/// One file of a track export: the clips of `tracks`, ticks `0..end` (and what rings on past it with `ring`),
/// written as `name`.wav.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub tracks: Vec<u16>,
    pub name: String,
    pub end: u32,
    pub ring: bool,
}

/// A render's job: one 32-bit float WAV, `name` in `dir`, ticks `0..ticks` exactly (the span fixes the length, so
/// the files of a track export line up), or with `ring` on until the tail is quiet; insert and master effects as the
/// engine plays them.
pub(crate) fn render_job(
    s: &State,
    dir: &Path,
    name: &str,
    ticks: u32,
    ring: bool,
) -> crate::export::Job {
    let mut j = crate::pattern_render_ui::job(s, dir, name);
    j.options.tail = if ring {
        crate::export::Tail::Ring
    } else {
        crate::export::Tail::Cut
    };
    j.options.master_fx = true;
    j.span = Some((0, u64::from(ticks.max(1))));
    j.tempo = (
        s.session.project.tick_tempo(s.tempo()),
        f64::from(ticks) / f64::from(s.session.project.ppq.max(1)),
    );
    j
}

pub(crate) fn render_dir(s: &State) -> PathBuf {
    s.session
        .path
        .as_ref()
        .and_then(|p| p.parent())
        .map(|d| d.join("Rendered"))
        .unwrap_or_else(|| std::env::temp_dir().join("Haze").join("Rendered"))
}

/// Tools > Export all playlist tracks (§10, OS): every track with unmuted clips on a playing track is rendered alone,
/// from the song's start, into `Rendered/<project> tracks` next to the project file (the temp folder for a new
/// project): "<NN> <track name>.wav", float, at least as long as the song so the files line up. Hosted instruments and
/// effects play (the render runs on the audio thread as an export does), one track after another.
pub fn export_tracks(app: &mut App) -> String {
    if app.state.session.export.is_some() {
        return "Export tracks: another render is running".into();
    }
    let s = &app.state;
    let audible: Vec<Clip> = clips(&s.session)
        .iter()
        .filter(|c| !c.muted && track_on(&s.session, c.track))
        .copied()
        .collect();
    let Some(end) = audible.iter().map(|c| c.end()).max() else {
        return "Export tracks: the arranger has no clips to play".into();
    };
    let mut tracks: Vec<u16> = audible.iter().map(|c| c.track).collect();
    tracks.sort_unstable();
    tracks.dedup();
    let todo = tracks
        .into_iter()
        .map(|t| {
            let name = file_safe(&track_name(&s.session, t));
            Part {
                tracks: vec![t],
                name: format!("{:02} {name}", t + 1),
                end,
                ring: false,
            }
        })
        .collect();
    let stem = s
        .session
        .path
        .as_ref()
        .and_then(|p| p.file_stem())
        .map_or_else(
            || "Untitled".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
    let dir = render_dir(s).join(format!("{stem} tracks"));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return format!("Export tracks: {e}");
    }
    start_parts(app, todo, audible, dir)
}

/// `name` with the characters a file name can't hold as "_".
pub fn file_safe(name: &str) -> String {
    name.chars()
        .map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect()
}

/// Starts a track export of `todo` (in order) from the `audible` clips into `dir`.
pub fn start_parts(app: &mut App, mut todo: Vec<Part>, audible: Vec<Clip>, dir: PathBuf) -> String {
    todo.reverse(); // popped from the end: the first part first
    app.playlist_render = Some(Render::Tracks {
        todo,
        audible,
        dir,
        written: 0,
    });
    next_track(app)
}

/// Starts the next track of an Export all playlist tracks, or ends it.
pub(super) fn next_track(app: &mut App) -> String {
    let Some(Render::Tracks {
        todo,
        audible,
        dir,
        written,
    }) = &mut app.playlist_render
    else {
        return String::new();
    };
    let Some(part) = todo.pop() else {
        let m = format!(
            "Exported {written} track{} to {}",
            if *written == 1 { "" } else { "s" },
            dir.display()
        );
        app.playlist_render = None;
        return m;
    };
    let (dir, mine): (PathBuf, Vec<Clip>) = (
        dir.clone(),
        audible
            .iter()
            .filter(|c| part.tracks.contains(&c.track))
            .copied()
            .collect(),
    );
    if crate::init::apply(&mut app.state.session) {
        app.state.session.touched.repaint = true;
    }
    crate::perform::starting(&mut app.state.session);
    let s = &app.state;
    let t = part.tracks[0];
    let job = render_job(s, &dir, &part.name, part.end, part.ring);
    let mut p = crate::rack::play_project(s);
    if let Some(arr) = p.arrangement_mut() {
        arr.clips = mine;
        for tr in &mut arr.tracks {
            tr.enabled = true;
        }
    }
    app.start_export_of(job, p, true);
    format!("Exporting track {}...", t + 1)
}

/// Tools > Consolidate (§10): the selected clips (or the range's) rendered to one audio clip, with hosted instruments
/// and effects; the source clips are muted and the new clip goes on the first free track. The render runs as an
/// export; `App::playlist_render_done` places the clip.
pub fn consolidate(app: &mut App) -> String {
    consolidate_at(app, false, false)
}

pub(super) fn consolidation_span(
    range: Option<(u32, u32)>,
    selected: &[Clip],
    from_start: bool,
) -> Option<(u32, u32)> {
    let (a, b) = range.filter(|(a, b)| b > a).or_else(|| {
        Some((
            selected.iter().map(|c| c.position).min()?,
            selected.iter().map(Clip::end).max()?,
        ))
    })?;
    (b > a).then_some((if from_start { 0 } else { a }, b))
}

pub(super) fn consolidate_at(app: &mut App, from_start: bool, selection_only: bool) -> String {
    if app.state.session.export.is_some() {
        return "Consolidate: another render is running".into();
    }
    let s = &mut app.state;
    let sel = s.playlist.sel.clone();
    let selected: Vec<Clip> = sel
        .iter()
        .filter_map(|&i| clips(&s.session).get(i).copied())
        .collect();
    let range = if selection_only || !selected.is_empty() {
        None
    } else {
        s.playlist.range
    };
    let Some((a, b)) = consolidation_span(range, &selected, from_start) else {
        return "Consolidate: select clips or a time range first".into();
    };
    if b <= a {
        return "Consolidate: nothing to render".into();
    }
    let use_idx: Vec<usize> = if sel.is_empty() {
        clips(&s.session)
            .iter()
            .enumerate()
            .filter(|(_, c)| c.position < b && c.end() > a)
            .map(|(i, _)| i)
            .collect()
    } else {
        sel.clone()
    };
    // A project with just those clips, shifted to start at 0 (clips crossing the start are cut there).
    if crate::init::apply(&mut s.session) {
        s.session.touched.repaint = true;
    }
    crate::perform::starting(&mut s.session);
    let mut p = crate::rack::play_project(s);
    let mut parts = Vec::new();
    for &i in &use_idx {
        let Some(mut c) = clips(&s.session).get(i).copied() else {
            continue;
        };
        if c.position < a {
            let w = window(&s.session, &c);
            let d = a - c.position;
            c.window = Some((w.0 + to_src(&s.session, c.source, f64::from(d)), w.1));
            c.length -= d.min(c.length);
            c.position = a;
        }
        c.position -= a;
        c.length = c.length.min(b - a - c.position.min(b - a));
        parts.push(c);
    }
    if let Some(arr) = p.arrangement_mut() {
        arr.clips = parts;
        for t in &mut arr.tracks {
            t.enabled = true;
        }
    }
    let dir = render_dir(s);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return format!("Consolidate: {e}");
    }
    let file = match claim_consolidated(&dir) {
        Ok(f) => f,
        Err(e) => return format!("Consolidate: {e}"),
    };
    let stem = file
        .file_stem()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let job = render_job(s, &dir, &stem, b - a, false);
    let track = free_track(s, track_after_used(s), a, b);
    app.playlist_render = Some(Render::Consolidate {
        a,
        b,
        used: use_idx,
        track,
        file,
    });
    app.start_export_of(job, p, true);
    "Consolidating...".into()
}

/// The first free `Consolidated N.wav` in `dir`, created empty for the render to write into. A clip may still play
/// any earlier render, so the number is never taken from a count of the folder (a deleted render leaves a gap that
/// count lands on); the file is created only if it is not there, which also keeps two renders into the same folder at
/// once (two projects, two Hazes) apart.
pub(super) fn claim_consolidated(dir: &Path) -> std::io::Result<PathBuf> {
    let mut n = 1u32;
    loop {
        let path = dir.join(format!("Consolidated {n}.wav"));
        match std::fs::File::create_new(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < u32::MAX => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Places a finished Consolidate's file: the source clips muted and a clip of the render on `track`, one undo step.
pub(super) fn consolidate_place(
    s: &mut State,
    a: u32,
    b: u32,
    used: &[usize],
    track: u16,
    file: &Path,
) -> String {
    let path = file.to_string_lossy().into_owned();
    if s.session.samples.wave(&s.session.settings, &path).is_none() {
        return format!("Consolidate: could not read back {}", file.display());
    }
    crate::mixer::track_ids(s);
    clip_ids(s);
    let p = &s.session.project;
    let muted = clips(&s.session)
        .iter()
        .enumerate()
        .map(|(k, x)| {
            let mut c = crate::control::command::ClipIn::of(x, p);
            if used.contains(&k) {
                c.muted = Some(true);
            }
            c
        })
        .collect();
    let add = Command::AddAudioClip {
        path,
        track: track + 1,
        position: a,
        mixer: None,
    };
    // The render's own length, exactly.
    let then = move |s: &State, r: &[serde_json::Value]| -> Vec<Command> {
        let clip = r.get(1).and_then(|v| v["clip"].as_u64()).unwrap_or(0) as u32;
        let p = &s.session.project;
        let list = clips(&s.session)
            .iter()
            .map(|x| {
                let mut c = crate::control::command::ClipIn::of(x, p);
                if x.id.0 == clip {
                    c.length = b - a;
                }
                c
            })
            .collect();
        vec![Command::SetClips { clips: list }]
    };
    match crate::control_ui::command_then(
        s,
        "Arranger edit",
        vec![Command::SetClips { clips: muted }, add],
        then,
    ) {
        Ok(_) => format!("Consolidated to {}", file.display()),
        Err(e) => format!("Consolidate: {e}"),
    }
}

/// Inline text editor key handler for track/marker/channel/clip/type-in inputs.
pub fn edit_key(app: &mut App, key: &crate::keys::Key, ctrl: bool, alt: bool) -> bool {
    use crate::keys::{Key, NamedKey};
    let shift = app.shift;
    let Some(e) = app.state.playlist.edit.as_mut() else {
        return false;
    };
    match key {
        Key::Named(NamedKey::Enter) => {
            commit_edit(&mut app.state);
            app.invalidate();
            return true;
        }
        Key::Named(NamedKey::Escape) => {
            app.state.playlist.edit = None;
            app.invalidate();
            return true;
        }
        _ => {}
    }
    if e.sel {
        let len = crate::line_edit::char_len(&e.text);
        e.cursor = len;
        e.anchor = (len > 0).then_some(0);
    }
    let outcome = crate::line_edit::handle_key(
        &mut e.text,
        &mut e.cursor,
        &mut e.anchor,
        key,
        ctrl,
        alt,
        shift,
    );
    if outcome.handled() {
        let len = crate::line_edit::char_len(&e.text);
        e.sel =
            len > 0 && crate::line_edit::selection(&e.text, e.cursor, e.anchor) == Some((0, len));
    }
    app.invalidate();
    true
}

/// Keys while the playlist is focused. Returns true when handled.
pub fn key(app: &mut App, key: &crate::keys::Key, ctrl: bool, alt: bool) -> bool {
    key_with_binding(app, key, ctrl, alt, false)
}

/// A bound command may use a plain-key action even with the typing keyboard on.
pub fn key_with_binding(
    app: &mut App,
    key: &crate::keys::Key,
    ctrl: bool,
    alt: bool,
    bound: bool,
) -> bool {
    use crate::keys::{Key, NamedKey};
    let shift = app.shift;
    // Inline text box first.
    if app.state.playlist.edit.is_some() {
        return edit_key(app, key, ctrl, alt);
    }
    if app.state.playlist.popup.is_some() && matches!(key, Key::Named(NamedKey::Escape)) {
        app.state.playlist.popup = None;
        app.invalidate();
        return true;
    }
    let cmd = match key {
        // Shift+4 and Shift+5 by the key, whatever the layout types with it (a Turkish Shift+4 is "+").
        _ if shift && !ctrl && !alt && app.shift_digit(key, 4) => Cmd::ZoomAll,
        _ if shift && !ctrl && !alt && app.shift_digit(key, 5) => Cmd::ZoomSelection,
        Key::Character(c) if ctrl && alt && shift && c.eq_ignore_ascii_case("c") => {
            Cmd::ConsolidateFromStart
        }
        Key::Character(c) if ctrl && alt && !shift && c.eq_ignore_ascii_case("c") => {
            Cmd::Consolidate
        }
        Key::Character(c) if ctrl && shift && c.eq_ignore_ascii_case("c") => Cmd::MakeUnique,
        // Performance mode, also with Shift (spec: ui/playlist.md, ui/performance-mode.md §1).
        Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("p") => Cmd::PerfToggle,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("a") => Cmd::SelectAll,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("d") => Cmd::Deselect,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("c") => Cmd::Copy,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("x") => Cmd::Cut,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("v") => Cmd::Paste,
        Key::Character(c) if ctrl && shift && !alt && c.eq_ignore_ascii_case("b") => {
            Cmd::CloneTracks
        }
        Key::Character(c) if ctrl && alt && !shift && c.eq_ignore_ascii_case("g") => {
            Cmd::MergeAutomation
        }
        Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("g") => Cmd::MergeClips(shift),
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("b") => Cmd::Duplicate,
        Key::Character(c) if ctrl && c.eq_ignore_ascii_case("z") => Cmd::Undo,
        Key::Character(c) if alt && !ctrl && c.eq_ignore_ascii_case("m") => Cmd::Mute(!shift),
        Key::Character(c) if alt && !ctrl && shift && c.eq_ignore_ascii_case("t") => {
            Cmd::AddSignature
        }
        Key::Character(c)
            if alt && !ctrl && !shift && app.typing_on() && PlTool::from_letter(c).is_some() =>
        {
            Cmd::Tool(PlTool::from_letter(c).expect("checked"))
        }
        Key::Character(c) if alt && !ctrl && c.eq_ignore_ascii_case("t") => Cmd::AddMarker,
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("t") => {
            Cmd::PlaceLoop
        }
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("z") => {
            Cmd::ZoomSelection
        }
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("m") => {
            Cmd::StretchMode
        }
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("i") => {
            Cmd::InvertSelection
        }
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("c") => {
            Cmd::SelectSource
        }
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("q") => {
            Cmd::QuantizeStarts
        }
        Key::Character(c) if shift && !ctrl && !alt && c.eq_ignore_ascii_case("g") => {
            Cmd::GroupClips
        }
        Key::Character(c)
            if alt && !ctrl && (c.eq_ignore_ascii_case("g") || c.eq_ignore_ascii_case("u")) =>
        {
            Cmd::UngroupClips
        }
        Key::Named(NamedKey::End) if !ctrl && !alt => Cmd::ZoomSelection,
        // 7 / 8 pitch the selected audio clips, 9 reverses them, while the typing keyboard is off (spec:
        // ui/playlist-clip-properties.md §1).
        // By the key's place (the digit row), whatever the layout types there. Alt+7 / Alt+8 move by a cent.
        Key::Character(_)
            if !ctrl
                && !shift
                && (bound || !app.typing_on())
                && [7, 8, 9].iter().any(|&d| app.digit_key(key, d)) =>
        {
            match ([7, 8].into_iter().find(|&d| app.digit_key(key, d)), alt) {
                (Some(7), false) => Cmd::PitchSelected(-1),
                (Some(8), false) => Cmd::PitchSelected(1),
                (Some(7), true) => Cmd::PitchSelectedCents(-1),
                (Some(_), true) => Cmd::PitchSelectedCents(1),
                (_, false) => Cmd::ReverseSelected,
                (None, true) => return false,
            }
        }
        Key::Named(NamedKey::Tab) if shift && !ctrl && !alt => Cmd::CycleSnap,
        // The global snap on / off (spec: ui/global-snap.md §1).
        Key::Named(NamedKey::Backspace) if !ctrl && !alt => {
            app.state.message = Some(crate::snap::toggle(&mut app.state));
            app.invalidate();
            return true;
        }
        // The typing keyboard owns plain letters. Alt selects tools while it is enabled.
        Key::Character(c)
            if !ctrl && !alt && (bound || !app.typing_on()) && PlTool::from_letter(c).is_some() =>
        {
            Cmd::Tool(PlTool::from_letter(c).expect("checked"))
        }
        Key::Named(NamedKey::Delete) if ctrl => Cmd::DeleteSpace,
        // Ctrl+Alt+Ins (Slice and insert space) is Insert space here: it already slices (spec: ui/playlist-chop.md §2).
        Key::Named(NamedKey::Insert) if ctrl => Cmd::InsertSpace,
        Key::Named(NamedKey::Insert) if !alt && !shift => Cmd::SliceAtCursor,
        Key::Named(NamedKey::Home) if !ctrl && !alt && !shift => Cmd::GoStart,
        Key::Named(NamedKey::Delete) => Cmd::Delete,
        Key::Named(NamedKey::PageUp) => Cmd::ZoomIn,
        Key::Named(NamedKey::PageDown) => Cmd::ZoomOut,
        Key::Named(NamedKey::ArrowLeft) if shift => Cmd::ShiftTime(-1),
        Key::Named(NamedKey::ArrowRight) if shift => Cmd::ShiftTime(1),
        Key::Named(NamedKey::ArrowUp) if shift => Cmd::ShiftTracks(-1),
        Key::Named(NamedKey::ArrowDown) if shift => Cmd::ShiftTracks(1),
        Key::Named(NamedKey::ArrowUp) if ctrl => {
            let s = &mut app.state;
            select_track_only(s, s.playlist.track.saturating_sub(1));
            app.invalidate();
            return true;
        }
        Key::Named(NamedKey::ArrowDown) if ctrl => {
            let s = &mut app.state;
            select_track_only(s, (s.playlist.track + 1).min(TRACKS - 1));
            app.invalidate();
            return true;
        }
        Key::Named(NamedKey::Enter) if ctrl => Cmd::SelectTime,
        Key::Named(NamedKey::Escape) => {
            // Also closes menus and the picker (the global Escape).
            run(app, Cmd::Deselect);
            return false;
        }
        _ => return false,
    };
    if let Some(m) = run(app, cmd) {
        app.state.message = Some(m);
    }
    true
}

/// The timebase changed from `from` to `to` ticks per quarter (`Project::set_ppq` rescaled the project): the song
/// position, time selection, clipboard, clip brush and undo steps follow, so nothing of the old timebase comes
/// back (automation data stays, as in the project).
pub fn rescale(s: &mut State, from: u16, to: u16) {
    use model::rescale_tick;
    s.session.song_pos = rescale_tick(s.session.song_pos, from, to);
    let pl = &mut s.playlist;
    pl.range = pl
        .range
        .map(|(a, b)| (rescale_tick(a, from, to), rescale_tick(b, from, to)));
    pl.clipboard.iter_mut().for_each(|c| c.rescale(from, to));
    if let Some(c) = &mut pl.brush {
        c.rescale(from, to);
    }
}
