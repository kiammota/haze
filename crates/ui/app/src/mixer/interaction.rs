// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// "Stereo separation: Original" / "40% separated" / "40% merged" (§4). A positive stored value merges towards mono
/// (spec: audio/mixer.md "Fader matrix"); which way FL's knob turns for it is not checked.
pub fn sep_text(sep: f64) -> String {
    let pct = (sep.abs() * 100.0).round();
    if pct == 0.0 {
        "Stereo separation: Original".into()
    } else if sep > 0.0 {
        format!("Stereo separation: {pct:.0}% merged")
    } else {
        format!("Stereo separation: {pct:.0}% separated")
    }
}

/// The help page of the plugin in slot `slot` of the current track (spec: ui/plugin-window.md "Help", Haze's
/// design): a hosted plugin's own page (`host::Plugin::help_url`); for Haze's own plugins, the effects the
/// engine plays itself and a container, its page in the wiki. `None`: an empty slot, or a hosted plugin that names no
/// page.
pub fn slot_help(app: &App, slot: u8) -> Option<String> {
    let s = &app.state;
    let t = s.selected_mixer;
    let p = track(&s.session, t)?
        .slots
        .get(usize::from(slot))?
        .as_ref()?;
    match app
        .state
        .session
        .plugins
        .hosted
        .get(&crate::plugins::fx_key(t, slot))
    {
        Some(h) => {
            let p = h.plugin.lock().ok()?;
            let own = crate::plugins::builtin_effects()
                .iter()
                .chain(&crate::plugins::builtin())
                .any(|a| a.desc.id == p.desc().id);
            p.help_url()
                .or_else(|| own.then(|| crate::help_links::plugin_page(&p.desc().name)))
        }
        None => {
            let name = crate::plugins::canonical_plugin_name(&p.name);
            let own = p.name == crate::container::CONTAINER
                || crate::plugins::LINKED_EFFECTS.contains(&name)
                || crate::plugins::FILE_MAPPED.contains(&name)
                || engine::effects::from_slot(&p.name, &p.state, 44100).is_some();
            own.then(|| crate::help_links::plugin_page(crate::plugins::slot_label(&p.name)))
        }
    }
}

/// Scaling ▸ choices (Haze's design): Main, then these percents.
pub const SCALES: [u16; 5] = [100, 125, 150, 175, 200];

/// The slot menu's Scaling ▸ (Haze's design, saved in `.lemon` files): Main (the program's scale) or a fixed scale for
/// the hosted plugin's window and editor, radio items; greyed for an effect the engine plays itself (no editor).
pub(super) fn scaling_menu(app: &App, slot: u8) -> PItem {
    let key = crate::plugins::fx_key(app.state.selected_mixer, slot);
    let now = app
        .state
        .session
        .plugins
        .editor_scales
        .get(&key)
        .map(|k| (k * 100.0).round() as u16);
    let mut items = vec![
        PItem::new("Main", Cmd::Mixer(MCmd::SlotScale(slot, None)))
            .mark(Mark::Radio(now.is_none())),
    ];
    items.extend(SCALES.iter().map(|&p| {
        PItem::new(format!("{p}%"), Cmd::Mixer(MCmd::SlotScale(slot, Some(p))))
            .mark(Mark::Radio(now == Some(p)))
    }));
    let it = PItem::sub("Scaling", items);
    if app.state.session.plugins.hosted.contains_key(&key) {
        it
    } else {
        it.off()
    }
}

/// View ▸ Waveforms on or off; the waveforms start empty.
pub(super) fn view_waveforms(s: &mut State) {
    set_waveforms(s, !s.mixer.waveforms);
}

/// Keep the display option and the transport's capture switch in sync when restoring a project too.
pub(crate) fn set_waveforms(s: &mut State, enabled: bool) {
    if s.mixer.waveforms != enabled {
        s.mixer.waves.clear();
        s.mixer.wave_ends.clear();
        s.mixer.wave_cursor = 0.0;
        s.mixer.wave_at = None;
        s.mixer.wave_rate = 0;
        s.mixer.wave_playing = false;
        s.mixer.wave_last_signal = None;
    }
    s.mixer.waveforms = enabled;
    s.session.transport.set_waveforms(enabled);
}

/// The label of Switch auto-bypass for all plugins (mixer Options, TOOLS, the instrument rack's options menu).
pub const AUTO_BYPASS_ALL_LABEL: &str = "Switch auto-bypass for all plugins";

