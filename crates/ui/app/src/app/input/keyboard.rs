// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

/// Each physical typing key owns its live voice, even when two keys snap to the same pitch.
fn typing_voice(code: KeyCode) -> u64 {
    crate::midi_notes::WINDOW_TOKEN | code as u64
}

impl App {
    /// SONG mode, a press or drag in the piano roll's ruler at pattern tick `t`: when the playlist plays this pattern
    /// there, the song position moves to that place, as a click in the playlist ruler would (the clip under the
    /// current position first, else the next one, else the first). A playing song plays on from there (on release
    /// when dragging); a paused one stops there, so Play resumes from that point. False: the pattern does not play
    /// that tick anywhere in the song.
    pub(in crate::app) fn piano_song_seek(&mut self, t: u32, press: bool) -> bool {
        let tp = &self.state.session.transport;
        let near = if tp.playing() && tp.song() {
            tp.tick() as u32
        } else {
            self.state.session.song_pos
        };
        let Some(at) = piano::song_tick_of(&self.state.session, t, near) else {
            return false;
        };
        if press && tp.playing() && tp.song() && tp.paused() {
            tp.stop();
        }
        self.set_song_pos(at, press);
        true
    }

    /// Shift with the digit key `d` (the key in the number row, on any layout): the physical key when it is known, else
    /// the character it types on a US layout.
    pub fn shift_digit(&self, key: &crate::keys::Key, d: u8) -> bool {
        use crate::keys::{Key, KeyCode::*};
        const ROW: [crate::keys::KeyCode; 10] = [
            Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
        ];
        const US: [&str; 10] = [")", "!", "@", "#", "$", "%", "^", "&", "*", "("];
        let d = usize::from(d.min(9));
        match self.code {
            Some(code) => code == ROW[d],
            None => matches!(key, Key::Character(c) if c == US[d] || c.as_str() == d.to_string()),
        }
    }

    /// Whether `key` is digit `d` of the digit row by its place, whatever the layout types there (AZERTY's unshifted
    /// row, Alt held); the typed character where the place is not known.
    pub fn digit_key(&self, key: &crate::keys::Key, d: u8) -> bool {
        use crate::keys::{Key, KeyCode::*};
        const ROW: [crate::keys::KeyCode; 10] = [
            Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
        ];
        let d = usize::from(d.min(9));
        match self.code {
            Some(code) => code == ROW[d],
            None => matches!(key, Key::Character(c) if c.as_str() == d.to_string()),
        }
    }

    /// Play one note of channel `channel` (Note::channel) once (also while playing or paused).
    /// Typing keyboard switch (toolbar, Options menu, Ctrl+T); turning it off releases held notes.
    pub fn toggle_typing(&mut self) {
        let s = &mut self.state;
        if let Some(i) = s.toggles.iter().position(|t| *t == "typing") {
            s.toggles.remove(i);
            self.typing_release_all();
        } else {
            s.toggles.push("typing");
        }
        self.invalidate();
    }

    pub fn typing_on(&self) -> bool {
        self.state.toggles.contains(&"typing")
    }

