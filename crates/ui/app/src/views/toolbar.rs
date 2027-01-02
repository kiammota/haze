// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The toolbar rows, their panels wherever the layout puts them (`crate::toolbar`), and the editor's palette.
// spec: ui/main-window.md §1–3, ui/toolbar-menu.md §8

use std::ops::Range;

use ui::{Font, Rect};

use super::{menus, sunken, tool_button, FrameInfo};
use crate::app::{Action, Live, State, Ui, Win};
use crate::icons::{self, Icon};
pub use crate::toolbar::Opts;
use crate::toolbar::{place, At, BarHit, Moving, Panel, Placed, Target, Tile, PANELS, ROW_H};

/// The ▶ arrow's width at the band's right end.
pub const MORE_W: f32 = 18.0;
/// The arrow's hint, short enough for the hint panel. A click on it does nothing (spec: ui/ui-scaling.md, Haze).
pub const MORE_HINT: &str = "Widen the window or lower Toolbars scaling";

/// Where the panels of a band `width` px wide must end to show, when all of them need `full` (`toolbar::natural_width`;
/// 1440 for the classic layout, whose last utility button ends at x 1437): anywhere when all of them fit, else before
/// the arrow. A narrower band leaves out the panels that don't fit, from the right of each row, and draws the ▶ arrow
/// at its right end. Spec: ui/ui-scaling.md §1 "Toolbars scaling".
pub fn room(width: f32, full: f32) -> f32 {
    if width >= full {
        f32::INFINITY
    } else {
        width - MORE_W
    }
}

/// `room` for the band of `s`, `width` px wide.
pub fn fit(s: &State, width: f32) -> f32 {
    room(
        width,
        crate::toolbar::natural_width_filtered(
            &s.bar.layout,
            s.bar.editing,
            super::hide_caption_controls(s) && !s.bar.editing,
        ),
    )
}

/// The Toolbars menu entries that work (§8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// The toolbar editor on / off.
    Edit,
    Separators,
    Flat,
    HintBar,
    Hide,
    /// Show detected MIDI chords near the status bar.
    Chords,
}

/// The toolbar's rows, the bottom edge excepted, in a band `width` px wide: one band, repainted whole while the
/// separators are off (their contents are moved by a pixel after painting, `paint`).
pub fn band(s: &State, width: f32) -> Rect {
    let (_, rows) = crate::toolbar::place_responsive(
        &s.bar.layout,
        width,
        s.bar.editing,
        super::hide_caption_controls(s) && !s.bar.editing,
    );
    Rect::new(0.0, 0.0, width, crate::toolbar::responsive_height(rows))
}

/// The floating hint bar: 400 x 82 at the window's left edge, its bottom 2 px above the window's (§4).
pub fn hint_bar_rect(s: &State) -> Rect {
    Rect::new(0.0, s.screen.1 - 84.0, 400.0, 82.0)
}

/// The chord to name beside the hint: the keys held now, while Show detected MIDI chords near the status bar is on.
fn chord_shown(s: &State) -> Option<&str> {
    s.toolbar
        .chords
        .then_some(s.chord_held.as_deref())
        .flatten()
}

