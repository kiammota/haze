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
    fn automated_volume(&self) -> Option<f32> {
        self.s.volume_automation.iter().find_map(|(target, value)| {
            (*target == model::target::Target::MixerVolume(self.n)).then_some(*value)
        })
    }

    fn center(&self) -> f32 {
        self.left + self.width / 2.0
    }

    fn channel_color(&self) -> Option<Color> {
        self.track
            .and_then(|m| m.color)
            .map(crate::views::rgb)
            .map(|color| {
                if self.track.is_some_and(|m| !m.enabled) {
                    color.adjust(theme::Adjust {
                        saturation: -1.0,
                        lightness: -0.12,
                        ..Default::default()
                    })
                } else {
                    color
                }
            })
    }

    fn body_color(&self, t: &theme::Palette) -> Color {
        let selected = self.s.selected_mixer == self.n || mx::is_selected(self.s, self.n);
        let base = if selected {
            t.window_body.mix(t.button_hi, 0.65)
        } else {
            t.window_body
        };
        self.channel_color()
            .map_or(base, |c| base.mix(c, mx::view_opts::body_tint()))
    }

    fn readout(&self, ui: &mut Ui, rect: Rect, font: Font, label: Option<&str>) {
        // Clear the whole slot even when the value disappears or becomes shorter.
        ui.c.fill_rect(rect, self.body_color(ui.t));
        if let Some(label) = label {
            let font = ui.c.fit_font(font, label, (rect.w - 4.0).max(0.0));
            ui.c.push_clip(rect);
            ui.c.text_center(font, rect, ui.t.text, label);
            ui.c.pop_clip();
        }
    }

    fn header(&self, ui: &mut Ui) {
        let r = self.ly.header(self.left, self.width);
        let color = self.channel_color().unwrap_or(ui.t.toolbar_edge);
        let selected = self.s.selected_mixer == self.n || mx::is_selected(self.s, self.n);
        ui.c.fill_rect(r, ui.t.button);
        ui.c.fill_rect(
            Rect::new(r.x, r.y, r.w, 2.0),
            if selected { ui.t.accent } else { color },
        );
        if selected {
            ui.c.fill_rect(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), color);
        }
        let name = self
            .track
            .and_then(|m| m.name.as_deref())
            .filter(|name| !name.is_empty())
            .unwrap_or(if self.n == 0 { "Master" } else { "Bus" });
        let visible = r.intersect(&ui.c.clip_rect());
        ui.hit_in(
            visible,
            r,
            Action::Mix(MHit::Strip(self.n)),
            name.to_owned(),
        );
        if visible.w <= 0.0 {
            return;
        }
        ui.c.push_clip(r);
        let position = Rect::new(r.x + 3.0, r.y + 2.0, r.w - 6.0, 10.0);
        let title = Rect::new(r.x + 3.0, r.y + 12.0, r.w - 6.0, 13.0);
        ui.c.text_center(Font::new(9), position, ui.t.text_faint, &self.n.to_string());
        let font = Font::new(11);
        let label = fit_label(ui, font, name, title.w);
        ui.c.text_center(font, title, ui.t.text, &label);
        if let Some(icon) = crate::playlist::window_icon(
            &self.s.session.project,
            crate::playlist::TRACK_ICON_KEY + usize::from(self.n),
        ) {
            icons::draw(
                ui.c,
                icon,
                Rect::new(r.x + 3.0, r.y + 2.0, 9.0, 9.0),
                ui.t.text_dim,
            );
        }
        ui.c.pop_clip();
    }

    fn controls(&self, ui: &mut Ui) {
        let top = self.ly.top;
        let cx = self.center();
        let enabled = self.track.is_none_or(|m| m.enabled);
        let switch = if self.ly.compact() {
            Rect::new(cx - 25.0, top + 54.0, 24.0, 20.0)
        } else {
            Rect::new(cx - 12.0, top + 50.0, 24.0, 20.0)
        };
        ui.live(Live::Meter, switch);
        let action = Action::Mix(MHit::Led(self.n));
        let hov = ui.hit(switch, action.clone(), "Enable track (right-click to solo)");
        let level = self
            .s
            .mixer
            .activity
            .get(usize::from(self.n))
            .0
            .clamp(0.0, 1.0)
            .sqrt();
        let status = if !enabled {
            ui::kit::LedStatus::Muted
        } else if mx::solo_active(self.s, self.n) {
            ui::kit::LedStatus::Solo
        } else {
            ui::kit::LedStatus::Enabled
        };
        ui::kit::led_status(
            ui.c,
            ui.t,
            (switch.cx(), switch.cy()),
            5.0,
            status,
            level,
            hov,
        );

        let pan = KnobId::MixPan(self.n);
        let (pan_x, y) = if self.ly.compact() {
            (cx + 13.0, top + 64.0)
        } else {
            (cx, top + 88.0)
        };
        ui.hit(
            Rect::new(pan_x - 11.0, y - 11.0, 22.0, 22.0),
            Action::Knob(pan),
            self.s.knob_text(pan),
        );
        crate::views::knob(
            ui,
            pan_x,
            y,
            11.0,
            self.s.knob_at(pan, pan_x, y, 11.0),
            true,
        );
        let bipolar = (self.s.knob(pan) - 0.5) * 2.0;
        let percent = (bipolar.abs() * 100.0).round() as u32;
        let pan_label = if percent > 0 {
            let side = if bipolar < 0.0 { "L" } else { "R" };
            Some(format!("{percent}% {side}"))
        } else {
            None
        };
        if !self.ly.compact() {
            self.readout(
                ui,
                self.ly.pan_readout(self.left, self.width),
                Font::new(11),
                pan_label.as_deref(),
            );
        }

        let value = self
            .automated_volume()
            .map(f64::from)
            .unwrap_or_else(|| self.track.and_then(|m| m.volume).unwrap_or(0.8));
        let label = fader_readout(value, ui.held(&Action::Fader(self.n)));
        self.readout(
            ui,
            self.ly.db_readout(self.left, self.width),
            Font::new(12),
            label.as_deref(),
        );
    }

    fn levels(&self, ui: &mut Ui) {
        let area = self.ly.levels();
        if area.h < 24.0 {
            return;
        }
        let cx = self.center();
        let (fader_x, meter_x) = if meter_left(self.s.mixer.layout) {
            (cx + 10.0, cx - 25.0)
        } else {
            (cx - 10.0, cx + 5.0)
        };
        let meter = Rect::new(meter_x, area.y, 20.0, area.h);
        ui::kit::sunken(ui.c, ui.t, meter, ui.t.sunken_dark);
        ui.live(Live::Meter, meter);
        let inner = meter.inset(2.0);
        let scale = self.ly.level_scale();
        let showing_wave = self.s.mixer.waveforms && wave(ui, self.s, self.n, inner);
        // Keep the level visible while capture starts or when no waveform data is available.
        if !showing_wave && let Some(m) = self.s.mixer.meters.get(usize::from(self.n)) {
            let cfg = &self.s.mixer.meter_cfg;
            let floor = cfg.v[meters::k::FLOOR_DB];
            let alt = crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE);
            let ys = |db| level_y(scale, db, floor, alt);
            for i in 0..2 {
                meter_bar(
                    ui,
                    (inner.x + 8.0 * i as f32, 8.0, scale.bottom()),
                    m.db[i],
                    m.hold[i],
                    cfg,
                    1.0,
                    &ys,
                );
            }
        }
        if !showing_wave {
            let cfg = &self.s.mixer.meter_cfg;
            let floor = cfg.v[meters::k::FLOOR_DB];
            let alt = crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE);
            meter_grid(ui, inner, &|db| level_y(scale, db, floor, alt), floor);
        }

        let rail = Rect::new(fader_x - 3.0, area.y, 6.0, area.h);
        ui::kit::sunken(ui.c, ui.t, rail, ui.t.sunken_dark);
        let scale = FaderScale::new(self.s);
        for (label, y) in scale_labels(self.ly.level_scale(), scale.floor, scale.alternate) {
            let width = if label == "0 dB" { 5.0 } else { 3.0 };
            ui.c.fill_rect(
                Rect::new(fader_x - 6.0 - width, y, width, 1.0),
                ui.t.text_faint,
            );
        }
        let automated = self.automated_volume();
        let value =
            automated.unwrap_or_else(|| self.track.and_then(|m| m.volume).unwrap_or(0.8) as f32);
        let hit = Rect::new(fader_x - 10.0, area.y, 20.0, area.h);
        // The cap's outline extends beyond the interactive track, including at its endpoints.
        let drawn = if automated.is_some() {
            value
        } else {
            self.s.motion.borrow_mut().value(
                crate::motion::key(("fader", self.n)),
                value,
                hit.outset(5.0),
            )
        };
        let y = scale.y(self.ly, f64::from(drawn));
        ui.hit(
            hit,
            Action::Fader(self.n),
            mx::level_text("Volume", f64::from(value)),
        );
        let cap_height = (2.0 * (self.ly.level_scale().y - area.y) - 2.0).clamp(8.0, 28.0);
        let cap = Rect::new(fader_x - 10.0, y - cap_height / 2.0, 20.0, cap_height);
        let selected = self.s.selected_mixer == self.n || mx::is_selected(self.s, self.n);
        crate::views::hover_look(ui, cap, |c, t, st| {
            ui::kit::fader_handle_in(c, t, cap, selected, st)
        });
    }

    fn channel_controls(&self, ui: &mut Ui) {
        let cx = self.center();
        let top = self.ly.bottom - FOOTER_H - CHANNEL_CONTROLS_H;
        let peak_rect = Rect::new(self.left + 2.0, top + 3.0, self.width - 4.0, 19.0);
        let peak = self
            .s
            .mixer
            .meters
            .get(usize::from(self.n))
            .map(|m| {
                m.hold
                    .into_iter()
                    .chain(m.db)
                    .filter(|v| v.is_finite())
                    .fold(meters::SILENT, f32::max)
            })
            .unwrap_or(meters::SILENT);
        let label = if peak <= meters::SILENT {
            "—".to_owned()
        } else {
            format!("{peak:+.1} dB")
        };
        ui.live(Live::Meter, peak_rect);
        ui.c.fill_rect(peak_rect, ui.t.sunken_dark);
        let clip = Rect::new(peak_rect.x + 2.0, peak_rect.cy() - 2.5, 5.0, 5.0);
        ui.c.fill_rrect(
            clip,
            2.0,
            if peak >= 0.0 {
                ui.t.meter_clip
            } else {
                ui.t.text_faint
            },
        );
        let value = Rect::new(
            peak_rect.x + 8.0,
            peak_rect.y,
            peak_rect.w - 8.0,
            peak_rect.h,
        );
        ui.c.text_center(Font::new(12), value, ui.t.text, &label);

        let sep = KnobId::MixSep(self.n);
        let y = top + 39.0;
        let sep_x = cx - 13.0;
        let sep_label = Rect::new(cx + 1.0, y - 10.0, 27.0, 20.0);
        ui.hit(
            Rect::new(sep_x - 12.0, y - 12.0, 24.0, 24.0),
            Action::Knob(sep),
            self.s.knob_text(sep),
        );
        ui.hit(sep_label, Action::Knob(sep), self.s.knob_text(sep));
        crate::views::knob(
            ui,
            sep_x,
            y,
            12.0,
            self.s.knob_at(sep, sep_x, y, 12.0),
            true,
        );
        ui.c.text_center(Font::new(12), sep_label, ui.t.text, "SEP");

        let buttons = [
            (
                MHit::Polarity(self.n),
                "Ø",
                "Reverse polarity",
                self.track.is_some_and(|m| m.polarity),
            ),
            (
                MHit::Swap(self.n),
                "LR",
                "Swap left and right",
                self.track.is_some_and(|m| m.swap),
            ),
            (
                MHit::Effects(self.n),
                "FX",
                "Enable or disable all track effects",
                self.track.is_none_or(|m| m.slots_enabled),
            ),
        ];
        for (i, (hit, label, hint, active)) in buttons.into_iter().enumerate() {
            let rect = Rect::new(cx - 30.0 + i as f32 * 21.0, top + 60.0, 18.0, 23.0);
            let action = Action::Mix(hit);
            let hover = ui.hit(rect, action.clone(), hint);
            let effects = label == "FX";
            let highlighted = effects && !active;
            let state = ui::kit::State::new(
                hover,
                ui.down(rect, &action),
                if effects { highlighted } else { active },
            );
            ui::kit::button(ui.c, ui.t, rect, state);
            let ink = if highlighted || (!effects && active) {
                ui.t.on_glyph
            } else {
                ui.t.text
            };
            ui.c.text_center(Font::new(12), rect, ink, label);
        }
    }

    fn footer(&self, ui: &mut Ui) {
        let x = self.center();
        let bottom = self.ly.bottom;
        let armed = self.track.is_some_and(|m| m.armed);
        let arm = Rect::new(x - 23.0, bottom - 76.0, 20.0, 18.0);
        let hint = if armed {
            format!(
                "Record to: {}",
                crate::track_rec_ui::armed_file(self.s, self.n)
            )
        } else {
            "Arm disk recording".into()
        };
        let hov = ui.hit(arm, Action::Mix(MHit::Arm(self.n)), hint);
        let state = ui::kit::State::new(hov, ui.down(arm, &Action::Mix(MHit::Arm(self.n))), armed);
        ui::kit::button(ui.c, ui.t, arm, state);
        ui.c.text_center(Font::new(12), arm, ui.t.text, "R");
        let clock = Rect::new(x + 3.0, bottom - 76.0, 20.0, 18.0);
        let lat = self.track.map_or(0.0, |m| m.latency_out);
        let hov = ui.hit(
            clock,
            Action::Mix(MHit::Latency(self.n)),
            format!("Track latency  {}", mx::latency_text(lat)),
        );
        let state = ui::kit::State::new(
            hov,
            ui.down(clock, &Action::Mix(MHit::Latency(self.n))),
            lat != 0.0,
        );
        ui::kit::button(ui.c, ui.t, clock, state);
        icons::draw(ui.c, Icon::Countdown, clock.inset(3.0), ui.t.glyph);

        let cur = self.s.selected_mixer;
        if self.n == cur {
            source_socket(ui, x, bottom - 38.0);
        } else if mx::send(&self.s.session, cur, self.n).is_some() {
            let id = KnobId::Send(cur, self.n);
            ui.hit(
                Rect::new(x - 13.0, bottom - 53.0, 26.0, 26.0),
                Action::Knob(id),
                self.s.knob_text(id),
            );
            send_knob(ui, self.s, self.n, x, bottom - 40.0);
            ui.hit(
                Rect::new(x - 9.0, bottom - 28.0, 18.0, 11.0),
                Action::Mix(MHit::RoutingMenu(self.n)),
                "Routing and sidechain",
            );
            send_arrow(ui, x, bottom - 23.0);
            let remove = Rect::new(x - 7.0, bottom - 65.0, 14.0, 10.0);
            let hov = ui.hit(remove, Action::Mix(MHit::Unroute(self.n)), "Remove send");
            ui::kit::triangle(
                ui.c,
                x,
                remove.cy(),
                4.0,
                ui::kit::Dir::Up,
                if hov { ui.t.glyph } else { ui.t.accent },
            );
        } else {
            let route = Rect::new(x - 10.0, bottom - 46.0, 20.0, 16.0);
            let hint = format!(
                "Enable send from {} to {}",
                mx::name(&self.s.session, cur),
                mx::name(&self.s.session, self.n)
            );
            let hov = ui.hit(route, Action::Mix(MHit::Route(self.n)), hint);
            icons::draw(
                ui.c,
                Icon::ArrowUp,
                route.inset(3.0),
                if hov { ui.t.accent } else { ui.t.glyph },
            );
            if self.n != 0 && mx::receives(&self.s.session, self.n) {
                ui::kit::triangle(ui.c, x, bottom - 53.0, 3.5, ui::kit::Dir::Up, ui.t.pill);
            }
        }
    }

    fn paint(&self, ui: &mut Ui) {
        let header = self.ly.header(self.left, self.width);
        let body = Rect::new(self.left, header.y, self.width, self.ly.bottom - header.y);
        ui.c.fill_rect(body, self.body_color(ui.t));
        if mx::view_opts::lines() {
            ui.c.fill_rect(
                Rect::new(body.right() - 1.0, body.y, 1.0, body.h),
                ui.t.button_hi,
            );
        }
        ui.hit_in(
            ui.c.clip_rect(),
            body,
            Action::Mix(MHit::Strip(self.n)),
            mx::name(&self.s.session, self.n),
        );
        self.header(ui);
        self.controls(ui);
        self.levels(ui);
        self.channel_controls(ui);
        self.footer(ui);
    }
}

