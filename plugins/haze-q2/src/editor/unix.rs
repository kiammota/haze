// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use hostlink::{Cmd, PageIcon, Peer};
use plugkit::gui::{self as gui, Button, Input};
use ui::Canvas;

use super::{NativeAction, SIZE, View, pixel_size};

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
                            && window.mods().0
                            && link.hosted()
                            && let Some(index) = view.command(x, y)
                        {
                            link.to_host(Cmd::Automate, index as isize);
                        } else if btn == Button::Right
                            && let Some(action) = view.native_action(x, y)
                        {
                            let (sx, sy) = window.to_root((x * scale) as i32, (y * scale) as i32);
                            match action {
                                NativeAction::Menu(field) => {
                                    let menu = view.menu_def(field);
                                    if let Some(choice) =
                                        window.popup(sx, sy, &menu, &theme::current(), scale)
                                    {
                                        view.picked(choice);
                                    }
                                }
                                NativeAction::TypeIn(id) => {
                                    let value = view.vals.text(&id);
                                    if let Some(text) = window.type_in(sx, sy, &value, scale) {
                                        view.typed(&id, &text);
                                    }
                                }
                            }
                        } else {
                            view.down(x, y, btn == Button::Right, dbl, fine);
                        }
                    }
                    Input::Up { .. } | Input::Leave => view.up(),
                    Input::Move { x, y } => view.move_to(x / scale, y / scale, fine),
                    Input::Wheel { x, y, notches } => {
                        view.wheel(x / scale, y / scale, notches, fine)
                    }
                    Input::Expose => {}
                    Input::Tick => {
                        let stamp = view.stamp(&theme::current());
                        dirty = stamp != view.last_stamp;
                        view.last_stamp = stamp;
                    }
                    _ => dirty = false,
                }
                if dirty {
                    view.paint(&mut canvas, &theme::current());
                    canvas.copy_to_xrgb(&mut pixels);
                    window.blit(&pixels, size.0, size.1);
                }
            }
        }
        link.unregister();
    });
    if thread.is_none() {
        peer.unregister();
    }
    thread
}
