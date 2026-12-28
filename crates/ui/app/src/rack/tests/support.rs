// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The rack shown with row 0's steps `on` (the rest off), painted so its step buttons can be hit.
fn step_app(c: &mut ui::Canvas, on: &[u32]) -> App {
    let mut app = App::new(None);
    app.state.z = vec![Win::ChannelRack];
    let ch = ch_index(&app.state.session, 0).expect("row 0");
    let ps = per_step(&app.state.session);
    let n = app.state.pattern();
    crate::edit::patterns::pat_mut(&mut app.state.session, n).notes =
        on.iter().map(|&k| Note::step(ch, k * ps)).collect();
    app.paint(c, None);
    app
}

/// Row 0's steps that are on among the first 16.
fn steps(app: &App) -> Vec<u32> {
    let (ch, ps) = (ch_index(&app.state.session, 0).expect("row 0"), per_step(&app.state.session));
    let notes = app.state.session.project.pattern(app.state.pattern()).map(|p| p.notes.clone()).unwrap_or_default();
    (0..16).filter(|&k| step_on(&notes, ch, k, ps)).collect()
}

/// Presses the left or `right` button on row 0's step `k`, moves over to step `to`, and releases.
fn press(app: &mut App, right: bool, k: u32, to: u32) {
    let at = |app: &App, k: u32| {
        let r = app
            .hits
            .iter()
            .rev()
            .find(|h| h.action == crate::app::Action::Step(0, k))
            .map(|h| h.rect)
            .expect("step shown");
        (r.cx(), r.cy())
    };
    let (x, y) = at(app, k);
    app.mouse_move(x, y);
    if right {
        app.mouse_down_right();
    } else {
        app.mouse_down();
    }
    let (x, y) = at(app, to);
    app.mouse_move(x, y);
    app.mouse_up();
}

/// A RIFF chunk: id, little-endian length, body, a pad byte after an odd length.
fn riff_chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut c = id.to_vec();
    c.extend((body.len() as u32).to_le_bytes());
    c.extend(body);
    if body.len() % 2 == 1 {
        c.push(0);
    }
    c
}

/// `smpl` with MIDI unity note `note` (its 4th u32), no loops.
fn smpl(note: u32) -> Vec<u8> {
    let b: Vec<u8> = [0, 0, 22675, note, 0, 0, 0, 0, 0].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
    riff_chunk(b"smpl", &b)
}

/// `acid` with `beats` beats (at body offset 12) and root note `root` flagged as set, meter 4/4, tempo `bpm`.
fn acid(beats: u32, root: u16, bpm: f32) -> Vec<u8> {
    let mut b = 2u32.to_le_bytes().to_vec();
    b.extend(root.to_le_bytes());
    b.extend(0x8000u16.to_le_bytes());
    b.extend(0f32.to_le_bytes());
    b.extend(beats.to_le_bytes());
    b.extend([4, 0, 4, 0]);
    b.extend(bpm.to_le_bytes());
    riff_chunk(b"acid", &b)
}

/// A WAV of `secs` seconds of a 16-bit mono 44.1 kHz tone with chunks `extra` before `data`, in `dir` (the temp
/// folder when `None`) under a name of its own: tests run in parallel.
fn tagged_wav(dir: Option<&std::path::Path>, name: &str, secs: f32, extra: &[Vec<u8>]) -> std::path::PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let k = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let frames = (44100.0 * secs) as usize;
    let data: Vec<u8> = (0..frames).flat_map(|i| (((i as f32 * 0.0627).sin() * 8000.0) as i16).to_le_bytes()).collect();
    let mut fmt = vec![1, 0, 1, 0];
    fmt.extend(44100u32.to_le_bytes());
    fmt.extend(88200u32.to_le_bytes());
    fmt.extend([2, 0, 16, 0]);
    let mut body = b"WAVE".to_vec();
    body.extend(riff_chunk(b"fmt ", &fmt));
    extra.iter().for_each(|c| body.extend(c));
    body.extend(riff_chunk(b"data", &data));
    let mut b = b"RIFF".to_vec();
    b.extend((body.len() as u32).to_le_bytes());
    b.extend(body);
    let dir = dir.map_or_else(std::env::temp_dir, std::path::Path::to_path_buf);
    let p = dir.join(format!("app-tags-{name}-{}-{k}.wav", std::process::id()));
    std::fs::write(&p, b).unwrap();
    p
}

