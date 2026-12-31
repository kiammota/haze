// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later

//! Optional integration test over locally supplied FL Studio projects.

#[test]
#[ignore = "requires local FLP projects in HAZE_TEST_FLP_FILES"]
fn imported_projects_roundtrip_as_native_haze() {
    let paths = std::env::var_os("HAZE_TEST_FLP_FILES").expect("set HAZE_TEST_FLP_FILES");
    let paths: Vec<_> = std::env::split_paths(&paths).collect();
    assert!(!paths.is_empty());
    for path in paths {
        let bytes = std::fs::read(&path).unwrap();
        let imported =
            flpcompat::import_bytes(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let native = hz::encoder::encode(&imported.project, &Default::default()).unwrap();
        let restored = hz::decoder::decode(&native).unwrap();
        assert_eq!(restored.project, imported.project, "{}", path.display());
    }
}
