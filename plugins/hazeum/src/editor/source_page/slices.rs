// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Slice editor controls and worker coordination. Audio analysis and bank
//! construction run off the UI and audio threads.

use theme::Palette;
use ui::{Canvas, Font, Rect};

use crate::sources::sample::slicing::{analyze, slice_bank, SlicePreview};
use crate::sources::sample::MAX_ZONES;

use super::{Action, SourcePage, MODE};

const WAVE: Rect = Rect::new(18.0, 391.0, 1041.0, 144.0);
const BUTTON_WIDTH: f32 = 122.0;
const BUTTON_GAP: f32 = 8.0;

pub(super) fn open_button() -> Rect {
    Rect::new(551.0, 603.0, 160.0, 30.0)
}

fn button(row: usize, column: usize) -> Rect {
    Rect::new(
        18.0 + column as f32 * (BUTTON_WIDTH + BUTTON_GAP),
        551.0 + row as f32 * 39.0,
        BUTTON_WIDTH,
        30.0,
    )
}

#[derive(Clone, Copy)]
pub(in crate::editor) enum SliceAction {
    SelectPrevious,
    SelectNext,
    Insert,
    Delete,
    Move,
    Nudge(i32),
    Sensitivity(i8),
    Detect,
    Apply,
    Cancel,
    Wave(usize),
}

/// Markers and display data belong to the editor, never to a playing voice.
pub(super) struct SlicePanel {
    pub(super) preview: SlicePreview,
    pub(super) slot: usize,
    pub(super) zone: usize,
    pub(super) revision: u64,
    pub(super) sensitivity: f32,
    selected: usize,
    placing: bool,
}

impl SlicePanel {
    pub(super) fn new(
        slot: usize,
        zone: usize,
        revision: u64,
        sensitivity: f32,
        preview: SlicePreview,
    ) -> Self {
        Self {
            preview,
            slot,
            zone,
            revision,
            sensitivity,
            selected: 0,
            placing: false,
        }
    }

    pub(super) fn click(&self, x: f32, y: f32) -> Option<SliceAction> {
        if WAVE.contains(x, y) {
            let fraction = ((x - WAVE.x) / WAVE.w).clamp(0.0, 1.0);
            let frame = (fraction * self.preview.markers.frames() as f32).round() as usize;
            return Some(SliceAction::Wave(frame));
        }
        for (row, actions) in [
            [
                SliceAction::SelectPrevious,
                SliceAction::SelectNext,
                SliceAction::Insert,
                SliceAction::Delete,
                SliceAction::Move,
                SliceAction::Nudge(-1),
                SliceAction::Nudge(1),
                SliceAction::Cancel,
            ],
            [
                SliceAction::Sensitivity(-1),
                SliceAction::Sensitivity(1),
                SliceAction::Detect,
                SliceAction::Nudge(-10),
                SliceAction::Nudge(10),
                SliceAction::Apply,
                SliceAction::Cancel,
                SliceAction::Cancel,
            ],
        ]
        .into_iter()
        .enumerate()
        {
            let columns = if row == 0 { 8 } else { 6 };
            for (column, action) in actions.into_iter().take(columns).enumerate() {
                if button(row, column).contains(x, y) {
                    return Some(action);
                }
            }
        }
        None
    }

