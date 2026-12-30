// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Native desktop file-transfer events, normalized for the app layer.
//!
//! On Linux Wayland, winit 0.30 does not expose the data-device protocol. The
//! bridge attaches to winit's live display and surface and dispatches protocol
//! work on its own event queue. It never creates an unrelated Wayland display.

use std::path::PathBuf;

/// Decode the same complete `text/uri-list` payload consumed by the Wayland data-device bridge.
/// This is also used by integration tests that carry a real URI payload through the app importer.
pub fn decode_uri_list(payload: &[u8]) -> Result<Vec<PathBuf>, String> {
    guth_wayland_dnd::uri_list::decode_local_files(payload)
}

/// A file drag entering, moving over, leaving, or dropping on the main surface.
#[derive(Debug, Clone, PartialEq)]
pub enum FileTransferEvent {
    /// The URI offer was read and a drag is hovering over the surface.
    Hovered { x: f32, y: f32, paths: Vec<PathBuf> },
    /// The compositor moved the active drag, in logical surface coordinates.
    Moved { x: f32, y: f32 },
    /// The drag left the surface or was cancelled.
    Left,
    /// A validated file list was dropped, in source order.
    Dropped { x: f32, y: f32, paths: Vec<PathBuf> },
    /// The compositor supplied a malformed or unsupported transfer.
    Failed(String),
}

/// Wayland's native file-transfer bridge. `None` means this window is not a
/// native Wayland surface (for example, it is using X11).
#[cfg(target_os = "linux")]
pub struct FileTransfer {
    inner: guth_wayland_dnd::FileDnd,
    pointer: (f32, f32),
    // Keep the display and surface alive until the protocol worker has joined.
    _window: std::rc::Rc<winit::window::Window>,
}

#[cfg(target_os = "linux")]
impl FileTransfer {
    /// Attach to an existing winit window. The callback only wakes the app's
    /// event loop; callers drain events with `poll` on that loop.
    pub fn attach(
        window: std::rc::Rc<winit::window::Window>,
        wake: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        let inner = guth_wayland_dnd::FileDnd::attach(window.as_ref(), wake)?;
        // Importing a file into a session never moves or removes the source file.
        // Advertise Copy as the only accepted operation to the compositor.
        inner.set_incoming_drop_policy(false, guth_wayland_dnd::DropAction::Copy);
        Some(Self {
            inner,
            pointer: (0.0, 0.0),
            _window: window,
        })
    }

    /// Drain events queued since the last call.
    pub fn poll(&mut self) -> Vec<FileTransferEvent> {
        let mut safe_events = Vec::new();
        for event in self.inner.poll() {
            match event {
                guth_wayland_dnd::DndEvent::Dropped {
                    action: guth_wayland_dnd::DropAction::Copy,
                    completion_id,
                    ..
                } => {
                    if let Some(id) = completion_id {
                        self.inner.complete_drop_with_action(
                            id,
                            Some(guth_wayland_dnd::DropCompletion::Copy),
                        );
                    }
                    safe_events.push(event);
                }
                guth_wayland_dnd::DndEvent::Dropped {
                    action,
                    completion_id,
                    ..
                } => {
                    if let Some(id) = completion_id {
                        self.inner.complete_drop_with_action(id, None);
                    }
                    safe_events.push(guth_wayland_dnd::DndEvent::DropFailed {
                        reason: format!(
                            "Haze cannot accept a {action:?} operation; the source files were left untouched"
                        ),
                    });
                }
                event => safe_events.push(event),
            }
        }
        normalize(safe_events, &mut self.pointer)
    }
}

#[cfg(target_os = "linux")]
fn normalize(
    events: Vec<guth_wayland_dnd::DndEvent>,
    pointer: &mut (f32, f32),
) -> Vec<FileTransferEvent> {
    use guth_wayland_dnd::DndEvent;
    let mut out = Vec::new();
    for event in events {
        match event {
            DndEvent::Hovered { x, y } => {
                *pointer = (x, y);
                out.push(FileTransferEvent::Moved { x, y });
            }
            DndEvent::HoveredFiles {
                first_path, paths, ..
            } => {
                let _ = first_path;
                out.push(FileTransferEvent::Hovered {
                    x: pointer.0,
                    y: pointer.1,
                    paths: (*paths).clone(),
                });
            }
            DndEvent::Left => out.push(FileTransferEvent::Left),
            DndEvent::Dropped { x, y, paths, .. } => {
                *pointer = (x, y);
                out.push(FileTransferEvent::Dropped { x, y, paths });
            }
            DndEvent::DropFailed { reason } | DndEvent::WorkerUnavailable { reason } => {
                out.push(FileTransferEvent::Failed(reason));
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn uri_payload_decodes_multiple_unicode_and_percent_encoded_file_paths() {
        let payload =
            b"# file list\r\nfile:///tmp/one%20take%20%231.wav\r\nfile://localhost/tmp/caf%C3%A9%20%E9%9F%B3.flac\r\n";
        assert_eq!(
            decode_uri_list(payload).unwrap(),
            vec![
                PathBuf::from("/tmp/one take #1.wav"),
                PathBuf::from("/tmp/café 音.flac")
            ]
        );
    }

    #[test]
    fn malformed_or_remote_uri_payload_is_rejected_as_a_whole() {
        for payload in [
            b"file:///tmp/good.wav\nfile:///tmp/bad%2.wav".as_slice(),
            b"file:///tmp/good.wav\nfile://remote/tmp/bad.wav",
        ] {
            assert!(decode_uri_list(payload).is_err());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn normalized_drop_retains_all_paths_and_compositor_coordinates() {
        let paths = vec![
            PathBuf::from("/tmp/one file.wav"),
            PathBuf::from("/tmp/áudio.ogg"),
        ];
        let events = normalize(
            vec![guth_wayland_dnd::DndEvent::Dropped {
                x: 12.5,
                y: 34.0,
                paths,
                action: guth_wayland_dnd::DropAction::Copy,
                completion_id: None,
                actions: guth_wayland_dnd::DropActions::default(),
            }],
            &mut (0.0, 0.0),
        );
        let [FileTransferEvent::Dropped { x, y, paths }] = events.as_slice() else {
            panic!("normalized drop")
        };
        assert_eq!((*x, *y), (12.5, 34.0));
        assert_eq!(paths.len(), 2);
        assert_eq!(paths[0], PathBuf::from("/tmp/one file.wav"));
        assert_eq!(paths[1], PathBuf::from("/tmp/áudio.ogg"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn hover_updates_position_and_cancel_is_forwarded() {
        let mut pointer = (0.0, 0.0);
        let paths = std::sync::Arc::new(vec![PathBuf::from("/tmp/a.wav")]);
        let events = normalize(
            vec![
                guth_wayland_dnd::DndEvent::Hovered { x: 41.0, y: 29.5 },
                guth_wayland_dnd::DndEvent::HoveredFiles {
                    first_path: paths[0].clone(),
                    first_is_directory: Some(false),
                    count: 1,
                    paths,
                },
                guth_wayland_dnd::DndEvent::Left,
            ],
            &mut pointer,
        );
        assert_eq!(events[0], FileTransferEvent::Moved { x: 41.0, y: 29.5 });
        assert_eq!(
            events[1],
            FileTransferEvent::Hovered {
                x: 41.0,
                y: 29.5,
                paths: vec![PathBuf::from("/tmp/a.wav")]
            }
        );
        assert_eq!(events[2], FileTransferEvent::Left);
    }
}
