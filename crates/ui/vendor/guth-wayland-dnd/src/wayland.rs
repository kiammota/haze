//! A private event queue on the host window's Wayland connection.

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;

use std::sync::mpsc::{self, SyncSender};
use std::sync::Arc;
use std::time::Duration;

use sctk::compositor::{CompositorHandler, CompositorState};
use sctk::data_device_manager::data_device::{DataDevice, DataDeviceHandler};
use sctk::data_device_manager::data_offer::{DataOfferHandler, DragOffer};
use sctk::data_device_manager::data_source::{CopyPasteSource, DataSourceHandler, DragSource};
use sctk::data_device_manager::{DataDeviceManagerState, WritePipe};
use sctk::output::{OutputHandler, OutputState};
use sctk::reexports::calloop::channel::{self, Channel, Sender};
use sctk::reexports::calloop::EventLoop;
use sctk::reexports::calloop_wayland_source::WaylandSource;
use sctk::reexports::client::globals::registry_queue_init;
use sctk::reexports::client::protocol::wl_data_device::WlDataDevice;
use sctk::reexports::client::protocol::wl_data_device_manager::DndAction;
use sctk::reexports::client::protocol::wl_data_source::WlDataSource;
use sctk::reexports::client::protocol::wl_keyboard::{self, WlKeyboard};
use sctk::reexports::client::protocol::wl_output::WlOutput;
use sctk::reexports::client::protocol::wl_pointer::WlPointer;
use sctk::reexports::client::protocol::wl_seat::WlSeat;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use sctk::registry::{ProvidesRegistryState, RegistryState};
use sctk::seat::pointer::{PointerData, PointerEvent, PointerEventKind, PointerHandler};
use sctk::seat::{Capability, SeatHandler, SeatState};
use sctk::shm::slot::{Buffer, SlotPool};
use sctk::shm::{Shm, ShmHandler};
use sctk::{
    delegate_compositor, delegate_data_device, delegate_output, delegate_pointer, delegate_registry, delegate_seat,
    delegate_shm, registry_handlers,
};
use wayland_backend::client::{Backend, ObjectId};

use crate::{ClipboardEvent, DndEvent, DragIcon, FileClipboardMode, FileClipboardPayload, FileClipboardRead};

mod drag_prepare;

const MIME: &str = "text/uri-list";
const MIME_TEXT_UTF8: &str = "text/plain;charset=utf-8";
const MIME_TEXT: &str = "text/plain";
const MIME_PORTAL_FILE_TRANSFER: &str = "application/vnd.portal.filetransfer";
const CLIPBOARD_MIME_GNOME: &str = "x-special/gnome-copied-files";
const CLIPBOARD_BYTES_LIMIT: usize = crate::FILE_TRANSFER_BYTES_LIMIT;
const CLIPBOARD_READ_TIMEOUT: Duration = Duration::from_secs(2);
const DROP_READ_TIMEOUT: Duration = Duration::from_secs(5);
const HOVER_PREVIEW_READ_TIMEOUT: Duration = Duration::from_millis(750);
const BTN_LEFT: u32 = 0x110;
/// A URI list is a few bytes per file; anything larger is not a file list.
const MAX_LIST_BYTES: usize = 16 * 1024 * 1024;

fn outgoing_actions(action: Option<crate::DropAction>) -> DndAction {
    match action {
        Some(crate::DropAction::Copy) => DndAction::Copy,
        Some(crate::DropAction::Move) => DndAction::Move,
        Some(crate::DropAction::Ask) => DndAction::Copy | DndAction::Move | DndAction::Ask,
        None => DndAction::Copy | DndAction::Move | DndAction::Ask,
    }
}

fn incoming_actions(allowed: bool, preferred: crate::DropAction, own_drag: bool) -> (DndAction, DndAction) {
    if !allowed || own_drag {
        return (DndAction::Copy, DndAction::Copy);
    }
    (
        DndAction::Copy | DndAction::Move | DndAction::Ask,
        match preferred {
            crate::DropAction::Copy => DndAction::Copy,
            crate::DropAction::Move => DndAction::Move,
            crate::DropAction::Ask => DndAction::Ask,
        },
    )
}

fn resolved_incoming_drop_action(selected: DndAction, copy_only: bool) -> Option<DndAction> {
    match selected {
        DndAction::Copy | DndAction::Move | DndAction::Ask => Some(selected),
        DndAction::None if copy_only => Some(DndAction::Copy),
        DndAction::None => None,
        _ => None,
    }
}

fn encode_gnome_clipboard(mode: FileClipboardMode, uri_list: &[u8]) -> Vec<u8> {
    let mut data = match mode {
        FileClipboardMode::Copy => b"copy".to_vec(),
        FileClipboardMode::Cut => b"cut".to_vec(),
    };
    // GNOME's copied-files format uses LF separators and no empty final line.
    // A text/uri-list, in contrast, normally ends with CRLF.
    for line in uri_list.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if !line.is_empty() {
            data.push(b'\n');
            data.extend_from_slice(line);
        }
    }
    data
}

fn encode_plain_text_paths(paths: &[PathBuf]) -> Vec<u8> {
    let mut text = Vec::new();
    for path in paths.iter().filter(|path| path.is_absolute()) {
        if !text.is_empty() {
            text.push(b'\n');
        }
        text.extend_from_slice(path.to_string_lossy().as_bytes());
    }
    text
}

/// Encoded on the publishing caller before it locks or sends to the protocol worker.
pub(super) struct PreparedClipboard {
    payload: FileClipboardPayload,
    uri_list: Arc<Vec<u8>>,
    gnome: Arc<Vec<u8>>,
    text: Arc<Vec<u8>>,
}
impl PreparedClipboard {
    pub(super) fn new(payload: FileClipboardPayload) -> Result<Self, String> {
        let uri_list =
            crate::uri_list::encode_drag(&payload.paths).map_err(|error| error.replace("drag", "clipboard"))?;
        let gnome = encode_gnome_clipboard(payload.mode, &uri_list);
        let text = encode_plain_text_paths(&payload.paths);
        if gnome.len() > CLIPBOARD_BYTES_LIMIT || text.len() > CLIPBOARD_BYTES_LIMIT {
            return Err("Clipboard file list exceeds the supported size".into());
        }
        Ok(Self { payload, uri_list: Arc::new(uri_list), gnome: Arc::new(gnome), text: Arc::new(text) })
    }
}

enum Command {
    StartDrag {
        paths: Vec<PathBuf>,
        icon: Option<DragIcon>,
    },
    ArmDrag {
        paths: Arc<Vec<PathBuf>>,
        icon: Option<DragIcon>,
        surface_size: (f64, f64),
        portal_transfer: Option<Vec<u8>>,
    },
    DragPrepared {
        id: u64,
        result: Result<drag_prepare::Data, String>,
    },
    SetArmedDragPortalTransfer(Vec<u8>),
    CancelArmedDrag,
    UpdateDragIcon(DragIcon),
    SetIncomingMoveAllowed(bool),
    SetIncomingDropPolicy {
        move_allowed: bool,
        preferred: crate::DropAction,
    },
    SetOutgoingDragAction(Option<crate::DropAction>),
    CompleteDrop {
        completion_id: u64,
        action: Option<crate::DropCompletion>,
    },
    PublishClipboard {
        id: u64,
        payload: PreparedClipboard,
        reply: SyncSender<Result<(), String>>,
    },
    CancelClipboardPublish(u64),
    ClearClipboard(u32),
    ReplaceClipboard {
        owner: u32,
        payload: Option<PreparedClipboard>,
        reply: SyncSender<Result<bool, String>>,
    },
    RequestClipboard(SyncSender<Result<FileClipboardRead, String>>),
    Received {
        id: u64,
        x: f64,
        y: f64,
        result: Result<Vec<u8>, String>,
        selected_action: DndAction,
    },
    HoverPreview {
        generation: u64,
        paths: Arc<Vec<PathBuf>>,
    },
    Exit,
}

