// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! haze-render: render an FLP project to a 32-bit float WAV with the Haze engine.
//!
//! Usage: haze-render <project.flp> <out.wav> [--pattern N] [--rate HZ] [--factory DIR] [--threads N]
//!
//! `--factory` is the FL Studio install folder used to resolve `%FLStudioFactoryData%` sample
//! paths (default: `C:\Program Files\Image-Line\FL Studio 2026` if present).
//!
//! `--threads` is the number of mixing workers beside the rendering thread (default: one fewer than the physical
//! cores, guessed; 0 renders on one thread). The result is the same sample for sample either way.

use std::path::PathBuf;
use std::process::ExitCode;

use engine::{Engine, PlayMode, SampleLibrary};

fn main() -> ExitCode {
    let worker = clap_host::isolation::is_worker();
    let log_result = if worker {
        hazelog::init_process("clap-worker")
    } else {
        hazelog::init()
    };
    if let Err(error) = log_result {
        eprintln!("HazeLog initialization failed: {error}");
    }
    if worker {
        let code = clap_host::isolation::worker_main();
        hazelog::shutdown();
        return ExitCode::from(code as u8);
    }
    let result = run();
    hazelog::shutdown();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("haze-render: {e}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut positional = Vec::new();
    let mut mode = PlayMode::Song;
    let mut rate = 44100u32;
    let mut factory = SampleLibrary::default_factory_dir();
    let mut threads = engine::parallel::default_workers(None);
    while let Some(a) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match a.as_str() {
            "--pattern" => {
                mode = PlayMode::Pattern(
                    value("--pattern")?
                        .parse()
                        .map_err(|e| format!("--pattern: {e}"))?,
                )
            }
            "--rate" => {
                rate = value("--rate")?
                    .parse()
                    .map_err(|e| format!("--rate: {e}"))?
            }
            "--factory" => factory = Some(PathBuf::from(value("--factory")?)),
            "--threads" => {
                threads = value("--threads")?
                    .parse()
                    .map_err(|e| format!("--threads: {e}"))?
            }
            _ => positional.push(a),
        }
    }
    let [input, output] = positional.as_slice() else {
        return Err(
            "usage: haze-render <project.flp> <out.wav> [--pattern N] [--rate HZ] [--factory DIR] [--threads N]".into(),
        );
    };

    let project = if session::project_files::is_hz(std::path::Path::new(input)) {
        session::project_io::read(std::path::Path::new(input))
            .map(|(_, project, _)| project)
            .map_err(|(error, _)| format!("{input}: {error}"))?
    } else {
        let bytes = std::fs::read(input).map_err(|e| format!("{input}: {e}"))?;
        let file = flp::FlpFile::parse(&bytes).map_err(|e| format!("{input}: {e}"))?;
        flp::project::load(&file).map_err(|e| format!("{input}: {e}"))?
    };

    let mut library = SampleLibrary::new(factory);
    let started = std::time::Instant::now();
    let mut engine = Engine::new(&project, &mut library, rate, mode);
    engine.set_threads((threads > 0).then(|| engine::parallel::Pool::new(threads, None)));
    // A song renders from its start marker and jumps at skips, as the app's export (spec: audio/song-structure.md
    // "Time markers").
    engine.follow_markers();
    let audio = engine.render_all(512);
    let secs = audio.len() as f64 / 2.0 / f64::from(rate);

    let mut out = std::io::BufWriter::new(
        std::fs::File::create(output).map_err(|e| format!("{output}: {e}"))?,
    );
    engine::wav::write_f32_stereo(&mut out, rate, &audio).map_err(|e| format!("{output}: {e}"))?;

    let peak = audio.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    eprintln!(
        "rendered {secs:.2} s in {:.2} s on {} thread(s), peak {peak:.4} ({:+.2} dBFS) -> {output}",
        started.elapsed().as_secs_f64(),
        threads + 1,
        20.0 * peak.max(1e-12).log10()
    );
    let r = &engine.report;
    if r.plugin_channels_silent + r.effects_bypassed + r.automation_clips_ignored > 0 {
        eprintln!(
            "{} effects active; not yet supported: {} plugin channels silent, {} effects bypassed, {} automation clips ignored",
            r.effects_active,
            r.plugin_channels_silent,
            r.effects_bypassed,
            r.automation_clips_ignored
        );
    }
    for (path, why) in &library.failures {
        eprintln!("missing sample: {path} ({why})");
    }
    Ok(())
}
