// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Unified window channel strip drawn for inline sampler windows, matching `plugin_window::strip`.

use ui::{kit, tabler as tb, Rect};

use crate::app::{Action, State, Ui};
use crate::knobs::KnobId;
use crate::plugin_window as pw;

const STRIP: f32 = haze_sampler::view::STRIP_ROWS as f32;

/// The hosted sampler bitmap, controls and pointer input share this transform.
/// The editor retains its native size when the window has extra space.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SamplerViewport {
    pub rect: Rect,
    pub scale: f32,
}

impl SamplerViewport {
    pub(crate) fn new(body: Rect) -> Option<Self> {
        use haze_sampler::view::{EDITOR_H, EDITOR_W};
        let scale = (body.w / EDITOR_W as f32)
            .min(body.h / EDITOR_H as f32)
            .clamp(0.0, 1.0);
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let (width, height) = (EDITOR_W as f32 * scale, EDITOR_H as f32 * scale);
        let rect = Rect::new(body.cx() - width * 0.5, body.y, width, height);
        Some(Self { rect, scale })
    }

    /// Maps coordinates from the sampler's uncropped editor to the host window.
    #[allow(dead_code)]
    pub(crate) fn at(self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        use haze_sampler::view::{CROP_X, CROP_Y};
        Rect::new(
            self.rect.x + (x - CROP_X as f32) * self.scale,
            self.rect.y + (y - CROP_Y as f32) * self.scale,
            w * self.scale,
            h * self.scale,
        )
    }
}

pub(crate) fn track_label(s: &State, track: u16) -> String {
    let base = crate::views::rack::insert_name(track);
    s.session
        .project
        .mixer
        .iter()
        .find(|m| m.index == track)
        .and_then(|m| m.name.as_ref())
        .filter(|name| !name.is_empty())
        .map_or(base.clone(), |name| {
            if name.eq_ignore_ascii_case(&base) {
                base.clone()
            } else {
                format!("{base} · {name}")
            }
        })
}

/// Paint the unified Haze window channel strip (tabs + ON / PAN / VOL / PITCH / RANGE / TRACK)
/// using the exact same components as `plugin_window::painting::strip`.
pub(crate) fn paint(ui: &mut Ui, s: &State, row: usize, body: Rect, active_tab: u8) {
    let Some(ch) = s.session.project.channels.get(row) else {
        return;
    };
    let Some(viewport) = SamplerViewport::new(body) else {
        return;
    };
    let k = viewport.scale;
    let strip = Rect::new(viewport.rect.x, viewport.rect.y, viewport.rect.w, STRIP * k);

    // Unified dark strip frame matching `plugin_window::strip`.
    ui.c.fill_rect(strip, pw::c_strip());
    ui.c.fill_rect(Rect::new(strip.x, strip.y, strip.w, k), pw::c_strip_line());
    ui.c.fill_rect(
        Rect::new(strip.x, strip.bottom() - k, strip.w, k),
        pw::c_strip_line(),
    );

    // Unified page tabs (Sample / Envelope) on the left — clicks fall through to `Action::InlinePlugin(row)`.
    for (i, icon) in [&tb::WAVE_SINE, &tb::TIMELINE].into_iter().enumerate() {
        let cell = Rect::new(
            strip.x + (3.0 + 45.0 * i as f32) * k,
            strip.y + k,
            45.0 * k,
            strip.h - 2.0 * k,
        );
        let active = usize::from(active_tab) == i;
        if active {
            ui.c.fill_rect(cell, pw::c_body());
        }
        let col = if active {
            ui.t.a(0x49f1b1)
        } else {
            pw::c_icon()
        };
        pw::icon_at(ui.c, icon, cell.cx(), cell.cy(), 26.0 * k, col);
    }

    // Right-aligned unified channel controls (identical geometry & rendering to `plugin_window::strip`).
    let right = strip.right();
    let dx = right - pw::STRIP_RIGHT;
    let cy = strip.y + 19.0 * k;
    let cap_y = strip.y + 33.0 * k;

    // ON LED
    let lx = 349.0 + dx;
    let on_hit = Rect::new(lx - 12.0, strip.y + 4.0, 24.0, strip.h - 8.0);
    let on_hov = ui.hit(on_hit, Action::ChannelEnable(row), "Channel on / off");
    kit::led(
        ui.c,
        ui.t,
        lx,
        cy,
        7.5,
        kit::State::hover(on_hov).with_on(ch.enabled),
    );
    pw::caption_at(ui.c, lx, cap_y, "ON");

    // RANGE LCD box (sits under the PITCH knob, matching `plugin_window::strip`).
    let range_r = Rect::new(455.0 + dx, strip.y + 8.0, 43.0, 23.0);
    pw::value_box(ui.c, range_r, &ch.misc.pitch_range.to_string());

    // PAN / VOL / PITCH metallic knobs
    let pitch_pos = 0.5 + ch.pitch_cents as f32 / (200.0 * f32::from(ch.misc.pitch_range.max(1)));
    for (x, cap, action, pos, bipolar, dot_hex) in [
        (
            383.0,
            "PAN",
            Action::Knob(KnobId::ChanPan(row)),
            s.knob(KnobId::ChanPan(row)),
            true,
            0x43aebd,
        ),
        (
            417.0,
            "VOL",
            Action::Knob(KnobId::ChanVol(row)),
            s.display_knob(KnobId::ChanVol(row)),
            false,
            0x47f49a,
        ),
        (
            455.0,
            "PITCH",
            Action::SamplerPitch(row),
            pitch_pos,
            true,
            0xbb465f,
        ),
    ] {
        let kx = x + dx;
        let hit_r = Rect::new(kx - 14.0, strip.y + 4.0, 28.0, strip.h - 8.0);
        let hint = match &action {
            Action::Knob(id) => s.knob_text(*id),
            _ => format!("Channel pitch: {:+} cents", ch.pitch_cents),
        };
        let _hov = ui.hit(hit_r, action, hint);
        pw::knob(ui.c, kx, cy, pos.clamp(0.0, 1.0), bipolar, ui.t.a(dot_hex));
        pw::caption_at(ui.c, if cap == "PITCH" { kx - 3.0 } else { kx }, cap_y, cap);
    }
    pw::caption_at(ui.c, 484.0 + dx, cap_y, "RANGE");

    // TRACK LCD box
    let track_r = Rect::new(517.0 + dx, strip.y + 8.0, 41.0, 23.0);
    let track_hit = Rect::new(
        track_r.x - 2.0,
        strip.y + 4.0,
        track_r.w + 4.0,
        strip.h - 8.0,
    );
    let track_hov = ui.hit(
        track_hit,
        Action::SamplerRoute(row),
        format!(
            "Target mixer track: {} (scroll, drag or double-click to edit)",
            track_label(s, ch.mixer_track)
        ),
    );
    let track_text = if ch.mixer_track == 0 {
        "---".to_string()
    } else {
        ch.mixer_track.to_string()
    };
    pw::value_box(ui.c, track_r, &track_text);
    if track_hov {
        ui.c.stroke_rrect(
            track_r.inset(0.5),
            4.0,
            1.0,
            ui.t.h(0xf5b338).with_alpha(155),
        );
    }
    pw::caption_at(ui.c, 537.0 + dx, cap_y, "TRACK");
}
