// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! A bounded, log-frequency history of analyzed audio. Analysis and drawing
//! stay on the UI thread; callers supply spectra from their audio snapshots.

use crate::{Canvas, Color, Rect};

use super::{log_frequency, Spectrum};

pub struct Spectrogram {
    columns: usize,
    bands: usize,
    floor: f32,
    ceiling: f32,
    values: Vec<f32>,
    next: usize,
    count: usize,
    rate: Option<f32>,
}

impl Spectrogram {
    pub fn new(columns: usize, bands: usize, floor: f32, ceiling: f32) -> Self {
        assert!(columns > 0 && bands > 0 && floor.is_finite() && ceiling.is_finite() && ceiling > floor);
        Self { columns, bands, floor, ceiling, values: vec![floor; columns * bands], next: 0, count: 0, rate: None }
    }

    pub fn clear(&mut self) {
        self.values.fill(self.floor);
        self.next = 0;
        self.count = 0;
        self.rate = None;
    }

    /// Append one time slice. Multiple spectra are combined by peak magnitude,
    /// avoiding cancellation between stereo channels.
    pub fn push(&mut self, spectra: &[&Spectrum], rate: f32) -> bool {
        if spectra.is_empty() || !rate.is_finite() || rate < 100.0 {
            return false;
        }
        if self.rate != Some(rate) {
            self.clear();
            self.rate = Some(rate);
        }
        let high = (rate * 0.49).min(20000.0);
        let offset = self.next * self.bands;
        for band in 0..self.bands {
            let low = log_frequency(band as f32 / self.bands as f32, 20.0, high);
            let high = log_frequency((band + 1) as f32 / self.bands as f32, 20.0, high);
            let amplitude = spectra.iter().map(|s| s.band(low, high, rate)).fold(0.0_f32, f32::max);
            let db = 20.0 * amplitude.max(1e-10).log10();
            self.values[offset + band] = db.clamp(self.floor, self.ceiling);
        }
        self.next = (self.next + 1) % self.columns;
        self.count = (self.count + 1).min(self.columns);
        true
    }

    /// Draw oldest to newest from left to right and low to high from bottom
    /// to top. Empty history uses the background color.
    pub fn draw(&self, c: &mut Canvas, rect: Rect, colors: [Color; 3]) {
        if rect.is_empty() {
            return;
        }
        let dx = rect.w / self.columns as f32;
        let dy = rect.h / self.bands as f32;
        c.push_clip(rect);
        c.fill_rect(rect, colors[0]);
        for x in 0..self.count {
            let slot = (self.next + self.columns - self.count + x) % self.columns;
            let screen_x = self.columns - self.count + x;
            for band in 0..self.bands {
                let db = self.values[slot * self.bands + band];
                let t = ((db - self.floor) / (self.ceiling - self.floor)).clamp(0.0, 1.0);
                if t == 0.0 {
                    continue;
                }
                let color =
                    if t < 0.5 { colors[0].mix(colors[1], t * 2.0) } else { colors[1].mix(colors[2], t * 2.0 - 1.0) };
                let cell = Rect::new(rect.x + screen_x as f32 * dx, rect.bottom() - (band + 1) as f32 * dy, dx, dy);
                c.fill_rect(cell, color);
            }
        }
        c.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(bin: usize) -> Spectrum {
        let n = 1024;
        let samples: Vec<_> =
            (0..n).map(|i| 0.5 * (std::f32::consts::TAU * bin as f32 * i as f32 / n as f32).sin()).collect();
        let mut spectrum = Spectrum::new(n);
        spectrum.analyze(&samples);
        spectrum
    }

    #[test]
    fn history_wraps_and_resets_on_rate_changes() {
        let a = tone(10);
        let b = tone(100);
        let mut history = Spectrogram::new(3, 24, -80.0, 0.0);
        assert!(!history.push(&[], 48000.0));
        assert!(!history.push(&[&a], f32::NAN));
        for s in [&a, &a, &b, &b] {
            assert!(history.push(&[s], 48000.0));
        }
        assert_eq!((history.next, history.count), (1, 3));
        let low_peak = history.values[24..48].iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let high_peak = history.values[48..72].iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(low_peak > -15.0 && high_peak > -15.0);
        history.push(&[&a], 44100.0);
        assert_eq!((history.next, history.count), (1, 1));
    }

    #[test]
    fn drawing_is_clipped_and_places_newest_on_the_right() {
        let spectrum = tone(20);
        let mut history = Spectrogram::new(4, 24, -80.0, 0.0);
        history.push(&[&spectrum], 48000.0);
        let mut canvas = Canvas::new(80, 80, 1.0).unwrap();
        canvas.clear(Color::rgb(0));
        history.draw(
            &mut canvas,
            Rect::new(20.0, 20.0, 40.0, 40.0),
            [Color::rgb(0), Color::rgb(0xff0000), Color::rgb(0xffffff)],
        );
        for y in 0..80 {
            for x in 0..80 {
                let red = canvas.pixmap.pixels()[y * 80 + x].red();
                if !(50..60).contains(&x) || !(20..60).contains(&y) {
                    assert_eq!(red, 0, "{x}, {y}");
                }
            }
        }
        assert!(canvas.pixmap.pixels().iter().any(|p| p.red() > 0));
    }
}
