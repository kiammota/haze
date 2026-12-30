// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub fn point_menu(s: &State, ch: u16, i: usize, x: f32, y: f32) -> Popup {
    let a = s.session.project.automation(ch);
    let n = a.map_or(0, |a| a.points.len());
    let mode = a.and_then(|a| a.points.get(i)).map(|p| p.mode);
    let title = PItem {
        head: true,
        ..PItem::new(format!("Point {}/{}", i + 1, n), Cmd::Nothing)
    };
    let mut items = vec![title, PItem::new("Delete", Cmd::PointDelete(ch, i))];
    items.push(PItem::head("Mode"));
    for m in AutoMode::MENU {
        items.push(
            PItem::new(m.name(), Cmd::PointMode(ch, i, m)).mark(Mark::Radio(mode == Some(m))),
        );
    }
    items.push(PItem::sep());
    items.push(PItem::new("Copy value", Cmd::PointCopy(ch, i)));
    items.push(if s.value_clip.is_some() {
        PItem::new(paste_label(s), Cmd::PointPaste(ch, i))
    } else {
        PItem::new("Paste value", Cmd::Nothing).off()
    });
    items.push(PItem::new("Enter value...", Cmd::PointValue(ch, i)));
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// "Paste value" with the copied value as a percentage, as FL writes it ("Paste value (23%)").
pub fn paste_label(s: &State) -> String {
    match s.value_clip {
        Some(v) => format!("Paste value ({}%)", (v * 100.0).round()),
        None => "Paste value".to_string(),
    }
}