/// The thread that owns the Wayland data device for one window. Dropping it stops and joins
/// the thread.
pub struct Worker {
    pub events: mpsc::Receiver<DndEvent>,
    pub clipboard_events: mpsc::Receiver<ClipboardEvent>,
    commands: Sender<Command>,
    next_clipboard_request_id: u64,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Worker {
    /// # Safety
    ///
    /// `display` and `surface` must be valid `wl_display` and `wl_surface`
    /// pointers that outlive the worker.
    pub unsafe fn spawn(display: *mut c_void, surface: *mut c_void, wake: Box<dyn Fn() + Send>) -> Option<Self> {
        let connection = Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }.ok()?;
        let surface = WlSurface::from_id(&connection, id).ok()?;
        let (commands, receiver) = channel::channel();
        let (sender, events) = mpsc::channel();
        let (clipboard_sender, clipboard_events) = mpsc::channel();
        let replies = commands.clone();
        let thread = std::thread::Builder::new()
            .name("guth-wayland-data-device".into())
            .spawn(move || run(connection, surface, receiver, replies, sender, clipboard_sender, wake))
            .ok()?;
        Some(Self { events, clipboard_events, commands, next_clipboard_request_id: 1, thread: Some(thread) })
    }

    /// Ask the thread to start a drag that offers this `text/uri-list` payload. An empty payload
    /// is ignored.
    pub fn start_drag(&self, paths: Vec<PathBuf>, icon: Option<DragIcon>) {
        if paths.iter().any(|path| path.is_absolute()) {
            let _ = self.commands.send(Command::StartDrag { paths, icon });
        }
    }

    pub fn arm_drag_shared(
        &self,
        paths: Arc<Vec<PathBuf>>,
        icon: Option<DragIcon>,
        surface_size: (f64, f64),
        portal_transfer: Option<Vec<u8>>,
    ) {
        if paths.iter().any(|path| path.is_absolute()) {
            let _ = self.commands.send(Command::ArmDrag { paths, icon, surface_size, portal_transfer });
        }
    }

    pub fn set_armed_drag_portal_transfer(&self, portal_transfer: Vec<u8>) {
        let _ = self.commands.send(Command::SetArmedDragPortalTransfer(portal_transfer));
    }

    pub fn cancel_armed_drag(&self) {
        let _ = self.commands.send(Command::CancelArmedDrag);
    }

    pub fn update_drag_icon(&self, icon: DragIcon) {
        let _ = self.commands.send(Command::UpdateDragIcon(icon));
    }

    pub fn set_incoming_move_allowed(&self, allowed: bool) {
        let _ = self.commands.send(Command::SetIncomingMoveAllowed(allowed));
    }

    pub fn set_incoming_drop_policy(&self, move_allowed: bool, preferred: crate::DropAction) {
        let _ = self.commands.send(Command::SetIncomingDropPolicy { move_allowed, preferred });
    }

    pub fn set_outgoing_drag_action(&self, action: Option<crate::DropAction>) {
        let _ = self.commands.send(Command::SetOutgoingDragAction(action));
    }

    pub fn complete_drop(&self, completion_id: u64, succeeded: bool) {
        self.complete_drop_with_action(completion_id, succeeded.then_some(crate::DropCompletion::Move));
    }

    pub fn complete_drop_with_action(&self, completion_id: u64, action: Option<crate::DropCompletion>) {
        let _ = self.commands.send(Command::CompleteDrop { completion_id, action });
    }

    pub fn publish_clipboard(
        &mut self,
        payload: PreparedClipboard,
        reply: SyncSender<Result<(), String>>,
    ) -> Result<u64, String> {
        let id = self.next_clipboard_request_id.max(1);
        self.next_clipboard_request_id = id.wrapping_add(1).max(1);
        self.commands
            .send(Command::PublishClipboard { id, payload, reply })
            .map(|()| id)
            .map_err(|_| "Wayland clipboard stopped".to_string())
    }

    pub fn cancel_clipboard_publish(&self, id: u64) {
        let _ = self.commands.send(Command::CancelClipboardPublish(id));
    }

    pub fn request_clipboard(&self, reply: SyncSender<Result<FileClipboardRead, String>>) -> Result<(), String> {
        self.commands.send(Command::RequestClipboard(reply)).map_err(|_| "Wayland clipboard stopped".to_string())
    }

    pub fn clear_clipboard_if_owner(&self, owner: u32) {
        let _ = self.commands.send(Command::ClearClipboard(owner));
    }

