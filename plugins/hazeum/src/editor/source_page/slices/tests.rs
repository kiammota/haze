// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::editor::{Page, View};
use crate::sources::sample::{SampleBank, SampleVoice, SampleZone, SampleZoneSpec};
use crate::{hzum, HazeumState};

use super::{button, open_button, WAVE};
use super::super::MODE;

fn wait_for_worker(view: &mut View) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while view.import.is_some() && Instant::now() < deadline {
        view.poll_import();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(view.import.is_none(), "slice worker timed out");
}

fn click(view: &mut View, rect: ui::Rect) {
    view.down(rect.cx(), rect.cy(), false, false, false);
}

#[test]
fn slice_editor_applies_real_zones_and_round_trips_hzum() {
    let params = Arc::new(crate::params::WaveParams::default());
    let mut view = View::new(HazeumState::new(params.clone()), None);
    let mut pcm = vec![0.0; 24_000];
    for start in [0, 4800, 12_000, 19_200] {
        for offset in 0..900 {
            let time = offset as f32 / 48_000.0;
            pcm[start + offset] =
                (time * std::f32::consts::TAU * 150.0).sin() * (-time * 140.0).exp();
        }
    }
    let zone = SampleZone::new(
        SampleZoneSpec {
            sample_rate: 48_000.0,
            key_low: 60,
            key_high: 67,
            root_key: 60,
            ..Default::default()
        },
        pcm,
    )
    .unwrap();
    params
        .sources
        .publish_slot(0, SampleBank::new(vec![zone]).unwrap(), None)
        .unwrap();
    view.edit(MODE[0], view.vals.plain_to_norm(MODE[0], 1.0));
    view.set_page(Page::Sources);
    click(&mut view, open_button());
    wait_for_worker(&mut view);
    let panel = view
        .source_page
        .slices
        .as_ref()
        .expect("analysis should open the editor");
    assert_eq!(panel.preview.markers.starts().len(), 4);

    for scale in [1.0_f32, 1.5] {
        let (width, height) = crate::editor::pixel_size(scale);
        let mut canvas = ui::Canvas::new(width, height, scale).unwrap();
        view.paint(&mut canvas, &theme::current());
        let mut pixels = vec![0; (width * height) as usize];
        canvas.copy_to_xrgb(&mut pixels);
        assert!(pixels.iter().any(|&pixel| pixel != pixels[0]));
        if let Some(dir) = std::env::var_os("HAZEUM_SLICE_CAPTURE_DIR") {
            use std::io::Write;
            let path = std::path::PathBuf::from(dir).join(format!("slices-{scale}x.ppm"));
            let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
            write!(file, "P6\n{width} {height}\n255\n").unwrap();
            for pixel in pixels {
                file.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])
                    .unwrap();
            }
        }
    }

    // Select an existing marker, move it by a frame, then undo the move.
    click(&mut view, button(0, 1));
    click(&mut view, button(0, 6));
    click(&mut view, button(0, 5));
    // Add and delete a marker via the waveform.
    view.down(WAVE.x + WAVE.w * 0.32, WAVE.cy(), false, false, false);
    click(&mut view, button(0, 3));
    click(&mut view, button(1, 5));
    wait_for_worker(&mut view);
    assert!(view.source_page.slices.is_none());
    assert_eq!(view.vals.plain(MODE[0]).round() as i32, 2);
    assert_eq!(params.sources.snapshot().banks[0].zones().len(), 4);

    let container_id = hzum::new_id();
    let mut container = hzum::Container::new(
        container_id.clone(),
        hzum::ContainerMeta {
            name: "Slices".into(),
            ..Default::default()
        },
    );
    let preset = hzum::capture_preset(
        &params,
        hzum::new_id(),
        container_id,
        hzum::PresetMeta {
            name: "Slices".into(),
            ..Default::default()
        },
        &mut container.resources,
    )
    .unwrap();
    container.presets.push(preset);
    let decoded = hzum::decode(&hzum::encode(&container).unwrap()).unwrap();
    let prepared = hzum::prepare_preset(
        &decoded.presets[0],
        &decoded.resources,
        &hzum::WaveRegistry::new(&params),
    )
    .unwrap();
    let bank = &prepared.sources[0];
    assert_eq!(bank.zones().len(), 4);
    for key in 60..64 {
        let mut voice = SampleVoice::start(bank, key, 1.0, 48_000.0).unwrap();
        let energy: f32 = (0..5000)
            .map(|_| voice.next(bank, 0.0, false)[0].abs())
            .sum();
        assert!(energy > 0.9, "slice {key} did not play after HZUM reload");
    }
}
