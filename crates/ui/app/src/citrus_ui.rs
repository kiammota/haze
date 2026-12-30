// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The interface's side of `crate::citrus` (step 9: the session's side stays there).

use crate::citrus::*;

impl crate::app::App {
    /// Hosts Citrus on every Sytrus channel without an instance, started from the channel's saved state (the default
    /// patch when the channel has none). A row waiting for the picker's own instance is left to it; a row whose
    /// instance failed is not tried again.
    pub fn sync_citrus(&mut self) {
        self.host(sync_citrus);
    }
}

#[cfg(all(test, feature = "stock-citrus"))]
mod tests {
    use model::ChannelKind;
    use super::*;
    use crate::app::App;

    /// A Sytrus state: operator 1 as a saw (harmonic levels `1 / h`) to the output, made from Citrus's default patch.
    fn saw_state() -> Vec<u8> {
        citrus::preset::test_state(&(1..=24).map(|h| 1.0 / h as f32).collect::<Vec<_>>())
    }

    /// A Sytrus channel added in the app saves no state while it plays the default patch; one loaded with a patch
    /// saves that patch's bytes, and the reopened project hosts it again from them.
    #[test]
    fn sytrus_channels_save_and_reopen() {
        let path = std::env::temp_dir().join(format!("haze-citrus-{}.hz", std::process::id()));
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
        a.state.session.file = None;
        a.state.session.path = None;
        a.state.session.plugins.available = crate::plugins::builtin();
        let row = crate::projects::add_plugin_channel(
            a.state.session.project.project_mut_for_test(),
            CITRUS,
        );
        let ch = &a.state.session.project.channels[row];
        assert_eq!(
            (ch.kind, ch.plugin.as_deref()),
            (ChannelKind::Plugin, Some(FILE_NAME))
        );
        assert_eq!(
            crate::project_plugins::plugin_title(ch).as_deref(),
            Some(CITRUS)
        );
        a.sync_citrus();
        assert!(a.state.session.hosted_rows.contains(&row));
        assert_eq!(
            a.state.session.plugins.sytrus_file_state(row),
            Some(Vec::new())
        );
        a.save_to_for_test(path.clone());
        let saved = crate::app::read_saved_project_for_test(&path);
        assert_eq!(
            (
                saved.channels[row].plugin.as_deref(),
                saved.channels[row].plugin_state.as_deref()
            ),
            (Some(FILE_NAME), None)
        );

        // A patch goes in (as a preset load does), the project is saved and reopened.
        let fl = saw_state();
        assert!(
            a.state
                .session
                .plugins
                .set_state(row, &citrus::plugin_state_from_fl(&fl))
        );
        a.save_to_for_test(path.clone());
        let saved = crate::app::read_saved_project_for_test(&path);
        assert_eq!(
            saved.channels[row].plugin_state.as_deref(),
            Some(fl.as_slice())
        );
        let mut b = App::new(None);
        b.state.session.plugins.available = crate::plugins::builtin();
        b.open_for_test(path.clone());
        b.wait_for_project_loading();
        b.sync_citrus();
        assert!(
            b.state.session.hosted_rows.contains(&row),
            "{:?}",
            b.state.message
        );
        assert_eq!(
            b.state.session.plugins.sytrus_file_state(row),
            Some(fl.clone())
        );
        b.save_to_for_test(path.clone());
        let again = crate::app::read_saved_project_for_test(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(again.channels[row], saved.channels[row]);
    }
}
