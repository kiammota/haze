// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Views of the main window, laid out from the measured default layout.
// spec: ui/main-window.md

pub(crate) mod activity_meter;
pub mod browser;
pub mod cabledebug;
pub mod channel_win;
pub(crate) mod color_picker;
pub mod command_palette;
pub mod container;
pub mod data_folder;
pub mod factory_folder;
pub mod delete_fx;
pub mod drag_preview;
pub mod dialog;
pub mod menus;
pub mod midi_form;
pub mod midi_page;
pub mod mondebug;
pub mod notifications;
pub mod plugin_install;
pub mod settings;
pub mod mixer;
pub mod piano;
pub mod patterns;
pub mod perf;
pub mod plugin_palette;
pub mod playlist;
pub mod project_forms;
pub mod rack;
pub(crate) mod sampler_route;
pub mod remote_box;
pub mod export_form;
pub mod save_form;
pub mod arpeggiate;
pub mod strum;
pub mod note_props;
pub mod piano_dlg;
pub mod tapper;
pub mod touch;
pub mod events;
pub mod theme_preview;
pub mod toolbar;
pub mod typein;

use std::borrow::Cow;

use ui::{kit, Color, Rect};

use crate::app::{Action, Bar, Scroll, Seg, State, Ui, Win};

/// A combo with the shared menu indicator animation.
pub fn menu_combo(ui: &mut Ui, r: Rect, text: &str, font: ui::Font, st: kit::State) {
    let t = ui.t;
    kit::combo_body(ui.c, t, r, text, font, st);
    let open = !st.disabled && (st.pressed || ui.menu_open_at(r));
    ui.menu_arrow(
        r.right() - 10.0,
        r.cy(),
        kit::MenuIndicator::triangle(4.0),
        r,
        st.hover && !st.disabled,
        open,
        if st.hover { t.glyph } else { t.glyph_dim },
    );
}
use crate::icons::{self, Icon};

/// Per-frame values that don't live in `State`.
pub struct FrameInfo {
    pub title: String,
    pub hint: Cow<'static, str>,
    /// External audio file currently hovering over the Playlist.
    pub(crate) external_drop_preview: Option<crate::file_drop::Preview>,
    pub playing: bool,
    /// Playing but held by Play (pause).
    pub paused: bool,
    /// Playback position in ticks of the running mode (a pattern wraps at its end), and whether that mode is
    /// the playlist. Every playhead and the time display read these, never the UI's own tempo or mode.
    pub tick: f64,
    pub song: bool,
    /// The tempo the toolbar shows: the one playback plays at (tempo automation moves it), else the project's.
    pub tempo: f64,
    pub peaks: (f32, f32),
    /// Notes playing now, as (channel index, key).
    pub sounding: Vec<(u16, u16)>,
    /// The song position slider's handle is being dragged (it shows the dragged position, not the playhead).
    pub song_pos_drag: bool,
    pub clip_gain_drag: Option<usize>,
    /// What the toolbar editor's drag carries (spec: ui/toolbar-menu.md §8).
    pub bar_drag: Option<crate::toolbar::BarDrag>,
    pub panel_drag: Option<(Win, (f32, f32), Rect)>,
}

/// Draws clipped single-line text, highlighting matched Unicode character `indices` in `highlight` color.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_highlighted_text(
    c: &mut ui::Canvas,
    font: ui::Font,
    x: f32,
    y: f32,
    max_w: f32,
    color: Color,
    highlight: Color,
    text: &str,
    indices: &[usize],
) {
    if indices.is_empty() || text.is_empty() {
        c.text_clip(font, x, y, max_w, color, text);
        return;
    }
    let clip = Rect::new(x, y - 2.0, max_w.max(0.0), c.line_height(font) + 4.0);
    c.push_clip(clip);
    let mut cx = x;
    let mut cur_hi = false;
    let mut seg_start = 0usize;
    let mut idx_pos = 0usize;
    for (ci, (byte_i, _)) in text.char_indices().enumerate() {
        while idx_pos < indices.len() && indices[idx_pos] < ci {
            idx_pos += 1;
        }
        let is_hi = idx_pos < indices.len() && indices[idx_pos] == ci;
        if ci == 0 {
            cur_hi = is_hi;
        } else if is_hi != cur_hi {
            let w = c.text(
                font,
                cx,
                y,
                if cur_hi { highlight } else { color },
                &text[seg_start..byte_i],
            );
            cx += w;
            seg_start = byte_i;
            cur_hi = is_hi;
        }
        if cx > x + max_w {
            break;
        }
    }
    if seg_start < text.len() && cx <= x + max_w {
        c.text(
            font,
            cx,
            y,
            if cur_hi { highlight } else { color },
            &text[seg_start..],
        );
    }
    c.pop_clip();
}

/// Standard kit button showing a centred 14 px label or 14×14 icon; `live` gates hit-testing for stacked windows.
pub(super) fn action_button(
    ui: &mut Ui,
    live: bool,
    r: Rect,
    a: Action,
    hint: &'static str,
    face: Result<&str, Icon>,
    on: bool,
) {
    let hov = live && ui.hit(r, a.clone(), hint);
    let down = live && ui.down(r, &a);
    let t = ui.t;
    kit::button(ui.c, t, r, kit::State::new(hov, down, on));
    let ink = if hov { t.tx(0xffffff) } else { t.text };
    match face {
        Ok(text) => {
            ui.c.text_aligned(
                ui::Font::new(14),
                r.cx(),
                r.cy(),
                ui::TextAlign::Center,
                ink,
                text,
            );
        }
        Err(icon) => icons::draw(
            ui.c,
            icon,
            Rect::new(r.cx() - 7.0, r.cy() - 7.0, 14.0, 14.0),
            ink,
        ),
    }
}

