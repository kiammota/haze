// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The Automation / Remote control / Value groups shared by knob and LED menus (§19). `other` is the mixer box, the
/// LED or the tempo display (`crate::tempo_menu`) when `knob` is `None`: its Value group works on it (Haze's
/// design).
pub(crate) fn value_groups(
    s: &State,
    knob: Option<KnobId>,
    other: Option<crate::typein::Target>,
    auto: Option<(u32, String, f64)>,
) -> Vec<PItem> {
    // spec: ui/settings-choices.md "Advanced: Initialize controls automatically". Every control here has a target
    // (`App::automation_target`), the swing knob, the mixer box and the LED included (measured 2026-11-02, §19).
    let control = auto.as_ref().map(|a| (a.0, a.2));
    let [init, delete] = crate::init_ui::items(s, control);
    // Edit automation in piano roll: the channel volume and panning knobs have a lane there (Haze's design). The
    // piano roll has no lane for the main swing, a channel's mixer track or its switch, so it stays greyed on the swing
    // knob, the mixer box and the LED.
    let piano = match knob {
        Some(KnobId::ChanVol(r)) => Some(it(
            "Edit automation in piano roll",
            RCmd::EventsInPiano(r, crate::piano::Lane::ChanVolume),
        )),
        Some(KnobId::ChanPan(r)) => Some(it(
            "Edit automation in piano roll",
            RCmd::EventsInPiano(r, crate::piano::Lane::ChanPan),
        )),
        _ => None,
    };
    let mut v = vec![
        PItem::head("Automation"),
        crate::events::menu_item(auto.as_ref(), None),
        // A second event editor window (Haze's design, ui/event-editor.md §3a).
        crate::events::window_item(auto.as_ref(), None),
        piano.unwrap_or_else(|| PItem::new("Edit automation in piano roll", Cmd::Nothing).off()),
        init,
        delete,
        PItem::sep(),
    ];
    let driven = control.and_then(|c| crate::params::driving_clip(&s.session, c.0));
    v.push(match auto {
        Some((tgt, name, val)) => PItem::new(
            "Create automation clip",
            Cmd::CreateAutomation(tgt, name, val),
        ),
        None => PItem::new("Create automation clip", Cmd::Nothing).off(),
    });
    // Enabled while a clip drives the control; it shows that clip in the playlist, as on a plugin parameter (spec:
    // plugins/plugin-parameters.md §5.1, measured there on the channel volume knob).
    v.push(match driven {
        Some(ch) => PItem::new(
            "Edit automation clip...",
            Cmd::Param(crate::params::PCmd::EditClip(ch)),
        ),
        None => PItem::new("Edit automation clip...", Cmd::Nothing).off(),
    });
    // The mixer box and the LED take a controller too (Haze's design, ui/remote-control.md §1).
    v.extend(crate::remote_ui::menu_items(
        knob.map(crate::typein::Target::Knob).or(other),
    ));
    v.push(PItem::head("Value"));
    match knob {
        Some(k) => {
            v.push(it("Copy value", RCmd::CopyValue(k)));
            let p = it(crate::playlist::paste_label(s), RCmd::PasteValue(k));
            v.push(if s.value_clip.is_some() { p } else { p.off() });
        }
        None => match other {
            Some(t) => {
                v.push(it("Copy value", RCmd::CopyBox(t)));
                let p = it(crate::playlist::paste_label(s), RCmd::PasteBox(t));
                v.push(if s.value_clip.is_some() { p } else { p.off() });
            }
            None => v.extend([
                PItem::not_yet("Copy value"),
                PItem::new("Paste value", Cmd::Nothing).off(),
            ]),
        },
    }
    // spec: ui/type-in-value.md §8
    v.push(match knob {
        Some(k) => PItem::new(
            "Enter value...",
            Cmd::TypeIn(crate::typein::Target::Knob(k)),
        ),
        None => match other {
            Some(t) => PItem::new("Enter value...", Cmd::TypeIn(t)),
            None => PItem::not_yet("Enter value..."),
        },
    });
    v.push(match (knob, other) {
        (Some(k), _) => PItem::sub("Set...", set_items(s, k)),
        (None, Some(t)) => PItem::sub("Set...", box_set_items(s, t)),
        (None, None) => PItem::not_yet("Set..."),
    });
    v
}

/// The "Set..." submenu of the mixer box, the LED and the tempo display (Haze's design, after the knobs'
/// `set_items`): the default (the insert Reset gives; on; a new project's tempo), then the mixer box's master, 25 %,
/// 50 %, 75 % and last insert, the tempo's 10 BPM to 522 BPM in the same steps, or the LED's Off and On, each with the
/// box's text at that value. The current value has the radio mark.
pub(super) fn box_set_items(s: &State, t: crate::typein::Target) -> Vec<PItem> {
    use crate::typein::Target;
    use crate::typein_ui::at_position;
    use crate::typein_ui::get;
    let now = get(s, t);
    let item = |name: &str, v: f64| {
        let text = match t {
            Target::Tempo => format!("{v:.3} BPM"),
            _ => crate::views::rack::insert_name(v as u16),
        };
        let label = match t {
            Target::RackLed(_) if name == "Default" => "Default (On)".to_string(),
            Target::RackLed(_) => name.to_string(),
            _ => format!("{name} ({text})"),
        };
        it(label, RCmd::SetBox(t, v)).mark(Mark::Radio(now == Some(v)))
    };
    let default = match t {
        Target::RackTrack(r) => f64::from(s.session.project.channels.get(r).map_or(0, |c| {
            (c.index + 1).min(crate::mixer::max_insert(&s.session.project))
        })),
        Target::Tempo => crate::typein_ui::TEMPO_DEFAULT,
        _ => 1.0,
    };
    let mut v = vec![item("Default", default), PItem::sep()];
    match t {
        Target::RackTrack(_) | Target::Tempo => v.extend(
            [
                ("Minimum", 0.0),
                ("25%", 0.25),
                ("50%", 0.5),
                ("75%", 0.75),
                ("Maximum", 1.0),
            ]
            .map(|(name, p)| item(name, at_position(s, t, p))),
        ),
        _ => v.extend([item("Off", 0.0), item("On", 1.0)]),
    }
    v
}

