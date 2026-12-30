// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The pages Haze opens in the default web browser: repository documentation, releases, issue reporting and
//! source code. Diagnostics writes a report instead (`crate::diagnostics`).

const REPOSITORY_URL: &str = "https://github.com/kiammota/LemonStudioFork";

pub const WEBSITE_URL: &str = REPOSITORY_URL;
pub const HELP_INDEX_URL: &str = "https://github.com/kiammota/LemonStudioFork/tree/main/docs";
pub const SHORTCUTS_URL: &str =
    "https://github.com/kiammota/LemonStudioFork/blob/main/docs/status.md";
pub const TROUBLESHOOTING_URL: &str =
    "https://github.com/kiammota/LemonStudioFork/blob/main/docs/development.md";
pub const WHATS_NEW_URL: &str = "https://github.com/kiammota/LemonStudioFork/releases";
pub const REPORT_BUG_URL: &str = "https://github.com/kiammota/LemonStudioFork/issues/new/choose";
pub const SOURCE_CODE_URL: &str = REPOSITORY_URL;

/// HELP ▸ Tutorials ▸, as (entry, page): documentation pages for getting started.
pub const TUTORIALS: [(&str, &str); 5] = [
    (
        "Start here",
        "https://github.com/kiammota/LemonStudioFork/blob/main/README.md",
    ),
    (
        "Set up your audio",
        "https://github.com/kiammota/LemonStudioFork/blob/main/docs/development.md",
    ),
    (
        "A tour of the window",
        "https://github.com/kiammota/LemonStudioFork/blob/main/docs/status.md",
    ),
    (
        "Your first song",
        "https://github.com/kiammota/LemonStudioFork/blob/main/README.md",
    ),
    (
        "Command-line rendering",
        "https://github.com/kiammota/LemonStudioFork/blob/main/docs/development.md",
    ),
];

/// Haze's built-in plugin sources.
pub const PLUGINS_URL: &str = "https://github.com/kiammota/LemonStudioFork/tree/main/plugins";

/// Repository folder for each built-in plugin.
const PLUGIN_PAGES: [(&str, &str); 19] = [
    ("Haze Sampler", "haze-sampler"),
    ("Lemon Trio", "lemon-3x-osc"),
    ("Citrus", "citrus"),
    ("Smith", "smith"),
    ("Lemon Slicer", "lemon-slicer"),
    ("Lemon Drum Sampler", "lemon-drum-sampler"),
    ("Lemon SoundFont Player", "lemon-soundfont"),
    ("HazEQ", "haze-eq"),
    ("HazeComp", "haze-comp"),
    ("HazeVerb", "haze-verb"),
    ("HazeLay", "haze-lay"),
    ("HazeClip", "haze-clip"),
    ("HazeFilter", "haze-filter"),
    ("HazePeak", "haze-peak"),
    ("HazeWave", "haze-wave"),
    ("Hazeum", "hazeum"),
    ("HazeTune", "haze-tune"),
    ("HazeSaturate", "haze-saturate"),
    ("HazeQ2", "haze-q2"),
];

/// A plugin menu's Help for Haze's own plugin `name`: its source folder, or the plugin overview if
/// it has none.
pub fn plugin_page(name: &str) -> String {
    match PLUGIN_PAGES.iter().find(|&&(plugin, _)| plugin == name) {
        Some((_, page)) => format!("{PLUGINS_URL}/{page}"),
        None => PLUGINS_URL.to_owned(),
    }
}

/// HELP ▸ Tutorials ▸'s entries.
pub fn tutorial_items() -> Vec<crate::playlist::PItem> {
    TUTORIALS
        .iter()
        .map(|&(label, url)| crate::playlist::PItem::new(label, crate::playlist::Cmd::Web(url)))
        .collect()
}