    pub fn replace_clipboard_if_owner(
        &self,
        owner: u32,
        payload: Option<PreparedClipboard>,
        reply: SyncSender<Result<bool, String>>,
    ) -> Result<(), String> {
        self.commands
            .send(Command::ReplaceClipboard { owner, payload, reply })
            .map_err(|_| "Wayland clipboard worker stopped".into())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Exit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(
    connection: Connection,
    surface: WlSurface,
    commands: Channel<Command>,
    replies: Sender<Command>,
    events: mpsc::Sender<DndEvent>,
    clipboard_events: mpsc::Sender<ClipboardEvent>,
    wake: Box<dyn Fn() + Send>,
) {
    let report_unavailable = |reason: String| {
        let _ = events.send(DndEvent::WorkerUnavailable { reason });
        wake();
    };
    let (globals, queue) = match registry_queue_init::<State>(&connection) {
        Ok((globals, queue)) => (globals, queue),
        Err(error) => {
            report_unavailable(format!("could not initialize the Wayland protocol queue: {error}"));
            return;
        }
    };
    let mut event_loop = match EventLoop::<State>::try_new() {
        Ok(event_loop) => event_loop,
        Err(error) => {
            report_unavailable(format!("could not create the Wayland event loop: {error}"));
            return;
        }
    };
    let queue_handle = queue.handle();
    let compositor = CompositorState::bind(&globals, &queue_handle).ok();
    let shm = Shm::bind(&globals, &queue_handle).ok();
    let manager = match DataDeviceManagerState::bind(&globals, &queue_handle) {
        Ok(manager) => manager,
        Err(error) => {
            report_unavailable(format!("the compositor does not provide file drag-and-drop: {error}"));
            return;
        }
    };
    let mut state = State {
        registry: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &queue_handle),
        seat_state: SeatState::new(&globals, &queue_handle),
        manager,
        compositor,
        shm,
        seats: HashMap::new(),
        latest_seat: None,
        surface,
        queue_handle,
        drag: None,
        drag_action: DndAction::None,
        outgoing_drag_action: None,
        drag_transfers: crate::pipe_transfer::DragTransfers::default(),
        drag_icon: None,
        pending_drag: None,
        preparing_drag: None,
        drag_preparer: None,
        next_drag_preparation: 1,
        hovering: false,
        action: DndAction::None,
        hover_generation: 0,
        hover_preview_requested: None,
        hover_preview_read: None,
        preview_transfers: crate::pipe_receive::ReceivePool::default(),
        hover_offer: None,
        incoming_move_allowed: false,
        incoming_preferred_action: crate::DropAction::Copy,
        dropped: None,
        pending_drop_finishes: HashMap::new(),
        next_drop_finish_id: 1,
        replies,
        events,
        clipboard_events,
        owned_clipboard: None,
        next_clipboard_owner: 1,
        external_clipboard_read: None,
        next_external_owner: 0x8000_0001,
        pending_clipboard_publish: None,
        clipboard_read: None,
        incoming_transfers: crate::pipe_receive::ReceivePool::default(),
        outgoing_transfers: crate::pipe_transfer::TransferPool::default(),
        wake,
        exit: false,
    };
    let handle = event_loop.handle();
    if handle
        .insert_source(commands, |event, _, state| {
            if let channel::Event::Msg(command) = event {
                state.command(command);
            }
        })
        .is_err()
    {
        state.emit(DndEvent::WorkerUnavailable {
            reason: "could not attach Guth commands to the Wayland event loop".to_string(),
        });
        return;
    }
    if WaylandSource::new(connection, queue).insert(handle).is_err() {
        state.emit(DndEvent::WorkerUnavailable {
            reason: "could not attach the Wayland connection to Guth's event loop".to_string(),
        });
        return;
    }
    while !state.exit {
        if let Err(error) = event_loop.dispatch(None, &mut state) {
            state.emit(DndEvent::WorkerUnavailable {
                reason: format!("the Wayland connection stopped responding: {error}"),
            });
            break;
        }
    }
}

#[derive(Default)]
struct Seat {
    pointer: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
    device: Option<DataDevice>,
    /// Latest pointer or keyboard press serial used by clipboard operations.
    serial: u32,
    /// Original primary-button press serial required by a native drag.
    drag_serial: u32,
    pointer_inside_surface: bool,
    pointer_surface_known: bool,
    primary_down: bool,
    pointer_position: Option<(f64, f64)>,
}

struct OutgoingDrag {
    source: DragSource,
    uri_list: Arc<Vec<u8>>,
    text: Arc<Vec<u8>>,
    paths: Arc<Vec<PathBuf>>,
    portal_transfer: Option<Arc<Vec<u8>>>,
}

struct State {
    registry: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    manager: DataDeviceManagerState,
    compositor: Option<CompositorState>,
    shm: Option<Shm>,
    seats: HashMap<ObjectId, Seat>,
    latest_seat: Option<ObjectId>,
    surface: WlSurface,
    queue_handle: QueueHandle<Self>,
    /// Our outgoing drag, URI list, plain-text paths, and source paths.
    drag: Option<OutgoingDrag>,
    /// The compositor-selected action for the outgoing drag.
    drag_action: DndAction,
    outgoing_drag_action: Option<crate::DropAction>,
    drag_transfers: crate::pipe_transfer::DragTransfers,
    /// Buffer and surface retained while the compositor displays our drag icon.
    drag_icon: Option<DragIconSurface>,
    pending_drag: Option<PendingDrag>,
    preparing_drag: Option<(u64, DragRequest)>,
    drag_preparer: Option<drag_prepare::Worker>,
    next_drag_preparation: u64,
    /// An acceptable drag is over our surface.
    hovering: bool,
    /// The compositor-selected action for the incoming offer.
    action: DndAction,
    /// Invalidates preview reads from previous drags after leave or drop.
    hover_generation: u64,
    hover_preview_requested: Option<u64>,
    hover_preview_read: Option<crate::pipe_receive::ReadTransfer>,
    preview_transfers: crate::pipe_receive::ReceivePool,
    /// Current offer used for incoming motion updates.
    hover_offer: Option<DragOffer>,
    /// Whether the app's current hover target can safely complete a Move.
    incoming_move_allowed: bool,
    incoming_preferred_action: crate::DropAction,
    /// Kept until its data arrives, then finished and destroyed.
    dropped: Option<IncomingDrop>,
    /// Move and Ask offers remain alive until the chosen operation succeeds.
    pending_drop_finishes: HashMap<u64, PendingDropFinish>,
    next_drop_finish_id: u64,
    replies: Sender<Command>,
    events: mpsc::Sender<DndEvent>,
    clipboard_events: mpsc::Sender<ClipboardEvent>,
    owned_clipboard: Option<OwnedClipboard>,
    next_clipboard_owner: u32,
    external_clipboard_read: Option<ExternalClipboardRead>,
    next_external_owner: u32,
    pending_clipboard_publish: Option<PendingClipboardPublish>,
    clipboard_read: Option<crate::pipe_receive::ReadTransfer>,
    incoming_transfers: crate::pipe_receive::ReceivePool,
    outgoing_transfers: crate::pipe_transfer::TransferPool,
    wake: Box<dyn Fn() + Send>,
    exit: bool,
}

struct PendingDropFinish {
    offer: DragOffer,
    initial: crate::DropAction,
    actions: crate::DropActions,
}

fn completion_action(
    initial: crate::DropAction,
    actions: crate::DropActions,
    chosen: Option<crate::DropCompletion>,
) -> Option<DndAction> {
    use crate::{DropAction, DropCompletion};
    match (initial, chosen) {
        (DropAction::Move | DropAction::Ask, Some(DropCompletion::Move)) if actions.allow_move => Some(DndAction::Move),
        (DropAction::Copy | DropAction::Ask, Some(DropCompletion::Copy)) if actions.allow_copy => Some(DndAction::Copy),
        _ => None,
    }
}

struct IncomingDrop {
    id: u64,
    offer: DragOffer,
    _read: crate::pipe_receive::ReadTransfer,
}

struct DragIconSurface {
    surface: WlSurface,
    _buffer: Buffer,
    _pool: SlotPool,
}

struct OwnedClipboard {
    source: CopyPasteSource,
    payload: FileClipboardPayload,
    uri_list: Arc<Vec<u8>>,
    gnome: Arc<Vec<u8>>,
    text: Arc<Vec<u8>>,
    owner: u32,
    seat: ObjectId,
    serial: u32,
}

struct ExternalClipboardRead {
    owner: u32,
    seat: ObjectId,
    offer: sctk::data_device_manager::data_offer::SelectionOffer,
    serial: u32,
}

struct PendingClipboardPublish {
    id: u64,
    payload: PreparedClipboard,
    reply: SyncSender<Result<(), String>>,
}

struct DragRequest {
    paths: Arc<Vec<PathBuf>>,
    icon: Option<DragIcon>,
    surface_size: (f64, f64),
    portal_transfer: Option<Arc<Vec<u8>>>,
    armed: bool,
}

struct PendingDrag {
    uri_list: Arc<Vec<u8>>,
    text: Arc<Vec<u8>>,
    paths: Arc<Vec<PathBuf>>,
    icon: Option<DragIcon>,
    surface_size: (f64, f64),
    portal_transfer: Option<Arc<Vec<u8>>>,
}

impl State {
    fn emit(&self, event: DndEvent) {
        let _ = self.events.send(event);
        (self.wake)();
    }

    fn begin_drag(&mut self, pending: PendingDrag, notify_started: bool) -> Result<(), String> {
        if self.drag.is_some() {
            return Err("another Wayland drag is already active".to_string());
        }
        let Some((device, serial)) = self
            .latest_seat
            .as_ref()
            .and_then(|id| self.seats.get(id))
            .and_then(|seat| Some((seat.device.as_ref()?, seat.drag_serial)))
        else {
            return Err("no active Wayland pointer is available".to_string());
        };
        if serial == 0 {
            return Err("no valid Wayland pointer press serial is available".to_string());
        }
        let mut mime_types = Vec::with_capacity(4);
        if pending.portal_transfer.is_some() {
            mime_types.push(MIME_PORTAL_FILE_TRANSFER);
        }
        mime_types.extend([MIME, MIME_TEXT_UTF8, MIME_TEXT]);
        let source = self.manager.create_drag_and_drop_source(
            &self.queue_handle,
            mime_types,
            outgoing_actions(self.outgoing_drag_action),
        );
        let drag_icon = pending.icon.and_then(|icon| self.create_drag_icon(icon));
        source.start_drag(device, &self.surface, drag_icon.as_ref().map(|icon| &icon.surface), serial);
        // The compositor assigns the icon role in start_drag. Commit its
        // pending buffer afterward so it can map the icon immediately.
        if let Some(icon) = &drag_icon {
            icon.surface.commit();
        }
        self.drag = Some(OutgoingDrag {
            source,
            uri_list: pending.uri_list,
            text: pending.text,
            paths: pending.paths,
            portal_transfer: pending.portal_transfer,
        });
        self.drag_action = DndAction::None;
        self.drag_transfers = crate::pipe_transfer::DragTransfers::default();
        self.drag_icon = drag_icon;
        if notify_started {
            self.emit(DndEvent::DragStarted);
        }
        Ok(())
    }

