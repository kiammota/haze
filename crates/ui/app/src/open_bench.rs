// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! UI-thread load of opening a real project: opens it as the app does, then ticks and paints until it has loaded and
//! settled, and prints every tick or paint that held the UI thread for long, with how long the open itself took.
//!
//! `OS_OPEN_BENCH=<project.hz, .flp or .zip> cargo test -p app --lib open_load -- --ignored --nocapture`

use std::time::{Duration, Instant};

use ui::Canvas;

/// A tick or paint at least this long is listed.
const SLOW: Duration = Duration::from_millis(30);

#[test]
#[ignore]
fn open_load() {
    let path = std::path::PathBuf::from(
        std::env::var_os("OS_OPEN_BENCH").expect("set OS_OPEN_BENCH to a project file"),
    );
    assert!(path.is_file(), "project does not exist: {}", path.display());
    let mut app = crate::app::App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    app.state.session.plugins.effects = crate::plugins::builtin_effects();
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    let t0 = Instant::now();
    app.open(path);
    let dispatch = t0.elapsed();
    eprintln!("open: {:.0} ms", dispatch.as_secs_f64() * 1000.0);
    let (mut worst, mut slow, mut ticks) = (Duration::ZERO, 0, 0);
    let mut quiet = 0;
    let mut loaded = (!app.loading()).then(|| t0.elapsed());
    while t0.elapsed() < Duration::from_secs(300) && quiet < 40 {
        let loading = app.loading();
        let t = Instant::now();
        app.tick();
        let tick = t.elapsed();
        let t = Instant::now();
        app.paint(&mut canvas, None);
        let paint = t.elapsed();
        ticks += 1;
        worst = worst.max(tick).max(paint);
        if tick >= SLOW || paint >= SLOW {
            slow += 1;
            eprintln!(
                "{:7.0} ms  tick {:5.0} ms  paint {:5.0} ms  {}  {}",
                t0.elapsed().as_secs_f64() * 1000.0,
                tick.as_secs_f64() * 1000.0,
                paint.as_secs_f64() * 1000.0,
                if loading { "loading" } else { "loaded" },
                app.project_loading().map(|(_, s)| s).unwrap_or_default()
            );
        }
        quiet = if app.loading() { 0 } else { quiet + 1 };
        if quiet > 0 && loaded.is_none() {
            loaded = Some(t0.elapsed());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(quiet, 40, "project did not settle before the deadline");
    assert!(
        app.state.session.path.is_some(),
        "project failed to open: {:?}",
        app.state.message
    );
    eprintln!(
        "QA_METRIC open_dispatch_ms {:.3}",
        dispatch.as_secs_f64() * 1000.0
    );
    eprintln!(
        "QA_METRIC open_loaded_ms {:.3}",
        loaded.expect("loaded project").as_secs_f64() * 1000.0
    );
    eprintln!(
        "QA_METRIC open_settled_ms {:.3}",
        t0.elapsed().as_secs_f64() * 1000.0
    );
    eprintln!(
        "QA_METRIC open_max_ui_step_ms {:.3}",
        worst.as_secs_f64() * 1000.0
    );
    eprintln!(
        "settled in {:.1} s: {ticks} ticks, {slow} slow, worst {:.0} ms",
        t0.elapsed().as_secs_f64(),
        worst.as_secs_f64() * 1000.0
    );
    eprintln!("{}", app.state.message.clone().unwrap_or_default());
    for d in &app.state.dialogs {
        if let crate::dialog::Body::Msg(m) = &d.body {
            eprintln!("box: {}", m.plain());
        }
    }
    // OS_OPEN_BENCH_ZIP=<out.zip>: then Export zipped project... to it, timed the same way.
    let Some(out) = std::env::var_os("OS_OPEN_BENCH_ZIP") else {
        return;
    };
    app.state.dialogs.clear();
    let t0 = Instant::now();
    crate::zipped_ui::export(&mut app, out.into());
    let mut worst = t0.elapsed();
    while app.loading() && t0.elapsed() < Duration::from_secs(300) {
        let t = Instant::now();
        app.tick();
        app.paint(&mut canvas, None);
        worst = worst.max(t.elapsed());
        std::thread::sleep(Duration::from_millis(5));
    }
    eprintln!(
        "zipped in {:.1} s, worst {:.0} ms: {}",
        t0.elapsed().as_secs_f64(),
        worst.as_secs_f64() * 1000.0,
        app.state.message.clone().unwrap_or_default()
    );
}