/// TIME `beats` with the method Auto, PITCH and MUL as in `was`.
fn auto(beats: f32, was: [u32; 4]) -> [u32; 4] {
    [(beats * 192.0).to_bits(), was[1], was[2], model::stretch_mode::AUTO as u32]
}

/// The default project's sampler row.
fn sampler_row(app: &App) -> usize {
    (0..app.state.session.project.channels.len())
        .find(|&r| app.state.session.project.channels[r].kind == model::ChannelKind::Sampler)
        .unwrap()
}

/// Row `r`'s Haze Sampler: its sample, root note, stretch method (its menu index) and TIME in steps.
fn sampler_side(app: &App, r: usize) -> (String, i64, i64, i64) {
    let st = app.state.session.plugins.state(r).expect("hosted");
    let (_, json) = crate::plugins::state_json(&st);
    let p = serde_json::from_slice::<serde_json::Value>(json).unwrap()["params"].clone();
    let steps = haze_sampler::params::time_steps(p["ts_time"]["f32"].as_f64().unwrap() as f32);
    let path = app.state.session.plugins.sampler_path(r).unwrap_or_default();
    (path, p["root"]["i32"].as_i64().unwrap(), p["ts_mode"]["i32"].as_i64().unwrap(), steps.round() as i64)
}

/// A file's name as "Name channels after their sample or plugin" gives it.
fn stem(p: &std::path::Path) -> Option<String> {
    p.file_stem().map(|n| n.to_string_lossy().into_owned())
}

/// Target `k` of [`swing_mixer_box_and_led_automation_entries`]: the main swing, channel `ch`'s mixer track, its
/// switch.
fn want_target(k: usize, ch: u16) -> u32 {
    use model::target;
    [target::MAIN_SWING, target::channel(ch, target::CHANNEL_MIXER_TRACK), target::channel(ch, target::CHANNEL_ON)][k]
}

/// The channel menu's Receive notes from ▸ for row `r`: (label, enabled, mark) of each entry.
fn receive(app: &App, r: usize) -> Vec<(String, bool, Mark)> {
    let m = channel_menu(&app.state, r, 0.0, 0.0);
    let sub = m.items.iter().find(|i| i.label == "Receive notes from").expect("Receive notes from ▸");
    sub.children.iter().map(|i| (i.label.to_string(), i.enabled, i.mark)).collect()
}

fn lock_app() -> App {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    app.state.toggles.push("typing");
    app.state.selected_channel = 0;
    app
}

/// A hosted drum instrument with three outputs past its main one.
struct Multi(host::Descriptor);
impl engine::Instrument for Multi {
    fn note_on(&mut self, _: u32, _: u8, _: f32) {}
    fn note_off(&mut self, _: u32, _: u8) {}
    fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    fn extra_outputs(&self) -> usize {
        3
    }
}
impl engine::HostedEffect for Multi {
    fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
}
impl host::Plugin for Multi {
    fn desc(&self) -> &host::Descriptor {
        &self.0
    }
    fn activate(&mut self, _: u32) -> bool {
        true
    }
    fn idle(&mut self) {}
    fn has_editor(&self) -> bool {
        false
    }
    fn editor_open(&self) -> bool {
        false
    }
    fn open_editor(&mut self, _: *mut std::ffi::c_void, _: f32) -> Result<(u32, u32), String> {
        Err(String::new())
    }
    fn editor_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn close_editor(&mut self) {}
    fn save_state(&self) -> Option<Vec<u8>> {
        Some(vec![1, 2, 3])
    }
    fn load_state(&mut self, _: &[u8]) -> bool {
        true
    }
    fn extra_output_names(&self) -> Vec<String> {
        ["Kick", "Snare", "Hats"].map(String::from).to_vec()
    }
}

/// Channel 0 of a test project hosting `Multi` on insert 14, two tracks before the last.
fn multi_app() -> App {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    let desc = host::Descriptor {
        format: host::Format::Clap,
        id: "test.drums".into(),
        name: "Drums".into(),
        vendor: String::new(),
        version: String::new(),
        features: Vec::new(),
        kind: host::Kind::Instrument,
        path: "C:/plugins/Drums.clap".into(),
    };
    let ch = &mut app.state.session.project.project_mut_for_test().channels[0];
    (ch.kind, ch.plugin, ch.mixer_track) = (ChannelKind::Plugin, Some("Drums".into()), 14);
    let mut h = crate::plugins::Hosted::new(std::sync::Arc::new(std::sync::Mutex::new(Multi(desc))));
    h.owner = ch.id;
    app.state.session.plugins.hosted.insert(0, h);
    app
}
