// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

impl App {
    /// Mixer slot work on the UI thread (`plugin_tick`): create / open / close / drop hosted effect instances.
    pub fn mixer_tick(&mut self) {
        self.mixer_requests();
        self.sync_containers();
    }

    pub(super) fn mixer_requests(&mut self) {
        if self.state.session.fx_requests.is_empty() {
            return;
        }
        let done = self.host(fx_requests_in);
        if let Some(index) = done.trying {
            let name = self
                .state
                .session
                .plugins
                .effects
                .get(index)
                .map(|a| a.desc.name.clone())
                .unwrap_or_default();
            let msg = format!("Trying {name} before its first load...");
            if self.state.message.as_deref() != Some(msg.as_str()) {
                self.state.message = Some(msg);
                self.invalidate();
            }
        }
        for (track, slot, toggle) in done.windows {
            if !(toggle
                && self.state.editor_host.close_if_open(
                    &mut self.state.session.plugins,
                    crate::plugins::fx_key(track, slot),
                ))
            {
                self.open_fx(track, slot);
            }
        }
    }

    /// Tesla on track `t`: the toolbar's audio editor button puts it on the master, as FL opens Edison there (spec:
    /// plugins/tesla/requests.md #5); the track menu's "Open audio editor" on that track. It shows the track's first
    /// Tesla, adding one when it has none; `new` (the button's right click) always adds one, in the first free slot.
    /// An added Tesla is an "Add effect" step, as FL's Edison is one ("insert effect plugin").
    pub fn audio_editor(&mut self, t: u16, new: bool) {
        if !new && let Some(k) = first_tesla(&self.state.session, t) {
            self.state
                .session
                .fx_requests
                .push(FxReq::Show { track: t, slot: k });
            return self.invalidate();
        }
        self.add_tesla(t, None);
    }

    /// Open audio editor and record: a Tesla on track `t` set up as an audio logger, as FL's quick load sets Edison
    /// (spec: plugins/tesla/README.md "Recording into Tesla from Haze"): records on the host's play, for 5
    /// minutes, appended, slaved to the transport, armed.
    pub fn audio_logger(&mut self, t: u16) {
        self.tesla_for_recording(t, |s| {
            s.rec.when = haze_wave::state::WHEN_ON_PLAY;
            s.rec.max = AUDIO_LOG_5_MINUTES;
            s.rec.append = true;
            s.rec.slave = true;
            s.rec.armed = true;
        });
    }

    /// A Tesla on track `t` to record into (spec: plugins/tesla/README.md "Recording into Tesla from Haze"):
    /// the track's first Tesla when it holds no sample, else a new one in the first free slot, so no audio or undo
    /// history is touched. `set` changes its state (the empty one is reloaded with it, a new one starts from it) and
    /// its window is shown. False when there is no Tesla to use (the message says why).
    pub fn tesla_for_recording(
        &mut self,
        t: u16,
        set: impl FnOnce(&mut haze_wave::state::Saved),
    ) -> bool {
        use haze_wave::state::{from_plugin_state, plugin_state, Saved};
        let empty = first_tesla(&self.state.session, t).and_then(|k| {
            let key = crate::plugins::fx_key(t, k);
            let saved = self
                .state
                .session
                .plugins
                .state(key)
                .and_then(|b| from_plugin_state(&b))
                .filter(|s| s.sample.is_empty())?;
            Some((k, key, saved))
        });
        let saved = match empty {
            Some((k, key, mut saved)) => {
                set(&mut saved);
                if self
                    .state
                    .session
                    .plugins
                    .set_state(key, &plugin_state(&saved))
                {
                    self.state.session.plugins.mark_edited(key);
                    self.state.session.mark_plugin_edited();
                    self.state
                        .session
                        .fx_requests
                        .push(FxReq::Show { track: t, slot: k });
                    changed(&mut self.state.session);
                    self.invalidate();
                    return true;
                }
                saved
            }
            None => {
                let mut saved = Saved::default();
                set(&mut saved);
                saved
            }
        };
        self.add_tesla(t, Some(plugin_state(&saved)))
    }

    /// A new Tesla in track `t`'s first free slot, starting from `state` when given; false (with a message) when
    /// Tesla is missing or the track is full.
    pub(super) fn add_tesla(&mut self, t: u16, state: Option<Vec<u8>>) -> bool {
        use crate::plugins::HAZE_WAVE;
        let s = &mut self.state;
        let Some(index) = s.session.plugins.effect_index(HAZE_WAVE) else {
            s.message = Some(format!("{HAZE_WAVE} is not available"));
            self.invalidate();
            return false;
        };
        let Some(k) = track(&s.session, t).and_then(|m| m.slots.iter().position(Option::is_none))
        else {
            s.message = Some("No free effect slot on this track".into());
            self.invalidate();
            return false;
        };
        forget_slot_ui(&mut s.session, t, k as u8);
        // One step, "Add effect", as FL's Edison is one ("insert effect plugin").
        let e = add_effect_on(s, t, k as u8, index, state);
        let ok = e.is_none();
        if let Some(e) = e {
            s.message = Some(e);
        }
        self.invalidate();
        ok
    }