/// The floating hint bar (§4): a near-black panel with the hint at its top left and a round grip at its right, over
/// every window. Clicks on it go nowhere. A hint too long for a line wraps, as many lines as the panel holds (long
/// hints were not measured on FL; the panel is tall enough for several lines: Haze's choice).
pub fn paint_hint_bar(ui: &mut Ui, s: &State, f: &FrameInfo) {
    let t = ui.t;
    let r = hint_bar_rect(s);
    ui.hit(r, Action::Swallow, "");
    let (edge, mid) = (t.s(0x141618), t.s(0x111213));
    let half = (r.h / 2.0).round();
    ui.c.fill_rect_gradient(Rect::new(r.x, r.y, r.w, half), edge, mid, 0.0);
    ui.c.fill_rect_gradient(Rect::new(r.x, r.y + half, r.w, r.h - half), mid, edge, 0.0);
    let hint: &str = if !f.hint.is_empty() {
        &f.hint
    } else {
        s.message.as_deref().unwrap_or("")
    };
    let font = Font::new(14);
    let chord = chord_shown(s);
    let cw = chord.map_or(0.0, |c| ui.c.text_width(font, c) + 12.0);
    if let Some(c) = chord {
        ui.c.text_right(font, r.right() - 40.0, r.y + 5.0, t.accent, c);
    }
    let (w, lh) = (r.w - 50.0 - cw, ui.c.line_height(font));
    let chars: Vec<char> = hint.chars().collect();
    let mut y = r.y + 5.0;
    for (start, n) in super::settings::wrap(ui, font, hint, w) {
        if y + lh > r.bottom() - 4.0 {
            break;
        }
        let line: String = chars[start..start + n].iter().collect();
        ui.c.text_clip(font, r.x + 7.0, y, w, t.text, line.trim_end());
        y += lh;
    }
    let (cx, cy) = (r.right() - 22.0, r.cy());
    ui.c.fill_circle(cx, cy, 11.0, t.s(0x24272a));
    for (dx, dy) in [(-3.0, -3.0), (3.0, -3.0), (-3.0, 3.0), (3.0, 3.0)] {
        ui.c.fill_circle(cx + dx, cy + dy, 1.3, t.s(0x5c6164));
    }
}

fn btn(x: f32, y: f32) -> Rect {
    Rect::new(x, y, 30.0, 33.0)
}

/// What a panel paints with: where it is, where the row's room ends (`room`, band px) and whether it is a palette
/// tile's picture (`preview`: nothing it paints may change the state, such as the tempo digits' places).
struct Ctx<'a> {
    s: &'a State,
    f: &'a FrameInfo,
    a: At,
    fit: f32,
    preview: bool,
}

/// The band in its own px, `width` of them wide (`views::paint` scales it by Toolbars scaling). In each row the panels
/// that would end past `room` are left out, from the first one that does not fit.
pub fn paint(ui: &mut Ui, s: &State, f: &FrameInfo, width: f32) {
    let t = ui.t;
    let l = &s.bar.layout;
    let editing = s.bar.editing;
    let hide_caption = super::hide_caption_controls(s) && !editing;
    let pin_caption =
        !editing && !hide_caption && l.rows.first().is_some_and(|r| r.contains(&Panel::Caption));
    let cap_w = if pin_caption {
        Panel::Caption.width()
    } else {
        0.0
    };
    let (placed, rows) = crate::toolbar::place_responsive(l, width, editing, hide_caption);
    let h = crate::toolbar::responsive_height(rows);
    // Separator lines: off from the Toolbars menu (spec: ui/toolbar-menu.md §2).
    let seps = s.toolbar.separators;
    // Bands.
    for r in 0..rows {
        let (top, bottom) = crate::toolbar::responsive_row_span(r, rows);
        ui.c.fill_rect(Rect::new(0.0, top, width, bottom - top), t.toolbar);
        if r > 0 {
            let line = if seps {
                t.toolbar_line
            } else {
                t.toolbar.shade(-0.015)
            };
            ui.c.fill_rect(Rect::new(0.0, ROW_H * r as f32, width, 1.0), line);
        }
    }
    ui.c.fill_rect(Rect::new(0.0, h, width, 2.0), t.toolbar_line);
    // Empty toolbar areas drag the window (registered first, so controls win).
    ui.hit(Rect::new(0.0, 0.0, width, h), Action::DragWindow, "");

    let mut any_overflow = false;
    for row in 0..rows {
        let row_limit = if row == 0 && pin_caption {
            (width - cap_w).max(0.0)
        } else {
            width
        };
        for p in placed.iter().filter(|p| p.row == row) {
            let a = p.at();
            let is_pinned_caption = row == 0 && pin_caption && p.panel == Panel::Caption;
            let row_fit = if is_pinned_caption {
                f32::INFINITY
            } else {
                row_limit
            };
            // Group separators (2 px gaps measured in row 1 and row 2), each at the left edge of the panel it comes
            // with, shown with that panel; none at a row's start.
            if seps && p.panel.separator() && p.idx > 0 && !is_pinned_caption {
                separator(ui, p.x, p.row, false);
            }
            let mark = ui.mark();
            let all = panel(
                ui,
                &Ctx {
                    s,
                    f,
                    a,
                    fit: row_fit,
                    preview: false,
                },
                p.panel,
            );
            if editing {
                ui.forget(mark);
                item_frame(ui, l, p);
            }
            if !all && !is_pinned_caption {
                any_overflow = true;
            }
        }
    }
    // Without separators row 1's contents move 1 px down and row 2's 1 px up, over the row line (§2). The pixels are
    // moved after painting; the band is always repainted whole then (`App::take_damage`).
    if !seps && rows == 2 {
        let d = ui.c.scale.round().max(1.0) as i32;
        ui.c.shift(Rect::new(0.0, 0.0, width, 42.0), 0, d, &[]);
        ui.c.shift(Rect::new(0.0, 41.0, width, 40.0), 0, -d, &[]);
    }
    if editing {
        grips(ui, s);
    }

    // Only show the ▶ overflow indicator if even a single wrapped panel exceeds the entire window width.
    let mid = (h / 2.0).floor();
    if any_overflow {
        let r = Rect::new((width - cap_w - MORE_W).max(0.0), 0.0, MORE_W, h);
        ui.hit(r, Action::Swallow, MORE_HINT);
        ui::kit::triangle(ui.c, r.cx(), mid, 5.0, ui::kit::Dir::Right, t.glyph);
    }
}