/// UI text at a nominal size (Cuprum; spec §10).
pub fn fnt(size: f32) -> ui::Font {
    ui::Font::new(size.round() as u16)
}

/// The light display face (song position).
pub fn light(size: f32) -> ui::Font {
    ui::Font::light(size.round() as u16, 0)
}

/// Display scale of popup menus and combo lists for a window at scale `main`: General ▸ Display ▸ Pop-ups scaling
/// (Main = `main`). Their row heights follow it (`ui::kit::menu::metrics`). Spec: ui/ui-scaling.md §1–2.
pub fn popup_scale(main: f32) -> f32 {
    let pct = crate::prefs::choice(&crate::prefs::POPUPS_SCALING)
        .strip_suffix('%')
        .and_then(|p| p.parse::<f32>().ok());
    pct.map_or(main, |p| p / 100.0)
}

/// Top of the workspace (§1) below the toolbar of two rows (the classic layout).
pub const WORK_Y: f32 = 83.0;

/// Top of the workspace and the browser now: the window's top while the toolbar is hidden (spec: ui/toolbar-menu.md
/// §5), else the top band's bottom (`band_h`).
pub fn work_y(s: &State) -> f32 {
    if s.toolbar.hidden { 0.0 } else { band_h(s) }
}

/// Display scale of the main window's top band (the toolbar rows, `WORK_Y` tall in its own px for two rows) for a
/// window at scale `main`: General ▸ Display ▸ Toolbars scaling (Main = `main`). Spec: ui/ui-scaling.md §1.
pub fn toolbar_scale(main: f32) -> f32 {
    let pct = crate::prefs::choice(&crate::prefs::TOOLBARS_SCALING)
        .strip_suffix('%')
        .and_then(|p| p.parse::<f32>().ok());
    pct.map_or(main, |p| p / 100.0)
}

/// The window's px per px of the top band at the last paint's scale: 1 at Toolbars scaling Main.
pub fn responsive_scale(s: &State) -> f32 {
    crate::viewport::compact_scale(s.screen)
}

pub fn band_k(s: &State) -> f32 {
    let main = s.ui_scale.max(0.01);
    toolbar_scale(main) * responsive_scale(s) / main
}

/// Active row count of the top toolbar band after responsive wrapping for the current window width.
pub fn band_rows(s: &State) -> usize {
    crate::toolbar::place_responsive(
        &s.bar.layout,
        s.screen.0 / band_k(s),
        s.bar.editing,
        hide_caption_controls(s) && !s.bar.editing,
    )
    .1
}

/// Height of the top band in the window's px (shown or not): adapts dynamically when narrow windows wrap
/// toolbar panels onto additional rows.
pub fn band_h(s: &State) -> f32 {
    crate::toolbar::responsive_band_h(band_rows(s)) * band_k(s)
}

/// `r` in px `k` times as big.
pub fn scale_rect(r: Rect, k: f32) -> Rect {
    Rect::new(r.x * k, r.y * k, r.w * k, r.h * k)
}

/// The top band's toolbar panels as laid out now, in the band's own px.
/// Linux window managers own the main window controls. Keep the caption panel in the saved cross-platform layout,
/// but omit it from normal Linux toolbar placement; the toolbar editor retains the slot so it can be removed.
pub(super) fn hide_caption_controls(s: &State) -> bool {
    matches!(
        s.viewport.system,
        crate::viewport::WindowSystem::Wayland | crate::viewport::WindowSystem::X11
    )
}

fn placed(s: &State) -> Vec<crate::toolbar::Placed> {
    crate::toolbar::place_responsive(
        &s.bar.layout,
        s.screen.0 / band_k(s),
        s.bar.editing,
        hide_caption_controls(s) && !s.bar.editing,
    )
    .0
}

/// How far toolbar panel `p` is from its home (`toolbar::Panel::home`); `None` when it is not on the toolbar.
pub fn panel_at(s: &State, p: crate::toolbar::Panel) -> Option<crate::toolbar::At> {
    placed(s).into_iter().find(|q| q.panel == p).map(|q| q.at())
}

/// Rect `r` of the top band, given in the home px of the panel whose slot holds its top-left (`toolbar::Panel`,
/// `app::HINT_RECT`, `patterns::PLUS_BOX_AT`...), in the window's px where that panel is drawn now. A panel that is not
/// on the toolbar leaves `r` where it is (scaled).
pub fn band_rect(s: &State, r: Rect) -> Rect {
    let a = crate::toolbar::Panel::at_home(r.x, r.y)
        .and_then(|p| panel_at(s, p))
        .unwrap_or_default();
    scale_rect(a.r(r), band_k(s))
}

/// The parts of rect `r` of the top band, given in its panels' home px (`band_rect`), in the window's px where each of
/// those panels is drawn now: to repaint them (`App::damage_band`). Panels that are not on the toolbar give none.
pub fn band_rects(s: &State, r: Rect) -> Vec<Rect> {
    let k = band_k(s);
    placed(s)
        .into_iter()
        .filter(|p| !p.panel.repeats())
        .filter_map(|p| {
            let (row, x0, x1) = p.panel.home();
            let slot = Rect::new(
                x0,
                crate::toolbar::ROW_H * row as f32,
                x1 - x0,
                crate::toolbar::ROW_H + 1.0,
            );
            let part = slot.intersect(&r);
            (!part.is_empty()).then(|| scale_rect(p.at().r(part), k))
        })
        .collect()
}

