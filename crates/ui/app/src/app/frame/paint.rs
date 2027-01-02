// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Remember the editor hit regions of the surface that was just painted.
    pub(in crate::app) fn update_editor_regions(&mut self) {
        let find = |a: Action| self.hits.iter().find(|h| h.action == a).map(|h| h.rect);
        self.piano_grid = find(Action::PianoGrid);
        self.piano_panel = find(Action::PianoVelocity);
        self.pl_grid = find(Action::PlaylistArea);
        self.pl_covers = if self.state.surface.is_some() {
            Vec::new()
        } else {
            self.playlist_covers()
        };
        self.piano_win = match (self.piano_grid, self.piano_panel) {
            (Some(g), Some(p)) => Some(Rect::new(
                g.x - 73.0,
                g.y - 41.0,
                g.w + 96.0,
                p.bottom() - g.y + 41.0,
            )),
            _ => None,
        };
    }

    /// Paint the whole frame (`damage` None) or just the damaged rect.
    pub fn paint(&mut self, canvas: &mut Canvas, damage: Option<Rect>) {
        self.paint_region(canvas, damage.as_ref().map(std::slice::from_ref));
    }

    /// Paints detached window `w` whole into `canvas` (its native window's), with the popups and boxes opened from it.
    pub fn paint_detached(&mut self, w: Win, canvas: &mut Canvas) {
        self.state.note_closed_menus();
        let dragging = self.drag.is_some();
        self.state
            .motion
            .get_mut()
            .before_paint(canvas, Some(w), dragging);
        if w != Win::ChannelRack
            && let Some(d) = self.state.detached.iter_mut().find(|d| d.0 == w)
        {
            d.1 = canvas.size();
        }
        let info = self.frame_info();
        self.state.motion.get_mut().begin_frame(Some(w));
        // Its opacity fades between paints, and goes on asking for them.
        let _ = self.detached_opacity(w);
        self.on_surface(w, |app| {
            canvas.begin_frame(None);
            app.hits.clear();
            app.bars.clear();
            app.live.clear();
            app.keep = Keep {
                full: true,
                ..Keep::default()
            };
            let mut ui = Ui {
                c: canvas,
                t: &app.theme.colors,
                hits: &mut app.hits,
                bars: &mut app.bars,
                hover: &app.hover,
                pressed: &app.pressed,
                mouse: app.mouse,
                menu_at: app.state.playlist.popup.as_ref().map(|p| (p.x, p.y)),
                win: None,
                keep: &mut app.keep,
                live: &mut app.live,
                flat: app.state.toolbar.flat,
                motion: &app.state.motion,
                k: 1.0,
            };
            let overlays = views::paint_detached(&mut ui, &app.state, &info, w);
            app.update_editor_regions();
            app.keep.next.clear();
            app.overlays = app.hits[overlays.min(app.hits.len())..]
                .iter()
                .map(|h| h.rect)
                .collect();
        });
        if let Some(d) = self.screens.iter_mut().find(|d| d.0 == w) {
            d.1.dirty = false;
        }
    }

    pub fn paint_region(&mut self, canvas: &mut Canvas, damage: Option<&[Rect]>) {
        self.state.note_closed_menus();
        let dragging = self.drag.is_some();
        self.state
            .motion
            .get_mut()
            .before_paint(canvas, None, dragging);
        // The CPU panel's View FPS counts painted frames.
        self.state.cpu.frame();
        // A playlist scroll's moves (`take_damage`) go first; the damage they left is painted with the rest.
        debug_assert!(
            damage.is_none() || self.scrolled.is_none(),
            "take_damage resolves a scroll before a partial paint"
        );
        self.moved.clear();
        if damage.is_some() && self.px_scale == canvas.scale {
            for m in std::mem::take(&mut self.shifts) {
                canvas.shift(m.area, m.dx, m.dy, &m.keep);
                self.moved.push(m);
            }
        }
        self.shifts.clear();
        if damage.is_none() {
            self.scrolled = None;
        }
        self.px_scale = canvas.scale;
        match damage {
            Some(rects) => canvas.begin_region(rects),
            None => canvas.begin_frame(None),
        }
        self.state.screen = canvas.size();
        self.state.viewport.logical_size = self.state.screen;
        self.state.viewport.canvas_size_px = (canvas.pixmap.width(), canvas.pixmap.height());
        self.state.viewport.ui_scale = canvas.scale;
        self.state.ui_scale = canvas.scale;
        self.state.motion.get_mut().begin_frame(None);
        // The main window or the workspace shrank: the windows keep their part in it (`win_clamp::keep_all`). Moved
        // during a partial paint, the next frame is painted whole.
        if crate::win_clamp::keep_all(&mut self.state) && damage.is_some() {
            self.invalidate();
        }
        // Plugin editors in this process colour their waveforms as the views do (spec: ui/settings-choices.md
        // "Display: Colorful waveforms (2026-10-16)").
        self.theme.colors.style.borderless =
            crate::prefs::index(&crate::prefs::INTERFACE_BORDERS) == 0;
        crate::waves::publish(&self.theme.colors);
        // The widget kit's scroll bars follow High visibility (spec: ui/settings-choices.md "Display: PPI ruler, Force
        // refreshes, Thick lines, High visibility").
        crate::high_visibility::publish();
        // Last paint's hits stay available to the parts this one skips (see `Ui::part`).
        std::mem::swap(&mut self.hits, &mut self.keep.prev);
        std::mem::swap(&mut self.bars, &mut self.keep.prev_bars);
        std::mem::swap(&mut self.live, &mut self.keep.prev_live);
        self.hits.clear();
        self.bars.clear();
        self.live.clear();
        self.keep.full = damage.is_none();
        let info = self.frame_info();
        let mut ui = Ui {
            c: canvas,
            t: &self.theme.colors,
            hits: &mut self.hits,
            bars: &mut self.bars,
            hover: &self.hover,
            pressed: &self.pressed,
            mouse: self.mouse,
            menu_at: self.state.playlist.popup.as_ref().map(|p| (p.x, p.y)),
            win: None,
            keep: &mut self.keep,
            live: &mut self.live,
            flat: self.state.toolbar.flat,
            motion: &self.state.motion,
            k: 1.0,
        };
        let overlays = views::paint(&mut ui, &self.state, &info);
        if self.state.cables.get_mut().take_slowed() {
            self.state.message = Some("Mixer cables hang still: the mixer is too slow to redraw them swinging (they try again with a new route or another current track)".into());
            self.damage_win(Win::Mixer);
        }
        self.keep.parts = std::mem::take(&mut self.keep.next);
        self.keep.prev.clear();
        self.keep.prev_bars.clear();
        self.keep.prev_live.clear();
        self.overlays = self.hits[overlays.min(self.hits.len())..]
            .iter()
            .map(|h| h.rect)
            .collect();
        #[cfg(plugin_windows)]
        self.clip_docked();
        self.update_editor_regions();
        self.keep.playlist_view = self.pl_grid.map(|_| {
            (
                self.state.playlist_bar_w,
                self.state.playlist_scroll.1,
                self.state.playlist.row_h,
            )
        });
        if self.opening.is_some() {
            if let Some((progress, status)) = self.project_loading() {
                crate::loading_ui::panel(
                    canvas,
                    &self.theme.colors,
                    "Opening project",
                    &status,
                    progress,
                );
            }
        } else if let Some(l) = &self.state.session.loading {
            crate::loading_ui::paint(canvas, &self.theme.colors, l);
        }
        if let Some(s) = &self.state.session.missing.search {
            crate::missing_ui::paint(canvas, &self.theme.colors, s);
        }
        if let Some(z) = &self.state.session.zipping {
            crate::zipped_ui::paint(canvas, &self.theme.colors, z);
        }
        if let Some((name, p)) = &self.state.session.export {
            let status = format!("Rendering {name}   {:.0} %", p * 100.0);
            crate::loading_ui::panel(canvas, &self.theme.colors, "Exporting", &status, *p);
            let hover = crate::export_abort::button_rect(canvas.size())
                .contains(self.mouse.0, self.mouse.1);
            crate::export_abort::paint(canvas, &self.theme.colors, hover);
        }
        if let Some((status, text)) = self.project_save_indicator()
            && matches!(
                status,
                ProjectSaveStatus::Preparing
                    | ProjectSaveStatus::Serializing
                    | ProjectSaveStatus::ReadingAssets
                    | ProjectSaveStatus::Compressing
                    | ProjectSaveStatus::Writing
                    | ProjectSaveStatus::Verifying
                    | ProjectSaveStatus::Cancelling
                    | ProjectSaveStatus::Cancelled
                    | ProjectSaveStatus::Completed
                    | ProjectSaveStatus::Outdated
                    | ProjectSaveStatus::Failed
            )
        {
            let font = Font::new(13);
            let width = canvas.text_width(font, &text).ceil() + 24.0;
            let screen = canvas.size();
            let cancel = self.project_save_cancel_rect();
            let right = cancel.map_or(screen.0 - 12.0, |r| r.x - 6.0);
            let rect = Rect::new(right - width, screen.1 - 34.0, width, 24.0);
            let background = match status {
                ProjectSaveStatus::Failed => self.theme.colors.s(0x6a3030),
                ProjectSaveStatus::Completed => self.theme.colors.s(0x355a3d),
                _ => self.theme.colors.s(0x30343a),
            };
            canvas.fill_rect(rect, background);
            canvas.fill_rect(
                Rect::new(rect.x, rect.bottom() - 2.0, rect.w, 2.0),
                self.theme.colors.rack_inset_border,
            );
            canvas.text_center(font, rect, self.theme.colors.text, &text);
            if let Some(button) = cancel {
                let hover = button.contains(self.mouse.0, self.mouse.1);
                ui::kit::button(
                    canvas,
                    &self.theme.colors,
                    button,
                    ui::kit::State {
                        hover,
                        ..ui::kit::State::NORMAL
                    },
                );
                canvas.text_center(font, button, self.theme.colors.text, "Cancel");
            }
        }
        if self.state.surface.is_none() {
            self.remember_layout();
            if super::layout_damage::debug_enabled() {
                self.debug_damage_cleanup =
                    super::layout_damage::outline_regions(canvas, self.theme.colors.accent, damage);
            }
        }
    }
}

