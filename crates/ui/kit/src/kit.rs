// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Haze's widget kit: every control the app and Lemon plugins draw, in one place.
//!
//! Widgets are pure painters: `kit::<widget>(canvas, &palette, rect/centre, value, State)`. Hit-testing and actions
//! stay with the caller (immediate mode). All colours come from the theme palette (named tokens or the role
//! mappers `Palette::s/a/h/tx/led`), all sizes from `Metrics`, so a theme or a metric change restyles everything.
// spec: ui/main-window.md §1 (button faces, LEDs), ui/knobs.md, ui/flstheme.md (roles)

pub mod buttons;
pub mod chrome;
pub mod controls;
pub mod eq;
pub mod inst;
pub mod lemon;
pub mod menu;
pub mod playhead;
pub mod scroll;
pub mod state;
pub mod waveform;

pub use buttons::*;
pub use chrome::*;
pub use controls::*;
pub use scroll::*;
pub use state::*;

#[cfg(test)]
mod tests {
    #[test]
    fn signal_light_uses_elapsed_time() {
        let run = |steps: usize, target: f32| {
            (0..steps).fold(0.8, |v, _| {
                super::signal_light(v, target, 0.15 / steps as f32)
            })
        };
        assert!((run(5, 0.3) - run(18, 0.3)).abs() < 1e-5);
        assert!((run(5, 0.0) - 0.8 * (-3.0_f32).exp()).abs() < 1e-5);
        assert!(super::signal_light(0.1, 0.8, 0.016) > 0.7);
    }

    #[test]
    fn signal_led_has_a_visible_idle_and_continuous_brightness() {
        let t = Palette::default();
        let pixel = |level| {
            let mut c = Canvas::new(20, 20, 1.0).unwrap();
            super::led_level(&mut c, &t, 10.0, 10.0, 6.0, level);
            let p = c.pixmap.pixel(10, 10).unwrap();
            u32::from(p.red()) + u32::from(p.green()) + u32::from(p.blue())
        };
        let idle = pixel(0.0);
        assert!(idle > 0 && pixel(0.5) > idle && pixel(1.0) > pixel(0.5));
        assert!(pixel(0.001).abs_diff(idle) <= 3);
    }
    use super::*;
    use theme::Palette;
    use crate::{Canvas, Color, Font, Rect};

    #[test]
    fn thumb_geometry() {
        assert_eq!(thumb(100.0, 0.0, 50.0, 100.0), (0.0, 50.0));
        assert_eq!(thumb(100.0, 50.0, 50.0, 100.0), (50.0, 50.0));
        let (_, l) = thumb(100.0, 0.0, 1.0, 10_000.0);
        assert_eq!(l, METRICS.thumb_min);
        assert_eq!(thumb(100.0, 10.0, 200.0, 100.0), (0.0, 100.0));
    }

    /// High visibility (spec: ui/settings-choices.md "Display: PPI ruler, Force refreshes, Thick lines, High
    /// visibility"): the thumb is light grey (#b9bfc3) instead of almost the background, the arrows light (#adb3b7);
    /// the Lemon look uses its own light grey. Off, both looks keep their own.
    #[test]
    fn high_visibility_scroll_bar_colours() {
        let t = Palette::default();
        assert_eq!(scroll_thumb(&t, State::NORMAL, false), t.overview);
        assert_eq!(scroll_thumb(&t, State::NORMAL, true), Color::rgb(0xb9bfc3));
        assert_eq!(scroll_arrow(&t, State::NORMAL, false), None);
        assert_eq!(
            scroll_arrow(&t, State::NORMAL, true),
            Some(Color::rgb(0xadb3b7))
        );
        assert_eq!(scroll_arrow(&t, State::hover(true), true), Some(t.glyph));
        let hover = scroll_thumb(&t, State::hover(true), true);
        assert!(
            hover.r > 0xb9 && hover.g > 0xbf,
            "lifts on hover: {hover:?}"
        );
        assert!(!high_visibility(), "off unless the app turns it on");
    }

    /// Every title bar button shows the mouse over it and a press on it (feedback 2026-10-17: the Settings window's
    /// close button did not change on hover): nothing at rest, a fill on hover, a brighter rim held down.
    /// Painted over an opaque title bar, as in a window (the blends assume an opaque canvas).
    #[test]
    fn title_buttons_show_hover_and_press() {
        let bar = Color::rgb(0x202020);
        let t = Palette::default();
        let paint = |close: bool, hover: bool, down: bool| {
            let mut c = Canvas::new(20, 20, 1.0).unwrap();
            c.clear(bar);
            title_button_back(
                &mut c,
                &t,
                Rect::new(0.0, 0.0, 20.0, 20.0),
                close,
                hover,
                down,
            );
            let pixel = |x, y| {
                let p = c.pixmap.pixel(x, y).unwrap();
                [p.red(), p.green(), p.blue()]
            };
            (pixel(10, 10), pixel(10, 1))
        };
        let sum = |p: [u8; 3]| p.iter().map(|&v| i32::from(v)).sum::<i32>();
        for close in [false, true] {
            let (rest, hover, down) = (
                paint(close, false, false),
                paint(close, true, false),
                paint(close, true, true),
            );
            assert_eq!(rest.0, [0x20; 3], "nothing at rest");
            assert_ne!(hover.0, rest.0, "a fill on hover (close {close})");
            assert_ne!(down.0, hover.0, "a distinct pressed fill (close {close})");
            assert!(
                sum(down.1) > sum(hover.1),
                "brighter pressed rim (close {close}): {down:?} vs {hover:?}"
            );
        }
    }

    #[test]
    fn widgets_paint_without_panics() {
        let mut c = Canvas::new(200, 120, 1.0).unwrap();
        let t = Palette::default();
        for st in [
            State::NORMAL,
            State::hover(true),
            State::new(false, true, false),
            State::new(false, false, true),
        ] {
            button(&mut c, &t, Rect::new(2.0, 2.0, 30.0, 33.0), st);
            led(&mut c, &t, 50.0, 20.0, 6.0, st);
            for look in [KnobLook::Ring, KnobLook::Ball, KnobLook::Row] {
                knob(&mut c, &t, 80.0, 30.0, 10.0, 0.3, true, look, st);
            }
            combo(
                &mut c,
                &t,
                Rect::new(2.0, 60.0, 100.0, 23.0),
                "All",
                Font::new(15),
                st,
            );
            scrollbar(
                &mut c,
                &t,
                Rect::new(110.0, 2.0, 10.0, 100.0),
                true,
                5.0,
                10.0,
                40.0,
                st,
            );
            fader_handle(&mut c, &t, 150.0, 50.0, st.on, st);
            playhead::draw_head(&mut c, &t, 90.0, 2.0, st.on);
            playhead::draw_line(&mut c, &t, 90.0, 12.0, 110.0, st.on, playhead::phase(48.0));
            playhead::draw_compact(&mut c, &t, 120.0, 4.0, 80.0, st.on, 0.4);
            arrow_button(&mut c, &t, Rect::new(130.0, 90.0, 18.0, 18.0), Dir::Up, st);
            scroll_arrow_button(
                &mut c,
                &t,
                Rect::new(150.0, 90.0, 18.0, 18.0),
                Dir::Down,
                st,
            );
        }
        tooltip(
            &mut c,
            &t,
            (190.0, 110.0),
            "Name",
            "Caption",
            Rect::new(0.0, 0.0, 200.0, 120.0),
        );
    }
}
