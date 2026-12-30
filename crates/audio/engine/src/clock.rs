// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The sequencer's tick clock: song positions in ticks become sample positions through a running sum of the
//! samples per tick, so every tick lasts a whole number of samples that varies by one from tick to tick.
//!
// spec: audio/timing.md ("Samples per tick", "The tick clock", "Tempo that changes")

/// Samples per tick at `bpm`: the tempo is held as a single, the division is done in doubles.
pub fn samples_per_tick(rate: u32, ppq: u16, bpm: f64) -> f64 {
    f64::from(rate) * 60.0 / (f64::from(bpm as f32) * f64::from(ppq.max(1)))
}

/// The running tick clock of one pass through a song or pattern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clock {
    spt: f64,
    /// The running sum `T`: where the current tick ends, before rounding.
    sum: f64,
    /// First sample of the current tick and the first sample after it.
    start: u64,
    end: u64,
    /// Ticks started so far; the current tick is `ticks - 1`.
    ticks: u64,
}

impl Clock {
    /// A clock before its first tick.
    pub fn new(rate: u32, ppq: u16, bpm: f64) -> Self {
        Clock {
            spt: samples_per_tick(rate, ppq, bpm),
            sum: 0.0,
            start: 0,
            end: 0,
            ticks: 0,
        }
    }

    /// Starts the next tick and returns its first sample and its length (at least 1). Its length is settled with the
    /// tempo in force; a tempo set afterwards sizes the ticks after it.
    pub fn advance(&mut self) -> (u64, usize) {
        self.start = self.end;
        self.sum += self.spt;
        self.end = (self.sum.round_ties_even().max(0.0) as u64).max(self.start.saturating_add(1));
        self.ticks = self.ticks.saturating_add(1);
        (self.start, (self.end - self.start).max(1) as usize)
    }

    /// The tempo for the ticks that start after this call.
    pub fn set_tempo(&mut self, rate: u32, ppq: u16, bpm: f64) {
        self.spt = samples_per_tick(rate, ppq, bpm);
    }

    /// Back to before the first tick (a loop starting again).
    pub fn restart(&mut self) {
        (self.sum, self.start, self.end, self.ticks) = (0.0, 0, 0, 0);
    }

    pub fn samples_per_tick(&self) -> f64 {
        self.spt
    }

    /// The tick's nominal length: `Round(samples per tick)`, at least 1 (gain ramps divide by it).
    pub fn nominal(&self) -> usize {
        (self.spt.round_ties_even() as usize).max(1)
    }

    /// Ticks started so far (the index of the next tick).
    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    /// First sample of the next tick.
    pub fn next_start(&self) -> u64 {
        self.end
    }

    /// First sample of the current tick.
    pub fn start(&self) -> u64 {
        self.start
    }

