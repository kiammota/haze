// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The app library is compiled as a dependency here, without its own cfg(test).

use app::app::App;
use app::dialog::{fake, Then};
use app::filedlg::{FileDlg, Mode};

#[test]
fn dependency_file_dialog_uses_the_test_answer() {
    let mut app = App::new(None);
    let before = fake::shown();
    fake::answer(Some(std::env::temp_dir().join("mock-project.hz")));
    app.file_dialog(FileDlg::new(Mode::Open, "Open", "project", Then::Nothing));
    assert_eq!(fake::shown(), (before.0 + 1, before.1));
    assert!(!app.modal_open());

    fake::live(true);
    app.file_dialog(FileDlg::new(Mode::Save, "Save", "project", Then::Nothing));
    assert!(app.modal_open(), "live tests draw the in-app dialog");
    fake::live(false);
}