    fn prepare_drag(&mut self, request: DragRequest) {
        if self.drag.is_some() || self.pending_drag.is_some() || self.preparing_drag.is_some() {
            self.emit(DndEvent::DragStartFailed { reason: "another Wayland drag is already active".into() });
            return;
        }
        if self.drag_preparer.is_none() {
            let replies = self.replies.clone();
            match drag_prepare::Worker::new(move |id, result| {
                let _ = replies.send(Command::DragPrepared { id, result });
            }) {
                Ok(worker) => self.drag_preparer = Some(worker),
                Err(error) => {
                    self.emit(DndEvent::DragStartFailed { reason: format!("Could not prepare file drag: {error}") });
                    return;
                }
            }
        }
        let id = self.next_drag_preparation.max(1);
        self.next_drag_preparation = id.wrapping_add(1).max(1);
        match self.drag_preparer.as_ref().unwrap().prepare(id, Arc::clone(&request.paths)) {
            Ok(()) => self.preparing_drag = Some((id, request)),
            Err(reason) => self.emit(DndEvent::DragStartFailed { reason }),
        }
    }

    fn start_armed_drag_if_outside(&mut self) {
        let Some((width, height)) = self.pending_drag.as_ref().map(|drag| drag.surface_size) else {
            return;
        };
        let can_start = self.latest_seat.as_ref().and_then(|id| self.seats.get(id)).is_some_and(|seat| {
            let position_outside =
                seat.pointer_position.is_some_and(|(x, y)| x < 0.0 || y < 0.0 || x >= width || y >= height);
            seat.pointer_surface_known && (!seat.pointer_inside_surface || position_outside) && seat.primary_down
        });
        if can_start {
            if let Some(pending) = self.pending_drag.take() {
                if let Err(reason) = self.begin_drag(pending, true) {
                    self.emit(DndEvent::DragStartFailed { reason });
                }
            }
        }
    }

    fn offer(&self, device: &WlDataDevice) -> Option<DragOffer> {
        self.seats
            .values()
            .filter_map(|seat| seat.device.as_ref())
            .find(|candidate| candidate.inner() == device)?
            .data()
            .drag_offer()
    }

    fn request_hover_preview(&mut self, offer: &DragOffer) {
        let generation = self.hover_generation;
        if self.hover_preview_requested == Some(generation) {
            return;
        }
        self.hover_preview_read.take();
        self.hover_preview_requested = Some(generation);
        let Ok(pipe) = offer.receive(MIME.into()) else {
            return;
        };
        let replies = self.replies.clone();
        self.hover_preview_read = self
            .preview_transfers
            .receive(pipe, MAX_LIST_BYTES, HOVER_PREVIEW_READ_TIMEOUT, move |result| {
                let Some(paths) = result.ok().and_then(|data| crate::uri_list::decode_local_files(&data).ok()) else {
                    return;
                };
                if !paths.is_empty() {
                    let _ = replies.send(Command::HoverPreview { generation, paths: Arc::new(paths) });
                }
            })
            .ok();
    }

    fn update_incoming_policy(&mut self, allowed: bool, preferred: crate::DropAction) {
        self.incoming_move_allowed = allowed;
        self.incoming_preferred_action = preferred;
        if let Some(offer) = self.hover_offer.as_ref() {
            let (actions, preferred) = incoming_actions(allowed, preferred, self.drag.is_some());
            offer.set_actions(actions, preferred);
        }
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Exit => {
                if let Some(pending) = self.pending_clipboard_publish.take() {
                    let _ = pending.reply.send(Err("Wayland clipboard stopped".to_string()));
                }
                self.clear_drag_icon();
                self.pending_drag = None;
                self.preparing_drag = None;
                self.exit = true;
            }
            Command::StartDrag { paths, icon } => self.prepare_drag(DragRequest {
                paths: Arc::new(paths),
                icon,
                surface_size: (0.0, 0.0),
                portal_transfer: None,
                armed: false,
            }),
            Command::ArmDrag { paths, icon, surface_size, portal_transfer } => self.prepare_drag(DragRequest {
                paths,
                icon,
                surface_size,
                portal_transfer: portal_transfer.map(Arc::new),
                armed: true,
            }),
            Command::DragPrepared { id, result } => {
                let Some((expected, request)) = self.preparing_drag.take() else {
                    return;
                };
                if expected != id {
                    self.preparing_drag = Some((expected, request));
                    return;
                }
                match result {
                    Ok(data) => {
                        let pending = PendingDrag {
                            uri_list: data.uri_list,
                            text: data.text,
                            paths: request.paths,
                            icon: request.icon,
                            surface_size: request.surface_size,
                            portal_transfer: request.portal_transfer,
                        };
                        if request.armed {
                            self.pending_drag = Some(pending);
                            self.start_armed_drag_if_outside();
                        } else if let Err(reason) = self.begin_drag(pending, false) {
                            self.emit(DndEvent::DragStartFailed { reason });
                        }
                    }
                    Err(reason) => self.emit(DndEvent::DragStartFailed { reason }),
                }
            }
            Command::SetArmedDragPortalTransfer(portal_transfer) => {
                if let Some((_, pending)) = self.preparing_drag.as_mut() {
                    pending.portal_transfer = Some(Arc::new(portal_transfer));
                } else if let Some(pending) = self.pending_drag.as_mut() {
                    pending.portal_transfer = Some(Arc::new(portal_transfer));
                    self.start_armed_drag_if_outside();
                }
            }
            Command::CancelArmedDrag => {
                self.pending_drag = None;
                self.preparing_drag = None;
            }
            Command::UpdateDragIcon(icon) => {
                if let Some((_, pending)) = self.preparing_drag.as_mut() {
                    pending.icon = Some(icon);
                } else if let Some(pending) = self.pending_drag.as_mut() {
                    pending.icon = Some(icon);
                } else {
                    self.update_drag_icon(icon);
                }
            }
            Command::SetIncomingMoveAllowed(allowed) => {
                self.update_incoming_policy(allowed, self.incoming_preferred_action);
            }
            Command::SetIncomingDropPolicy { move_allowed, preferred } => {
                self.update_incoming_policy(move_allowed, preferred);
            }
            Command::SetOutgoingDragAction(action) => self.outgoing_drag_action = action,
            Command::CompleteDrop { completion_id, action } => {
                if let Some(pending) = self.pending_drop_finishes.remove(&completion_id) {
                    if let Some(final_action) = completion_action(pending.initial, pending.actions, action) {
                        if pending.initial == crate::DropAction::Ask {
                            // Ask is not final. Tell the source the chosen result
                            // before finish, so Copy/Link never request deletion.
                            pending.offer.set_actions(final_action, final_action);
                        }
                        pending.offer.finish();
                    }
                    pending.offer.destroy();
                }
            }
            Command::PublishClipboard { id, payload, reply } => {
                if self.has_input_serial() {
                    let _ = reply.send(self.publish_clipboard(payload));
                } else if self.pending_clipboard_publish.is_none() {
                    self.pending_clipboard_publish = Some(PendingClipboardPublish { id, payload, reply });
                } else {
                    let _ = reply.send(Err("Another Wayland clipboard update is waiting for user input".to_string()));
                }
            }
            Command::CancelClipboardPublish(id) => {
                if self.pending_clipboard_publish.as_ref().is_some_and(|pending| pending.id == id) {
                    if let Some(pending) = self.pending_clipboard_publish.take() {
                        let _ = pending.reply.send(Err("Wayland clipboard update timed out".to_string()));
                    }
                }
            }
            Command::ClearClipboard(owner) => self.clear_clipboard_if_owner(owner),
            Command::ReplaceClipboard { owner, payload, reply } => {
                let _ = reply.send(self.replace_clipboard_if_owner(owner, payload));
            }
            Command::RequestClipboard(reply) => self.request_clipboard(reply),
            Command::Received { id, x, y, result, selected_action } => {
                // A cancelled sender can reply after a subsequent drop has
                // started. It must never consume or finish the newer offer.
                if self.dropped.as_ref().is_none_or(|drop| drop.id != id) {
                    return;
                }
                let IncomingDrop { offer, .. } = self.dropped.take().unwrap();
                let paths = match result.and_then(|data| crate::uri_list::decode_local_files(&data)) {
                    Ok(paths) if !paths.is_empty() => paths,
                    Ok(_) => {
                        offer.destroy();
                        self.emit(DndEvent::DropFailed {
                            reason: "The file sender supplied an empty file list".into(),
                        });
                        return;
                    }
                    Err(reason) => {
                        offer.destroy();
                        self.emit(DndEvent::DropFailed { reason });
                        return;
                    }
                };
                let copy_only =
                    !self.incoming_move_allowed && self.incoming_preferred_action == crate::DropAction::Copy;
                let Some(selected_action) = resolved_incoming_drop_action(selected_action, copy_only) else {
                    offer.destroy();
                    self.emit(DndEvent::DropFailed {
                        reason: "The compositor completed the drop without selecting an accepted action".into(),
                    });
                    return;
                };
                let actions = crate::DropActions {
                    allow_copy: offer.source_actions.intersects(DndAction::Copy) || offer.inner().version() < 3,
                    allow_move: offer.source_actions.intersects(DndAction::Move),
                };
                let (action, completion_id) = if matches!(selected_action, DndAction::Move | DndAction::Ask) {
                    let initial = if selected_action == DndAction::Ask {
                        crate::DropAction::Ask
                    } else {
                        crate::DropAction::Move
                    };
                    if initial == crate::DropAction::Ask && !actions.allow_copy && !actions.allow_move {
                        offer.destroy();
                        self.emit(DndEvent::DropFailed {
                            reason: "The source offered no final Copy or Move choice".into(),
                        });
                        return;
                    }
                    let completion_id = self.next_drop_finish_id.max(1);
                    self.next_drop_finish_id = completion_id.wrapping_add(1).max(1);
                    self.pending_drop_finishes.insert(completion_id, PendingDropFinish { offer, initial, actions });
                    (initial, Some(completion_id))
                } else if selected_action == DndAction::Copy || offer.inner().version() < 3 {
                    offer.finish();
                    offer.destroy();
                    (crate::DropAction::Copy, None)
                } else {
                    offer.destroy();
                    return;
                };
                self.emit(DndEvent::Dropped { x: x as f32, y: y as f32, paths, action, completion_id, actions });
            }
            Command::HoverPreview { generation, paths } if self.hovering && self.hover_generation == generation => {
                self.emit(DndEvent::HoveredFiles {
                    first_path: paths[0].clone(),
                    first_is_directory: None,
                    count: paths.len(),
                    paths,
                });
            }
            Command::HoverPreview { .. } => {}
        }
    }