/// Draw the same strip for the master, buses and ordinary tracks.
pub(super) fn strip(
    ui: &mut Ui,
    s: &State,
    n: u16,
    left: f32,
    width: f32,
    ly: &Ly,
    subdued: &theme::Palette,
) {
    let track = mx::track(&s.session, n);
    let strip = ChannelStrip {
        s,
        track,
        n,
        left: left + STRIP_INSET,
        width: width - 2.0 * STRIP_INSET,
        ly,
    };
    let first_hit = ui.hit_count();
    if track.is_some_and(|m| !m.enabled) {
        ui.with_palette(subdued, |ui| strip.paint(ui));
    } else {
        strip.paint(ui);
    }
    ui.clip_hits_since(first_hit);
}

/// Fit a horizontal header label without splitting a UTF-8 character.
fn fit_label(ui: &mut Ui, font: Font, label: &str, width: f32) -> String {
    if ui.c.text_width(font, label) <= width {
        return label.to_owned();
    }
    let mut chars: Vec<char> = label.chars().collect();
    loop {
        let shortened = format!("{}…", chars.iter().collect::<String>());
        if ui.c.text_width(font, &shortened) <= width || chars.is_empty() {
            return shortened;
        }
        chars.pop();
    }
}

pub(super) fn level_y(r: Rect, db: f32, floor: f32, alt: bool) -> f32 {
    r.bottom() - meters::frac(db, floor, alt) * r.h
}