/// The toolbar editor's palette in the window's px, while it is open (spec: ui/toolbar-menu.md §8).
pub fn palette_rect(s: &State) -> Option<Rect> {
    let k = band_k(s);
    (s.bar.editing && !s.toolbar.hidden)
        .then(|| scale_rect(toolbar::palette(s, s.screen.0 / k).rect, k))
}
/// Width of the docked browser incl. the splitter (§4): the default, and the least its splitter drags it to.
pub const BROWSER_W: f32 = 209.0;

/// Width of the docked browser incl. the splitter, as dragged (`State::browser_w`), adapting proportionally
/// on narrow windows so the workspace never gets crushed.
pub fn browser_w(s: &State) -> f32 {
    let sw = s.screen.0.max(1.0);
    let max_ratio = if sw < 960.0 { 0.36 } else { 0.50 };
    let min = (BROWSER_W * responsive_scale(s)).min(sw * 0.42);
    s.browser_w.min(sw * max_ratio).max(min).min(sw * 0.50)
}

/// Paints the frame; returns the number of hits registered before the overlays (menus, popups, picker...), which cover
/// docked plugin windows.
pub fn paint(ui: &mut Ui, s: &State, f: &FrameInfo) -> usize {
    let (w, h) = ui.c.size();
    // A maximized Playlist or Piano roll paints all of its rect (`framed`): the workspace under it needs no clear.
    let cover = s
        .docked()
        .filter(|w| matches!(w, Win::Playlist | Win::PianoRoll))
        .map(|w| s.win_rect(w));
    ui.c.set_cover(cover);
    ui.c.clear(ui.t.workspace);
    ui.c.set_cover(None);

    // Workspace (§9): the theme's picture or the watermark, then docked windows on top.
    let left = s.dock_workspace().x;
    let top = work_y(s);
    let work = Rect::new(left, top, (w - left).max(0.0), (h - top).max(0.0));
    let docked = s.docked();
    // spec: ui/flstheme.md §3 (BackMode, BackPicFilename); no watermark over a picture (`wallpaper`).
    if docked.is_none() && !crate::wallpaper::paint(ui, work) {
        let version = format!("Haze v{}", crate::version::staged());
        let vc = ui.t.version_text;
        let vw = ui.c.text_width(crate::views::fnt(16.0), &version);
        ui.c.text(
            crate::views::fnt(16.0),
            work.cx() - vw / 2.0,
            h - 22.0,
            vc,
            &version,
        );
    }

    // One stacking order for all child windows (spec: ui/channel-rack.md §5). A maximized window
    // fills the workspace, so windows below it are covered and not painted.
    // Each part is skipped by a repaint that misses it (`Ui::part`).
    if s.browser_shown() && s.browser_legacy() {
        let r = s.browser_rect();
        ui.part(Seg::Browser, r, |ui| browser::paint(ui, s, r));
    }
    if s.docked().is_none() {
        crate::dock::paint_chrome(ui, s);
    }
    let _ = work;
    for (i, win) in s.internal_windows() {
        ui.win = Some(win);
        let r = s.win_rect(win);
        // A window paints inside its paint area (also what it marks as drawn, e.g. text's generous overhang).
        let a = paint_area(s, win);
        ui.c.push_clip(a);
        // Transparent windows: one that isn't the active one shows what is behind it (spec: ui/animations.md §4.9). A
        // maximized one has nothing behind it to show.
        let inactive = i + 1 != s.z.len()
            && !s.is_max(win)
            && crate::prefs::index(&crate::prefs::TRANSPARENT_WINDOWS) == 1;
        let opacity = s.motion.borrow_mut().window_opacity(win, None, inactive, a);
        let behind = (opacity < 1.0 && ui.c.visible(a)).then(|| ui.c.begin_layer(a, false));
        match win {
            Win::Browser => ui.part(Seg::Browser, r, |ui| browser::paint(ui, s, r)),
            Win::Playlist => ui.part(Seg::Win(win), a, |ui| playlist::paint(ui, s, r, f)),
            Win::Mixer => ui.part(Seg::Win(win), a, |ui| {
                // Timed while the cables swing: a mixer too slow to redraw them hangs them still. Not in tests: they
                // paint while the rest of the suite runs, and on a busy machine the clock would hang the cables (and
                // post their message) at random between two paints a test compares. `cable`'s tests give the costs.
                let swinging =
                    (!cfg!(test) && s.cables.borrow().moving()).then(std::time::Instant::now);
                mixer::paint(ui, s, r, f);
                if let Some(t) = swinging {
                    s.cables.borrow_mut().paint_cost(t.elapsed());
                }
            }),
            Win::PianoRoll => ui.part(Seg::Win(win), a, |ui| piano::paint(ui, s, r, f)),
            Win::ChannelRack => ui.part(Seg::Win(win), a, |ui| rack::paint(ui, s, f)),
            Win::Hosted(row) if s.editor_host.inline(row).is_some() => {
                ui.part(Seg::Win(win), a, |ui| {
                    let editor = s.editor_host.inline(row).unwrap();
                    let title = s
                        .session
                        .plugins
                        .hosted
                        .get(&row)
                        .map_or("Plugin", |h| h.name.as_str());
                    let title = if editor.borrow().sampler().is_some() {
                        crate::project_plugins::display_name(title)
                    } else {
                        title.into()
                    };
                    window_body(ui, r);
                    let body = window_frame(ui, s, win, r, &title, 10.0, true);
                    if !editor.borrow().window().get().mini && body.h > 0.0 {
                        editor.borrow_mut().paint(ui.c, body, ui.t);
                        ui.hit(body, Action::InlinePlugin(row), "");
                        if let Some(tab) = editor.borrow().sampler().map(|sp| sp.logic.view.tab) {
                            sampler_route::paint(ui, s, row, body, tab);
                        }
                    }
                    resize_zones(ui, s, win, r);
                })
            }
            Win::Plugin => ui.part(Seg::Win(win), a, |ui| channel_win::paint(ui, s, f)),
            Win::Perf => ui.part(Seg::Win(win), a, |ui| perf::paint(ui, s, f)),
            Win::Tapper => ui.part(Seg::Win(win), a, |ui| tapper::paint(ui, s, f)),
            Win::Touch => ui.part(Seg::Win(win), a, |ui| touch::paint(ui, s, f)),
            Win::Strum => ui.part(Seg::Win(win), a, |ui| strum::paint(ui, s, f)),
            Win::NoteProps => ui.part(Seg::Win(win), a, |ui| note_props::paint(ui, s, f)),
            Win::Arp => ui.part(Seg::Win(win), a, |ui| arpeggiate::paint(ui, s, f)),
            Win::PianoDlg => ui.part(Seg::Win(win), a, |ui| piano_dlg::paint(ui, s, f)),
            Win::Events => ui.part(Seg::Win(win), a, |ui| events::paint(ui, s, f)),
            Win::Container => ui.part(Seg::Win(win), a, |ui| container::paint(ui, s, f)),
            Win::PluginPalette => ui.part(Seg::Win(win), a, |ui| plugin_palette::paint(ui, s, f)),
            _ => {}
        }
        pointer_border(ui, s, win, r);
        browser::paint_drop_glows(ui, s, win);
        if let Some(l) = behind {
            ui.c.end_layer(l, opacity);
        }
        ui.c.pop_clip();
        ui.win = None;
    }
    crate::dock::paint_preview(ui, s, f.panel_drag);
    if !s.toolbar.hidden {
        // At Toolbars scaling (spec: ui/ui-scaling.md §1): the band works in its own px, `k` of the window's each, so
        // it is `w / k` of them wide; what doesn't fit is left out (`toolbar::room`).
        let scale = toolbar_scale(ui.c.scale) * responsive_scale(s);
        ui.part(Seg::Toolbar, Rect::new(0.0, 0.0, w, band_h(s)), |ui| {
            ui.scaled(scale, |ui, k| toolbar::paint(ui, s, f, w / k))
        });
    }
    // The floating hint bar, over every window (spec: ui/toolbar-menu.md §4).
    if s.toolbar.hint_bar {
        toolbar::paint_hint_bar(ui, s, f);
    }
    let overlays = ui.hit_count();
    // The toolbar editor's palette goes over the windows, which docked plugin windows leave free like any overlay (spec:
    // ui/toolbar-menu.md §8).
    if s.bar.editing && !s.toolbar.hidden {
        let scale = toolbar_scale(ui.c.scale) * responsive_scale(s);
        ui.scaled(scale, |ui, k| toolbar::paint_palette(ui, s, f, w / k));
    }
    if let Some(m) = s.menu_open {
        ui.scaled(popup_scale(ui.c.scale), |ui, k| {
            menus::paint_dropdown(ui, s, m, k)
        });
    }
    // A menu opened from the settings window (Audio page combos) goes over it; a dropdown's submenu over the dropdown;
    // the time signature dialog's value lists over the dialog.
    let over_dialog = crate::timesig::form_open(s);
    // The popups and boxes opened from a detached window are in that window (`paint_detached`).
    let here = !s.overlay_on.is_some_and(|w| s.is_detached(w) && s.shown(w));
    if !s.settings.open && !over_dialog && here {
        playlist::paint_overlays(ui, s);
    }
    rack::paint_fill(ui, s);
    patterns::paint(ui, s);
    if s.settings.open {
        settings::paint(ui, s);
        if !over_dialog && here {
            playlist::paint_overlays(ui, s);
        }
    }
    // A browser drag over a detached window draws its ghost there (`paint_detached`).
    if s.drag_on.is_none_or(|w| !s.is_detached(w)) {
        browser::paint_ghost(ui, s);
    }
    browser::paint_fall(ui, s, None);
    if s.monitor.debug {
        mondebug::paint(ui, s);
    }
    if s.cables.borrow().debug {
        cabledebug::paint(ui, s);
    }
    // The Song info box of a project opened with "Show info on opening" (spec: flp/events/project-info.md).
    crate::project_info_ui::paint_song_info(ui, s);
    // The Remote control settings box (spec: ui/remote-control.md §2).
    if let Some(b) = &s.link_box {
        remote_box::paint(ui, s, b);
    }
    // Message boxes and file dialogs go over everything (spec: ui/dialogs.md).
    if s.cmd_palette.open {
        command_palette::paint(ui, s);
    }
    dialog::paint(ui, s);
    plugin_install::paint_bottom_bar(ui, s);
    plugin_install::paint_modal(ui, s);
    notifications::paint(ui, s);
    if over_dialog && here {
        playlist::paint_overlays(ui, s);
    }
    s.motion.borrow_mut().paint_ghosts(ui.c);
    overlays
}

