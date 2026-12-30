// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn pair(a: Row, b: Row) -> Row {
    Row::Pair(Box::new(a), Box::new(b))
}
fn g(title: &'static str, rows: Vec<Row>) -> Group {
    Group {
        title,
        note: "",
        scope: Scope::Global,
        fold: false,
        closed: false,
        rows,
    }
}
fn gf(title: &'static str, closed: bool, rows: Vec<Row>) -> Group {
    Group {
        title,
        note: "",
        scope: Scope::Global,
        fold: true,
        closed,
        rows,
    }
}
fn gp(title: &'static str, fold: bool, closed: bool, rows: Vec<Row>) -> Group {
    Group {
        title,
        note: "",
        scope: Scope::Project,
        fold,
        closed,
        rows,
    }
}
fn combo(v: &str, w: f32, label: &'static str) -> Row {
    Row::Combo(v.into(), w, label)
}
/// The panning law's name for event 23 (`PANNING_LAWS`; none is Circular); a value outside those shows as a number.
pub fn panning_text(law: Option<u8>) -> String {
    let v = law.unwrap_or(0);
    PANNING_LAWS
        .iter()
        .find(|l| l.1 == v)
        .map_or_else(|| v.to_string(), |l| l.0.to_string())
}
pub(super) fn txt(v: impl Into<String>) -> Row {
    Row::Text(v.into(), false)
}
fn dim(name: &'static str, r: Row) -> Row {
    Row::Dim(name, Box::new(r))
}

