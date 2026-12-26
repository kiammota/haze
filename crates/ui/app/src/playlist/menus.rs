use super::*;

/// Add an audio clip channel for a sample file and place it at `tick` on `track` (§9). The channel's colour comes from
/// `State::clip_colors`.
pub fn add_audio_clip(s: &mut State, path: &str, track: u16, tick: u32) -> Option<usize> {
    add_audio_clip_as(s, path, track, tick, "Arranger edit")
}

/// `add_audio_clip` as the undo step `name` (One-click audio recording's "Recorded items").
pub fn add_audio_clip_as(s: &mut State, path: &str, track: u16, tick: u32, name: &'static str) -> Option<usize> {
    s.session.samples.wave(&s.session.settings, path)?;
    let c = Command::AddAudioClip { path: path.to_string(), track: track + 1, position: tick, mixer: None };
    let r = crate::control_ui::command(s, name, None, vec![c]).ok()?;
    let clip = r.first().and_then(|v| v["clip"].as_u64())? as u32;
    clips(&s.session).iter().position(|c| c.id.0 == clip)
}

/// `add_audio_clip` for several (file, track) pairs at `tick`, as one undo step; files that are not audio are left out.
/// The clips placed, as arrangement indices.
pub fn add_audio_clips(s: &mut State, files: &[(&str, u16)], tick: u32) -> Vec<usize> {
    let mut cmds = Vec::new();
    for &(path, track) in files {
        if s.session.samples.wave(&s.session.settings, path).is_some() {
            cmds.push(Command::AddAudioClip { path: path.to_string(), track: track + 1, position: tick, mixer: None });
        }
    }
    if cmds.is_empty() {
        return Vec::new();
    }
    let Ok(r) = crate::control_ui::command(s, "Arranger edit", None, cmds) else { return Vec::new() };
    let ids: Vec<u32> = r.iter().filter_map(|v| v["clip"].as_u64()).map(|c| c as u32).collect();
    clips(&s.session).iter().enumerate().filter(|(_, c)| ids.contains(&c.id.0)).map(|(i, _)| i).collect()
}

/// `add_audio_clip_as` with no undo step of its own (the caller took one), its channel on mixer track `mixer` (`None`:
/// the track after the highest any channel uses).
pub fn add_audio_clip_in(s: &mut State, path: &str, track: u16, tick: u32, mixer: Option<u16>) -> Option<usize> {
    crate::follow::around(s, |s| add_audio_clip_on(&mut s.session, path, track, tick, mixer, None))
}

// ---------------------------------------------------------------------------------------------------------
// Automation points (§8)

/// Height of a value in a clip body.
pub fn value_y(body: Rect, v: f64) -> f32 {
    snap(f64::from(body.bottom()) - 2.0 - v * f64::from(body.h - 4.0))
}

pub fn value_at_y(body: Rect, y: f32) -> f64 {
    f64::from(((body.bottom() - 2.0 - y) / (body.h - 4.0).max(1.0)).clamp(0.0, 1.0))
}

/// The tempo an automation value stands for: `(10000 + Round(single(v) * 512000)) / 1000` BPM, 10 to 522 (spec:
/// audio/timing.md "Tempo that changes").
pub fn auto_tempo(v: f64) -> f64 {
    (10000.0 + (f64::from(v as f32) * 512000.0).round_ties_even()) / 1000.0
}

/// The text shown for an automation value: the target's own unit where known (spec: audio/voice-levels.md "Values
/// from automation").
pub fn value_text(s: &State, ch: u16, v: f64) -> String {
    let tgt = s.session.project.automation(ch).and_then(|a| a.target()).map(target::decode);
    match tgt {
        Some(target::Target::Tempo) => format!("{:.3} BPM", auto_tempo(v)),
        Some(target::Target::ChannelPan(_) | target::Target::MixerPan(_)) => {
            crate::knobs::pan_text(((v - 0.5) * 2.0) as f32)
        }
        Some(target::Target::ChannelPitch(_)) => format!("{:+} cents", engine::laws::auto_pitch_cents(v)),
        Some(target::Target::MixerVolume(_)) => crate::views::mixer::fader_db_text(v),
        // The rack's swing knob, mixer box and LED as they show the value (spec: flp/events/automation.md "Targets").
        Some(target::Target::MainSwing) => format!("{:.0}%", f64::from(target::swing_of(v)) / 1.28),
        Some(target::Target::MainPitch) => format!("{:+} cents", target::main_pitch_of(v)),
        Some(target::Target::ChannelMixerTrack(_)) => {
            crate::views::rack::insert_name(target::mixer_track_of(v, crate::mixer::max_insert(&s.session.project)))
        }
        Some(target::Target::ChannelOn(_)) => (if target::channel_on(v) { "On" } else { "Off" }).into(),
        Some(t @ (target::Target::ChannelParam(..) | target::Target::SlotParam(..))) => {
            crate::params_ui::value_text(s, t, v).unwrap_or_else(|| format!("{:.0}%", v * 100.0))
        }
        _ => format!("{:.0}%", v * 100.0),
    }
}