    /// A physical key went down or up. Returns true when the typing keyboard took it (a note key or
    /// the octave keys while the switch is on, or the release of a held note); the caller then
    /// skips the normal shortcut handling. Spec: ui/typing-keyboard.md.
    pub fn typing_key(&mut self, code: KeyCode, pressed: bool, ctrl: bool, alt: bool) -> bool {
        if self.typing_blocked.contains(&code) {
            if !pressed {
                self.typing_blocked.retain(|&k| k != code);
            }
            return true;
        }
        if pressed {
            if !crate::focus::allows_typing_midi(self) {
                return false;
            }
            // An editor may want shortcuts without editing text. In that case the
            // computer piano still owns its note keys. Releases always pass through.
            if self.focused_hosted_text() {
                return false;
            }
        }
        if !pressed {
            if let Some(i) = self.perf_typed.iter().position(|h| h.0 == code) {
                let (_, note) = self.perf_typed.remove(i);
                self.perform_note(note, TYPING_VELOCITY, false);
                return true;
            }
            let Some(i) = self.typing_held.iter().position(|h| h.0 == code) else {
                return false;
            };
            let (_, row, key) = self.typing_held.remove(i);
            self.state
                .session
                .live(crate::session::Live::NoteOffTagged {
                    row,
                    key,
                    token: typing_voice(code),
                });
            self.typing_lit_changed();
            self.step_edit_up(crate::step_edit_ui::typing(code));
            return true;
        }
        // Ctrl / Alt / Shift combinations stay shortcuts (Shift+D, Shift+Q in the piano roll).
        if !self.typing_on() || ctrl || alt || self.shift {
            return false;
        }
        if matches!(code, KeyCode::NumpadAdd | KeyCode::NumpadSubtract) {
            let d = if code == KeyCode::NumpadAdd { 1 } else { -1 };
            self.typing_octave = (self.typing_octave + d).clamp(-4, 5);
            self.state.message = Some(format!("Computer keyboard octave {:+}", self.typing_octave));
            self.invalidate();
            return true;
        }
        // Performance mode (spec: ui/performance-mode.md §3): its layout's keys launch the zone's slots as the
        // Performance mode MIDI channel's notes do, and play no note; the other note keys do nothing.
        if crate::perform_ui::zone(&self.state).is_some() {
            if let Some(note) = crate::perform_ui::typing_note(code) {
                if !self.perf_typed.iter().any(|h| h.0 == code) {
                    self.perf_typed.push((code, note));
                    self.perform_note(note, TYPING_VELOCITY, true);
                }
                return true;
            }
            if typing_semitone(code).is_some() {
                return true;
            }
        }
        let Some(semi) = typing_semitone(code) else {
            return false;
        };
        if self.typing_held.iter().any(|h| h.0 == code) {
            return true; // auto-repeat
        }
        // Snap incoming MIDI ▸ Typing to piano keyboard puts the note on the scale (spec: ui/piano-scale-snap.md §4).
        let key = crate::scale_snap::typed(&self.state, 48 + semi + 12 * self.typing_octave);
        // A channel locked to the computer keyboard takes its notes (spec: ui/channel-rack.md §18 Receive notes from).
        let row = self
            .state
            .rack
            .note_row(crate::rack::NoteSrc::Typing, self.typing_channel());
        if !(0..=127).contains(&key) || row >= self.state.session.project.channels.len() {
            return true;
        }
        self.locked_hint(crate::rack::NoteSrc::Typing, row);
        self.sync_live();
        let key = key as u16;
        self.state.session.live(crate::session::Live::NoteOnTagged {
            row,
            key,
            velocity: TYPING_VELOCITY,
            midi: 0,
            token: typing_voice(code),
        });
        self.typing_held.push((code, row, key));
        self.step_edit_down(crate::step_edit_ui::typing(code), key, TYPING_VELOCITY);
        self.typing_lit_changed();
        self.key_tap(); // spec: ui/tempo-tapper.md §8
        true
    }

    /// A focused channel editor receives the computer piano even when another rack row was selected.
    /// Mixer effects have separate keys and leave the rack selection as the target.
    fn typing_channel(&self) -> usize {
        if self.state.surface.is_none()
            && (self.pointer_keyboard_target().is_some() || !self.state.no_focus)
            && let Some(Win::Hosted(row)) = self.keyboard_window()
            && self
                .state
                .session
                .project
                .channels
                .get(row)
                .is_some_and(|channel| {
                    matches!(
                        channel.kind,
                        ChannelKind::Plugin | ChannelKind::Sampler | ChannelKind::Layer
                    )
                })
        {
            return row;
        }
        self.state.selected_channel
    }

    /// A note of `src` plays its locked channel `row` while another one is focused: the hint bar says so, as the
    /// original's did ("808 Clap (Locked:Typing keyboard)", measured 2026-10-30).
    pub fn locked_hint(&mut self, src: crate::rack::NoteSrc, row: usize) {
        if row == self.state.selected_channel {
            return;
        }
        let Some(c) = self.state.session.project.channels.get(row) else {
            return;
        };
        let name = c
            .name
            .clone()
            .unwrap_or_else(|| format!("Channel {}", c.index + 1));
        self.state.message = Some(format!("{name} (locked to {})", src.label().to_lowercase()));
        self.invalidate();
    }

