// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use hostlink::{Cmd, PageIcon, Peer};
use plugkit::gui::{self as gui, Button, Input};
use ui::Canvas;

use super::{SIZE, View, pixel_size};

pub fn open(
    parent: gui::Parent,
    scale: f32,
    mut view: View,
    slot: &gui::Slot,
) -> Option<gui::EditorThread> {
    let size = pixel_size(scale);
    let wake = slot.clone();
    let peer = Peer::register(parent as u64, vec![PageIcon::Plugin], SIZE, move || {
        gui::notify(&wake)
    });
    let link = peer.clone();
    let thread = gui::spawn(parent, size, slot, move |mut window| {
        #[cfg(target_os = "macos")]
        window.accept_files();
        if let Ok(canvas) = Canvas::new(size.0, size.1, scale) {
            let mut canvas = canvas;
            let mut pixels = vec![0; (size.0 * size.1) as usize];
            while let Some(input) = window.next() {
                let fine = window.mods().1;
                let mut dirty = true;
                match input {
                    Input::Down { x, y, btn, dbl } => {
                        let (x, y) = (x / scale, y / scale);
                        if btn == Button::Right
                            && link.hosted()
                            && let Some(index) = view.command(x, y)
                        {
                            link.to_host(Cmd::Automate, index as isize);
                        } else {
                            view.down(x, y, btn == Button::Right, dbl, fine);
                        }
                    }
                    Input::Up { .. } => view.up(),
                    Input::Leave => view.cancel_interaction(),
                    Input::Move { x, y } if view.captured() => {
                        view.move_to(x / scale, y / scale, fine)
                    }
                    Input::Move { .. } => dirty = false,
                    Input::Wheel { x, y, notches } => {
                        view.wheel(x / scale, y / scale, notches, fine)
                    }
                    Input::Key { sym, text } => {
                        view.key(sym, text, window.mods().0, window.mods().1)
                    }
                    Input::Drop { path } => view.drop_file(path.into()),
                    Input::Expose => {}
                    Input::Tick => {
                        view.poll_browser_search();
                        let stamp = view.stamp(&theme::current());
                        dirty = stamp != view.last_stamp;
                        view.last_stamp = stamp;
                    }
                    _ => dirty = false,
                }
                if view.take_table_change() && link.hosted() {
                    link.to_host(Cmd::Edited, 0);
                }
                if dirty {
                    view.paint(&mut canvas, &theme::current());
                    canvas.copy_to_xrgb(&mut pixels);
                    window.blit(&pixels, size.0, size.1);
                    if view.take_table_change() && link.hosted() {
                        link.to_host(Cmd::Edited, 0);
                    }
                }
                let _ = view.take_events();
            }
        }
        link.unregister();
    });
    if thread.is_none() {
        peer.unregister();
    }
    thread
}