// ---------------------------------------------------------------------------------------------------------
// Menus (§10)

pub fn options_menu(s: &State, x: f32, y: f32) -> Popup {
    let snap_items = snap_items(s);
    let tools = PlTool::ALL
        .iter()
        .map(|&t| PItem::new(format!("{t:?}"), Cmd::Tool(t)).mark(Mark::Radio(s.playlist.tool == t)))
        .collect();
    let items = vec![
        PItem::sub(
            "Edit",
            vec![
                PItem::new("Undo", Cmd::Undo).key("Ctrl+Z"),
                PItem::new("Cut", Cmd::Cut).key("Ctrl+X"),
                PItem::new("Copy", Cmd::Copy).key("Ctrl+C"),
                PItem::new("Paste", Cmd::Paste).key("Ctrl+V"),
                PItem::new("Duplicate", Cmd::Duplicate).key("Ctrl+B"),
                PItem::new("Delete", Cmd::Delete).key("Del"),
                PItem::sep(),
                PItem::new("Shift left", Cmd::ShiftTime(-1)).key("Shift+Left"),
                PItem::new("Shift right", Cmd::ShiftTime(1)).key("Shift+Right"),
                PItem::new("Shift up", Cmd::ShiftTracks(-1)).key("Shift+Up"),
                PItem::new("Shift down", Cmd::ShiftTracks(1)).key("Shift+Down"),
                PItem::new("Make unique", Cmd::MakeUnique).key("Shift+Ctrl+C"),
                PItem::sep(),
                PItem::new("Mute", Cmd::Mute(true)).key("Alt+M"),
                PItem::new("Unmute", Cmd::Mute(false)).key("Shift+Alt+M"),
                PItem::sep(),
                PItem::new("Insert space", Cmd::InsertSpace).key("Ctrl+Ins"),
                // FL's two entries; Haze's Insert space already slices, so both do the same (what FL's plain
                // Insert space does with a crossing clip is not measured: ui/playlist-chop.md §3).
                PItem::new("Slice and insert space", Cmd::InsertSpace).key("Ctrl+Alt+Ins"),
                PItem::new("Delete space", Cmd::DeleteSpace).key("Ctrl+Del"),
                PItem::new("Merge selected clips", Cmd::MergeClips(false)).key("Ctrl+G"),
                PItem::new("Merge similar pattern clips", Cmd::MergeClips(true)).key("Shift+Ctrl+G"),
                PItem::new("Merge automation clips", Cmd::MergeAutomation).key("Ctrl+Alt+G"),
                PItem::sep(),
                PItem::new("Pitch selected audio clips one semitone down", Cmd::PitchSelected(-1)).key("7"),
                PItem::new("Pitch selected audio clips one semitone up", Cmd::PitchSelected(1)).key("8"),
                PItem::new("Reverse selected audio clips", Cmd::ReverseSelected).key("9"),
                PItem::sep(),
                PItem::new("Automatic crossfades", Cmd::AutoCrossfades)
                    .mark(Mark::Check(s.session.project.auto_crossfades.unwrap_or(false))),
            ],
        ),
        PItem::sub(
            "Tools",
            vec![
                PItem::new("Consolidate arranger selection", Cmd::Consolidate).key("Ctrl+Alt+C"),
                PItem::new("Consolidate from start", Cmd::ConsolidateFromStart).key("Ctrl+Alt+Shift+C"),
                PItem::new("Export all arranger tracks", Cmd::ExportTracks),
                PItem::new("Quick quantize start times", Cmd::QuantizeStarts).key("Shift+Q"),
                PItem::new("Stretch mode", Cmd::StretchMode).key("Shift+M").mark(Mark::Check(s.playlist.stretch)),
                PItem::new("Slice at cursor", Cmd::SliceAtCursor).key("Ins"),
                PItem::new("Return to start", Cmd::GoStart).key("Home"),
                PItem::new("Clone selected playlist track(s)", Cmd::CloneTracks).key("Shift+Ctrl+B"),
            ],
        ),
        PItem::sub("Tool", tools),
        PItem::sub("Snap", snap_items),
        PItem::sub(
            "Select",
            vec![
                PItem::new("Deselect", Cmd::Deselect).key("Ctrl+D"),
                PItem::new("Select all", Cmd::SelectAll).key("Ctrl+A"),
                PItem::new("Select by selected source", Cmd::SelectSource).key("Shift+C"),
                PItem::new("Select muted", Cmd::SelectMuted),
                PItem::new("Invert selection", Cmd::InvertSelection).key("Shift+I"),
                PItem::sep(),
                PItem::new("Select time around selection", Cmd::SelectTime).key("Ctrl+Enter"),
            ],
        ),
        PItem::sub(
            "Group",
            vec![
                PItem::new("Group", Cmd::GroupClips).key("Shift+G"),
                PItem::new("Ungroup", Cmd::UngroupClips).key("Alt+G"),
            ],
        ),
        PItem::sub(
            "Zoom",
            vec![
                PItem::new("Zoom in", Cmd::ZoomIn).key("PgUp"),
                PItem::new("Zoom out", Cmd::ZoomOut).key("PgDn"),
                PItem::new("Zoom out far", Cmd::ZoomAll).key("Shift+4"),
                PItem::new("Zoom on selection", Cmd::ZoomSelection).key("Shift+5"),
            ],
        ),
        PItem::sub(
            "View",
            vec![
                PItem::new("Track peak meters", Cmd::TrackMeterMode(TrackMeterMode::PeakMeter))
                    .mark(Mark::Radio(s.playlist.meter_mode == TrackMeterMode::PeakMeter)),
                PItem::new("Track activity light", Cmd::TrackMeterMode(TrackMeterMode::ActivityLight))
                    .mark(Mark::Radio(s.playlist.meter_mode == TrackMeterMode::ActivityLight)),
            ],
        ),
        PItem::sub("Time markers", time_marker_items(s)),
        PItem::sub("Quantize song jumps", jump_items(s)),
        PItem::sep(),
        PItem::new("Reset empty tracks", Cmd::ResetEmptyTracks),
        PItem::new("Collapse all grouped tracks", Cmd::CollapseAll(true)),
        PItem::new("Expand all grouped tracks", Cmd::CollapseAll(false)),
        PItem::sep(),
        PItem::new("Prepare for performance mode", Cmd::PerfPrepare),
        PItem::new("Performance mode", Cmd::PerfToggle).key("Ctrl+P").mark(Mark::Check(crate::perform_ui::on(s))),
        PItem::new("Performance clip progress", Cmd::PerfClipProgress).mark(Mark::Check(s.playlist.perf_clip_progress)),
        PItem::new("Performance track progress", Cmd::PerfTrackProgress)
            .mark(Mark::Check(s.playlist.perf_track_progress)),
        PItem::new("Ctrl+click triggers +Scene", Cmd::PerfPlusScene).mark(Mark::Check(s.playlist.perf_plus_scene)),
        PItem::new("Velocity picks sub-clips", Cmd::PerfVelocitySubclips)
            .mark(Mark::Check(s.playlist.perf_velocity_subclips)),
    ];
    Popup { x, y, items, sub: None, scroll: [0; 2] }
}