    /// A clock that has started `n` ticks at a constant tempo (the state after playing up to tick `n`).
    pub fn at_tick(rate: u32, ppq: u16, bpm: f64, n: u64) -> Self {
        let mut c = Clock::new(rate, ppq, bpm);
        // Preserve the running sum's rounding exactly. Within one floating-point exponent, adding the same
        // value advances by a fixed number of representable values once a possible half-way tie has settled.
        // Skip those steps in batches. This matters when a song jumps to a distant marker during playback.
        // At one or fewer samples per tick, the end is always the tick count.
        let minimum_length = c.spt <= 1.0;
        if n == 0 {
            return c;
        }
        if !c.spt.is_finite() {
            c.sum = c.spt;
            c.ticks = n;
            if c.spt == f64::INFINITY {
                c.start = if n == 1 { 0 } else { u64::MAX };
                c.end = u64::MAX;
            } else {
                c.start = n - 1;
                c.end = n;
            }
            return c;
        }
        if c.spt < 0.0 {
            let positive = Clock::at_tick(rate, ppq, -bpm, n);
            c.sum = -positive.sum;
            c.start = n - 1;
            c.end = n;
            c.ticks = n;
            return c;
        }
        if c.spt == 0.0 {
            c.start = n - 1;
            c.end = n;
            c.ticks = n;
            return c;
        }
        while c.ticks < n {
            c.advance();
            if c.ticks == n {
                continue;
            }
            let bits = c.sum.to_bits();
            let next = (c.sum + c.spt).to_bits();
            if next == bits {
                // At this magnitude the float no longer changes. The clock still advances one frame per tick.
                let remaining = n - c.ticks;
                c.start = c.end.saturating_add(remaining - 1);
                c.end = c.end.saturating_add(remaining);
                c.ticks = n;
                break;
            }
            if !c.sum.is_finite() {
                continue;
            }
            let after = (f64::from_bits(next) + c.spt).to_bits();
            let exponent = bits >> 52;
            if next >> 52 != exponent
                || after >> 52 != exponent
                || next <= bits
                || after - next != next - bits
            {
                continue;
            }
            let step = next - bits;
            let last = if exponent < 2046 {
                ((exponent + 1) << 52) - 1
            } else {
                f64::MAX.to_bits()
            };
            let skip = ((last - bits) / step).min(n - c.ticks);
            if skip != 0 {
                // With more than one sample per tick, rounded sums advance by at least one
                // unless the representable step is exactly one and the sum is halfway.
                // Half-way rounding alternates, so the first two steps cover that case.
                let end_after = |count: u64| {
                    if count == 0 {
                        return c.end;
                    }
                    let rounded = |i| f64::from_bits(bits + i * step).round_ties_even() as u64;
                    let mut end = rounded(count).max(c.end.saturating_add(count));
                    end = end.max(rounded(1).saturating_add(count - 1));
                    if count >= 2 {
                        end = end.max(rounded(2).saturating_add(count - 2));
                    }
                    end
                };
                c.start = if minimum_length {
                    c.ticks + skip - 1
                } else {
                    end_after(skip - 1)
                };
                c.sum = f64::from_bits(bits + skip * step);
                c.end = if minimum_length {
                    c.ticks + skip
                } else {
                    end_after(skip)
                };
                c.ticks += skip;
            }
        }
        c
    }

    /// The sample at which tick `n` starts at a constant tempo.
    pub fn frame_of_tick(rate: u32, ppq: u16, bpm: f64, n: u64) -> u64 {
        Clock::at_tick(rate, ppq, bpm, n).end
    }

    /// The tick in which sample `frame` lies at a constant tempo, and that tick's first sample.
    pub fn tick_of_frame(rate: u32, ppq: u16, bpm: f64, frame: u64) -> (u64, u64) {
        let c = Clock::new(rate, ppq, bpm);
        if frame == u64::MAX {
            return (u64::MAX, u64::MAX);
        }
        if c.spt <= 1.0 || c.spt.is_nan() {
            return (frame, frame);
        }
        if c.spt == f64::INFINITY {
            return (0, 0);
        }
        // Every tick occupies at least one frame, so frame + 1 is an upper bound on its tick.
        let (mut low, mut high) = (0, frame + 1);
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if Clock::at_tick(rate, ppq, bpm, mid).next_start() <= frame {
                low = mid;
            } else {
                high = mid;
            }
        }
        (low, Clock::at_tick(rate, ppq, bpm, low).next_start())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// spec: audio/timing.md: at 185 BPM, 96 PPQ and 44100 Hz a tick is 148.986... samples, so ticks are 148 or 149
    /// samples long in the pattern the running sum gives.
    #[test]
    fn ticks_are_whole_samples_from_a_running_sum() {
        let mut c = Clock::new(44100, 96, 185.0);
        assert!((c.samples_per_tick() - 148.986).abs() < 1e-3);
        let mut sum = 0.0f64;
        let mut start = 0u64;
        for _ in 0..10_000 {
            let (s, len) = c.advance();
            sum += c.samples_per_tick();
            assert_eq!(s, start);
            assert!(len == 148 || len == 149, "{len}");
            start = sum.round_ties_even() as u64;
            assert_eq!(s + len as u64, start);
        }
    }

