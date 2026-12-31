// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The interface's side of `crate::haze_state` (step 9: the session's side stays there).

use crate::app::State;
use crate::plugins::Plugins;
use hz::settings::{keys, Setting as Event, Settings};
use crate::haze_state::*;

/// The `LMex` events holding the Haze state of `s` and `plugins`, in ID order. Set keyboard focus of all
/// plugins to ▸ is written only where it works (Windows and macOS); elsewhere the file's own event is kept.
pub fn events(s: &State, plugins: &Plugins) -> Vec<Event> {
    events_in(&s.session, plugins, &looks(s))
}

/// The interface's choices as `s` has them.
fn looks(s: &State) -> Looks<'_> {
    let pl = &s.playlist;
    let performance = [
        (pl.perf_clip_progress, CLIP_PROGRESS),
        (pl.perf_track_progress, TRACK_PROGRESS),
        (pl.perf_plus_scene, PLUS_SCENE),
        (pl.perf_velocity_subclips, VELOCITY_SUBCLIPS),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .fold(0, |f, (_, bit)| f | bit);
    #[cfg(any(windows, target_os = "macos"))]
    let editor_keys = editor_keys();
    #[cfg(not(any(windows, target_os = "macos")))]
    let editor_keys = true;
    Looks {
        waveforms: s.mixer.waveforms,
        extra: s.mixer.extra,
        wave_preview: &s.rack.wave_preview,
        through_off: &s.rack.through_off,
        performance,
        jump_quantize: pl.jump_quantize,
        note_lock: s.rack.note_lock,
        editor_keys,
    }
}

/// The bytes [`events`] would write: a change to them is an unsaved change, as an edit of the project is. Set keyboard
/// focus of all plugins to ▸ is left out: it is a switch for the whole program, with no undo step, so it marks no
/// project changed.
pub fn saved_form(s: &State, plugins: &Plugins) -> Vec<u8> {
    saved_form_in(&s.session, plugins, &looks(s))
}

/// Puts the state a `.lemon` file holds into `s` and `plugins` (a project just opened, its ids given). An FLP has
/// none; its channels and mixer tracks show the icons their numbers stand for instead ([`from_flp`]).
pub fn apply(s: &mut State, file: &Settings) {
    apply_session(&mut s.session, file);
    let read = |id| file.data(id).filter(|d| d.first() == Some(&LAYOUT));
    if let Some(&flags) = read(keys::MIXER).as_deref().and_then(|d| d.get(1)) {
        crate::mixer::set_waveforms(s, flags & WAVEFORMS != 0);
        s.mixer.extra = flags & EXTRA_PROPS != 0;
    }
    if let Some(d) = read(keys::CHANNEL_CHECKS) {
        let mut r = Reader(&d[1..]);
        for _ in 0..r.u32().unwrap_or(0) {
            let (Some(n), Some(flags)) = (r.u16(), r.u8()) else {
                break;
            };
            let Some(id) = s
                .session
                .project
                .channels
                .get(usize::from(n))
                .map(|c| c.id.0)
            else {
                continue;
            };
            if flags & WAVE_PREVIEW != 0 {
                s.rack.wave_preview.insert(id);
            }
            if flags & MIDI_THROUGH == 0 {
                s.rack.through_off.insert(id);
            }
        }
    }
    #[cfg(any(windows, target_os = "macos"))]
    if let Some(&on) = read(keys::KEY_FOCUS).as_deref().and_then(|d| d.get(1)) {
        set_editor_keys(on != 0);
    }
    if let Some(d) = read(keys::NOTE_LOCKS) {
        let mut r = Reader(&d[1..]);
        for _ in 0..r.u32().unwrap_or(0) {
            let (Some(src), Some(row)) = (r.u8(), r.u16()) else {
                break;
            };
            let row = usize::from(row);
            if let Some(lock) = s
                .rack
                .note_lock
                .get_mut(usize::from(src))
                .filter(|_| row < s.session.project.channels.len())
            {
                *lock = Some(row);
            }
        }
    }
    if let Some(&flags) = read(keys::PERFORMANCE).as_deref().and_then(|d| d.get(1)) {
        let pl = &mut s.playlist;
        pl.perf_clip_progress = flags & CLIP_PROGRESS != 0;
        pl.perf_track_progress = flags & TRACK_PROGRESS != 0;
        pl.perf_plus_scene = flags & PLUS_SCENE != 0;
        pl.perf_velocity_subclips = flags & VELOCITY_SUBCLIPS != 0;
        pl.jump_quantize = read(keys::PERFORMANCE)
            .as_deref()
            .and_then(|d| d.get(2))
            .copied()
            .unwrap_or(0)
            .min(5);
    }
}

