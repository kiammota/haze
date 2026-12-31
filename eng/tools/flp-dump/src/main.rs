// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later

//! Inspect the OpenFLP interpretation of an external FL Studio project.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (summary, path) = match args.as_slice() {
        [path] => (false, path),
        [flag, path] if flag == "--summary" => (true, path),
        _ => {
            eprintln!("usage: flp-dump [--summary] <file.flp>");
            return ExitCode::from(2);
        }
    };
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("{path}: {error}");
            return ExitCode::from(2);
        }
    };
    let project = match openflp::Project::from_bytes(&bytes) {
        Ok(project) => project,
        Err(error) => {
            eprintln!("{path}: {error}");
            return ExitCode::from(1);
        }
    };
    if summary {
        println!("Header: {:#?}", project.header);
        println!("FL Studio version: {:?}", project.raw_version_string);
        println!("Channels: {}", project.channels.len());
        println!("Patterns: {}", project.patterns.len());
        println!("Arrangements: {}", project.arrangements.len());
        println!("Mixer inserts: {}", project.mixer.inserts.len());
    } else {
        println!("Header: {:#?}", project.header);
        for event in &project.raw_events {
            println!("{event:?}");
        }
    }
    ExitCode::SUCCESS
}