/// The ▸ menu's Time markers submenu (§7a), in FL's order. FL's Ctrl+T for Add auto is not bound: in Haze
/// Ctrl+T switches the typing keyboard. Add two... is greyed without a time selection, as in FL. Add one every and
/// Add key marker open their lists as menus of their own (a submenu holds no submenus here).
pub(super) fn time_marker_items(s: &State) -> Vec<PItem> {
    let two = PItem::new("Add two...", Cmd::AddTwoMarkers);
    vec![
        PItem::new("Add one...", Cmd::AddMarker).key("Alt+T"),
        PItem::new("Add auto", Cmd::AddAutoMarker),
        if s.playlist.range.is_some() { two } else { two.off() },
        PItem { children: every_items(), ..PItem::new("Add one every", Cmd::MarkerEveryMenu) },
        PItem::new("Add jump to next bar", Cmd::AddJumpMarker),
        PItem::new("Add time signature change...", Cmd::AddSignature).key("Shift+Alt+T"),
        PItem { children: key_items(s), ..PItem::new("Add key marker", Cmd::KeyMarkerMenu) },
        PItem::new("Place loop", Cmd::PlaceLoop).key("Shift+T"),
        PItem::new("Delete", Cmd::DeleteMarkers),
        PItem::new("Change to marker loop", Cmd::ToMarkerLoop),
    ]
}

/// Quantize song jumps ▸ (§7a): Off, Beats, Bars, 2, 4 or 8 bars.
pub(super) fn jump_items(s: &State) -> Vec<PItem> {
    JUMP_UNITS
        .iter()
        .enumerate()
        .map(|(k, l)| PItem::new(*l, Cmd::JumpQuantize(k as u8)).mark(Mark::Radio(s.playlist.jump_quantize == k as u8)))
        .collect()
}