    /// The running sum, not `tick * samples per tick`: at 130 BPM, 96 PPQ and 44100 Hz tick 78 starts at
    /// 16537.4999... (sample 16537), where the product gives exactly 16537.5 (rounded to 16538).
    #[test]
    fn the_sum_decides_half_samples() {
        assert_eq!(Clock::frame_of_tick(44100, 96, 130.0, 78), 16537);
        assert_eq!(Clock::tick_of_frame(44100, 96, 130.0, 16537), (78, 16537));
        assert_eq!(Clock::tick_of_frame(44100, 96, 130.0, 16536).0, 77);
        assert_eq!(Clock::frame_of_tick(44100, 96, 130.0, 0), 0);
    }

    /// The tempo is a single: 123.456 BPM and its nearest single give the same clock.
    #[test]
    fn the_tempo_is_a_single() {
        let a = samples_per_tick(48000, 96, 123.456);
        let b = 48000.0 * 60.0 / (f64::from(123.456f32) * 96.0);
        assert_eq!(a, b);
        assert_ne!(a, 48000.0 * 60.0 / (123.456 * 96.0));
    }

    /// A new tempo sizes the ticks after the one in progress.
    #[test]
    fn tempo_changes_apply_from_the_next_tick() {
        let mut c = Clock::new(44100, 96, 120.0);
        let (_, a) = c.advance();
        c.set_tempo(44100, 96, 60.0);
        let (_, b) = c.advance();
        assert_eq!((a, b), (230, 459));
    }

    #[test]
    fn seeking_keeps_the_exact_running_sum_and_next_tick() {
        for (rate, ppq, bpm) in [
            (44100, 96, 130.0),
            (48000, 96, 123.456),
            (96000, 192, 185.0),
            (8000, 17, 997.0),
            (3, 1, 120.0),
            (5, 2, 120.0),
            (7, 4, 120.0),
        ] {
            let mut stepped = Clock::new(rate, ppq, bpm);
            for n in 0..100_000 {
                if n < 100 || n % 997 == 0 {
                    let mut sought = Clock::at_tick(rate, ppq, bpm, n);
                    assert_eq!(sought, stepped, "{rate} {ppq} {bpm} {n}");
                    let mut next = stepped;
                    assert_eq!(sought.advance(), next.advance());
                }
                stepped.advance();
            }
        }
    }

    #[test]
    fn a_distant_integer_tempo_marker_is_reached_without_visiting_each_tick() {
        let n = 100_000_000_000;
        let c = Clock::at_tick(48000, 96, 120.0, n);
        assert_eq!(
            (c.start(), c.next_start(), c.ticks()),
            ((n - 1) * 250, n * 250, n)
        );
        assert_eq!(
            Clock::tick_of_frame(48000, 96, 120.0, n * 250 + 123),
            (n, n * 250)
        );
        let (tick, start) = Clock::tick_of_frame(48000, 96, 120.0, u64::MAX - 1);
        assert!(
            start < u64::MAX && Clock::at_tick(48000, 96, 120.0, tick + 1).next_start() > start
        );
    }

    #[test]
    fn frame_lookup_matches_the_running_clock_at_tick_boundaries() {
        for (rate, ppq, bpm) in [
            (44100, 96, 130.0),
            (48000, 96, 123.456),
            (8000, 17, 997.0),
            (1, 96, 130.0),
        ] {
            let mut clock = Clock::new(rate, ppq, bpm);
            for tick in 0..1000 {
                let (start, len) = clock.advance();
                if tick < 20 || tick % 37 == 0 {
                    assert_eq!(Clock::tick_of_frame(rate, ppq, bpm, start), (tick, start));
                    assert_eq!(
                        Clock::tick_of_frame(rate, ppq, bpm, start + len as u64 - 1),
                        (tick, start)
                    );
                }
            }
        }
    }
}