    /// Release every held typing-keyboard note and the piano-roll key held with the mouse (focus lost, switch off,
    /// rows renumbered): no hanging notes.
    pub fn typing_release_all(&mut self) {
        self.step_chord.clear();
        if let Some((row, key, _)) = self.mouse_note.take() {
            self.preview_note_off(row, key);
        }
        self.scrub_release();
        for (_, note) in std::mem::take(&mut self.perf_typed) {
            self.perform_note(note, TYPING_VELOCITY, false);
        }
        if self.typing_held.is_empty() {
            return;
        }
        for (code, row, key) in std::mem::take(&mut self.typing_held) {
            self.state
                .session
                .live(crate::session::Live::NoteOffTagged {
                    row,
                    key,
                    token: typing_voice(code),
                });
        }
        self.typing_lit_changed();
    }

    /// Held typing-keyboard keys and MIDI notes light on the piano roll's keyboard (§4).
    pub fn typing_lit_changed(&mut self) {
        let channels = &self.state.session.project.channels;
        let midi = self.state.session.midi_play.lit().chain(
            self.state
                .touch
                .held
                .map(|(key, row)| (row, u16::from(key))),
        );
        self.state.piano.typed = self
            .typing_held
            .iter()
            .map(|&(_, row, key)| (row, key))
            .chain(midi)
            .filter_map(|(row, key)| Some((channels.get(row)?.index, i32::from(key))))
            .collect();
        // Show detected MIDI chords near the status bar (spec: ui/toolbar-menu.md §8): the held keys' chord.
        let keys: Vec<i32> = self.state.piano.typed.iter().map(|&(_, k)| k).collect();
        let chord = crate::chord_stamp::name_of_keys(&keys);
        if chord != self.state.chord_held {
            self.state.chord_held = chord;
            if self.state.toolbar.chords {
                self.invalidate();
            }
        }
        match self.piano_grid {
            Some(g) => self.damage_rect(Rect::new(g.x - 73.0, g.y, 73.0, g.h)),
            None => self.invalidate(),
        }
    }

    /// Arrow keys in the piano roll (§9): Left/Right scroll; Shift+arrows move the selection (or
    /// every note) one snap unit (a tick without one, spec: ui/piano-snap.md §6) / semitone; Ctrl+Up/Down
    /// and Alt+Up/Down transpose an octave (±12 semitones); Alt+Left/Right move a tick; Ctrl+Shift+Left/Right
    /// rotate them; Left/Right alone scroll a bar.
    pub(in crate::app) fn piano_arrow(&mut self, k: crate::keys::NamedKey, ctrl: bool, alt: bool) {
        use crate::keys::NamedKey::*;
        let step = i64::from(crate::piano_snap::unit(&self.state).unwrap_or(1));
        let left = k == ArrowLeft;
        let (dt, dk) = match (k, ctrl, self.shift, alt) {
            (ArrowLeft | ArrowRight, true, true, false) => {
                let idx = piano::targets(&self.state);
                if piano::rotate(&mut self.state, &idx, if left { -step } else { step }) {
                    self.state.session.dirty = true;
                }
                return;
            }
            (ArrowLeft | ArrowRight, false, false, true) => (if left { -1 } else { 1 }, 0),
            (ArrowUp, false, false, true) => (0, 12),
            (ArrowDown, false, false, true) => (0, -12),
            (_, _, _, true)
            | (ArrowUp | ArrowDown, true, true, _)
            | (ArrowLeft | ArrowRight, true, false, _) => return,
            (ArrowUp, true, false, _) => (0, 12),
            (ArrowDown, true, false, _) => (0, -12),
            (ArrowLeft, false, true, _) => (-step, 0),
            (ArrowRight, false, true, _) => (step, 0),
            (ArrowUp, false, true, _) => (0, 1),
            (ArrowDown, false, true, _) => (0, -1),
            (ArrowLeft | ArrowRight, false, false, _) => {
                let Some(g) = self.piano_geom() else { return };
                let d = if left { -1.0 } else { 1.0 };
                let s = &mut self.state;
                s.piano.scroll_x = (s.piano.scroll_x + d * g.bar as f32).max(0.0);
                return;
            }
            _ => return,
        };
        let idx = piano::targets(&self.state);
        if piano::shift(&mut self.state, &idx, dt, dk) {
            self.state.session.dirty = true;
        }
    }

