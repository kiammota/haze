// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub fn it(label: impl Into<std::borrow::Cow<'static, str>>, c: RCmd) -> PItem {
    PItem::new(label, Cmd::Rack(c))
}

/// A check option of the rack's menus with its tick; greyed out (showing its default tick) while it does nothing yet.
pub(super) fn opt(s: &State, label: &'static str) -> PItem {
    let tick = Mark::Check(s.rack.opts.contains(label));
    if LIVE_OPTS.contains(&label) {
        it(label, RCmd::Opt(label)).mark(tick)
    } else {
        PItem::not_yet(label).mark(tick)
    }
}

/// Options menu (title ▸, §17).
pub fn options_menu(s: &State, x: f32, y: f32) -> Popup {
    let r = &s.rack;
    let none = r.sel.is_empty();
    let off = |i: PItem, cond: bool| if cond { i.off() } else { i };
    let widths = [100, 200, 300, 400];
    let mut width: Vec<PItem> = widths
        .iter()
        .map(|&w| it(format!("{w}%"), RCmd::NameWidth(w)).mark(Mark::Radio(r.name_pct == w)))
        .collect();
    let custom = !widths.contains(&r.name_pct);
    width.push(
        it(
            if custom {
                format!("Custom ({}%)", r.name_pct)
            } else {
                "Custom".into()
            },
            RCmd::NameWidthBox,
        )
        .mark(Mark::Radio(custom)),
    );
    width.push(PItem::sep());
    width.push(it("Size to fit", RCmd::SizeToFit));
    let items = vec![
        PItem::new(
            "Activity indicators…",
            Cmd::SettingsGroup(
                crate::views::settings::APPEARANCE,
                crate::editor_settings::METERS,
            ),
        ),
        PItem::sub("Add one", add_one_items(s)),
        PItem::not_yet("Loop starter").mark(Mark::Check(false)),
        it("Remove unused audio clips", RCmd::Purge),
        PItem::head("Channels"),
        it("Select unused instruments", RCmd::SelectUnused),
        off(it("Clone selected", RCmd::CloneSel).key("Alt+C"), none),
        off(
            it("Delete selected...", RCmd::DeleteSel).key("Alt+Del"),
            none,
        ),
        off(
            it("Create layer with selected channels", RCmd::LayerSel),
            none,
        ),
        PItem::sep(),
        off(
            it("Move selected up", RCmd::MoveSel(-1)).key("Alt+Up"),
            none,
        ),
        off(
            it("Move selected down", RCmd::MoveSel(1)).key("Alt+Down"),
            none,
        ),
        PItem::sub(
            "Sort by",
            vec![
                it("Color", RCmd::Sort(SortBy::Color)),
                it("Name", RCmd::Sort(SortBy::Name)),
                it("Track number", RCmd::Sort(SortBy::Track)),
                it("Type", RCmd::Sort(SortBy::Type)),
            ],
        ),
        PItem::sep(),
        off(it("Group selected...", RCmd::GroupSel).key("Alt+G"), none),
        PItem::sub(
            "Color selected",
            vec![
                it("Gradient...", RCmd::ColorGradient).key("Shift+Alt+C"),
                it("Random", RCmd::ColorRandom).key("Ctrl+Alt+C"),
                off(it("All...", RCmd::ColorAll), none),
            ],
        ),
        off(it("Mute selected", RCmd::MuteSel(true)), none),
        off(it("Unmute selected", RCmd::MuteSel(false)), none),
        off(it("Transpose selected...", RCmd::TransposeSel), none),
        PItem::sub(
            "Set swing mix for selected",
            [0u8, 25, 50, 75, 100]
                .into_iter()
                .map(|p| off(it(format!("{p}%"), RCmd::SwingSel(Some(p))), none))
                .chain([off(it("Custom...", RCmd::SwingSel(None)), none)])
                .collect(),
        ),
        PItem::sub(
            "Set truncate swing notes for selected",
            vec![
                off(it("Turn on", RCmd::TruncSel(true)), none),
                off(it("Turn off", RCmd::TruncSel(false)), none),
            ],
        ),
        burn_sel(s),
        off(
            it(
                "Assign selected to free mixer track(s)",
                RCmd::AssignFreeSel,
            )
            .key("Ctrl+L"),
            none,
        ),
        off(
            it(
                "Select mixer tracks for the selected channels",
                RCmd::SelectMixerTracks,
            ),
            none,
        ),
        PItem::sub(crate::views::menus::DECLICK_LABEL, declick_items(s)),
        PItem::sep(),
        off(it("Collapse selected", RCmd::ZipSel).key("Alt+Z"), none),
        it("Expand all", RCmd::UnzipAll).key("Alt+U"),
        PItem::sep(),
        it("Restretch all", RCmd::Restretch).key("Ctrl+Alt+R"),
        PItem::head("Options"),
        PItem::sub(
            "Group arranger tracks created by Loop starter",
            vec![
                PItem::not_yet("Don't group tracks"),
                PItem::not_yet("Group tracks"),
                PItem::not_yet("Always create a track for the pattern clip"),
            ],
        ),
        PItem::sub(
            "Auto resize",
            vec![
                it("Off", RCmd::AutoResize(AutoResize::Off))
                    .mark(Mark::Radio(r.auto_resize == AutoResize::Off)),
                it("Minimum height", RCmd::AutoResize(AutoResize::Min))
                    .mark(Mark::Radio(r.auto_resize == AutoResize::Min)),
                it("Maximum height", RCmd::AutoResize(AutoResize::Max))
                    .mark(Mark::Radio(r.auto_resize == AutoResize::Max)),
                PItem::sep(),
                it("Resize now", RCmd::ResizeNow),
            ],
        ),
        opt(s, "Auto switch display filter"),
        PItem::sub("Channel button width", width),
        PItem::sub(
            "Channel name alignment",
            vec![
                it("Left", RCmd::AlignLeft(true)).mark(Mark::Radio(r.align_left)),
                it("Center", RCmd::AlignLeft(false)).mark(Mark::Radio(!r.align_left)),
            ],
        ),
        it("Colorful channel controls", RCmd::Colorful).mark(Mark::Check(r.colorful)),
        opt(s, "Focus selected channel on playback"),
        opt(s, "Mute removed steps"),
        it("Show mixer track selectors", RCmd::ShowMixer)
            .key("Alt+M")
            .mark(Mark::Check(r.show_mixer)),
        opt(s, "Show complete piano roll preview"),
        opt(s, "Show a mute button on the piano roll preview"),
        // In a native window of its own (Haze's design: ui/channel-rack.md §17).
        {
            let on = s.is_detached(Win::ChannelRack);
            PItem::new("Detached", Cmd::Detach(Win::ChannelRack, !on)).mark(Mark::Check(on))
        },
        PItem::head("Switch"),
        PItem::new(
            crate::mixer::AUTO_BYPASS_ALL_LABEL,
            Cmd::Mixer(crate::mixer::MCmd::AutoBypassAll),
        ),
        PItem::sub(crate::views::menus::CLIPS_ALL_LABEL, stretch_items(true)),
        PItem::sub(crate::views::menus::CLIPS_SEL_LABEL, stretch_items(false)),
        PItem::sub(crate::views::menus::EDITORS_LABEL, editor_items()),
    ];
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Add one ▸: the generator menu, a pick goes to the bottom of the rack (spec: ui/plugin-menu.md §1).
pub fn add_one_items(s: &State) -> Vec<PItem> {
    crate::plugin_menu::items(s, crate::plugin_menu::Target::Gen(None), true)
}

/// Change declicking for selected channels to ▸ (§17, also TOOLS): the six declick modes in their order, named as Lemon
/// Sampler's list names them (spec: audio/declick.md), greyed out while no channel is selected.
pub fn declick_items(s: &State) -> Vec<PItem> {
    let none = s.rack.sel.is_empty();
    haze_sampler::params::DECLICK
        .iter()
        .enumerate()
        .map(|(m, &label)| {
            let i = it(label, RCmd::DeclickSel(m as u8));
            if none { i.off() } else { i }
        })
        .collect()
}

/// Switch all plugin editors to ▸ (§17 "Switch", also TOOLS; spec: ui/plugin-window.md "Docking"); greyed out where
/// plugin editors have no windows of their own.
pub fn editor_items() -> Vec<PItem> {
    let item = |label: &'static str, on: bool| {
        if cfg!(plugin_windows) {
            it(label, RCmd::DetachAll(on))
        } else {
            it(label, RCmd::DetachAll(on)).off()
        }
    };
    vec![item("Attached", false), item("Detached", true)]
}