/// Detached window `w` (Options ▸ Detached, Haze's design: spec ui/mixer.md §6.2), painted whole into its own
/// native window's canvas: the window, then the popups and boxes opened from it (`State::overlay_on`). Returns where
/// the overlays' hits start, as `paint` does.
pub fn paint_detached(ui: &mut Ui, s: &State, f: &FrameInfo, w: Win) -> usize {
    ui.c.clear(ui.t.workspace);
    let r = s.win_rect(w);
    let a = paint_area(s, w);
    ui.win = Some(w);
    ui.c.push_clip(a);
    match w {
        Win::Playlist => playlist::paint(ui, s, r, f),
        Win::Mixer => mixer::paint(ui, s, r, f),
        Win::PianoRoll => piano::paint(ui, s, r, f),
        Win::ChannelRack => rack::paint(ui, s, f),
        _ => {}
    }
    pointer_border(ui, s, w, r.inset(1.0));
    browser::paint_drop_glows(ui, s, w);
    ui.c.pop_clip();
    ui.win = None;
    let overlays = ui.hit_count();
    if s.overlay_on == Some(w) {
        if w == Win::ChannelRack {
            rack::paint_fill(ui, s);
        }
        playlist::paint_overlays(ui, s);
    }
    if s.drag_on == Some(w) {
        browser::paint_ghost(ui, s);
    }
    browser::paint_fall(ui, s, Some(w));
    s.motion.borrow_mut().paint_ghosts(ui.c);
    overlays
}

