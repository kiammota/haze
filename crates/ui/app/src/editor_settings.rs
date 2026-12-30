// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Settings controls backed by the editors' live state.

use crate::app::{App, State};
use crate::mixer::{MCmd, view_opts};
use crate::piano::tools::NCmd;
use crate::activity::ActivityMode;
use crate::playlist::{Cmd, Mark, PItem, Popup};

pub const PIANO: &str = "Piano Roll";
pub const MIXER: &str = "Mixer";
pub const SAMPLES: &str = "Sample appearance";
pub const METERS: &str = "Activity indicators";
pub const JUMPS: &str = "Quantize song jumps";
pub const GHOSTS: &str = "Ghost channels";
pub const HIGHLIGHTS: &str = "Note grid highlights";
pub const CHORD: &str = "Show chord name for selection";
pub const LABELS: &str = "Key labels: All notes";
pub const RESIZE: &str = "Piano roll: Allow resizing notes from left";
pub const WAVEFORMS: &str = "Waveforms";
pub const EXTRA: &str = "Extra properties";
pub const PERFORMANCE: &str = "Performance mode";
pub const CLIP_PROGRESS: &str = "Performance clip progress";
pub const TRACK_PROGRESS: &str = "Performance track progress";
pub const PLUS_SCENE: &str = "Ctrl+click triggers +Scene";
pub const VELOCITY: &str = "Velocity picks sub-clips";
pub const PDC: &str = "Automatic plugin delay compensation";

fn piano_pref(label: &str) -> Option<(&'static str, bool)> {
    match label {
        GHOSTS => Some(("piano_ghosts", true)),
        HIGHLIGHTS => Some(("piano_highlights", true)),
        CHORD => Some(("piano_chord_name", true)),
        LABELS => Some(("piano_all_key_labels", false)),
        RESIZE => Some(("piano_allow_left_resize", true)),
        _ => None,
    }
}

/// Restore application-wide editor preferences when the application starts.
pub fn restore(piano: &mut crate::piano::PianoState) {
    let read = |label| {
        let (key, default) = piano_pref(label).expect("piano preference");
        crate::settings_file::flag(key, default)
    };
    piano.ghosts = read(GHOSTS);
    piano.highlights = read(HIGHLIGHTS);
    piano.chord_name = read(CHORD);
    piano.all_key_labels = read(LABELS);
    piano.allow_left_resize = read(RESIZE);
}

pub fn remember_piano(label: &str, on: bool) {
    if let Some((key, _)) = piano_pref(label) {
        crate::settings_file::set_flag(key, on);
    }
}

/// The shared display style, retaining the existing Playlist preference.
pub fn activity_mode() -> ActivityMode {
    if crate::settings_file::flag("playlist_activity_light", false) {
        ActivityMode::ActivityLight
    } else {
        ActivityMode::PeakMeter
    }
}

pub fn remember_meter(mode: ActivityMode) {
    crate::settings_file::set_flag(
        "playlist_activity_light",
        mode == ActivityMode::ActivityLight,
    );
}

pub fn is_check(label: &str) -> bool {
    matches!(
        label,
        GHOSTS
            | HIGHLIGHTS
            | CHORD
            | LABELS
            | RESIZE
            | WAVEFORMS
            | EXTRA
            | PERFORMANCE
            | CLIP_PROGRESS
            | TRACK_PROGRESS
            | PLUS_SCENE
            | VELOCITY
            | PDC
    ) || [
        view_opts::CABLES.label,
        view_opts::COMPACT.label,
        view_opts::LINES.label,
    ]
    .contains(&label)
}

pub fn check(s: &State, label: &str) -> Option<bool> {
    Some(match label {
        GHOSTS => s.piano.ghosts,
        HIGHLIGHTS => s.piano.highlights,
        CHORD => s.piano.chord_name,
        LABELS => s.piano.all_key_labels,
        RESIZE => s.piano.allow_left_resize,
        WAVEFORMS => s.mixer.waveforms,
        EXTRA => s.mixer.extra,
        PERFORMANCE => crate::perform_ui::on(s),
        CLIP_PROGRESS => s.playlist.perf_clip_progress,
        TRACK_PROGRESS => s.playlist.perf_track_progress,
        PLUS_SCENE => s.playlist.perf_plus_scene,
        VELOCITY => s.playlist.perf_velocity_subclips,
        PDC => !s.session.project.pdc_off,
        _ if label == view_opts::CABLES.label => crate::prefs::check(&view_opts::CABLES),
        _ if label == view_opts::COMPACT.label => crate::prefs::check(&view_opts::COMPACT),
        _ if label == view_opts::LINES.label => crate::prefs::check(&view_opts::LINES),
        _ => return None,
    })
}

