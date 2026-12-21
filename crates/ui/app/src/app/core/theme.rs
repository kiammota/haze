use crate::app::*;

/// The project's bar as the Project page names it: "Time signature: 3/8" or "Time division: 5 beats of 3 steps".
pub(in crate::app) fn bar_text(p: &Project) -> String {
    let (beats, steps) = p.bar();
    if p.bar_is_signature() {
        format!("Time signature: {beats}/{}", crate::settings_window::denominator_text(steps))
    } else {
        format!("Time division: {beats} beats of {steps} steps")
    }
}

pub(in crate::app) fn monitor_cfg_path() -> Option<PathBuf> {
    paths::user_file("monitor.txt")
}

/// Monitor settings from `monitor.txt` in the user folder (written by the debug panel's Save), else defaults.
pub(in crate::app) fn load_monitor_cfg() -> crate::monitor::Settings {
    let mut cfg = crate::monitor::Settings::default();
    if let Some(text) = monitor_cfg_path().and_then(|p| std::fs::read_to_string(p).ok()) {
        cfg.load(&text);
    }
    cfg
}

pub(in crate::app) fn cable_cfg_path() -> Option<PathBuf> {
    paths::user_file("cables.txt")
}

/// Cable physics factors from `cables.txt` in the user folder (written by the cable debug panel's Save), else
/// defaults.
pub(in crate::app) fn load_cable_cfg() -> crate::cable::Tuning {
    let mut t = crate::cable::Tuning::default();
    if let Some(text) = cable_cfg_path().and_then(|p| std::fs::read_to_string(p).ok()) {
        t.load(&text);
    }
    t
}

pub(in crate::app) fn save_cable_cfg(t: &crate::cable::Tuning) -> Result<PathBuf, String> {
    let p = cable_cfg_path().ok_or("no user folder")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, t.dump()).map_err(|e| e.to_string())?;
    Ok(p)
}

pub(in crate::app) fn save_monitor_cfg(cfg: &crate::monitor::Settings) -> Result<PathBuf, String> {
    let p = monitor_cfg_path().ok_or("no user folder")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, cfg.dump()).map_err(|e| e.to_string())?;
    Ok(p)
}

/// Read a `.flstheme` (spec ui/flstheme.md) or a Haze theme text file.
pub fn theme_from_file(path: &std::path::Path) -> Result<Theme, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes);
    let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("flstheme")) {
        Ok(skin_theme(Design::Citrus, &name, Some(&text)))
    } else {
        Theme::parse(&name, &text)
    }
}

/// The theme: the saved design's (spec: ui/lemon-design.md); for Classic `theme.txt` in the user folder
/// (`paths::user_dir`), else the last imported `current.flstheme`, else the default.
pub(in crate::app) fn load_theme() -> Theme {
    let t = design_theme(saved_design(), true);
    theme::set_current(&t.colors);
    t
}

/// The legacy settings folder moves to the current user folder once at startup so browser folders, presets,
/// the design and the theme carry over.
pub fn move_old_settings() {
    if cfg!(test) {
        return;
    }
    let (Some(old), Some(new)) = (paths::legacy_dir(), paths::user_dir()) else { return };
    if old.is_dir() && !new.exists() {
        let _ = std::fs::rename(&old, &new);
    }
}

/// The design named in `design.txt` in the user folder; Lemon when there is none. Tests always use Classic.
pub fn saved_design() -> Design {
    if cfg!(test) {
        return Design::Citrus;
    }
    paths::user_file("design.txt")
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| Design::parse(&t))
        .unwrap_or(Design::Citrus)
}

pub(in crate::app) fn save_design(d: Design) {
    if cfg!(test) {
        return;
    }
    if let Some(dir) = paths::user_dir() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("design.txt"), d.name());
    }
}

/// The theme of skin `d` (`saved` = coloured by the saved theme files, else the skin's own colours): Lemon takes the
/// saved `current.flstheme`; Citrus `theme.txt` (Haze's token file, Citrus only), else `current.flstheme`.
pub fn design_theme(d: Design, saved: bool) -> Theme {
    if d == Design::Citrus && saved {
        return load_theme_inner();
    }
    let text = saved.then(saved_fl_text).flatten().unwrap_or_else(|| theme::design::skin_text(Design::Citrus));
    skin_theme(d, "Citrus", Some(&text))
}

/// Skin `d` coloured by the `.flstheme` text `fl` (`None`: the skin's own colours; spec: ui/theme-presets.md "Skins").
pub fn skin_theme(d: Design, name: &str, fl: Option<&str>) -> Theme {
    let th = fl.map(theme::FlTheme::parse);
    Theme::new(name, theme::design::palette(d, th.as_ref()), theme::Adjust::default())
}

/// The text of the `current.flstheme` the Classic design loads at start (`load_theme_inner`; `None` when `theme.txt`
/// comes first, or there is none). Tests have none.
pub(in crate::app) fn saved_fl_text() -> Option<String> {
    let dir = theme_dir()?;
    if dir.join("theme.txt").exists() {
        return None;
    }
    std::fs::read(dir.join("current.flstheme"))
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .filter(|text| !theme::presets::is_retired(text))
}

pub(in crate::app) fn load_theme_inner() -> Theme {
    if cfg!(test) {
        return Theme::default();
    }
    let Some(dir) = paths::user_dir() else { return Theme::default() };
    for f in ["theme.txt", "current.flstheme"] {
        let p = dir.join(f);
        if p.exists() {
            if f == "current.flstheme"
                && std::fs::read_to_string(&p).is_ok_and(|text| theme::presets::is_retired(&text))
            {
                continue;
            }
            match theme_from_file(&p) {
                Ok(t) => return t,
                Err(e) => eprintln!("theme {f}: {e}; using the default"),
            }
        }
    }
    Theme::default()
}