/// Whether a window has a floating frame instead of filling the workspace.
pub(crate) fn has_pointer_border(s: &State, win: Win) -> bool {
    if s.is_detached(win) {
        return true;
    }
    if let Some(ws) = s.window_state(win) {
        return !ws.maxed && !ws.mini && s.win_rect(win).h >= 2.0 * crate::app::TITLE_H;
    }
    crate::floating::placed(win).is_some()
}

fn pointer_border(ui: &mut Ui, s: &State, win: Win, r: Rect) {
    let floating = has_pointer_border(s, win);
    let hovered = floating && s.pointer_focus == Some(crate::focus::PointerFocus::Window(win));
    let key = crate::motion::key(("window pointer border", win));
    let opacity = ui.hover_fade(key, hovered, r, crate::motion::SLOT_HOVER);
    if floating {
        paint_pointer_border(ui.c, ui.t, r, opacity);
    }
}

/// Fade the outline of a floating surface as the pointer enters or leaves it.
pub(crate) fn floating_pointer_border(ui: &mut Ui, r: Rect, key: u64, hovered: bool) {
    let opacity = ui.hover_fade(key, hovered, r, crate::motion::SLOT_HOVER);
    paint_pointer_border(ui.c, ui.t, r, opacity);
}

/// Shared neutral outline for floating window frames and native plugin frames.
pub(crate) fn paint_pointer_border(c: &mut ui::Canvas, t: &theme::Palette, r: Rect, opacity: f32) {
    if opacity > 0.0 {
        let alpha = (opacity.clamp(0.0, 1.0) * 100.0).round() as u8;
        c.stroke_rrect(r.inset(0.5), 2.0, 1.0, t.text_dim.with_alpha(alpha));
    }
}

#[cfg(test)]
mod pointer_border_tests {
    use super::*;

    #[test]
    fn only_floating_frames_have_pointer_borders() {
        let mut app = crate::app::App::new(None);
        let s = &mut app.state;
        let slot = Win::PianoRoll.slot().unwrap();
        s.wins[slot].maxed = false;
        s.wins[slot].mini = false;
        assert!(has_pointer_border(s, Win::PianoRoll));
        s.wins[slot].maxed = true;
        assert!(!has_pointer_border(s, Win::PianoRoll));
        s.wins[slot].maxed = false;
        s.wins[slot].mini = true;
        assert!(!has_pointer_border(s, Win::PianoRoll));
        s.detached.push((Win::PianoRoll, (600.0, 400.0)));
        assert!(has_pointer_border(s, Win::PianoRoll));
        assert!(has_pointer_border(s, Win::ChannelRack));
        assert!(!has_pointer_border(s, Win::Browser));
    }
}

/// Where window `w` paints: its rect (and the channel rack's graph editor hanging below it). The resize zones past
/// its edges are hits only. A repaint that misses this skips the window; a playlist scroll paints around it.
pub fn paint_area(s: &State, w: Win) -> Rect {
    if w == Win::ChannelRack {
        return rack::paint_area(s);
    }
    crate::floating::placed(w).map_or_else(|| s.win_rect(w), |p| (p.paint)(s))
}

pub use crate::app::{
    close_button, float_frame, frame_rects, framed, resize_zones, title_room, window_body,
    window_buttons, window_frame, window_frame_ex,
};

/// "Small scrollbars in editors" is on (General ▸ Miscellaneous; spec: ui/settings-choices.md "Miscellaneous"): the
/// piano roll's and the playlist's scroll bars are about half as thick, without arrow buttons; the room goes to the
/// time ruler and the grid.
pub fn small_scrollbars() -> bool {
    crate::prefs::check(&crate::prefs::SMALL_SCROLLBARS)
}

/// The Playlist picker's scroll bar hint (its right-drag resizes the previews, spec: ui/scroll-bars.md §3).
pub const PICK_BAR_HINT: &str = "Drag to scroll - right-drag resizes the previews";

/// A scroll bar over `track`: thumb sized `view / total`, positioned by `pos` (content pixels).
/// Registers the bar for dragging (see `App::scrollbar_press`).
pub fn scrollbar(
    ui: &mut Ui,
    track: Rect,
    vertical: bool,
    pos: f32,
    view: f32,
    total: f32,
    target: Scroll,
) {
    let len = if vertical { track.h } else { track.w };
    let total = total.max(view).max(1.0);
    let max = (total - view).max(0.0);
    let (_, thumb) = ui::kit::thumb(len, pos, view, total);
    let hint = match target {
        Scroll::PianoX | Scroll::PlaylistX => {
            "Drag to scroll - right-drag: left/right scrolls, up/down zooms"
        }
        Scroll::PlPick => PICK_BAR_HINT,
        _ => "Drag to scroll",
    };
    let act = Action::Scrollbar(target);
    let hov = ui.hit(track, act.clone(), hint);
    let st = kit::State::new(hov, ui.down(track, &act), false);
    kit::scrollbar(ui.c, ui.t, track, vertical, pos, view, total, st);
    ui.bars.push(Bar {
        target,
        track,
        vertical,
        max,
        view,
        thumb,
    });
}