pub(super) const JUMP_UNITS: [&str; 6] = ["Off", "Beats", "Bars", "2 bars", "4 bars", "8 bars"];

/// The unit a song position move waits for while the song plays (Quantize song jumps), in ticks; `None` = Off. Bars
/// are the project's (time signature markers do not change them).
pub fn jump_unit(s: &State) -> Option<u32> {
    let bar = s.session.project.bar_ticks();
    match s.playlist.jump_quantize {
        1 => Some(u32::from(s.session.project.ppq.max(1))),
        2 => Some(bar),
        3 => Some(bar * 2),
        4 => Some(bar * 4),
        5 => Some(bar * 8),
        _ => None,
    }
}

/// Add key marker ▸ (§7a), FL's two columns: "Root note" with C … B (radio), then "Scale" with Default, Black notes
/// and the scale list; the scale last added is checked.
pub fn key_items(s: &State) -> Vec<PItem> {
    let pl = &s.playlist;
    let mut items = vec![PItem::head("Root note")];
    items.extend(
        model::NOTE_NAMES
            .iter()
            .enumerate()
            .map(|(k, n)| PItem::new(*n, Cmd::KeyRoot(k as u8)).mark(Mark::Radio(pl.key_root == k as u8))),
    );
    items.extend([PItem::col(), PItem::head("Scale")]);
    let check = |k: i32| Mark::Check(pl.key_scale == k);
    items.extend([
        PItem::new("Default", Cmd::AddKeyMarker(-1)).mark(check(-1)),
        PItem::new("Black notes", Cmd::AddKeyMarker(-2)).mark(check(-2)),
        PItem::sep(),
    ]);
    items.extend(
        model::SCALES
            .iter()
            .enumerate()
            .map(|(k, (n, _))| PItem::new(*n, Cmd::AddKeyMarker(k as i32)).mark(check(k as i32))),
    );
    items
}

/// Add one every ▸ (§7a): every bar, 2, 4 or 8 bars.
pub(super) fn every_items() -> Vec<PItem> {
    [(1, "Bar"), (2, "2 bars"), (4, "4 bars"), (8, "8 bars")]
        .into_iter()
        .map(|(n, l)| PItem::new(l, Cmd::MarkerEvery(n)))
        .collect()
}

/// The magnet's Snap menu and the ▸ menu's Snap submenu (§4): Main, Line, Cell, (none) to Bar, Events and Markers.
pub(super) fn snap_items(s: &State) -> Vec<PItem> {
    let now = s.playlist.snap;
    let radio = |p: EditorSnap| PItem::new(p.label(), Cmd::Snap(p)).mark(Mark::Radio(now == p));
    let mut items = vec![
        radio(EditorSnap::Main),
        PItem::sep(),
        radio(EditorSnap::Grid(Snap::Line)),
        radio(EditorSnap::Grid(Snap::Cell)),
        PItem::sep(),
    ];
    items.extend(
        Snap::MENU.iter().filter(|sn| !matches!(sn, Snap::Line | Snap::Cell)).map(|&sn| radio(EditorSnap::Grid(sn))),
    );
    items.extend([PItem::sep(), radio(EditorSnap::Events), radio(EditorSnap::Markers)]);
    items
}

pub fn snap_menu(s: &State, x: f32, y: f32) -> Popup {
    Popup { x, y, items: snap_items(s), sub: None, scroll: [0; 2] }
}