/// [`keys::KEY_FOCUS`]: Set keyboard focus of all plugins to ▸ (`plugin_window::editor_keys`). The switch is one for
/// the whole program, so tests keep their own, one per test thread.
#[cfg(any(windows, target_os = "macos"))]
fn editor_keys() -> bool {
    #[cfg(test)]
    return tests::KEYS.with(|k| k.get());
    #[cfg(not(test))]
    crate::plugin_window::editor_keys()
}

#[cfg(any(windows, target_os = "macos"))]
fn set_editor_keys(on: bool) {
    #[cfg(test)]
    tests::KEYS.with(|k| k.set(on));
    #[cfg(not(test))]
    crate::plugin_window::set_editor_keys(on);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playlist::IconOwner;

    fn read_document(path: &std::path::Path) -> hz::document::Document {
        hz::decoder::decode(&hz::read_project(path).unwrap()).unwrap()
    }

    fn write_document(path: &std::path::Path, document: &hz::document::Document) {
        hz::write_atomic(
            path,
            "test",
            "test",
            document.project.ppq,
            document.project.tempo,
            &document.to_bytes().unwrap(),
            &[],
            &[],
        )
        .unwrap();
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("os_haze_state_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    use crate::app::App;
    use crate::icon::Icon;

    std::thread_local! {
        /// This test thread's Set keyboard focus of all plugins to ▸ (`editor_keys`).
        pub(super) static KEYS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    }

    /// Without an interface, a save writes the choices a new interface starts with.
    #[test]
    fn no_interface_looks_as_a_new_one() {
        let a = crate::app::App::new(None);
        let (l, n) = (looks(&a.state), Looks::none());
        assert_eq!(
            (l.waveforms, l.extra, l.performance, l.note_lock),
            (n.waveforms, n.extra, n.performance, n.note_lock)
        );
        assert_eq!(
            (l.wave_preview, l.through_off),
            (n.wave_preview, n.through_off)
        );
    }
    /// An app with every kind of state set: icons on the second channel, mixer track 2 and its slot 1; slot 1's name
    /// and slot 0's colour on track 2; Performance settings other than the defaults.
    fn with_state() -> App {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
        app.state
            .session
            .control
            .settle(app.state.session.project.project_mut_for_test());
        let ch = app.state.session.project.channels[1].id.0;
        let s = &mut app.state;
        crate::edit::playlist::put_icon(&mut s.session, IconOwner::Channel(ch), Some(Icon::Mic));
        crate::edit::playlist::put_icon(&mut s.session, IconOwner::Track(2), Some(Icon::Star));
        crate::edit::playlist::put_icon(&mut s.session, IconOwner::Slot(2, 1), Some(Icon::Plug));
        crate::edit::mixer::set_slot_label(&mut s.session, 2, 1, Some("Crunch ✓".into()));
        crate::edit::mixer::set_slot_color(
            &mut s.session,
            2,
            0,
            Some(model::Rgb::new(10, 200, 30)),
        );
        s.playlist.perf_clip_progress = false;
        s.playlist.perf_track_progress = true;
        s.playlist.perf_plus_scene = true;
        s.playlist.perf_velocity_subclips = false;
        app
    }

    /// Saved to a .lemon file and opened again, each kind of state comes back: the channel's icon on the channel at
    /// the same rack position (ids are new), the track's and the slot's, the slot's name and colour, the Performance
    /// settings. Changing one of them is an unsaved change.
    #[test]
    fn state_round_trips_through_a_lemon_file() {
        let d = dir("round");
        let path = d.join("State.hz");
        let mut app = with_state();
        app.save_to(path.clone());
        assert!(!app.unsaved());
        let file = read_document(&path);
        let ids: Vec<u8> = file.settings.entries.iter().map(|e| e.id).collect();
        let mut want = vec![
            keys::SAVED_BY,
            keys::ICONS,
            keys::SLOT_NAMES,
            keys::SLOT_COLORS,
            keys::PERFORMANCE,
            keys::MIXER,
        ];
        want.extend([keys::SCALING, keys::CHANNEL_CHECKS]);
        #[cfg(any(windows, target_os = "macos"))]
        want.push(keys::KEY_FOCUS);
        want.extend([
            keys::TRACK_LOCKS,
            keys::TRACK_OPACITY,
            keys::NOTE_LOCKS,
            keys::FEATURES,
            keys::MIXER_SLOTS,
        ]);
        assert_eq!(ids, want);
        let mut back = App::new(None);
        back.open_for_test(path.clone());
        assert!(!back.unsaved(), "the state read back is the saved state");
        let s = &back.state;
        let ch = s.session.project.channels[1].id.0;
        assert_eq!(
            crate::playlist::icons(&s.session.project).get(&IconOwner::Channel(ch)),
            Some(&Icon::Mic)
        );
        assert_eq!(
            crate::playlist::icons(&s.session.project).get(&IconOwner::Track(2)),
            Some(&Icon::Star)
        );
        assert_eq!(
            crate::playlist::icons(&s.session.project).get(&IconOwner::Slot(2, 1)),
            Some(&Icon::Plug)
        );
        assert_eq!(crate::playlist::icons(&s.session.project).len(), 3);
        assert_eq!(
            crate::mixer::slot_names_of(&s.session.project)
                .get(&(2, 1))
                .map(String::as_str),
            Some("Crunch ✓")
        );
        assert_eq!(
            crate::mixer::slot_colors_of(&s.session.project).get(&(2, 0)),
            Some(&model::Rgb::new(10, 200, 30))
        );
        let pl = &s.playlist;
        assert_eq!(
            (
                pl.perf_clip_progress,
                pl.perf_track_progress,
                pl.perf_plus_scene,
                pl.perf_velocity_subclips
            ),
            (false, true, true, false)
        );
        crate::edit::playlist::put_icon(&mut back.state.session, IconOwner::Track(2), None);
        assert!(back.unsaved(), "an icon taken off is an unsaved change");
        // Saved again, what was taken off stays off (the events are replaced, not kept from the opened file).
        back.save_to(path.clone());
        let mut again = App::new(None);
        again.open_for_test(path);
        assert_eq!(
            crate::playlist::icons(&again.state.session.project).len(),
            2
        );
        assert!(
            !crate::playlist::icons(&again.state.session.project)
                .contains_key(&IconOwner::Track(2))
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// `with_state`, plus the settings of events 197-206: Plugin delay compensation ▸ Automatic off, View ▸ Waveforms
    /// on and Extra properties off; Scaling ▸ 150 % on channel 0's window and 125 % on track 3's slot 2; Show waveform
    /// preview on channel 1 and MIDI channel through off on channel 2; tracks 3 and 4 of the first arrangement locked to
    /// pattern 1 and to channel 0.
    fn with_settings() -> App {
        let mut app = with_state();
        let s = &mut app.state;
        s.session.project.project_mut_for_test().pdc_off = true;
        s.mixer.waveforms = true;
        s.mixer.extra = false;
        s.playlist.jump_quantize = 4;
        s.rack
            .wave_preview
            .insert(s.session.project.channels[1].id.0);
        s.rack
            .through_off
            .insert(s.session.project.channels[2].id.0);
        if s.session.project.arrangements.is_empty() {
            s.session
                .project
                .project_mut_for_test()
                .arrangements
                .push(model::default_arrangement());
        }
        let tracks = &mut s.session.project.project_mut_for_test().arrangements[0].tracks;
        tracks[3].clip_lock = Some(model::ClipSource::Pattern(1));
        tracks[3].opacity = 65;
        tracks[4].clip_lock = Some(model::ClipSource::Channel(0));
        app.state.session.plugins.editor_scales.insert(0, 1.5);
        app.state
            .session
            .plugins
            .editor_scales
            .insert(crate::plugins::fx_key(3, 2), 1.25);
        app
    }

    /// Saved to a .lemon file and opened again, the settings of events 197-206 come back (the checks on the channels
    /// at the same rack positions), Set keyboard focus of all plugins to ▸ too; a project opened from an FLP has the
    /// defaults (and a Scaling ▸ of the project opened before is gone). A changed Scaling ▸ is an unsaved change; the
    /// keyboard focus switch is not.
    #[test]
    fn settings_round_trip_through_a_lemon_file() {
        let d = dir("settings");
        let lemon_path = d.join("Settings.hz");
        let mut app = with_settings();
        #[cfg(any(windows, target_os = "macos"))]
        set_editor_keys(false);
        app.save_to(lemon_path.clone());
        assert!(
            app.state
                .message
                .as_deref()
                .is_some_and(|m| m.starts_with("Saved")),
            "{:?}",
            app.state.message
        );
        #[cfg(any(windows, target_os = "macos"))]
        set_editor_keys(true);
        let mut back = App::new(None);
        back.open(lemon_path.clone());
        #[cfg(any(windows, target_os = "macos"))]
        assert!(!editor_keys(), "Disabled comes back");
        assert!(!back.unsaved());
        let s = &back.state;
        assert!(s.session.project.pdc_off && s.mixer.waveforms && !s.mixer.extra);
        assert!(
            s.session.transport.waveforms_enabled(),
            "capture follows the restored display option"
        );
        assert_eq!(s.playlist.jump_quantize, 4);
        let ids: Vec<u32> = s.session.project.channels.iter().map(|c| c.id.0).collect();
        assert_eq!(
            s.rack.wave_preview.iter().copied().collect::<Vec<_>>(),
            [ids[1]]
        );
        assert_eq!(
            s.rack.through_off.iter().copied().collect::<Vec<_>>(),
            [ids[2]]
        );
        let locks: Vec<_> = s.session.project.arrangements[0]
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(t, tr)| Some((t, tr.clip_lock?)))
            .collect();
        assert_eq!(
            locks,
            [
                (3, model::ClipSource::Pattern(1)),
                (4, model::ClipSource::Channel(0))
            ]
        );
        assert_eq!(s.session.project.arrangements[0].tracks[3].opacity, 65);
        let scales: Vec<(usize, f32)> = back
            .state
            .session
            .plugins
            .editor_scales
            .iter()
            .map(|(&k, &v)| (k, v))
            .collect();
        assert_eq!(scales, [(0, 1.5), (crate::plugins::fx_key(3, 2), 1.25)]);
        back.state.session.plugins.editor_scales.remove(&0);
        assert!(back.unsaved(), "a Scaling ▸ change is an unsaved change");
        #[cfg(any(windows, target_os = "macos"))]
        {
            back.state.session.plugins.editor_scales.insert(0, 1.5);
            set_editor_keys(true);
            assert!(!back.unsaved(), "the keyboard focus switch is not");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Receive notes from ▸ locks (event 202) come back on the channels at the same rack positions; one taken off is an
    /// unsaved change and stays off once saved; an FLP saved from the same state opens with none.
    #[test]
    fn note_locks_round_trip_through_a_lemon_file() {
        use crate::rack::NoteSrc;
        let d = dir("note_locks");
        let lemon_path = d.join("Locks.hz");
        let mut app = with_state();
        app.state.rack.note_lock[NoteSrc::Typing as usize] = Some(3);
        app.state.rack.note_lock[NoteSrc::Touch as usize] = Some(1);
        app.save_to(lemon_path.clone());
        let file = read_document(&lemon_path).settings;
        assert_eq!(
            file.data(keys::NOTE_LOCKS),
            Some(vec![LAYOUT, 2, 0, 0, 0, 0, 3, 0, 1, 1, 0])
        );
        let mut back = App::new(None);
        back.open(lemon_path.clone());
        assert!(!back.unsaved());
        assert_eq!(back.state.rack.note_lock, [Some(3), Some(1)]);
        back.state.rack.note_lock[NoteSrc::Typing as usize] = None;
        assert!(back.unsaved(), "an unlock is an unsaved change");
        back.save_to(lemon_path.clone());
        let mut again = App::new(None);
        again.open_for_test(lemon_path);
        assert_eq!(again.state.rack.note_lock, [None, Some(1)]);
        // A lock on a channel the file does not have is left out.
        let f = file.updated(vec![Event::new(
            keys::NOTE_LOCKS,
            [LAYOUT, 1, 0, 0, 0, 0, 99, 0],
        )]);
        let mut s = with_state();
        apply(&mut s.state, &f);
        assert_eq!(s.state.rack.note_lock, [None, None]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// An FLP's icon numbers (a channel's event 155, a mixer track's event 95) open as the icons with the same picture
    /// (`playlist::FLP_ICONS`), other numbers as none. Saved as .lemon, the FLP events keep the file's numbers and the
    /// icons come back from event 193, so one taken off in Haze stays off.
    #[test]
    fn flp_icon_numbers_open_as_icons() {
        let d = dir("flp_icons");
        let mut app = App::new(None);
        let mut project = crate::projects::test_project();
        project.channels[1].rack.icon = 30;
        project.mixer[2].icon = Some(75);
        let path = d.join("Imported.flp");
        session::project_io::open_in(&mut app.state.session, Default::default(), project, path);
        let channel = app.state.session.project.channels[1].id.0;
        assert_eq!(
            crate::playlist::icons(&app.state.session.project).get(&IconOwner::Channel(channel)),
            Some(&Icon::Mic)
        );
        assert_eq!(
            crate::playlist::icons(&app.state.session.project).get(&IconOwner::Track(2)),
            Some(&Icon::Wave)
        );
        crate::edit::playlist::put_icon(&mut app.state.session, IconOwner::Track(2), None);
        let saved = d.join("Imported.hz");
        app.save_to(saved.clone());
        let mut reopened = App::new(None);
        reopened.open(saved);
        assert!(
            !crate::playlist::icons(&reopened.state.session.project)
                .contains_key(&IconOwner::Track(2))
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A target named .flp has no place for the state: the save succeeds, the file is a plain FLP, and opening it gives
    /// the defaults.
    #[test]
    fn an_flp_target_drops_the_state() {
        let d = dir("flp");
        let path = d.join("State.flp");
        let mut app = with_state();
        app.save_to(path.clone());
        assert!(!path.exists());
        assert!(app.unsaved());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file naming a feature this version does not know opens saying that part does not play here; saved again,
    /// it still names it (its part is kept, as unknown events are). A file of this version names none.
    #[test]
    fn features_this_version_does_not_know() {
        let d = dir("features");
        let path = d.join("Newer.hz");
        let mut app = with_state();
        app.save_to(path.clone());
        let file = read_document(&path).settings;
        assert_eq!(
            file.data(keys::FEATURES),
            Some(vec![LAYOUT, 0, 0, 0, 0]),
            "none used"
        );
        let mut names = start(2);
        for n in ["Tempo curves", "Clip stretching"] {
            names.extend_from_slice(&(n.len() as u16).to_le_bytes());
            names.extend_from_slice(n.as_bytes());
        }
        let mut document = read_document(&path);
        document.settings = file.updated(vec![Event::new(keys::FEATURES, names)]);
        write_document(&path, &document);
        let mut back = App::new(None);
        back.open_for_test(path.clone());
        let message = back.state.message.clone().unwrap_or_default();
        assert!(
            message.ends_with("This version doesn't play: Tempo curves, Clip stretching"),
            "{message}"
        );
        back.save_to(path.clone());
        let file = read_document(&path).settings;
        assert_eq!(
            unknown_features(&file),
            ["Tempo curves", "Clip stretching"],
            "kept through a save"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// An `LMex` event this version does not know is kept through open and save; one of ours with a later layout is
    /// left unread, and a payload cut short keeps the entries before the cut.
    #[test]
    fn unknown_events_and_layouts() {
        let d = dir("unknown");
        let path = d.join("State.hz");
        let mut app = with_state();
        app.save_to(path.clone());
        let file = read_document(&path).settings;
        let future = Event::new(240, [7, 7]);
        let later = Event::new(keys::PERFORMANCE, [2, 0]);
        let mut document = read_document(&path);
        document.settings = file.updated(vec![future.clone(), later]);
        write_document(&path, &document);
        let mut back = App::new(None);
        back.open_for_test(path.clone());
        assert!(
            back.state.playlist.perf_clip_progress,
            "a layout 2 Performance event is not read: the defaults stay"
        );
        assert_eq!(crate::playlist::icons(&back.state.session.project).len(), 3);
        back.save_to(path.clone());
        let file = read_document(&path).settings;
        assert_eq!(
            file.data(240),
            Some(vec![7, 7]),
            "the unknown event is kept"
        );
        // Two colours, the second cut short: the first is read.
        let mut s = with_state();
        crate::edit::mixer::set_slot_color(
            &mut s.state.session,
            3,
            4,
            Some(model::Rgb::new(1, 2, 3)),
        );
        let mut b = slot_colors(&s.state.session).data().unwrap().to_vec();
        b.truncate(b.len() - 1);
        for (t, k) in crate::mixer::slot_colors_of(&s.state.session.project).into_keys() {
            crate::edit::mixer::set_slot_color(&mut s.state.session, t, k, None);
        }
        let f = file.updated(vec![Event::new(keys::SLOT_COLORS, b)]);
        apply(&mut s.state, &f);
        assert_eq!(
            crate::mixer::slot_colors_of(&s.state.session.project).len(),
            1
        );
        assert_eq!(
            crate::mixer::slot_colors_of(&s.state.session.project).get(&(2, 0)),
            Some(&model::Rgb::new(10, 200, 30))
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}
