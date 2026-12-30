// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! A bounded, log-frequency history of analyzed audio. Analysis and drawing
//! stay on the UI thread; callers supply spectra from their audio snapshots.

use crate::{Canvas, Color, RasterImage, Rect};

use super::{log_frequency, Spectrum};

pub struct Spectrogram {
    columns: usize,
    bands: usize,
    floor: f32,
    ceiling: f32,
    values: Vec<f32>,
    raster: RasterImage,
    colors: Option<[Color; 3]>,
    dirty: bool,
    next: usize,
    count: usize,
    rate: Option<f32>,
}

impl Spectrogram {
    pub fn new(columns: usize, bands: usize, floor: f32, ceiling: f32) -> Self {
        assert!(
            columns > 0 && bands > 0 && floor.is_finite() && ceiling.is_finite() && ceiling > floor
        );
        Self {
            columns,
            bands,
            floor,
            ceiling,
            values: vec![floor; columns * bands],
            raster: RasterImage::new(
                columns.try_into().expect("columns fit u32"),
                bands.try_into().expect("bands fit u32"),
            )
            .expect("spectrogram fits raster limits"),
            colors: None,
            dirty: true,
            next: 0,
            count: 0,
            rate: None,
        }
    }

    pub fn clear(&mut self) {
        self.values.fill(self.floor);
        self.next = 0;
        self.count = 0;
        self.rate = None;
        self.dirty = true;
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
            let amplitude = spectra
                .iter()
                .map(|s| s.band(low, high, rate))
                .fold(0.0_f32, f32::max);
            let db = 20.0 * amplitude.max(1e-10).log10();
            self.values[offset + band] = db.clamp(self.floor, self.ceiling);
        }
        self.next = (self.next + 1) % self.columns;
        self.count = (self.count + 1).min(self.columns);
        self.dirty = true;
        true
    }

    /// Draw oldest to newest from left to right and low to high from bottom
    /// to top. Empty history uses the background color.
    pub fn draw(&mut self, c: &mut Canvas, rect: Rect, colors: [Color; 3]) {
        if rect.is_empty() {
            return;
        }
        if self.dirty || self.colors != Some(colors) {
            // A fixed palette limits color conversions while preserving the log-frequency history.
            let palette: [u32; 17] = std::array::from_fn(|i| {
                let t = i as f32 / 16.0;
                let color = if t < 0.5 {
                    colors[0].mix(colors[1], t * 2.0)
                } else {
                    colors[1].mix(colors[2], t * 2.0 - 1.0)
                };
                u32::from(color.r) << 16 | u32::from(color.g) << 8 | u32::from(color.b)
            });
            let pixels = self.raster.pixels_mut();
            pixels.fill(palette[0]);
            for x in 0..self.count {
                let slot = (self.next + self.columns - self.count + x) % self.columns;
                let screen_x = self.columns - self.count + x;
                for band in 0..self.bands {
                    let db = self.values[slot * self.bands + band];
                    let t = ((db - self.floor) / (self.ceiling - self.floor)).clamp(0.0, 1.0);
                    pixels[(self.bands - 1 - band) * self.columns + screen_x] =
                        palette[(t * 16.0).round() as usize];
                }
            }
            self.colors = Some(colors);
            self.dirty = false;
        }
        c.raster(rect, &self.raster);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(bin: usize) -> Spectrum {
        let n = 1024;
        let samples: Vec<_> = (0..n)
            .map(|i| 0.5 * (std::f32::consts::TAU * bin as f32 * i as f32 / n as f32).sin())
            .collect();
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
        let low_peak = history.values[24..48]
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        let high_peak = history.values[48..72]
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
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

    #[test]
    fn raster_clips_and_records_one_revisioned_command() {
        let mut canvas = Canvas::new(12, 8, 1.0).unwrap();
        let mut raster = RasterImage::new(3, 2).unwrap();
        raster
            .pixels_mut()
            .copy_from_slice(&[0xff0000, 0xff0000, 0x00ff00, 0xff0000, 0xff0000, 0x00ff00]);
        canvas.clear(Color::rgb(0));
        canvas.begin_gpu_draws();
        canvas.push_clip(Rect::new(2.0, 1.0, 8.0, 6.0));
        canvas.raster(Rect::new(0.0, 0.0, 12.0, 8.0), &raster);
        canvas.pop_clip();
        let draws = canvas.take_gpu_draws();
        assert_eq!(draws.len(), 1);
        assert!(matches!(draws.commands()[0], crate::DrawCommand::Raster(_)));
        let pixel = |x: usize, y: usize| canvas.pixmap.pixels()[y * 12 + x];
        assert_eq!(pixel(1, 2).red(), 0);
        assert_eq!(pixel(3, 2).red(), 255);
        assert_eq!(pixel(9, 5).green(), 255);
        assert_eq!(pixel(10, 5).green(), 0);
    }

    #[test]
    #[ignore = "machine-dependent rendering benchmark"]
    fn benchmark_hazeum_spectrogram() {
        let mut history = Spectrogram::new(64, 32, -80.0, 0.0);
        let mut seed = 42_u32;
        for value in &mut history.values {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *value = -80.0 + (seed as f32 / u32::MAX as f32) * 80.0;
        }
        history.count = 64;
        history.dirty = true;
        let mut canvas = Canvas::new(660, 735, 1.0).unwrap();
        let colors = [
            Color::rgb(0x121212),
            Color::rgb(0xe75320),
            Color::rgb(0xffffff),
        ];
        let start = std::time::Instant::now();
        let mut commands = 0;
        for _ in 0..100 {
            canvas.begin_gpu_draws();
            history.draw(&mut canvas, Rect::new(18.0, 90.0, 624.0, 340.0), colors);
            commands += canvas.take_gpu_draws().len();
        }
        eprintln!(
            "64x32 spectrogram: {:.3} ms/frame, {} GPU raster commands/frame",
            start.elapsed().as_secs_f64() * 10.0,
            commands / 100
        );
    }
}