/// Set keyboard focus of all plugins to ▸ (TOOLS; spec: ui/channel-switches.md §3, §6): Enabled or Disabled, the
/// current one dotted (Haze's), greyed where Haze cannot keep keys from an editor (Linux).
pub fn key_focus_items() -> Vec<PItem> {
    #[cfg(any(windows, target_os = "macos"))]
    let (works, on) = (true, crate::plugin_window::editor_keys());
    #[cfg(not(any(windows, target_os = "macos")))]
    let (works, on) = (false, true);
    let item = |label: &'static str, v: bool| {
        let i = it(label, RCmd::EditorKeys(v)).mark(Mark::Radio(on == v));
        if works { i } else { i.off() }
    };
    vec![item("Enabled", true), item("Disabled", false)]
}

/// Switch all (`all`) / selected audio clip channels to ▸ (§17 "Switch", also TOOLS; spec: ui/channel-switches.md §1):
/// the stretch methods named and stored as audio/time-stretch.md gives them, in two columns with headers, no marks.
pub fn stretch_items(all: bool) -> Vec<PItem> {
    use haze_sampler::params::{STRETCH, STRETCH_FILE};
    let pick = |i: usize| it(STRETCH[i], RCmd::StretchClips(all, STRETCH_FILE[i]));
    let mut v = Vec::new();
    for (head, picks) in [("Realtime", 0..3), ("Elastique", 3..5), ("Special", 5..7)] {
        v.push(PItem::head(head));
        v.extend(picks.map(pick));
    }
    v.push(PItem::col());
    v.push(pick(7));
    v.push(PItem::head("Legacy"));
    v.extend((8..STRETCH.len()).map(pick));
    v
}

