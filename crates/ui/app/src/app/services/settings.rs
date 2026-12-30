// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Load a theme: a `.flstheme` (spec ui/flstheme.md) or a Haze `theme.txt`. A `.flstheme` is also
    /// remembered as `current.flstheme` in the user folder so the next start uses it.
    pub fn load_theme_file(&mut self, path: &std::path::Path) {
        self.load_theme_file_ex(path, true)
    }

    /// `load_theme_file`; `remember` = keep it for the next start. A `.flstheme` colours the skin in use; a `theme.txt`
    /// sets Citrus's tokens, so it switches to Citrus.
    pub fn load_theme_file_ex(&mut self, path: &std::path::Path, remember: bool) {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let fl = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("flstheme"));
        let loaded = if fl {
            std::fs::read(path)
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .map_err(|e| e.to_string())
                .map(|text| {
                    // A picture named relative to the theme file stays found once the theme is kept elsewhere
                    // (`wallpaper::absolute_names`).
                    let dir = std::path::absolute(path)
                        .ok()
                        .and_then(|p| p.parent().map(std::path::Path::to_path_buf));
                    let text = match dir {
                        Some(d) => crate::wallpaper::absolute_names(&text, &d),
                        None => text,
                    };
                    let t = citrus_theme(&name, Some(&text));
                    (t, Some(text))
                })
        } else {
            theme_from_file(path).map(|t| (t, None))
        };
        match loaded {
            Ok((t, text)) => {
                self.theme_mark(crate::theme_library::Step::Other);
                self.theme = t;
                self.state.theme_base = text.clone();
                self.state.fl_text = text;
                theme::set_current(&self.theme.colors);
                crate::wallpaper::forget();
                // Kept as the text taken in: its picture names made absolute.
                if remember
                    && fl
                    && let (Some(d), Some(text)) = (paths::user_dir(), &self.state.fl_text)
                {
                    let _ = std::fs::create_dir_all(&d);
                    let keep = d.join("current.flstheme");
                    if keep.as_path() != path {
                        let _ = std::fs::write(keep, text);
                    }
                }
                self.sync_preset();
                self.state.message = Some(format!("Theme: {name}"));
            }
            Err(e) => self.state.message = Some(format!("Could not load theme {name}: {e}")),
        }
        self.invalidate();
    }

    /// Theme ▸ Options: flips "Audio and automation clips use note colors" (`OverrideClips`) in the applied theme, the
    /// stock Dark theme's text when no `.flstheme` is applied, and keeps it as `current.flstheme` for the next start
    /// (spec: ui/settings-choices.md "Light mode and clip note colours").
    pub fn toggle_theme_option(&mut self, label: &str) {
        self.theme_mark(crate::theme_library::Step::Other);
        let on = !self.state.fl_theme().override_clips;
        let text = self
            .state
            .fl_text
            .as_deref()
            .unwrap_or(theme::fl::DARK_TEXT);
        let text = theme::fl::set_key(text, "OverrideClips", if on { "1" } else { "0" });
        let palette = theme::design::palette(Some(&theme::FlTheme::parse(&text)));
        self.theme = theme::Theme::new(&self.theme.name.clone(), palette, self.theme.adjust);
        theme::set_current(&self.theme.colors);
        if let Some(d) = theme_dir() {
            let _ = std::fs::create_dir_all(&d);
            let _ = std::fs::write(d.join("current.flstheme"), &text);
        }
        self.state.fl_text = Some(text);
        self.sync_preset();
        self.state.message = Some(format!("{label}: {}", if on { "on" } else { "off" }));
        self.invalidate();
    }

    /// The Themes tile shown as chosen (spec: ui/theme-presets.md "Settings"): Default when no theme file colours the
    /// skin (or the stock Dark theme does, whatever its options), else the tile whose theme has the applied colours; none
    /// when the theme came from elsewhere (Load theme..., a drop, a `theme.txt`). While the window is open the tiles'
    /// previews are redrawn for the skin and theme in use.
    pub fn sync_preset(&mut self) {
        let applied = self.state.fl_text.as_deref().map(theme::FlTheme::parse);
        // The tile the theme was chosen from stays framed while Adjustments change it (`State::theme_base`).
        let chosen = self.state.theme_base.as_deref().map(theme::FlTheme::parse);
        let st = &mut self.state.settings;
        let themes: Vec<_> = st
            .themes
            .iter()
            .map(|(_, t)| theme::FlTheme::parse(t))
            .collect();
        let own = st
            .themes
            .iter()
            .position(|(name, _)| name == "Citrus")
            .unwrap_or(0);
        st.preset = match (&chosen, &applied) {
            (None, None)
                if self.theme.colors == theme::design::palette(Some(&theme::FlTheme::dark())) =>
            {
                own
            }
            (None, None) => usize::MAX,
            (None, Some(_)) => own,
            (Some(th), _) => themes
                .iter()
                .position(|t| t.same_colours(th))
                .or(th.is_stock().then_some(own))
                .unwrap_or(usize::MAX),
        };
        if st.open {
            st.theme_previews = themes
                .iter()
                .map(|th| theme::design::palette(Some(th)))
                .collect();
        }
        self.check_readable();
    }

    /// Open the settings window on `tab` (spec: ui/settings.md §1); reads the output devices and theme files.
    pub fn open_settings(&mut self, tab: usize) {
        self.state.keyboard_follows_pointer = false;
        crate::focus::blur_inline_text_inputs_except(self, None);
        let st = &mut self.state.settings;
        if st.tab != tab {
            st.scroll = 0.0;
        }
        st.open = true;
        st.picker = None;
        st.finding = true;
        crate::line_edit::select_all(&st.find, &mut st.find_cursor, &mut st.find_anchor);
        st.feedback = None;
        st.tab = tab;
        self.state.plugdb.finding = false;
        self.audio_page();
        if tab == views::settings::MIDI {
            self.midi_page_opened();
        }
        // General â–¸ System's association check shows what Windows says now (`crate::file_assoc`).
        #[cfg(windows)]
        self.assoc_read();
        // The Lemon and Citrus themes, the built-in themes, then the user's own (`crate::theme_library`).
        self.state.settings.name_edit = None;
        self.theme_list();
        self.sync_preset();
        self.invalidate();
    }

    /// Open Settings directly scrolled to `group` on `tab`.
    pub fn open_settings_group(&mut self, tab: usize, group: &str) {
        self.open_settings(tab);
        let st = &mut self.state.settings;
        st.finding = false;
        st.find.clear();
        st.find_cursor = 0;
        st.find_anchor = None;
        if let Some(gr) = views::settings::page(tab, &self.state)
            .into_iter()
            .find(|gr| gr.title == group && gr.fold)
        {
            if gr.closed {
                self.state.settings.folded.insert(gr.title);
            } else {
                self.state.settings.folded.remove(gr.title);
            }
        }
        self.state.settings.scroll = views::settings::scroll_to_group(&self.state, group);
        self.invalidate();
    }

    /// Open Settings directly scrolled to the Project & Info group (F11 / `Project > Project info`).
    pub fn open_project_info(&mut self) {
        self.open_settings_group(views::settings::SESSION, "Project & Info");
    }

    /// Fills the Audio page: the output devices, the audio settings and the status (spec: ui/settings.md "Audio").
    pub(in crate::app) fn audio_page(&mut self) {
        let cfg = crate::audio_cfg::AudioCfg::current();
        let (devices, default) = crate::audio_cfg::devices(&cfg);
        let drivers = crate::device::asio_drivers();
        let st = &mut self.state.settings;
        let listed = if cfg.asio_driver().is_some() {
            &drivers
        } else {
            &devices
        };
        st.device = match &cfg.device {
            Some(d) if listed.contains(d) => d.clone(),
            Some(d) => format!("{d} (not found: default device)"),
            None => format!(
                "Default ({})",
                default.as_deref().unwrap_or("no output device")
            ),
        };
        st.devices = devices;
        st.asio_drivers = drivers;
        let (inputs, default_input) = if cfg.asio_driver().is_some() {
            (Vec::new(), None)
        } else {
            crate::audio_cfg::input_devices(&cfg)
        };
        st.input = match &cfg.input {
            Some(d) if inputs.contains(d) => d.clone(),
            Some(d) => format!("{d} (not found: default device)"),
            None => format!(
                "Default ({})",
                default_input.as_deref().unwrap_or("no input device")
            ),
        };
        st.inputs = inputs;
        // What the Windows device offers for short buffers (spec: audio/wasapi-low-latency.md 4.3).
        st.periods = if cfg.asio_driver().is_some() {
            None
        } else {
            crate::device::periods(cfg.device.as_deref())
        };
        st.audio = cfg;
        st.rate = Transport::device_rate();
        self.audio_status();
    }

    /// The Audio page's status lines from the stream that is open; returns whether they changed.
    pub(in crate::app) fn audio_status(&mut self) -> bool {
        use crate::device::{ASIO, WASAPI_EXCLUSIVE};
        let tp = &self.state.session.transport;
        let opened = tp.opened();
        let asio_open = opened.as_ref().is_some_and(|o| o.host == ASIO);
        let instead = opened.as_ref().and_then(|o| o.instead.clone());
        let chosen = self.state.settings.audio.asio_driver().map(str::to_string);
        let driver = chosen
            .and_then(|name| crate::device::last().filter(|i| i.host == ASIO && i.name == name));
        let first = match opened {
            // An ASIO driver's blocks are its buffer (spec: audio/devices.md, "Status lines"), as are those of a device in
            // exclusive mode (audio/wasapi-low-latency.md 4.6).
            Some(o) if o.host == ASIO || o.host == WASAPI_EXCLUSIVE => {
                let blocks = o.fixed.map_or(String::new(), |b| {
                    format!(", blocks of {}", views::settings::buffer_text(b, o.rate))
                });
                format!(
                    "Status: {} open at {} Hz{blocks} ({})",
                    o.name, o.rate, o.host
                )
            }
            Some(o) => {
                let rate = o.rate;
                let block = match tp.block() {
                    0 => String::new(),
                    b => format!(", blocks of {}", views::settings::buffer_text(b, rate)),
                };
                let buffer = o.fixed.map_or(String::new(), |b| {
                    format!(", buffer {}", views::settings::buffer_text(b, rate))
                });
                format!(
                    "Status: {} open at {rate} Hz{block}{buffer} ({})",
                    o.name, o.host
                )
            }
            None => {
                let cfg = &self.state.settings.audio;
                let host = if cfg.asio_driver().is_some() {
                    ASIO
                } else if cfg!(windows) && cfg.exclusive() {
                    WASAPI_EXCLUSIVE
                } else {
                    crate::audio_cfg::host_name(cfg)
                };
                format!("Status: opens with the first note or Play ({host})")
            }
        };
        let second = match tp.underruns() {
            0 => "No dropouts so far.".to_string(),
            n => {
                format!(
                    "Dropouts so far: {n} (device blocks the engine could not fill in time; a longer buffer helps)"
                )
            }
        };
        let st = &mut self.state.settings;
        let changed = st.status[0] != first
            || st.status[1] != second
            || (&st.driver, st.asio_open, &st.instead) != (&driver, asio_open, &instead);
        st.status = [first, second];
        (st.driver, st.asio_open, st.instead) = (driver, asio_open, instead);
        changed
    }

    /// The menu of an Audio page combo, under its box (`x`, `y`).
    pub(in crate::app) fn audio_menu(&mut self, label: &str, x: f32, y: f32) {
        use crate::audio_cfg::{Set, BUFFERS, RATES, SMALLEST};
        use crate::playlist::{Cmd, Mark, PItem, Popup};
        use views::settings::{
            ANIMATIONS, BUFFER_LENGTH, INPUT_DEVICE, MODE, MODE_EXCLUSIVE, MODE_SHARED,
            OUTPUT_DEVICE, SAMPLE_RATE,
        };
        let st = &self.state.settings;
        let cfg = &st.audio;
        let rate = st.rate.unwrap_or(44100);
        let items: Vec<PItem> = match label {
            // Project â–¸ Time settings (spec: ui/settings-choices.md "Project"): the timebase, FL's list.
            views::settings::TIMEBASE => {
                let now = self.state.session.project.ppq;
                views::settings::TIMEBASES
                    .iter()
                    .map(|&v| {
                        PItem::new(v.to_string(), Cmd::Timebase(v)).mark(Mark::Radio(v == now))
                    })
                    .collect()
            }
            // The "Set as" mode (event 35), in FL's order.
            views::settings::SET_AS => {
                let sig = self.state.session.project.bar_is_signature();
                vec![
                    PItem::new(views::settings::SET_AS_DIVISION, Cmd::TimeMode(false))
                        .mark(Mark::Radio(!sig)),
                    PItem::new(views::settings::SET_AS_SIGNATURE, Cmd::TimeMode(true))
                        .mark(Mark::Radio(sig)),
                ]
            }
            // Project â–¸ Advanced â–¸ Panning law (event 23), FL's two choices.
            views::settings::PANNING_LAW => {
                let now = self.state.session.project.panning_law.unwrap_or(0);
                views::settings::PANNING_LAWS
                    .iter()
                    .map(|&(name, v)| {
                        PItem::new(name, Cmd::PanningLaw(v)).mark(Mark::Radio(v == now))
                    })
                    .collect()
            }
            // One of the time signature's two numbers: a numerator is the beats per bar (the steps per beat stay), a
            // denominator d makes 16 / d steps per beat (events 17, 18).
            views::settings::NUMERATOR | views::settings::DENOMINATOR => {
                let now = self.state.session.project.bar();
                let numerator = label == views::settings::NUMERATOR;
                let choices = if numerator {
                    views::settings::NUMERATORS
                } else {
                    views::settings::DENOMINATORS
                };
                choices
                    .iter()
                    .map(|&v| {
                        let bar = if numerator {
                            (v, now.1)
                        } else {
                            (now.0, 16 / v.max(1))
                        };
                        PItem::new(v.to_string(), Cmd::Bar(bar.0, bar.1))
                            .mark(Mark::Radio(bar == now))
                    })
                    .collect()
            }
            // The Windows devices, then the ASIO drivers, each under its heading (spec: audio/devices.md, "The Output
            // device menu"). The ASIO heading has the Â® its first use needs (the ASIO SDK's usage guidelines Â§15).
            OUTPUT_DEVICE => {
                let asio = cfg.asio_driver().is_some();
                let on = |d: &String, driver: bool| {
                    Mark::Radio(asio == driver && cfg.device.as_ref() == Some(d))
                };
                cfg!(windows)
                    .then(|| PItem::head("Windows devices"))
                    .into_iter()
                    .chain(std::iter::once(
                        PItem::new("Default device", Cmd::Audio(Set::Device(None)))
                            .mark(Mark::Radio(cfg.device.is_none())),
                    ))
                    .chain(st.devices.iter().map(|d| {
                        PItem::new(d.clone(), Cmd::Audio(Set::Device(Some(d.clone()))))
                            .mark(on(d, false))
                    }))
                    .chain((!st.asio_drivers.is_empty()).then(|| PItem::head("ASIOÂ® devices")))
                    .chain(st.asio_drivers.iter().map(|d| {
                        PItem::new(d.clone(), Cmd::Audio(Set::Asio(d.clone()))).mark(on(d, true))
                    }))
                    .collect()
            }
            // The system's default input (followed when it changes), then each input device.
            INPUT_DEVICE => std::iter::once(
                PItem::new("Default device", Cmd::Audio(Set::Input(None)))
                    .mark(Mark::Radio(cfg.input.is_none())),
            )
            .chain(st.inputs.iter().map(|d| {
                PItem::new(d.clone(), Cmd::Audio(Set::Input(Some(d.clone()))))
                    .mark(Mark::Radio(cfg.input.as_ref() == Some(d)))
            }))
            .collect(),
            // Windows devices: shared or exclusive mode (spec: audio/wasapi-low-latency.md 4.2). Linux: the sound server,
            // or an ALSA device directly.
            MODE => [
                PItem::new(MODE_SHARED, Cmd::Audio(Set::Mode(false)))
                    .mark(Mark::Radio(!cfg.exclusive && !cfg.jack)),
                PItem::new(MODE_EXCLUSIVE, Cmd::Audio(Set::Mode(true)))
                    .mark(Mark::Radio(cfg.exclusive && !cfg.jack)),
            ]
            .into_iter()
            // Linux: as a client of the JACK server (spec: audio/linux-output.md "JACK").
            .chain(cfg!(target_os = "linux").then(|| {
                PItem::new(views::settings::MODE_JACK, Cmd::Audio(Set::Jack))
                    .mark(Mark::Radio(cfg.jack))
            }))
            .collect(),
            // Under an ASIO driver: the driver's own, then what it takes, once it has opened (spec: audio/devices.md,
            // "Sample rate and buffer length under ASIO"). In exclusive mode: the rates the device runs at itself
            // (audio/wasapi-low-latency.md 4.4).
            SAMPLE_RATE => {
                let exclusive_rates = st
                    .periods
                    .as_ref()
                    .map(|p| p.exclusive_rates.clone())
                    .filter(|r| cfg.exclusive() && !r.is_empty());
                let (own, rates) = match (cfg.asio_driver(), &st.driver) {
                    (Some(_), Some(d)) => (format!("Driver ({rate})"), d.rates.clone()),
                    (Some(_), None) => (format!("Driver ({rate})"), RATES.to_vec()),
                    (None, _) => (
                        "Device rate".to_string(),
                        exclusive_rates.unwrap_or_else(|| RATES.to_vec()),
                    ),
                };
                std::iter::once(
                    PItem::new(own, Cmd::Audio(Set::Rate(None)))
                        .mark(Mark::Radio(cfg.rate.is_none())),
                )
                .chain(rates.into_iter().map(|r| {
                    PItem::new(format!("{r} Hz"), Cmd::Audio(Set::Rate(Some(r))))
                        .mark(Mark::Radio(cfg.rate == Some(r)))
                }))
                .collect()
            }
            // A Windows device: its own period, in exclusive mode its smallest, then the lengths that change something
            // in the mode (spec: audio/wasapi-low-latency.md 4.3).
            BUFFER_LENGTH => {
                let text = |b| views::settings::buffer_text(b, rate);
                let mut smallest = None;
                let (own, sizes) = match (cfg.asio_driver(), &st.driver, &st.periods) {
                    (Some(_), Some(d), _) => match d.fixed {
                        Some(b) => (
                            format!("Driver ({})", views::settings::buffer_text(b, d.rate)),
                            d.sizes.clone(),
                        ),
                        None => ("Driver".to_string(), d.sizes.clone()),
                    },
                    (Some(_), None, _) => ("Driver".to_string(), Vec::new()),
                    (None, _, Some(p)) => {
                        let x = cfg.exclusive();
                        if x {
                            let item = PItem::new(
                                format!("Smallest ({})", text(p.exclusive_frames(rate).1)),
                                Cmd::Audio(Set::Buffer(Some(SMALLEST))),
                            );
                            smallest = Some(item.mark(Mark::Radio(cfg.buffer == Some(SMALLEST))));
                        }
                        (
                            format!("Device ({})", text(p.own(x, rate))),
                            p.sizes(x, rate),
                        )
                    }
                    (None, _, None) => ("Device default".to_string(), BUFFERS.to_vec()),
                };
                std::iter::once(
                    PItem::new(own, Cmd::Audio(Set::Buffer(None)))
                        .mark(Mark::Radio(cfg.buffer.is_none())),
                )
                .chain(smallest)
                .chain(sizes.into_iter().map(|b| {
                    PItem::new(
                        views::settings::buffer_text(b, rate),
                        Cmd::Audio(Set::Buffer(Some(b))),
                    )
                    .mark(Mark::Radio(cfg.buffer == Some(b)))
                }))
                .collect()
            }
            ANIMATIONS => {
                let now = crate::anim::level();
                crate::anim::Level::MENU
                    .into_iter()
                    .map(|l| {
                        PItem::new(l.name(), Cmd::Mixer(crate::mixer::MCmd::Animations(l)))
                            .mark(Mark::Radio(l == now))
                    })
                    .collect()
            }
            _ => return,
        };
        self.state.playlist.popup = Some(Popup {
            x,
            y: y + 1.0,
            items,
            sub: None,
            scroll: [0; 2],
        });
        self.invalidate();
    }

    /// Changes one audio setting: kept for the next start, hosted plugins move to the new rate, and the open streams
    /// move to the new output (spec: ui/settings.md "Audio").
    pub fn set_audio(&mut self, s: crate::audio_cfg::Set) {
        let input = matches!(s, crate::audio_cfg::Set::Input(_));
        let cfg = crate::audio_cfg::AudioCfg::current().with(s);
        cfg.apply();
        crate::device::system_input::forget();
        if input {
            // The output plays on; the mixer's input stream moves to the new device (`OutputDevice::sync_inputs`).
            self.audio_page();
            self.state.message = Some(format!("Audio input: {}", self.state.settings.input));
            return self.invalidate();
        }
        if let Some(rate) = Transport::device_rate() {
            self.state.session.plugins.set_rate(rate);
        }
        self.state.session.transport.reopen();
        self.audio_page();
        let st = &self.state.settings;
        self.state.message = Some(format!("Audio: {}, {} Hz", st.device, st.rate.unwrap_or(0)));
        self.invalidate();
    }

    /// Theme import (spec: ui/flstheme.md): pick a .flstheme, starting in FL's theme folder when installed.
    pub(in crate::app) fn theme_dialog(&mut self) {
        let fl = paths::default_fl_dir().join("Artwork").join("Themes");
        let dlg = crate::filedlg::FileDlg::new(
            crate::filedlg::Mode::Open,
            "Load theme",
            "theme",
            crate::dialog::Then::LoadTheme,
        )
        .filter("Theme", &["flstheme", "txt"])
        .start(Some(&fl));
        self.file_dialog(dlg);
    }

    /// Settings > Project â–¸ Time settings: the project's bar, beats per bar and steps per beat (events 17, 18; spec:
    /// ui/settings-choices.md "Project", audio/song-structure.md "Time signatures and a pattern's length"), from the
    /// Numerator / Denominator combos or a time division's value boxes. Playback follows at once (pattern lengths, the
    /// metronome's accents, what hosted plugins are told), as do the pattern lengths the editors draw; the project
    /// counts as changed.
    pub fn set_bar(&mut self, beats: u16, steps: u16) -> Option<String> {
        let r = self.bar_edit((beats, steps), None, None);
        Some(
            r.err()
                .unwrap_or_else(|| bar_text(&self.state.session.project)),
        )
    }

    /// The bar set to `bar` and, when given, shown as a time `signature` or a division: one undo step, "Time
    /// signature", or part of the step of run `run` (a value box's wheel notches).
    pub(in crate::app) fn bar_edit(
        &mut self,
        bar: (u16, u16),
        signature: Option<bool>,
        run: Option<crate::history::Run>,
    ) -> Result<(), String> {
        let c = crate::control::command::Command::SetProject {
            beats: Some(bar.0.max(1)),
            steps: Some(bar.1.max(1)),
            signature,
            panning_law: None,
            play_truncated: None,
            pdc: None,
            performance: None,
            data_folder_use: None,
            data_folder: None,
        };
        let r = crate::control_ui::command(
            &mut self.state,
            crate::control::command::TIME_SIGNATURE,
            run,
            vec![c],
        );
        self.invalidate();
        r.map(|_| ())
    }

    /// Settings > Project â–¸ Set as time signature / time division (event 35; spec: ui/settings-choices.md "Set as time
    /// division"). Each mode keeps its own last bar while the program runs (4/4 at first): switching keeps the bar of
    /// the mode left and writes the other mode's into the project. A bar is never converted between the modes.
    pub fn set_time_mode(&mut self, signature: bool) -> Option<String> {
        let s = &mut self.state;
        let now = s.session.project.bar_is_signature();
        if now != signature {
            let memory = &mut s.settings.bar_memory;
            memory[usize::from(now)] = Some(s.session.project.bar());
            let bar = memory[usize::from(signature)].unwrap_or(Project::BAR_DEFAULT);
            if let Err(e) = self.bar_edit(bar, Some(signature), None) {
                return Some(e);
            }
        }
        self.invalidate();
        let mode = if signature {
            views::settings::SET_AS_SIGNATURE
        } else {
            views::settings::SET_AS_DIVISION
        };
        Some(format!("{mode}: {}", bar_text(&self.state.session.project)))
    }

    /// Settings > Project â–¸ a time division's value box (`label`, `settings::LIVE_NUMBERS`) moved by `delta` (the
    /// mouse wheel). It stays in its range; a file's value outside it can only move toward it.
    pub(in crate::app) fn settings_number(&mut self, label: &str, delta: i32) -> Option<String> {
        // The value boxes declared in `crate::prefs` (General â–¸ Undo history â–¸ Maximum undo levels, File â–¸ Backup â–¸
        // Maximum).
        if let Some(n) = crate::prefs::find_number(label) {
            // Audio â–¸ Browser preview track and Metronome track offer "---" and the open project's insert tracks; one
            // past them comes back in range (spec: ui/settings-choices.md "Mixer: Browser preview track").
            let track =
                n == &crate::prefs::BROWSER_PREVIEW_TRACK || n == &crate::prefs::METRONOME_TRACK;
            let max = if track {
                n.max.min(crate::edit::mixer::inserts(&self.state.session))
            } else {
                n.max
            };
            // The threshold is stored as a magnitude, so wheel-up raises its signed dBFS value.
            let delta = if n == &crate::prefs::ACTIVATION_WINDOW {
                -delta
            } else {
                delta
            };
            let v = (i32::from(crate::prefs::number(n)) + delta)
                .clamp(i32::from(n.min), i32::from(max.max(n.min))) as u16;
            crate::prefs::set_number(n, v);
            if n == &crate::prefs::METRONOME_TRACK {
                // The playing engines hear it from their next tick.
                crate::metronome::switch().set_track(v);
            }
            if n != &crate::prefs::ACTIVATION_WINDOW {
                crate::history::trim(&mut self.state.session);
            }
            self.invalidate();
            return Some(format!("{}: {}", n.label, crate::prefs::number_text(n)));
        }
        let (lo, hi) = views::settings::number_range(label)?;
        let (beats, steps) = self.state.session.project.bar();
        let beat_box = label == views::settings::BEATS_PER_BAR;
        let now = if beat_box { beats } else { steps };
        let v =
            (i32::from(now) + delta).clamp(i32::from(lo.min(now)), i32::from(hi.max(now))) as u16;
        // Wheel notches in a row make one undo step.
        let bar = if beat_box { (v, steps) } else { (beats, v) };
        let r = self.bar_edit(bar, None, Some(crate::history::Run::Bar));
        Some(
            r.err()
                .unwrap_or_else(|| bar_text(&self.state.session.project)),
        )
    }

    /// Settings > Project â–¸ Timebase (PPQ): the project's ticks per quarter (the file header's PPQ). Every tick count
    /// of the project is rescaled at once and nothing is asked (spec: ui/settings-choices.md "Project"; the rounding is
    /// `model::rescale_tick`'s). Playback stops: its position is in ticks of the old timebase. The editors' positions,
    /// selections, clipboards and undo steps are rescaled with the project, so no undo brings back ticks of the old
    /// timebase; choosing the old timebase again rescales back (exactly, unless ticks were rounded on the way).
    pub fn set_timebase(&mut self, ppq: u16) -> Option<String> {
        let (from, to) = (self.state.session.project.ppq.max(1), ppq.max(1));
        if from != to {
            self.state.session.transport.stop();
            // One step, "Project settings", that brings the ticks back exactly (spec: ui/settings-choices.md "Undo
            // history: the four checks").
            crate::history::timebase(&mut self.state.session);
            retime(&mut self.state, from, to);
        }
        self.invalidate();
        Some(format!("Timebase: {to} PPQ"))
    }

    /// Settings > Project â–¸ Advanced â–¸ Panning law (event 23: 0 Circular, 2 Triangular; spec: audio/gain-laws.md
    /// "Panning law: Triangular"): the law of the channel and mixer track pans. Playback follows from its next tick, as
    /// for any pan edit; the project counts as changed. A file without the event is Circular.
    pub fn set_panning_law(&mut self, law: u8) -> Option<String> {
        let c = crate::control::command::Command::SetProject {
            beats: None,
            steps: None,
            signature: None,
            panning_law: Some(if law == 2 { "triangular" } else { "circular" }.into()),
            play_truncated: None,
            pdc: None,
            performance: None,
            data_folder_use: None,
            data_folder: None,
        };
        let _ = crate::control_ui::command(&mut self.state, "Panning law", None, vec![c]);
        self.invalidate();
        Some(format!(
            "Panning law: {}",
            views::settings::panning_text(Some(law))
        ))
    }

    /// Settings > Project â–¸ Advanced â–¸ Play truncated notes in clips (spec: audio/song-structure.md "Play truncated
    /// notes"): switched for the project, and playback follows at once. Off when the file does not say.
    pub(in crate::app) fn toggle_play_truncated(&mut self) {
        let on = !self.state.session.project.play_truncated;
        let c = crate::control::command::Command::SetProject {
            beats: None,
            steps: None,
            signature: None,
            panning_law: None,
            play_truncated: Some(on),
            pdc: None,
            performance: None,
            data_folder_use: None,
            data_folder: None,
        };
        let _ = crate::control_ui::command(
            &mut self.state,
            "Play truncated notes in clips",
            None,
            vec![c],
        );
        self.state.message = Some(format!(
            "Play truncated notes in clips: {}",
            if on { "on" } else { "off" }
        ));
    }

    /// Settings > Project â–¸ Playlist â–¸ Automatic crossfades: switched for the project (event 44), which counts as
    /// changed; off when the file does not say. Turned on, the crossfades are set from the overlaps (next tick,
    /// `playlist::follow_crossfades`); turned off, their lengths go to 0 (spec: audio/audio-clips.md "Automatic
    /// crossfades").
    pub(in crate::app) fn toggle_auto_crossfades(&mut self) {
        let on = !self.state.session.project.auto_crossfades.unwrap_or(false);
        // The whole project: switching sets the clips' crossfades.
        if let Err(e) = crate::control_ui::command(
            &mut self.state,
            "Automatic crossfades",
            None,
            vec![crate::control::command::Command::SetAutoCrossfades { on }],
        ) {
            self.state.message = Some(e);
        }
        self.state.message = Some(format!(
            "Automatic crossfades: {}",
            if on { "on" } else { "off" }
        ));
    }

    pub fn settings_act(&mut self, a: views::settings::SAct) {
        use views::settings::SAct;
        // A click anywhere but the colour picker and the colour circles closes the picker.
        if !matches!(
            a,
            SAct::Swatch(..)
                | SAct::PickBody
                | SAct::PickPart(_)
                | SAct::PickSv
                | SAct::PickHue
                | SAct::PickRevert
        ) {
            self.picker_close();
        }
        // A click off the name panel cancels it.
        if !matches!(a, SAct::NameBody | SAct::NameOk | SAct::NameCancel) {
            self.state.settings.name_edit = None;
        }
        if a == SAct::Find {
            self.commit_motion_edit();
            self.search_press(crate::line_edit::SearchField::Settings, true);
            return;
        }
        let st = &mut self.state.settings;
        match a {
            SAct::Body | SAct::PickBody | SAct::PickClose | SAct::NameBody => {}
            SAct::Caption => {
                let r = views::settings::rect(&self.state);
                let (x, y) = self.mouse;
                self.drag = Some(Drag::Settings {
                    dx: x - r.x,
                    dy: y - r.y,
                });
            }
            SAct::Resize(edges) => {
                let r0 = views::settings::rect(&self.state);
                self.drag = Some(Drag::SettingsResize {
                    edges,
                    m0: self.mouse,
                    r0,
                });
            }
            // The name panel (`crate::theme_library`).
            SAct::NameOk => return self.name_ok(),
            SAct::NameCancel => return self.name_close(),
            SAct::Button(views::settings::SAVE_PRESET) => return self.theme_save_open(),
            SAct::Button(views::settings::THEME_UNDO) => {
                self.state.message = Some(self.theme_undo(false))
            }
            SAct::Button(views::settings::THEME_REDO) => {
                self.state.message = Some(self.theme_undo(true))
            }
            SAct::Button(views::settings::FIX_TEXT) => self.theme_fix_text(),
            // Theme â–¸ Adjustments (spec: ui/theme-presets.md Â§C).
            SAct::ThemeKnob(i) => return self.theme_knob_press(usize::from(i)),
            SAct::WaveStop(i, x, w) => {
                let track = Rect::new(x, 0.0, w, 1.0);
                self.wave_stop_press(usize::from(i), track);
                return;
            }
            SAct::Swatch(i, part) => {
                let r = self
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.action == Action::Settings(SAct::Swatch(i, part)))
                    .map(|h| h.rect);
                let (i, part) = (usize::from(i), usize::from(part));
                let at = r.map_or((self.mouse.0, self.mouse.1, 0.0), |r| {
                    // Steps is two half circles, each its own hit.
                    let cx = if i != crate::theme_adjust::STEPS {
                        r.cx()
                    } else if part == 0 {
                        r.right()
                    } else {
                        r.x
                    };
                    (cx, r.cy(), r.h / 2.0)
                });
                return self.picker_open(i, part, at);
            }
            SAct::PickPart(k) => return self.picker_part(usize::from(k)),
            SAct::PickSv | SAct::PickHue => {
                let r = self
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.action == Action::Settings(a.clone()))
                    .map(|h| h.rect);
                let Some(r) = r else { return };
                self.theme_mark(crate::theme_library::Step::Other);
                let (x, y) = self.mouse;
                if a == SAct::PickSv {
                    self.picker_sv(r, x, y);
                    self.drag = Some(Drag::PickSv(r));
                } else {
                    self.picker_hue(r, y);
                    self.drag = Some(Drag::PickHue(r));
                }
                return;
            }
            SAct::PickRevert => return self.picker_revert(),
            SAct::Close => st.open = false,
            // The program settings declared in `crate::prefs`.
            SAct::Combo(views::settings::DEFAULT_TEMPLATE, x, y) => {
                return self.template_menu(x, y);
            }
            SAct::Combo(crate::data_folder::COMBO, x, y) => return self.data_folder_menu(x, y),
            SAct::Combo(label, x, y) if crate::editor_settings::is_combo(label) => {
                return crate::editor_settings::combo_menu(self, label, x, y);
            }
            SAct::Combo(label, x, y) if crate::prefs::find_combo(label).is_some() => {
                return self.pref_menu(label, x, y);
            }
            SAct::Combo(label, x, y) => return self.audio_menu(label, x, y),
            SAct::Slider(label, x, w) => return self.pref_slider_press(label, x, w),
            SAct::Midi(m) => return self.midi_page_act(m),
            SAct::Button(views::settings::REFRESH_MIDI) => self.midi_refresh(true),
            SAct::Ppi => return self.ppi_press(),
            SAct::Tab(i) => {
                st.tab = i;
                st.scroll = 0.0;
                st.finding = false;
                st.find.clear();
                st.find_cursor = 0;
                st.find_anchor = None;
                st.feedback = None;
                #[cfg(windows)]
                if i == views::settings::GENERAL {
                    self.assoc_read();
                }
                if i == views::settings::MIDI {
                    self.midi_page_opened();
                }
            }
            SAct::Find => unreachable!(),
            SAct::ClearFind => {
                st.find.clear();
                st.find_cursor = 0;
                st.find_anchor = None;
                st.scroll = 0.0;
            }
            SAct::ResetCategory => {
                let tab = st.tab;
                self.reset_settings_category(tab);
                return;
            }
            SAct::ShortcutCombo(row, x, y) => {
                self.open_shortcut_menu(row, x, y);
                return;
            }
            SAct::ResetShortcuts => {
                self.reset_shortcuts();
                return;
            }
            SAct::RecordBinding(slot) => {
                st.bindings.pending = None;
                st.bindings.recording = Some(slot);
                st.finding = false;
            }
            SAct::ResetBinding(slot) => {
                use crate::shortcuts::bindings::{Chord, COMMANDS};
                let default = COMMANDS[slot.command]
                    .defaults
                    .get(slot.index)
                    .and_then(|v| Chord::parse(v));
                st.bindings.recording = None;
                if let Some(chord) = default.as_ref()
                    && let Some(other) = st.bindings.conflict(slot, chord)
                {
                    st.bindings.pending = Some((slot, chord.clone(), other));
                } else {
                    st.bindings.pending = None;
                    st.bindings
                        .set(&crate::settings_file::store(), slot, default);
                }
            }
            SAct::ResolveBinding(accept) => {
                if let Some((slot, chord, _)) = st.bindings.pending.take()
                    && accept
                {
                    let store = crate::settings_file::store();
                    st.bindings.replace(&store, slot, chord);
                }
            }
            // Opt in / out of the experimental native host and scan again so the effect lists follow (spec
            // plugins/fruity-abi.md). Its displayed state comes straight from `session::native::enabled()`.
            SAct::Check(k) if k == views::settings::NATIVE_HOST_CHECK => {
                let on = !session::native::enabled();
                session::native::set_enabled(on);
                self.start_scan(crate::plugin_db::Mode::Changed);
                self.state.message = Some(if on {
                    "Experimental native plugin host on: looking for native plugins".into()
                } else {
                    "Experimental native plugin host off".into()
                });
                // The hidden preference applies again (or stops applying) with the host.
                if session::native::prefer_native_set() {
                    self.swap_builtin_overrides();
                }
            }
            // Real native plugins in place of the Lemon recreations (spec plugins/fruity-abi.md "Opened projects").
            SAct::Check(k) if k == views::settings::NATIVE_FIRST_CHECK => {
                let on = !session::native::prefer_native();
                session::native::set_prefer_native(on);
                let n = self.swap_builtin_overrides();
                self.state.message = Some(match (on, n) {
                    (true, 0) => {
                        "Opened projects play their own native plugins, not the Lemon recreations"
                            .into()
                    }
                    (true, n) => format!(
                        "Opened projects play their own native plugins: {n} channels / slots switched from the Lemon recreations"
                    ),
                    (false, 0) => "Lemon recreations play their projects' plugins again".into(),
                    (false, n) => format!(
                        "Lemon recreations play their projects' plugins again: {n} channels / slots switched back"
                    ),
                });
            }
            // The plugin manager (spec: ui/plugin-manager.md Â§2).
            SAct::Check(k) if views::settings::plugin_check(k) => self.plugin_check(k),
            SAct::Plug(p) => self.plugin_act(p),
            SAct::Check(k) if k == crate::prefs::COPY_USED_SAMPLES.label => {
                self.toggle_copy_samples()
            }
            SAct::Check(k) if crate::editor_settings::is_check(k) => {
                crate::editor_settings::toggle(self, k);
            }
            SAct::Check(k) if crate::prefs::find_check(k).is_some() => self.pref_toggle(k),
            SAct::Check(k) if k == views::settings::TRUNCATED_CHECK => self.toggle_play_truncated(),
            SAct::Check(k) if k == views::settings::CROSSFADES_CHECK => {
                self.toggle_auto_crossfades()
            }
            SAct::Check(k) if k == views::settings::SHOW_INFO_CHECK => self.toggle_show_info(),
            SAct::Check(k) if k == views::settings::NOTE_COLORS_CHECK => {
                self.toggle_theme_option(k)
            }
            // The only place that writes the registry (`crate::file_assoc`).
            #[cfg(windows)]
            SAct::Check(k) if k == views::settings::ASSOCIATE_CHECK => self.assoc_click(),
            // A time division's value box: the mouse wheel changes it (`wheel_act`).
            SAct::Number(label) => {
                self.state.message = Some(format!("{label}: the mouse wheel changes it"))
            }
            // Checks and buttons outside `settings::LIVE` are drawn greyed out with an `Action::Placeholder` hit instead.
            SAct::Check(k) => self.state.message = Some(off_text(k)),
            SAct::Group(k) => {
                if !st.folded.remove(k) {
                    st.folded.insert(k);
                }
            }
            SAct::Button("Reset") => {
                self.theme_mark(crate::theme_library::Step::Other);
                self.theme = citrus_theme("Citrus", None);
                theme::set_current(&self.theme.colors);
                if let Some(d) = theme_dir() {
                    let _ = std::fs::remove_file(d.join("current.flstheme"));
                }
                self.state.fl_text = None;
                self.state.theme_base = None;
                self.sync_preset();
                self.state.message = Some("Theme: Citrus".into());
            }
            SAct::Preset(i) => {
                if let Some((name, text)) = st.themes.get(i).cloned() {
                    self.theme_mark(crate::theme_library::Step::Other);
                    self.theme = citrus_theme(&name, Some(&text));
                    theme::set_current(&self.theme.colors);
                    self.state.fl_text = Some(text.clone());
                    self.state.theme_base = Some(text.clone());
                    // Remembered like an imported theme (loaded at the next start).
                    if let Some(d) = theme_dir() {
                        let _ = std::fs::create_dir_all(&d);
                        let _ = std::fs::write(d.join("current.flstheme"), &text);
                    }
                    self.sync_preset();
                    self.state.message = Some(format!("Theme: {name}"));
                }
            }
            SAct::Button("Load theme...") => self.theme_dialog(),
            SAct::Button("Import TOML...") => self.import_toml_dialog(),
            SAct::Button("Export TOML...") => self.export_toml_dialog(),
            SAct::Button("Import shortcuts...") => self.shortcuts_toml_dialog(false),
            SAct::Button("Export shortcuts...") => self.shortcuts_toml_dialog(true),
            SAct::Button("Reset smooth defaults") => self.reset_motion_defaults(),
            SAct::MotionSlider(idx, x, w) => return self.motion_slider_press(idx, x, w),
            SAct::MotionStep(idx, dir) => return self.motion_param_step(idx, i32::from(dir)),
            SAct::MotionEdit(idx) => return self.motion_edit_start(idx),
            SAct::Button(views::settings::SHOW_ASIO_PANEL) => {
                self.state.session.transport.asio_panel()
            }
            SAct::Button(views::settings::CHECK_UPDATES) => self.check_updates_now(),
            SAct::Button(views::settings::WEBSITE) => self.open_web(crate::help_links::WEBSITE_URL),
            SAct::Button(views::settings::WIKI) => self.open_web(crate::help_links::HELP_INDEX_URL),
            SAct::Button(views::settings::SOURCE_CODE) => {
                self.open_web(crate::help_links::SOURCE_CODE_URL)
            }
            SAct::Button("Manage plugins") => self.open_settings(views::settings::PLUGINS),
            SAct::Button("Manage messages") => return self.messages_menu(),
            SAct::Button("Scan for new plugins") => {
                self.start_scan(crate::plugin_db::Mode::Changed)
            }
            SAct::Button("Rescan all") => self.start_scan(crate::plugin_db::Mode::All),
            SAct::Button("Cancel scan") => self.cancel_scan(),
            SAct::Button("Add folder...") => self.add_plugin_folder(),
            SAct::Button("Install plugin...") => self.install_plugin_dialog(),
            SAct::Button(views::settings::RESET_WORK_TIME) => self.reset_work_time(),
            SAct::Button(views::settings::MANAGE_SHORTCUTS) => return self.open_shortcuts(),
            SAct::Button("Reset shortcuts to defaults") => return self.reset_shortcuts(),
            SAct::Button("Save diagnostics report") => {
                self.save_diagnostics();
                self.state.settings.feedback = self.state.message.clone();
            }
            SAct::Button("Plugin performance monitor") => self.open_perf(),
            SAct::Button(crate::data_folder::RENAME) => self.open_rename(),
            SAct::Button(crate::data_folder::SET_FOLDER) => self.data_folder_pick(),
            SAct::Button(crate::factory_folder::SET_FOLDER) => self.factory_folder_pick(),
            SAct::Button(crate::factory_folder::RESET) => self.set_factory_folder(None),
            SAct::Button(b) => self.state.message = Some(off_text(b)),
            // The Info page's boxes (spec: ui/settings.md "Info").
            SAct::Info(f) => return self.info_act(f),
            // File â–¸ Browser extra search folders (`crate::search_folders`).
            SAct::FolderPick(i) => return self.search_folder_pick(i),
            SAct::FolderCell(i, col) => return self.search_folder_cell(i, col),
            SAct::Genres(x, y) => return self.genre_menu(x, y),
        }
        if !matches!(a, SAct::Find) {
            self.state.settings.finding = false;
        }
        if !matches!(a, SAct::MotionEdit(_)) && self.state.settings.motion_edit.is_some() {
            self.commit_motion_edit();
        }
        self.invalidate();
    }

    fn open_shortcut_menu(&mut self, row: usize, x: f32, y: f32) {
        use crate::playlist::{Cmd, Mark, PItem, Popup};
        let Some(combo) = crate::shortcuts::ROWS.get(row) else {
            return;
        };
        let current = crate::prefs::index(combo);
        let items = combo
            .choices
            .iter()
            .enumerate()
            .map(|(i, &label)| {
                PItem::new(label, Cmd::ShortcutPick(row, i)).mark(Mark::Radio(i == current))
            })
            .collect();
        self.state.playlist.popup = Some(Popup {
            x,
            y: y + 1.0,
            items,
            sub: None,
            scroll: [0; 2],
        });
        self.invalidate();
    }

    /// Applies an inline shortcut pick with automatic same-group duplicate swapping.
    pub fn shortcut_pick(&mut self, row: usize, val: usize) -> Option<String> {
        let combo = crate::shortcuts::ROWS.get(row)?;
        let mut form = crate::shortcuts::Form::applied();
        form.pick(row, val);
        form.apply();
        let choice = form.text(row);
        let msg = format!("{}: {choice}", combo.label);
        self.state.settings.feedback = Some(msg.clone());
        self.invalidate();
        Some(msg)
    }

    /// Resets all configurable shortcuts to defaults and persists them immediately.
    pub fn reset_shortcuts(&mut self) {
        self.state
            .settings
            .bindings
            .reset_all(&crate::settings_file::store());
        let mut form = crate::shortcuts::Form::applied();
        form.reset();
        for (combo, &value) in crate::shortcuts::ROWS[4..].iter().zip(&form.vals[4..]) {
            crate::prefs::set_choice(combo, value);
        }
        let msg = "Shortcuts reset to defaults".to_string();
        self.state.settings.feedback = Some(msg.clone());
        self.state.message = Some(msg);
        self.invalidate();
    }

    /// Resets global settings for category `tab` to factory defaults with immediate persistence and feedback.
    pub fn reset_settings_category(&mut self, tab: usize) {
        use views::settings::{self as vs, Row};
        fn walk_reset(r: &Row) {
            match r {
                Row::Check(k, _) => {
                    if let Some(c) = crate::prefs::find_check(k) {
                        crate::prefs::set_check(c, c.default);
                    }
                }
                Row::Check2(a, _, b, _) => {
                    if let Some(c) = crate::prefs::find_check(a) {
                        crate::prefs::set_check(c, c.default);
                    }
                    if let Some(c) = crate::prefs::find_check(b) {
                        crate::prefs::set_check(c, c.default);
                    }
                }
                Row::Combo(_, _, l) => {
                    if let Some(c) = crate::prefs::find_combo(l) {
                        crate::prefs::set_choice(c, c.default);
                    }
                }
                Row::Value(_, l) | Row::ValueR(l, _) => {
                    if let Some(n) = crate::prefs::find_number(l) {
                        crate::prefs::set_number(n, n.default);
                    }
                }
                Row::Slider(l, _) => {
                    if let Some(s) = crate::prefs::find_slider(l) {
                        crate::prefs::set_slider(s, s.default);
                    }
                }
                Row::Pair(a, b) => {
                    walk_reset(a);
                    walk_reset(b);
                }
                _ => {}
            }
        }
        if tab == vs::SHORTCUTS {
            self.reset_shortcuts();
            return;
        }
        for gr in vs::page(tab, &self.state) {
            if gr.scope == vs::Scope::Global {
                for r in &gr.rows {
                    walk_reset(r);
                }
            }
        }
        if tab == vs::GENERAL {
            let _ = self.set_template("Empty");
            let label = crate::editor_settings::RESIZE;
            if !self.state.piano.allow_left_resize {
                crate::editor_settings::toggle(self, label);
            }
        }
        if tab == vs::AUDIO {
            crate::audio_cfg::AudioCfg::default().apply();
            self.audio_page();
        }
        if tab == vs::APPEARANCE {
            crate::editor_settings::reset_global_appearance(self);
            self.settings_act(vs::SAct::Button("Reset"));
        }
        if tab == vs::PLUGINS {
            self.state.plugdb.prefs.startup_scan = false;
            self.state.plugdb.prefs.rescan_errors = false;
            self.state.plugdb.prefs.combine = true;
            self.state.plugdb.prefs.prefer = crate::plugin_db::Prefer::default();
            self.prefs_changed();
        }
        crate::mix_threads::apply(&self.state.session.settings);
        let name = vs::TABS.get(tab).map_or("Settings", |t| t.0);
        let msg = format!("Reset {name} global settings to defaults");
        self.state.settings.feedback = Some(msg.clone());
        self.state.message = Some(msg);
        self.invalidate();
    }

    /// Keyboard input for the unified Settings search bar (`Ctrl+F`, typing, `Esc`) and active smooth-tuning inputs.
    pub fn settings_find_key(
        &mut self,
        key: &crate::keys::Key,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) -> bool {
        use crate::keys::{Key, NamedKey};
        if !self.state.settings.open {
            self.state.settings.finding = false;
            self.state.settings.motion_edit = None;
            return false;
        }
        if let Some((idx, _, _, _)) = self.state.settings.motion_edit {
            match key {
                Key::Named(NamedKey::Enter) => {
                    self.commit_motion_edit();
                    return true;
                }
                Key::Named(NamedKey::Escape) => {
                    self.state.settings.motion_edit = None;
                    self.invalidate();
                    return true;
                }
                Key::Named(NamedKey::Tab) => {
                    self.commit_motion_edit();
                    let n = crate::motion::TUNING_PARAMS.len();
                    let next = if shift {
                        (idx + n - 1) % n
                    } else {
                        (idx + 1) % n
                    };
                    self.motion_edit_start(next);
                    return true;
                }
                Key::Named(NamedKey::ArrowUp) if !ctrl && !alt && !shift => {
                    self.motion_param_step(idx, 1);
                    self.motion_edit_start(idx);
                    return true;
                }
                Key::Named(NamedKey::ArrowDown) if !ctrl && !alt && !shift => {
                    self.motion_param_step(idx, -1);
                    self.motion_edit_start(idx);
                    return true;
                }
                _ => {
                    if let Some((idx, ref mut buf, ref mut cur, ref mut anc)) =
                        self.state.settings.motion_edit
                    {
                        let outcome =
                            crate::line_edit::handle_key(buf, cur, anc, key, ctrl, alt, shift);
                        if outcome == crate::line_edit::KeyOutcome::Changed
                            && let Some(v) = crate::motion::parse_tuning_input(buf)
                        {
                            crate::motion::tuning_set(idx, v);
                        }
                    }
                    self.invalidate();
                    return true;
                }
            }
        }
        let st = &mut self.state.settings;
        if let Key::Character(c) = key
            && ctrl
            && !alt
            && !shift
            && c.eq_ignore_ascii_case("f")
        {
            st.finding = true;
            crate::line_edit::select_all(&st.find, &mut st.find_cursor, &mut st.find_anchor);
            self.invalidate();
            return true;
        }
        if !st.finding {
            return false;
        }
        match key {
            Key::Named(NamedKey::Enter) => st.finding = false,
            Key::Named(NamedKey::Escape) => {
                st.finding = false;
                if !st.find.is_empty() {
                    st.find.clear();
                    st.find_cursor = 0;
                    st.find_anchor = None;
                    st.scroll = 0.0;
                }
            }
            _ => {
                let outcome = crate::line_edit::handle_key(
                    &mut st.find,
                    &mut st.find_cursor,
                    &mut st.find_anchor,
                    key,
                    ctrl,
                    alt,
                    shift,
                );
                if outcome == crate::line_edit::KeyOutcome::Changed {
                    st.scroll = 0.0;
                }
            }
        }
        self.invalidate();
        true
    }

    /// Starts dragging a live smooth/animation tuning slider in Settings ▸ Appearance.
    pub fn motion_slider_press(&mut self, idx: usize, x: f32, w: f32) {
        self.state.settings.motion_edit = None;
        self.motion_slider_drag(idx, x, w);
        self.drag = Some(crate::app::Drag::MotionSlider { idx, x, w });
    }

    /// Updates a live smooth/animation tuning parameter while dragging its slider track.
    pub fn motion_slider_drag(&mut self, idx: usize, x: f32, w: f32) {
        let Some(p) = crate::motion::TUNING_PARAMS.get(idx) else {
            return;
        };
        let at = ((self.mouse.0 - x) / w.max(1.0)).clamp(0.0, 1.0);
        let raw = p.min + at * (p.max - p.min);
        let snapped = (raw / p.step).round() * p.step;
        let v = crate::motion::tuning_set(idx, snapped);
        self.hint = Cow::Owned(format!(
            "{}: {}",
            p.label,
            crate::motion::tuning_format(idx, v)
        ));
        self.invalidate();
    }

    /// Steps a live smooth/animation tuning parameter by `notches` (wheel or `-`/`+` button).
    pub fn motion_param_step(&mut self, idx: usize, notches: i32) {
        let Some(p) = crate::motion::TUNING_PARAMS.get(idx) else {
            return;
        };
        let v = crate::motion::tuning_step(idx, notches);
        let msg = format!("{}: {}", p.label, crate::motion::tuning_format(idx, v));
        self.state.settings.feedback = Some(msg.clone());
        self.hint = Cow::Owned(msg);
        self.invalidate();
    }

    /// Opens controlled keyboard editing for smooth-tuning parameter `idx` (selects all text for instant typing).
    pub fn motion_edit_start(&mut self, idx: usize) {
        if idx >= crate::motion::TUNING_PARAMS.len() {
            return;
        }
        let text = crate::motion::tuning_format_num(idx, crate::motion::tuning_get(idx));
        let len = crate::line_edit::char_len(&text);
        self.state.settings.finding = false;
        self.state.settings.motion_edit = Some((idx, text, len, (len > 0).then_some(0)));
        self.invalidate();
    }

    /// Commits the active controlled smooth-tuning input box, clamping to valid range and saving to `settings.toml`.
    pub fn commit_motion_edit(&mut self) {
        let Some((idx, buf, _, _)) = self.state.settings.motion_edit.take() else {
            return;
        };
        let Some(p) = crate::motion::TUNING_PARAMS.get(idx) else {
            return;
        };
        if let Some(v) = crate::motion::parse_tuning_input(&buf) {
            let applied = crate::motion::tuning_set(idx, v);
            let msg = format!(
                "{}: {} (applied live)",
                p.label,
                crate::motion::tuning_format(idx, applied)
            );
            self.state.settings.feedback = Some(msg.clone());
            self.state.message = Some(msg);
        } else {
            self.state.settings.feedback = Some(format!(
                "{}: enter a value between {} and {}",
                p.label,
                crate::motion::tuning_format_num(idx, p.min),
                crate::motion::tuning_format_num(idx, p.max),
            ));
        }
        self.invalidate();
    }

    /// Resets all live smooth & animation tuning parameters to factory defaults immediately.
    pub fn reset_motion_defaults(&mut self) {
        self.state.settings.motion_edit = None;
        crate::motion::tuning_reset_all();
        let msg = "Smooth & animation parameters reset to defaults (applied live)".to_string();
        self.state.settings.feedback = Some(msg.clone());
        self.state.message = Some(msg);
        self.invalidate();
    }

    /// Opens the file picker to import a `.toml` settings file and apply it live.
    pub(in crate::app) fn import_toml_dialog(&mut self) {
        let dir = paths::user_dir();
        let dlg = crate::filedlg::FileDlg::new(
            crate::filedlg::Mode::Open,
            "Import settings (TOML)",
            "settings_toml",
            crate::dialog::Then::SettingsImport,
        )
        .filter("TOML settings", &["toml"])
        .start(dir.as_deref());
        self.file_dialog(dlg);
    }

    /// Opens the save dialog to export all current settings and smooth parameters to a `.toml` file.
    pub(in crate::app) fn export_toml_dialog(&mut self) {
        let dir = paths::user_dir();
        let dlg = crate::filedlg::FileDlg::new(
            crate::filedlg::Mode::Save,
            "Export settings (TOML)",
            "settings_toml",
            crate::dialog::Then::SettingsExport,
        )
        .filter("TOML settings", &["toml"])
        .start(dir.as_deref())
        .name("haze-settings.toml");
        self.file_dialog(dlg);
    }

    /// Reads a `.toml` settings file, persists it into `settings.toml`, and applies all values live to the UI.
    pub(in crate::app) fn import_settings_toml(&mut self, path: std::path::PathBuf) {
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                let msg = format!("Could not read {}: {e}", path.display());
                self.state.settings.feedback = Some(msg.clone());
                self.state.message = Some(msg);
                return;
            }
        };
        let (text, warnings) = crate::shortcuts::bindings::Bindings::validate_import(&text);
        let count = crate::settings_file::import_toml(&text);
        if count == 0 {
            let mut msg = format!("No valid settings found in {}", path.display());
            if let Some(warning) = warnings.first() {
                msg.push_str(&format!(" · {warning}"));
            }
            self.state.settings.feedback = Some(msg.clone());
            self.state.message = Some(msg);
            return;
        }
        // Reload all live caches & UI state immediately without restart.
        crate::shortcuts::bindings::Bindings::migrate_legacy(&crate::settings_file::store());
        self.state.settings.bindings =
            crate::shortcuts::bindings::Bindings::load(&crate::settings_file::store());
        crate::motion::tuning_reload();
        crate::anim::set_level(crate::anim::load());
        let snap = crate::snap::load();
        self.state.global_snap = snap.global;
        self.state.piano.snap = snap.piano;
        self.state.playlist.snap = snap.playlist;
        self.state.browser_w = crate::browser::load_width();
        self.state.browser_opts = crate::browser::load_opts();
        crate::mix_threads::apply(&self.state.session.settings);
        self.state.settings.motion_edit = None;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let mut msg = format!("Imported {count} settings from {name} (applied live)");
        if let Some(warning) = warnings.first() {
            msg.push_str(&format!(" · {warning}"));
        }
        self.state.settings.feedback = Some(msg.clone());
        self.state.message = Some(msg);
        self.invalidate();
    }

    /// Materializes current smooth tuning and writes a full `.toml` snapshot to `path`.
    pub(in crate::app) fn export_settings_toml(&mut self, mut path: std::path::PathBuf) {
        if path.extension().is_none() {
            path.set_extension("toml");
        }
        crate::motion::tuning_ensure_saved();
        let content = crate::settings_file::export_toml();
        match std::fs::write(&path, content) {
            Ok(()) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let msg = format!("Exported settings to {name}");
                self.state.settings.feedback = Some(msg.clone());
                self.state.message = Some(msg);
            }
            Err(e) => {
                let msg = format!("Could not export {}: {e}", path.display());
                self.state.settings.feedback = Some(msg.clone());
                self.state.message = Some(msg);
            }
        }
        self.invalidate();
    }

    /// The automation target, name and current value of a control, for "Create automation clip" (Â§8).
    pub fn automation_target(&self, a: &Action) -> Option<(u32, String, f64)> {
        use model::target;
        let s = &self.state;
        let chan = |row: usize| s.session.project.channels.get(row);
        let chan_name = |row: usize| {
            chan(row)
                .and_then(|c| c.name.clone())
                .unwrap_or_else(|| format!("Channel {}", row + 1))
        };
        let mix_name = |t: u16| {
            s.session
                .project
                .mixer
                .iter()
                .find(|m| m.index == t)
                .and_then(|m| m.name.clone())
                .unwrap_or_else(|| {
                    if t == 0 {
                        "Master".into()
                    } else {
                        format!("Bus {t}")
                    }
                })
        };
        Some(match *a {
            Action::Knob(crate::knobs::KnobId::ChanVol(row)) => (
                target::channel(chan(row)?.index, target::CHANNEL_VOLUME),
                format!("{} - Channel volume", chan_name(row)),
                chan(row)?.volume,
            ),
            Action::Knob(crate::knobs::KnobId::ChanPan(row)) => (
                target::channel(chan(row)?.index, target::CHANNEL_PAN),
                format!("{} - Channel panning", chan_name(row)),
                0.5 + chan(row)?.pan / 2.0,
            ),
            Action::Knob(crate::knobs::KnobId::MixPan(t)) => {
                let pan = s
                    .session
                    .project
                    .mixer
                    .iter()
                    .find(|m| m.index == t)
                    .and_then(|m| m.pan)
                    .unwrap_or(0.0);
                (
                    target::mixer(t, target::MIXER_PAN),
                    format!("{} - Pan", mix_name(t)),
                    0.5 + pan / 2.0,
                )
            }
            // The stereo separation knob, a send level knob and an effect slot's mix knob, named as the original names
            // their clips ("Delay - Stereo separation", "Delay - To Master", "Fruity delay bank (Delay) - Mix level",
            // an empty slot's "Slot 2 (Insert 17) - Mix level": `init::name`); a new clip stores the knob's level (spec:
            // flp/events/automation.md "Targets", measured 2026-11-21).
            Action::Knob(
                k @ (crate::knobs::KnobId::MixSep(t)
                | crate::knobs::KnobId::Send(t, _)
                | crate::knobs::KnobId::SlotMix(t, _)),
            ) => {
                crate::mixer::track(&s.session, t)?;
                let tgt = match k {
                    crate::knobs::KnobId::Send(_, d) => target::send(t, d),
                    crate::knobs::KnobId::SlotMix(_, slot) => {
                        target::slot(t, slot, target::SLOT_MIX)
                    }
                    _ => target::mixer(t, target::MIXER_SEPARATION),
                };
                (tgt, crate::init_ui::name(s, tgt), f64::from(s.knob(k)))
            }
            // The toolbar's master pitch knob, "Master pitch" at its level (0 cents = 0.5). The main volume knob has no
            // automation in the original (its menu is Reset, Copy value, Paste value, Type in value...).
            Action::Knob(k @ crate::knobs::KnobId::MasterPitch) => (
                target::MAIN_PITCH,
                "Master pitch".into(),
                f64::from(s.knob(k)),
            ),
            Action::Fader(t) => {
                let v = s
                    .session
                    .project
                    .mixer
                    .iter()
                    .find(|m| m.index == t)
                    .and_then(|m| m.volume)
                    .unwrap_or(0.8);
                (
                    target::mixer(t, target::MIXER_VOLUME),
                    format!("{} - Volume", mix_name(t)),
                    v,
                )
            }
            Action::Tempo => (
                target::TEMPO,
                "Tempo".into(),
                crate::playlist::tempo_value(s.tempo()),
            ),
            // The channel rack's swing knob, mixer box and LED, named as the original names their clips (spec:
            // ui/channel-rack.md Â§19, measured 2026-11-02); a new clip stores the knob's level, the track over 500
            // (Insert 2 â†’ 0.004) and 1 for a channel that is on.
            Action::Knob(crate::knobs::KnobId::Swing) => (
                target::MAIN_SWING,
                "Main swing".into(),
                f64::from(s.knob(crate::knobs::KnobId::Swing)),
            ),
            Action::RackMixer(row) => (
                target::channel(chan(row)?.index, target::CHANNEL_MIXER_TRACK),
                format!("{} - Target mixer track", chan_name(row)),
                target::mixer_track_level(chan(row)?.mixer_track),
            ),
            Action::ChannelEnable(row) => (
                target::channel(chan(row)?.index, target::CHANNEL_ON),
                format!("{} - Mute / solo", chan_name(row)),
                if chan(row)?.enabled { 1.0 } else { 0.0 },
            ),
            Action::Knob(k @ crate::knobs::KnobId::Eq(t, b, f)) => {
                s.session.project.mixer.iter().find(|m| m.index == t)?;
                let param = [target::EQ_GAIN, target::EQ_FREQ, target::EQ_WIDTH]
                    [usize::from(f.min(2))]
                    + b.min(2);
                let text = s.knob_text(k);
                let label = text.split_once(':').map_or(text.as_str(), |(a, _)| a);
                (
                    target::mixer(t, param),
                    format!("{} - {label}", mix_name(t)),
                    f64::from(s.knob(k)),
                )
            }
            _ => return None,
        })
    }
}
