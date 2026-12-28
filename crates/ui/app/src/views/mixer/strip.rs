// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

struct ChannelStrip<'a> {
    s: &'a State,
    track: Option<&'a model::MixerTrack>,
    n: u16,
    left: f32,
    width: f32,
    ly: &'a Ly,
}

impl ChannelStrip<'_> {
    fn center(&self) -> f32 {
        self.left + self.width / 2.0
    }

    fn header(&self, ui: &mut Ui) {
        let r = self.ly.header(self.left, self.width);
        let color = self.track.and_then(|m| m.color).map(crate::views::rgb).unwrap_or(ui.t.toolbar_edge);
        ui.c.fill_rect(r, ui.t.button);
        ui.c.fill_rect(Rect::new(r.x, r.y, r.w, 2.0), color);
        let number = if self.n == 0 { "M".to_string() } else { self.n.to_string() };
        let name = mx::name(&self.s.session, self.n);
        let font = Font::new(13);
        let label = format!("{number}  {name}");
        let label = fit_label(ui, font, &label, r.w - 8.0);
        ui.c.text_mid(font, r.x + 4.0, r.cy() + 1.0, ui.t.text, &label);
    }

    fn controls(&self, ui: &mut Ui) {
        let top = self.ly.top;
        let cx = self.center();
        let enabled = self.track.is_none_or(|m| m.enabled);
        let mute = Rect::new(cx - 27.0, top + 51.0, 25.0, 19.0);
        let solo = Rect::new(cx + 2.0, top + 51.0, 25.0, 19.0);
        let locked = self.track.is_some_and(|m| m.mute_lock);
        let face = if locked { Err(Icon::Lock) } else { Ok("M") };
        crate::views::action_button(
            ui,
            true,
            mute,
            Action::Mix(MHit::Led(self.n)),
            "Mute / enable",
            face,
            if locked { enabled } else { !enabled },
        );
        crate::views::action_button(
            ui,
            true,
            solo,
            Action::Mix(MHit::Solo(self.n)),
            "Solo",
            Ok("S"),
            mx::solo_active(self.s, self.n),
        );

        let pan = KnobId::MixPan(self.n);
        let y = top + 91.0;
        ui.hit(Rect::new(cx - 14.0, y - 14.0, 28.0, 28.0), Action::Knob(pan), self.s.knob_text(pan));
        crate::views::knob(ui, cx, y, 11.0, self.s.knob_at(pan, cx, y, 14.0), true);

        let db = Rect::new(self.left + 3.0, top + 106.0, self.width - 6.0, 18.0);
        let value = self.track.and_then(|m| m.volume).unwrap_or(0.8);
        if let Some(label) = fader_readout(value, ui.held(&Action::Fader(self.n))) {
            ui.c.text_center(Font::new(12), db, ui.t.text, &label);
        }
    }

    fn levels(&self, ui: &mut Ui) {
        let area = self.ly.levels();
        if area.h < 24.0 {
            return;
        }
        let cx = self.center();
        let (fader_x, meter_x) =
            if meter_left(self.s.mixer.layout) { (cx + 10.0, cx - 21.0) } else { (cx - 10.0, cx + 7.0) };
        let meter = Rect::new(meter_x, area.y, 14.0, area.h);
        ui::kit::sunken(ui.c, ui.t, meter, ui.t.sunken_dark);
        ui.live(Live::Meter, meter);
        let inner = meter.inset(2.0);
        if self.s.mixer.waveforms {
            wave(ui, self.s, self.n, inner);
        } else if let Some(m) = self.s.mixer.meters.get(usize::from(self.n)) {
            let cfg = &self.s.mixer.meter_cfg;
            let floor = cfg.v[meters::k::FLOOR_DB];
            let alt = crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE);
            let ys = |db| level_y(inner, db, floor, alt);
            for i in 0..2 {
                meter_bar(ui, (inner.x + 5.0 * i as f32, 5.0, inner.bottom()), m.db[i], m.hold[i], cfg, 1.0, &ys);
            }
        }

        let rail = Rect::new(fader_x - 3.0, area.y, 6.0, area.h);
        ui::kit::sunken(ui.c, ui.t, rail, ui.t.sunken_dark);
        for value in [1.0, 0.8, 0.6, 0.4, 0.2, 0.0] {
            let y = self.ly.fader_y(value);
            ui.c.fill_rect(Rect::new(fader_x - 9.0, y, 3.0, 1.0), ui.t.text_faint);
        }
        let value = self.track.and_then(|m| m.volume).unwrap_or(0.8) as f32;
        let hit = Rect::new(fader_x - 11.0, area.y, 22.0, area.h);
        let drawn = self.s.motion.borrow_mut().value(crate::motion::key(("fader", self.n)), value, hit);
        let y = self.ly.fader_y(drawn);
        ui.hit(hit, Action::Fader(self.n), mx::level_text("Volume", f64::from(value)));
        let cap = Rect::new(fader_x - 8.0, y - 12.0, 16.0, 24.0);
        crate::views::hover_look(ui, cap, |c, t, st| ui::kit::fader_handle(c, t, fader_x, y, false, st));
    }

    fn footer(&self, ui: &mut Ui) {
        let x = self.center();
        let bottom = self.ly.bottom;
        let armed = self.track.is_some_and(|m| m.armed);
        let arm = Rect::new(x - 23.0, bottom - 76.0, 20.0, 18.0);
        let hint = if armed {
            format!("Record to: {}", crate::track_rec_ui::armed_file(self.s, self.n))
        } else {
            "Arm disk recording".into()
        };
        let hov = ui.hit(arm, Action::Mix(MHit::Arm(self.n)), hint);
        let state = ui::kit::State::new(hov, ui.down(arm, &Action::Mix(MHit::Arm(self.n))), armed);
        ui::kit::button(ui.c, ui.t, arm, state);
        ui.c.text_center(Font::new(12), arm, ui.t.text, "R");
        let clock = Rect::new(x + 3.0, bottom - 76.0, 20.0, 18.0);
        let lat = self.track.map_or(0.0, |m| m.latency_out);
        let hov =
            ui.hit(clock, Action::Mix(MHit::Latency(self.n)), format!("Track latency  {}", mx::latency_text(lat)));
        let state = ui::kit::State::new(hov, ui.down(clock, &Action::Mix(MHit::Latency(self.n))), lat != 0.0);
        ui::kit::button(ui.c, ui.t, clock, state);
        icons::draw(ui.c, Icon::Countdown, clock.inset(3.0), ui.t.glyph);

        let cur = self.s.selected_mixer;
        if self.n == cur {
            down_arrow(ui, x, bottom - 38.0);
        } else if mx::send(&self.s.session, cur, self.n).is_some() {
            let id = KnobId::Send(cur, self.n);
            ui.hit(Rect::new(x - 13.0, bottom - 53.0, 26.0, 26.0), Action::Knob(id), self.s.knob_text(id));
            send_knob(ui, self.s, self.n, x, bottom - 40.0);
            let remove = Rect::new(x - 7.0, bottom - 65.0, 14.0, 10.0);
            let hov = ui.hit(remove, Action::Mix(MHit::Unroute(self.n)), "Remove send");
            ui::kit::triangle(ui.c, x, remove.cy(), 4.0, ui::kit::Dir::Up, if hov { ui.t.glyph } else { ui.t.accent });
        } else {
            let route = Rect::new(x - 10.0, bottom - 46.0, 20.0, 16.0);
            let hint =
                format!("Enable send from {} to {}", mx::name(&self.s.session, cur), mx::name(&self.s.session, self.n));
            let hov = ui.hit(route, Action::Mix(MHit::Route(self.n)), hint);
            icons::draw(ui.c, Icon::ArrowUp, route.inset(3.0), if hov { ui.t.accent } else { ui.t.glyph });
            if self.n != 0 && mx::receives(&self.s.session, self.n) {
                ui::kit::triangle(ui.c, x, bottom - 53.0, 3.5, ui::kit::Dir::Up, ui.t.pill);
            }
        }
    }

    fn paint(&self, ui: &mut Ui) {
        let selected = self.s.selected_mixer == self.n;
        let also = mx::is_selected(self.s, self.n);
        let header = self.ly.header(self.left, self.width);
        let body = Rect::new(self.left, header.y, self.width, self.ly.bottom - header.y);
        let base = if selected || also { ui.t.window_body.mix(ui.t.button_hi, 0.65) } else { ui.t.window_body };
        let tint = self.track.and_then(|m| m.color).map(crate::views::rgb);
        let base = tint.map_or(base, |c| base.mix(c, mx::view_opts::body_tint()));
        ui.c.fill_rect(body, base);
        if mx::view_opts::lines() {
            ui.c.fill_rect(Rect::new(body.right() - 1.0, body.y, 1.0, body.h), ui.t.button_hi);
        }
        ui.hit_in(ui.c.clip_rect(), body, Action::Mix(MHit::Strip(self.n)), mx::name(&self.s.session, self.n));
        self.header(ui);
        self.controls(ui);
        self.levels(ui);
        self.footer(ui);
    }
}

/// Draw the same strip for the master, buses and ordinary tracks.
pub(super) fn strip(ui: &mut Ui, s: &State, n: u16, left: f32, width: f32, ly: &Ly) {
    ChannelStrip { s, track: mx::track(&s.session, n), n, left, width, ly }.paint(ui);
}

/// Fit a horizontal header label without splitting a UTF-8 character.
fn fit_label(ui: &mut Ui, font: Font, label: &str, width: f32) -> String {
    if ui.c.text_width(font, label) <= width {
        return label.to_owned();
    }
    let mut chars: Vec<char> = label.chars().collect();
    loop {
        let shortened = format!("{}...", chars.iter().collect::<String>());
        if ui.c.text_width(font, &shortened) <= width || chars.is_empty() {
            return shortened;
        }
        chars.pop();
    }
}

pub(super) fn level_y(r: Rect, db: f32, floor: f32, alt: bool) -> f32 {
    r.bottom() - meters::frac(db, floor, alt) * r.h
}