    /// Remove all (audio editor) instances (spec: plugins/tesla/README.md "Recording into Tesla from Haze"):
    /// asks first, since removed slots can't be brought back yet; with none, says so.
    /// The External input question for track `t` (spec: audio/track-io.md §1.4), unless Remember my choice answered it.
    pub fn ask_external(&mut self, t: u16) {
        use crate::dialog::{spans, Answer, Kind, Msg, Then};
        // Settings ▸ Recording's External input question: Ask, Switch to External input only, Keep the record source.
        match crate::prefs::index(&crate::prefs::EXTERNAL_INPUT) {
            1 => external_only(&mut self.state, t),
            2 => {}
            _ => {
                let text = "You've selected an external input. Do you want to switch to External input only to avoid recording internal audio on this track?";
                let mut m = Msg::new(
                    Kind::Question,
                    "External input",
                    spans(&[text]),
                    &[Answer::Yes, Answer::No],
                    Then::ExtInput(t),
                );
                m.remember = Some((&crate::messages::EXT_INPUT, false));
                self.show_msg(m);
            }
        }
    }

    pub fn ask_remove_teslas(&mut self) -> Option<String> {
        let n = teslas(&self.state.session).len();
        if n == 0 {
            return Some("No audio editors in the mixer".into());
        }
        let (x, y) = self.mouse;
        let items = vec![
            PItem::head(remove_question(n)),
            PItem::new("Remove", Cmd::Mixer(MCmd::RemoveTeslasNow)),
            PItem::new("Cancel", Cmd::Nothing),
        ];
        self.state.playlist.popup = Some(Popup {
            x,
            y,
            items,
            sub: None,
            scroll: [0; 2],
        });
        self.invalidate();
        None
    }

    pub fn open_fx(&mut self, track: u16, slot: u8) {
        let key = crate::plugins::fx_key(track, slot);
        // A container: its list's window.
        if crate::edit::container::members(&self.state.session, track, slot).is_some() {
            crate::container_ui::show(&mut self.state, track, slot);
            return;
        }
        if !self.state.session.plugins.hosted.contains_key(&key) {
            let msg =
                "This slot's plugin is not hosted (failed to load or no Haze version of it yet)";
            self.state.message = Some(msg.into());
            self.state.notifications.warning("Plugin not hosted", msg);
            self.invalidate();
            return;
        }
        #[cfg(not(plugin_windows))]
        {
            let msg = crate::app::plugin_windows_off();
            self.state.message = Some(msg.clone());
            self.state
                .notifications
                .warning("Plugin windows disabled", msg);
            self.invalidate();
        }
        #[cfg(plugin_windows)]
        {
            if self.offer_plugin_reload(key) {
                return;
            }
            let info = fx_info(&self.state.session.project, key);
            match info.map(|i| {
                self.state
                    .editor_host
                    .open_window(&mut self.state.session.plugins, key, i)
            }) {
                Some(Ok(())) => {
                    self.state.raise(crate::app::Win::Hosted(key));
                    self.select_window_track(key);
                }
                Some(Err(e)) => {
                    let msg = format!("Plugin: {e}");
                    self.state.message = Some(msg.clone());
                    self.state.notifications.error("Plugin editor failed", msg);
                    self.invalidate();
                }
                None => {}
            }
        }
    }

    /// Auto select linked modules: opening or focusing plugin window `key` (a channel row or an `fx_key`) selects its
    /// mixer track as clicking that insert would, scrolled into view; a channel on the master selects the master
    /// (spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default template and Startup project").
    #[cfg_attr(not(plugin_windows), allow(dead_code))]
    pub fn select_window_track(&mut self, key: usize) {
        if !crate::prefs::check(&crate::prefs::AUTO_SELECT_LINKED) {
            return;
        }
        let s = &self.state;
        let track = match crate::plugins::fx_of(key) {
            Some((t, _)) => Some(t),
            None => s.session.project.channels.get(key).map(|c| c.mixer_track),
        };
        let Some(t) = track.filter(|t| s.session.project.mixer.iter().any(|m| m.index == *t))
        else {
            return;
        };
        select(&mut self.state, t, false);
        // The master and the docked strips are fixed; a middle one scrolls into the mixer's last painted view.
        let place = crate::views::mixer::docks(&self.state)
            .place(t)
            .filter(|&(p, _)| p == 1);
        if let (Some(bar), Some((_, left))) = (self.bar(crate::app::Scroll::MixerX), place) {
            let w = crate::views::mixer::strip_w(&self.state);
            let scroll = self.state.mixer_scroll;
            if left < scroll {
                self.scroll_set(crate::app::Scroll::MixerX, left);
            } else if left + w > scroll + bar.view {
                self.scroll_set(crate::app::Scroll::MixerX, left + w - bar.view);
            }
        }
        self.invalidate();
    }
}