    fn create_drag_icon(&self, icon: DragIcon) -> Option<DragIconSurface> {
        let compositor = self.compositor.as_ref()?;
        let width = i32::from(icon.width);
        let height = i32::from(icon.height);
        let stride = width.checked_mul(4)?;
        let mut pool = SlotPool::new(usize::try_from(stride.checked_mul(height)?).ok()?, self.shm.as_ref()?).ok()?;
        let buffer = Self::create_drag_icon_buffer(&mut pool, icon)?;
        let surface = compositor.create_surface(&self.queue_handle);
        buffer.attach_to(&surface).ok()?;
        surface.damage_buffer(0, 0, width, height);
        Some(DragIconSurface { surface, _buffer: buffer, _pool: pool })
    }

    fn create_drag_icon_buffer(pool: &mut SlotPool, icon: DragIcon) -> Option<Buffer> {
        let width = i32::from(icon.width);
        let height = i32::from(icon.height);
        let stride = width.checked_mul(4)?;
        let (buffer, pixels) = pool
            .create_buffer(width, height, stride, sctk::reexports::client::protocol::wl_shm::Format::Argb8888)
            .ok()?;
        for (rgba, bgra) in icon.rgba.as_chunks::<4>().0.iter().zip(pixels.as_chunks_mut::<4>().0) {
            let alpha = u16::from(rgba[3]);
            bgra[0] = ((u16::from(rgba[2]) * alpha + 127) / 255) as u8;
            bgra[1] = ((u16::from(rgba[1]) * alpha + 127) / 255) as u8;
            bgra[2] = ((u16::from(rgba[0]) * alpha + 127) / 255) as u8;
            bgra[3] = rgba[3];
        }
        Some(buffer)
    }

    fn update_drag_icon(&mut self, icon: DragIcon) {
        let width = i32::from(icon.width);
        let height = i32::from(icon.height);
        let Some(current) = self.drag_icon.as_mut() else {
            return;
        };
        let Some(buffer) = Self::create_drag_icon_buffer(&mut current._pool, icon) else {
            return;
        };
        if buffer.attach_to(&current.surface).is_err() {
            return;
        }
        current.surface.damage_buffer(0, 0, width, height);
        current.surface.commit();
        let _old_buffer = std::mem::replace(&mut current._buffer, buffer);
    }

    fn clear_drag_icon(&mut self) {
        if let Some(icon) = self.drag_icon.take() {
            icon.surface.destroy();
        }
    }

    fn publish_clipboard(&mut self, payload: PreparedClipboard) -> Result<(), String> {
        let seat = self
            .latest_seat
            .clone()
            .ok_or_else(|| "Wayland clipboard needs an active keyboard or pointer seat".to_string())?;
        self.publish_clipboard_on_seat(payload, seat, None)
    }

    fn publish_clipboard_on_seat(
        &mut self,
        payload: PreparedClipboard,
        seat_id: ObjectId,
        input_serial: Option<u32>,
    ) -> Result<(), String> {
        let seat =
            self.seats.get(&seat_id).ok_or_else(|| "Wayland clipboard seat is no longer available".to_string())?;
        let device = seat.device.as_ref().ok_or_else(|| "Wayland clipboard data device is unavailable".to_string())?;
        let serial = input_serial.unwrap_or(seat.serial);
        if serial == 0 {
            return Err("Wayland clipboard needs a recent keyboard or pointer action".to_string());
        }
        let PreparedClipboard { payload, uri_list, gnome, text } = payload;
        let source = self
            .manager
            .create_copy_paste_source(&self.queue_handle, [CLIPBOARD_MIME_GNOME, MIME, MIME_TEXT_UTF8, MIME_TEXT]);
        source.set_selection(device, serial);
        self.external_clipboard_read = None;
        let owner = (self.next_clipboard_owner & 0x7fff_ffff).max(1);
        self.next_clipboard_owner = (owner.wrapping_add(1) & 0x7fff_ffff).max(1);
        self.owned_clipboard =
            Some(OwnedClipboard { source, payload, uri_list, gnome, text, owner, seat: seat_id, serial });
        Ok(())
    }

    fn has_input_serial(&self) -> bool {
        self.latest_seat
            .as_ref()
            .and_then(|id| self.seats.get(id))
            .is_some_and(|seat| seat.serial != 0 && seat.device.is_some())
    }

    fn record_input(&mut self, seat_id: ObjectId, serial: u32) {
        if let Some(seat) = self.seats.get_mut(&seat_id) {
            seat.serial = serial;
            self.latest_seat = Some(seat_id);
            if let Some(pending) = self.pending_clipboard_publish.take() {
                let _ = pending.reply.send(self.publish_clipboard(pending.payload));
            }
        }
    }