/// Selects `n` as a click with these modifiers does (§2): plain = only it, Ctrl = add it.
pub fn select(s: &mut State, n: u16, ctrl: bool) {
    if !(ctrl && is_selected(s, n)) {
        // A selection made again, even of the same tracks, starts from the faders as they are (spec: ui/mixer.md §4).
        s.mixer.faders = FaderGroup::default();
    }
    if ctrl {
        let cur = s.selected_mixer;
        if !s.mixer.sel.contains(&cur) {
            s.mixer.sel.push(cur);
        }
        if !s.mixer.sel.contains(&n) {
            s.mixer.sel.push(n);
        }
    } else {
        s.mixer.sel.clear();
    }
    s.selected_mixer = n;
}

/// Left click (or press) on a mixer control.
pub fn hit(app: &mut App, h: MHit) -> Option<String> {
    let (ctrl, shift) = (app.ctrl, app.shift);
    let at = app.mouse;
    let slots_bar = app.bar(crate::app::Scroll::MixerSlots);
    let s = &mut app.state;
    match h {
        MHit::Strip(n) => {
            select(s, n, ctrl);
            None
        }
        MHit::Led(n) => selection::led_click(s, n, ctrl, shift, app.alt),
        MHit::Polarity(n) => run(app, MCmd::Polarity(n)),
        MHit::Swap(n) => run(app, MCmd::Swap(n)),
        MHit::Effects(n) => run(app, MCmd::Effects(n)),
        MHit::Solo(n) => {
            if in_group(s, n) {
                let tracks = selected(s);
                solo_set(s, &tracks, false, true);
            } else {
                select(s, n, false);
                solo_with(s, n, false);
            }
            None
        }
        MHit::Route(dst) => route(s, dst, ctrl, shift),
        MHit::RoutingMenu(dst) => {
            s.playlist.popup = Some(routing_menu(dst, at));
            None
        }
        MHit::Unroute(dst) => {
            let cur = s.selected_mixer;
            track_ids(s);
            let c = Command::SetSend {
                from: id_of(s, cur)?,
                to: id_of(s, dst)?,
                level: None,
            };
            apply(s, ROUTING, vec![c]).or_else(|| {
                Some(format!(
                    "{} no longer sends to {}",
                    name(&s.session, cur),
                    name(&s.session, dst)
                ))
            })
        }
        MHit::Add => {
            let old_docks = crate::views::mixer::docks(s);
            let old_pb = app
                .hits
                .iter()
                .rev()
                .find(|h| h.action == crate::app::Action::Mix(MHit::Add))
                .map(|h| h.rect)
                .unwrap_or_else(|| crate::views::mixer::add_button_rect(s, &old_docks).0);
            let added = insert_tracks(s, None, 1);
            if let Ok(n) = added {
                let new_docks = crate::views::mixer::docks(s);
                let (mut new_pb, area_right) = crate::views::mixer::add_button_rect(s, &new_docks);
                if new_pb.right() > area_right && area_right > 0.0 {
                    s.mixer_scroll = (s.mixer_scroll + new_pb.right() + 5.0 - area_right).max(0.0);
                    new_pb = crate::views::mixer::add_button_rect(s, &new_docks).0;
                }
                let dx = new_pb.cx() - old_pb.cx();
                if dx.abs() > 0.01 {
                    app.warp = Some((at.0 + dx, at.1));
                    s.mixer.add_scroll_fallback = (dx > 0.0).then_some(dx);
                }
                Some(format!("Added {}", name(&s.session, n)))
            } else {
                added.err()
            }
        }
        MHit::AddAfter => Some(
            insert_tracks(s, Some(s.selected_mixer + 1), 1)
                .map_or_else(|e| e, |n| format!("Added {}", name(&s.session, n))),
        ),
        MHit::Options => {
            s.playlist.popup = Some(options_menu(s, at.0, at.1 + 10.0));
            None
        }
        MHit::Layout => {
            s.playlist.popup = Some(layout_menu(s, at.0, at.1 + 10.0));
            None
        }
        MHit::Waveforms => {
            view_waveforms(s);
            None
        }
        MHit::Extra => {
            s.mixer.extra = !s.mixer.extra;
            None
        }
        MHit::AddSlot => {
            let t = s.selected_mixer;
            track_ids(s);
            let id = id_of(s, t)?;
            let err = apply(
                s,
                "Add effect slot",
                vec![Command::AddEffectSlot { track: id }],
            );
            if err.is_none()
                && let Some(b) = slots_bar
            {
                let pitch = (b.view / 10.0).max(1.0);
                let prev = s.mixer.slot_scroll(t);
                if prev + pitch * 0.5 >= b.max {
                    s.mixer.set_slot_scroll(t, prev + pitch);
                }
            }
            err
        }
        MHit::SlotName(i) => {
            let t = s.selected_mixer;
            if slot_name(&s.session, t, i).is_some() {
                s.session
                    .fx_requests
                    .push(FxReq::Toggle { track: t, slot: i });
            } else {
                effect_palette(app, i, at);
            }
            None
        }
        MHit::SlotArrow(i) => {
            let t = s.selected_mixer;
            if slot_name(&s.session, t, i).is_some() {
                app.state.playlist.popup = Some(slot_menu(app, i, at.0, at.1));
            } else {
                effect_palette(app, i, at);
            }
            None
        }
        MHit::SlotLed(i) => {
            let t = s.selected_mixer;
            track_ids(s);
            let on = !track(&s.session, t)?.slot_on(usize::from(i));
            apply(
                s,
                SLOT,
                vec![Command::SetSlot {
                    track: id_of(s, t)?,
                    slot: i,
                    enabled: Some(on),
                    mix: None,
                    name: None,
                    color: None,
                    sidechain: None,
                    auto_bypass: None,
                    threaded: None,
                }],
            )
        }
        MHit::Input => {
            s.playlist.popup = input_menu(s, at.0, at.1 + 10.0);
            None
        }
        MHit::Output => {
            s.playlist.popup = Some(output_menu(s, at.0, at.1 + 10.0));
            None
        }
        MHit::RecSource => {
            s.playlist.popup = Some(record_menu(s, at.0, at.1 + 10.0));
            None
        }
        MHit::Arm(n) => {
            let on = !track(&s.session, n)?.armed;
            app.arm_tracks(&[n], on)
        }
        MHit::Latency(n) => {
            select(s, n, ctrl);
            None
        }
        MHit::InLatency => {
            s.playlist.popup = Some(latency_menu(
                &s.session,
                s.selected_mixer,
                true,
                at.0,
                at.1 + 10.0,
            ));
            None
        }
        MHit::OutLatency => {
            s.playlist.popup = Some(latency_menu(
                &s.session,
                s.selected_mixer,
                false,
                at.0,
                at.1 + 10.0,
            ));
            None
        }
        MHit::Scale | MHit::EqGraph | MHit::SlotsArea => None,
    }
}

