// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Match the dark input surface used by Settings search.
pub(super) fn value_field(ui: &mut Ui, r: Rect, hovered: bool) {
    let t = ui.t;
    let border = if hovered {
        t.window_border
    } else {
        t.window_border.mix(t.window_body, 0.55)
    };
    ui::kit::bordered(ui.c, r, ui::kit::METRICS.radius, border, t.sunken_dark);
}

/// What a knob on the band at (`cx`, `cy`) draws this frame (`State::knob_in`, which takes window px; the band has its
/// own scale).
pub(super) fn shown_on_band(ui: &Ui, s: &State, id: crate::knobs::KnobId, cx: f32, cy: f32) -> f32 {
    let k = ui.k;
    let r = 16.0;
    s.knob_in(
        id,
        Rect::new((cx - r) * k, (cy - r) * k, 2.0 * r * k, 2.0 * r * k),
    )
}

/// Main volume (project value; spec: audio/mixer.md "Main volume"), anchored to its panel slot centre.
pub(super) fn volume(ui: &mut Ui, c: &Ctx) {
    use crate::knobs::KnobId;
    let (a, s) = (c.a, c.s);
    let slot = a.span(300.0, 339.0, 41.0, 82.0);
    let (cx, cy) = (slot.cx().round(), slot.cy().round());
    ui.hit(
        slot.inset(2.0),
        Action::Knob(KnobId::MasterVol),
        s.knob_text(KnobId::MasterVol),
    );
    let shown = shown_on_band(ui, s, KnobId::MasterVol, cx, cy);
    super::super::knob(ui, cx, cy, 14.0, shown, false);
}

/// Main pitch (project value; spec: audio/voice-levels.md), anchored to its panel slot centre.
pub(super) fn pitch(ui: &mut Ui, c: &Ctx) {
    use crate::knobs::KnobId;
    let (a, s) = (c.a, c.s);
    let slot = a.span(339.0, 378.0, 41.0, 82.0);
    let (cx, cy) = (slot.cx().round(), slot.cy().round());
    ui.hit(
        slot.inset(2.0),
        Action::Knob(KnobId::MasterPitch),
        s.knob_text(KnobId::MasterPitch),
    );
    let shown = shown_on_band(ui, s, KnobId::MasterPitch, cx, cy);
    super::super::knob(ui, cx, cy, 14.0, shown, true);
}

/// Song position slider (spec: ui/song-position-slider.md): the handle follows the playhead while playing.
pub(super) fn song_pos(ui: &mut Ui, c: &Ctx) {
    let (a, s, f) = (c.a, c.s, c.f);
    let sp = a.r(crate::song_pos_ui::PANEL);
    let range = crate::song_pos_ui::range(s);
    let pos = crate::song_pos_ui::shown(s, f.playing, f.song, f.tick, f.song_pos_drag);
    ui.live(Live::Clock, sp);
    match range {
        Some(_) => {
            ui.hit(sp, Action::SongPos, crate::song_pos_ui::hint(s, pos));
        }
        // An empty playlist in SONG mode: nothing to move through.
        None => {
            ui.hit(sp, Action::Swallow, "Song position: the arranger is empty");
        }
    }
    let hx = range.map(|len| a.x(crate::song_pos_ui::handle_x(pos, len).round()));
    let y = |v: f32| a.y(v);
    let x0 = a.x(394.0);
    ui.c.fill_rect(Rect::new(x0, y(60.0), 172.0, 4.0), ui.t.s(0x343739));
    match hx {
        Some(hx) => {
            let green = ui.t.a(0xa8e44a);
            ui.c.fill_rect(Rect::new(x0, y(60.0), hx - x0, 4.0), green);
            ui.c.fill_circle(hx + 0.5, y(62.0), 6.5, ui.t.s(0x1c1f21));
            ui.c.fill_circle(hx + 0.5, y(62.0), 5.5, ui.t.s(0x26292b));
            ui.c.fill_rect(Rect::new(hx, y(56.0), 1.0, 2.0), ui.t.s(0x9a9d9f));
            ui.c.fill_rect(Rect::new(hx, y(58.0), 1.0, 7.0), green);
            ui.c.fill_rect(Rect::new(hx, y(65.0), 1.0, 3.0), ui.t.s(0x686b6d));
        }
        None => {
            ui.c.fill_rect(a.r(Rect::new(395.0, 56.0, 1.0, 12.0)), ui.t.s(0x282b2d))
        }
    }
}