/// Runs a picker item's command on the channel with index `ch` (§10a).
pub(super) fn pick(app: &mut App, c: PickCmd, ch: u16) -> Option<String> {
    let row = app.state.session.project.channels.iter().position(|x| x.index == ch)?;
    let src = ClipSource::Channel(ch);
    let at = crate::patterns::box_at_mouse(app.mouse);
    let s = &mut app.state;
    match c {
        PickCmd::Preview => {
            // The source as one clip of its own length (the fitted length, else that of a clip of it).
            let fit = audio_fits(&s.session)
                .and_then(|f| f.get(&ch).copied().flatten())
                .map(|(t, _)| t.round().max(1.0) as u32);
            let len = fit.or_else(|| clips(&s.session).iter().find(|c| c.source == src).map(|c| c.length))?;
            app.preview_clip(&Clip::new(0, len, 0, src));
        }
        PickCmd::SelectInPlaylist => {
            let targets: Vec<ClipSource> = if s.playlist.pick_sel.len() > 1 && s.playlist.pick_sel.contains(&src) {
                s.playlist.pick_sel.clone()
            } else {
                vec![src]
            };
            s.playlist.sel = clips(&s.session)
                .iter()
                .enumerate()
                .filter(|(_, c)| targets.contains(&c.source))
                .map(|(i, _)| i)
                .collect();
        }
        PickCmd::Group => crate::rack::open_box(s, crate::rack::RBox::GroupSel, at),
        PickCmd::Rename => crate::rack::open_box(s, crate::rack::RBox::Channel(row), at),
        PickCmd::ChangeColor => {
            crate::rack::open_box(s, crate::rack::RBox::Channel(row), at);
            if let Some(b) = s.pat_ui.name_box.as_mut() {
                b.palette = true;
            }
        }
        PickCmd::RandomColor => {
            crate::control_ui::settle_ids(s);
            let id = s.session.project.channels[row].id.0;
            let color = crate::edit::rack::random_color_of(u64::from(ch));
            let mut command = Command::set_channel(id);
            if let Command::SetChannel { color: value, .. } = &mut command {
                *value = crate::control::command::color_text(Some(color));
            }
            return crate::control_ui::command(s, "Channel color", None, vec![command]).err();
        }
        PickCmd::LoadSample => return crate::rack::run(app, crate::rack::RCmd::LoadSample(row)),
        PickCmd::EditSample => return edit_sample(app, row),
        // Through the rack's command, so it is one undo step there too.
        PickCmd::CutItself => return crate::rack::run(app, crate::rack::RCmd::CutItself(row)),
        PickCmd::Clone => {
            let rows = selected_pick_rows(s, src, row);
            crate::rack::clone_rows(app, &rows);
        }
        PickCmd::Delete => {
            let rows = selected_pick_rows(s, src, row);
            crate::rack::ask_delete(s, rows);
        }
    }
    None
}


/// Channel rack rows for the active Picker multi-selection when `src` is part of it, else just `fallback_row`.
fn selected_pick_rows(s: &State, src: ClipSource, fallback_row: usize) -> Vec<usize> {
    if s.playlist.pick_sel.len() <= 1 || !s.playlist.pick_sel.contains(&src) {
        return vec![fallback_row];
    }
    let rows: Vec<usize> = s
        .playlist
        .pick_sel
        .iter()
        .filter_map(|&item| match item {
            ClipSource::Channel(idx) => s.session.project.channels.iter().position(|c| c.index == idx),
            ClipSource::Pattern(_) => None,
        })
        .collect();
    if rows.is_empty() { vec![fallback_row] } else { rows }
}

/// Edit sample... of a picker item (Haze's design; the original opens its audio editor): rack row `row`'s
/// sample goes into Tesla on the master track, its first Tesla when that holds no sample, else a new one in the first
/// free slot, as Open capture in audio editor puts the retro audio capture there (spec: plugins/tesla/README.md
/// "Recording into Tesla from Haze"). Tesla keeps the file's path; the channel keeps its sample as it was.
pub(super) fn edit_sample(app: &mut App, row: usize) -> Option<String> {
    let path = app.state.session.project.channels.get(row)?.sample_path.clone().filter(|p| !p.is_empty())?;
    let file = std::path::PathBuf::from(crate::plugins::resolve_sample(&app.state.session.settings, &path));
    let name = file.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
    // A WAV keeps its own sample format; other files are decoded as the engine plays them.
    let sample = match std::fs::read(&file).map_err(|e| e.to_string()).and_then(|b| haze_wave::wav::read(&b)) {
        Ok(s) => s,
        Err(_) => match engine::sample::load(&file) {
            Ok(s) => haze_wave::sample::Sample::from_channels(
                s.rate,
                vec![s.left, s.right],
                haze_wave::sample::Format::Float32,
            ),
            Err(e) => return Some(format!("{name} could not be read: {e}")),
        },
    };
    let text = file.to_string_lossy().into_owned();
    if app.tesla_for_recording(0, |s| {
        s.sample = sample;
        s.path = text;
    }) {
        Some(format!("{name} is in the audio editor"))
    } else {
        app.state.message.take()
    }
}

/// "Edit automation clip..." of a parameter menu (spec: plugins/plugin-parameters.md §5.2, a Haze choice): the
/// playlist comes to the front with automation clip channel `ch` as the current clip source, its clips in the shown
/// arrangement selected, and the first of them in view (its start at the left edge, its track at the top). Whether the
/// arrangement has one.
pub fn reveal_source(s: &mut State, ch: u16) -> bool {
    let src = ClipSource::Channel(ch);
    s.playlist.source = Some(src);
    s.playlist.picker = PickKind::Automation;
    s.playlist.sel = clips(&s.session).iter().enumerate().filter(|(_, c)| c.source == src).map(|(i, _)| i).collect();
    s.raise(crate::app::Win::Playlist);
    let Some(first) =
        clips(&s.session).iter().filter(|c| c.source == src).min_by_key(|c| (c.position, c.track)).copied()
    else {
        return false;
    };
    s.playlist_scroll.0 = first.position as f32 / ref_bar(&s.session) as f32 * s.playlist_bar_w;
    s.playlist_scroll.1 = Rows::new(s).top(first.track);
    true
}