// ---------------------------------------------------------------------------------------------------------
// Audio inputs and outputs (spec: audio/track-io.md)

/// The record sources (event 165) with their menu names and the label under the record-source icon (§2.3).
pub const REC_SOURCES: [(&str, &str); 6] = [
    ("External input only", "EXT"),
    ("External and mixer input", "MIX"),
    ("Post effects", "FX"),
    ("Post EQ", "EQ"),
    ("Post level and panning", "LVL"),
    ("Post track", "TRK"),
];

/// The monitor modes (event 166) with their menu names.
pub const MONITOR_MODES: [(u8, &str); 3] = [
    (model::MONITOR_OFF, "Off"),
    (model::MONITOR_ARMED, "When armed"),
    (model::MONITOR_ON, "On"),
];

/// The input menu of the current track (§1.2): `<driver> - stereo` and its pairs, `<driver> - mono` and the inputs,
/// then "(none)". `None` when the device has no inputs.
pub(super) fn input_menu(s: &State, x: f32, y: f32) -> Option<Popup> {
    let items = input_items(&s.session, s.selected_mixer, false)?;
    Some(Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    })
}

/// The output menu of the current track (§1.2): an ASIO driver's `<driver> - stereo` and its pairs (a Windows device:
/// its name), then "(none)".
pub(super) fn output_menu(s: &State, x: f32, y: f32) -> Popup {
    let d = crate::device::last();
    let t = s.selected_mixer;
    let mut items = Vec::new();
    if let Some(d) = d
        .as_ref()
        .filter(|d| d.host == crate::device::ASIO && d.channels > 1)
    {
        items.push(PItem::head(format!("{} - stereo", d.name)));
    }
    items.extend(
        output_choices(d.as_ref())
            .into_iter()
            .map(|(v, name)| PItem::new(name, Cmd::Mixer(MCmd::Output(t, v)))),
    );
    items.extend([
        PItem::sep(),
        PItem::new("(none)", Cmd::Mixer(MCmd::Output(t, -1))),
    ]);
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// The record-source icon's menu (§1.3): the record source, then the monitor mode, each choice marked.
pub(super) fn record_menu(s: &State, x: f32, y: f32) -> Popup {
    let t = s.selected_mixer;
    let (source, monitor) = track(&s.session, t)
        .map_or((model::REC_POST_EQ, model::MONITOR_ARMED), |m| {
            (m.rec_source, m.monitor)
        });
    let mut items = vec![PItem::head("Record")];
    for (k, (label, _)) in REC_SOURCES.iter().enumerate() {
        items.push(
            PItem::new(*label, Cmd::Mixer(MCmd::RecSource(t, k as u8)))
                .mark(Mark::Radio(usize::from(source) == k)),
        );
    }
    items.push(PItem::head("Monitor external input"));
    for (v, label) in MONITOR_MODES {
        items.push(
            PItem::new(label, Cmd::Mixer(MCmd::Monitor(t, v))).mark(Mark::Radio(monitor == v)),
        );
    }
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// A latency setting as the right panel's combo and the hints show it: "(none)", "12 ms", "-3.5 ms".
pub fn latency_text(ms: f32) -> String {
    if ms == 0.0 {
        return "(none)".into();
    }
    let t = format!("{ms:.2}");
    format!("{} ms", t.trim_end_matches('0').trim_end_matches('.'))
}

/// Sets track `t`'s input (`input`) or output latency setting, in ms: one undo step, "Track latency"; playback takes it
/// at once (delay compensation works it out again).
pub fn set_latency(s: &mut State, t: u16, input: bool, ms: f32) {
    track_ids(s);
    if track(&s.session, t).is_none_or(|m| (if input { m.latency_in } else { m.latency_out }) == ms)
    {
        return;
    }
    let c = if input {
        set_track!(s, t, latency_in: f64::from(ms))
    } else {
        set_track!(s, t, latency_out: f64::from(ms))
    };
    if let Some(e) = c.and_then(|c| apply(s, LATENCY, vec![c])) {
        s.message = Some(e);
        return;
    }
    s.message = Some(format!(
        "{} - {} latency: {}",
        name(&s.session, t),
        if input { "Input" } else { "Track" },
        latency_text(ms)
    ));
}

/// Turns track `t`'s Adjust position of recorded audio (`input`) or Delay audio output on or off: one undo step, "Track
/// latency", saved with the project (event 236 flags 0x8000 / 0x4000); playback takes it at once.
pub fn set_latency_check(s: &mut State, t: u16, input: bool, on: bool) {
    track_ids(s);
    if track(&s.session, t).is_none_or(|m| {
        (if input {
            m.adjust_recorded
        } else {
            m.delay_output
        }) == on
    }) {
        return;
    }
    let c = if input {
        set_track!(s, t, adjust_recorded: on)
    } else {
        set_track!(s, t, delay_output: on)
    };
    if let Some(e) = c.and_then(|c| apply(s, LATENCY, vec![c])) {
        s.message = Some(e);
        return;
    }
    let what = if input {
        "Adjust position of recorded audio"
    } else {
        "Delay audio output"
    };
    s.message = Some(format!(
        "{} - {what}: {}",
        name(&s.session, t),
        if on { "on" } else { "off" }
    ));
}

/// The undo step of a latency setting.
pub const LATENCY: &str = "Track latency";

// The equaliser graph `g` spans the frequency knob's range left to right (10 Hz .. 16 kHz) and ±18 dB over its
// half-height less 4 px (spec: ui/mixer.md §8).

/// The frequency position 0..1 at `x`.
pub fn eq_graph_pos(g: ui::Rect, x: f32) -> f32 {
    ((x - g.x - 1.0) / (g.w - 2.0)).clamp(0.0, 1.0)
}

/// The gain at `y`, in dB.
pub fn eq_graph_db(g: ui::Rect, y: f32) -> f32 {
    ((g.cy() - y) / (g.h / 2.0 - 4.0) * 18.0).clamp(-18.0, 18.0)
}

/// The band of the current track a press at `x` tweaks: the one whose frequency is nearest.
pub fn eq_band_at(s: &State, g: ui::Rect, x: f32) -> u8 {
    let (t, p) = (s.selected_mixer, eq_graph_pos(g, x));
    let dist = |b: u8| (s.knob(KnobId::Eq(t, b, 1)) - p).abs();
    (0..3)
        .min_by(|&a, &b| dist(a).total_cmp(&dist(b)))
        .unwrap_or(0)
}

/// The graph's hint at `x`: "1278Hz  Tweak band 2" (spec: ui/mixer.md §8).
pub fn eq_graph_hint(s: &State, g: ui::Rect, x: f32) -> String {
    let hz = dsp::mixer::eq_frequency((eq_graph_pos(g, x) * 65536.0).round() as i32);
    format!("{hz:.0}Hz  Tweak band {}", eq_band_at(s, g, x) + 1)
}

/// Dragging on the graph: band `band` of track `t` moves to the cursor, its frequency across and its gain up and down,
/// with a magnetic 0 dB detent near the horizontal center line.
pub fn eq_graph_drag(s: &mut State, t: u16, band: u8, g: ui::Rect, (x, y): (f32, f32)) {
    s.set_knob(KnobId::Eq(t, band, 1), eq_graph_pos(g, x));
    let raw_gain = (eq_graph_db(g, y) / 18.0 + 1.0) / 2.0;
    let half = (g.h / 2.0 - 4.0).max(1.0);
    let gain = ui::magnetic_detent(0.5, raw_gain - 0.5, 0.5, 2.0 / half, 3.5 / half);
    s.set_knob(KnobId::Eq(t, band, 0), gain);
}

/// Right click on a mixer control. Returns false when it is not handled here (knob menus).
fn routing_menu(dst: u16, at: (f32, f32)) -> Popup {
    let items = vec![
        PItem::new(
            "Route to this track",
            Cmd::Mixer(MCmd::Route {
                dst,
                only: false,
                side: false,
            }),
        ),
        PItem::new(
            "Route to this track only",
            Cmd::Mixer(MCmd::Route {
                dst,
                only: true,
                side: false,
            }),
        ),
        PItem::sep(),
        PItem::new(
            "Sidechain to this track",
            Cmd::Mixer(MCmd::Route {
                dst,
                only: false,
                side: true,
            }),
        ),
        PItem::new(
            "Sidechain to this track only",
            Cmd::Mixer(MCmd::Route {
                dst,
                only: true,
                side: true,
            }),
        ),
    ];
    Popup {
        x: at.0,
        y: at.1,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

pub fn right(app: &mut App, h: MHit) -> bool {
    let at = app.mouse;
    let s = &mut app.state;
    match h {
        MHit::Strip(n) => {
            if !is_selected(s, n) {
                select(s, n, false);
            }
            s.playlist.popup = Some(track_menu(s, n, at.0, at.1));
        }
        MHit::Add => s.playlist.popup = Some(track_menu(s, s.selected_mixer, at.0, at.1)),
        // The file and folder of the track's next recording (spec: audio/disk-recording.md §3).
        MHit::Arm(n) => app.choose_rec_file(n),
        MHit::Led(n) => selection::led_right(s, n),
        MHit::Route(dst) | MHit::RoutingMenu(dst) => {
            s.playlist.popup = Some(routing_menu(dst, at));
        }
        // The slot's plugin menu, like a left click (spec: ui/plugin-menu.md §1).
        MHit::SlotArrow(i) => {
            let t = s.selected_mixer;
            if slot_name(&s.session, t, i).is_some() {
                app.state.playlist.popup = Some(slot_menu(app, i, at.0, at.1));
            } else {
                effect_palette(app, i, at);
            }
        }
        MHit::SlotName(i) => {
            let t = s.selected_mixer;
            if slot_name(&s.session, t, i).is_some() {
                s.session
                    .fx_requests
                    .push(FxReq::Show { track: t, slot: i });
            } else {
                effect_palette(app, i, at);
            }
        }
        MHit::SlotLed(i) => {
            // Solo the slot: the track's other slots are bypassed (§7).
            let t = s.selected_mixer;
            track_ids(s);
            if let (Some(m), Some(id)) = (track(&s.session, t), id_of(s, t)) {
                let n = m.slots.len();
                let only = (0..n).all(|k| m.slot_on(k) == (k == usize::from(i)));
                let c = (0..n as u8)
                    .map(|k| Command::SetSlot {
                        track: id,
                        slot: k,
                        enabled: Some(only || k == i),
                        mix: None,
                        name: None,
                        color: None,
                        sidechain: None,
                        auto_bypass: None,
                        threaded: None,
                    })
                    .collect();
                if let Some(e) = apply(s, SLOT, c) {
                    s.message = Some(e);
                }
            }
        }
        MHit::Solo(n) => {
            select(s, n, false);
            s.playlist.popup = Some(track_menu(s, n, at.0, at.1));
        }
        MHit::Latency(n) => {
            select(s, n, false);
            s.playlist.popup = Some(latency_menu(&s.session, n, false, at.0, at.1));
        }
        MHit::InLatency => {
            s.playlist.popup = Some(latency_menu(&s.session, s.selected_mixer, true, at.0, at.1))
        }
        MHit::OutLatency => {
            s.playlist.popup = Some(latency_menu(
                &s.session,
                s.selected_mixer,
                false,
                at.0,
                at.1,
            ))
        }
        _ => return false,
    }
    true
}

/// Middle click: rename a filled slot (§7).
pub fn middle(app: &mut App, h: MHit) -> bool {
    if let MHit::SlotName(i) = h {
        let t = app.state.selected_mixer;
        if slot_name(&app.state.session, t, i).is_some() {
            let at = app.mouse;
            crate::playlist::start_edit(&mut app.state, EditTarget::SlotName(t, i), at);
            return true;
        }
    }
    false
}

/// The wheel over effect slot `slot` of the current track (§7): what the slot holds, an effect or nothing, trades places
/// with its neighbour, one slot per notch, up for `notches` > 0. Sets `app.warp` to keep the moved slot under the cursor
/// (preserving horizontal position and relative vertical offset inside the row); on backends without cursor
/// repositioning (Wayland), `wheel_grab` preserves both consecutive wheel steps and a visual highlight on the moved slot.
pub fn slot_wheel(app: &mut App, slot: u8, notches: i32) {
    let at = app.mouse;
    let t = app.state.selected_mixer;
    let mut slot = match app.state.mixer.wheel_grab {
        Some((gt, g, m)) if gt == t && m == at => g,
        _ => slot,
    };
    let start_slot = slot;
    let n_slots =
        track(&app.state.session, t).map_or(model::DEFAULT_MIXER_SLOTS, |m| m.slots.len()) as i32;
    let d: i8 = if notches > 0 { -1 } else { 1 };
    for _ in 0..notches.unsigned_abs() {
        let to = i32::from(slot) + i32::from(d);
        if !(0..n_slots).contains(&to) {
            break;
        }
        run(app, MCmd::SlotMove(slot, d));
        slot = to as u8;
    }
    app.state.mixer.wheel_grab = Some((t, slot, at));
    if slot != start_slot {
        let slot_rect = |k: u8| {
            app.hits.iter().rev().find_map(|h| match h.action {
                crate::app::Action::Mix(MHit::SlotName(s) | MHit::SlotArrow(s)) if s == k => {
                    Some(h.rect)
                }
                _ => None,
            })
        };
        if let (Some(r_from), Some(r_to)) = (slot_rect(start_slot), slot_rect(slot)) {
            let rel_y = (at.1 - r_from.y).clamp(0.0, r_to.h);
            app.warp = Some((at.0, r_to.y + rel_y));
        }
        let hint = match slot_name(&app.state.session, t, slot) {
            Some(name) => format!("FX slot {}  {name}", slot + 1),
            None => format!("FX slot {} options", slot + 1),
        };
        app.hint = std::borrow::Cow::Owned(hint);
    }
}

pub(super) fn start_rename(s: &mut State, n: u16, at: (f32, f32)) {
    crate::playlist::start_edit(s, EditTarget::MixerName(n), at);
}

/// Create group..., Enter in its name box: names track `n` (an empty box keeps its name) and turns Separator on
/// for the first target track and for the track after the last one, as one undo step (spec: ui/mixer.md §6.1).
pub fn create_group(s: &mut State, n: u16, text: &str) {
    track_ids(s);
    let tg: Vec<u16> = targets(s, n).into_iter().filter(|&t| t > 0).collect();
    let (Some(&a), Some(&b)) = (tg.iter().min(), tg.iter().max()) else {
        return;
    };
    let last = inserts(&s.session);
    let def = format!("Bus {n}");
    let name = text.trim().to_string();
    let mut c = Vec::new();
    if !name.is_empty() {
        c.extend(set_track!(s, n, name: if name == def { String::new() } else { name }));
    }
    c.extend(
        [a, b + 1]
            .into_iter()
            .filter(|&t| t <= last)
            .filter_map(|t| set_track!(s, t, separator: true)),
    );
    if let Some(e) = apply(s, "Create group", c) {
        s.message = Some(e);
    }
}

/// Right click on a LED (§3): solo, or back to all on when it already is the only one audible.
pub fn solo(s: &mut State, n: u16) {
    solo_with(s, n, false);
}