    fn replace_clipboard_if_owner(&mut self, owner: u32, payload: Option<PreparedClipboard>) -> Result<bool, String> {
        let current_owned = self
            .owned_clipboard
            .as_ref()
            .filter(|owned| owned.owner == owner)
            .map(|owned| (owned.seat.clone(), owned.serial));
        let current_external = self
            .external_clipboard_read
            .as_ref()
            .filter(|external| {
                external.owner == owner
                    && self
                        .seats
                        .get(&external.seat)
                        .and_then(|seat| seat.device.as_ref())
                        .and_then(|device| device.data().selection_offer())
                        .is_some_and(|offer| offer == external.offer)
            })
            .map(|external| (external.seat.clone(), external.serial));
        let Some((seat, serial)) = current_owned.or(current_external) else {
            return Ok(false);
        };
        if let Some(payload) = payload {
            self.publish_clipboard_on_seat(payload, seat, Some(serial))?;
        } else {
            self.clear_clipboard_if_owner(owner);
        }
        Ok(true)
    }

    fn clear_clipboard_if_owner(&mut self, owner: u32) {
        let Some(owned) = self.owned_clipboard.as_ref().filter(|clipboard| clipboard.owner == owner) else {
            if let Some(external) = self.external_clipboard_read.as_ref().filter(|selection| selection.owner == owner) {
                let seat_id = external.seat.clone();
                let offer = external.offer.clone();
                let fallback_serial = external.serial;
                if let Some(seat) = self.seats.get(&seat_id) {
                    if let Some(device) = seat.device.as_ref() {
                        let still_current = device.data().selection_offer().is_some_and(|current| current == offer);
                        if still_current {
                            device.unset_selection(fallback_serial);
                        }
                    }
                }
                self.external_clipboard_read = None;
            }
            return;
        };
        let seat_id = owned.seat.clone();
        let fallback_serial = owned.serial;
        if let Some(seat) = self.seats.get(&seat_id) {
            if let Some(device) = seat.device.as_ref() {
                device.unset_selection(fallback_serial);
            }
        }
        self.owned_clipboard = None;
    }

    fn request_clipboard(&mut self, reply: SyncSender<Result<FileClipboardRead, String>>) {
        self.clipboard_read.take();
        if let Some(owned) = self.owned_clipboard.as_ref() {
            let _ = reply.send(Ok(FileClipboardRead { payload: owned.payload.clone(), owner: owned.owner }));
            return;
        }
        self.external_clipboard_read = None;
        let selected = self
            .latest_seat
            .as_ref()
            .and_then(|id| {
                self.seats.get(id).and_then(|seat| {
                    seat.device.as_ref()?.data().selection_offer().map(|offer| (id.clone(), seat.serial, offer))
                })
            })
            .or_else(|| {
                self.seats.iter().find_map(|(id, seat)| {
                    seat.device.as_ref()?.data().selection_offer().map(|offer| (id.clone(), seat.serial, offer))
                })
            });
        let Some((seat_id, serial, selection)) = selected else {
            let _ = reply.send(Err("Clipboard is empty".to_string()));
            return;
        };
        let mime = selection.with_mime_types(|types| {
            if types.iter().any(|kind| kind == CLIPBOARD_MIME_GNOME) {
                Some(CLIPBOARD_MIME_GNOME.to_string())
            } else if types.iter().any(|kind| kind == MIME) {
                Some(MIME.to_string())
            } else {
                None
            }
        });
        let Some(mime) = mime else {
            let _ = reply.send(Err("Clipboard does not contain file paths".to_string()));
            return;
        };
        let owner = self.next_external_owner | 0x8000_0000;
        self.next_external_owner = owner.wrapping_add(1) | 0x8000_0000;
        self.external_clipboard_read =
            Some(ExternalClipboardRead { owner, seat: seat_id, offer: selection.clone(), serial });
        let pipe = match selection.receive(mime.clone()) {
            Ok(pipe) => pipe,
            Err(error) => {
                let _ = reply.send(Err(format!("Could not read file clipboard: {error}")));
                return;
            }
        };
        let completion = reply.clone();
        match self.incoming_transfers.receive(pipe, CLIPBOARD_BYTES_LIMIT, CLIPBOARD_READ_TIMEOUT, move |result| {
            let result = result
                .map_err(|error| format!("Could not read file clipboard: {error}"))
                .and_then(|data| decode_clipboard(&data, &mime, owner));
            let _ = completion.send(result);
        }) {
            Ok(read) => self.clipboard_read = Some(read),
            Err(error) => {
                let _ = reply.send(Err(format!("Could not start file clipboard read: {error}")));
            }
        }
    }