/// Change icon... ▸: None, then [`ICONS`], the current one ticked; each sets the icon of `key` (a rack row, a mixer
/// track's `TRACK_ICON_KEY + track` or an `fx_key`).
pub fn icon_items(s: &crate::session::Session, key: usize) -> Vec<PItem> {
    // A container's member: its own icon, saved with the container (`crate::container::Member::icon`).
    let cur = match crate::edit::container::of_key(s, key) {
        Some((t, k, id)) => crate::edit::container::member(s, t, k, id).and_then(|m| m.icon),
        None => window_icon(&s.project, key),
    };
    let mut v = vec![PItem::new("None", Cmd::SetIcon(key, None)).mark(Mark::Check(cur.is_none()))];
    v.extend(
        ICONS.iter().enumerate().map(|(i, &(name, icon))| {
            PItem::new(name, Cmd::SetIcon(key, Some(i))).mark(Mark::Check(cur == Some(icon)))
        }),
    );
    v
}

/// Topmost clip under (x, y): the last one in the list (drawn on top).
pub fn clip_at(s: &crate::session::Session, g: &PGeom, x: f32, y: f32) -> Option<usize> {
    clips(s).iter().enumerate().rev().find(|(_, c)| g.clip_rect(c).contains(x, y)).map(|(i, _)| i)
}

/// `c` as drawn with its edges `left` and `right` px from where they are, for a resize on its way
/// (spec: ui/animations.md §4.10). The window goes with the edges, as in [`resize_left`] and [`resize_right`], so that
/// the content stays put.
pub fn with_edges(s: &crate::session::Session, g: &PGeom, c: &Clip, left: f32, right: f32) -> Clip {
    let (start, stop) = c.precise_range();
    let dl = f64::from(left) / f64::from(g.ppt);
    let dr = f64::from(right) / f64::from(g.ppt);
    let end = (stop + dr).max(1.0);
    let pos = (start + dl).clamp(0.0, end - 1.0);
    let mut drawn = *c;
    drawn.set_precise_range(pos, end);
    if c.window.is_some() || dl != 0.0 {
        let (w0, w1) = window(s, c);
        let from = (w0 + to_src(s, c.source, pos - start)).max(0.0);
        drawn.window = Some((from, w1 + to_src(s, c.source, end - stop)));
    }
    drawn
}

/// Screen x of an automation point of clip `c`.
pub fn point_x(s: &crate::session::Session, g: &PGeom, c: &Clip, beat: f64) -> f32 {
    let (w0, _) = window(s, c);
    g.x64(c.precise_range().0 + (beat - w0) * f64::from(g.ppq)) as f32
}

/// Beat in the automation under screen x for clip `c`.
pub fn beat_at(s: &crate::session::Session, g: &PGeom, c: &Clip, x: f32) -> f64 {
    let (w0, _) = window(s, c);
    w0 + (g.tick_at64(x) - c.precise_range().0) / f64::from(g.ppq)
}