mod panels;
mod widgets;
mod controls;
mod palette;

use panels::*;
use widgets::*;
use controls::*;
pub use palette::{palette, paint_palette, PaletteLayout};
use palette::{grips, item_frame};
/// Minutes, seconds and centiseconds of a position in seconds.
pub fn msc_ticks(secs: f64) -> (u32, u32, u32) {
    let cs = (secs.max(0.0) * 100.0) as u32;
    (cs / 6000, cs / 100 % 60, cs % 100)
}

/// Bar:step:tick (1-based bar and step, 16 steps per bar, `ppq / 4` ticks per step).
#[cfg(test)]
pub fn bst(seconds: f64, tempo: f64, ppq: u32) -> (u32, u32, u32) {
    bst_ticks(seconds * tempo / 60.0 * f64::from(ppq))
}

/// Bar:step:tick of a position given in ticks of a 96-per-quarter clock (the display's own resolution).
pub fn bst_ticks(ticks: f64) -> (u32, u32, u32) {
    let ticks = ticks.max(0.0) as u32;
    let per_step = 96 / 4;
    let steps = ticks / per_step;
    (steps / 16 + 1, steps % 16 + 1, ticks % per_step)
}

#[cfg(test)]
mod tests {
    use super::bst;

    #[test]
    fn bar_step_tick() {
        assert_eq!(bst(0.0, 120.0, 96), (1, 1, 0));
        // 120 BPM: one bar (4 beats) = 2 s.
        assert_eq!(bst(2.0, 120.0, 96), (2, 1, 0));
        assert_eq!(bst(0.125, 120.0, 96), (1, 2, 0));
    }

    use super::{room, MORE_HINT, MORE_W};
    use crate::app::{Action, App, Win};
    use crate::prefs::{choice, set_choice, TOOLBARS_SCALING};
    use ui::{Canvas, Rect};

    /// The classic layout's width.
    const FULL_W: f32 = 1463.0;

    fn hit(app: &App, a: &Action) -> Rect {
        app.hits
            .iter()
            .rev()
            .find(|h| &h.action == a)
            .map(|h| h.rect)
            .unwrap_or_else(|| panic!("no hit for {a:?}"))
    }

    fn has(app: &App, a: &Action) -> bool {
        app.hits.iter().any(|h| &h.action == a)
    }

    fn click(app: &mut App, c: &mut Canvas, x: f32, y: f32) {
        app.mouse_move(x, y);
        app.mouse_down();
        app.mouse_up();
        app.paint(c, None);
    }

    fn twice(r: Rect) -> Rect {
        Rect::new(r.x * 2.0, r.y * 2.0, r.w * 2.0, r.h * 2.0)
    }

