// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Per-oscillator source controls and the sample keyboard map.

use plugkit::vals::Vals;
use theme::Palette;
use ui::{Canvas, Font, Rect};

use crate::sources::sample::{SampleBank, SampleZone};
use crate::sources::{SourceMode, MODES};
use super::{Control, ControlKind};

mod slices;
use slices::{SliceAction, SlicePanel};

const ROWS: usize = 4;
const MODE: [&str; 3] = ["srca_mode", "srcb_mode", "srcc_mode"];
const LOOP: [&str; 3] = ["srca_loop", "srcb_loop", "srcc_loop"];
const SIZE: [&str; 3] = ["srca_size", "srcb_size", "srcc_size"];
const DENSITY: [&str; 3] = ["srca_density", "srcb_density", "srcc_density"];
const JITTER: [&str; 3] = ["srca_jitter", "srcb_jitter", "srcc_jitter"];
const SPREAD: [&str; 3] = ["srca_spread", "srcb_spread", "srcc_spread"];
const SPEED: [&str; 3] = ["srca_speed", "srcb_speed", "srcc_speed"];
const TILT: [&str; 3] = ["srca_tilt", "srcb_tilt", "srcc_tilt"];
const WARP: [&str; 3] = ["srca_warp", "srcb_warp", "srcc_warp"];
const WIDTH: [&str; 3] = ["srca_width", "srcb_width", "srcc_width"];
const PHASE: [&str; 3] = ["srca_phase", "srcb_phase", "srcc_phase"];

#[derive(Clone, Copy)]
pub(super) enum ZoneField {
    Low,
    High,
    Root,
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Oscillator(usize),
    Zone(usize),
    Import { append: bool },
    Remove,
    Adjust(ZoneField, i8),
    EditSlices,
    Slices(SliceAction),
}

#[derive(Default)]
pub(super) struct SourcePage {
    oscillator: usize,
    zone: usize,
    slices: Option<SlicePanel>,
    slice_request: Option<(usize, usize, u64)>,
}

impl SourcePage {
    pub fn oscillator(&self) -> usize {
        self.oscillator
    }
    pub fn zone(&self) -> usize {
        self.zone
    }

    fn mode(&self, vals: &Vals) -> SourceMode {
        SourceMode::from_index(vals.plain(MODE[self.oscillator]).round() as i32)
    }

    fn tab(index: usize) -> Rect {
        Rect::new(18.0 + index as f32 * 150.0, 94.0, 144.0, 32.0)
    }
    fn button(index: usize) -> Rect {
        Rect::new(18.0 + index as f32 * 134.0, 354.0, 128.0, 30.0)
    }
    fn row(index: usize) -> Rect {
        Rect::new(18.0, 402.0 + index as f32 * 31.0, 510.0, 29.0)
    }
    fn adjustment(field: usize, plus: bool) -> Rect {
        Rect::new(
            551.0 + field as f32 * 166.0 + if plus { 111.0 } else { 0.0 },
            477.0,
            33.0,
            29.0,
        )
    }

    pub fn apply_selection(&mut self, action: &Action) {
        match *action {
            Action::Oscillator(index) => {
                self.slices = None;
                self.slice_request = None;
                self.oscillator = index.min(2);
                self.zone = 0;
            }
            Action::Zone(index) => {
                self.slices = None;
                self.slice_request = None;
                self.zone = index;
            }
            _ => {}
        }
    }

    pub fn select_last(&mut self, count: usize) {
        self.zone = count.saturating_sub(1);
    }

    pub fn controls(&self, vals: &Vals) -> Vec<Control> {
        let i = self.oscillator;
        let mut specs = vec![(MODE[i], "Source mode", ControlKind::Choice(MODES))];
        match self.mode(vals) {
            SourceMode::Sample | SourceMode::Multisample => {
                specs.push((LOOP[i], "Loop", ControlKind::Toggle));
            }
            SourceMode::Granular => {
                specs.extend([
                    (LOOP[i], "Loop", ControlKind::Toggle),
                    (SIZE[i], "Grain size", ControlKind::Knob),
                    (DENSITY[i], "Density", ControlKind::Knob),
                    (JITTER[i], "Jitter", ControlKind::Knob),
                    (SPREAD[i], "Stereo spread", ControlKind::Knob),
                    (SPEED[i], "Scan speed", ControlKind::Knob),
                ]);
            }
            SourceMode::Spectral => {
                specs.extend([
                    (TILT[i], "Spectral tilt", ControlKind::Knob),
                    (WARP[i], "Spectral warp", ControlKind::Knob),
                    (WIDTH[i], "Stereo width", ControlKind::Knob),
                    (PHASE[i], "Spectral phase", ControlKind::Knob),
                ]);
            }
            SourceMode::Wavetable => {}
        }
        let position = match i {
            1 if vals.plain("ob_follow") < 0.5 => "ob_pos",
            2 if vals.plain("oc_follow") < 0.5 => "oc_pos",
            _ => "position",
        };
        if self.mode(vals) != SourceMode::Wavetable {
            specs.push((position, "Position", ControlKind::Knob));
        }
        specs
            .into_iter()
            .enumerate()
            .map(|(n, (id, label, kind))| Control {
                id,
                label,
                kind,
                rect: Rect::new(
                    18.0 + (n % 4) as f32 * 261.0,
                    138.0 + (n / 4) as f32 * 101.0,
                    251.0,
                    94.0,
                ),
            })
            .collect()
    }

