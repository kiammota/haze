//! Observe keys on the focused plugin child. No root keyboard selection or grab is used.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::time::{Duration, Instant};

use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt as _, EventMask, KeyPressEvent};
use x11rb::protocol::Event;

use super::{in_frame, Conn, KeyMsg};

#[derive(Default)]
pub(super) struct Keyboard {
    /// Focus changes on the frame or selected child request a new focus inspection.
    dirty: Cell<bool>,
    /// Last periodic focus probe while plugin frames are open (needed on XWayland/Hyprland
    /// where FocusIn/_NET_ACTIVE_WINDOW may not fire before a child window is observed).
    last_probe: Cell<Option<Instant>>,
    /// The X input focus last inspected, including windows outside Haze.
    seen_focus: Cell<u32>,
    /// The focused plugin window and the event mask to restore when focus moves.
    target: Cell<Option<(u32, EventMask)>>,
    /// Physical keys whose presses have been forwarded from the current child.
    held: RefCell<HashSet<u8>>,
    events: RefCell<Vec<KeyMsg>>,
}

impl Keyboard {
    pub(super) fn focus_changed(&self) {
        self.dirty.set(true);
    }

    pub(super) fn refresh(&self, conn: &Conn) {
        let has_frames = !conn.frames.borrow().is_empty();
        if !has_frames && self.target.get().is_none() {
            return;
        }
        let periodic = has_frames
            && self.last_probe.get().is_none_or(|t| t.elapsed() >= Duration::from_millis(60));
        if !self.dirty.replace(false) && !periodic {
            return;
        }
        self.last_probe.set(Some(Instant::now()));
        let Some(focus) = conn.c.get_input_focus().ok().and_then(|r| r.reply().ok()).map(|r| r.focus) else {
            return;
        };
        if self.seen_focus.replace(focus) == focus {
            return;
        }
        self.held.borrow_mut().clear();
        if let Some((old, mask)) = self.target.take() {
            let _ = conn.c.change_window_attributes(old, &ChangeWindowAttributesAux::new().event_mask(mask));
        }
        if focus <= 1 || !in_frame(conn, focus) {
            return;
        }
        let Some(attributes) = conn.c.get_window_attributes(focus).ok().and_then(|r| r.reply().ok()) else { return };
        let mask = attributes.your_event_mask;
        let selection = mask | EventMask::KEY_PRESS | EventMask::KEY_RELEASE | EventMask::FOCUS_CHANGE;
        if conn
            .c
            .change_window_attributes(focus, &ChangeWindowAttributesAux::new().event_mask(selection))
            .ok()
            .and_then(|r| r.check().ok())
            .is_some()
        {
            self.target.set(Some((focus, mask)));
        }
    }

    pub(super) fn enqueue(&self, keys: Vec<(KeyPressEvent, bool)>) {
        let mut events = self.events.borrow_mut();
        let mut held = self.held.borrow_mut();
        let mut keys = keys.into_iter().peekable();
        while let Some((event, pressed)) = keys.next() {
            let detail = event.detail;
            // X11 emits a release/press pair with the same timestamp for auto-repeat.
            // Only discard it if we actually forwarded the original press. Some
            // clients deliver a release/press pair before our first observed press.
            if !pressed
                && held.contains(&detail)
                && keys.peek().is_some_and(|(next, down)| *down && next.detail == detail && next.time == event.time)
            {
                keys.next();
                continue;
            }
            let changed = if pressed { held.insert(detail) } else { held.remove(&detail) };
            if changed && let Some(key) = key_message(event, pressed) {
                events.push(key);
            }
        }
    }

    pub(super) fn take(&self) -> Vec<KeyMsg> {
        std::mem::take(&mut *self.events.borrow_mut())
    }
}

pub(super) fn collect(conn: &Conn, event: &Event, keys: &mut Vec<(KeyPressEvent, bool)>) -> bool {
    let (key, pressed) = match event {
        Event::FocusIn(_) | Event::FocusOut(_) => {
            conn.keyboard.focus_changed();
            return false;
        }
        Event::KeyPress(key) => (key, true),
        Event::KeyRelease(key) => (key, false),
        _ => return false,
    };
    if !conn.keyboard.target.get().is_some_and(|(target, _)| target == key.event) {
        return false;
    }
    keys.push((*key, pressed));
    true
}

fn key_message(event: KeyPressEvent, pressed: bool) -> Option<KeyMsg> {
    use x11rb::protocol::xproto::KeyButMask;
    // X11 keycodes are evdev scancodes plus eight.
    let scancode = u32::from(event.detail).checked_sub(8)?;
    let state = u16::from(event.state);
    let has = |mask: KeyButMask| state & u16::from(mask) != 0;
    Some(KeyMsg {
        code: crate::winit_keys::scancode(scancode),
        pressed,
        ctrl: has(KeyButMask::CONTROL),
        alt: has(KeyButMask::MOD1),
        shift: has(KeyButMask::SHIFT),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use app::keys::KeyCode;
    use x11rb::protocol::xproto::KeyButMask;

    fn note_event(time: u32) -> KeyPressEvent {
        let scancode = crate::winit_keys::to_scancode(KeyCode::KeyZ).unwrap();
        KeyPressEvent {
            detail: (scancode + 8) as u8,
            time,
            state: KeyButMask::CONTROL | KeyButMask::SHIFT,
            ..Default::default()
        }
    }

    #[test]
    fn focused_key_messages_preserve_physical_codes_and_modifiers() {
        let key = key_message(note_event(10), true).unwrap();
        assert_eq!(key.code, KeyCode::KeyZ);
        assert!(key.pressed && key.ctrl && key.shift && !key.alt);
        assert!(key_message(KeyPressEvent::default(), true).is_none());
    }

    #[test]
    fn autorepeat_does_not_release_and_retrigger_a_sustained_note() {
        let keyboard = Keyboard::default();
        keyboard.enqueue(vec![
            (note_event(1), true),
            (note_event(2), false),
            (note_event(2), true),
            (note_event(3), false),
        ]);
        let keys = keyboard.take();
        assert_eq!(keys.len(), 2);
        assert!(keys[0].pressed && !keys[1].pressed);
    }
    #[test]
    fn initial_release_press_pair_does_not_discard_the_first_note() {
        let keyboard = Keyboard::default();
        keyboard.enqueue(vec![(note_event(1), false), (note_event(1), true)]);
        keyboard.enqueue(vec![(note_event(2), false)]);
        let keys = keyboard.take();
        assert_eq!(keys.len(), 2);
        assert!(keys[0].pressed && !keys[1].pressed);
    }

    #[test]
    fn repeats_across_batches_do_not_retrigger_a_held_note() {
        let keyboard = Keyboard::default();
        keyboard.enqueue(vec![(note_event(1), true)]);
        keyboard.enqueue(vec![(note_event(2), true)]);
        keyboard.enqueue(vec![(note_event(3), false)]);
        let keys = keyboard.take();
        assert_eq!(keys.len(), 2);
        assert!(keys[0].pressed && !keys[1].pressed);
    }
}