    /// Scaled controls wrap onto additional rows, and the workspace follows the band.
    #[test]
    fn toolbars_scaling_scales_the_top_band() {
        let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        let mut app = App::new(None);
        app.state.show_browser = true;
        app.paint(&mut c, None);
        assert_eq!(choice(&TOOLBARS_SCALING), "Main");
        assert_eq!(
            (crate::views::band_h(&app.state), app.state.work_rect().y),
            (83.0, 83.0)
        );
        let (clock, tab) = (hit(&app, &Action::Clock), hit(&app, &Action::BrowserTab(1)));
        assert_eq!(
            app.state.win_rect(Win::Playlist).y,
            83.0,
            "docked under the band"
        );

        app.open_settings(crate::views::settings::APPEARANCE);
        app.paint(&mut c, None);
        let combo = app
            .hits
            .iter()
            .rev()
            .find(|h| matches!(&h.action, Action::Settings(crate::views::settings::SAct::Combo(l, ..)) if *l == TOOLBARS_SCALING.label))
            .map(|h| h.rect)
            .expect("the combo works");
        click(&mut app, &mut c, combo.cx(), combo.cy());
        let labels: Vec<String> = app
            .state
            .playlist
            .popup
            .as_ref()
            .expect("its menu")
            .items
            .iter()
            .map(|it| it.label.to_string())
            .collect();
        assert_eq!(labels, TOOLBARS_SCALING.choices);
        let item = hit(&app, &Action::PlPopup(5));
        click(&mut app, &mut c, item.cx(), item.cy());
        assert_eq!(
            (choice(&TOOLBARS_SCALING), app.state.message.as_deref()),
            ("200%", Some("Toolbars scaling: 200%"))
        );
        app.state.settings.open = false;
        app.paint(&mut c, None);

        let band = crate::views::band_h(&app.state);
        assert_eq!(
            (
                crate::views::band_rows(&app.state),
                band,
                app.state.work_rect().y
            ),
            (4, 330.0, 330.0)
        );
        let scaled_clock = hit(&app, &Action::Clock);
        assert_eq!(
            (scaled_clock.w, scaled_clock.h),
            (twice(clock).w, twice(clock).h)
        );
        let drag = app
            .hits
            .iter()
            .find(|h| h.action == Action::DragWindow)
            .map(|h| h.rect);
        assert_eq!(drag, Some(Rect::new(0.0, 0.0, 1920.0, band - 4.0)));
        assert_eq!(
            hit(&app, &Action::BrowserTab(1)),
            Rect {
                y: tab.y + band - 83.0,
                ..tab
            }
        );
        assert_eq!(
            app.state.win_rect(Win::Playlist).y,
            band,
            "docked under the band"
        );
        // A floating window keeps its distance to the band when the band shrinks back.
        app.state.wins[0].maxed = false;
        app.state.wins[0].rect = Rect::new(400.0, band + 200.0, 900.0, 500.0);
        app.state.raise(Win::Playlist);
        app.paint(&mut c, None);
        assert_eq!(
            app.pref_choose(&TOOLBARS_SCALING, 0).as_deref(),
            Some("Toolbars scaling: Main")
        );
        app.paint(&mut c, None);
        assert_eq!(
            (
                crate::views::band_h(&app.state),
                app.state.win_rect(Win::Playlist).y
            ),
            (83.0, 283.0)
        );
        assert_eq!(hit(&app, &Action::Clock), clock);
    }