    pub fn click(&self, x: f32, y: f32, vals: &Vals, bank: &SampleBank) -> Option<Action> {
        for i in 0..3 {
            if Self::tab(i).contains(x, y) {
                return Some(Action::Oscillator(i));
            }
        }
        let mode = self.mode(vals);
        if !matches!(
            mode,
            SourceMode::Sample | SourceMode::Multisample | SourceMode::Granular
        ) {
            return None;
        }
        if let Some(panel) = &self.slices {
            return panel.click(x, y).map(Action::Slices);
        }
        if slices::open_button().contains(x, y)
            && bank
                .zone_at(self.zone)
                .is_some_and(|zone| zone.frame_count() >= 2)
        {
            return Some(Action::EditSlices);
        }
        if Self::button(0).contains(x, y) {
            return Some(Action::Import { append: false });
        }
        if mode != SourceMode::Sample && Self::button(1).contains(x, y) {
            return Some(Action::Import { append: true });
        }
        if Self::button(2).contains(x, y) && !bank.zones().is_empty() {
            return Some(Action::Remove);
        }
        let page = self.zone / ROWS * ROWS;
        for row in 0..ROWS {
            let zone = page + row;
            if Self::row(row).contains(x, y) && zone < bank.zones().len() {
                return Some(Action::Zone(zone));
            }
        }
        if mode != SourceMode::Sample && Self::button(3).contains(x, y) {
            return Some(Action::Zone(self.zone.saturating_sub(ROWS)));
        }
        if mode != SourceMode::Sample && Self::button(4).contains(x, y) {
            return Some(Action::Zone(
                (self.zone + ROWS).min(bank.zones().len().saturating_sub(1)),
            ));
        }
        if bank.zones().get(self.zone).is_some() {
            for (i, field) in [ZoneField::Low, ZoneField::High, ZoneField::Root]
                .into_iter()
                .enumerate()
            {
                for (plus, delta) in [(false, -1), (true, 1)] {
                    if Self::adjustment(i, plus).contains(x, y) {
                        return Some(Action::Adjust(field, delta));
                    }
                }
            }
        }
        None
    }

    pub fn paint(&self, c: &mut Canvas, t: &Palette, vals: &Vals, bank: &SampleBank) {
        let font = Font::new(12).bold();
        for (i, label) in ["Oscillator A", "Oscillator B", "Oscillator C"]
            .into_iter()
            .enumerate()
        {
            let rect = Self::tab(i);
            let active = i == self.oscillator;
            c.fill_rrect(
                rect,
                2.0,
                if active {
                    t.sunken_dark.mix(t.window_body, 0.72)
                } else {
                    t.sunken_dark
                },
            );
            c.stroke_rrect(
                rect,
                2.0,
                1.0,
                if active {
                    t.text.with_alpha(44)
                } else {
                    t.text.with_alpha(24)
                },
            );
            if active {
                c.fill_rect(
                    Rect::new(rect.x + 1.0, rect.bottom() - 2.5, rect.w - 2.0, 2.5),
                    t.accent,
                );
            }
            c.text_center(font, rect, t.text, label);
        }
        let mode = self.mode(vals);
        if !matches!(
            mode,
            SourceMode::Sample | SourceMode::Multisample | SourceMode::Granular
        ) {
            c.text(
                font,
                18.0,
                365.0,
                t.text_dim,
                if mode == SourceMode::Spectral {
                    "Spectral synthesis uses the selected oscillator wavetable."
                } else {
                    "Wavetable synthesis uses the selected oscillator wavetable."
                },
            );
            return;
        }
        if let Some(panel) = &self.slices {
            panel.paint(c, t);
            return;
        }
        if bank
            .zone_at(self.zone)
            .is_some_and(|zone| zone.frame_count() >= 2)
        {
            let rect = slices::open_button();
            c.fill_rrect(rect, 5.0, t.window_body);
            c.text_center(font, rect, t.text, "Edit slices");
        }
        for (i, label) in ["Load sample", "Add zone", "Remove", "Previous", "Next"]
            .into_iter()
            .enumerate()
        {
            if mode == SourceMode::Sample && i != 0 && i != 2 {
                continue;
            }
            let rect = Self::button(i);
            c.fill_rrect(rect, 5.0, t.window_body);
            c.text_center(font, rect, t.text, label);
        }
        let page = self.zone / ROWS * ROWS;
        for row in 0..ROWS {
            let Some(zone) = bank.zones().get(page + row) else {
                continue;
            };
            let spec = zone.spec();
            let r = Self::row(row);
            c.fill_rrect(
                r,
                4.0,
                if page + row == self.zone {
                    t.accent_dim
                } else {
                    t.sunken_dark
                },
            );
            c.text(
                font,
                r.x + 8.0,
                r.y + 6.0,
                t.text,
                &format!(
                    "Zone {}    Keys {}–{}    Root {}    {} frames",
                    page + row + 1,
                    spec.key_low,
                    spec.key_high,
                    spec.root_key,
                    zone.frame_count()
                ),
            );
        }
        if let Some(zone) = bank.zones().get(self.zone) {
            let spec = zone.spec();
            for (i, (label, value)) in [
                ("Low key", spec.key_low),
                ("High key", spec.key_high),
                ("Root key", spec.root_key),
            ]
            .into_iter()
            .enumerate()
            {
                let x = 551.0 + i as f32 * 166.0;
                c.text(font, x, 445.0, t.text_dim, label);
                for (plus, symbol) in [(false, "−"), (true, "+")] {
                    let rect = Self::adjustment(i, plus);
                    c.fill_rrect(rect, 4.0, t.window_body);
                    c.text_center(font, rect, t.text, symbol);
                }
                c.text_center(
                    font,
                    Rect::new(x + 35.0, 477.0, 75.0, 29.0),
                    t.text,
                    &value.to_string(),
                );
            }
            paint_key_range(c, t, zone);
        } else {
            c.text(
                font,
                551.0,
                410.0,
                t.text_dim,
                "Load a sample to create a zone.",
            );
        }
    }
}

