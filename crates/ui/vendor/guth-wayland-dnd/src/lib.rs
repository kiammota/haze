//! File drag and drop between a window and other applications.
//!
//! winit does not speak the Wayland data-device protocol, so a window on
//! Wayland neither receives dropped files nor can start a drag. This crate
//! attaches a second event queue to the window's own `wl_display`, the same
//! technique `smithay-clipboard` uses for the clipboard, and owns a data
//! device per seat. The compositor then reports the pointer position on every
//! motion of an incoming drag, and accepts drags started from the window.
//!
//! X11, Windows and macOS are served by winit's own file-drop events;
//! `attach` returns `None` there.
#![warn(missing_docs)]

use std::path::PathBuf;
use std::sync::{mpsc, Arc};
#[cfg(target_os = "linux")]
use std::sync::Mutex;
#[cfg(target_os = "linux")]
use std::time::Duration;

/// Maximum paths in one desktop file transfer, matching Guth's operation limit.
pub const FILE_TRANSFER_PATH_LIMIT: usize = 20_000;
/// Maximum encoded bytes in one desktop file-transfer format.
pub const FILE_TRANSFER_BYTES_LIMIT: usize = 16 * 1024 * 1024;

#[cfg(target_os = "linux")]
mod pipe_receive;
#[cfg(target_os = "linux")]
mod pipe_transfer;
pub mod uri_list;
#[cfg(target_os = "linux")]
mod wayland;

/// Positions are in logical pixels relative to the window's surface.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum DndEvent {
    /// The native Wayland file-transfer worker stopped and can no longer handle DND requests.
    WorkerUnavailable {
        /// Why the native Wayland file-transfer worker stopped.
        reason: String,
    },
    /// A drag armed with `arm_drag` left the window and started natively.
    DragStarted,
    /// Guth could not start an outgoing drag, for example because the selection exceeded limits.
    DragStartFailed {
        /// Why the outgoing drag could not be started.
        reason: String,
    },
    /// Files from any application are over the window.
    Hovered {
        /// Pointer position from the left edge of the surface.
        x: f32,
        /// Pointer position from the top edge of the surface.
        y: f32,
    },
    /// A bounded URI-list preview for the current incoming drag.
    HoveredFiles {
        /// The first local path, in the source's selection order.
        first_path: PathBuf,
        /// Directory type, if known. Hosts may resolve this off their UI thread.
        first_is_directory: Option<bool>,
        /// Number of local paths received in the preview.
        count: usize,
        /// Complete local path snapshot, shared without per-frame string copies.
        paths: Arc<Vec<PathBuf>>,
    },
    /// The compositor changed the action negotiated for the current incoming drag.
    IncomingAction {
        /// `None` means the source and destination have no agreed action yet.
        action: Option<DropAction>,
    },
    /// The incoming drag stopped hovering, by leaving the window or releasing its drop.
    Left,
    /// The incoming file list could not be read completely. No files were accepted.
    DropFailed {
        /// Why the incoming file list was rejected.
        reason: String,
    },
    /// Files were dropped on the window.
    Dropped {
        /// Last pointer position of the drag, from the left edge of the surface.
        x: f32,
        /// Last pointer position of the drag, from the top edge of the surface.
        y: f32,
        /// The local files of the drop, in the order of the source's URI list. Never empty.
        paths: Vec<PathBuf>,
        /// The compositor's action; Ask requires choosing a final Copy or Move.
        action: DropAction,
        /// Present for Move and Ask; finish only after the chosen operation succeeds.
        completion_id: Option<u64>,
        /// Final choices supported by the source. Link creation uses Copy completion.
        actions: DropActions,
    },
    /// A drag started with `start_drag` or `arm_drag` was dropped or cancelled.
    ///
    /// When `moved_paths` is non-empty, the drop target selected Move and the
    /// accepted file format was fully sent. The receiving file manager performs
    /// the filesystem move; hosts should refresh their view without deleting
    /// these paths a second time.
    DragEnded {
        /// Source paths associated with the accepted Move.
        moved_paths: Vec<PathBuf>,
    },
}