/// Returns groups for category `tab` across the main categories + `ABOUT`.
pub fn page(tab: usize, s: &State) -> Vec<Group> {
    use Row::*;
    let st = &s.settings;
    match tab {
        GENERAL => vec![
            #[cfg(windows)]
            gf("System", false, vec![Check(ASSOCIATE_CHECK, s.settings.assoc)]),
            gf("Language", false, vec![
                combo("English (US) (en)", 176.0, "Language"),
                combo("English", 176.0, "Note names"),
                combo("Sharps - #", 96.0, "Black notes"),
                Buttons(vec![("Update languages", 138.0)]),
            ]),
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
                Check(crate::prefs::SOLO_KEEPS_ROUTING.label, true),
                Check("Hide plugin window strip by default", true),
                Check("Silent startup", false),
                Check("Monophonic painting in piano roll", false),
                Check("Create automation clips at the playback position", true),
                Check("Select first channel with notes when the pattern changes", false),
                Check("Limit the number of open plugin editors", true),
                combo(&crate::templates::name(), 160.0, DEFAULT_TEMPLATE),
                combo("Default template", 160.0, "Startup project"),
            ]),
            gf("Editors", false, vec![
                Check(crate::editor_settings::RESIZE, s.piano.allow_left_resize),
                Check(crate::prefs::AUTO_CROSSFADES_NEW.label, true),
            ]),
        ],
        SESSION => vec![
            gp("Project & Info", false, false, {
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
                rows.extend([
                    combo(&panning_text(s.session.project.panning_law), 82.0, PANNING_LAW),
                    Gap(8.0),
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
                    InfoFooter(crate::project_info_ui::footer(s, std::time::Instant::now())),
                ]);
                rows
            }),
            gp("Advanced", true, true, vec![
                Check(TRUNCATED_CHECK, s.session.project.play_truncated),
                Check("Fast fade for choke groups", s.session.project.fast_declick.unwrap_or(false)),
            ]),
            gp("Arranger / Playlist (Session)", true, false, vec![
                Check(CROSSFADES_CHECK, s.session.project.auto_crossfades.unwrap_or(false)),
                Check(crate::editor_settings::PERFORMANCE, crate::perform_ui::on(s)),
                combo(crate::playlist::jump_quantize_label(s.playlist.jump_quantize), 150.0, crate::editor_settings::JUMPS),
                Check(crate::editor_settings::CLIP_PROGRESS, s.playlist.perf_clip_progress),
                Check(crate::editor_settings::TRACK_PROGRESS, s.playlist.perf_track_progress),
                Check(crate::editor_settings::PLUS_SCENE, s.playlist.perf_plus_scene),
                Check(crate::editor_settings::VELOCITY, s.playlist.perf_velocity_subclips),
            ]),
            gp("Mixer (Session)", true, false, vec![Check(crate::editor_settings::PDC, !s.session.project.pdc_off)]),
        ],
        AUDIO => {
            use crate::prefs as p;
            let rate = st.rate.unwrap_or(44100);
            let asio = st.audio.asio_driver().is_some();
            let rate_text = match st.audio.rate {
                Some(r) => r.to_string(),
                None if asio => format!("Driver ({rate})"),
                None => format!("Device ({rate})"),
            };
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
            let rec_folder = crate::track_rec::folder(&s.session).display().to_string();
            vec![
                gf("Input / output", false, [
                    vec![combo(&st.device, 360.0, OUTPUT_DEVICE)],
                    if asio { Vec::new() } else { vec![combo(&st.input, 360.0, INPUT_DEVICE)] },
                    if cfg!(windows) || cfg!(target_os = "linux") {
                        let mode = combo(
                            if st.audio.jack() { "JACK" } else if st.audio.exclusive { "Exclusive" } else { "Shared" },
                            120.0,
                            MODE,
                        );
                        let device = st.audio.device.as_deref().unwrap_or("the default device");
                        let alone = exclusive.then(|| {
                            let line = if cfg!(windows) {
                                format!("Other programs can't play on {device} while Haze has it open.")
                            } else {
                                format!("Other programs can't play on {device} while Haze has it open through ALSA (it lets go once nothing plays).")
                            };
                            Text(line, true)
                        });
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
                gf("Mixer", false, vec![
                    combo("24-point sinc", 122.0, "Resampling quality"),
                    Value(crate::prefs::number_text(&crate::prefs::BROWSER_PREVIEW_TRACK), "Browser preview track"),
                    Value(crate::prefs::number_text(&crate::prefs::METRONOME_TRACK), "Metronome track"),
                    Check("Play truncated notes on transport", true),
                    Check("Reset plugins on transport", false),
                ]),
                gf("Recording filter", false, vec![
                    Check2(p::REC_NOTES.label, true, p::REC_AUTOMATION.label, true),
                    Check(p::REC_AUDIO.label, false),
                ]),
                gf("Recording options", false, vec![
                    Check2(p::REC_ASK.label, true, p::REC_LOOP.label, false),
                    Check2(p::REC_STARTS_PLAYBACK.label, false, p::REC_BLEND.label, false),
                    Check(p::REC_DISARM_ON_STOP.label, false),
                    Check2(p::REC_QUANTIZE_START.label, true, p::REC_QUANTIZE_END.label, true),
                    Check(p::REC_WAIT.label, false),
                    Check2(p::REC_WAIT_FILTER.label, true, p::REC_WAIT_ARMED.label, false),
                    Check(p::REC_COUNT_IN.label, false),
                    combo(p::choice(&p::COUNT_IN_LENGTH), 80.0, p::COUNT_IN_LENGTH.label),
                ]),
                gf("Audio & disk recording", false, vec![
                    Check(p::AUTO_AUDIO_CLIPS.label, true),
                    combo(p::choice(&p::EXTERNAL_INPUT), 230.0, p::EXTERNAL_INPUT.label),
                    Check2(p::AUTO_UNARM.label, true, p::REC_LATENCY_COMP.label, true),
                    Check2(p::AUTO_NAME_TRACKS.label, true, p::GROUP_LOOP_TAKES.label, true),
                    combo(p::choice(&p::REC_DEPTH), 100.0, p::REC_DEPTH.label),
                    Text("Recordings go to the project's data folder's Recorded folder, else the user folder's:".into(), true),
                    Text(rec_folder, true),
                ]),
            ]
        }
        MIDI => {
            use crate::midi_cfg::{CurveOf, Offset};
            use crate::prefs::{self as p, number_text};
            use crate::views::midi_page::MRow;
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
            if st.native {
                scanning.push(Check(NATIVE_HOST_CHECK, session::native::enabled()));
                if session::native::enabled() {
                    scanning.push(Check(NATIVE_FIRST_CHECK, session::native::prefer_native()));
                }
            }
            let scan_buttons = if d.progress.is_some() {
                Buttons(vec![("Scan for new plugins", 142.0), ("Rescan all", 96.0), ("Cancel scan", 104.0)])
            } else {
                Buttons(vec![("Scan for new plugins", 142.0), ("Rescan all", 96.0)])
            };
            scanning.push(scan_buttons);
            if d.progress.is_some() {
                scanning.push(ScanProgress);
            } else {
                scanning.push(Text(d.status_line(), true));
            }
            vec![
                g("Search folders", vec![
                    Folders(folders),
                    Buttons(vec![("Add folder...", 116.0), ("Install plugin...", 128.0)]),
                    Text("Drag & drop .vst3, .clap, .vst, .zip, .tar, .tar.gz or .tar.zst packages into Haze to install.".into(), true),
                ]),
                g("Scanning", scanning),
                g("Plugins", vec![Table]),
            ]
        }
        APPEARANCE => {
            let themes = st.themes.iter().map(|(n, _)| n.clone()).collect();
            vec![
                gf("Theme & Look", false, vec![Tiles(TileList::Themes, themes, st.preset)]),
            ]
            .into_iter()
            .chain(st.unreadable.map(|_| g("", vec![ThemeWarn])))
            .chain([
                gf("Adjustments", false, vec![ThemeKnobs]),
                gf("Display & scaling", false, vec![
                    pair(combo("System", 64.0, "Main GUI scaling"), combo("Main", 64.0, "Pop-ups scaling")),
                    pair(combo("Main", 64.0, "Toolbars scaling"), combo("Off", 64.0, "Transparent windows")),
                    pair(combo(crate::anim::level().name(), 126.0, ANIMATIONS), combo("Ultrasmooth", 126.0, "Animation refresh rate")),
                    Slider("Smoothing", 0.2),
                    pair(Check("Transparent menus", true), Check("Thick lines", false)),
                    pair(Check("High visibility", false), Check(NOTE_COLORS_CHECK, s.fl_theme().override_clips)),
                    combo(crate::prefs::choice(&crate::prefs::INTERFACE_BORDERS), 116.0, crate::prefs::INTERFACE_BORDERS.label),
                    txt("Define 1 inch / 2.54 cm or set display's PPI"),
                    Text(crate::ppi::label(crate::ppi::ppi(s.display_scale), s.display_scale), true),
                    Ppi,
                ]),
                gf(crate::editor_settings::SAMPLES, false, sample_appearance_rows()),
                gf(crate::editor_settings::METERS, false, vec![
                    combo(match s.activity_mode {
                        crate::activity::ActivityMode::PeakMeter => "Peak meter",
                        crate::activity::ActivityMode::ActivityLight => "Activity light",
                    }, 150.0, crate::editor_settings::METERS),
                    txt("Controls the activity display in both the Channel Rack and Playlist."),
                    Check(crate::prefs::ACTIVITY_THRESHOLD.label, crate::prefs::check(&crate::prefs::ACTIVITY_THRESHOLD)),
                    Value(crate::prefs::number_text(&crate::prefs::ACTIVATION_WINDOW), crate::prefs::ACTIVATION_WINDOW.label),
                    txt("Peak threshold in dBFS, from -60 to 0. Use the mouse wheel to adjust."),
                ]),
                gf(crate::editor_settings::PIANO, false, vec![
                    Check(crate::editor_settings::GHOSTS, s.piano.ghosts),
                    Check(crate::editor_settings::HIGHLIGHTS, s.piano.highlights),
                    Check(crate::editor_settings::CHORD, s.piano.chord_name),
                    Check(crate::editor_settings::LABELS, s.piano.all_key_labels),
                ]),
                gf(crate::editor_settings::MIXER, false, vec![
                    Check(crate::editor_settings::WAVEFORMS, s.mixer.waveforms),
                    Check(crate::mixer::view_opts::CABLES.label, crate::mixer::view_opts::cables()),
                    Check(crate::mixer::view_opts::COMPACT.label, crate::prefs::check(&crate::mixer::view_opts::COMPACT)),
                    combo(crate::prefs::choice(&crate::mixer::view_opts::COLORFUL), 136.0, crate::mixer::view_opts::COLORFUL.label),
                    Check(crate::mixer::view_opts::LINES.label, crate::mixer::view_opts::lines()),
                    Check(crate::editor_settings::EXTRA, s.mixer.extra),
                ]),
                gf("Smooth & animation tuning (debug)", false, vec![
                    Row::MotionTuning,
                    Buttons(vec![
                        ("Import TOML...", 116.0),
                        ("Export TOML...", 116.0),
                        ("Reset smooth defaults", 156.0),
                    ]),
                ]),
                g(
                    "",
                    vec![Buttons(vec![("Load theme...", 110.0), ("Reset", 64.0), (SAVE_PRESET, 100.0), (THEME_UNDO, 64.0), (THEME_REDO, 64.0)])],
                ),
            ])
            .collect()
        }
        FILES => {
            let user = paths::user_dir().map(|d| format!("{}{}", d.display(), std::path::MAIN_SEPARATOR)).unwrap_or_default();
            vec![
                gp(crate::views::data_folder::GROUP, false, false, vec![
                    combo(crate::data_folder::choice_text(&s.session.project), 306.0, crate::data_folder::COMBO),
                    DataFolder,
                    combo(crate::prefs::choice(&crate::prefs::ASK_DATA_FOLDER), 444.0, crate::prefs::ASK_DATA_FOLDER.label),
                    Check(crate::prefs::COPY_USED_SAMPLES.label, false),
                ]),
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
        PERFORMANCE => {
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
            lines.extend(s.plugdb.lists.gens.iter().map(|e| format!("  {} ({})", e.label, db::format_label(e.format))));
            if let Some(m) = &s.message {
                lines.push(format!("Last message: {m}"));
            }
            vec![
                gf("CPU & multithreading", false, vec![
                    Check2("Multithreaded instrument processing", true, "Auto-bypass when silent", true),
                    Check2("Multithreaded mixer processing", true, "Align tick lengths", false),
                    Check("Extra cores only when needed", true),
                    Check("Use the high-performance power plan", true),
                ]),
                gf("Rendering & graphics", false, vec![
                    Check("GPU Acceleration", false),
                    combo("Auto", 90.0, "Graphics Backend"),
                    Check("Force refreshes", true),
                    combo("Automatic", 110.0, "Window Management"),
                    Check("Don't limit windows to screen", false),
                ]),
                gf("Samples & streaming", false, vec![
                    Check("Fast sample preview", true),
                    Check("Auto keep long audio on disk", true),
                    Check("Threaded project sample loading", true),
                    Check2("Read sample tempo information", true, "Read sample root note", true),
                    Check("Set start values automatically", true),
                    combo("System", 64.0, "Cursors scaling"),
                    combo("Main", 64.0, "Legacy scaling"),
                    combo("Show help in a web browser", 160.0, ""),
                ]),
                gf("Diagnostics & debug log", false, vec![
                    Buttons(vec![("Save diagnostics report", 164.0), ("Plugin performance monitor", 180.0)]),
                    List(vec![("System diagnostics", 0.0)], lines.into_iter().map(|l| vec![l]).collect(), 12),
                ]),
            ]
        }
        SHORTCUTS => {
            let mut input_rows = vec![
                Buttons(vec![(MANAGE_SHORTCUTS, 190.0), ("Reset shortcuts to defaults", 190.0)]),
                Buttons(vec![("Import shortcuts...", 190.0), ("Export shortcuts...", 190.0)]),
                combo("Multi-button mouse", 136.0, "Optimize for"),
                Check("Click-and-hold gestures", false),
                Check("Right button clears steps", false),
                Slider("Vertical scrolling speed", 0.5),
                Slider("Horizontal scrolling speed", 0.5),
                Check("Swap mouse buttons for drawing", false),
            ];
            input_rows.extend((4..crate::shortcuts::ROWS.len()).map(Row::ShortcutItem));
            let mut groups = vec![g("Input", input_rows)];
            use crate::shortcuts::bindings::{COMMANDS, Scope};
            for scope in [Scope::Global, Scope::Playlist, Scope::Piano, Scope::Mixer, Scope::Rack, Scope::Events, Scope::Browser, Scope::Settings] {
                let mut rows = Vec::new();
                for (index, _) in COMMANDS.iter().enumerate().filter(|(_, c)| c.scope == scope) {
                    for slot in st.bindings.slots(index) {
                        let chord = st.bindings.chord(slot).map_or_else(String::new, |c| c.display());
                        rows.push(Binding(slot, chord));
                        if st.bindings.pending.as_ref().is_some_and(|(s, _, _)| *s == slot) {
                            rows.push(BindingConflict);
                        }
                    }
                }
                groups.push(g(scope.name(), rows));
            }
            groups
        }
        _ => vec![
            g("", [
                vec![
                    Gap(16.0),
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
                vec![txt("Fonts: Barlow & Cuprum (SIL Open Font License). Icons: Tabler Icons (MIT).")],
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

/// Only show the controls used by the selected waveform colour mode.
fn sample_appearance_rows() -> Vec<Row> {
    let mode =
        theme::waves::Mode::from_index(crate::prefs::index(&crate::prefs::COLORFUL_WAVEFORMS));
    let mut rows = vec![combo(
        crate::prefs::choice(&crate::prefs::COLORFUL_WAVEFORMS),
        136.0,
        crate::prefs::COLORFUL_WAVEFORMS.label,
    )];
    match mode {
        theme::waves::Mode::Off => {}
        theme::waves::Mode::ColorMap => {
            rows.push(txt("Each part uses its average frequency to pick a colour. Bass sounds low, treble sounds high. Hz measures frequency."));
            rows.push(txt(
                "Drag a marker to change its frequency. Click a colour below to edit it.",
            ));
            rows.push(Row::WaveGradient);
        }
        theme::waves::Mode::Multiband => {
            rows.push(txt("Colours blend according to the energy in the bass, mid and treble frequency bands."));
            rows.push(Row::WaveBands);
        }
    }
    rows
}

fn row_fuzzy_score(row: &Row, pq: &crate::fuzzy::PreparedQuery, ctx: &str) -> Option<i32> {
    let score = |text: &str| crate::fuzzy::match_query(pq, text, ctx).map(|m| m.score);
    match row {
        Row::Check(l, _)
        | Row::Off(l, _)
        | Row::Slider(l, _)
        | Row::Value(_, l)
        | Row::ValueR(l, _) => score(l),
        Row::Check2(a, _, b, _) => [a, b].into_iter().filter_map(|s| score(s)).max(),
        Row::Combo(v, _, l) => [l, v.as_str()].into_iter().filter_map(score).max(),
        Row::Buttons(bs) => bs.iter().filter_map(|&(l, _)| score(l)).max(),
        Row::Text(t, _) | Row::Big(t) => score(t),
        Row::Pair(a, b) => [row_fuzzy_score(a, pq, ctx), row_fuzzy_score(b, pq, ctx)]
            .into_iter()
            .flatten()
            .max(),
        Row::Dim(name, r) => [score(name), row_fuzzy_score(r, pq, ctx)]
            .into_iter()
            .flatten()
            .max(),
        Row::ShortcutItem(i) => crate::shortcuts::ROWS
            .get(*i)
            .and_then(|c| score(&format!("{} {}", c.label, crate::prefs::choice(c)))),
        Row::ShortcutRef(act, key) => score(&format!("{act} {key}")),
        Row::Binding(slot, chord) => {
            let c = &crate::shortcuts::bindings::COMMANDS[slot.command];
            score(&format!(
                "{} {} {} {}",
                c.label,
                c.scope.name(),
                chord,
                c.defaults.join(" ")
            ))
        }
        Row::BindingConflict => None,
        Row::Edit(f, _) => score(f.hint()),
        Row::Folders(..) => score("Plugin search folders VST2 VST3 CLAP"),
        Row::SearchFolders(_) => score("Browser extra search folders"),
        Row::Prefer(_) => score("Combine formats prefer VST2 VST3 CLAP"),
        Row::ScanProgress => score("Scan progress scanning plugins"),
        Row::Table => score(
            "Plugin manager list search table vendor format quarantine duplicate architecture",
        ),
        Row::DataFolder => score("Project data folder"),
        Row::FactoryFolder => score("Factory content folder"),
        Row::Ppi => score("PPI display scale inches pixels"),
        Row::ThemeKnobs => score("Theme hue saturation brightness contrast accent highlight"),
        Row::WaveGradient => {
            score("Sample appearance color map waveform gradient colors frequency")
        }
        Row::WaveBands => score("Sample appearance multiband waveform bass mid treble frequency"),
        Row::ThemeWarn => score("Theme readability contrast text"),
        Row::Tiles(_, names, _) => [
            score("Themes preset"),
            names.iter().filter_map(|n| score(n)).max(),
        ]
        .into_iter()
        .flatten()
        .max(),
        Row::Midi(_) => score("MIDI input output port controller sync"),
        Row::AsioLogo => score("ASIO Steinberg"),
        Row::InfoFooter(_) => score("Working time created"),
        Row::List(cols, rows, _) => cols
            .iter()
            .filter_map(|&(c, _)| score(c))
            .chain(rows.iter().flat_map(|r| r.iter().filter_map(|c| score(c))))
            .max(),
        Row::MotionTuning => crate::motion::TUNING_PARAMS
            .iter()
            .filter_map(|p| score(p.label).max(score(p.key)))
            .chain(score(
                "smooth animation tuning debug toml motion fade slide spring hover import export",
            ))
            .max(),
        Row::Gap(_) => None,
    }
}

/// Active groups to paint in the right pane: all groups for the active tab, or fuzzy-ranked across all primary categories
/// when the Settings search field has text. Returns `(category_idx, Group)`.
pub fn matching_groups(s: &State) -> Vec<(usize, Group)> {
    let pq = crate::fuzzy::PreparedQuery::new(&s.settings.find);
    if pq.is_empty() {
        return page(s.settings.tab, s)
            .into_iter()
            .map(|gr| (s.settings.tab, gr))
            .collect();
    }
    let mut ranked: Vec<(i32, usize, usize, (usize, Group))> = Vec::new();
    for (tab, &(title, description, _)) in TABS.iter().enumerate() {
        let cat_ctx = format!("{title} {description}");
        let cat_score = crate::fuzzy::match_query(&pq, title, description).map(|m| m.score);
        for (gi, mut gr) in page(tab, s).into_iter().enumerate() {
            let group_ctx = format!("{cat_ctx} {}", gr.title);
            let title_score = if gr.title.is_empty() {
                None
            } else {
                crate::fuzzy::match_query(&pq, gr.title, &cat_ctx).map(|m| m.score + 40)
            };
            let group_match_score = [cat_score, title_score].into_iter().flatten().max();
            if let Some(gs) = group_match_score {
                if !gr.title.is_empty() && gr.note.is_empty() {
                    gr.note = title;
                }
                let best_row = gr
                    .rows
                    .iter()
                    .filter_map(|r| row_fuzzy_score(r, &pq, &group_ctx))
                    .max()
                    .unwrap_or(0);
                ranked.push((gs.max(best_row), tab, gi, (tab, gr)));
            } else {
                let mut best_row: Option<i32> = None;
                gr.rows.retain(|r| {
                    if let Some(sc) = row_fuzzy_score(r, &pq, &group_ctx) {
                        best_row = Some(best_row.map_or(sc, |b| b.max(sc)));
                        true
                    } else {
                        false
                    }
                });
                if let Some(best) = best_row
                    && !gr.rows.is_empty()
                {
                    if !gr.title.is_empty() && gr.note.is_empty() {
                        gr.note = title;
                    }
                    ranked.push((best, tab, gi, (tab, gr)));
                }
            }
        }
    }
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    ranked.into_iter().map(|(_, _, _, item)| item).collect()
}