/// Unified modern scroll-bar stepper arrow used by both the Piano Roll and Playlist.
/// `dir`: 0 left, 1 right, 2 up, 3 down.
pub fn scroll_arrow_button(ui: &mut Ui, b: Rect, dir: u8, target: Scroll) {
    use ui::kit::{self, Dir};
    let (d, step) = match dir {
        0 => (Dir::Left, -1),
        1 => (Dir::Right, 1),
        2 => (Dir::Up, -1),
        _ => (Dir::Down, 1),
    };
    let act = Action::ScrollStep(target, step);
    let hov = ui.hit(b, act.clone(), "Scroll");
    let st = kit::State::new(hov, ui.down(b, &act), false);
    let t = ui.t;
    ui.c.fill_rect(b, t.scrollbar);
    let pill = b.inset(1.5);
    if pill.w > 2.0 && pill.h > 2.0 {
        let rad = 2.5_f32.min(pill.w / 2.0).min(pill.h / 2.0);
        if st.pressed {
            ui.c.fill_rrect(pill, rad, t.overview.shade(0.22));
            ui.c.stroke_rrect(pill.inset(0.5), rad, 1.0, t.h(0xf5b338).with_alpha(150));
        } else if st.hover {
            ui.c.fill_rrect(pill, rad, t.overview.shade(0.14));
            ui.c.stroke_rrect(pill.inset(0.5), rad, 1.0, t.s(0x4b5259));
        }
    }
    let col = kit::scroll_arrow(t, st, kit::high_visibility()).unwrap_or_else(|| {
        if st.pressed {
            t.h(0xffd27a)
        } else if st.hover {
            t.tx(0xffffff)
        } else {
            t.glyph.with_alpha(145)
        }
    });
    kit::chevron(ui.c, b.cx().round(), b.cy().round(), 4.2, d, col);
}

/// Logarithmic 0..=1 vertical-zoom ratio used to scale the FL-style vertical-zoom bar handle.
pub fn vzoom_frac(cur: f32, min: f32, max: f32) -> f32 {
    let min = min.max(1.0);
    let max = max.max(min + 1.0);
    ((cur.clamp(min, max).ln() - min.ln()) / (max.ln() - min.ln())).clamp(0.0, 1.0)
}

/// Unified FL Studio-style vertical-zoom corner handle above the vertical scrollbar
/// in both the Piano Roll (`Action::PianoZoomFit`) and Playlist (`Action::PlaylistZoomFit`).
/// The inner vertical bar grows/shrinks live with `zoom_frac` (`0.0..=1.0`).
pub fn vzoom_corner_button(ui: &mut Ui, b: Rect, act: Action, hint: &'static str, zoom_frac: f32) {
    use ui::kit;
    let hov = ui.hit(b, act.clone(), hint);
    let pressed = ui.down(b, &act);
    let st = kit::State::new(hov, pressed, false);
    let t = ui.t;
    ui.c.fill_rect(b, t.scrollbar);
    let pill = b.inset(1.5);
    if pill.w > 2.0 && pill.h > 2.0 {
        let rad = 2.5_f32.min(pill.w / 2.0).min(pill.h / 2.0);
        if st.pressed {
            ui.c.fill_rrect(pill, rad, t.overview.shade(0.22));
            ui.c.stroke_rrect(pill.inset(0.5), rad, 1.0, t.h(0xf5b338).with_alpha(150));
        } else if st.hover {
            ui.c.fill_rrect(pill, rad, t.overview.shade(0.14));
            ui.c.stroke_rrect(pill.inset(0.5), rad, 1.0, t.s(0x4b5259));
        }
    }
    let (cx, cy) = (b.cx().round(), b.cy().round());
    let col = kit::scroll_arrow(t, st, kit::high_visibility()).unwrap_or_else(|| {
        if st.pressed {
            t.h(0xffd27a)
        } else if st.hover {
            t.tx(0xffffff)
        } else {
            t.glyph.with_alpha(155)
        }
    });
    let min_h = 2.0_f32;
    let max_h = (b.h - 6.0).max(min_h);
    let bar_h = (min_h + (max_h - min_h) * zoom_frac.clamp(0.0, 1.0)).round();
    ui.c.fill_rrect(
        Rect::new(cx - 1.0, cy - (bar_h / 2.0).round(), 2.0, bar_h),
        1.0,
        col,
    );
}

/// Canonical shared "+" button with theme-colored hover highlight and luminous click flash.
pub fn plus_button(ui: &mut Ui, r: Rect, act: Action, hint: &'static str) -> bool {
    let hov = ui.hit(r, act.clone(), hint);
    let pressed = ui.down(r, &act);
    let key = crate::motion::key((
        "plus_btn",
        std::mem::discriminant(&act),
        r.x.round() as i32,
        r.y.round() as i32,
    ));
    let hover_t = ui.hover_fade(key, hov, r, crate::motion::SLOT_HOVER);
    ui::kit::plus_button(
        ui.c,
        ui.t,
        r,
        ui::kit::State::new(hov, pressed, false),
        hover_t,
    );
    hov
}

/// Raised surface: soft vertical gradient (lighter at the top) so panels don't look flat.
pub fn raised(ui: &mut Ui, r: Rect, base: Color, radius: f32) {
    kit::raised_in(ui.c, ui.t, r, base, radius);
}