/// The final action chosen for an incoming Wayland file drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropAction {
    /// Keep the source files in place.
    Copy,
    /// Move the local files into the destination, then confirm completion.
    Move,
    /// Ask the user to choose an operation before confirming completion.
    Ask,
}

/// Final operations a source can accept after an Ask drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropActions {
    /// A non-destructive transfer, including creating links, is available.
    pub allow_copy: bool,
    /// Moving the source files is available.
    pub allow_move: bool,
}

impl Default for DropActions {
    fn default() -> Self {
        Self { allow_copy: true, allow_move: true }
    }
}

/// The final native result, chosen after any action dialog and filesystem work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropCompletion {
    /// Source files remain in place. Also used after creating symbolic links.
    Copy,
    /// All source files were moved successfully.
    Move,
}

/// A small RGBA image displayed under the pointer during an outgoing file drag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragIcon {
    width: u16,
    height: u16,
    rgba: Vec<u8>,
}

impl DragIcon {
    /// Create a bounded drag icon from row-major RGBA pixels.
    pub fn new(width: u16, height: u16, rgba: Vec<u8>) -> Option<Self> {
        let pixels = usize::from(width).checked_mul(usize::from(height))?;
        let bytes = pixels.checked_mul(4)?;
        (width > 0 && height > 0 && width <= 256 && height <= 256 && rgba.len() == bytes).then_some(Self {
            width,
            height,
            rgba,
        })
    }
}

/// The operation represented by a file clipboard selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileClipboardMode {
    /// Keep the original files after paste.
    Copy,
    /// Move the files when the destination accepts a paste.
    Cut,
}

/// Files and operation advertised through the Wayland clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileClipboardPayload {
    /// Whether the source files should move or remain in place on paste.
    pub mode: FileClipboardMode,
    /// Absolute local paths in selection order.
    pub paths: Vec<PathBuf>,
}

/// A clipboard selection read from the compositor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileClipboardRead {
    /// File paths and copy/cut mode supplied by the selection owner.
    pub payload: FileClipboardPayload,
    /// Opaque token used to clear this selection only if it is still current.
    pub owner: u32,
}

/// Events about clipboard ownership.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardEvent {
    /// Another application replaced Guth's clipboard selection.
    OwnershipLost,
}

/// A window's connection to the Wayland drag-and-drop protocol. Dropping it stops and joins
/// its worker thread.
#[derive(Clone)]
pub struct FileDnd {
    #[cfg(target_os = "linux")]
    inner: Arc<Mutex<wayland::Worker>>,
}

impl FileDnd {
    /// Attach to a live window. `wake` runs on a worker thread whenever an
    /// event is ready, typically to request a repaint.
    ///
    /// The window must outlive the returned value.
    pub fn attach(
        window: &(impl raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle),
        wake: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        #[cfg(target_os = "linux")]
        {
            use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
            let (RawDisplayHandle::Wayland(display), RawWindowHandle::Wayland(surface)) =
                (window.display_handle().ok()?.as_raw(), window.window_handle().ok()?.as_raw())
            else {
                return None;
            };
            // Safety: both pointers come from a live window that the caller
            // keeps alive for the lifetime of the worker.
            let inner =
                unsafe { wayland::Worker::spawn(display.display.as_ptr(), surface.surface.as_ptr(), Box::new(wake)) }?;
            Some(Self { inner: Arc::new(Mutex::new(inner)) })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (window, wake);
            None
        }
    }

    /// Events since the last call, oldest first.
    pub fn poll(&self) -> Vec<DndEvent> {
        #[cfg(target_os = "linux")]
        return self.inner.lock().unwrap().events.try_iter().collect();
        #[cfg(not(target_os = "linux"))]
        Vec::new()
    }

