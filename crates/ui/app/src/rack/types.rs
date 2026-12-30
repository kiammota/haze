// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Options > Auto resize (§17).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutoResize {
    Off,
    #[default]
    Min,
    Max,
}

/// Graph editor tabs (§14).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    Note,
    #[default]
    Vel,
    Rel,
    Fine,
    Pan,
    X,
    Y,
    Shift,
    Rep,
}

impl Tab {
    pub const ALL: [Tab; 9] = [
        Tab::Note,
        Tab::Vel,
        Tab::Rel,
        Tab::Fine,
        Tab::Pan,
        Tab::X,
        Tab::Y,
        Tab::Shift,
        Tab::Rep,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Note => "Note",
            Tab::Vel => "Vel",
            Tab::Rel => "Rel",
            Tab::Fine => "Fine",
            Tab::Pan => "Pan",
            Tab::X => "X",
            Tab::Y => "Y",
            Tab::Shift => "Shift",
            Tab::Rep => "Rep",
        }
    }

    /// Bar / label colour (§14, approximate).
    pub fn color(self) -> u32 {
        match self {
            Tab::Note => 0x5fd07a,
            Tab::Vel => 0x40c0e0,
            Tab::Rel => 0x30c070,
            Tab::Fine => 0xe05050,
            Tab::Pan => 0xb070e0,
            Tab::X => 0x70d060,
            Tab::Y => 0xe0d050,
            Tab::Shift => 0xf06040,
            Tab::Rep => 0xf0a040,
        }
    }

    /// Drawn as a line from the centre instead of a bar from the bottom.
    pub fn centred(self) -> bool {
        matches!(self, Tab::Fine | Tab::Pan)
    }

    /// The note's value as 0..1.
    pub fn get(self, n: &Note, per_step: u32) -> f32 {
        let f = |v: u8, max: f32| f32::from(v) / max;
        match self {
            Tab::Note => (f32::from(n.key.clamp(KEY_LO, KEY_HI) - KEY_LO)
                / f32::from(KEY_HI - KEY_LO))
            .clamp(0.0, 1.0),
            Tab::Vel => f(n.velocity, 128.0),
            Tab::Rel => f(n.release, 128.0),
            Tab::Fine => f(n.fine_pitch, 240.0),
            Tab::Pan => f(n.pan, 128.0),
            Tab::X => f(n.mod_x, 255.0),
            Tab::Y => f(n.mod_y, 255.0),
            Tab::Shift => (n.position % per_step.max(1)) as f32 / per_step.max(1) as f32,
            Tab::Rep => f(n.repeat, f32::from(Note::MAX_REPEAT)),
        }
        .clamp(0.0, 1.0)
    }

    /// Set the note's value from 0..1.
    pub fn set(self, n: &mut Note, v: f32, per_step: u32) {
        let v = v.clamp(0.0, 1.0);
        let b = |max: f32| (v * max).round() as u8;
        match self {
            Tab::Note => n.key = KEY_LO + (v * f32::from(KEY_HI - KEY_LO)).round() as u16,
            Tab::Vel => n.velocity = b(128.0),
            Tab::Rel => n.release = b(128.0),
            Tab::Fine => n.fine_pitch = b(240.0),
            Tab::Pan => n.pan = b(128.0),
            Tab::X => n.mod_x = b(255.0),
            Tab::Y => n.mod_y = b(255.0),
            Tab::Shift => {
                let ps = per_step.max(1);
                n.position =
                    n.position / ps * ps + ((v * (ps - 1) as f32).round() as u32).min(ps - 1);
            }
            Tab::Rep => n.repeat = b(f32::from(Note::MAX_REPEAT)),
        }
    }

    /// Hint text ("Velocity 39%").
    pub fn text(self, n: &Note, per_step: u32) -> String {
        let v = self.get(n, per_step);
        let pct = |v: f32| format!("{:.0}%", v * 100.0);
        match self {
            Tab::Note => format!("Note {}", key_name(n.key)),
            Tab::Vel => format!("Velocity {}", pct(v)),
            Tab::Rel => format!("Release {}", pct(v)),
            Tab::Fine => format!(
                "Fine pitch {:+.0} cents",
                (f32::from(n.fine_pitch) - 120.0) * 100.0 / 120.0
            ),
            Tab::Pan => format!(
                "Panning {}",
                crate::knobs::pan_text((f32::from(n.pan) - 64.0) / 64.0)
            ),
            Tab::X => format!("Mod A {}", pct(v)),
            Tab::Y => format!("Mod B {}", pct(v)),
            Tab::Shift => format!("Time shift {}", pct(v)),
            Tab::Rep => format!("Note repeat {}", n.repeat),
        }
    }
}

