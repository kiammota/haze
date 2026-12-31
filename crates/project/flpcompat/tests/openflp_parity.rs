// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Optional comparison against the previous Haze reader using local FLP files.
//!
//! Set HAZE_TEST_FLP_FILES to a platform-separated list of current-layout FLPs,
//! then run `cargo test -p flp --test openflp_parity -- --ignored`.

#[test]
#[ignore = "requires local FLP projects in HAZE_TEST_FLP_FILES"]
fn compare_current_layout_projects_with_previous_reader() {
    let paths = std::env::var_os("HAZE_TEST_FLP_FILES")
        .expect("set HAZE_TEST_FLP_FILES to the FLP paths to compare");
    let paths: Vec<_> = std::env::split_paths(&paths)
        .filter(|path| !path.as_os_str().is_empty())
        .collect();
    assert!(!paths.is_empty(), "no FLP paths supplied");

    let mut failures = 0;
    for path in paths {
        let bytes = std::fs::read(&path).expect("read local FLP");
        let legacy_file = flp::FlpFile::parse(&bytes).expect("read previous container");
        assert!(
            !flp::project::is_legacy(&legacy_file.events().cloned().collect::<Vec<_>>()),
            "{} needs a legacy layout conversion",
            path.display()
        );
        let previous = flp::project::load(&legacy_file).expect("read previous project");
        let imported = flp::openflp_adapter::from_openflp(
            openflp::Project::from_bytes(&bytes).expect("parse with OpenFLP"),
        );
        if previous != imported.project {
            let fields = differing_fields(&previous, &imported.project);
            eprintln!("Import differences in {}: {fields:?}", path.display());
            failures += 1;
        }

        let mut native = imported.file;
        flp::project::apply_native(&imported.project, &mut native).expect("save native project");
        let saved = native.to_bytes().expect("serialize native project");
        let reopened = flp::FlpFile::parse(&saved).expect("read native container");
        let restored = flp::project::load(&reopened).expect("load native project");
        if imported.project != restored {
            let fields = differing_fields(&imported.project, &restored);
            eprintln!(
                "Native round-trip differences in {}: {fields:?}",
                path.display()
            );
            failures += 1;
        }
    }
    assert_eq!(failures, 0, "local FLP comparisons failed");
}

fn differing_fields(left: &model::Project, right: &model::Project) -> Vec<&'static str> {
    let mut fields = Vec::new();
    macro_rules! compare {
        ($($field:ident),+ $(,)?) => {
            $(if left.$field != right.$field { fields.push(stringify!($field)); })+
        };
    }
    compare!(
        saved_by,
        ppq,
        tempo,
        info,
        current_pattern,
        current_arrangement,
        swing,
        groups,
        current_group,
        bar,
        bar_as_signature,
        play_truncated,
        song_mode,
        panning_law,
        fast_declick,
        auto_crossfades,
        performance,
        playlist_view,
        scale_highlight,
        main_volume,
        main_pitch,
        work_time,
        show_info,
        data_folder,
        init_controls,
        controller_links,
        pdc_off,
        channels,
        patterns,
        arrangements,
        mixer,
        automations,
    );
    fields
}