/// A knob's "Set..." submenu (Haze's choice, as on a plugin parameter: spec plugins/plugin-parameters.md §5.2;
/// the original opens a box with one large control): the default, then minimum, 25 %, 50 %, 75 % and maximum, each
/// with the knob's text at that value where it has one. The current value has the radio mark.
pub(super) fn set_items(s: &State, k: KnobId) -> Vec<PItem> {
    let now = s.knob(k);
    let at = |v: f32| {
        let t = s.knob_text_at(k, v)?;
        Some(t.find(": ").map_or(t.clone(), |i| t[i + 2..].to_string()))
    };
    let item = |name: &str, v: f32| {
        it(
            at(v).map_or_else(|| name.to_string(), |t| format!("{name} ({t})")),
            RCmd::SetValue(k, v),
        )
        .mark(Mark::Radio((now - v).abs() < 1e-6))
    };
    let mut v = vec![item("Default", s.knob_default(k)), PItem::sep()];
    v.extend(
        [
            ("Minimum", 0.0),
            ("25%", 0.25),
            ("50%", 0.5),
            ("75%", 0.75),
            ("Maximum", 1.0),
        ]
        .map(|(name, x)| item(name, x)),
    );
    v
}

/// Right click on a knob (§19): Reset, then the shared groups.
pub fn knob_menu(s: &State, k: KnobId, auto: Option<(u32, String, f64)>, x: f32, y: f32) -> Popup {
    let mut items = vec![it("Reset", RCmd::Reset(k))];
    items.extend(value_groups(s, Some(k), None, auto));
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Right click on the mixer box (§12). `auto`: its automation target, clip name and value (`App::automation_target`).
pub fn mixer_menu(s: &State, r: usize, auto: Option<(u32, String, f64)>, x: f32, y: f32) -> Popup {
    let mut items = vec![it("Reset", RCmd::MixerReset(r))];
    items.extend(value_groups(
        s,
        None,
        Some(crate::typein::Target::RackTrack(r)),
        auto,
    ));
    items.push(PItem::sep());
    items.push(it("Assign to free mixer track", RCmd::AssignFree(r)));
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Right click on a LED (§10). `auto`: its automation target, clip name and value (`App::automation_target`).
pub fn led_menu(s: &State, r: usize, auto: Option<(u32, String, f64)>, x: f32, y: f32) -> Popup {
    let soloed = s.rack.soloed == Some(r);
    let mut items = vec![
        it("Solo", RCmd::Solo(r)).mark(Mark::Check(soloed)),
        it("Lock active/mute state", RCmd::Lock(r)).mark(Mark::Check(is_locked(&s.session, r))),
    ];
    items.extend(value_groups(
        s,
        None,
        Some(crate::typein::Target::RackLed(r)),
        auto,
    ));
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Loop button right click (§7).
pub fn loop_menu(s: &State, x: f32, y: f32) -> Popup {
    let t = loop_type(&s.session);
    let on = loop_mode(&s.session);
    let burn = |label: &'static str, all: bool| {
        if on {
            it(label, RCmd::Burn(all))
        } else {
            it(label, RCmd::Burn(all)).off()
        }
    };
    let items = vec![
        PItem::head("Loop type"),
        it("Loop step channels", RCmd::LoopType(0)).mark(Mark::Radio(t == 0)),
        it("Loop all channels", RCmd::LoopType(1)).mark(Mark::Radio(t == 1)),
        it("Advanced looping", RCmd::LoopType(2)).mark(Mark::Radio(t == 2)),
        PItem::head("Burn to pattern"),
        burn("Burn selected channels", false),
        burn("Burn all looping channels", true),
        PItem::head("Options"),
        opt(s, "Always show advanced controls"),
    ];
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

// ---------------------------------------------------------------------------------------------------------
// Commands

/// Where the rack's name boxes open: over a row's name button, else near the mouse.
pub(super) fn box_at_row(s: &State, r: usize, mouse: (f32, f32)) -> (f32, f32) {
    crate::views::rack::name_rect(s, r)
        .map_or(crate::patterns::box_at_mouse(mouse), |nb| (nb.x, nb.y))
}

/// The sample chosen in Load sample...: row `r`'s channel takes it (and its name, `auto_name`, and what the file says,
/// `read_tags`), one history step (`Command::LoadSample`).
pub fn sample_chosen(app: &mut App, r: usize, p: std::path::PathBuf) {
    let s = &mut app.state;
    // With Copy used samples to the project folder: the sample's copy in the data folder (`data_folder::adopt`).
    let path = crate::data_folder_ui::adopt(s, &p.to_string_lossy());
    crate::mixer::track_ids(s);
    let Some(channel) = ch_id(s, r) else { return };
    if let Some(e) = apply(
        s,
        crate::history::LOAD_SAMPLE,
        vec![Command::LoadSample {
            channel,
            path,
            preserve_tuning: false,
        }],
    ) {
        s.message = Some(e);
    }
}