pub fn toggle(app: &mut App, label: &str) -> bool {
    let cmd = match label {
        GHOSTS => Cmd::Piano(NCmd::Ghosts),
        HIGHLIGHTS => Cmd::Piano(NCmd::Highlights),
        CHORD => Cmd::Piano(NCmd::ChordName),
        LABELS => Cmd::Piano(NCmd::AllKeyLabels),
        RESIZE => Cmd::Piano(NCmd::AllowLeftResize),
        WAVEFORMS => Cmd::Mixer(MCmd::ViewWaveforms),
        EXTRA => Cmd::Mixer(MCmd::ViewExtra),
        PERFORMANCE => Cmd::PerfToggle,
        CLIP_PROGRESS => Cmd::PerfClipProgress,
        TRACK_PROGRESS => Cmd::PerfTrackProgress,
        PLUS_SCENE => Cmd::PerfPlusScene,
        VELOCITY => Cmd::PerfVelocitySubclips,
        PDC => Cmd::Mixer(MCmd::PdcAuto),
        _ if label == view_opts::CABLES.label => Cmd::Mixer(MCmd::ViewOpt(view_opts::Opt::Cables)),
        _ if label == view_opts::COMPACT.label => {
            Cmd::Mixer(MCmd::ViewOpt(view_opts::Opt::Compact))
        }
        _ if label == view_opts::LINES.label => Cmd::Mixer(MCmd::ViewOpt(view_opts::Opt::Lines)),
        _ => return false,
    };
    app.state.message = crate::playlist::run(app, cmd);
    true
}

pub fn is_combo(label: &str) -> bool {
    matches!(label, METERS | JUMPS) || label == view_opts::COLORFUL.label
}

pub fn combo_menu(app: &mut App, label: &str, x: f32, y: f32) {
    let s = &app.state;
    let items = match label {
        METERS => [
            ("Peak meter", ActivityMode::PeakMeter),
            ("Activity light", ActivityMode::ActivityLight),
        ]
        .into_iter()
        .map(|(name, mode)| {
            PItem::new(name, Cmd::ActivityMode(mode)).mark(Mark::Radio(s.activity_mode == mode))
        })
        .collect(),
        JUMPS => crate::playlist::jump_items(s),
        _ if label == view_opts::COLORFUL.label => view_opts::COLORFUL
            .choices
            .iter()
            .enumerate()
            .map(|(i, name)| {
                PItem::new(
                    *name,
                    Cmd::Mixer(MCmd::ViewOpt(view_opts::Opt::Colorful(i as u8))),
                )
                .mark(Mark::Radio(crate::prefs::index(&view_opts::COLORFUL) == i))
            })
            .collect(),
        _ => return,
    };
    app.state.playlist.popup = Some(Popup {
        x,
        y: y + 1.0,
        items,
        sub: None,
        scroll: [0; 2],
    });
    app.invalidate();
}