/// Sort keys of Options > Sort by (§17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Color,
    Name,
    Track,
    Type,
}

/// The rack's name boxes (they use the pattern name box, spec: ui/pattern-menu.md §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RBox {
    /// Rename (and colour) a channel (§13).
    Channel(usize),
    /// Group selected: name of the new filter group (§21).
    GroupSel,
    /// Filter menu "Add filter group".
    NewGroup,
    RenameGroup(usize),
    /// Transpose selected: semitones.
    Transpose,
    /// Set swing mix for selected ▸ Custom...: percent.
    SwingMix,
    /// Color selected ▸ All...: the palette, a swatch colours every selected channel.
    ColorSel,
    /// Channel button width ▸ Custom: the width in percent (Haze's design).
    NameWidth,
}

/// A live note source a channel can be locked to (§18 Receive notes from ▸).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteSrc {
    /// The computer keyboard's note keys (spec: ui/typing-keyboard.md).
    Typing,
    /// The Touch controller's pads and keys (spec: ui/touch-controller.md).
    Touch,
}

impl NoteSrc {
    pub const ALL: [NoteSrc; 2] = [NoteSrc::Typing, NoteSrc::Touch];

    /// The entry's label, also the hint's "locked to" name.
    pub fn label(self) -> &'static str {
        match self {
            NoteSrc::Typing => "Computer keyboard",
            NoteSrc::Touch => "Touch controller",
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Advanced fill (§22)

/// Fill type of the Advanced fill dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillType {
    Manual,
    Every,
    Euclid,
}

impl FillType {
    pub fn label(self) -> &'static str {
        match self {
            FillType::Manual => "Manual",
            FillType::Every => "Fill every",
            FillType::Euclid => "Euclidean",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FillDlg {
    pub row: usize,
    pub kind: FillType,
    /// Sequence length in steps.
    pub len: u32,
    /// Interval (Fill every) or step count (Euclidean).
    pub amount: u32,
    /// Rotation in steps (centre knob).
    pub rotate: u32,
    /// The sequence (one flag per step).
    pub steps: Vec<bool>,
    /// Top-left on screen.
    pub at: (f32, f32),
}

impl FillDlg {
    /// Recompute the sequence from the fill type (Manual keeps the edited steps).
    pub fn rebuild(&mut self) {
        let n = self.len.max(1) as usize;
        let base: Vec<bool> = match self.kind {
            FillType::Manual => {
                let mut v = self.steps.clone();
                v.resize(n, false);
                return self.steps = v;
            }
            FillType::Every => (0..n)
                .map(|i| i % self.amount.max(1) as usize == 0)
                .collect(),
            FillType::Euclid => euclid(n, (self.amount as usize).min(n)),
        };
        let r = self.rotate as usize % n;
        self.steps = (0..n).map(|i| base[(i + n - r) % n]).collect();
    }
}

// ---------------------------------------------------------------------------------------------------------
// Popup menus

/// Commands of the rack's popup menus.
#[derive(Debug, Clone, PartialEq)]
pub enum RCmd {
    // Channel menu (§18), on a row.
    PianoRoll(usize),
    Graph(usize),
    Rename(usize),
    ChangeColor(usize),
    RandomColor(usize),
    LoadSample(usize),
    /// Wrap instrument in container (the original's Patcherize; `App::wrap_channel`).
    Wrap(usize),
    /// Burn MIDI to ▸ Current pattern (false) / New pattern (true) (`App::burn_midi`).
    BurnMidi(usize, bool),
    Clone(usize),
    Delete(usize),
    /// Assign to new instrument track: the row's channel (the selected ones when it is selected) gets a playlist track
    /// of its own (spec: ui/channel-rack.md §18, `track_links::assign_instrument`).
    AssignInstrument(usize),
    Cut(usize),
    Copy(usize),
    Paste(usize),
    /// Ctrl+X / Ctrl+C / Ctrl+V: the selected channels' steps (§20).
    CutSel,
    CopySel,
    PasteSel,
    Fill(usize, u32),
    AdvancedFill(usize),
    Rotate(usize, i32),
    // LED menu (§10).
    Solo(usize),
    Lock(usize),
    // Knob menu (§19) and the mixer box.
    Reset(KnobId),
    CopyValue(KnobId),
    PasteValue(KnobId),
    /// Set... ▸ a value: the knob at that position (0..1).
    SetValue(KnobId, f32),
    /// The mixer box's and the LED's Value group (Haze's design): Copy value copies the box's position (0..1),
    /// Paste value sets it from the copied one, Set... ▸ sets a value in the box's unit (`typein::Target::RackTrack` /
    /// `RackLed`).
    CopyBox(crate::typein::Target),
    PasteBox(crate::typein::Target),
    SetBox(crate::typein::Target, f64),
    MixerReset(usize),
    AssignFree(usize),
    /// Outputs ▸ on a channel's plugin window menu: extra output `.1` of the plugin on row `.0` plays `.2` tracks after the
    /// channel's own, 0 for none (spec: audio/multi-output.md).
    Output(usize, usize, usize),
    /// Outputs ▸ Auto map outputs: each extra output to the next track after the channel's own.
    AutoMapOutputs(usize),
    /// Edit automation in piano roll (Haze's design): the piano roll on row `.0` with its event panel on the
    /// channel control lane `.1`.
    EventsInPiano(usize, crate::piano::Lane),
    // Display filter (§21).
    SetFilter(Filter),
    AddGroup,
    DeleteGroup,
    RenameGroup,
    // Pattern length (§7).
    SetLen(Option<u32>),
    // Loop button (§7).
    LoopType(u8),
    Burn(bool),
    // Options menu (§17).
    SelectUnused,
    Purge,
    CloneSel,
    DeleteSel,
    MoveSel(i32),
    Sort(SortBy),
    GroupSel,
    ColorGradient,
    ColorRandom,
    MuteSel(bool),
    TransposeSel,
    /// Set swing mix for selected ▸: a percent, or None for Custom... (a box).
    SwingSel(Option<u8>),
    /// Set truncate swing notes for selected ▸ Turn on (true) / Turn off.
    TruncSel(bool),
    /// Chokes itself on a channel's menu: its own cut group, or none.
    CutItself(usize),
    /// Create layer with selected channels: ADD ▸ Layer with the selection as its children.
    LayerSel,
    /// Color selected ▸ All...: the palette for every selected channel.
    ColorAll,
    AssignFreeSel,
    SelectMixerTracks,
    /// Change declicking for selected channels to ▸: declick mode 0..5 (spec: audio/declick.md).
    DeclickSel(u8),
    /// Switch all plugin editors to ▸: detached (true) or attached.
    DetachAll(bool),
    /// Set keyboard focus of all plugins to ▸: Enabled (true) or Disabled (`plugin_window::set_editor_keys`).
    EditorKeys(bool),
    /// Switch all (true) / selected audio clip channels to ▸: a stretch method as stored (event 215 int 27).
    StretchClips(bool, i32),
    ZipSel,
    UnzipAll,
    AutoResize(AutoResize),
    ResizeNow,
    NameWidth(u32),
    /// Channel button width ▸ Custom: a box for the percent (Haze's design; the original's entry shows the
    /// dragged width).
    NameWidthBox,
    SizeToFit,
    AlignLeft(bool),
    ShowMixer,
    Colorful,
    /// Tick or untick a check option of `LIVE_OPTS`.
    Opt(&'static str),
    /// Receive notes from ▸ a source (§18): the channel takes that source's notes, whichever channel is focused.
    ReceiveFrom(usize, NoteSrc),
    /// Receive notes from ▸ Unlock (§18): the channel's locks end; their sources play the focused channel again.
    Unlock(usize),
    /// Show waveform preview (§18): ticks or unticks the channel's waveform on its name button.
    WavePreview(usize),
    /// MIDI channel through (§18): ticks or unticks it on the channel.
    Through(usize),
    /// Restretch all (§17, Ctrl+Alt+R): stretched samples and audio clips fitted to the project tempo at once.
    Restretch,
}

/// Clicks in the Advanced fill dialog (§22).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillHit {
    Close,
    /// Fill type combo: Manual -> Fill every -> Euclidean.
    Type,
    Len(i32),
    Amount(i32),
    Rotate(i32),
    Dot(usize),
    Random,
    Reset,
    Accept,
    Inside,
}
