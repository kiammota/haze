// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Diagnostic comparison of real Session/FLP/HZ playback vs offline export across all DSP/device/encoder stages.

use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use model::new_automation;
use model::target;
use model::{
    Arrangement, AutoPoint, Channel, ChannelKind, Clip, ClipSource, Id, InitControl, MixerTrack,
    Note, Pattern, Project, SlotPlugin,
};
use session::export::{Options, Tail};
use session::parity_diag::{diagnose_project_file, diagnose_project_file_in_mode};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "haze-real-diag-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_wav(path: &Path, rate: u32, mono: &[f32]) {
    let bytes = (mono.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend(b"RIFF");
    out.extend((36 + bytes).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(bytes.to_le_bytes());
    for &x in mono {
        out.extend(((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    std::fs::write(path, out).unwrap();
}

fn ch(index: u16, id: u32, name: &str, kind: ChannelKind, mixer_track: u16) -> Channel {
    Channel {
        id: Id(id),
        index,
        kind,
        name: Some(name.into()),
        plugin: None,
        plugin_state: None,
        color: None,
        enabled: true,
        volume: 10000.0 / 12800.0,
        pan: 0.0,
        pitch_cents: 0,
        mixer_track,
        sample_path: None,
        layer_children: Vec::new(),
        envelopes: Default::default(),
        rack: Default::default(),
        misc: Default::default(),
        sound: Default::default(),
        lemon_icon: None,
    }
}

fn build_complex_project(dir: &Path) -> Project {
    let rate = 44100u32;
    let kick_wav = dir.join("kick.wav");
    let snare_wav = dir.join("snare.wav");
    let loop_wav = dir.join("loop.wav");

    let kick: Vec<f32> = (0..18_000)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            let f = 140.0 * (-t * 18.0).exp() + 48.0;
            ((TAU * f * t).sin() * (-t * 7.5).exp() * 0.9) as f32
        })
        .collect();
    let snare: Vec<f32> = (0..16_000usize)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            let tone = (TAU * 195.0 * t).sin() * (-t * 14.0).exp();
            let env = (-t * 11.0).exp();
            ((tone * 0.6 + (((i.wrapping_mul(2654435761)) % 1000) as f64 / 500.0 - 1.0) * 0.4)
                * env
                * 0.85) as f32
        })
        .collect();
    let clip: Vec<f32> = (0..44_100)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            ((TAU * 330.0 * t).sin() * 0.45 + (TAU * 660.0 * t).sin() * 0.25) as f32
        })
        .collect();

    write_wav(&kick_wav, rate, &kick);
    write_wav(&snare_wav, rate, &snare);
    write_wav(&loop_wav, rate, &clip);

    let ppq = 96u16;
    let mut channels = Vec::new();

    // 0: Sampler Kick (routed to track 1)
    let mut c0 = ch(0, 1, "Kick", ChannelKind::Sampler, 1);
    c0.sample_path = Some(kick_wav.to_string_lossy().into_owned());
    c0.volume = 10000.0 / 12800.0;
    c0.pan = -0.15;
    channels.push(c0);

    // 1: Sampler Snare (routed to track 2, lower volume)
    let mut c1 = ch(1, 2, "Snare", ChannelKind::Sampler, 2);
    c1.sample_path = Some(snare_wav.to_string_lossy().into_owned());
    c1.volume = 7200.0 / 12800.0;
    c1.pan = 0.2;
    channels.push(c1);

    // 2: AudioClip (routed to track 3, boosted clip gain + pitched)
    let mut c2 = ch(2, 3, "AudioLoop", ChannelKind::AudioClip, 3);
    c2.sample_path = Some(loop_wav.to_string_lossy().into_owned());
    c2.volume = 9000.0 / 12800.0;
    channels.push(c2);

    // 3: Lemon Trio plugin (FL id: "3x Osc", routed to track 4)
    let mut c3 = ch(3, 4, "Trio", ChannelKind::Plugin, 4);
    c3.plugin = Some("3x Osc".into());
    c3.volume = 8400.0 / 12800.0;
    c3.pan = -0.25;
    channels.push(c3);

    // 4: Citrus plugin (FL id: "Sytrus", routed to track 5)
    let mut c4 = ch(4, 5, "Citrus", ChannelKind::Plugin, 5);
    c4.plugin = Some("Sytrus".into());
    c4.volume = 6800.0 / 12800.0;
    channels.push(c4);

    // 5: Smith plugin (FL id: "Ogun", routed to track 5)
    let mut c5 = ch(5, 6, "Smith", ChannelKind::Plugin, 5);
    c5.plugin = Some("Ogun".into());
    c5.volume = 6400.0 / 12800.0;
    channels.push(c5);

    // Mixer: 0 Master, 1..5 inserts -> bus 6 -> Master 0 + send to bus 7 (Reverb) -> Master 0
    let mut mixer: Vec<MixerTrack> = (0..8u16).map(MixerTrack::new).collect();
    for track in mixer.iter_mut().take(6).skip(1) {
        track.routes = vec![6];
    }
    mixer[2].routes.push(7);
    mixer[2].send_levels.push((7, 0.45));
    mixer[4].routes.push(7);
    mixer[4].send_levels.push((7, 0.35));
    mixer[6].volume = Some(0.7); // slightly attenuated bus fader (0..1)
    mixer[6].pan = Some(-0.125);
    mixer[6].routes = vec![0];
    mixer[7].routes = vec![0];

    // Add real effects using FL recreation IDs: Parametric EQ 2 + Limiter + Soft Clipper + Reeverb 2
    mixer[1].slots[0] = Some(SlotPlugin {
        id: Id(101),
        name: "Fruity Parametric EQ 2".into(),
        state: vec![],
    });
    mixer[6].slots[0] = Some(SlotPlugin {
        id: Id(102),
        name: "Fruity Limiter".into(),
        state: vec![],
    });
    mixer[7].slots[0] = Some(SlotPlugin {
        id: Id(103),
        name: "Fruity Reeverb 2".into(),
        state: vec![],
    });
    mixer[0].slots[0] = Some(SlotPlugin {
        id: Id(104),
        name: "Fruity Soft Clipper".into(),
        state: vec![],
    });

    let mut notes = Vec::new();
    for beat in 0..8u32 {
        let pos = beat * u32::from(ppq);
        notes.push(Note {
            position: pos,
            length: 48,
            channel: 0,
            key: 60,
            velocity: 108,
            ..Note::step(0, pos)
        });
        if beat % 2 == 1 {
            notes.push(Note {
                position: pos,
                length: 48,
                channel: 1,
                key: 60,
                velocity: 100,
                ..Note::step(1, pos)
            });
        }
        notes.push(Note {
            position: pos,
            length: 72,
            channel: 3,
            key: if beat % 2 == 0 { 57 } else { 64 },
            velocity: 92,
            ..Note::step(3, pos)
        });
        if beat % 2 == 0 {
            notes.push(Note {
                position: pos,
                length: 144,
                channel: 4,
                key: 45,
                velocity: 90,
                ..Note::step(4, pos)
            });
            notes.push(Note {
                position: pos,
                length: 96,
                channel: 5,
                key: 69,
                velocity: 85,
                ..Note::step(5, pos)
            });
        }
    }

    let mut pat = Pattern {
        id: Id(200),
        number: 1,
        length: Some(u32::from(ppq) * 8),
        ..Pattern::default()
    };
    pat.notes = notes;

    // Automation clip modulating bus 6 volume
    let bus6_vol = target::mixer(6, target::MIXER_VOLUME);
    let mut auto = new_automation(6, bus6_vol, 0.7, 8.0);
    auto.points = vec![
        AutoPoint::new(0.0, 0.72),
        AutoPoint::new(4.0, 0.88),
        AutoPoint::new(8.0, 0.65),
    ];

    let auto_ch = ch(6, 7, "Bus Vol", ChannelKind::Automation, 0);

    let mut audio_clip = Clip::new(0, u32::from(ppq) * 8, 1, ClipSource::Channel(2));
    audio_clip.set_gain(1.4);
    let mut auto_clip = Clip::new(0, u32::from(ppq) * 8, 2, ClipSource::Channel(6));
    auto_clip.set_id(99);

    let arr = Arrangement {
        number: 1,
        clips: vec![
            Clip::new(0, u32::from(ppq) * 8, 0, ClipSource::Pattern(1)),
            audio_clip,
            auto_clip,
        ],
        ..Default::default()
    };

    Project {
        ppq,
        tempo: Some(128.0),
        main_volume: Some(12800),
        current_pattern: Some(1),
        channels: {
            channels.push(auto_ch);
            channels
        },
        patterns: vec![pat],
        mixer,
        arrangements: vec![arr],
        current_arrangement: Some(0),
        automations: vec![auto],
        init_controls: vec![InitControl {
            head: 0,
            target: bus6_vol,
            value: 9200,
        }],
        ..Default::default()
    }
}

