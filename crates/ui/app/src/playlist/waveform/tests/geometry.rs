use super::{source, wave};
use super::super::{columns, Source};

#[test]
fn high_zoom_preserves_bin_extrema_and_asymmetry_in_both_directions() {
    let wave = wave(&[(-0.1, 0.2), (-0.8, 0.3), (-0.05, 0.9), (0.0, 0.0)]);
    for reverse in [false, true] {
        let mut map = source(400.0, &wave);
        if reverse {
            map.frame0 = wave.frames as f64;
            map.frames_per_x *= -1.0;
        }
        let peaks = columns::sample(&wave, map, 0.0, 400.0, 1.0);
        assert!(peaks.windows(2).all(|p| p[0].x <= p[1].x));
        assert!(peaks.iter().any(|p| p.lo == -0.8 && p.hi == 0.3));
        assert!(peaks.iter().any(|p| p.lo == -0.05 && p.hi == 0.9));
        assert!(peaks.iter().all(|p| p.lo >= -0.8 && p.hi <= 0.9));
    }
}

#[test]
fn low_zoom_keeps_transients_in_their_pixel() {
    let mut data = vec![(-0.01, 0.01); 1024];
    data[511] = (-0.9, 0.75);
    let wave = wave(&data);
    let peaks = columns::sample(&wave, source(32.0, &wave), 0.0, 32.0, 1.0);
    assert!(peaks.iter().any(|p| p.lo == -0.9 && p.hi == 0.75));
    assert!(peaks.iter().filter(|p| p.x < 15.0).all(|p| p.hi == 0.01));
}

#[test]
fn source_bounds_respect_trim_and_reverse() {
    let wave = wave(&[(-0.1, 0.1); 4]);
    let map = Source { x0: 10.0, x1: 100.0, frame0: 300.0, frames_per_x: -5.0 };
    assert_eq!(map.bounds(&wave), Some((18.8, 70.0)));
}

#[test]
fn decoded_audio_uses_the_same_peak_data() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../audio/engine/tests/data/click_sine.mp3");
    let sample = engine::sample::load(&path).unwrap();
    let wave = super::super::Wave::from_sample(&sample);
    let map = source(100.0, &wave);
    let peaks = columns::sample(&wave, map, 0.0, 100.0, 1.0);
    assert!(peaks.iter().any(|p| p.hi > 0.0 && p.lo < 0.0));
    assert!(peaks.iter().all(|p| p.lo <= p.hi));
}

#[test]
fn reversed_sampler_maps_trimmed_windows_to_original_frames() {
    let map = super::super::clip::waveform_source_ms;
    assert_eq!(map(100.0, 48000, 48000, false), 100.0);
    assert_eq!(map(100.0, 48000, 48000, true), 900.0);
    assert_eq!(map(400.0, 48000, 48000, true), 600.0);
}

#[test]
fn columns_use_exact_bin_extrema_without_interpolating_at_any_zoom() {
    let wave = wave(&[(-0.1, 0.2), (-0.8, 0.3), (-0.05, 0.9), (0.0, 0.0)]);
    for width in [2.0, 7.5, 400.0] {
        for scale in [1.0, 1.5, 2.0] {
            for reverse in [false, true] {
                let mut map = source(width, &wave);
                if reverse {
                    map.frame0 = wave.frames as f64;
                    map.frames_per_x *= -1.0;
                }
                let peaks = columns::sample(&wave, map, 0.0, width, scale);
                assert!(!peaks.is_empty());
                for pair in peaks.chunks_exact(2) {
                    assert_eq!((pair[0].lo, pair[0].hi), (pair[1].lo, pair[1].hi));
                    assert!(pair[0].x < pair[1].x);
                    let midpoint = (pair[0].x + pair[1].x) * 0.5;
                    let pixel = (midpoint * scale).floor();
                    let a = (pixel / scale).max(0.0);
                    let b = ((pixel + 1.0) / scale).min(width);
                    let expected = super::super::peaks::range(&wave, map.frame(a), map.frame(b)).unwrap();
                    assert_eq!((pair[0].lo, pair[0].hi), expected, "{width} {scale} {reverse}");
                }
            }
        }
    }
}