/// Button face states.
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Off,
    Hover,
    On,
    /// Hovered or held window-toggle buttons light up orange (spec: ui/main-window.md §1a).
    Hot,
}

impl Look {
    /// The kit state for this look.
    pub fn state(self) -> kit::State {
        match self {
            Look::Off => kit::State::NORMAL,
            Look::Hover => kit::State::hover(true),
            Look::On => kit::State::new(false, false, true),
            Look::Hot => kit::State::new(true, true, false),
        }
    }
}

/// FL-style raised button face (spec §1): 1 px border with softened corners, an elliptical radial
/// face (light centre, darker edges) and a darker 1 px inner rim.
pub fn button_face(ui: &mut Ui, r: Rect, look: Look) {
    kit::button(ui.c, ui.t, r, look.state());
}

/// A square toolbar button's face for `look` and the colour of its icon. With the Toolbars menu's Flat buttons on
/// (spec: ui/toolbar-menu.md §3) there is no face: a lit button is a slightly darker flat square with a blue icon
/// (Lemon: its button shade, the icon in the brand colour), the others just their icon.
pub fn tool_face(ui: &mut Ui, r: Rect, look: Look) -> Color {
    let lit = matches!(look, Look::On | Look::Hot);
    if !ui.flat {
        button_face(ui, r, look);
    } else if lit {
        ui.c.fill_rect(Rect::new(r.x, r.y + 1.0, r.w, r.h - 2.0), ui.t.s(0x282c2e));
        return ui.t.a(0x4589c7);
    }
    match look {
        Look::On | Look::Hot => ui.t.on_glyph,
        Look::Hover => ui.t.tx(0xffffff),
        Look::Off => ui.t.glyph,
    }
}

/// A toolbar button (§1). `on` draws the active state.
/// An `Action::Placeholder` button is not available yet: drawn greyed out, never lit (`Ui::off`).
pub fn tool_button(
    ui: &mut Ui,
    r: Rect,
    icon: Icon,
    on: bool,
    action: Action,
    hint: impl Into<std::borrow::Cow<'static, str>>,
) {
    let hint = hint.into();
    if matches!(action, Action::Placeholder(_)) {
        ui.off(
            r,
            match hint {
                std::borrow::Cow::Borrowed(name) => name,
                _ => "This control",
            },
        );
        let st = kit::State::NORMAL.with_disabled(true);
        if !ui.flat {
            kit::button(ui.c, ui.t, r, st);
        }
        let sz = (r.w.min(r.h) - 10.0).clamp(14.0, 20.0);
        let place = Rect::new(
            (r.cx() - sz * 0.5).round(),
            (r.cy() - sz * 0.5).round(),
            sz,
            sz,
        );
        icons::draw(ui.c, icon, place, kit::ink(ui.t, st));
        return;
    }
    let hov = ui.hit(r, action.clone(), hint);
    let down = ui.down(r, &action);
    let look = if on {
        Look::On
    } else if down {
        Look::Hot
    } else {
        Look::Off
    };
    lit_button(ui, r, icon, look, Look::Hover, hov && !on && !down);
}

/// Flat toolbar surface using the same border and face treatment as Settings controls.
pub fn toolbar_face(ui: &mut Ui, r: Rect, look: Look) -> Color {
    let t = ui.t;
    if ui.flat && look == Look::Off {
        return t.glyph;
    }
    let active = matches!(look, Look::On | Look::Hot);
    let fill = if active {
        t.button.mix(t.accent, 0.16)
    } else if look == Look::Hover {
        t.button_hi
    } else {
        t.button
    };
    let border = if active {
        t.toolbar_line.mix(t.accent, 0.45)
    } else {
        t.toolbar_line
    };
    kit::bordered(ui.c, r, kit::METRICS.radius_small, border, fill);
    if active {
        t.accent
    } else if look == Look::Hover {
        t.text
    } else {
        t.glyph
    }
}

/// A toolbar button in `look`; from rest, the look `hover` comes and goes over that as `lit` says.
pub fn lit_button(ui: &mut Ui, r: Rect, icon: Icon, look: Look, hover: Look, lit: bool) {
    let sz = (r.w.min(r.h) - 10.0).clamp(14.0, 20.0);
    let place = Rect::new(
        (r.cx() - sz * 0.5).round(),
        (r.cy() - sz * 0.5).round(),
        sz,
        sz,
    );
    let c = toolbar_face(ui, r, look);
    icons::draw(ui.c, icon, place, c);
    let glow = button_glow(ui, r, lit);
    if matches!(look, Look::Off) {
        button_hover_layer(ui, r, glow, |ui| {
            let c = toolbar_face(ui, r, hover);
            icons::draw(ui.c, icon, place, c);
        });
    }
}

/// An icon-only toolbar control with the same animated hover face as the main toolbar.
pub fn toolbar_icon_button(
    ui: &mut Ui,
    r: Rect,
    on: bool,
    hovered: bool,
    down: bool,
    draw: impl Fn(&mut ui::Canvas, Color),
) {
    if on || down {
        // Selected tools use the neutral hover face while they remain active.
        let state = if down {
            kit::State::new(false, true, false)
        } else {
            kit::State::hover(true)
        };
        kit::button(ui.c, ui.t, r, state);
    }
    let ink = if down {
        ui.t.on_glyph
    } else if on {
        ui.t.pill
    } else {
        ui.t.glyph
    };
    draw(ui.c, ink);
    let glow = button_glow(ui, r, hovered && !on && !down);
    if !on && !down {
        button_hover_layer(ui, r, glow, |ui| {
            kit::button(ui.c, ui.t, r, kit::State::hover(true));
            draw(ui.c, ui.t.tx(0xffffff));
        });
    }
}