    pub(super) fn paint(&self, c: &mut Canvas, t: &Palette) {
        let font = Font::new(12).bold();
        let markers = &self.preview.markers;
        c.text(font, 18.0, 358.0, t.text, "Sample slices");
        c.text(
            Font::new(11),
            194.0,
            359.0,
            t.text_dim,
            &format!(
                "Slice {} / {}   ·   {} Hz   ·   Sensitivity {:.0}%",
                self.selected + 1,
                markers.starts().len(),
                self.preview.sample_rate,
                self.sensitivity * 100.0
            ),
        );
        c.fill_rrect(WAVE, 4.0, t.sunken_dark);
        let center = WAVE.y + WAVE.h * 0.5;
        c.line(WAVE.x, center, WAVE.right(), center, 1.0, t.text_dim);
        let bins = self.preview.peaks.len();
        for (index, [low, high]) in self.preview.peaks.iter().copied().enumerate() {
            let x = WAVE.x + (index as f32 + 0.5) * WAVE.w / bins as f32;
            let y = |amplitude: f32| center - amplitude.clamp(-1.0, 1.0) * WAVE.h * 0.44;
            if high != 0.0 || low != 0.0 {
                c.line(x, y(high), x, y(low), 1.0, t.text);
            }
        }
        for (index, &frame) in markers.starts().iter().enumerate() {
            let x = WAVE.x + WAVE.w * frame as f32 / markers.frames() as f32;
            let color = if index == self.selected {
                t.text
            } else {
                t.accent
            };
            c.line(x, WAVE.y + 2.0, x, WAVE.bottom() - 2.0, 2.0, color);
            c.text(
                Font::new(10),
                x + 3.0,
                WAVE.y + 3.0,
                color,
                &(index + 1).to_string(),
            );
        }
        for (row, labels) in [
            [
                "Previous",
                "Next",
                "Add midpoint",
                "Delete",
                "Place marker",
                "−1 frame",
                "+1 frame",
                "Cancel",
            ],
            [
                "Sensitivity −",
                "Sensitivity +",
                "Detect",
                "−10 frames",
                "+10 frames",
                "Apply slices",
                "",
                "",
            ],
        ]
        .into_iter()
        .enumerate()
        {
            for (column, label) in labels
                .into_iter()
                .enumerate()
                .filter(|(_, label)| !label.is_empty())
            {
                let rect = button(row, column);
                let active = row == 0 && column == 4 && self.placing;
                c.fill_rrect(rect, 5.0, if active { t.accent_dim } else { t.window_body });
                c.text_center(font, rect, t.text, label);
            }
        }
        c.text(
            Font::new(11),
            18.0,
            643.0,
            t.text_dim,
            "Click the waveform to add a marker or select a nearby one. Place marker moves the selected boundary.",
        );
    }

    fn edit(&mut self, action: SliceAction) {
        let markers = &mut self.preview.markers;
        match action {
            SliceAction::SelectPrevious => self.selected = self.selected.saturating_sub(1),
            SliceAction::SelectNext => {
                self.selected = (self.selected + 1).min(markers.starts().len() - 1)
            }
            SliceAction::Insert => {
                if let Some(range) = markers.range(self.selected)
                    && let Some(index) = markers.insert(range.start + (range.end - range.start) / 2)
                {
                    self.selected = index;
                }
            }
            SliceAction::Delete => {
                if markers.remove(self.selected) {
                    self.selected = self.selected.saturating_sub(1);
                }
            }
            SliceAction::Move => self.placing = !self.placing,
            SliceAction::Nudge(delta) => {
                let frame = markers.starts()[self.selected].saturating_add_signed(delta as isize);
                markers.move_start(self.selected, frame);
            }
            SliceAction::Sensitivity(delta) => {
                self.sensitivity = (self.sensitivity + f32::from(delta) * 0.1).clamp(0.0, 1.0);
            }
            SliceAction::Wave(frame) => {
                if self.placing {
                    markers.move_start(self.selected, frame);
                    self.placing = false;
                    return;
                }
                let tolerance = (markers.frames() as f32 * 6.0 / WAVE.w).max(1.0) as usize;
                let closest = markers
                    .starts()
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, start)| start.abs_diff(frame));
                if let Some((index, _)) =
                    closest.filter(|(_, start)| start.abs_diff(frame) <= tolerance)
                {
                    self.selected = index;
                } else if let Some(index) = markers.insert(frame) {
                    self.selected = index;
                }
            }
            _ => {}
        }
    }
}

