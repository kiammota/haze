// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Samrat Dutta
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn pair(a: Row, b: Row) -> Row {
    Row::Pair(Box::new(a), Box::new(b))
}
fn g(title: &'static str, rows: Vec<Row>) -> Group {
    Group { title, note: "", fold: false, closed: false, rows }
}
fn gf(title: &'static str, closed: bool, rows: Vec<Row>) -> Group {
    Group { title, note: "", fold: true, closed, rows }
}
fn combo(v: &str, w: f32, label: &'static str) -> Row {
    Row::Combo(v.into(), w, label)
}
/// The panning law's name for event 23 (`PANNING_LAWS`; none is Circular); a value outside those shows as a number.
pub fn panning_text(law: Option<u8>) -> String {
    let v = law.unwrap_or(0);
    PANNING_LAWS.iter().find(|l| l.1 == v).map_or_else(|| v.to_string(), |l| l.0.to_string())
}
pub(super) fn txt(v: impl Into<String>) -> Row {
    Row::Text(v.into(), false)
}
fn dim(name: &'static str, r: Row) -> Row {
    Row::Dim(name, Box::new(r))
}

/// The groups of page `tab` (spec §4). FL-only groups (cloud, remote app, licence) are left out.
pub fn page(tab: usize, s: &State) -> Vec<Group> {
    use Row::*;
    let st = &s.settings;
    match tab {
        // spec: ui/midi-settings.md §1. The device rows are `crate::views::midi_page`'s; the checks, link combos, sync type and
        // channel boxes are `crate::prefs` declarations.
        MIDI => {
            use crate::views::midi_page::MRow;
            use crate::midi_cfg::{CurveOf, Offset};
            use crate::prefs::{self as p, number_text};
            vec![
                g("Output", vec![
                    Midi(MRow::Outputs),
                    Midi(MRow::OutOptions),
                    pair(Midi(MRow::Offset(Offset::MasterSync)), combo(p::choice(&p::SYNC_TYPE), 168.0, p::SYNC_TYPE.label)),
                ]),
                g("Input", vec![
                    Midi(MRow::Inputs),
                    Midi(MRow::InOptions),
                    combo(p::choice(&p::CONTROLLER_TYPE), 250.0, p::CONTROLLER_TYPE.label),
                    pair(Midi(MRow::Link(CurveOf::Velocity)), ValueR(p::OMNI_CHANNEL.label, number_text(&p::OMNI_CHANNEL))),
                    pair(Midi(MRow::Link(CurveOf::Release)), ValueR(p::MARKER_CHANNEL.label, number_text(&p::MARKER_CHANNEL))),
                    pair(Check(p::PICKUP.label, false), ValueR(p::PERFORMANCE_CHANNEL.label, number_text(&p::PERFORMANCE_CHANNEL))),
                    pair(Check(p::AUTO_ACCEPT.label, true), ValueR(p::MUTING_CHANNEL.label, number_text(&p::MUTING_CHANNEL))),
                    pair(Check(p::FOOT_PEDAL.label, true), Check(p::TOGGLE_ON_RELEASE.label, false)),
                ]),
                g("External sync", vec![pair(Midi(MRow::ExtSync), Midi(MRow::Offset(Offset::External))), Midi(MRow::Status)]),
                g("", vec![Buttons(vec![(REFRESH_MIDI, 136.0), (UPDATE_SCRIPTS, 136.0)])]),
            ]
        }
        AUDIO => {
            // Device, rate and buffer length work (spec: ui/settings.md "Audio"); a choice of "the device's own" shows
            // what that is.
            // Under an ASIO driver its own rate and buffer length are the "Driver" ones (spec: audio/devices.md).
            let rate = st.rate.unwrap_or(44100);
            let asio = st.audio.asio_driver().is_some();
            let rate_text = match st.audio.rate {
                Some(r) => r.to_string(),
                None if asio => format!("Driver ({rate})"),
                None => format!("Device ({rate})"),
            };
            // A Windows device's own period and its smallest, as the device says (spec: audio/wasapi-low-latency.md 4.3).
            let exclusive = st.audio.exclusive();
            let periods = st.periods.as_ref().filter(|_| !asio);
            let buffer = match st.audio.buffer {
                Some(crate::audio_cfg::SMALLEST) => match periods {
                    Some(p) => format!("Smallest ({})", buffer_text(p.exclusive_frames(rate).1, rate)),
                    None => "Smallest".into(),
                },
                Some(b) => buffer_text(b, rate),
                None if asio => match st.driver.as_ref().and_then(|d| d.fixed.map(|b| buffer_text(b, d.rate))) {
                    Some(b) => format!("Driver ({b})"),
                    None => "Driver".into(),
                },
                None => match periods {
                    Some(p) => format!("Device ({})", buffer_text(p.own(exclusive, rate), rate)),
                    None => "Device default".into(),
                },
            };
            let listed = st.devices.iter().cloned().chain(st.asio_drivers.iter().map(|d| format!("{d} (ASIO)")));
            vec![
                g("Input / output", [
                    vec![combo(&st.device, 360.0, OUTPUT_DEVICE)],
                    if asio { Vec::new() } else { vec![combo(&st.input, 360.0, INPUT_DEVICE)] },
                    // Windows devices play shared or exclusive (greyed under an ASIO driver, `MODE_ASIO`); so do Linux
                    // ones, through the sound server or ALSA.
                    if cfg!(windows) || cfg!(target_os = "linux") {
                        let mode = combo(if st.audio.jack() { "JACK" } else if st.audio.exclusive { "Exclusive" } else { "Shared" }, 120.0, MODE);
                        let device = st.audio.device.as_deref().unwrap_or("the default device");
                        let alone = exclusive.then(|| {
                            let line = if cfg!(windows) {
                                format!("Other programs can't play on {device} while Haze has it open.")
                            } else {
                                format!("Other programs can't play on {device} while Haze has it open through ALSA (it lets go once nothing plays).")
                            };
                            Text(line, true)
                        });
                        // JACK: its server sets the rate and buffer length; the ports connect to the system's own.
                        let jack = st.audio.jack().then(|| {
                            Text("Haze plays as a JACK client at the server's rate and buffer length (set them in the server, e.g. qjackctl); its ports connect to the system playback and capture ports. With no JACK server running it plays as in shared mode.".into(), true)
                        });
                        std::iter::once(mode).chain(alone).chain(jack).collect()
                    } else {
                        Vec::new()
                    },
                    vec![
                        combo(&rate_text, 120.0, SAMPLE_RATE),
                        combo(&buffer, 190.0, BUFFER_LENGTH),
                        Check("Auto close", false),
                    ],
                    st.instead.iter().map(|i| Text(i.clone(), true)).collect(),
                    vec![Text(st.status[0].clone(), true), Text(st.status[1].clone(), true)],
                    // Below Status, as FL has it; there are ASIO drivers on Windows only. The ASIO logo goes with them
                    // (the SDK's usage guidelines: in every dialog that switches ASIO on). With none installed, a line
                    // says to install one.
                    if cfg!(windows) {
                        let none = st.asio_drivers.is_empty().then(|| Text(NO_ASIO_DRIVER.into(), true));
                        [pair(Buttons(vec![(SHOW_ASIO_PANEL, 136.0)]), Row::AsioLogo)].into_iter().chain(none).collect()
                    } else {
                        Vec::new()
                    },
                    vec![
                        List(vec![("Output devices", 0.0)], listed.map(|d| vec![d]).collect(), 4),
                        Check2("Mix at buffer boundaries", false, "Triple buffer", false),
                        combo("Highest", 96.0, "Priority"),
                        Check("Avoid dropouts under load", true),
                        combo("Mixer", 96.0, "Playback tracking"),
                    ],
                ]
                .into_iter()
                .flatten()
                .collect()),
                g("CPU", vec![
                    Check2("Multithreaded instrument processing", true, "Auto-bypass when silent", true),
                    Check2("Multithreaded mixer processing", true, "Align tick lengths", false),
                    Check("Extra cores only when needed", true),
                ]),
                g("Mixer", vec![
                    combo("24-point sinc", 122.0, "Resampling quality"),
                    Value(crate::prefs::number_text(&crate::prefs::BROWSER_PREVIEW_TRACK), "Browser preview track"),
                    Value(crate::prefs::number_text(&crate::prefs::METRONOME_TRACK), "Metronome track"),
                    Check("Play truncated notes on transport", true),
                    Check("Reset plugins on transport", false),
                ]),
            ]
        }
        // Haze's own page (spec: ui/settings.md "Recording"): every control is a `crate::prefs` declaration that
        // the Record button's menus, the toolbar's option buttons and the mixer's Disk recording menu share.
        RECORDING => {
            use crate::prefs as p;
            // Where takes go now: the project's data folder's Recorded folder, else the user folder's.
            let folder = crate::track_rec::folder(&s.session).display().to_string();
            vec![
                g("Recording filter", vec![Check2(p::REC_NOTES.label, true, p::REC_AUTOMATION.label, true), Check(p::REC_AUDIO.label, false)]),
                g("Options", vec![
                    Check2(p::REC_ASK.label, true, p::REC_LOOP.label, false),
                    Check2(p::REC_STARTS_PLAYBACK.label, false, p::REC_BLEND.label, false),
                    Check(p::REC_DISARM_ON_STOP.label, false),
                ]),
                g("Quantize", vec![Check2(p::REC_QUANTIZE_START.label, true, p::REC_QUANTIZE_END.label, true)]),
                g("Start on input", vec![Check(p::REC_WAIT.label, false), Check2(p::REC_WAIT_FILTER.label, true, p::REC_WAIT_ARMED.label, false)]),
                g("Count-in", vec![Check(p::REC_COUNT_IN.label, false), combo(p::choice(&p::COUNT_IN_LENGTH), 80.0, p::COUNT_IN_LENGTH.label)]),
                g("Audio recording", vec![
                    Check(p::AUTO_AUDIO_CLIPS.label, true),
                    combo(p::choice(&p::EXTERNAL_INPUT), 230.0, p::EXTERNAL_INPUT.label),
                    Text("Recordings go to the project's data folder's Recorded folder, else the user folder's:".into(), true),
                    Text(folder, true),
                    Text("The input device is chosen on the Audio page.".into(), true),
                ]),
                // The mixer menu's Disk recording options (spec: audio/disk-recording.md §2).
                g("Disk recording", vec![
                    Check2(p::AUTO_UNARM.label, true, p::REC_LATENCY_COMP.label, true),
                    Check2(p::AUTO_NAME_TRACKS.label, true, p::GROUP_LOOP_TAKES.label, true),
                    combo(p::choice(&p::REC_DEPTH), 100.0, p::REC_DEPTH.label),
                ]),
            ]
        }
        GENERAL => vec![
            // Display and Language apply at once, so they leave off FL's "(requires a restart to take effect)" (spec:
            // ui/settings.md "General").
            gf("Display", false, vec![
                combo("System", 64.0, "Main GUI scaling"),
                // spec: ui/settings-choices.md "Display: PPI ruler, Force refreshes, Thick lines, High visibility
                // (2026-10-16)".
                txt("Define 1 inch / 2.54 cm or set display's PPI"),
                Text(crate::ppi::label(crate::ppi::ppi(s.display_scale), s.display_scale), true),
                Ppi,
                combo("Main", 64.0, "Pop-ups scaling"),
                combo("Main", 64.0, "Toolbars scaling"),
                combo("Off", 64.0, "Transparent windows"),
                combo(crate::anim::level().name(), 126.0, ANIMATIONS),
                Slider("Smoothing", 0.2),
                combo("Ultrasmooth", 126.0, "Animation refresh rate"),
                Check2("Force refreshes", true, "Transparent menus", true),
                Check("Thick lines", false),
                Check("High visibility", false),
                combo("Off", 146.0, "Colorful waveforms"),
            ]),
            gf("Rendering", false, vec![
                Check("GPU Acceleration", false),
                combo("Auto", 90.0, "Graphics Backend"),
            ]),
            gf("Window Management", false, vec![combo("Automatic", 110.0, "Window Management")]),
            gf("Language", false, vec![
                combo("English (US) (en)", 176.0, "Language"),
                combo("English", 176.0, "Note names"),
                combo("Sharps - #", 96.0, "Black notes"),
                Buttons(vec![("Update languages", 138.0)]),
            ]),
            gf("Input", false, vec![
                combo("Multi-button mouse", 136.0, "Optimize for"),
                Buttons(vec![(MANAGE_SHORTCUTS, 212.0)]),
                Check("Click-and-hold gestures", false),
                Check("Right button clears steps", false),
                Slider("Vertical scrolling speed", 0.5),
                Slider("Horizontal scrolling speed", 0.5),
                Check("Swap mouse buttons for drawing", false),
            ]),
            // spec: ui/settings-choices.md "Undo history: the four checks (2026-10-16)" (`crate::history`).
            gf("Undo history", false, vec![
                Value(crate::prefs::number(&crate::prefs::MAX_UNDO_LEVELS).to_string(), "Maximum undo levels"),
                Check("Undo knob tweaks", true),
                Check("Alternate undo mode", true),
                Check("Move undone recordings to the trash", true),
                Check("Show undo history in the browser when undoing changes", false),
                Check("Show recent changes at the top", false),
            ]),
            gf("Hints and warnings", false, vec![
                Buttons(vec![("Manage messages", 138.0)]),
                combo("100MB (default)", 110.0, "Project data size warning"),
            ]),
            gf("System", false, vec![Check(ASSOCIATE_CHECK, s.settings.assoc)]),
            // FL's "Updates and privacy" without Send usage data and its More information button: Haze collects
            // nothing. The checks are `prefs::AUTO_CHECK_UPDATES` and `AUTO_DOWNLOAD_UPDATES` (`crate::update`; a
            // build from source does not update itself) (spec: ui/settings.md "General").
            gf("Updates", false, vec![
                Check("Automatically check for updates", true),
                Check("Automatically download program updates", true),
            ]),
            gf("Miscellaneous", false, vec![
                Check("Name channels after their sample or plugin", true),
                Check("Name effect slots after their plugin", false),
                Check("Auto-collapse empty channels", false),
                Check("Select linked controls automatically", true),
                Check("Auto zoom in piano roll", false),
                Check("Small scrollbars in editors", false),
                Check2("Open new plugin windows floating", false, "Open detached plugins with the main window", false),
                Check("Disable computer keyboard priority by default", false),
                Check("Alternate meter scale", false),
                Check("Show startup splash screen", true),
                Check("Restore previous state after solo", false),
                Check("Hide plugin window strip by default", true),
                Check("Silent startup", false),
                Check("Monophonic painting in piano roll", false),
                Check("Create automation clips at the playback position", true),
                Check("Select first channel with notes when the pattern changes", false),
                Check("Limit the number of open plugin editors", true),
                combo(&crate::templates::name(), 160.0, DEFAULT_TEMPLATE),
                combo("Default template", 160.0, "Startup project"),
            ]),
            gf("Advanced", false, vec![
                Check("Don't limit windows to screen", false),
                Check("Fast sample preview", true),
                Check("Auto keep long audio on disk", true),
                Check2("Read sample tempo information", true, "Read sample root note", true),
                Check("Set start values automatically", true),
                Check("Use the high-performance power plan", true),
                Check("Threaded project sample loading", true),
                combo("System", 64.0, "Cursors scaling"),
                combo("Main", 64.0, "Legacy scaling"),
                combo("Show help in a web browser", 160.0, ""),
            ]),
        ],
        FILE => {
            let user = paths::user_dir().map(|d| format!("{}{}", d.display(), std::path::MAIN_SEPARATOR)).unwrap_or_default();
            vec![
                g("Backup", vec![
                    pair(combo("Occasionally (every 10 minutes)", 336.0, "Autosave"), ValueR(crate::prefs::BACKUP_MAXIMUM.label, crate::prefs::number_text(&crate::prefs::BACKUP_MAXIMUM))),
                    combo("Save to the project data folder if there is one", 336.0, "Location"),
                ]),
                g("Plugins", vec![
                    Buttons(vec![("Manage plugins", 124.0)]),
                    Text(format!("{} instruments, {} effects", s.plugdb.lists.gens.len(), s.plugdb.lists.fx.len()), true),
                ]),
                g("User data folder", vec![txt(user)]),
                g(crate::factory_folder::GROUP, vec![FactoryFolder]),
                g("Browser extra search folders", vec![SearchFolders(crate::search_folders::shown_rows(s))]),
                g("External tools", vec![
                    dim("External tools", List(vec![("File", 30.0), ("Name", 320.0)], vec![], 4)),
                    dim("External tools", txt("Script editor   C:\\Windows\\System32\\Notepad.exe")),
                ]),
                gf("Troubleshooting", true, vec![Buttons(vec![("Repair optional features", 124.0), ("Reset browser cache", 124.0)])]),
            ]
        }
        PLUGINS => {
            let d = &s.plugdb;
            let p = &d.prefs;
            let folders = db::search_dirs(p).into_iter().map(|f| (f.path.display().to_string(), f.tag(), f.on, f.kind == db::DirKind::Added)).collect();
            let mut scanning = vec![
                Check(STARTUP_CHECK, p.startup_scan),
                Check(ERRORS_CHECK, p.rescan_errors),
                Check(COMBINE_CHECK, p.combine),
                Prefer(p.prefer),
            ];
            // The native host toggle appears only with `HAZE_NATIVE_SETTINGS`, the second one only while the
            // native host is on too.
            if st.native {
                scanning.push(Check(NATIVE_HOST_CHECK, session::native::enabled()));
                if session::native::enabled() {
                    scanning.push(Check(NATIVE_FIRST_CHECK, session::native::prefer_native()));
                }
            }
            scanning.push(Buttons(vec![("Scan for new plugins", 130.0), ("Rescan all", 100.0)]));
            scanning.push(Text(d.status_line(), true));
            vec![
                g("Search folders", vec![Folders(folders), Buttons(vec![("Add folder...", 110.0)])]),
                g("Scanning", scanning),
                g("Plugins", vec![Table]),
            ]
        }
        THEME => {
            // Skins (shapes and base colours) and themes (`.flstheme` colours for either skin), spec:
            // ui/theme-presets.md "Settings".
            let skins = theme::Design::ALL.iter().map(|d| d.name().to_string()).collect();
            let themes = st.themes.iter().map(|(n, _)| n.clone()).collect();
            vec![
                g("Skins", vec![Tiles(TileList::Skins, skins, st.skin)]),
                g("Themes", vec![Tiles(TileList::Themes, themes, st.preset)]),
            ]
            .into_iter()
            .chain(st.unreadable.map(|_| g("", vec![ThemeWarn])))
            .chain([
                gf("Adjustments", false, vec![ThemeKnobs]),
                g("Options", vec![
                    Check(NOTE_COLORS_CHECK, s.fl_theme().override_clips),
                    combo(crate::prefs::choice(&crate::prefs::INTERFACE_BORDERS), 116.0, crate::prefs::INTERFACE_BORDERS.label),
                ]),
                g(
                    "",
                    vec![Buttons(vec![("Load theme...", 110.0), ("Reset", 64.0), (SAVE_PRESET, 100.0), (THEME_UNDO, 64.0), (THEME_REDO, 64.0)])],
                ),
            ])
            .collect()
        }
        PROJECT => vec![
            // The project's data folder (events 167 and 202) and two program settings (spec: ui/data-folder.md §1);
            // drawn by `crate::views::data_folder`.
            g(crate::views::data_folder::GROUP, vec![
                combo(crate::data_folder::choice_text(&s.session.project), 306.0, crate::data_folder::COMBO),
                DataFolder,
                combo(crate::prefs::choice(&crate::prefs::ASK_DATA_FOLDER), 444.0, crate::prefs::ASK_DATA_FOLDER.label),
                Check(crate::prefs::COPY_USED_SAMPLES.label, false),
            ]),
            g("Time settings", {
                // The bar as the project holds it (4/4 when the file has none), in the mode of event 35: a time
                // signature's two combos or a time division's two value boxes (spec: ui/settings-choices.md "Project").
                let (beats, steps) = s.session.project.bar();
                let sig = s.session.project.bar_is_signature();
                let mut rows = vec![
                    combo(&s.session.project.ppq.to_string(), 44.0, TIMEBASE),
                    combo(if sig { SET_AS_SIGNATURE } else { SET_AS_DIVISION }, 196.0, SET_AS),
                ];
                if sig {
                    rows.push(combo(&beats.to_string(), 44.0, NUMERATOR));
                    rows.push(combo(&denominator_text(steps), 44.0, DENOMINATOR));
                } else {
                    rows.push(Value(beats.to_string(), BEATS_PER_BAR));
                    rows.push(Value(steps.to_string(), STEPS_PER_BEAT));
                }
                rows
            }),
            // The panning law (event 23) and the check show what the engine plays. Fast declick shows the project's
            // value, greyed: its sound is not played yet (event 40; spec: flp/engine-events.md "Project").
            gf("Advanced", true, vec![
                combo(&panning_text(s.session.project.panning_law), 82.0, PANNING_LAW),
                Check(TRUNCATED_CHECK, s.session.project.play_truncated),
                Check("Fast fade for choke groups", s.session.project.fast_declick.unwrap_or(false)),
            ]),
            // The project's automatic crossfades (event 44; off when the file has none) and the program setting new
            // projects take it from (`prefs::AUTO_CROSSFADES_NEW`, which the check shows).
            gf("Arranger", false, vec![Check2(
                CROSSFADES_CHECK,
                s.session.project.auto_crossfades.unwrap_or(false),
                crate::prefs::AUTO_CROSSFADES_NEW.label,
                true,
            )]),
        ],
        // The credits are edited in place (spec: ui/settings.md "Info"; events 194 / 207 / 206 / 195 / 197,
        // flp/events/project-info.md); the genre button opens FL's genre list (spec: ui/settings-choices.md "Info").
        // "Show info on opening" is event 10; the footer and Reset working time are `crate::project_info`.
        INFO => {
            vec![g("Project credits", vec![
                Text("Title".into(), true),
                pair(Edit(InfoField::Title, 288.0), Check(SHOW_INFO_CHECK, s.session.project.show_info.unwrap_or(false))),
                Text("Author".into(), true),
                Edit(InfoField::Author, 0.0),
                Text("Genre".into(), true),
                Edit(InfoField::Genre, 288.0),
                Text("Comments".into(), true),
                Edit(InfoField::Comments, 0.0),
                Text("Web link".into(), true),
                Edit(InfoField::Url, 0.0),
                Gap(8.0),
                // FL's footer (spec: ui/settings-choices.md "Info").
                InfoFooter(crate::project_info_ui::footer(s, std::time::Instant::now())),
            ])]
        }
        DEBUG => {
            let mut lines = vec![
                format!("Haze {}", crate::version::text()),
                format!("Project: {}", s.session.path.as_ref().map_or("(new project)".into(), |p| p.display().to_string())),
                format!("Saved by: {}", s.session.project.saved_by),
                format!("PPQ {}, tempo {:.3}", s.session.project.ppq, s.tempo()),
                format!("Channels {}, patterns {}, mixer tracks {}", s.session.project.channels.len(), s.session.project.patterns.len(), s.session.project.mixer.len()),
                format!("Output device: {}", st.device),
                format!("Device rate: {:?}", st.rate),
                format!("Instruments listed: {}, effects listed: {}", s.plugdb.lists.gens.len(), s.plugdb.lists.fx.len()),
            ];
            lines.extend(s.plugdb.lists.gens.iter().map(|e| format!("  {} ({})", crate::project_plugins::display_name(&e.label), db::format_label(e.format))));
            if let Some(m) = &s.message {
                lines.push(format!("Last message: {m}"));
            }
            vec![g("", vec![List(vec![("", 0.0)], lines.into_iter().map(|l| vec![l]).collect(), 40)])]
        }
        // About also carries what FL's Account tab had (spec: ui/plugin-manager.md §2).
        // The Windows build includes the ASIO SDK, which is under the GPL version 3 only, and names ASIO, so it carries
        // the ASIO logo and Steinberg's notice (THIRD-PARTY-NOTICES.txt §9).
        _ => vec![
            g("", [
                vec![
                    Gap(20.0),
                    Big(format!("Haze {}", crate::version::staged())),
                    txt("A digital audio workstation written in Rust."),
                    txt("Copyright (C) 2026 ItsAlphaNeon and the Haze contributors."),
                    Buttons(vec![(WEBSITE, 80.0), (WIKI, 64.0), (SOURCE_CODE, 100.0)]),
                    Gap(10.0),
                ],
                update_lines(),
                vec![Gap(6.0)],
                if cfg!(windows) {
                    vec![txt("Licence: GNU General Public License, version 3 (the ASIO SDK it includes is version 3 only).")]
                } else {
                    vec![txt("Licence: GNU General Public License, version 3 or later.")]
                },
                vec![txt("Fonts: Cuprum (SIL Open Font License). Icons: Tabler Icons (MIT).")],
                if cfg!(windows) {
                    vec![txt("ASIO® output: the ASIO SDK by Steinberg Media Technologies GmbH (GPL version 3)."), Row::AsioLogo]
                } else {
                    Vec::new()
                },
            ]
            .into_iter()
            .flatten()
            .collect()),
            g("Licence", vec![
                Big("Haze needs no account.".into()),
                txt("It is free software: you can redistribute it and/or modify it under the terms"),
                txt("of the GNU General Public License, version 3 or (at your option) any later version."),
                txt("It comes with ABSOLUTELY NO WARRANTY. Licence: https://www.gnu.org/licenses/"),
                txt("No registration and no usage data. Release builds ask GitHub for updates"),
                txt("(Settings > General > Updates); a build from source never goes online."),
            ]),
        ],
    }
}
