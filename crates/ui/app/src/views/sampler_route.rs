//! Channel controls drawn over the sampler's page strip.

use ui::{kit, Font, Rect};

use crate::app::{Action, State, Ui};
use crate::knobs::KnobId;

const STRIP: f32 = lemon_sampler::view::STRIP_ROWS as f32;

/// The hosted sampler bitmap, controls and pointer input share this transform.
/// The editor retains its native size when the window has extra space.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SamplerViewport {
    pub rect: Rect,
    pub scale: f32,
}

impl SamplerViewport {
    pub(crate) fn new(body: Rect) -> Option<Self> {
        use lemon_sampler::view::{EDITOR_H, EDITOR_W};
        let scale = (body.w / EDITOR_W as f32).min(body.h / EDITOR_H as f32).clamp(0.0, 1.0);
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        let (width, height) = (EDITOR_W as f32 * scale, EDITOR_H as f32 * scale);
        let rect = Rect::new(body.cx() - width * 0.5, body.y, width, height);
        Some(Self { rect, scale })
    }

    /// Maps coordinates from the sampler's uncropped editor to the host window.
    pub(crate) fn at(self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        use lemon_sampler::view::{CROP_X, CROP_Y};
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
        .map_or(
            base.clone(),
            |name| if name.eq_ignore_ascii_case(&base) { base.clone() } else { format!("{base} · {name}") },
        )
}

/// Paint over the free part of the page strip. The sampler's page tabs remain interactive at the left.
pub(crate) fn paint(ui: &mut Ui, s: &State, row: usize, body: Rect) {
    let Some(ch) = s.session.project.channels.get(row) else { return };
    let Some(viewport) = SamplerViewport::new(body) else { return };
    let k = viewport.scale;
    let at = |x, y, w, h| viewport.at(x, y, w, h);
    let font = |size: f32| Font::new((size * k).round().max(7.0) as u16);
    let strip = at(99.0, 1.0, 465.0, STRIP - 1.0);
    ui.c.fill_rect(strip, kit::lemon::plug::STRIP);
    ui.c.fill_rect(Rect::new(strip.x, strip.bottom() - k, strip.w, k), kit::lemon::plug::STRIP_LINE);

    let on = at(108.0, 3.0, 52.0, 41.0);
    let hover = ui.hit(on, Action::ChannelEnable(row), "Channel on / off");
    kit::led(ui.c, ui.t, on.x + 10.0 * k, on.cy(), 6.0 * k, kit::State::hover(hover).with_on(ch.enabled));
    ui.c.text_center(font(11.0), Rect::new(on.x + 19.0 * k, on.y, 32.0 * k, on.h), ui.t.text, "ON");

    let pan = if ch.pan.abs() < 0.005 {
        "Center".into()
    } else {
        format!("{:.0}% {}", ch.pan.abs() * 100.0, if ch.pan < 0.0 { "L" } else { "R" })
    };
    for (x, name, value, action, pos, bipolar) in [
        (165.0, "PAN", pan, Action::Knob(KnobId::ChanPan(row)), s.knob(KnobId::ChanPan(row)), true),
        (
            263.0,
            "VOL",
            format!("{:.0}%", ch.volume * 100.0),
            Action::Knob(KnobId::ChanVol(row)),
            s.knob(KnobId::ChanVol(row)),
            false,
        ),
        (
            361.0,
            "PITCH",
            format!("{:+}c", ch.pitch_cents),
            Action::SamplerPitch(row),
            0.5 + ch.pitch_cents as f32 / (200.0 * f32::from(ch.misc.pitch_range.max(1))),
            true,
        ),
    ] {
        let r = at(x, 3.0, 94.0, 41.0);
        let hint = match &action {
            Action::Knob(id) => s.knob_text(*id),
            _ => format!("Channel pitch: {:+} cents", ch.pitch_cents),
        };
        let hover = ui.hit(r, action, hint);
        kit::knob(
            ui.c,
            ui.t,
            r.x + 15.0 * k,
            r.cy(),
            11.0 * k,
            pos.clamp(0.0, 1.0),
            bipolar,
            kit::KnobLook::Row,
            kit::State::hover(hover),
        );
        ui.c.text_center(font(10.0), at(x + 30.0, 5.0, 62.0, 16.0), ui.t.text_dim, name);
        ui.c.text_center(font(12.0), at(x + 30.0, 21.0, 62.0, 19.0), ui.t.text, &value);
    }
    let track = at(460.0, 3.0, 98.0, 41.0);
    let hover = ui.hit(
        track,
        Action::SamplerRoute(row),
        format!("Target mixer track: {} (scroll, drag or double-click to edit)", track_label(s, ch.mixer_track)),
    );
    ui.c.text_center(font(10.0), at(460.0, 3.0, 98.0, 17.0), ui.t.text_dim, "TRACK");
    let value_box = at(466.0, 20.0, 86.0, 21.0);
    ui.c.fill_rrect(value_box, 3.0 * k, if hover { ui.t.pill } else { kit::lemon::plug::FIELD });
    ui.c.stroke_rrect(value_box, 3.0 * k, k, kit::lemon::plug::FIELD_LINE);
    let text = if ch.mixer_track == 0 { "0 · Master".into() } else { ch.mixer_track.to_string() };
    ui.c.text_center(font(12.0), value_box, if hover { ui.t.pill_text } else { ui.t.text }, &text);
}