/// Composite a toolbar button's hover appearance over its resting appearance.
fn button_hover_layer(ui: &mut Ui, r: Rect, glow: f32, draw: impl FnOnce(&mut Ui)) {
    if glow > 0.0 {
        let l = ui.c.begin_layer(r.outset(1.0), false);
        draw(ui);
        ui.c.end_layer(l, glow);
    }
}

/// How lit a toolbar button in `r` shows: its times and its curve are FL's, measured (spec: ui/animations.md §2.2, §4.6).
pub fn button_glow(ui: &mut Ui, r: Rect, lit: bool) -> f32 {
    let key = crate::motion::key((r.x.to_bits(), r.y.to_bits()));
    ui.hover_linear(key, lit, r, crate::motion::button_hover())
        .powf(1.5)
}

/// A sunken panel (hint bar, monitors): flat fill inside a 1 px dark border.
pub fn sunken(ui: &mut Ui, r: Rect, fill: Color) {
    kit::sunken(ui.c, ui.t, r, fill);
}

/// A ring knob (toolbar style): arc from the minimum; bipolar knobs pass `center = true`.
pub fn knob(ui: &mut Ui, cx: f32, cy: f32, r: f32, value: f32, center: bool) {
    hover_look(
        ui,
        Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r),
        |c, t, st| kit::knob(c, t, cx, cy, r, value, center, kit::KnobLook::Ring, st),
    );
}

/// A control in `area` drawn as `draw` says, its hover look coming and going over its look at rest (spec:
/// ui/animations.md §4.6).
pub fn hover_look(
    ui: &mut Ui,
    area: Rect,
    draw: impl Fn(&mut ui::Canvas, &theme::Palette, kit::State),
) {
    let hov = ui.hovering(area);
    let k = ui.k;
    let up = Rect::new(area.x * k, area.y * k, area.w * k, area.h * k);
    let lit = ui.motion.borrow_mut().hover_knob(
        crate::motion::key((area.x.to_bits(), area.y.to_bits())),
        hov,
        up,
    );
    if lit >= 1.0 {
        return draw(ui.c, ui.t, kit::State::hover(true));
    }
    draw(ui.c, ui.t, kit::State::hover(false));
    if lit > 0.0 {
        let l = ui.c.begin_layer(area.outset(2.0), false);
        draw(ui.c, ui.t, kit::State::hover(true));
        ui.c.end_layer(l, lit);
    }
}

/// A dark glossy ball knob (mixer, rack, slots) with a pointer.
pub fn ball_knob(ui: &mut Ui, cx: f32, cy: f32, r: f32, value: f32) {
    hover_look(
        ui,
        Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r),
        |c, t, st| kit::knob(c, t, cx, cy, r, value, false, kit::KnobLook::Ball, st),
    );
}

/// A round LED (spec §7: grey ring, green ball with a bright core when lit).
pub fn led(ui: &mut Ui, cx: f32, cy: f32, on: bool) {
    let hov = ui.hovering(Rect::new(cx - 6.0, cy - 6.0, 12.0, 12.0));
    kit::led(ui.c, ui.t, cx, cy, 6.0, kit::State::hover(hov).with_on(on));
}

/// The label of a question's check that turns its Manage messages entry off when Ok is pressed.
const REMEMBER: &str = "Remember my choice";

/// How wide `remember_check` draws.
pub fn remember_width(ui: &mut Ui) -> f32 {
    20.0 + ui.c.text_width(ui::Font::new(13), REMEMBER)
}

/// A question's "Remember my choice" check at the bottom left of its box, left edge `x`, centred on `cy`: a small box,
/// ticked when `on`, and its label; a click on either is `action`. Spec: ui/settings-choices.md "Hints and warnings:
/// Manage messages and Project data size warning (2026-10-16)".
pub fn remember_check(ui: &mut Ui, x: f32, cy: f32, on: bool, action: Action) {
    let t = ui.t;
    let f = ui::Font::new(13);
    let w = remember_width(ui);
    let hov = ui.hit(
        Rect::new(x, cy - 10.0, w, 20.0),
        action,
        "Ok with this ticked turns this message off (Manage messages)",
    );
    let b = Rect::new(x, (cy - 6.5).round(), 13.0, 13.0);
    ui.c.fill_rrect(b, 2.0, t.s(0x141516));
    ui.c.stroke_rrect(b, 2.0, 1.0, if hov { t.glyph_dim } else { t.text_dim });
    if on {
        kit::tick(ui.c, b, t.glyph);
    }
    let lh = ui.c.line_height(f);
    ui.c.text(
        f,
        x + 20.0,
        (cy - lh / 2.0).round(),
        if hov { t.glyph } else { t.text },
        REMEMBER,
    );
}

/// Paints any floating menu, combo dropdown, or popover with Haze's standard smooth menu open/close
/// animation (`Motion::menu_begin` / `Motion::menu_end`, matching the menu bar dropdowns).
pub fn animated_menu<R>(
    ui: &mut Ui,
    s: &State,
    key: u64,
    r: Rect,
    anchor: (f32, f32),
    k: f32,
    paint: impl FnOnce(&mut Ui) -> R,
) -> R {
    let draw =
        s.motion
            .borrow_mut()
            .menu_begin(ui.c, crate::motion::Slot::Floating, key, r, anchor, k);
    let out = paint(ui);
    crate::motion::Motion::menu_end(ui.c, draw);
    out
}

/// Channel / clip colors from the model.
pub fn rgb(c: model::Rgb) -> Color {
    Color {
        r: c.r,
        g: c.g,
        b: c.b,
        a: 255,
    }
}