    /// At 200 % the band's controls answer where they are drawn: the metronome, the menu bar (whose FILE menu keeps
    /// Pop-ups scaling, rows 19 px at Main on a 100 % window) and the tempo's digits; repaints cover the scaled panels.
    #[test]
    fn band_controls_are_hit_where_drawn() {
        let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        let mut app = App::new(None);
        set_choice(&TOOLBARS_SCALING, 5);
        app.paint(&mut c, None);
        // The tempo, grid and metronome follow the Transport panel at every scale.
        let tempo = hit(&app, &Action::Tempo);
        let grid = hit(&app, &Action::PlaylistTempoGrid);
        let m = hit(&app, &Action::Metronome);
        assert_eq!(
            tempo,
            crate::views::band_rect(&app.state, Rect::span(517.0, 570.0, 6.0, 34.0)),
            "the tempo field keeps its original width"
        );
        assert!(tempo.right() < m.x && m.right() < grid.x);
        let transport = crate::views::panel_at(&app.state, crate::toolbar::Panel::Transport)
            .expect("transport panel");
        assert_eq!(
            m,
            crate::views::scale_rect(
                transport.r(Rect::new(575.0, 4.0, 30.0, 33.0)),
                crate::views::band_k(&app.state),
            ),
            "the hit follows the Transport panel's current placement and toolbar scale"
        );
        let was = crate::metronome::on();
        click(&mut app, &mut c, m.right() - 4.0, m.bottom() - 4.0);
        assert_eq!(crate::metronome::on(), !was);
        click(&mut app, &mut c, grid.cx(), grid.cy());
        app.paint(&mut c, None);
        assert!(!app.state.playlist.tempo_grid);
        assert!(!crate::metronome::on());
        assert!(!has(&app, &Action::Metronome));
        assert!(!has(&app, &Action::Tempo));
        let bpm = app.state.tempo();
        click(&mut app, &mut c, tempo.cx(), tempo.cy());
        app.act(Action::Tempo);
        assert!(app.drag.is_none());
        assert_eq!(app.state.tempo(), bpm);
        app.toggle_metronome();
        assert!(!crate::metronome::on());
        let disabled_grid = hit(&app, &Action::PlaylistTempoGrid);
        click(&mut app, &mut c, disabled_grid.cx(), disabled_grid.cy());
        assert!(app.state.playlist.tempo_grid);
        assert_eq!(crate::metronome::on(), !was);
        app.paint(&mut c, None);
        assert!(has(&app, &Action::Metronome));
        assert!(has(&app, &Action::Tempo));
        app.toggle_metronome();
        // FILE opens its menu under its title, at Pop-ups scaling.
        let file = hit(&app, &Action::Menu(0));
        assert!(file.y >= 90.0 && file.h > 50.0, "{file:?}");
        click(&mut app, &mut c, file.cx(), file.cy());
        assert_eq!(app.state.menu_open, Some(0));
        let save = hit(
            &app,
            &crate::views::menus::pick(0, crate::views::menus::FILE_SAVE),
        );
        app.state.menu_open = None;
        // The menu follows its title when the toolbar wraps, while its own scale stays unchanged.
        set_choice(&TOOLBARS_SCALING, 0);
        app.paint(&mut c, None);
        let main = hit(&app, &Action::Menu(0));
        click(&mut app, &mut c, main.cx(), main.cy());
        let save0 = hit(
            &app,
            &crate::views::menus::pick(0, crate::views::menus::FILE_SAVE),
        );
        assert_eq!((save.h, save0.h, save.w), (19.0, 19.0, save0.w));
        assert!(save.y >= file.bottom() && save0.y >= main.bottom() && save.y > save0.y);
        app.state.menu_open = None;
        set_choice(&TOOLBARS_SCALING, 5);
        app.paint(&mut c, None);
        // The tempo: the first decimal steps by 0.1.
        let tempo = hit(&app, &Action::Tempo);
        let digits = app.state.tempo_digits.get();
        assert!(digits[0].is_finite() && tempo.contains(2.0 * digits[0] + 2.0, tempo.cy()));
        app.mouse_move(2.0 * digits[0] + 2.0, tempo.cy());
        app.mouse_down();
        assert!(matches!(app.drag, Some(crate::app::Drag::Tempo { step, .. }) if step == 0.1));
        app.mouse_up();
        // A change in the hint panel repaints the panel where it is drawn.
        app.paint(&mut c, None);
        let _ = app.take_damage();
        app.damage_band(crate::app::HINT_RECT);
        let panel = crate::views::band_rect(&app.state, crate::app::HINT_RECT);
        let damage = app.take_damage().flatten().expect("rects");
        assert!(
            damage.iter().any(|r| r.contains(panel.x, panel.y)
                && r.contains(panel.right() - 1.0, panel.bottom() - 1.0)),
            "{damage:?}"
        );
        set_choice(&TOOLBARS_SCALING, 0);
    }