pub fn track_menu(s: &State, t: u16, x: f32, y: f32) -> Popup {
    let on = track_on(&s.session, t);
    let opacity = track_info(&s.session, t).map_or(100, |track| track.opacity);
    let colors: Vec<PItem> = [
        ("Default", None),
        ("Red", Some(Rgb::new(0xa0, 0x40, 0x40))),
        ("Orange", Some(Rgb::new(0xb0, 0x6c, 0x34))),
        ("Green", Some(Rgb::new(0x5a, 0x8c, 0x4a))),
        ("Teal", Some(Rgb::new(0x3c, 0x7c, 0x78))),
        ("Blue", Some(Rgb::new(0x48, 0x6c, 0xa4))),
        ("Purple", Some(Rgb::new(0x80, 0x52, 0x84))),
    ]
    .into_iter()
    .map(|(n, c)| PItem::new(n, Cmd::TrackColor(t, c)))
    .collect();
    let transparency: Vec<PItem> = [
        ("Solid", 100),
        ("75%", 75),
        ("50%", 50),
        ("25%", 25),
        ("Transparent", 0),
    ]
    .into_iter()
    .map(|(name, value)| {
        PItem::new(name, Cmd::TrackOpacity(t, value)).mark(Mark::Radio(opacity == value))
    })
    .collect();
    let items = vec![
        PItem::head("Track"),
        PItem::new("Rename...", Cmd::TrackRename(t)),
        PItem::sub("Color", colors),
        PItem::sub("Transparency", transparency),
        PItem::sub(
            "Track mode",
            crate::track_links_ui::mode_items(s, t, |m| Cmd::TrackMode(t, m)),
        ),
        PItem::sub(
            "Activity indicators (global)",
            vec![
                PItem::new(
                    "Peak meter",
                    Cmd::ActivityMode(crate::activity::ActivityMode::PeakMeter),
                )
                .mark(Mark::Radio(
                    s.activity_mode == crate::activity::ActivityMode::PeakMeter,
                )),
                PItem::new(
                    "Activity light",
                    Cmd::ActivityMode(crate::activity::ActivityMode::ActivityLight),
                )
                .mark(Mark::Radio(
                    s.activity_mode == crate::activity::ActivityMode::ActivityLight,
                )),
            ],
        ),
        PItem::sep(),
        PItem::new("Mute", Cmd::TrackMute(t)).mark(Mark::Check(!on)),
        PItem::new("Solo", Cmd::TrackSolo(t)).mark(Mark::Check(
            s.playlist.solo.as_ref().is_some_and(|x| x.0 == t),
        )),
        PItem::new("Mute all clips", Cmd::TrackMuteClips(t, true)),
        PItem::new("Unmute all clips", Cmd::TrackMuteClips(t, false)),
        PItem::sep(),
        PItem::new("Group with above track", Cmd::TrackGroup(t)).mark(Mark::Check(
            track_info(&s.session, t).is_some_and(|x| x.grouped),
        )),
        PItem::new("Collapse group", Cmd::GroupCollapse(t)).mark(Mark::Check(
            group_track(&s.session, t)
                .or(Some(t))
                .and_then(|g| track_info(&s.session, g))
                .is_some_and(|x| x.collapsed),
        )),
        PItem::new("Merge pattern clips", Cmd::MergeTrack(t)),
        PItem::sep(),
        PItem::new("Insert one", Cmd::TrackInsert(t)),
        PItem::new("Delete one", Cmd::TrackDelete(t)),
        PItem::new("Move up", Cmd::TrackUp(t)),
        PItem::new("Move down", Cmd::TrackDown(t)),
        PItem::new("Clone...", Cmd::CloneTrack(t)),
        PItem::new(
            if is_track_selected(s, t) && selected_tracks(s).len() > 1 {
                "Reset selected tracks to default"
            } else {
                "Reset track to default"
            },
            Cmd::TrackReset(t),
        ),
        PItem::sep(),
        PItem::sub("Performance settings", perf_items(&s.session, t)),
    ];
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// The actions a time marker can take, as its menu lists them (§7a), with their kinds (spec: flp/events/playlist.md
/// "Marker kinds").
pub const MARKER_ACTIONS: [(&str, u8); 9] = [
    ("None", TimeMarker::PLAIN),
    ("Start", TimeMarker::START),
    ("Loop", TimeMarker::LOOP),
    ("Marker loop", TimeMarker::MARKER_LOOP),
    ("Marker skip", TimeMarker::SKIP),
    ("Marker pause", TimeMarker::PAUSE),
    ("Time signature", TimeMarker::SIGNATURE),
    ("Start recording", TimeMarker::PUNCH_IN),
    ("Stop recording", TimeMarker::PUNCH_OUT),
];

/// The marker row's own items (§7a), acting at `tick`: away from the markers they are its whole menu.
pub fn lane_items(tick: u32) -> Vec<PItem> {
    vec![
        PItem::new("Add marker...", Cmd::MarkerAddAt(tick)),
        PItem::new("Add time signature...", Cmd::MarkerSigAt(tick)),
        PItem::new("Place loop", Cmd::PlaceLoopAt(tick)),
    ]
}

pub fn lane_menu(tick: u32, x: f32, y: f32) -> Popup {
    Popup {
        x,
        y,
        items: lane_items(tick),
        sub: None,
        scroll: [0; 2],
    }
}

/// The short right-click menu of the toolbar's and the mixer's knobs and faders: "Reset" for a knob or fader,
/// "Create automation clip" (§8) and the initial value's items (`crate::init_ui::items`) when the control can be automated,
/// "Enter value..." when it takes one (spec: ui/type-in-value.md §8).
pub fn knob_menu(
    s: &State,
    auto: Option<(u32, String, f64)>,
    typein: Option<crate::typein::Target>,
    x: f32,
    y: f32,
) -> Popup {
    // Reset first, as on the rack's and the mixer's knobs (spec: ui/mixer.md §6.3, ui/channel-rack.md §19).
    let reset = match typein {
        Some(crate::typein::Target::Knob(k)) => Some(crate::knobs::Control::Knob(k)),
        Some(crate::typein::Target::Fader(t)) => Some(crate::knobs::Control::Fader(t)),
        _ => None,
    };
    let mut items: Vec<PItem> = reset
        .map(|c| PItem::new("Reset", Cmd::Reset(c)))
        .into_iter()
        .collect();
    let events = crate::events::menu_item(auto.as_ref(), None);
    if let Some((tgt, name, value)) = auto {
        let [init, delete] = crate::init_ui::items(s, Some((tgt, value)));
        items.extend([
            PItem::head("Automation"),
            PItem::new(
                "Create automation clip",
                Cmd::CreateAutomation(tgt, name, value),
            ),
            init,
            delete,
            events,
        ]);
    }
    if typein.is_some() {
        items.extend(crate::remote_ui::menu_items(typein));
    }
    if let Some(t) = typein {
        items.extend([
            PItem::head("Value"),
            PItem::new("Enter value...", Cmd::TypeIn(t)),
        ]);
    }
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Tension per logical pixel of a tension-handle drag, and dB per pixel of a gain drag (§9a, OS: FL's per-pixel
/// steps at 150 %).
pub(super) const TENSION_PER_PX: f32 = 0.28;
pub(super) const DB_PER_PX: f32 = 0.15;
/// Logical pixels of a crossfade-handle drag per unit of the later clip's gain at the middle (§9a, OS: 1/120 per
/// pixel).
pub(super) const XFADE_PX: f64 = 120.0;

/// The crossfade handle (§9a), drawn and grabbed alike: its x at the overlap's middle, the y of the later clip's gain
/// there (the big circle) and of the earlier clip's (the small ring), on `b`'s body.
pub fn xfade_handle(g: &PGeom, b: &Clip, x: &Xfade) -> (f32, f32, f32) {
    let body = g.body(b);
    let y = |v: f64| body.bottom() - v as f32 * body.h;
    (
        (x.x0 + x.x1) / 2.0,
        y(model::fade_curve(0.5, f64::from(x.t_in))),
        y(model::fade_curve(0.5, f64::from(x.t_out))),
    )
}

/// Radius of the crossfade handle's big circle, and how far from its middle a press grabs it.
pub const XFADE_R: f32 = 4.5;
pub(super) const XFADE_GRAB: f32 = 9.5;

/// The middle of a fade curve drawn across `body` from `x0` to `x1` (the same height for a fade-in and a fade-out).
pub fn fade_mid(body: Rect, x0: f32, x1: f32, tension: f32, _out: bool) -> (f32, f32) {
    let v = model::fade_curve(0.5, f64::from(tension)) as f32;
    ((x0 + x1) / 2.0, body.bottom() - v * body.h)
}

/// Anchor of an audio clip's gain handle: the horizontal center of the part of `body` visible inside `grid`, on the
/// body's bottom edge. `None` when no part of the clip is visible, so the handle is neither drawn nor hittable.
/// Rendering and hit testing both use this, so the hitbox always matches the drawn handle.
pub fn gain_handle_pos(body: Rect, grid: Rect) -> Option<(f32, f32)> {
    let visible_left = body.x.max(grid.x);
    let visible_right = body.right().min(grid.right());
    (visible_right > visible_left).then(|| ((visible_left + visible_right) * 0.5, body.bottom()))
}

/// Place the gain readout beside the pointer, keeping it inside the Playlist grid.
pub fn gain_tooltip_rect(mouse: (f32, f32), grid: Rect) -> Rect {
    let w = 76.0_f32.min(grid.w.max(0.0));
    let h = 20.0_f32.min(grid.h.max(0.0));
    let x = if mouse.0 + 10.0 + w <= grid.right() {
        mouse.0 + 10.0
    } else {
        mouse.0 - 10.0 - w
    };
    let y = if mouse.1 - 6.0 - h >= grid.y {
        mouse.1 - 6.0 - h
    } else {
        mouse.1 + 6.0
    };
    Rect::new(
        x.clamp(grid.x, (grid.right() - w).max(grid.x)),
        y.clamp(grid.y, (grid.bottom() - h).max(grid.y)),
        w,
        h,
    )
}

/// The handle of audio clip `i` under (x, y), if any (§9a).
pub fn handle_at(s: &State, g: &PGeom, i: usize, x: f32, y: f32) -> Option<Handle> {
    let c = clips(&s.session).get(i)?;
    if !is_audio_clip(&s.session, g, c)
        || c.muted
        || !matches!(
            s.playlist.tool,
            PlTool::Draw | PlTool::Paint | PlTool::Select
        )
    {
        return None;
    }
    let body = g.body(c);
    let (fx_in, fx_out) = fade_xs(&s.session, g, c);
    let near = |hx: f32, hy: f32, r: f32| (x - hx).abs() <= r && (y - hy).abs() <= r;
    // A crossfade's handle, on the later clip (§9a).
    if let Some(xf) = crossfade(&s.session, g, i).filter(|xf| xf.x1 - xf.x0 > 10.0) {
        let (hx, hy, _) = xfade_handle(g, c, &xf);
        if near(hx, hy, XFADE_GRAB) {
            return Some(Handle::Crossfade);
        }
    }
    if let Some((_, t)) = c
        .stored_fade_in()
        .filter(|_| !managed(&s.session, c, false))
    {
        let (mx, my) = fade_mid(body, body.x, fx_in, t, false);
        if fx_in - body.x > 10.0 && near(mx, my, 8.5) {
            return Some(Handle::TensionIn);
        }
    }
    if let Some((_, t)) = c
        .stored_fade_out()
        .filter(|_| !managed(&s.session, c, true))
    {
        let (mx, my) = fade_mid(body, fx_out, body.right(), t, true);
        if body.right() - fx_out > 10.0 && near(mx, my, 8.5) {
            return Some(Handle::TensionOut);
        }
    }
    if near(fx_in + 3.0, body.y + 3.0, 9.0) {
        return Some(Handle::FadeIn);
    }
    if near(fx_out - 3.0, body.y + 3.0, 9.0) {
        return Some(Handle::FadeOut);
    }
    if gain_handle_pos(body, g.grid).is_some_and(|(gx, gy)| near(gx, gy - 2.0, 9.5)) {
        return Some(Handle::Gain);
    }
    None
}

/// Hint text of a clip handle.
pub fn handle_hint(c: &Clip, h: Handle) -> String {
    match h {
        Handle::FadeIn => format!("Fade in: {:.0} ms", c.stored_fade_in().map_or(0.0, |f| f.0)),
        Handle::FadeOut => format!(
            "Fade out: {:.0} ms",
            c.stored_fade_out().map_or(0.0, |f| f.0)
        ),
        Handle::TensionIn => format!("Fade in tension: {:+.2}", c.fade_in_tension()),
        Handle::TensionOut => format!("Fade out tension: {:+.2}", c.fade_out_tension()),
        Handle::Gain => format!("Clip gain: {:+.1} dB", 20.0 * c.gain().log10()),
        Handle::Crossfade => format!("Crossfade tension: {:+.2}", c.fade_in_tension()),
    }
}

/// Edge of a clip under x: -1 left, 1 right, 0 body.
pub(super) fn edge(r: Rect, x: f32) -> i32 {
    let z = EDGE.min(r.w / 3.5);
    if x <= r.x + z {
        -1
    } else if x >= r.right() - z {
        1
    } else {
        0
    }
}