/// Mode buttons (spec: ui/main-window.md §3). Typing keyboard, auto scrolling (spec: ui/auto-scrolling.md), step edit
/// (spec: ui/step-edit.md), enable groups (spec: ui/enable-groups.md) and multilink (spec: ui/remote-control.md §4)
/// work.
pub(super) fn modes(ui: &mut Ui, c: &Ctx) -> bool {
    let (a, s) = (c.a, c.s);
    for (i, (icon, hint)) in [
        (
            Icon::TypingKeyboard,
            "Typing keyboard to piano keyboard (Ctrl+T)",
        ),
        (
            Icon::AutoScroll,
            "Auto scrolling - right-click for continuous scrolling",
        ),
        (Icon::StepEdit, "Step editing (Ctrl+E)"),
        (Icon::Link, "Enable groups (Shift+Alt+G)"),
        (Icon::MidiControl, "Multilink to controllers (Ctrl+J)"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = a.r(btn(580.0 + 33.0 * i as f32, 45.0));
        if r.right() > c.fit {
            return false;
        }
        let (on, action) = match i {
            0 => (s.toggles.contains(&"typing"), Action::Typing),
            1 => (crate::autoscroll::on(), Action::AutoScroll),
            2 => (
                crate::step_edit::on(&crate::settings_file::store()),
                Action::StepEdit,
            ),
            3 => (crate::enable_groups::on(), Action::EnableGroups),
            _ => (s.multilink.on, Action::Multilink),
        };
        let id = match i {
            0 => "global_typing",
            2 => "global_step_edit",
            3 => "global_groups",
            4 => "global_multilink",
            _ => "",
        };
        tool_button(
            ui,
            r,
            icon,
            on,
            action,
            c.s.settings.bindings.hint(id, hint),
        );
    }
    true
}

/// Snap panel (spec: ui/global-snap.md §1): the magnet turns snapping on / off, the combo holds the global snap.
pub(super) fn snap(ui: &mut Ui, c: &Ctx) {
    let (t, a, s) = (ui.t, c.a, c.s);
    let global = s.global_snap.now;
    let on = global != crate::playlist::Snap::None;
    ui.hit(
        a.span(746.0, 767.0, 50.0, 72.0),
        Action::GlobalSnapToggle,
        crate::snap::MAGNET_HINT,
    );
    let magnet = t.tx(if on { 0x8b959c } else { 0x52585c });
    icons::draw(ui.c, Icon::Magnet, a.span(748.0, 766.0, 52.0, 70.0), magnet);
    let snap = a.span(768.0, 830.0, 50.0, 72.0);
    let hov = ui.hit(snap, Action::GlobalSnap, crate::snap::HINT);
    value_field(ui, snap, hov);
    // The longest labels ("1/6 step") are narrowed to fit before the arrow.
    let label = global.label();
    let room = snap.w - 5.0 - 14.0;
    let font = if ui.c.text_width(Font::new(16), label) <= room {
        Font::new(16)
    } else {
        Font::condensed(16, 6)
    };
    ui.c.text_mid(font, snap.x + 5.0, snap.cy(), t.glyph, label);
    let open = ui.menu_open_at(snap);
    ui.menu_arrow(
        snap.right() - 8.0,
        snap.cy(),
        ui::kit::MenuIndicator::triangle(3.5),
        snap,
        hov,
        open,
        t.glyph_dim,
    );
}

/// Pattern selector (to the "+", x 962).
pub(super) fn pattern(ui: &mut Ui, c: &Ctx) {
    let (t, a, s) = (ui.t, c.a, c.s);
    let prev = a.span(838.0, 851.0, 47.0, 76.0);
    let hov = ui.hit(prev, Action::PatternPrev, "Pattern options"); // spec: ui/pattern-menu.md §1
    let ink = super::super::toolbar_face(ui, prev, super::super::Look::Off);
    let open = s.menu_open == Some(menus::PROJECT_MENU) && s.pat_ui.menu_at.is_some();
    ui.menu_caret(prev.inset(2.0), prev, hov, open, ink);
    let pb = a.span(855.0, 948.0, 47.0, 76.0);
    let hov = ui.hit(
        pb,
        Action::PatternNext,
        crate::patterns::name_of(&s.session, s.pattern().max(1)),
    );
    value_field(ui, pb, hov);
    let name = s
        .session
        .project
        .patterns
        .iter()
        .find(|p| p.number == s.pattern())
        .and_then(|p| p.name.clone())
        .unwrap_or_else(|| format!("Pattern {}", s.pattern()));
    // Right-aligned before the spin arrow; a name too long for that keeps its start and is cut at the arrow, as FL
    // cuts long labels (long names were not measured here: Haze's choice).
    let pf = Font::condensed(21, 7);
    let end = pb.right() - 11.0;
    // Level with the + after it (the box and the button share y 50..72, middle 61.5).
    let ty = pb.cy() - ui.c.cap_mid(pf);
    if ui.c.text_width(pf, &name) <= end - (pb.x + 2.0) {
        ui.c.push_clip(pb.inset(2.0));
        ui.c.text_right(pf, end, ty, t.glyph, &name);
        ui.c.pop_clip();
    } else {
        ui.c.text_clip(pf, pb.x + 4.0, ty, end - (pb.x + 4.0), t.glyph, &name);
    }
    let add = Rect::new(pb.right() + 2.0, pb.y + 3.0, 16.0, (pb.h - 6.0).max(16.0));
    crate::views::plus_button(
        ui,
        add,
        Action::PatternAdd,
        "New pattern (find first / next empty)",
    );
}

/// Window buttons `which` of the row of nine (spec: ui/toolbar-buttons.md §2; right clicks in `App::toolbar_right`):
/// the window buttons are the first five, the pickers and tools the rest.
pub(super) fn window_buttons(ui: &mut Ui, c: &Ctx, which: Range<usize>) -> bool {
    let a = c.a;
    let wins = [
        (
            Icon::Playlist,
            Action::ToggleWin(Win::Playlist),
            "Arranger / Maximize arranger (F5)",
        ),
        (
            Icon::PianoRoll,
            Action::ToggleWin(Win::PianoRoll),
            "Piano roll / Maximize Piano roll (F7)",
        ),
        (
            Icon::ChannelRack,
            Action::ToggleWin(Win::ChannelRack),
            "Channel rack (F6)",
        ),
        (Icon::Mixer, Action::ToggleWin(Win::Mixer), "Mixer (F9)"),
        (
            Icon::Browser,
            Action::ToggleWin(Win::Browser),
            "Browser / Plugin palette (Alt+F8)",
        ),
        (
            Icon::Project,
            Action::ProjectPicker,
            "Clip palette / Plugin palette (Ctrl+F8)",
        ),
        (Icon::Plug, Action::PickerOpen, "Plugin palette (F8)"),
        (
            Icon::Kick,
            Action::ToggleWin(Win::Tapper),
            "Tap tempo (Ctrl+F5)",
        ),
        (
            Icon::Touch,
            Action::ToggleWin(Win::Touch),
            "Touch controller (Alt+F7)",
        ),
        (Icon::Settings, Action::OpenSettings, "Settings (Ctrl+,)"),
    ];
    for (i, (icon, action, hint)) in wins
        .into_iter()
        .enumerate()
        .filter(|(i, _)| which.contains(i))
    {
        let r = a.r(btn(973.0 + 33.0 * i as f32, 45.0));
        if r.right() > c.fit {
            return false;
        }
        let id = [
            "global_playlist",
            "global_piano",
            "global_rack",
            "global_mixer",
            "global_browser",
            "global_project_picker",
            "global_plugin_picker",
            "global_tapper",
            "global_touch",
            "global_settings",
        ][i];
        let hov = ui.hit(r, action.clone(), c.s.settings.bindings.hint(id, hint));
        let active = (icon == Icon::Settings && c.s.settings.open) || ui.down(r, &action);
        super::super::lit_button(
            ui,
            r,
            icon,
            if active {
                super::super::Look::Hot
            } else {
                super::super::Look::Off
            },
            super::super::Look::Hot,
            hov && !active,
        );
    }
    // FL's news panel (x 1304..1470, with its separator) is left out: it suggested an online service Haze
    // does not have. A tips panel may take its place (spec: ui/main-window.md §3).
    true
}