/// Opens `url` in the default web browser (tests: nothing).
pub fn open(url: &str) {
    if cfg!(test) {
        return;
    }
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(url).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

impl crate::app::App {
    /// Opens `url` in the default web browser, the hint bar saying so.
    pub fn open_web(&mut self, url: &str) {
        open(url);
        self.state.message = Some(format!("Opening {url}"));
    }
}

#[cfg(test)]
mod tests {
    use crate::views::menus::{item_at, works, HELP_ABOUT, HELP_MENU};

    /// HELP's entries that go online work and open their pages.
    #[test]
    fn help_entries_open_their_pages() {
        let mut app = crate::app::App::new(None);
        let at = |label: &str| {
            (0..20)
                .find(|&i| item_at(HELP_MENU, i).is_some_and(|it| it.label == label))
                .unwrap()
        };
        for (label, url) in [
            ("Help index", super::HELP_INDEX_URL),
            ("Keyboard shortcuts", super::SHORTCUTS_URL),
            ("Troubleshooting", super::TROUBLESHOOTING_URL),
            ("Report a bug", super::REPORT_BUG_URL),
            ("What's new", super::WHATS_NEW_URL),
            ("Haze website", super::WEBSITE_URL),
        ] {
            assert!(works(HELP_MENU, item_at(HELP_MENU, at(label)).unwrap()));
            app.menu_item(HELP_MENU, at(label));
            assert_eq!(
                app.state.message.as_deref(),
                Some(format!("Opening {url}").as_str())
            );
        }
    }

    /// Help entries link to the repository's docs and plugin sources.
    #[test]
    fn help_goes_to_the_website() {
        let pages = [
            super::HELP_INDEX_URL,
            super::SHORTCUTS_URL,
            super::TROUBLESHOOTING_URL,
            super::PLUGINS_URL,
        ];
        for url in pages
            .into_iter()
            .chain(super::TUTORIALS.map(|(_, url)| url))
        {
            assert!(
                url.starts_with("https://github.com/kiammota/LemonStudioFork/"),
                "{url}"
            );
        }
    }

    /// Tutorials ▸ works: its submenu lists the wiki's pages for starting out, each opening its page.
    #[test]
    fn tutorials_open_their_pages() {
        use crate::views::menus::submenu;
        let mut app = crate::app::App::new(None);
        let at = (0..20)
            .find(|&i| item_at(HELP_MENU, i).is_some_and(|it| it.label == "Tutorials"))
            .unwrap();
        assert!(works(HELP_MENU, item_at(HELP_MENU, at).unwrap()));
        let items = submenu(HELP_MENU, "Tutorials").unwrap()(&app.state);
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_ref()).collect();
        assert_eq!(
            labels,
            [
                "Start here",
                "Set up your audio",
                "A tour of the window",
                "Your first song",
                "Command-line rendering"
            ]
        );
        crate::playlist::run(&mut app, items[0].cmd.clone());
        assert_eq!(
            app.state.message.as_deref(),
            Some(format!("Opening {}", super::TUTORIALS[0].1).as_str())
        );
    }

    /// About... opens the settings window on its About page, however it's reached.
    #[test]
    fn about_opens_the_about_page() {
        use crate::views::settings::{ABOUT, TABS};
        let mut app = crate::app::App::new(None);
        assert_eq!(TABS.len(), 9);
        assert_eq!(ABOUT, TABS.len());
        assert!(works(HELP_MENU, item_at(HELP_MENU, HELP_ABOUT).unwrap()));
        app.menu_item(HELP_MENU, HELP_ABOUT);
        assert!(app.state.settings.open);
        assert_eq!(app.state.settings.tab, ABOUT);
    }

    /// The About page's buttons open the project's pages.
    #[test]
    fn about_page_buttons_open_the_project_pages() {
        use crate::views::settings::{SAct, SOURCE_CODE, WEBSITE, WIKI};
        let mut app = crate::app::App::new(None);
        for (label, url) in [
            (WEBSITE, super::WEBSITE_URL),
            (WIKI, super::HELP_INDEX_URL),
            (SOURCE_CODE, super::SOURCE_CODE_URL),
        ] {
            app.settings_act(SAct::Button(label));
            assert_eq!(
                app.state.message.as_deref(),
                Some(format!("Opening {url}").as_str())
            );
        }
    }

    /// Every built-in plugin has a source folder link; internal tools fall back to the plugin overview.
    #[test]
    fn built_in_plugins_have_their_pages() {
        for a in crate::plugins::builtin()
            .iter()
            .chain(&crate::plugins::builtin_effects())
        {
            assert_ne!(
                super::plugin_page(&a.desc.name),
                super::PLUGINS_URL,
                "{}",
                a.desc.name
            );
        }
        assert_eq!(
            super::plugin_page(crate::container::CONTAINER),
            super::PLUGINS_URL
        );
        assert_eq!(super::plugin_page("Not a plugin"), super::PLUGINS_URL);
    }
}