    /// The piano roll gets the editing keys: it is shown, no menu, popup, Settings or playlist text box is open,
    /// and (unless its own detached surface has focus) neither the channel rack, mixer, events editor nor playlist
    /// is in front of it (`App::key` asks those first).
    pub(crate) fn piano_keys(&self) -> bool {
        let s = &self.state;
        if self.pointer_keyboard_target().is_some() {
            return self.keyboard_window() == Some(Win::PianoRoll)
                && s.menu_open.is_none()
                && !self.settings_has_keyboard()
                && s.playlist.edit.is_none()
                && s.playlist.popup.is_none()
                && s.rack.fill.is_none();
        }
        s.shown(Win::PianoRoll)
            && s.menu_open.is_none()
            && !s.settings.open
            && s.playlist.edit.is_none()
            && s.playlist.popup.is_none()
            && s.rack.fill.is_none()
            && (s.surface == Some(Win::PianoRoll)
                || (!matches!(
                    s.z.last(),
                    Some(Win::ChannelRack | Win::Mixer | Win::Events)
                ) && !self.pl_focus()))
    }
}

/// Pattern menu shortcuts (`Shift+Alt+P` opens in project browser; `Ctrl+Shift+P` is reserved for Command Palette).
pub(in crate::app) fn pattern_shortcut(
    key: &crate::keys::Key,
    ctrl: bool,
    alt: bool,
    shift: bool,
) -> Option<crate::patterns::Cmd> {
    use crate::patterns::Cmd;
    use crate::keys::{Key, NamedKey};
    let k = match key {
        // spec: ui/browser-commands.md §4 (moved to Shift+Alt+P to free Ctrl+Shift+P for Command Palette)
        Key::Character(c) if alt && shift && !ctrl && c.eq_ignore_ascii_case("p") => {
            return Some(Cmd::OpenInBrowser);
        }
        Key::Character(c) if ctrl && shift && !alt && c.eq_ignore_ascii_case("c") => {
            return Some(Cmd::Clone);
        }
        Key::Named(k) => k,
        _ => return None,
    };
    Some(match (k, ctrl, shift) {
        (NamedKey::F4, false, true) => Cmd::FindFirst,
        (NamedKey::F4, false, false) => Cmd::FindNext,
        (NamedKey::F4, true, false) => Cmd::FindNextNoName,
        (NamedKey::F2, false, false) => Cmd::Rename,
        (NamedKey::Insert, true, true) => Cmd::InsertOne,
        (NamedKey::Delete, true, true) => Cmd::Delete,
        (NamedKey::ArrowUp, true, true) => Cmd::MoveUp,
        (NamedKey::ArrowDown, true, true) => Cmd::MoveDown,
        _ => return None,
    })
}

/// Typing keyboard velocity (fixed, spec: ui/typing-keyboard.md).
pub(in crate::app) const TYPING_VELOCITY: u8 = 100;

/// Semitone above the lower tier's first C (C4) for a physical key (spec: ui/typing-keyboard.md).
pub(in crate::app) fn typing_semitone(code: KeyCode) -> Option<i32> {
    use KeyCode::*;
    Some(match code {
        // Lower tier: white keys on the bottom row, black keys on the row above.
        KeyZ => 0,
        KeyS => 1,
        KeyX => 2,
        KeyD => 3,
        KeyC => 4,
        KeyV => 5,
        KeyG => 6,
        KeyB => 7,
        KeyH => 8,
        KeyN => 9,
        KeyJ => 10,
        KeyM => 11,
        Comma => 12,
        KeyL => 13,
        Period => 14,
        Semicolon => 15,
        Slash => 16,
        // Upper tier, one octave up.
        KeyQ => 12,
        Digit2 => 13,
        KeyW => 14,
        Digit3 => 15,
        KeyE => 16,
        KeyR => 17,
        Digit5 => 18,
        KeyT => 19,
        Digit6 => 20,
        KeyY => 21,
        Digit7 => 22,
        KeyU => 23,
        KeyI => 24,
        Digit9 => 25,
        KeyO => 26,
        Digit0 => 27,
        KeyP => 28,
        BracketLeft => 29,
        Equal => 30,
        BracketRight => 31,
        _ => return None,
    })
}