/// Reset application-wide editor appearance preferences.
pub fn reset_global_appearance(app: &mut App) {
    for label in [GHOSTS, HIGHLIGHTS, CHORD, LABELS] {
        let (_, default) = piano_pref(label).expect("piano preference");
        if check(&app.state, label) != Some(default) {
            toggle(app, label);
        }
    }
    crate::playlist::run(app, Cmd::ActivityMode(ActivityMode::PeakMeter));
    for pref in [view_opts::CABLES, view_opts::COMPACT, view_opts::LINES] {
        crate::prefs::set_check(&pref, pref.default);
    }
    crate::prefs::set_choice(&view_opts::COLORFUL, view_opts::COLORFUL.default);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::settings::{self, Row, SAct};

    #[test]
    fn menu_links_open_and_expand_the_requested_group() {
        let mut app = App::new(None);
        let cases = [
            (
                crate::playlist::options_menu(&app.state, 0.0, 0.0),
                "Activity indicators…",
                settings::APPEARANCE,
                METERS,
            ),
            (
                crate::rack::options_menu(&app.state, 0.0, 0.0),
                "Activity indicators…",
                settings::APPEARANCE,
                METERS,
            ),
            (
                crate::playlist::options_menu(&app.state, 0.0, 0.0),
                "Sample appearance…",
                settings::APPEARANCE,
                SAMPLES,
            ),
            (
                crate::playlist::options_menu(&app.state, 0.0, 0.0),
                "Session settings…",
                settings::SESSION,
                "Arranger / Playlist (Session)",
            ),
            (
                crate::piano::menus::options_menu(&app.state, 0.0, 0.0),
                "Piano roll appearance & settings…",
                settings::APPEARANCE,
                PIANO,
            ),
            (
                crate::mixer::options_menu(&app.state, 0.0, 0.0),
                "Mixer appearance & settings…",
                settings::APPEARANCE,
                MIXER,
            ),
        ];
        for (menu, label, tab, group) in cases {
            let link = menu
                .items
                .iter()
                .find(|item| item.label == label)
                .expect("settings link");
            assert_eq!(link.cmd, Cmd::SettingsGroup(tab, group));
            app.state.settings.folded.insert(group);
            app.state.settings.find = "previous search".into();
            crate::playlist::run(&mut app, link.cmd.clone());
            let st = &app.state.settings;
            assert!(st.open && st.tab == tab && st.find.is_empty());
            assert!(!st.folded.contains(group), "{group} should be expanded");
            assert_eq!(st.scroll, settings::scroll_to_group(&app.state, group));
        }
    }

    #[test]
    fn deep_link_opens_groups_that_are_closed_by_default() {
        let mut app = App::new(None);
        app.open_settings_group(settings::SESSION, "Advanced");
        assert!(app.state.settings.folded.contains("Advanced"));
        assert_eq!(
            app.state.settings.scroll,
            settings::scroll_to_group(&app.state, "Advanced")
        );
        app.open_settings_group(settings::SESSION, "Advanced");
        assert!(app.state.settings.folded.contains("Advanced"));
    }

    #[test]
    fn options_menus_have_at_most_one_submenu_level() {
        let app = App::new(None);
        let menus = [
            crate::playlist::options_menu(&app.state, 0.0, 0.0),
            crate::piano::menus::options_menu(&app.state, 0.0, 0.0),
            crate::mixer::options_menu(&app.state, 0.0, 0.0),
        ];
        for menu in menus {
            assert!(menu.items.iter().any(|item| !item.children.is_empty()));
            for item in &menu.items {
                assert!(
                    item.children.iter().all(|child| child.children.is_empty()),
                    "nested under {}",
                    item.label
                );
            }
        }
    }

    #[test]
    fn settings_change_live_editor_state_and_persist_preferences() {
        let mut app = App::new(None);
        for label in [
            GHOSTS,
            HIGHLIGHTS,
            CHORD,
            LABELS,
            RESIZE,
            WAVEFORMS,
            EXTRA,
            view_opts::CABLES.label,
            view_opts::COMPACT.label,
            view_opts::LINES.label,
        ] {
            let before = check(&app.state, label).unwrap();
            app.settings_act(SAct::Check(label));
            assert_eq!(check(&app.state, label), Some(!before), "{label}");
            if let Some((key, default)) = piano_pref(label) {
                assert_eq!(crate::settings_file::flag(key, default), !before);
            }
            app.settings_act(SAct::Check(label));
            assert_eq!(check(&app.state, label), Some(before), "{label}");
        }

        app.settings_act(SAct::Combo(METERS, 0.0, 0.0));
        let popup = app.state.playlist.popup.take().unwrap();
        let light = popup
            .items
            .iter()
            .find(|item| item.label == "Activity light")
            .unwrap();
        crate::playlist::run(&mut app, light.cmd.clone());
        assert_eq!(app.state.activity_mode, ActivityMode::ActivityLight);
        assert!(crate::settings_file::flag("playlist_activity_light", false));
        app.settings_act(SAct::Check(GHOSTS));
        let reopened = App::new(None);
        assert_eq!(reopened.state.activity_mode, ActivityMode::ActivityLight);
        assert_eq!(reopened.state.piano.ghosts, app.state.piano.ghosts);

        app.settings_act(SAct::Combo(
            crate::prefs::COLORFUL_WAVEFORMS.label,
            0.0,
            0.0,
        ));
        let popup = app.state.playlist.popup.take().unwrap();
        let multiband = popup
            .items
            .iter()
            .find(|item| item.label == "Multiband")
            .unwrap();
        crate::playlist::run(&mut app, multiband.cmd.clone());
        assert_eq!(
            crate::prefs::choice(&crate::prefs::COLORFUL_WAVEFORMS),
            "Multiband"
        );
        assert_eq!(
            crate::waves::current(&app.theme.colors).mode,
            theme::waves::Mode::Multiband
        );
    }

    #[test]
    fn new_settings_are_searchable() {
        let mut app = App::new(None);
        for (tab, label) in [
            (settings::APPEARANCE, METERS),
            (settings::APPEARANCE, GHOSTS),
            (settings::APPEARANCE, HIGHLIGHTS),
            (settings::APPEARANCE, CHORD),
            (settings::APPEARANCE, LABELS),
            (settings::APPEARANCE, WAVEFORMS),
            (settings::APPEARANCE, EXTRA),
            (settings::APPEARANCE, view_opts::COLORFUL.label),
            (settings::APPEARANCE, crate::prefs::COLORFUL_WAVEFORMS.label),
            (settings::GENERAL, RESIZE),
            (settings::SESSION, JUMPS),
            (settings::SESSION, PERFORMANCE),
            (settings::SESSION, PDC),
        ] {
            app.state.settings.find = label.into();
            let found = settings::matching_groups(&app.state)
                .into_iter()
                .any(|(t, group)| {
                    t == tab
                        && group.rows.iter().any(|row| match row {
                            Row::Check(key, _) | Row::Combo(_, _, key) => *key == label,
                            _ => false,
                        })
                });
            assert!(found, "{label}");
        }
    }
}