fn paint_key_range(c: &mut Canvas, t: &Palette, zone: &SampleZone) {
    let r = Rect::new(551.0, 534.0, 508.0, 54.0);
    c.fill_rrect(r, 4.0, t.sunken_dark);
    let key_x = |key: u8| r.x + r.w * f32::from(key) / 128.0;
    let spec = zone.spec();
    let range = Rect::new(
        key_x(spec.key_low),
        r.y + 5.0,
        key_x(spec.key_high) - key_x(spec.key_low) + r.w / 128.0,
        r.h - 10.0,
    );
    c.fill_rect(range, t.accent_dim);
    let root = key_x(spec.root_key) + r.w / 256.0;
    c.line(root, r.y + 3.0, root, r.bottom() - 3.0, 2.0, t.accent);
}

fn adjust_mapping(
    zone: &SampleZone,
    field: ZoneField,
    delta: i8,
) -> Result<SampleZone, crate::sources::sample::SampleError> {
    let spec = zone.spec();
    let mut low = spec.key_low;
    let mut high = spec.key_high;
    let mut root = spec.root_key;
    let shift = |value: u8| (i16::from(value) + i16::from(delta)).clamp(0, 127) as u8;
    match field {
        ZoneField::Low => low = shift(low).min(high),
        ZoneField::High => high = shift(high).max(low),
        ZoneField::Root => root = shift(root),
    }
    zone.with_mapping(low, high, root)
}

impl super::View {
    pub(super) fn source_action(&mut self, action: Action) {
        if matches!(action, Action::EditSlices | Action::Slices(_)) {
            self.slice_action(action);
            return;
        }
        self.source_page.apply_selection(&action);
        let slot = self.source_page.oscillator();
        let zone = self.source_page.zone();
        let store = &self.state.params.sources;
        let revision = store.revision();
        match action {
            Action::Oscillator(_) | Action::Zone(_) => {}
            Action::EditSlices | Action::Slices(_) => unreachable!(),
            Action::Import { append } => {
                self.request_file(super::FileRequest::Source {
                    slot,
                    revision,
                    append,
                });
            }
            Action::Remove | Action::Adjust(_, _) => {
                let snapshot = store.snapshot();
                let mut zones = snapshot.banks[slot].zones().to_vec();
                if zone >= zones.len() {
                    return;
                }
                match action {
                    Action::Remove => {
                        zones.remove(zone);
                    }
                    Action::Adjust(field, delta) => {
                        let Ok(adjusted) = adjust_mapping(&zones[zone], field, delta) else {
                            return;
                        };
                        zones[zone] = adjusted;
                    }
                    _ => unreachable!(),
                }
                let Ok(bank) = SampleBank::new(zones) else {
                    return;
                };
                let count = bank.zones().len();
                if let Err(error) = store.publish_slot(slot, bank, Some(revision)) {
                    self.status = error.into();
                    return;
                }
                if zone >= count {
                    self.source_page.select_last(count);
                }
                self.edited();
                self.status = "Sample mapping updated".into();
            }
        }
        self.touch();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::sample::SampleZoneSpec;

    #[test]
    fn mapping_adjustments_keep_valid_key_ranges() {
        let zone = SampleZone::new(SampleZoneSpec::default(), vec![0.0; 8]).unwrap();
        let low = adjust_mapping(&zone, ZoneField::Low, -1).unwrap();
        assert_eq!(low.spec().key_low, 0);
        let high = adjust_mapping(&low, ZoneField::High, 1).unwrap();
        assert_eq!(high.spec().key_high, 127);
        let root = adjust_mapping(&high, ZoneField::Root, 1).unwrap();
        assert_eq!(root.spec().root_key, 61);
    }
}