/// Asks before setting stretch method `method` on every audio clip channel (`all`) or on the selected ones (`sel`);
/// nothing when no channel is concerned (spec: ui/channel-switches.md §1, §6).
pub(super) fn ask_stretch(app: &mut App, all: bool, method: i32, sel: &[usize]) {
    use crate::dialog::{spans, Answer, Kind, Msg, Then};
    let chans = &app.state.session.project.channels;
    let rows: Vec<usize> = (0..chans.len())
        .filter(|&r| chans[r].kind == ChannelKind::AudioClip && (all || sel.contains(&r)))
        .collect();
    if rows.is_empty() {
        return;
    }
    let name = haze_sampler::params::STRETCH[haze_sampler::params::stretch_index(method) as usize]
        .to_lowercase();
    let which = if all { "All" } else { "Selected" };
    let text = format!(
        "{which} audio clip channels will be set to {name} mode. Some channels may need manual time adjustment."
    );
    app.show_msg(Msg::new(
        Kind::Warning,
        "Confirm",
        spans(&[&text]),
        &[Answer::Ok, Answer::Cancel],
        Then::StretchClips(rows, method),
    ));
}

/// Rows `rows` take stretch method `method`, their TIME, PITCH and MUL kept: the channel's sound settings, which the
/// engine plays and the project saves, and its Haze Sampler (spec: ui/channel-switches.md §1).
pub fn set_stretch(app: &mut App, rows: &[usize], method: i32) {
    let s = &mut app.state;
    if let Some(e) = set_rows(
        s,
        SETTINGS,
        rows,
        |s, r| set_channel!(s, r, stretch: method as u32),
    ) {
        s.message = Some(e);
    }
}

/// Every selected channel (`rows`) takes declick mode `mode`: the channel's sound settings, which the engine plays, and
/// a sampler channel's Haze Sampler, which plays it in their place (spec: audio/declick.md, plugins/lemon-sampler.md §7).
pub(super) fn set_declick(app: &mut App, rows: &[usize], mode: u8) -> Option<String> {
    set_rows(
        &mut app.state,
        SETTINGS,
        rows,
        |s, r| set_channel!(s, r, declick: mode),
    )
}