    fn clipboard_ownership_lost(&mut self, source: &WlDataSource) {
        if self.owned_clipboard.as_ref().is_some_and(|clipboard| clipboard.source.inner() == source) {
            self.owned_clipboard = None;
            let _ = self.clipboard_events.send(ClipboardEvent::OwnershipLost);
            (self.wake)();
        }
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        queue_handle: &QueueHandle<Self>,
        wl_seat: WlSeat,
        capability: Capability,
    ) {
        let seat_id = wl_seat.id();
        let seat = self.seats.entry(seat_id.clone()).or_default();
        match capability {
            Capability::Pointer => {
                seat.pointer = self.seat_state.get_pointer(queue_handle, &wl_seat).ok();
            }
            Capability::Keyboard => {
                seat.keyboard = Some(wl_seat.get_keyboard(queue_handle, KeyboardSeat { seat: seat_id.clone() }));
            }
            _ => return,
        }
        if seat.device.is_none() {
            seat.device = Some(self.manager.get_data_device(queue_handle, &wl_seat));
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, wl_seat: WlSeat, capability: Capability) {
        if let Some(seat) = self.seats.get_mut(&wl_seat.id()) {
            match capability {
                Capability::Pointer => {
                    if let Some(pointer) = seat.pointer.take() {
                        if pointer.version() >= 3 {
                            pointer.release();
                        }
                    }
                }
                Capability::Keyboard => {
                    if let Some(keyboard) = seat.keyboard.take() {
                        if keyboard.version() >= 3 {
                            keyboard.release();
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, wl_seat: WlSeat) {
        self.seats.remove(&wl_seat.id());
    }
}

impl PointerHandler for State {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, pointer: &WlPointer, events: &[PointerEvent]) {
        let Some(id) = pointer.data::<PointerData>().map(|data| data.seat().id()) else {
            return;
        };
        for event in events {
            match &event.kind {
                PointerEventKind::Enter { .. } if event.surface == self.surface => {
                    if let Some(seat) = self.seats.get_mut(&id) {
                        seat.pointer_inside_surface = true;
                        seat.pointer_surface_known = true;
                        seat.pointer_position = Some(event.position);
                    }
                }
                PointerEventKind::Leave { .. } if event.surface == self.surface => {
                    if let Some(seat) = self.seats.get_mut(&id) {
                        seat.pointer_inside_surface = false;
                        seat.pointer_surface_known = true;
                        seat.pointer_position = Some(event.position);
                    }
                    self.start_armed_drag_if_outside();
                }
                PointerEventKind::Press { button, serial, .. } if event.surface == self.surface => {
                    self.record_input(id.clone(), *serial);
                    if let Some(seat) = self.seats.get_mut(&id) {
                        seat.pointer_inside_surface = true;
                        seat.pointer_surface_known = true;
                        seat.pointer_position = Some(event.position);
                        if *button == BTN_LEFT {
                            seat.primary_down = true;
                            seat.drag_serial = *serial;
                        }
                    }
                }
                PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                    if let Some(seat) = self.seats.get_mut(&id) {
                        seat.primary_down = false;
                    }
                    self.pending_drag = None;
                    self.preparing_drag = None;
                }
                PointerEventKind::Motion { .. } if event.surface == self.surface => {
                    if let Some(seat) = self.seats.get_mut(&id) {
                        seat.pointer_position = Some(event.position);
                    }
                    self.start_armed_drag_if_outside();
                }
                _ => {}
            }
        }
    }
}

struct KeyboardSeat {
    seat: ObjectId,
}

impl Dispatch<WlKeyboard, KeyboardSeat> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        data: &KeyboardSeat,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key { serial, state: key_state, .. } = event {
            if matches!(key_state, WEnum::Value(wl_keyboard::KeyState::Pressed)) {
                state.record_input(data.seat.clone(), serial);
            }
        }
    }
}

impl CompositorHandler for State {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: i32) {}

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: sctk::reexports::client::protocol::wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {}

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        self.shm.as_mut().expect("wl_shm was bound")
    }
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl DataDeviceHandler for State {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        device: &WlDataDevice,
        x: f64,
        y: f64,
        surface: &WlSurface,
    ) {
        self.hovering = false;
        self.hover_generation = self.hover_generation.wrapping_add(1).max(1);
        self.hover_preview_requested = None;
        self.hover_preview_read.take();
        self.action = DndAction::None;
        self.hover_offer = None;
        if *surface != self.surface {
            return;
        }
        let Some(offer) = self.offer(device) else {
            return;
        };
        if !offer.with_mime_types(|types| types.iter().any(|mime| mime == MIME)) {
            offer.accept_mime_type(offer.serial, None);
            return;
        }
        offer.accept_mime_type(offer.serial, Some(MIME.into()));
        let (actions, preferred) =
            incoming_actions(self.incoming_move_allowed, self.incoming_preferred_action, self.drag.is_some());
        offer.set_actions(actions, preferred);
        self.hover_offer = Some(offer.clone());
        self.hovering = true;
        self.emit(DndEvent::Hovered { x: x as f32, y: y as f32 });
        self.request_hover_preview(&offer);
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        self.hover_generation = self.hover_generation.wrapping_add(1).max(1);
        self.hover_preview_requested = None;
        self.hover_preview_read.take();
        self.hover_offer = None;
        self.action = DndAction::None;
        if std::mem::take(&mut self.hovering) {
            self.emit(DndEvent::Left);
        }
    }

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, device: &WlDataDevice, x: f64, y: f64) {
        if self.hovering {
            self.emit(DndEvent::Hovered { x: x as f32, y: y as f32 });
            if self.hover_preview_requested != Some(self.hover_generation) {
                if let Some(offer) = self.offer(device) {
                    self.request_hover_preview(&offer);
                }
            }
        }
    }

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, device: &WlDataDevice) {
        self.hover_generation = self.hover_generation.wrapping_add(1).max(1);
        self.hover_preview_requested = None;
        self.hover_preview_read.take();
        if !std::mem::take(&mut self.hovering) {
            return;
        }
        // The pointer gesture has ended even if the file sender is slow.
        // Stop hover feedback now; Dropped retains its original coordinates.
        self.emit(DndEvent::Left);
        let Some(offer) = self.offer(device) else {
            return;
        };
        let selected_action = self.action;
        self.action = DndAction::None;
        self.hover_offer = None;
        if let Some(previous) = self.dropped.take() {
            previous.offer.destroy();
        }
        let pipe = match offer.receive(MIME.into()) {
            Ok(pipe) => pipe,
            Err(error) => {
                offer.destroy();
                self.emit(DndEvent::DropFailed { reason: format!("Could not request the file list: {error}") });
                return;
            }
        };
        let (x, y) = (offer.x, offer.y);
        let id = self.hover_generation;
        let replies = self.replies.clone();
        // The source writes after this queue flushes, and it may be this very
        // worker when a drag returns to its own window, so never read here.
        match self.incoming_transfers.receive(pipe, MAX_LIST_BYTES, DROP_READ_TIMEOUT, move |result| {
            let _ = replies.send(Command::Received {
                id,
                x,
                y,
                result: result.map_err(|error| error.to_string()),
                selected_action,
            });
        }) {
            Ok(read) => self.dropped = Some(IncomingDrop { id, offer, _read: read }),
            Err(error) => {
                offer.destroy();
                self.emit(DndEvent::DropFailed { reason: format!("Could not start file list read: {error}") });
            }
        }
    }
}

fn decode_clipboard(data: &[u8], mime: &str, owner: u32) -> Result<FileClipboardRead, String> {
    if data.is_empty() || data.len() > CLIPBOARD_BYTES_LIMIT {
        return Err("Clipboard file list is empty or exceeds the supported size".to_string());
    }
    let (mode, uri_data) = if mime == CLIPBOARD_MIME_GNOME {
        let newline =
            data.iter().position(|byte| *byte == b'\n').ok_or_else(|| "Malformed GNOME file clipboard".to_string())?;
        let action = data[..newline].strip_suffix(b"\r").unwrap_or(&data[..newline]);
        let mode = match action {
            b"copy" => FileClipboardMode::Copy,
            b"cut" => FileClipboardMode::Cut,
            _ => return Err("Unsupported GNOME file clipboard action".to_string()),
        };
        (mode, &data[newline + 1..])
    } else if mime == MIME {
        (FileClipboardMode::Copy, data)
    } else {
        return Err("Clipboard does not contain file paths".to_string());
    };

    let paths = crate::uri_list::decode_local_files(uri_data)?;
    Ok(FileClipboardRead { payload: FileClipboardPayload { mode, paths }, owner })
}

impl DataOfferHandler for State {
    fn source_actions(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}

    fn selected_action(&mut self, _: &Connection, _: &QueueHandle<Self>, offer: &mut DragOffer, action: DndAction) {
        if self.hover_offer.as_ref().is_some_and(|current| current.inner() == offer.inner()) {
            self.action = action;
            self.emit(DndEvent::IncomingAction {
                action: match action {
                    DndAction::Copy => Some(crate::DropAction::Copy),
                    DndAction::Move => Some(crate::DropAction::Move),
                    DndAction::Ask => Some(crate::DropAction::Ask),
                    _ => None,
                },
            });
        }
    }
}

impl DataSourceHandler for State {
    fn accept_mime(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource, mime: Option<String>) {
        if self.drag.as_ref().is_some_and(|drag| drag.source.inner() == source) {
            self.drag_transfers.accept(mime.as_deref());
        }
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        mime: String,
        pipe: WritePipe,
    ) {
        let data = if let Some(drag) = self.drag.as_ref().filter(|drag| drag.source.inner() == source) {
            match mime.as_str() {
                MIME => Some(drag.uri_list.clone()),
                MIME_TEXT_UTF8 | MIME_TEXT => Some(drag.text.clone()),
                MIME_PORTAL_FILE_TRANSFER => drag.portal_transfer.clone(),
                _ => None,
            }
        } else {
            self.owned_clipboard.as_ref().filter(|clipboard| clipboard.source.inner() == source).and_then(|clipboard| {
                match mime.as_str() {
                    CLIPBOARD_MIME_GNOME => Some(clipboard.gnome.clone()),
                    MIME => Some(clipboard.uri_list.clone()),
                    MIME_TEXT_UTF8 | MIME_TEXT => Some(clipboard.text.clone()),
                    _ => None,
                }
            })
        };
        if let Some(data) = data {
            let owned: std::os::fd::OwnedFd = pipe.into();
            let receipt = self.outgoing_transfers.send(owned.into(), data).ok();
            if self.drag.as_ref().is_some_and(|drag| drag.source.inner() == source) {
                self.drag_transfers.record(&mime, receipt);
            }
        }
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        self.end_drag(source, false);
        self.clipboard_ownership_lost(source);
    }

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        self.end_drag(source, true);
    }

    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource, action: DndAction) {
        if self.drag.as_ref().is_some_and(|drag| drag.source.inner() == source) {
            self.drag_action = action;
        }
    }
}

