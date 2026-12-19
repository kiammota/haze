use super::peaks::{self, Peak, Source};
use super::Wave;

/// Linear interpolation between bin centers preserves extrema without overshoot.
fn envelope(wave: &Wave, frame: f64) -> (f32, f32) {
    let p = (frame / wave.per as f64 - 0.5).clamp(0.0, (wave.peaks.len() - 1) as f64);
    let i = p.floor() as usize;
    let j = (i + 1).min(wave.peaks.len() - 1);
    let t = (p - i as f64) as f32;
    let ((a, b), (c, d)) = (wave.peaks[i], wave.peaks[j]);
    (a + (c - a) * t, b + (d - b) * t)
}

pub(super) fn sample(wave: &Wave, source: Source, left: f64, right: f64, scale: f64) -> Vec<Peak> {
    let (start, end) = source.bounds(wave).unwrap();
    let detailed = source.frames_per_x.abs() / scale <= wave.per as f64;
    let mut points = Vec::with_capacity(((right - left) * scale).ceil() as usize + 4);
    let first = (left * scale).floor() as i64;
    let last = (right * scale).ceil() as i64;
    for pixel in first..last {
        let a = (pixel as f64 / scale).max(start);
        let b = ((pixel + 1) as f64 / scale).min(end);
        let x = ((pixel as f64 + 0.5) / scale).clamp(left, right);
        let (lo, hi) = if detailed {
            envelope(wave, source.frame(x))
        } else {
            peaks::range(wave, source.frame(a), source.frame(b)).unwrap_or((0.0, 0.0))
        };
        points.push(Peak { x, lo, hi });
    }
    if detailed {
        // Include the actual bin centers between pixel centers at high zoom.
        let per = wave.per as f64;
        let a = source.frame(left).min(source.frame(right));
        let b = source.frame(left).max(source.frame(right));
        let first = ((a / per - 0.5).ceil() as usize).min(wave.peaks.len());
        let last = ((b / per - 0.5).floor() as usize).saturating_add(1).min(wave.peaks.len());
        for i in first..last {
            let x = source.x0 + ((i as f64 + 0.5) * per - source.frame0) / source.frames_per_x;
            if x > left && x < right {
                let (lo, hi) = wave.peaks[i];
                points.push(Peak { x, lo, hi });
            }
        }
        points.push(Peak {
            x: left,
            lo: envelope(wave, source.frame(left)).0,
            hi: envelope(wave, source.frame(left)).1,
        });
        points.push(Peak {
            x: right,
            lo: envelope(wave, source.frame(right)).0,
            hi: envelope(wave, source.frame(right)).1,
        });
        points.sort_unstable_by(|a, b| a.x.total_cmp(&b.x));
        points.dedup_by(|a, b| a.x == b.x);
    } else if let (Some(a), Some(b)) = (points.first().copied(), points.last().copied()) {
        points.insert(0, Peak { x: left, ..a });
        points.push(Peak { x: right, ..b });
    }
    points
}