/// Sources `srcs` play row `row` from now on (`None`: the focused channel). Notes they hold end first, so none hangs
/// on the channel they started on.
pub(super) fn lock_notes(app: &mut App, srcs: &[NoteSrc], row: Option<usize>) {
    for &src in srcs {
        match src {
            NoteSrc::Typing => app.typing_release_all(),
            NoteSrc::Touch => app.touch_hold(None),
        }
        app.state.rack.note_lock[src as usize] =
            row.filter(|&r| r < app.state.session.project.channels.len());
    }
    app.invalidate();
}

/// The rows a channel menu command on row `r` acts on: the selection when `r` is in it, else `r` alone.
pub(super) fn menu_rows(s: &State, r: usize) -> Vec<usize> {
    if s.rack.sel.contains(&r) {
        s.rack.sel.iter().copied().collect()
    } else {
        vec![r]
    }
}

/// Right click on a name button (§18): two columns.
pub fn channel_menu(s: &State, r: usize, x: f32, y: f32) -> Popup {
    let sampler = s
        .session
        .project
        .channels
        .get(r)
        .is_some_and(|c| c.kind.is_sampler());
    let piano_on = s.shown(Win::PianoRoll) && s.selected_channel == r;
    let mut items = vec![
        it("Piano roll", RCmd::PianoRoll(r))
            .key("F7")
            .mark(Mark::Check(piano_on)),
        it("Step parameters", RCmd::Graph(r)),
        PItem::sep(),
        it("Rename, color and icon...", RCmd::Rename(r)),
        it("Change color...", RCmd::ChangeColor(r)),
        it("Random color", RCmd::RandomColor(r)),
        PItem::sub("Change icon...", crate::playlist::icon_items(&s.session, r)),
        PItem::sep(),
        if sampler {
            it("Load sample...", RCmd::LoadSample(r))
        } else {
            PItem::new("Load sample...", Cmd::Nothing).off()
        },
        it("Chokes itself", RCmd::CutItself(r)).mark(Mark::Check(
            s.session
                .project
                .channels
                .get(r)
                .is_some_and(|c| cuts_itself(&c.misc)),
        )),
        wave_item(s, r),
        PItem::sep(),
        PItem::new(
            "Insert",
            Cmd::PluginPalette {
                target: crate::plugin_menu::Target::Gen(Some(r)),
                track: None,
                anchor: Some(crate::app::Win::ChannelRack),
                replacing: false,
            },
        )
        .mark(Mark::Icon(crate::icons::Icon::Search)),
        PItem::new(
            "Replace",
            Cmd::PluginPalette {
                target: crate::plugin_menu::Target::Replace(r),
                track: None,
                anchor: Some(crate::app::Win::ChannelRack),
                replacing: true,
            },
        )
        .mark(Mark::Icon(crate::icons::Icon::Search)),
        // Patcherize: the channel's plugin goes into a container that plays the channel's notes (spec plugins/patcher/
        // README.md §2.8, §3.3, §4.4).
        {
            let wrap = it(crate::container::WRAP, RCmd::Wrap(r));
            if crate::container_ui::can_wrap_channel(s, r) {
                wrap
            } else {
                wrap.off()
            }
        },
        it("Clone", RCmd::Clone(r)),
        it("Delete...", RCmd::Delete(r)),
        PItem::sep(),
        {
            let it = it("Assign to new instrument track", RCmd::AssignInstrument(r));
            if crate::track_links::can_assign_instrument(&s.session, &menu_rows(s, r)) {
                it
            } else {
                it.off()
            }
        },
        PItem::col(),
        it("Cut", RCmd::Cut(r)),
        it("Copy", RCmd::Copy(r)),
    ];
    let paste = it("Paste", RCmd::Paste(r));
    items.push(if s.rack.clipboard.is_some() {
        paste
    } else {
        paste.off()
    });
    items.extend([
        PItem::sep(),
        it("Fill each 2 steps", RCmd::Fill(r, 2)),
        it("Fill each 4 steps", RCmd::Fill(r, 4)),
        it("Fill each 8 steps", RCmd::Fill(r, 8)),
        it("Advanced fill...", RCmd::AdvancedFill(r)),
        PItem::new("Auto fill", Cmd::Nothing).off(),
        PItem::sep(),
        it("Rotate left", RCmd::Rotate(r, -1)).key("Shift+Ctrl+Left"),
        it("Rotate right", RCmd::Rotate(r, 1)).key("Shift+Ctrl+Right"),
        PItem::sep(),
        it("MIDI channel through", RCmd::Through(r)).mark(Mark::Check(through(s, r))),
        PItem::sub("Receive notes from", receive_items(s, r)),
        PItem::not_yet("Create instrument..."),
        // Burn MIDI to (§18; Haze's design, `burn_midi`): the notes the channel's arpeggiator, echo delay or
        // plugin generates, into the current pattern or a new one.
        {
            let burn = |label: &'static str, new: bool| {
                let i = it(label, RCmd::BurnMidi(r, new));
                if crate::burn_midi::can_burn(s, r) {
                    i
                } else {
                    i.off()
                }
            };
            PItem::sub(
                "Burn MIDI to",
                vec![burn("Current pattern", false), burn("New pattern", true)],
            )
        },
    ]);
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Show waveform preview (§18): a check, on a channel with a sample (greyed on the others).
pub(super) fn wave_item(s: &State, r: usize) -> PItem {
    let i = it("Show waveform preview", RCmd::WavePreview(r))
        .mark(Mark::Check(wave_preview(s, r).is_some()));
    if s.session
        .project
        .channels
        .get(r)
        .is_some_and(|c| c.sample_path.is_some())
    {
        i
    } else {
        i.off()
    }
}