fn assert_stage_parity(
    report: &session::parity_diag::ParityReport,
    context: &str,
    max_db_diff: f64,
) {
    println!("\n{}", report.text);
    let lp = &report.live.device_pre_clamp;
    let ep = &report.export.stages.master_post_gain;
    let (dp, dr, dtp) = lp.delta_db(ep);
    assert!(
        dp.abs() <= max_db_diff && dr.abs() <= max_db_diff && dtp.abs() <= max_db_diff,
        "{context}: Live vs Export Master diverged! dPeak={dp:+.3} dB, dRMS={dr:+.3} dB, dTP={dtp:+.3} dB\n{}",
        report.text
    );
    for (name, dec) in &report.export.decoded_export {
        let (fdp, fdr, fdtp) = lp.delta_db(dec);
        assert!(
            fdp.abs() <= max_db_diff + 0.5 && fdr.abs() <= max_db_diff + 0.5,
            "{context} [{name}]: Decoded export diverged from Live! dPeak={fdp:+.3} dB, dRMS={fdr:+.3} dB, dTP={fdtp:+.3} dB\n{}",
            report.text
        );
    }
}

#[test]
fn native_hz_projects_stage_by_stage_parity_diag() {
    let dir = TempDir::new("flp-hz");
    let project = build_complex_project(&dir.0);

    // Save as real FLP and real .hz
    let flp_path = dir.0.join("complex_original.hz");
    {
        let settings = session::settings_file::SettingsStore::memory();
        let mut original = session::session::Session::new(
            project.clone(),
            session::transport::Transport::new(session::factory_folder::dir(&settings)),
            settings,
        );
        session::project_io::save(&mut original, &flp_path)
            .0
            .unwrap();
    }

    let hz_path = dir.0.join("complex_test.hz");
    {
        let settings = session::settings_file::SettingsStore::memory();
        let mut ses = session::session::Session::new(
            model::Project::default(),
            session::transport::Transport::new(session::factory_folder::dir(&settings)),
            settings,
        );
        ses.plugins = session::plugins::Plugins::builtins();
        ses.plugins.set_rate(48_000);
        session::project_io::open_headless(&mut ses, &flp_path).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while ses.loading.is_some() && std::time::Instant::now() < deadline {
            session::project_io::host_tick(&mut ses);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        for _ in 0..50 {
            session::project_io::host_tick(&mut ses);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        session::project_io::save(&mut ses, &hz_path).0.unwrap();
    }

    for &(label, path) in &[("Original HZ", &flp_path), ("Reopened HZ", &hz_path)] {
        for &hq in &[true, false] {
            let opts = Options {
                hq,
                formats: [true, true, true, true], // WAV 32f, FLAC 16, MP3 192, OGG 192
                wav_depth: 2,
                tail: Tail::Cut,
                ..Options::default()
            };
            let report =
                diagnose_project_file(path, 48_000, Some((0, 96 * 8)), opts, false).unwrap();
            assert_stage_parity(&report, &format!("{label} hq={hq}"), 0.25);
        }
    }
}

#[cfg(feature = "test-util")]
#[test]
fn wrapped_plugins_all_fx_stretch_resampling_and_main_volume_diag() {
    use session::plugins::{HAZEUM, HAZE_Q2, HAZE_SATURATE};

    struct WrapGuard;
    impl Drop for WrapGuard {
        fn drop(&mut self) {
            session::project_plugins::WRAP_BUILTINS.with(|w| w.set(false));
        }
    }
    session::project_plugins::WRAP_BUILTINS.with(|w| w.set(true));
    let _guard = WrapGuard;

    let dir = TempDir::new("all-paths");
    let wav_44 = dir.0.join("loop44.wav");
    let stereo_44: Vec<f32> = (0..44_100)
        .map(|i| {
            let t = i as f64 / 44100.0;
            ((TAU * 220.0 * t).sin() * 0.6 + (TAU * 554.37 * t).sin() * 0.25) as f32
        })
        .collect();
    write_wav(&wav_44, 44100, &stereo_44);

    let ppq = 96u16;
    let mut channels = Vec::new();

    // 0: Wrapped Lemon Trio (uses wrapper_levels = true? Check!)
    let mut c0 = ch(0, 1, "WrappedTrio", ChannelKind::Plugin, 1);
    c0.plugin = Some("Lemon Trio".into());
    c0.volume = 6400.0 / 12800.0;
    c0.pan = -0.3;
    channels.push(c0);

    // 1: Wrapped Hazeum
    let mut c1 = ch(1, 2, "Hazeum", ChannelKind::Plugin, 2);
    c1.plugin = Some(HAZEUM.into());
    c1.volume = 7000.0 / 12800.0;
    channels.push(c1);

    // 2: Sampler with pitch + stretch
    let mut c2 = ch(2, 3, "StretchedSampler", ChannelKind::Sampler, 3);
    c2.sample_path = Some(wav_44.to_string_lossy().into_owned());
    c2.volume = 9000.0 / 12800.0;
    c2.pitch_cents = 350;
    c2.sound.stretch = [0, 0, 12500, 0];
    channels.push(c2);

    // 3: Lemon Slicer (Fruity Slicer)
    let mut c3 = ch(3, 4, "Slicer", ChannelKind::Plugin, 4);
    c3.plugin = Some("Fruity Slicer".into());
    c3.sample_path = Some(wav_44.to_string_lossy().into_owned());
    c3.volume = 8000.0 / 12800.0;
    channels.push(c3);

    // 4: Citrus (with different draft vs render oversampling if possible)
    let mut c4 = ch(4, 5, "SytrusHQ", ChannelKind::Plugin, 5);
    c4.plugin = Some("Sytrus".into());
    c4.volume = 7500.0 / 12800.0;
    channels.push(c4);

    let mut mixer: Vec<MixerTrack> = (0..7u16).map(MixerTrack::new).collect();
    for track in mixer.iter_mut().take(6).skip(1) {
        track.routes = vec![6];
    }
    mixer[6].volume = Some(0.8);
    mixer[6].routes = vec![0];
    mixer[1].slots[0] = Some(SlotPlugin {
        id: Id(201),
        name: "Fruity Filter".into(),
        state: vec![],
    });
    mixer[2].slots[0] = Some(SlotPlugin {
        id: Id(202),
        name: "Fruity Delay 3".into(),
        state: vec![],
    });
    mixer[3].slots[0] = Some(SlotPlugin {
        id: Id(203),
        name: HAZE_SATURATE.into(),
        state: vec![],
    });
    mixer[4].slots[0] = Some(SlotPlugin {
        id: Id(204),
        name: HAZE_Q2.into(),
        state: vec![],
    });

    let mut pat = Pattern {
        id: Id(300),
        number: 1,
        length: Some(u32::from(ppq) * 4),
        ..Pattern::default()
    };
    for beat in 0..4u32 {
        let pos = beat * u32::from(ppq);
        pat.notes.push(Note {
            position: pos,
            length: 72,
            channel: 0,
            key: 60,
            velocity: 100,
            ..Note::step(0, pos)
        });
        pat.notes.push(Note {
            position: pos,
            length: 72,
            channel: 1,
            key: 55,
            velocity: 95,
            ..Note::step(1, pos)
        });
        pat.notes.push(Note {
            position: pos,
            length: 72,
            channel: 2,
            key: 60,
            velocity: 105,
            ..Note::step(2, pos)
        });
        pat.notes.push(Note {
            position: pos,
            length: 48,
            channel: 3,
            key: 60,
            velocity: 100,
            ..Note::step(3, pos)
        });
        pat.notes.push(Note {
            position: pos,
            length: 96,
            channel: 4,
            key: 48,
            velocity: 90,
            ..Note::step(4, pos)
        });
    }

    let arr = Arrangement {
        number: 1,
        clips: vec![Clip::new(0, u32::from(ppq) * 4, 0, ClipSource::Pattern(1))],
        ..Default::default()
    };

    let proj = Project {
        ppq,
        tempo: Some(120.0),
        main_volume: Some(8000), // Non-unity main volume!
        current_pattern: Some(1),
        channels,
        patterns: vec![pat],
        mixer,
        arrangements: vec![arr],
        current_arrangement: Some(0),
        ..Default::default()
    };

    // Host builtins first so wrapped plugin states & instances are properly saved in wrapper format into HZ!
    let hz_path = dir.0.join("wrapped_all_fx.hz");
    {
        let settings = session::settings_file::SettingsStore::memory();
        let mut ses = session::session::Session::new(
            proj.clone(),
            session::transport::Transport::new(session::factory_folder::dir(&settings)),
            settings,
        );
        ses.plugins = session::plugins::Plugins::builtins();
        ses.plugins.set_rate(48_000);
        for &(row, name) in &[(0usize, "Lemon Trio"), (1, HAZEUM)] {
            if let Some(idx) = ses.plugins.index_of(name) {
                ses.plugins.create(row, idx).unwrap();
                ses.hosted_rows.push(row);
            }
        }
        for &(t, k, name) in &[(3u16, 0u8, HAZE_SATURATE), (4, 0, HAZE_Q2)] {
            if let Some(idx) = ses.plugins.effect_index(name) {
                ses.plugins.create_effect(t, k, idx, None).unwrap();
            }
        }
        for _ in 0..30 {
            session::project_io::host_tick(&mut ses);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        session::project_io::save(&mut ses, &hz_path).0.unwrap();
    }

    for &hq in &[true, false] {
        let opts = Options {
            hq,
            formats: [true, false, false, false],
            wav_depth: 1, // 24-bit PCM!
            rate: 44_100, // Export resampling 48k -> 44.1k!
            tail: Tail::Cut,
            ..Options::default()
        };
        let report =
            diagnose_project_file(&hz_path, 48_000, Some((0, 96 * 4)), opts, false).unwrap();
        println!(
            "\n=== WRAPPED/FX/RESAMPLE/MAINVOL hq={hq} ===\n{}",
            report.text
        );
        assert_stage_parity(&report, &format!("wrapped_all_fx hq={hq}"), 0.5);
    }
}

#[test]
fn multicore_citrus_hq_oversample_sampler_fx_and_pattern_mode_diag() {
    use engine::parallel::{self, Pool};
    parallel::set_global(Some(Pool::new(4, None)));
    parallel::configure(true, true);
    parallel::configure_auto(true);

    let dir = TempDir::new("multicore-hq");
    let wav = dir.0.join("sample.wav");
    let s: Vec<f32> = (0..48_000)
        .map(|i| {
            let t = i as f64 / 48_000.0;
            ((TAU * 110.0 * t).sin() * 0.5 + (TAU * 330.0 * t).sin() * 0.25) as f32
        })
        .collect();
    write_wav(&wav, 48_000, &s);

    let ppq = 96u16;
    let mut c0 = ch(0, 1, "BoostedSampler", ChannelKind::Sampler, 1);
    c0.sample_path = Some(wav.to_string_lossy().into_owned());
    c0.volume = 9600.0 / 12800.0;
    c0.sound.sampler_flags =
        Some(model::ChannelSound::RESAMPLE | model::ChannelSound::KEEP_ON_DISK);
    c0.sound.fx.flags = model::SampleFx::FADE_STEREO;
    c0.sound.fx.boost = 180;

    let mut c1 = ch(1, 2, "SytrusOversampled", ChannelKind::Plugin, 2);
    c1.plugin = Some("Sytrus".into());
    c1.volume = 9000.0 / 12800.0;

    let mut pat = Pattern {
        id: Id(10),
        number: 1,
        length: Some(u32::from(ppq) * 4),
        ..Pattern::default()
    };
    for b in 0..4u32 {
        let pos = b * u32::from(ppq);
        pat.notes.push(Note {
            position: pos,
            length: 72,
            channel: 0,
            key: 60,
            velocity: 100,
            ..Note::step(0, pos)
        });
        pat.notes.push(Note {
            position: pos,
            length: 96,
            channel: 1,
            key: 48,
            velocity: 95,
            ..Note::step(1, pos)
        });
    }
    let arr = Arrangement {
        number: 1,
        clips: vec![Clip::new(0, u32::from(ppq) * 4, 0, ClipSource::Pattern(1))],
        ..Default::default()
    };

    let mut mixer: Vec<MixerTrack> = (0..4u16).map(MixerTrack::new).collect();
    mixer[1].routes = vec![3];
    mixer[2].routes = vec![3];
    mixer[3].routes = vec![0];
    mixer[3].volume = Some(0.8);
    // Boosted HazEQ in HQ+ mode
    let mut eq_st = vec![0u8; 320];
    eq_st[292..296].copy_from_slice(&3i32.to_le_bytes()); // HQ+
    mixer[3].slots[0] = Some(SlotPlugin {
        id: Id(20),
        name: "Fruity Parametric EQ 2".into(),
        state: eq_st,
    });

    let proj = Project {
        ppq,
        tempo: Some(125.0),
        main_volume: Some(12800),
        current_pattern: Some(1),
        channels: vec![c0, c1],
        patterns: vec![pat],
        mixer,
        arrangements: vec![arr],
        current_arrangement: Some(0),
        ..Default::default()
    };

    let hz_path = dir.0.join("multicore_hq.hz");
    {
        let settings = session::settings_file::SettingsStore::memory();
        let mut ses = session::session::Session::new(
            proj,
            session::transport::Transport::new(session::factory_folder::dir(&settings)),
            settings,
        );
        ses.plugins = session::plugins::Plugins::builtins();
        ses.plugins.set_rate(48_000);
        for _ in 0..30 {
            session::project_io::host_tick(&mut ses);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        // Configure Citrus with 1x draft oversampling (s[30]=0) and 8x render oversampling (s[31]=3),
        // plus waveshaper/filter/FX to test draft-vs-render oversampling parity.
        if let Some(st) = ses.plugins.state(1)
            && let Some((stored, body)) = citrus::state::State::unpack(&st)
            && let Some(mut cst) = citrus::state::State::from_bytes(&body)
        {
            cst.s[28] = 0;
            cst.s[29] = 0;
            cst.s[30] = 0; // draft: 1x
            cst.s[31] = 3; // render: 8x
            cst.matrix[0] = 256; // op1 -> op1 self-FM
            cst.matrix[8] = 256; // op1 -> out
            cst.matrix[7] = 256; // op1 -> FX
            cst.modules[7].header[1] = 256; // Filter 1 active
            let encoded = citrus::state::State::pack(stored, &cst.to_bytes(Some(&body)));
            ses.plugins.set_state(1, &encoded);
        }
        session::project_io::save(&mut ses, &hz_path).0.unwrap();
    }

    let opts = Options {
        hq: true,
        formats: [true, false, false, false],
        wav_depth: 2,
        tail: Tail::Cut,
        ..Options::default()
    };
    let report = diagnose_project_file(&hz_path, 48_000, Some((0, 96 * 4)), opts, false).unwrap();
    println!(
        "\n=== MULTICORE CITRUS OVERSAMPLE (1x vs 8x) + SAMPLER FX + HAZEQ HQ+ ===\n{}",
        report.text
    );
    assert_stage_parity(&report, "multicore_citrus_hq", 0.35);
}

#[test]
fn remaining_fx_synths_direct_outputs_and_pattern_mode_diag() {
    use session::plugins::{
        HAZE_CLIP, HAZE_COMP, HAZE_FILTER, HAZE_LAY, HAZE_PEAK, HAZE_TUNE, HAZE_VERB,
    };

    let dir = TempDir::new("remaining-vectors");
    let kick_wav = dir.0.join("kick.wav");
    let mono: Vec<f32> = (0..22_050)
        .map(|i| {
            let t = i as f64 / 44_100.0;
            ((TAU * 90.0 * t).sin() * (-t * 6.0).exp() * 0.85) as f32
        })
        .collect();
    write_wav(&kick_wav, 44_100, &mono);

    let ppq = 96u16;
    let mut c0 = ch(0, 1, "DrumSampler", ChannelKind::Plugin, 1);
    c0.plugin = Some(session::drums::LEMON_DRUMS.into());
    c0.sample_path = Some(kick_wav.to_string_lossy().into_owned());
    c0.volume = 9000.0 / 12800.0;

    let mut c1 = ch(1, 2, "3xOsc", ChannelKind::Plugin, 2);
    c1.plugin = Some("3x Osc".into());
    c1.volume = 8000.0 / 12800.0;

    let mut mixer: Vec<MixerTrack> = (0..5u16).map(MixerTrack::new).collect();
    mixer[1].routes = vec![3];
    mixer[2].routes = vec![4];
    mixer[3].routes = vec![0];
    mixer[4].routes = vec![0];

    mixer[1].slots[0] = Some(SlotPlugin {
        id: Id(101),
        name: HAZE_FILTER.into(),
        state: vec![],
    });
    mixer[1].slots[1] = Some(SlotPlugin {
        id: Id(102),
        name: HAZE_COMP.into(),
        state: vec![],
    });
    mixer[2].slots[0] = Some(SlotPlugin {
        id: Id(103),
        name: HAZE_VERB.into(),
        state: vec![],
    });
    mixer[2].slots[1] = Some(SlotPlugin {
        id: Id(104),
        name: HAZE_LAY.into(),
        state: vec![],
    });
    mixer[3].slots[0] = Some(SlotPlugin {
        id: Id(105),
        name: HAZE_CLIP.into(),
        state: vec![],
    });
    mixer[3].slots[1] = Some(SlotPlugin {
        id: Id(106),
        name: HAZE_PEAK.into(),
        state: vec![],
    });
    mixer[4].slots[0] = Some(SlotPlugin {
        id: Id(107),
        name: HAZE_TUNE.into(),
        state: vec![],
    });

    let mut pat = Pattern {
        id: Id(200),
        number: 1,
        length: Some(u32::from(ppq) * 4),
        ..Pattern::default()
    };
    for b in 0..4u32 {
        let pos = b * u32::from(ppq);
        pat.notes.push(Note {
            position: pos,
            length: 48,
            channel: 0,
            key: 60,
            velocity: 110,
            ..Note::step(0, pos)
        });
        pat.notes.push(Note {
            position: pos + 48,
            length: 48,
            channel: 1,
            key: 57,
            velocity: 95,
            ..Note::step(1, pos + 48)
        });
    }
    let arr = Arrangement {
        number: 1,
        clips: vec![Clip::new(0, u32::from(ppq) * 4, 0, ClipSource::Pattern(1))],
        ..Default::default()
    };
    let proj = Project {
        ppq,
        tempo: Some(120.0),
        main_volume: Some(10_000),
        current_pattern: Some(1),
        channels: vec![c0, c1],
        patterns: vec![pat],
        mixer,
        arrangements: vec![arr],
        current_arrangement: Some(0),
        ..Default::default()
    };
    let hz_path = dir.0.join("remaining.hz");
    {
        let settings = session::settings_file::SettingsStore::memory();
        let mut ses = session::session::Session::new(
            proj,
            session::transport::Transport::new(session::factory_folder::dir(&settings)),
            settings,
        );
        ses.plugins = session::plugins::Plugins::builtins();
        ses.plugins.set_rate(48_000);
        for _ in 0..30 {
            session::project_io::host_tick(&mut ses);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        session::project_io::save(&mut ses, &hz_path).0.unwrap();
    }

    let opts = Options {
        hq: true,
        formats: [true, false, false, false],
        wav_depth: 2,
        tail: Tail::Cut,
        ..Options::default()
    };
    let report =
        diagnose_project_file(&hz_path, 48_000, Some((0, 96 * 4)), opts.clone(), false).unwrap();
    println!("\n=== REMAINING FX/SYNTHS (SONG MODE) ===\n{}", report.text);
    assert_stage_parity(&report, "remaining_fx_synths_song", 0.35);

    let pat_report =
        diagnose_project_file_in_mode(&hz_path, 48_000, Some((0, 96 * 4)), opts, false, false)
            .unwrap();
    println!(
        "\n=== REMAINING FX/SYNTHS (PATTERN MODE) ===\n{}",
        pat_report.text
    );
    assert_stage_parity(&pat_report, "remaining_fx_synths_pattern", 0.35);
}