impl State {
    fn end_drag(&mut self, source: &WlDataSource, completed: bool) {
        if self.drag.as_ref().is_some_and(|drag| drag.source.inner() == source) {
            let moved_paths = if completed && self.drag_action == DndAction::Move && self.drag_transfers.can_move() {
                self.drag.take().map(|drag| drag.paths.as_ref().clone()).unwrap_or_default()
            } else {
                self.drag = None;
                Vec::new()
            };
            self.drag_action = DndAction::None;
            self.drag_transfers = crate::pipe_transfer::DragTransfers::default();
            self.clear_drag_icon();
            self.emit(DndEvent::DragEnded { moved_paths });
        }
    }
}

impl ProvidesRegistryState for State {
    registry_handlers![OutputState, SeatState];

    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
}

delegate_seat!(State);
delegate_compositor!(State);
delegate_output!(State);
delegate_shm!(State);
delegate_pointer!(State);
delegate_data_device!(State);
delegate_registry!(State);

#[cfg(test)]
mod clipboard_tests {
    use super::*;

    #[test]
    fn clipboard_preserves_full_operation_sized_selections_and_rejects_corrupt_tails() {
        let paths = (0..crate::FILE_TRANSFER_PATH_LIMIT)
            .map(|index| PathBuf::from(format!("/tmp/native/{index:05}-夏 file.txt")))
            .collect::<Vec<_>>();
        for mode in [FileClipboardMode::Copy, FileClipboardMode::Cut] {
            let prepared = PreparedClipboard::new(FileClipboardPayload { mode, paths: paths.clone() }).unwrap();
            assert!(prepared.gnome.len() > 128 * 1024);
            let decoded = decode_clipboard(&prepared.gnome, CLIPBOARD_MIME_GNOME, 9).unwrap();
            assert_eq!(decoded.payload.mode, mode);
            assert_eq!(decoded.payload.paths, paths);
            assert_eq!(decoded.owner, 9);
            let decoded = decode_clipboard(&prepared.uri_list, MIME, 9).unwrap();
            assert_eq!(decoded.payload.mode, FileClipboardMode::Copy);
            assert_eq!(decoded.payload.paths, paths);
            for tail in [
                b"\nnot-a-file".as_slice(),
                b"\nfile:///tmp/%",
                b"\nfile:///tmp/%00",
                b"\nfile://remote/path",
                b"\nfile:///tmp/one-extra",
            ] {
                let mut bytes = prepared.gnome.as_ref().clone();
                bytes.extend_from_slice(tail);
                assert!(decode_clipboard(&bytes, CLIPBOARD_MIME_GNOME, 9).is_err());
            }
        }
        let mut too_many = paths;
        too_many.push(PathBuf::from("/tmp/one-extra"));
        assert!(
            PreparedClipboard::new(FileClipboardPayload { mode: FileClipboardMode::Copy, paths: too_many }).is_err()
        );
    }

    #[test]
    fn clipboard_checks_the_complete_format_size_before_publishing() {
        let path = PathBuf::from(format!("/{}", "x".repeat(CLIPBOARD_BYTES_LIMIT - 13)));
        let prepared =
            PreparedClipboard::new(FileClipboardPayload { mode: FileClipboardMode::Copy, paths: vec![path] }).unwrap();
        assert_eq!(prepared.gnome.len(), CLIPBOARD_BYTES_LIMIT);
        assert_eq!(decode_clipboard(&prepared.gnome, CLIPBOARD_MIME_GNOME, 1).unwrap().payload.paths.len(), 1);
        let too_large = PathBuf::from(format!("/{}", "x".repeat(CLIPBOARD_BYTES_LIMIT - 12)));
        assert!(PreparedClipboard::new(FileClipboardPayload { mode: FileClipboardMode::Copy, paths: vec![too_large] })
            .is_err());
    }

    #[test]
    fn ask_completion_uses_only_a_supported_final_action() {
        use crate::{DropAction, DropActions, DropCompletion};
        for allow_copy in [false, true] {
            for allow_move in [false, true] {
                let actions = DropActions { allow_copy, allow_move };
                assert_eq!(
                    completion_action(DropAction::Ask, actions, Some(DropCompletion::Copy)),
                    allow_copy.then_some(DndAction::Copy)
                );
                assert_eq!(
                    completion_action(DropAction::Ask, actions, Some(DropCompletion::Move)),
                    allow_move.then_some(DndAction::Move)
                );
                assert_eq!(completion_action(DropAction::Ask, actions, None), None);
            }
        }
    }

    #[test]
    fn a_fixed_drop_cannot_finish_with_the_opposite_action() {
        use crate::{DropAction, DropCompletion};
        assert_eq!(completion_action(DropAction::Move, Default::default(), Some(DropCompletion::Copy)), None);
        assert_eq!(completion_action(DropAction::Copy, Default::default(), Some(DropCompletion::Move)), None);
        assert_eq!(
            completion_action(DropAction::Move, Default::default(), Some(DropCompletion::Move)),
            Some(DndAction::Move)
        );
        assert_eq!(completion_action(DropAction::Move, Default::default(), None), None);
    }

    #[test]
    fn incoming_move_preference_requires_a_valid_destination_and_external_source() {
        for preferred in [crate::DropAction::Copy, crate::DropAction::Move, crate::DropAction::Ask] {
            for (allowed, own_drag) in [(false, false), (false, true), (true, true)] {
                assert_eq!(incoming_actions(allowed, preferred, own_drag), (DndAction::Copy, DndAction::Copy));
            }
            let (actions, chosen) = incoming_actions(true, preferred, false);
            assert_eq!(actions, DndAction::Copy | DndAction::Move | DndAction::Ask);
            assert_eq!(
                chosen,
                match preferred {
                    crate::DropAction::Copy => DndAction::Copy,
                    crate::DropAction::Move => DndAction::Move,
                    crate::DropAction::Ask => DndAction::Ask,
                }
            );
            // A preferred default must not force a source that only offers the other action.
            assert_eq!(actions & DndAction::Copy, DndAction::Copy);
            assert_eq!(actions & DndAction::Move, DndAction::Move);
        }
    }

    #[test]
    fn gnome_file_clipboard_has_lf_separators_and_no_empty_lines() {
        let uris = b"file:///tmp/one%20file\r\nfile:///tmp/%E5%A4%8F.txt\r\n";
        for (mode, expected) in [
            (FileClipboardMode::Copy, b"copy\nfile:///tmp/one%20file\nfile:///tmp/%E5%A4%8F.txt".as_slice()),
            (FileClipboardMode::Cut, b"cut\nfile:///tmp/one%20file\nfile:///tmp/%E5%A4%8F.txt".as_slice()),
        ] {
            let encoded = encode_gnome_clipboard(mode, uris);
            assert_eq!(encoded, expected);
            assert!(encoded.split(|byte| *byte == b'\n').all(|line| !line.is_empty()));
            let read = decode_clipboard(&encoded, CLIPBOARD_MIME_GNOME, 1).unwrap();
            assert_eq!(read.payload.mode, mode);
            assert_eq!(read.payload.paths, vec![PathBuf::from("/tmp/one file"), PathBuf::from("/tmp/夏.txt")]);
        }
    }
}

#[cfg(test)]
mod incoming_drop_tests {
    use super::*;

    #[test]
    fn a_copy_only_file_import_accepts_a_drop_when_the_compositor_reports_no_action() {
        assert_eq!(resolved_incoming_drop_action(DndAction::None, true), Some(DndAction::Copy));
        assert_eq!(resolved_incoming_drop_action(DndAction::None, false), None);
        assert_eq!(resolved_incoming_drop_action(DndAction::Move, true), Some(DndAction::Move));
    }
}