/// The sample whose waveform row `r`'s name button shows: Show waveform preview is ticked and the channel has one
/// (Haze's design: the original's manual names the entry only).
pub fn wave_preview(s: &State, r: usize) -> Option<&str> {
    let c = s.session.project.channels.get(r)?;
    s.rack
        .wave_preview
        .contains(&c.id.0)
        .then_some(c.sample_path.as_deref()?)
}

/// MIDI channel through (§18) on row `r`: notes and controller messages from a MIDI device reach its plugin on the MIDI
/// channel they came on; unticked, on channel 1. Ticked by default.
pub fn through(s: &State, r: usize) -> bool {
    s.session
        .project
        .channels
        .get(r)
        .is_some_and(|c| !s.rack.through_off.contains(&c.id.0))
}

/// Ticks or unticks channel `r`'s entry in `set` (a set of channel ids).
pub(super) fn flip_id(s: &mut State, r: usize, which: fn(&mut RackUi) -> &mut BTreeSet<u32>) {
    let Some(id) = s.session.project.channels.get(r).map(|c| c.id.0) else {
        return;
    };
    let set = which(&mut s.rack);
    if !set.remove(&id) {
        set.insert(id);
    }
}

/// Receive notes from ▸ (§18): Unlock, enabled while the channel holds a lock, then the sources, each ticked while its
/// notes reach this channel: locked to it, or locked to none (they follow the focus). Haze has no per-device
/// MIDI locks yet, and the Touch controller is one entry where the original has a Touch Keyboard ▸ submenu.
pub(super) fn receive_items(s: &State, r: usize) -> Vec<PItem> {
    let locks = &s.rack.note_lock;
    let unlock = it("Unlock", RCmd::Unlock(r));
    let mut v = vec![if locks.contains(&Some(r)) {
        unlock
    } else {
        unlock.off()
    }];
    v.extend(NoteSrc::ALL.map(|src| {
        let lock = locks[src as usize];
        it(src.label(), RCmd::ReceiveFrom(r, src)).mark(Mark::Check(lock.is_none_or(|l| l == r)))
    }));
    v
}

/// Burn selected loops to pattern (§17): the loop menu's Burn selected channels (§7), enabled while loop mode is on and
/// a selected channel has a loop length (Haze's design; the original showed it greyed with loop mode off).
pub(super) fn burn_sel(s: &State) -> PItem {
    let i = it("Burn selected loops to pattern", RCmd::Burn(false));
    let rows = loop_rows(&s.session);
    if loop_mode(&s.session) && s.rack.sel.iter().any(|r| rows.contains(r)) {
        i
    } else {
        i.off()
    }
}
