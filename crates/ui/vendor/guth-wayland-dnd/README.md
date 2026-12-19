# guth-wayland-dnd

Version 0.3.1 supports 20,000 paths and 16 MiB per format for clipboard and drag
transfers, exported as `FILE_TRANSFER_PATH_LIMIT` and
`FILE_TRANSFER_BYTES_LIMIT`. Clipboard formats prepare on the publishing caller
before locking the worker; use a background caller for synchronous publication.
Drag encoding uses one lazy worker and one queued job per window, retaining
current icon/portal updates while discarding obsolete or canceled results.
Clipboard reads use the complete URI-list decoder and reject malformed tails.

Version 0.3 adds `DropAction::Ask`, source capabilities on incoming drops, and
`DropCompletion` for completing a chosen action. Update exhaustive matches on
`DropAction` and `DndEvent::Dropped` fields when upgrading from 0.2. Match events
with a fallback arm; new event variants can be added in compatible releases.

A small Wayland data-device bridge used by Guth for native-window file drag and
drop and desktop file clipboard access. Outgoing drags offer `text/uri-list`
and UTF-8 `text/plain` paths for text-oriented targets. Host applications can
also provide an optional `application/vnd.portal.filetransfer` key for
sandboxed targets; this crate does not make portal calls. Drags can include a
compositor icon and advertise Copy/Move/Ask actions. Call
`set_outgoing_drag_action` before startup to restrict an explicit Copy or Move
gesture. URI lists are capped at 20,000 paths and 16 MiB; rejected starts report
a reason to the host. Accepted Move paths are reported after destination
confirmation and complete delivery of the selected file format. The receiving
file manager performs the filesystem move; the source host refreshes its view
without deleting those paths a second time. Clipboard selections publish
GNOME's copy/cut file format, `text/uri-list`, and UTF-8 plain-text paths.
Clipboard reads retain a token for safely clearing a selection after a
successful cut. GNOME copied-files payloads use
LF separators without an empty final line. `replace_clipboard_if_owner` can
publish the remaining cut files or clear a completed cut while checking the
previously read selection token. It retains that selection's seat and original
input serial so a delayed completion does not borrow a later Copy action's
serial.

Call `arm_drag` for file-manager gestures that should remain internal until the
pointer crosses the window bounds. Pass the window's logical size; the bridge
starts on out-of-bounds surface-local motion or a surface-leave event, using the
original press serial. `start_drag` remains available for callers that need to
start a native drag immediately.

For incoming file drags, the bridge requests a bounded `text/uri-list` preview
while the pointer is over the window. It reports a shared, complete path list,
the first local path, and item count. Directory type may be unknown; resolve
filesystem metadata away from the protocol thread. Hosts can use
`set_incoming_drop_policy` to prefer Copy, Move, or Ask while preserving supported
actions at regular destinations. `IncomingAction` reports the compositor's
actual choice, including source restrictions and compositor user overrides.
Move and Ask offers stay pending until the host finishes the filesystem work.
For Ask, offer only the choices in `Dropped.actions`, then call
`complete_drop_with_action(id, Some(DropCompletion::Copy))` or `Move` after the
entire chosen operation succeeds. Link creation uses Copy completion and retains
the source. Pass `None` on cancellation, errors, or partial results. The bridge
selects the final action before finishing Ask; Ask itself is never final.
`complete_drop(id, bool)` remains available for existing Move-only callers.
Rejected, canceled, and partial transfers are not acknowledged as complete. The
armed selection stays reference-counted through the protocol source; path
objects are copied only when reporting an accepted Move to the host.
Preview and drop reads run off the protocol thread. Previews have a 750 ms
deadline and the same 20,000-path/16 MiB list limit as drops. They use a separate
bounded read pool, so a slow preview cannot occupy the clipboard/drop pool.
Leaving, releasing, or starting another drag cancels the preview, and outdated
replies are discarded. Preview reads perform no filesystem metadata queries.

Clipboard and completed-drop reads use a bounded worker pool, with at most eight
active reads and 32 MiB of reserved file-list data. Clipboard senders have two
seconds to finish; drop senders have five. A newer clipboard read or drop cancels
its predecessor, and worker shutdown cancels all remaining reads. Only complete
lists are accepted. A late reply belongs to its original drop and cannot finish
a newer offer. Failed drops emit `DndEvent::DropFailed` so hosts can explain the
failure without disabling native transfers.

Outgoing drag and clipboard writes also run off the protocol thread. A slow
receiver cannot stop pointer events, clipboard commands, or worker shutdown.
The sender allows eight active writes, at most 32 MiB of retained payloads,
and five seconds per write. URI, text, and portal data are shared rather than
copied for each request. An accepted Move additionally requires the selected
file URI list or portal key to have been sent completely; path-text drops and
failed or unfinished writes do not report moved paths.

If the compositor lacks the required data-device protocol or the worker loses
its Wayland connection, the bridge emits `DndEvent::WorkerUnavailable` with a
reason so the host can stop advertising native file transfer.

The bridge uses Smithay Client Toolkit 0.19, matching winit 0.30. Keep the
window, clipboard, and drag bridge on the same toolkit generation when sharing
a Wayland display and surface. Guth also pins smithay-clipboard to 0.7.2;
0.7.3 introduces a second toolkit generation that can leave shared output
metadata incompatible with winit's monitor queries.

The protocol implementation is adapted from
[`limn-dnd` 0.1.43](https://crates.io/crates/limn-dnd), Copyright 2026 Niiihuel,
and is distributed under the MIT license included here. Guth's adaptation
connects negotiated actions to Guth's app lifecycle.