    /// Complete a Move drop after the host's filesystem operation finishes.
    /// Pass `false` when it was rejected, canceled, or partially completed.
    pub fn complete_drop(&self, completion_id: u64, succeeded: bool) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().complete_drop(completion_id, succeeded);
        #[cfg(not(target_os = "linux"))]
        let _ = (completion_id, succeeded);
    }

    /// Finish Move or Ask with the operation actually completed by the host.
    /// Pass `None` for cancellation, errors, or partial results. Unsupported
    /// choices cancel the offer; Ask itself can never be a final result.
    pub fn complete_drop_with_action(&self, completion_id: u64, action: Option<DropCompletion>) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().complete_drop_with_action(completion_id, action);
        #[cfg(not(target_os = "linux"))]
        let _ = (completion_id, action);
    }

    /// Advertise Move for incoming file drops only while the host has a normal file destination.
    pub fn set_incoming_move_allowed(&self, allowed: bool) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().set_incoming_move_allowed(allowed);
        #[cfg(not(target_os = "linux"))]
        let _ = allowed;
    }

    /// Set the current destination's supported actions and preferred default.
    /// The source and compositor may select another supported action, including
    /// an explicit user override. Returning drags from this window remain Copy.
    pub fn set_incoming_drop_policy(&self, move_allowed: bool, preferred: DropAction) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().set_incoming_drop_policy(move_allowed, preferred);
        #[cfg(not(target_os = "linux"))]
        let _ = (move_allowed, preferred);
    }

    /// Restrict the next outgoing drag to an explicit Copy or Move action.
    /// `None` restores Copy/Move/Ask negotiation. Update this while an armed
    /// gesture remains inside the window; an active native drag is unchanged.
    pub fn set_outgoing_drag_action(&self, action: Option<DropAction>) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().set_outgoing_drag_action(action);
        #[cfg(not(target_os = "linux"))]
        let _ = action;
    }

    /// Hand `paths` to the compositor as a drag. Call while the pointer button
    /// that started the gesture is still held; the compositor rejects a drag
    /// without a recent press on this window. From here the compositor owns
    /// the pointer: the window sees it leave, and a drop back onto the window
    /// arrives as `Dropped`. URI encoding runs on the Wayland worker.
    pub fn start_drag(&self, paths: Vec<PathBuf>) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().start_drag(paths, None);
        #[cfg(not(target_os = "linux"))]
        let _ = paths;
    }

    /// Start a Copy-or-Move drag with a small RGBA icon shown by the compositor.
    pub fn start_drag_with_icon(&self, paths: Vec<PathBuf>, icon: DragIcon) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().start_drag(paths, Some(icon));
        #[cfg(not(target_os = "linux"))]
        let _ = (paths, icon);
    }

    /// Arm a drag and start it when the held pointer leaves this window. Surface dimensions use
    /// logical pixels. URI encoding runs on the Wayland worker and applies a 4,096-path, 16 MiB
    /// limit. A rejected selection is reported as `DndEvent::DragStartFailed`. This keeps ordinary
    /// in-window drags under the caller's control while ensuring the compositor receives the
    /// native drag before pointer motion is lost.
    pub fn arm_drag(&self, paths: Vec<PathBuf>, icon: Option<DragIcon>, surface_size: (f64, f64)) {
        self.arm_drag_with_portal_transfer(paths, icon, surface_size, None);
    }

    /// Arm a drag and optionally include an XDG File Transfer portal key for sandboxed targets.
    pub fn arm_drag_with_portal_transfer(
        &self,
        paths: Vec<PathBuf>,
        icon: Option<DragIcon>,
        surface_size: (f64, f64),
        portal_transfer: Option<Vec<u8>>,
    ) {
        self.arm_drag_shared_with_portal_transfer(Arc::new(paths), icon, surface_size, portal_transfer);
    }

    /// Arm a drag while sharing its immutable path snapshot with another worker.
    pub fn arm_drag_shared_with_portal_transfer(
        &self,
        paths: Arc<Vec<PathBuf>>,
        icon: Option<DragIcon>,
        surface_size: (f64, f64),
        portal_transfer: Option<Vec<u8>>,
    ) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().arm_drag_shared(paths, icon, surface_size, portal_transfer);
        #[cfg(not(target_os = "linux"))]
        let _ = (paths, icon, surface_size, portal_transfer);
    }

    /// Add a portal key to an armed drag that has not left the window yet.
    pub fn set_armed_drag_portal_transfer(&self, portal_transfer: Vec<u8>) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().set_armed_drag_portal_transfer(portal_transfer);
        #[cfg(not(target_os = "linux"))]
        let _ = portal_transfer;
    }

    /// Discard a drag that was armed but has not left the window yet.
    pub fn cancel_armed_drag(&self) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().cancel_armed_drag();
    }

    /// Replace the icon for an active drag. This is useful when a themed icon
    /// finishes loading after the drag has already started.
    pub fn update_drag_icon(&self, icon: DragIcon) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().update_drag_icon(icon);
        #[cfg(not(target_os = "linux"))]
        let _ = icon;
    }

    /// Replace or clear the exact selection returned by a previous clipboard
    /// read. Returns false if that selection has been superseded.
    pub fn replace_clipboard_if_owner(
        &self,
        owner: u32,
        payload: Option<FileClipboardPayload>,
    ) -> Result<bool, String> {
        #[cfg(target_os = "linux")]
        {
            let payload = payload.map(wayland::PreparedClipboard::new).transpose()?;
            let (reply, result) = mpsc::sync_channel(1);
            self.inner.lock().unwrap().replace_clipboard_if_owner(owner, payload, reply)?;
            result.recv_timeout(Duration::from_secs(3)).map_err(|_| "Wayland clipboard update timed out".to_string())?
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (owner, payload);
            Err("Native Wayland clipboard is unavailable".into())
        }
    }

    /// Publish or replace the local file clipboard selection.
    pub fn publish_clipboard(&self, payload: FileClipboardPayload) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        {
            let payload = wayland::PreparedClipboard::new(payload)?;
            let (reply, result) = mpsc::sync_channel(1);
            let id = self.inner.lock().unwrap().publish_clipboard(payload, reply)?;
            match result.recv_timeout(Duration::from_secs(3)) {
                Ok(result) => result,
                Err(_) => {
                    self.inner.lock().unwrap().cancel_clipboard_publish(id);
                    Err("Wayland clipboard publish timed out".to_string())
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = payload;
            Err("Wayland file clipboard is only available on Linux".to_string())
        }
    }

    /// Request file data from the current selection without blocking the UI thread.
    pub fn request_clipboard(&self) -> Result<mpsc::Receiver<Result<FileClipboardRead, String>>, String> {
        #[cfg(target_os = "linux")]
        {
            let (reply, result) = mpsc::sync_channel(1);
            self.inner.lock().unwrap().request_clipboard(reply)?;
            Ok(result)
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err("Wayland file clipboard is only available on Linux".to_string())
        }
    }

    /// Clear the selection represented by `owner` if it is still current.
    pub fn clear_clipboard_if_owner(&self, owner: u32) {
        #[cfg(target_os = "linux")]
        self.inner.lock().unwrap().clear_clipboard_if_owner(owner);
        #[cfg(not(target_os = "linux"))]
        let _ = owner;
    }

    /// Drain clipboard ownership updates.
    pub fn poll_clipboard_events(&self) -> Vec<ClipboardEvent> {
        #[cfg(target_os = "linux")]
        {
            self.inner.lock().unwrap().clipboard_events.try_iter().collect()
        }
        #[cfg(not(target_os = "linux"))]
        Vec::new()
    }
}