    /// Panels wrap on narrow bands. The overflow indicator appears when a panel itself cannot fit.
    #[test]
    fn panels_that_do_not_fit_leave_an_arrow() {
        assert_eq!(
            (room(FULL_W, FULL_W), room(FULL_W - 1.0, FULL_W)),
            (f32::INFINITY, FULL_W - 1.0 - MORE_W)
        );
        let more = |app: &App| {
            app.hits
                .iter()
                .rev()
                .find(|h| h.hint == MORE_HINT)
                .map(|h| (h.rect, h.action.clone()))
        };
        // The arrow sits immediately to the left of pinned native caption controls on platforms
        // where Haze draws them. Compute its expected rectangle in logical band coordinates,
        // then apply the same scale used by the real toolbar.
        let expected_more = |app: &App| {
            let k = super::super::band_k(&app.state);
            let has_caption = !super::super::hide_caption_controls(&app.state)
                && !app.state.bar.editing
                && app
                    .state
                    .bar
                    .layout
                    .rows
                    .first()
                    .is_some_and(|row| row.contains(&crate::toolbar::Panel::Caption));
            let caption_w = if has_caption {
                crate::toolbar::Panel::Caption.width()
            } else {
                0.0
            };
            super::super::scale_rect(
                Rect::new(
                    (app.state.screen.0 / k - caption_w - MORE_W).max(0.0),
                    0.0,
                    MORE_W,
                    crate::toolbar::responsive_height(crate::views::band_rows(&app.state)),
                ),
                k,
            )
        };
        let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        let mut app = App::new(None);
        app.paint(&mut c, None);
        assert_eq!(more(&app), None);
        assert!(
            has(&app, &Action::Monitor)
                && has(&app, &Action::CpuPanel)
                && has(&app, &Action::PatternPrev)
        );
        assert!(super::super::panel_at(&app.state, crate::toolbar::Panel::Version).is_some());
        // No news panel: Haze has no online service.
        assert!(
            !app.hits
                .iter()
                .any(|h| h.action == Action::Placeholder("News"))
        );

        // At 200 %, panels wrap and remain accessible.
        set_choice(&TOOLBARS_SCALING, 5);
        app.invalidate();
        app.paint(&mut c, None);
        assert_eq!(more(&app), None);
        assert!(has(&app, &Action::Clock) && has(&app, &Action::GlobalSnap));
        assert!(
            has(&app, &Action::Monitor)
                && has(&app, &Action::CpuPanel)
                && has(&app, &Action::PatternPrev)
        );
        assert!(super::super::panel_at(&app.state, crate::toolbar::Panel::Version).is_some());

        // Editing retains the original panel positions, so a narrow band can overflow.
        app.state.bar.editing = true;
        app.state.toolbar.hidden = false;
        let mut narrow = Canvas::new(1002, 800, 1.0).expect("create test canvas");
        app.invalidate();
        app.paint(&mut narrow, None);
        let (r, action) = more(&app).expect("the arrow");
        assert_eq!((r, action), (expected_more(&app), Action::Swallow));
        app.mouse_move(r.cx(), r.cy());
        assert_eq!(app.hint, MORE_HINT);
        let before = (
            app.state.message.clone(),
            app.state.menu_open,
            app.state.settings.open,
        );
        app.mouse_down();
        app.mouse_up();
        assert_eq!(
            (
                app.state.message.clone(),
                app.state.menu_open,
                app.state.settings.open
            ),
            before,
            "a click does nothing"
        );

        // Main on a narrower window wraps the panels as well.
        app.state.bar.editing = false;
        set_choice(&TOOLBARS_SCALING, 0);
        app.invalidate();
        app.paint(&mut narrow, None);
        assert_eq!(more(&app), None);
        assert!(has(&app, &Action::CpuPanel) && has(&app, &Action::PatternPrev));
        assert!(super::super::panel_at(&app.state, crate::toolbar::Panel::Version).is_some());
    }
}