impl SourcePage {
    pub(super) fn accept_slices(
        &mut self,
        slot: usize,
        zone: usize,
        revision: u64,
        sensitivity: f32,
        preview: SlicePreview,
    ) {
        if self.slice_request != Some((slot, zone, revision))
            || self.oscillator != slot
            || self.zone != zone
        {
            return;
        }
        self.slice_request = None;
        self.slices = Some(SlicePanel::new(slot, zone, revision, sensitivity, preview));
    }
}

impl super::super::View {
    pub(in crate::editor) fn accept_slices(
        &mut self,
        slot: usize,
        zone: usize,
        revision: u64,
        sensitivity: f32,
        preview: SlicePreview,
    ) {
        if self.state.params.sources.revision() != revision {
            self.source_page.slice_request = None;
            self.status = "Sample bank changed during analysis".into();
            return;
        }
        self.source_page
            .accept_slices(slot, zone, revision, sensitivity, preview);
        self.status = "Slice markers ready".into();
    }

    pub(in crate::editor) fn slices_applied(&mut self, slot: usize, zone: usize) {
        if self.source_page.oscillator() == slot {
            self.source_page.slices = None;
            self.source_page.zone = zone;
        }
        if self.vals.plain(MODE[slot]).round() as i32 == 1 {
            // Single-sample mode always plays the first zone. Enable mapping so
            // each generated slice can be triggered on its assigned key.
            self.edit(MODE[slot], self.vals.plain_to_norm(MODE[slot], 2.0));
        }
        self.edited();
        self.status = "Slice bank applied".into();
    }

    pub(in crate::editor) fn slice_action(&mut self, action: Action) {
        let action = match action {
            Action::EditSlices => SliceAction::Detect,
            Action::Slices(action) => action,
            _ => return,
        };
        if matches!(action, SliceAction::Cancel) {
            self.source_page.slices = None;
            self.source_page.slice_request = None;
            self.touch();
            return;
        }
        if self.import.is_some() {
            self.status = "Another operation is in progress".into();
            return;
        }
        match action {
            SliceAction::Detect => {
                let slot = self.source_page.oscillator;
                let zone = self.source_page.zone;
                let store = &self.state.params.sources;
                let revision = store.revision();
                let snapshot = store.snapshot();
                let bank = &snapshot.banks[slot];
                let Some(source) = bank.zone_at(zone).cloned() else {
                    return;
                };
                let spec = source.spec();
                let key_count = usize::from(spec.key_high) - usize::from(spec.key_low) + 1;
                let limit = key_count.min(MAX_ZONES.saturating_sub(bank.zones().len() - 1));
                let sensitivity = self
                    .source_page
                    .slices
                    .as_ref()
                    .map_or(0.5, |panel| panel.sensitivity);
                self.source_page.slice_request = Some((slot, zone, revision));
                self.spawn_job("Detecting transients...", move || {
                    let preview =
                        analyze(&source, sensitivity, limit).map_err(|error| error.to_string())?;
                    Ok(super::super::JobResult::SlicesAnalyzed {
                        slot,
                        zone,
                        revision,
                        sensitivity,
                        preview,
                    })
                });
            }
            SliceAction::Apply => {
                let Some(panel) = self.source_page.slices.as_ref() else {
                    return;
                };
                let (slot, zone, revision) = (panel.slot, panel.zone, panel.revision);
                let markers = panel.preview.markers.clone();
                let params = self.state.params.clone();
                self.spawn_job("Applying slices...", move || {
                    if params.sources.revision() != revision {
                        return Err("Sample bank changed during editing".into());
                    }
                    let snapshot = params.sources.snapshot();
                    let bank = slice_bank(&snapshot.banks[slot], zone, &markers)
                        .map_err(|error| error.to_string())?;
                    params
                        .sources
                        .publish_slot(slot, bank, Some(revision))
                        .map_err(str::to_owned)?;
                    Ok(super::super::JobResult::SlicesApplied { slot, zone })
                });
            }
            _ => {
                if let Some(panel) = self.source_page.slices.as_mut() {
                    panel.edit(action);
                }
            }
        }
        self.touch();
    }
}

#[cfg(test)]
mod tests;
