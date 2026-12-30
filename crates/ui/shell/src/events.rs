// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Small, toolkit-neutral classifications for native window events.

use winit::event::WindowEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Input,
    Resize,
    Focus,
    Redraw,
    Lifecycle,
    Other,
}

pub fn classify(event: &WindowEvent) -> EventKind {
    match event {
        WindowEvent::KeyboardInput { .. }
        | WindowEvent::ModifiersChanged(_)
        | WindowEvent::CursorMoved { .. }
        | WindowEvent::CursorEntered { .. }
        | WindowEvent::CursorLeft { .. }
        | WindowEvent::MouseInput { .. }
        | WindowEvent::MouseWheel { .. }
        | WindowEvent::Touch(_)
        | WindowEvent::PinchGesture { .. }
        | WindowEvent::PanGesture { .. }
        | WindowEvent::DoubleTapGesture { .. }
        | WindowEvent::RotationGesture { .. } => EventKind::Input,
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => EventKind::Resize,
        WindowEvent::Focused(_) => EventKind::Focus,
        WindowEvent::RedrawRequested => EventKind::Redraw,
        WindowEvent::CloseRequested | WindowEvent::Destroyed => EventKind::Lifecycle,
        _ => EventKind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_resize_redraw_and_lifecycle_separately() {
        assert_eq!(
            classify(&WindowEvent::Resized(winit::dpi::PhysicalSize::new(1, 1))),
            EventKind::Resize
        );
        assert_eq!(classify(&WindowEvent::RedrawRequested), EventKind::Redraw);
        assert_eq!(classify(&WindowEvent::CloseRequested), EventKind::Lifecycle);
    }

    #[test]
    fn classifies_pointer_and_scroll_as_input() {
        assert_eq!(
            classify(&WindowEvent::CursorMoved {
                device_id: winit::event::DeviceId::dummy(),
                position: winit::dpi::PhysicalPosition::new(1.0, 2.0),
            }),
            EventKind::Input
        );
        assert_eq!(
            classify(&WindowEvent::MouseInput {
                device_id: winit::event::DeviceId::dummy(),
                state: winit::event::ElementState::Pressed,
                button: winit::event::MouseButton::Left,
            }),
            EventKind::Input
        );
        assert_eq!(
            classify(&WindowEvent::MouseWheel {
                device_id: winit::event::DeviceId::dummy(),
                delta: winit::event::MouseScrollDelta::LineDelta(0.0, 1.0),
                phase: winit::event::TouchPhase::Moved,
            }),
            EventKind::Input
        );
    }
}
