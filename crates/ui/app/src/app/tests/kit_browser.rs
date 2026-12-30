// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::browser;

#[test]
fn kit_browser_finds_corrected_names_originals_and_historical_paths() {
    let mut app = App::new(None);
    app.state.browser_tab = 0;
    app.state.browser_opts = [
        browser::OPT_FOLDERS,
        browser::OPT_PARENTS,
        browser::OPT_EXPAND,
    ]
    .into_iter()
    .collect();
    for (query, id) in [
        ("electric bass slide", "bass-006"),
        ("eletric bass slide", "bass-006"),
        ("Bass/Fx fall bass drop [008].wav", "bass-008"),
        ("haunted bass", "bass-007"),
        ("bass quake", "bass-009"),
    ] {
        app.state.browser_search = query.into();
        let rows = browser::rows(&app.state);
        assert!(
            rows.iter().any(|row| row.key
                == format!(
                    "0:Haze Kits Essentials/{}/{}",
                    session::haze_kits::samples()
                        .iter()
                        .find(|sample| sample.id == id)
                        .unwrap()
                        .category,
                    id
                )),
            "missing {id} when searching {query}"
        );
    }
}