/// The point of an automation clip near (x, y) (8 px).
pub fn point_near(s: &crate::session::Session, g: &PGeom, ci: usize, x: f32, y: f32) -> Option<usize> {
    let c = clips(s).get(ci)?;
    let ClipSource::Channel(ch) = c.source else { return None };
    let a = s.project.automation(ch)?;
    let body = g.body(c);
    a.points
        .iter()
        .enumerate()
        .map(|(i, p)| (i, (point_x(s, g, c, p.beat) - x).hypot(value_y(body, p.value) - y)))
        .filter(|&(_, d)| d <= 11.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// The tension handle (the segment's midpoint on the curve) near (x, y): index of the segment's end point.
pub fn handle_near(s: &crate::session::Session, g: &PGeom, ci: usize, x: f32, y: f32) -> Option<usize> {
    let c = clips(s).get(ci)?;
    let ClipSource::Channel(ch) = c.source else { return None };
    let a = s.project.automation(ch)?;
    let body = g.body(c);
    (1..a.points.len()).find(|&i| {
        let (p, q) = (a.points[i - 1], a.points[i]);
        if !q.mode.has_tension() || matches!(q.mode, AutoMode::Hold) {
            return false;
        }
        let mid = (p.beat + q.beat) / 2.0;
        let hx = point_x(s, g, c, mid);
        let hy = value_y(body, a.value_at(mid).unwrap_or(0.0));
        (hx - x).hypot(hy - y) <= 9.5 && (point_x(s, g, c, q.beat) - point_x(s, g, c, p.beat)) > 16.0
    })
}

/// Distance from (x, y) to the curve at x.
pub fn curve_dist(s: &crate::session::Session, g: &PGeom, ci: usize, x: f32, y: f32) -> Option<f32> {
    let c = clips(s).get(ci)?;
    let ClipSource::Channel(ch) = c.source else { return None };
    let a = s.project.automation(ch)?;
    let v = a.value_at(beat_at(s, g, c, x))?;
    Some((value_y(g.body(c), v) - y).abs())
}

pub fn clip_menu(s: &crate::session::Session, i: usize, x: f32, y: f32) -> Popup {
    let c = clips(s)[i];
    let head = match source_kind(s, c.source) {
        PickKind::Pattern => "Pattern clip",
        PickKind::Audio => "Audio clip",
        PickKind::Automation => "Automation clip",
    };
    let mut items = vec![
        PItem::head(head),
        PItem::new("Preview", Cmd::ClipPreview(i)),
        PItem::sep(),
        PItem::new("Muted", Cmd::ClipMute(i)).mark(Mark::Check(c.muted)),
        PItem::sep(),
        PItem::new("Rename...", Cmd::ClipRename(i)),
        PItem::new("Random color", Cmd::ClipRandomColor(i)),
        PItem::sep(),
    ];
    match source_kind(s, c.source) {
        PickKind::Pattern => {
            items.push(PItem::new("Edit pattern", Cmd::ClipEditSource(i)));
            items.push(PItem::new("Make unique", Cmd::ClipUnique(i)));
        }
        PickKind::Audio => {
            items.push(PItem::new("Make unique", Cmd::ClipUnique(i)));
            items.push(PItem::new("Make unique as sample", Cmd::ClipUniqueSample(i)));
            items.extend(crate::clip_props::menu_items(&c, i));
            items.extend(crate::clip_chop::menu_items(s, i));
            items.push(crate::auto_targets::automate_item(i));
        }
        PickKind::Automation => {}
    }
    items.push(PItem::new("Select all similar clips", Cmd::ClipSelectSimilar(i)));
    items.push(PItem::new("Delete", Cmd::ClipDelete(i)));
    Popup { x, y, items, sub: None, scroll: [0; 2] }
}

/// Right-click on an audio or automation clip in the picker (§10a): its channel's menu, as FL shows it there.
pub fn pick_menu(s: &crate::session::Session, ch: u16, x: f32, y: f32) -> Popup {
    let audio = source_kind(s, ClipSource::Channel(ch)) == PickKind::Audio;
    let it = |label: &'static str, c: PickCmd| PItem::new(label, Cmd::Pick(c, ch));
    let mut items = Vec::new();
    if audio {
        items.push(it("Preview", PickCmd::Preview));
    }
    items.extend([
        it("Select in arranger", PickCmd::SelectInPlaylist),
        it("Group selected...", PickCmd::Group),
        PItem::sep(),
        it("Rename, color and icon...", PickCmd::Rename),
        it("Change color...", PickCmd::ChangeColor),
        it("Random color", PickCmd::RandomColor),
        match s.project.channels.iter().position(|c| c.index == ch) {
            Some(row) => PItem::sub("Change icon...", icon_items(s, row)),
            None => PItem::not_yet("Change icon..."),
        },
        PItem::sep(),
    ]);
    if audio {
        // Greyed while the channel has no sample to open.
        let edit = it("Edit sample...", PickCmd::EditSample);
        let has = s.project.channel(ch).is_some_and(|c| c.sample_path.as_deref().is_some_and(|p| !p.is_empty()));
        items.extend([it("Load sample...", PickCmd::LoadSample), if has { edit } else { edit.off() }]);
    }
    // Ticked while the channel's cut and cut by are one group, as on the rack's channel menu (ui/channel-rack.md §18).
    let cuts = s.project.channel(ch).is_some_and(|c| crate::rack::cuts_itself(&c.misc));
    items.extend([
        it("Chokes itself", PickCmd::CutItself).mark(Mark::Check(cuts)),
        PItem::sep(),
        it("Clone", PickCmd::Clone),
    ]);
    if !audio {
        items.push(it("Clone with links", PickCmd::Clone));
    }
    items.push(it("Delete...", PickCmd::Delete));
    Popup { x, y, items, sub: None, scroll: [0; 2] }
}

/// A track's Performance settings ▸ (spec: ui/performance-mode.md §4): Press, Motion, Trigger sync with Queue and
/// Tolerant, Position sync, a column each.
pub fn perf_items(s: &crate::session::Session, t: u16) -> Vec<PItem> {
    use model::PerfSettings as P;
    let p = track_info(s, t).map(|x| x.perf).unwrap_or_default();
    let list = |head: &'static str, which: u8, labels: &[&'static str], on: u8, col: bool| {
        let mut v = vec![PItem { col, ..PItem::head(head) }];
        v.extend(
            labels
                .iter()
                .enumerate()
                .map(|(k, l)| PItem::new(*l, Cmd::PerfSet(t, which, k as u8)).mark(Mark::Radio(on == k as u8))),
        );
        v
    };
    let mut items = list("Press", 0, &P::PRESSES, p.press, false);
    items.extend(list("Motion", 1, &P::MOTIONS, p.motion, true));
    items.extend(list("Trigger sync", 2, &P::SYNCS, p.trigger_sync, true));
    items.push(PItem::new("Queue", Cmd::PerfSet(t, 4, u8::from(!p.queue))).mark(Mark::Check(p.queue)));
    items.push(PItem::new("Tolerant", Cmd::PerfSet(t, 5, u8::from(!p.tolerant))).mark(Mark::Check(p.tolerant)));
    items.extend(list("Position sync", 3, &P::SYNCS, p.position_sync, true));
    items
}

/// Marker `i`'s menu (§7a): the row's items at `tick`, a header "<name> at <bar>:<step>:<tick>", Delete, Rename...,
/// Move content left / right, then its action.
pub fn marker_menu(s: &crate::session::Session, i: usize, tick: u32, x: f32, y: f32) -> Popup {
    let Some(m) = markers(s).get(i) else { return lane_menu(tick, x, y) };
    let (b, st, t) = crate::views::toolbar::bst_ticks(f64::from(m.position) * 96.0 / f64::from(ppq(s)));
    let mut items = lane_items(tick);
    items.extend([
        PItem { head: true, ..PItem::new(format!("{} at {b}:{st:02}:{t:02}", m.name), Cmd::Nothing) },
        PItem::new("Delete", Cmd::DeleteMarker(i)),
        PItem::new("Rename...", Cmd::RenameMarker(i)),
        PItem::sep(),
        PItem::new("Move content left", Cmd::MoveContent(i, false)),
        PItem::new("Move content right", Cmd::MoveContent(i, true)),
        PItem::head("Action"),
    ]);
    items.extend(
        MARKER_ACTIONS.iter().map(|&(l, k)| PItem::new(l, Cmd::MarkerAction(i, k)).mark(Mark::Radio(m.kind == k))),
    );
    Popup { x, y, items, sub: None, scroll: [0; 2] }
}

/// An audio clip (not a collapsed group's strip): the clips with fades and gain.
pub fn is_audio_clip(s: &crate::session::Session, g: &PGeom, c: &Clip) -> bool {
    source_kind(s, c.source) == PickKind::Audio && matches!(c.source, ClipSource::Channel(_)) && !g.rows.strip(c.track)
}

/// Pixels of `ms` milliseconds of an audio clip's fades: the song's time at the tempo, as the engine plays them
/// (spec: audio/audio-clips.md "Fades and clip gain"), whatever the channel's pitch or stretch.
pub fn ms_px(s: &crate::session::Session, g: &PGeom, ms: f32) -> f32 {
    (f64::from(ms) / fade_ms_per_tick(s)) as f32 * g.ppt
}

/// Where an audio clip's fades end on screen: (fade-in end x, fade-out start x). The fades the record holds, bits or
/// not: automatic crossfades keep them in step with the clips (`follow_crossfades`), and with the switch off every
/// stored fade plays.
pub fn fade_xs(s: &crate::session::Session, g: &PGeom, c: &Clip) -> (f32, f32) {
    let body = g.body(c);
    let fin = c.stored_fade_in().map_or(0.0, |f| ms_px(s, g, f.0)).min(body.w);
    let fout = c.stored_fade_out().map_or(0.0, |f| ms_px(s, g, f.0)).min(body.w);
    (snap(f64::from(body.x) + f64::from(fin)), snap(f64::from(body.right()) - f64::from(fout)))
}

/// The crossfade audio clip `b` makes with an earlier clip, when there is one to draw: the switch is on, both edges
/// belong to it and each is the other's longest overlap (`model::crossfade::partner_before`), neither clip is muted.
pub fn crossfade(s: &crate::session::Session, g: &PGeom, b: usize) -> Option<Xfade> {
    let all = clips(s);
    let c = all.get(b).filter(|c| !c.muted && is_audio_clip(s, g, c))?;
    let a = model::crossfade::partner_before(&s.project, all, b).filter(|&a| !all[a].muted)?;
    let (_, t_in) = c.stored_fade_in()?;
    let t_out = all[a].fade_out_tension();
    Some(Xfade { a, b, x0: g.body(c).x, x1: fade_xs(s, g, c).0, t_in, t_out })
}