/// Regions whose look follows playback; views register them while painting (`Ui::live`) and `App::tick` repaints
/// just them while playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Live {
    /// The song position display.
    Clock,
    /// Piano-roll keys for the notes sounding now.
    Sounding,
    /// Channel Rack activity indicators.
    ChannelMeter,
    /// Mixer peak meters.
    Meter,
}

/// The playback state the frame shows. Taken in `App::tick`, where the damage for playheads is worked out, so a paint
/// draws them exactly where the damage expects them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub playing: bool,
    pub paused: bool,
    pub tick: f64,
    pub song: bool,
    pub sounding: Vec<(u16, u16)>,
    /// The tempo playback plays at (tempo automation moves it); `None` while stopped.
    pub tempo: Option<f64>,
}

/// The hint panel (spec §2): its text changes whenever the hovered control does.
pub const HINT_RECT: Rect = Rect::new(73.0, 5.0, 289.0, 31.0);

/// The toolbar's output monitor (scope / analyzer and peak bars).
pub(in crate::app) const MONITOR_RECT: Rect = Rect::new(880.0, 4.0, 168.0, 33.0);

/// The toolbar's CPU panel.
pub const CPU_RECT: Rect = Rect::new(1053.0, 4.0, 149.0, 32.0);

/// What a tempo change repaints in the toolbar (the tempo box and the transport around it).
pub const TEMPO_RECT: Rect = Rect::new(380.0, 0.0, 200.0, 83.0);
