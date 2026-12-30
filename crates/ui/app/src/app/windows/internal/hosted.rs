// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Composition and input for linked editors that implement the shared editor interface.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::{Rc, Weak};

use haze_sampler::editor as sampler;
use session::plugins::inline_editor as api;
use ui::{Canvas, Rect};

use crate::app::{InlineInput, WinState};

mod raster;

type EditorScratch = RefCell<Option<(Canvas, Vec<u32>)>>;

thread_local! {
    // Legacy editors paint in local coordinates. Share one high-water canvas across all
    // open editors without retaining it after the last editor closes.
    static SCRATCH: RefCell<Weak<EditorScratch>> = const { RefCell::new(Weak::new()) };
}

fn shared_editor_scratch() -> Rc<EditorScratch> {
    SCRATCH.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(scratch) = slot.upgrade() {
            return scratch;
        }
        let scratch = Rc::new(RefCell::new(None));
        *slot = Rc::downgrade(&scratch);
        scratch
    })
}

/// Translate host key events without changing the established shortcut keys.
/// A text field receives original Unicode characters, including their case.
fn hosted_editor_keys(
    key: &crate::keys::Key,
    ctrl: bool,
    alt: bool,
    text_input: bool,
) -> Option<Vec<api::EditorKey>> {
    use crate::keys::{Key, NamedKey};
    use api::EditorKey as K;
    let key = match key {
        Key::Character(s) if text_input && !ctrl && !alt => {
            if s.is_empty() || s.chars().any(char::is_control) {
                return None;
            }
            return Some(s.chars().map(K::Char).collect());
        }
        Key::Character(s) => {
            let mut chars = s.chars();
            let c = chars.next().filter(char::is_ascii_alphanumeric)?;
            if chars.next().is_some() {
                return None;
            }
            K::Char(c.to_ascii_uppercase())
        }
        Key::Named(k) => match k {
            NamedKey::Enter => K::Char('\n'),
            NamedKey::Backspace => K::Char('\u{8}'),
            NamedKey::Space => K::Space,
            NamedKey::Delete => K::Delete,
            NamedKey::Insert => K::Insert,
            NamedKey::ArrowLeft => K::Left,
            NamedKey::ArrowRight => K::Right,
            NamedKey::ArrowUp => K::Up,
            NamedKey::ArrowDown => K::Down,
            NamedKey::PageUp => K::PageUp,
            NamedKey::PageDown => K::PageDown,
            NamedKey::Home => K::Home,
            NamedKey::End => K::End,
            NamedKey::F2 => K::F2,
            NamedKey::Escape => K::Escape,
            _ => return None,
        },
        _ => return None,
    };
    Some(vec![key])
}

fn with_editor_scratch(
    scratch: &EditorScratch,
    w: u32,
    h: u32,
    draw: impl FnOnce(&mut Canvas, &mut [u32]),
) {
    let Some(len) = (w as usize).checked_mul(h as usize) else {
        return;
    };
    let mut slot = scratch.borrow_mut();
    if slot.is_none() {
        let Ok(canvas) = Canvas::new(w, h, 1.0) else {
            return;
        };
        *slot = Some((canvas, Vec::new()));
    }
    let (canvas, pixels) = slot.as_mut().unwrap();
    let (cw, ch) = (canvas.pixmap.width(), canvas.pixmap.height());
    if cw < w || ch < h {
        canvas.resize(cw.max(w), ch.max(h), 1.0);
    }
    if canvas.pixmap.width() < w || canvas.pixmap.height() < h {
        return;
    }
    if len > pixels.len() && pixels.try_reserve(len - pixels.len()).is_err() {
        return;
    }
    pixels.resize(len, 0);
    draw(canvas, pixels);
}

pub(crate) enum InlineEditor {
    Sampler(Box<super::plugin::InlineSampler>),
    Plugin(Box<HostedEditor>),
}

impl InlineEditor {
    /// Refresh host-owned controls after automation or another editor changes a parameter.
    pub(crate) fn sync_host_parameters(&mut self, list: &session::params::List) -> bool {
        let Self::Plugin(editor) = self else {
            return false;
        };
        if !editor.view.wants_parameter_sync()
            || !editor.gestures.is_empty()
            || editor.values == list.values
        {
            return false;
        }
        editor.values.clone_from(&list.values);
        for (&id, &value) in &editor.values {
            editor.view.sync_parameter(id, value);
        }
        true
    }

    pub(crate) fn sampler_editor(
        params: std::sync::Arc<haze_sampler::params::SamplerParams>,
        shared: std::sync::Arc<haze_sampler::Shared>,
        offset: f32,
    ) -> Self {
        Self::Sampler(Box::new(super::plugin::InlineSampler::new(
            params, shared, offset,
        )))
    }

    pub(crate) fn plugin_editor(
        factory: &api::EditorFactory,
        hosted: &session::plugins::Hosted,
        offset: f32,
    ) -> Self {
        Self::Plugin(Box::new(HostedEditor::new(factory, hosted, offset)))
    }

    pub(crate) fn window(&self) -> &Cell<WinState> {
        match self {
            Self::Sampler(e) => &e.window,
            Self::Plugin(e) => &e.window,
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        match self {
            Self::Sampler(e) => e.size(),
            Self::Plugin(e) => e.view.size(),
        }
    }

    pub(crate) fn resize_capabilities(&self) -> Option<api::ResizeCapabilities> {
        match self {
            Self::Sampler(_) => None,
            Self::Plugin(e) => e.view.resize_capabilities(),
        }
    }

    pub(crate) fn set_editor_size(&mut self, size: (u32, u32)) -> Option<(u32, u32)> {
        match self {
            Self::Sampler(_) => None,
            Self::Plugin(e) if e.view.resize_capabilities().is_some() => {
                Some(e.view.set_size(size))
            }
            Self::Plugin(_) => None,
        }
    }

    pub(crate) fn needs_paint(&self) -> bool {
        match self {
            Self::Sampler(e) => e.needs_paint(),
            Self::Plugin(e) => {
                e.view.animating()
                    || e.last_revision != Some(e.view.revision())
                    || e.notified_revision != Some(e.view.revision())
            }
        }
    }

    pub(crate) fn animating(&self) -> bool {
        match self {
            Self::Sampler(_) => false,
            Self::Plugin(e) => e.view.animating(),
        }
    }

    pub(crate) fn paint(&mut self, canvas: &mut Canvas, body: Rect, palette: &theme::Palette) {
        match self {
            Self::Sampler(e) => e.paint(canvas, body, palette),
            Self::Plugin(e) => e.paint(canvas, body, palette),
        }
    }

    pub(crate) fn dragging(&self) -> bool {
        match self {
            Self::Sampler(e) => e.dragging(),
            Self::Plugin(e) => e.active(),
        }
    }

    pub(crate) fn locked(&self) -> bool {
        match self {
            Self::Sampler(e) => e.locked(),
            Self::Plugin(e) => e.locked,
        }
    }

    pub(crate) fn sampler(&self) -> Option<&super::plugin::InlineSampler> {
        if let Self::Sampler(e) = self {
            Some(e)
        } else {
            None
        }
    }

    pub(crate) fn sampler_mut(&mut self) -> Option<&mut super::plugin::InlineSampler> {
        if let Self::Sampler(e) = self {
            Some(e)
        } else {
            None
        }
    }

    pub(crate) fn commit_text(s: &mut crate::app::State, row: usize, value: &str) {
        let Some(editor) = s.editor_host.inline(row) else {
            return;
        };
        let mut editor = editor.borrow_mut();
        let Self::Plugin(e) = &mut *editor else {
            return;
        };
        let Some((id, initial)) = e.text_target.take() else {
            return;
        };
        if value == initial {
            return;
        }
        let out = e.input(api::Input::TextNamed {
            id,
            value: value.to_owned(),
        });
        drop(editor);
        if out.iter().any(|o| matches!(o, api::Output::Edited)) {
            edited(s, row);
        }
    }
}

pub(crate) struct HostedEditor {
    window: Cell<WinState>,
    viewport: Rect,
    view: Box<dyn api::Editor>,
    scratch: Rc<EditorScratch>,
    raster: raster::EditorRaster,
    last_revision: Option<u64>,
    notified_revision: Option<u64>,
    locked: bool,
    notes: BTreeSet<u8>,
    values: BTreeMap<u32, f64>,
    gestures: BTreeMap<String, f64>,
    known: Option<Vec<u8>>,
    last_press: Option<(std::time::Instant, (f32, f32))>,
    text_target: Option<(String, String)>,
}

impl HostedEditor {
    fn active(&self) -> bool {
        self.view.capturing() || !self.notes.is_empty() || !self.gestures.is_empty()
    }

    pub(crate) fn new(
        factory: &api::EditorFactory,
        hosted: &session::plugins::Hosted,
        offset: f32,
    ) -> Self {
        let mut view = (factory.0)();
        let (w, h) = view.size();
        let mut values = BTreeMap::new();
        let mut known = None;
        // Linked editors can open without holding the playing instance.
        if let Some(snapshot) = hosted.editor_snapshot() {
            values = snapshot.values;
            known = snapshot.state;
        } else if let Some(p) = hosted.lock_for_state() {
            for i in 0..p.param_count() {
                if let Some(info) = p.param_info(i)
                    && let Some(v) = p.param_value(info.id)
                {
                    values.insert(info.id, v);
                }
            }
            known = p.save_state().filter(|s| s.len() <= 1 << 20);
        }
        for (&id, &value) in &values {
            view.sync_parameter(id, value);
        }
        Self {
            window: Cell::new(WinState {
                rect: Rect::new(
                    240.0 + offset,
                    120.0 + offset,
                    w.max(1) as f32 + 14.0,
                    h.max(1) as f32 + 35.0,
                ),
                maxed: false,
                mini: false,
            }),
            viewport: Rect::default(),
            view,
            scratch: shared_editor_scratch(),
            raster: raster::EditorRaster::default(),
            last_revision: None,
            notified_revision: None,
            locked: false,
            notes: BTreeSet::new(),
            values,
            gestures: BTreeMap::new(),
            known,
            last_press: None,
            text_target: None,
        }
    }

    fn paint(&mut self, canvas: &mut Canvas, body: Rect, palette: &theme::Palette) {
        let (w, h) = self.view.size();
        if w == 0 || h == 0 {
            return;
        }
        let scale = (body.w / w as f32).min(body.h / h as f32).clamp(0.0, 1.0);
        self.viewport = Rect::new(
            body.cx() - w as f32 * scale / 2.0,
            body.y,
            w as f32 * scale,
            h as f32 * scale,
        );
        self.last_revision = Some(self.view.revision());
        if scale <= 0.0 {
            return;
        }
        canvas.push_clip(body);
        canvas.fill_rect(body, palette.window_title);
        if !raster::EditorRaster::supports(w, h) {
            canvas.text(
                ui::Font::new(14),
                body.x + 12.0,
                body.y + 12.0,
                palette.text,
                "Editor size exceeds the display limit",
            );
            canvas.pop_clip();
            return;
        }
        with_editor_scratch(&self.scratch, w, h, |scratch, pixels| {
            scratch.with_viewport(w, h, |scratch| {
                scratch.clear(palette.window_title);
                self.view.paint(scratch, palette);
            });
            scratch.copy_region_to_xrgb_at(
                pixels,
                w as usize,
                (0, 0, w as usize, h as usize),
                (0, 0),
            );
            self.raster.update(w, h, pixels);
            self.raster.draw(canvas, self.viewport);
        });
        canvas.pop_clip();
    }

    fn local(&self, (x, y): (f32, f32)) -> (f32, f32, f32) {
        let (w, _) = self.view.size();
        let k = if self.viewport.w > 0.0 {
            w as f32 / self.viewport.w
        } else {
            1.0
        };
        ((x - self.viewport.x) * k, (y - self.viewport.y) * k, k)
    }

    fn screen(&self, x: f32, y: f32) -> (f32, f32) {
        let (w, _) = self.view.size();
        let k = self.viewport.w / w.max(1) as f32;
        (self.viewport.x + x * k, self.viewport.y + y * k)
    }

    /// Start a gesture from the current host values, including automation changes.
    fn refresh_values(
        &mut self,
        hosted: &session::plugins::Hosted,
        list: Option<&session::params::List>,
    ) {
        if !self.gestures.is_empty() {
            return;
        }
        if hosted.mailbox.is_some()
            && let Some(list) = list
        {
            self.values.clone_from(&list.values);
        } else if let Ok(p) = hosted.plugin.lock() {
            let ids: Vec<_> = self.values.keys().copied().collect();
            for (id, value) in ids.iter().copied().zip(p.param_values(&ids)) {
                if let Some(value) = value {
                    self.values.insert(id, value);
                }
            }
        }
        for (&id, &value) in &self.values {
            self.view.sync_parameter(id, value);
        }
    }

    fn input(&mut self, event: api::Input) -> Vec<api::Output> {
        let old_size = self.view.size();
        let released = matches!(event, api::Input::Up(_) | api::Input::Cancel);
        let mut out = self.view.input(event);
        let new_size = self.view.size();
        if old_size != new_size {
            let mut window = self.window.get();
            if !window.maxed {
                window.rect.w += new_size.0 as f32 - old_size.0 as f32;
                window.rect.h += new_size.1 as f32 - old_size.1 as f32;
                self.window.set(window);
            }
            self.last_revision = None;
        }
        if !out.is_empty() {
            self.last_revision = None;
        }
        for o in &out {
            match o {
                api::Output::Lock => self.locked = true,
                api::Output::Note { key, on: true, .. } => {
                    self.notes.insert(*key);
                }
                api::Output::Note { key, on: false, .. } => {
                    self.notes.remove(key);
                }
                _ => {}
            }
        }
        if released {
            self.locked = false;
        }
        if released {
            out.extend(
                std::mem::take(&mut self.notes)
                    .into_iter()
                    .map(|key| api::Output::Note {
                        key,
                        velocity: 0,
                        on: false,
                    }),
            );
            let ended: BTreeSet<_> = out
                .iter()
                .filter_map(|o| match o {
                    api::Output::Gesture {
                        id,
                        phase: api::Gesture::End,
                    } => Some(id.as_str()),
                    _ => None,
                })
                .collect();
            let pending: Vec<_> = self
                .gestures
                .keys()
                .filter(|id| !ended.contains(id.as_str()))
                .cloned()
                .collect();
            out.extend(pending.into_iter().map(|id| api::Output::Gesture {
                id,
                phase: api::Gesture::End,
            }));
        }
        out
    }

    fn double_click(&mut self, at: (f32, f32)) -> bool {
        let now = std::time::Instant::now();
        let double = self.last_press.is_some_and(|(t, p)| {
            now.duration_since(t).as_millis() < 400
                && (p.0 - at.0).abs() < 4.0
                && (p.1 - at.1).abs() < 4.0
        });
        self.last_press = (!double).then_some((now, at));
        double
    }
}

fn button(btn: sampler::Btn) -> api::Button {
    match btn {
        sampler::Btn::Left => api::Button::Left,
        sampler::Btn::Right => api::Button::Right,
        sampler::Btn::Middle => api::Button::Middle,
    }
}

impl crate::app::App {
    /// Whether the inline hosted editor for `row` accepts dropped audio files.
    pub(crate) fn hosted_accepts_file_drop(&self, row: usize) -> bool {
        let Some(editor) = self.state.editor_host.inline(row) else {
            return false;
        };
        let editor = editor.borrow();
        let InlineEditor::Plugin(plugin) = &*editor else {
            return false;
        };
        plugin.view.accepts_file_drop()
    }

    /// Deliver a dropped file to an editor under the pointer if it accepts files.
    pub(crate) fn hosted_drop_file(&mut self, path: &std::path::Path) -> bool {
        let Some(crate::app::Win::Hosted(row)) =
            self.top_hit(self.mouse.0, self.mouse.1).and_then(|h| h.win)
        else {
            return false;
        };
        let Some(editor) = self.state.editor_host.inline(row) else {
            return false;
        };
        let out = {
            let mut editor = editor.borrow_mut();
            let InlineEditor::Plugin(editor) = &mut *editor else {
                return false;
            };
            if !editor.view.accepts_file_drop() {
                return false;
            }
            editor.input(api::Input::DroppedFile(path.to_owned()))
        };
        self.hosted_outputs(row, out);
        self.damage_rect(self.state.win_area(crate::app::Win::Hosted(row)));
        true
    }

    /// The visible internal editor that owns focus, including editors without keyboard shortcuts.
    fn focused_hosted_window(&self) -> Option<usize> {
        if self.state.surface.is_some()
            || (self.pointer_keyboard_target().is_none() && self.state.no_focus)
            || self.state.menu_open.is_some()
            || self.modal_open()
            || self.state.playlist.edit.is_some()
            || self.state.playlist.popup.is_some()
            || self.state.link_box.is_some()
            || self.state.plugdb.finding
            || self.state.pat_ui.name_box.is_some()
            || self.state.pat_ui.confirm
            || self.state.perf.finding
            || crate::plugin_palette::has_keys(&self.state)
            || self.browser_takes_typing()
            || self.info_editing()
            || self.folder_cell_editing()
            || self.name_editing()
        {
            return None;
        }
        let crate::app::Win::Hosted(row) = self.keyboard_window()? else {
            return None;
        };
        let editor = self.state.editor_host.inline(row)?;
        let editor = editor.borrow();
        let mini = match &*editor {
            InlineEditor::Plugin(editor) => editor.window.get().mini,
            InlineEditor::Sampler(editor) => editor.window.get().mini,
        };
        (!mini).then_some(row)
    }

    /// A focused internal editor can reserve shortcuts without taking keys from other windows.
    pub(crate) fn focused_hosted_keyboard(&self) -> Option<usize> {
        let row = self.focused_hosted_window()?;
        let editor = self.state.editor_host.inline(row)?;
        matches!(&*editor.borrow(), InlineEditor::Plugin(editor) if editor.view.wants_keyboard() || editor.view.text_input_active())
            .then_some(row)
    }

    pub(crate) fn focused_hosted_text(&self) -> bool {
        let Some(row) = self.focused_hosted_window() else {
            return false;
        };
        let Some(editor) = self.state.editor_host.inline(row) else {
            return false;
        };
        matches!(&*editor.borrow(), InlineEditor::Plugin(editor) if editor.view.text_input_active())
    }

    /// Give the workspace its keyboard back while leaving the editor visible.
    pub(crate) fn release_hosted_keyboard(&mut self) -> bool {
        let Some(row) = self.focused_hosted_window() else {
            return false;
        };
        if self.focused_hosted_text() {
            self.hosted_key(
                &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
                false,
                false,
            );
        } else if let Some(editor) = self.state.editor_host.inline(row) {
            let output = match &mut *editor.borrow_mut() {
                InlineEditor::Plugin(editor) => editor.input(api::Input::Cancel),
                InlineEditor::Sampler(_) => Vec::new(),
            };
            self.hosted_outputs(row, output);
            self.cancel_inline_editor(row);
        }
        self.state.no_focus = true;
        self.damage_rect(self.state.win_area(crate::app::Win::Hosted(row)));
        true
    }

    pub(crate) fn hosted_key(&mut self, key: &crate::keys::Key, ctrl: bool, alt: bool) -> bool {
        let Some(row) = self.focused_hosted_keyboard() else {
            return false;
        };
        let Some(editor) = self.state.editor_host.inline(row) else {
            return false;
        };
        let text_input = match &*editor.borrow() {
            InlineEditor::Plugin(editor) => editor.view.text_input_active(),
            InlineEditor::Sampler(_) => false,
        };
        let Some(keys) = hosted_editor_keys(key, ctrl, alt, text_input) else {
            return false;
        };
        let mut out = Vec::new();
        {
            let mut editor = editor.borrow_mut();
            let InlineEditor::Plugin(editor) = &mut *editor else {
                return false;
            };
            let mods = api::Mods {
                ctrl,
                alt,
                shift: self.shift,
            };
            for key in keys {
                out.extend(editor.input(api::Input::Key { key, mods }));
            }
        }
        if out.is_empty() {
            return text_input;
        }
        self.hosted_outputs(row, out);
        self.damage_rect(self.state.win_area(crate::app::Win::Hosted(row)));
        true
    }

    /// Keep non-parameter undo snapshots aligned after a parameter gesture.
    fn hosted_refresh_known(&mut self, row: usize) {
        if self
            .state
            .session
            .plugins
            .hosted
            .get(&row)
            .is_some_and(|h| h.mailbox.is_some())
        {
            if let Some(editor) = self.state.editor_host.inline(row)
                && let InlineEditor::Plugin(editor) = &mut *editor.borrow_mut()
            {
                editor.known = editor.known.as_deref().and_then(|base| {
                    self.state
                        .session
                        .plugins
                        .editor_state_with_values(row, base, &editor.values)
                });
            }
            return;
        }
        let now = self
            .state
            .session
            .plugins
            .state(row)
            .filter(|s| s.len() <= 1 << 20);
        if let Some(editor) = self.state.editor_host.inline(row)
            && let InlineEditor::Plugin(editor) = &mut *editor.borrow_mut()
        {
            editor.known = now;
        }
    }

    /// Deliver background completions once per published revision.
    pub(crate) fn hosted_tick(&mut self, row: usize) {
        let Some(editor) = self.state.editor_host.inline(row) else {
            return;
        };
        let mut editor = editor.borrow_mut();
        let InlineEditor::Plugin(e) = &mut *editor else {
            return;
        };
        let revision = e.view.revision();
        if e.notified_revision == Some(revision) && !e.view.animating() {
            return;
        }
        e.notified_revision = Some(revision);
        let out = e.input(api::Input::Tick);
        drop(editor);
        self.hosted_outputs(row, out);
    }

    pub(crate) fn hosted_file(&mut self, row: usize, id: u32, path: std::path::PathBuf) {
        let Some(editor) = self.state.editor_host.inline(row) else {
            return;
        };
        let mut editor = editor.borrow_mut();
        let InlineEditor::Plugin(e) = &mut *editor else {
            return;
        };
        let out = e.input(api::Input::File { id, path });
        drop(editor);
        self.hosted_outputs(row, out);
        self.damage_rect(self.state.win_area(crate::app::Win::Hosted(row)));
    }

    /// Send pointer events to a linked editor, using its own coordinate system.
    pub(crate) fn hosted_input(&mut self, row: usize, input: Option<InlineInput>) {
        let Some(editor) = self.state.editor_host.inline(row) else {
            return;
        };
        let mut editor = editor.borrow_mut();
        let InlineEditor::Plugin(e) = &mut *editor else {
            return;
        };
        if matches!(input, Some(InlineInput::Down(..) | InlineInput::Wheel(..)))
            && let Some(plugin) = self.state.session.plugins.hosted.get(&row)
        {
            e.refresh_values(plugin, self.state.session.params.lists.get(&row));
        }
        let (x, y, k) = e.local(self.mouse);
        let mods = api::Mods {
            ctrl: self.ctrl,
            shift: self.shift,
            alt: self.alt,
        };
        let event = match input {
            Some(InlineInput::Down(b, double)) => {
                let double = double || (b == sampler::Btn::Left && e.double_click(self.mouse));
                api::Input::Down {
                    x,
                    y,
                    button: button(b),
                    mods,
                    double,
                }
            }
            Some(InlineInput::Move(dx, dy)) => api::Input::Move {
                x,
                y,
                dx: dx * k,
                dy: dy * k,
                mods,
            },
            Some(InlineInput::Up(b)) => api::Input::Up(button(b)),
            Some(InlineInput::Wheel(delta)) => api::Input::Wheel { x, y, delta, mods },
            None => api::Input::Cancel,
        };
        let down = matches!(
            event,
            api::Input::Down {
                button: api::Button::Left,
                ..
            }
        );
        let out = e.input(event);
        let dragging = e.active()
            || out.iter().any(|o| {
                matches!(
                    o,
                    api::Output::Gesture {
                        phase: api::Gesture::Begin,
                        ..
                    } | api::Output::Note { on: true, .. }
                )
            });
        drop(editor);
        if down && dragging {
            self.drag = Some(crate::app::Drag::InlinePlugin {
                row,
                last: self.mouse,
            });
        }
        self.hosted_outputs(row, out);
        self.damage_rect(self.state.win_area(crate::app::Win::Hosted(row)));
    }

    pub(crate) fn hosted_hover(&mut self, row: usize, leave: bool) {
        let Some(editor) = self.state.editor_host.inline(row) else {
            return;
        };
        let mut editor = editor.borrow_mut();
        let InlineEditor::Plugin(e) = &mut *editor else {
            return;
        };
        let (x, y, _) = if leave {
            (-1.0, -1.0, 1.0)
        } else {
            e.local(self.mouse)
        };
        let mods = api::Mods {
            ctrl: self.ctrl,
            shift: self.shift,
            alt: self.alt,
        };
        let revision = e.view.revision();
        let out = e.input(api::Input::Move {
            x,
            y,
            dx: 0.0,
            dy: 0.0,
            mods,
        });
        let repaint = !out.is_empty() || revision != e.view.revision();
        drop(editor);
        self.hosted_outputs(row, out);
        if repaint {
            self.damage_rect(self.state.win_area(crate::app::Win::Hosted(row)));
        }
    }

    pub(crate) fn hosted_pick(&mut self, row: usize, id: u32) {
        let Some(editor) = self.state.editor_host.inline(row) else {
            return;
        };
        let mut editor = editor.borrow_mut();
        let InlineEditor::Plugin(e) = &mut *editor else {
            return;
        };
        if let Some(plugin) = self.state.session.plugins.hosted.get(&row) {
            e.refresh_values(plugin, self.state.session.params.lists.get(&row));
        }
        let out = e.input(api::Input::MenuPick(id));
        drop(editor);
        self.hosted_outputs(row, out);
        self.invalidate();
    }

    fn hosted_outputs(&mut self, row: usize, outputs: Vec<api::Output>) {
        use super::plugin::param_index;
        use api::{Gesture, Output};
        for out in outputs {
            match out {
                Output::Repaint | Output::Lock => {}
                Output::Note { key, velocity, on } => {
                    if on {
                        self.sync_live();
                        self.state.session.live(crate::session::Live::NoteOn {
                            row,
                            key: u16::from(key),
                            velocity,
                            midi: 0,
                        });
                    } else {
                        self.state.session.live(crate::session::Live::NoteOff {
                            row,
                            key: u16::from(key),
                        });
                    }
                }
                Output::Notes(notes) => self.notes_from_plugin(row, &notes),
                Output::Gesture { id, phase } => {
                    let Some(index) = param_index(&self.state, row, &id) else {
                        continue;
                    };
                    let Some(hash) = self
                        .state
                        .session
                        .params
                        .lists
                        .get(&row)
                        .and_then(|l| l.params.get(index))
                        .map(|p| p.id)
                    else {
                        continue;
                    };
                    let mut editor = self.state.editor_host.inline(row).unwrap().borrow_mut();
                    let InlineEditor::Plugin(e) = &mut *editor else {
                        continue;
                    };
                    match phase {
                        Gesture::Begin => {
                            e.gestures
                                .entry(id)
                                .or_insert(*e.values.get(&hash).unwrap_or(&0.0));
                        }
                        Gesture::End => {
                            if let Some(from) = e.gestures.remove(&id) {
                                let to = *e.values.get(&hash).unwrap_or(&from);
                                drop(editor);
                                crate::control_ui::param_set(
                                    &mut self.state,
                                    row,
                                    index,
                                    Some(from),
                                    to,
                                );
                                self.hosted_refresh_known(row);
                            }
                        }
                    }
                }
                Output::Param { id, value } => {
                    if !self.state.session.params.lists.contains_key(&row) {
                        self.params_tick();
                    }
                    let Some(index) = param_index(&self.state, row, &id) else {
                        continue;
                    };
                    let Some(hosted) = self.state.session.plugins.hosted.get(&row) else {
                        continue;
                    };
                    let value = f64::from(value.clamp(0.0, 1.0));
                    let Some(hash) = self
                        .state
                        .session
                        .params
                        .lists
                        .get(&row)
                        .and_then(|l| l.params.get(index))
                        .map(|p| p.id)
                    else {
                        continue;
                    };
                    let queued = self.state.session.transport.playing()
                        && hosted.mailbox.as_ref().is_some_and(|m| m.send(hash, value));
                    let old = if queued {
                        self.state.session.params.lists[&row]
                            .values
                            .get(&hash)
                            .copied()
                            .unwrap_or(value)
                    } else if let Some(old) = hosted.plugin.lock().ok().and_then(|mut p| {
                        let old = p.param_value(hash)?;
                        p.set_param(hash, value).then_some(old)
                    }) {
                        old
                    } else {
                        continue;
                    };
                    let mut editor = self.state.editor_host.inline(row).unwrap().borrow_mut();
                    let InlineEditor::Plugin(e) = &mut *editor else {
                        continue;
                    };
                    let before = e.values.insert(hash, value).unwrap_or(old);
                    let gesturing = e.gestures.contains_key(&id);
                    drop(editor);
                    if queued {
                        self.state.session.params.set_by_linked(row, hash, value);
                    } else {
                        self.state.session.params.set_by_host(row, hash, value);
                    }
                    if before != value {
                        self.state.session.mark_plugin_edited();
                    }
                    self.record_plugin_param(row, index, value);
                    if !gesturing {
                        crate::control_ui::param_set(
                            &mut self.state,
                            row,
                            index,
                            Some(before),
                            value,
                        );
                        self.hosted_refresh_known(row);
                    }
                }
                Output::Menu { x, y, items } => {
                    let at = self
                        .state
                        .editor_host
                        .inline(row)
                        .and_then(|e| match &*e.borrow() {
                            InlineEditor::Plugin(e) => Some(e.screen(x, y)),
                            _ => None,
                        });
                    if let Some((x, y)) = at {
                        self.state.playlist.popup = Some(crate::playlist::Popup {
                            x,
                            y,
                            items: menu_items(row, items),
                            sub: None,
                            scroll: [0; 2],
                        });
                        self.invalidate();
                    }
                }
                Output::TypeIn { id, x, y } => {
                    let at = self
                        .state
                        .editor_host
                        .inline(row)
                        .and_then(|e| match &*e.borrow() {
                            InlineEditor::Plugin(e) => Some(e.screen(x, y)),
                            _ => None,
                        });
                    if let Some(at) = at {
                        if let Some(index) = param_index(&self.state, row, &id) {
                            crate::typein_ui::open(
                                &mut self.state,
                                crate::typein::Target::Param(row, index),
                                at,
                            );
                        } else if let Some(editor) = self.state.editor_host.inline(row) {
                            let mut editor = editor.borrow_mut();
                            if let InlineEditor::Plugin(e) = &mut *editor
                                && let Some(text) = e.view.text(&id)
                            {
                                e.text_target = Some((id, text.clone()));
                                drop(editor);
                                crate::playlist::start_edit(
                                    &mut self.state,
                                    crate::playlist::EditTarget::InlineText(row),
                                    at,
                                );
                                if let Some(edit) = &mut self.state.playlist.edit {
                                    let len = crate::line_edit::char_len(&text);
                                    edit.text = text;
                                    edit.sel = true;
                                    edit.cursor = len;
                                    edit.anchor = (len > 0).then_some(0);
                                }
                            }
                        }
                    }
                }
                Output::OpenFile { id, extensions } => {
                    let exts: Vec<_> = extensions.iter().map(String::as_str).collect();
                    let dlg = crate::filedlg::FileDlg::new(
                        crate::filedlg::Mode::Open,
                        "Open file",
                        "plugin-editor",
                        crate::dialog::Then::InlinePluginFile(row, id),
                    )
                    .filter("Supported files", &exts)
                    .start(None);
                    self.file_dialog(dlg);
                }
                Output::SaveFile {
                    id,
                    extensions,
                    name,
                } => {
                    let exts: Vec<_> = extensions.iter().map(String::as_str).collect();
                    let dlg = crate::filedlg::FileDlg::new(
                        crate::filedlg::Mode::Save,
                        "Save file",
                        "plugin-editor-save",
                        crate::dialog::Then::InlinePluginFile(row, id),
                    )
                    .filter("Supported files", &exts)
                    .name(&name)
                    .start(None);
                    self.file_dialog(dlg);
                }
                Output::CopyAudio(bytes) => {
                    if !crate::audio_clipboard::set_wav(bytes, self.state.session.plugins.owner) {
                        self.state.message = Some("Could not copy audio to the clipboard".into());
                    }
                }
                Output::PasteAudio { id } => {
                    let bytes = crate::audio_clipboard::wav();
                    let Some(editor) = self.state.editor_host.inline(row) else {
                        continue;
                    };
                    let out = {
                        let mut editor = editor.borrow_mut();
                        let InlineEditor::Plugin(editor) = &mut *editor else {
                            continue;
                        };
                        editor.input(api::Input::Clipboard { id, bytes })
                    };
                    self.hosted_outputs(row, out);
                }
                Output::SendAudio { path, to } => {
                    self.sample_from_plugin(path.to_string_lossy().into_owned(), to)
                }
                Output::DragFile(path) => {
                    let label = path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let item =
                        crate::views::browser::Item::Sample(path.to_string_lossy().into_owned());
                    self.drag = Some(crate::app::Drag::Transfer {
                        item: item.clone(),
                        label: label.clone(),
                        m0: self.mouse,
                        started: true,
                    });
                    self.browser_drag_move(label, self.mouse, true, item);
                }
                Output::Automate(index) => {
                    if !self.state.session.params.lists.contains_key(&row) {
                        self.params_tick();
                    }
                    if let Some(message) = self.params_automate(row, index) {
                        self.state.message = Some(message);
                    }
                }
                Output::Edited => edited(&mut self.state, row),
            }
        }
    }
}

fn edited(s: &mut crate::app::State, row: usize) {
    let now = s.session.plugins.state(row);
    let Some(editor) = s.editor_host.inline(row) else {
        return;
    };
    let mut editor = editor.borrow_mut();
    let InlineEditor::Plugin(e) = &mut *editor else {
        return;
    };
    let before = std::mem::replace(&mut e.known, now.filter(|s| s.len() <= 1 << 20));
    let edit = before.map_or(
        session::presets::WindowEdit::Unknown,
        session::presets::WindowEdit::From,
    );
    session::presets::window_edit_in(&mut s.session, row, edit);
}

fn menu_items(row: usize, items: Vec<api::MenuItem>) -> Vec<crate::playlist::PItem> {
    use crate::playlist::{Cmd, Mark, PItem};
    items
        .into_iter()
        .map(|item| {
            let mut result = PItem::new(item.label, Cmd::InlinePlugin(row, item.id as usize));
            result.enabled = item.enabled;
            result.mark = Mark::Check(item.checked);
            result.children = menu_items(row, item.children);
            result
        })
        .collect()
}

#[cfg(all(test, plugin_windows))]
mod tests {
    use super::*;
    use crate::app::{App, Win};

    #[test]
    fn editors_share_a_canvas_and_copy_only_their_bounds() {
        let first = shared_editor_scratch();
        let second = shared_editor_scratch();
        assert!(Rc::ptr_eq(&first, &second));
        let weak = Rc::downgrade(&first);
        let mut allocation = std::ptr::null();
        with_editor_scratch(&first, 32, 16, |canvas, pixels| {
            allocation = canvas.pixmap.data().as_ptr();
            canvas.fill_rect(Rect::new(0.0, 0.0, 32.0, 16.0), ui::Color::rgb(0xff0000));
            canvas.copy_region_to_xrgb_at(pixels, 32, (0, 0, 32, 16), (0, 0));
            assert!(pixels.iter().all(|p| *p == 0xff0000));
        });
        with_editor_scratch(&second, 8, 4, |canvas, pixels| {
            assert_eq!(canvas.pixmap.data().as_ptr(), allocation);
            canvas.with_viewport(8, 4, |canvas| {
                canvas.begin_frame(None);
                assert_eq!(canvas.size(), (8.0, 4.0));
                canvas.clear(ui::Color::rgb(0x00ff00));
            });
            canvas.copy_region_to_xrgb_at(pixels, 8, (0, 0, 8, 4), (0, 0));
            assert_eq!(pixels.len(), 32);
            assert!(pixels.iter().all(|p| *p == 0x00ff00));
        });
        with_editor_scratch(&first, 8, 4, |canvas, pixels| {
            assert_eq!(canvas.pixmap.data().as_ptr(), allocation);
            canvas.copy_region_to_xrgb_at(pixels, 8, (0, 0, 8, 4), (0, 0));
            assert!(pixels.iter().all(|p| *p == 0x00ff00));
        });
        drop(first);
        assert!(weak.upgrade().is_some());
        drop(second);
        assert!(weak.upgrade().is_none());
        assert!(shared_editor_scratch().borrow().is_none());
    }

    struct KeyboardEditor(std::sync::Arc<std::sync::Mutex<Vec<api::Input>>>, bool);

    impl api::Editor for KeyboardEditor {
        fn size(&self) -> (u32, u32) {
            (300, 200)
        }
        fn paint(&mut self, _: &mut Canvas, _: &theme::Palette) {}
        fn capturing(&self) -> bool {
            false
        }
        fn revision(&self) -> u64 {
            0
        }
        fn wants_keyboard(&self) -> bool {
            true
        }
        fn text_input_active(&self) -> bool {
            self.1
        }
        fn accepts_file_drop(&self) -> bool {
            true
        }
        fn input(&mut self, event: api::Input) -> Vec<api::Output> {
            self.0.lock().unwrap().push(event);
            vec![api::Output::Repaint]
        }
    }

    #[test]
    fn focused_editor_receives_shortcuts_and_dropped_files() {
        let mut app = App::new(None);
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        let index = app
            .state
            .session
            .plugins
            .available
            .iter()
            .position(|p| p.desc.name == crate::plugins::HAZE_SAMPLER)
            .unwrap();
        app.state.session.plugins.create(0, index).unwrap();
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let factory = api::EditorFactory(std::sync::Arc::new({
            let events = events.clone();
            move || Box::new(KeyboardEditor(events.clone(), true))
        }));
        app.state.session.plugins.hosted.get_mut(&0).unwrap().inline =
            Some(std::sync::Arc::new(factory));
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, 0)
            .unwrap();
        app.state.raise(Win::Hosted(0));
        if !app.typing_on() {
            app.toggle_typing();
        }
        assert!(!app.typing_key(crate::keys::KeyCode::KeyC, true, false, false));
        app.key(&crate::keys::Key::Character("c".into()), true, false);
        assert!(events.lock().unwrap().iter().any(|e| matches!(
            e,
            api::Input::Key {
                key: api::EditorKey::Char('C'),
                mods: api::Mods { ctrl: true, .. }
            }
        )));
        let playing = app.state.session.transport.playing();
        app.key(
            &crate::keys::Key::Named(crate::keys::NamedKey::Enter),
            false,
            false,
        );
        app.key(
            &crate::keys::Key::Named(crate::keys::NamedKey::Backspace),
            false,
            false,
        );
        app.key(&crate::keys::Key::Character("éß".into()), false, false);
        assert_eq!(app.state.session.transport.playing(), playing);
        let received = events.lock().unwrap();
        for expected in ['\n', '\u{8}', 'é', 'ß'] {
            assert!(received.iter().any(|event| matches!(event,
                api::Input::Key { key: api::EditorKey::Char(ch), .. } if *ch == expected)));
        }
        drop(received);

        let mut canvas = Canvas::new(1600, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let area = app.state.win_area(Win::Hosted(0));
        app.mouse_move(area.cx(), area.cy());
        assert!(app.hosted_drop_file(std::path::Path::new("test.wav")));
        assert!(events.lock().unwrap().iter().any(|e| matches!(e,
            api::Input::DroppedFile(path) if path == std::path::Path::new("test.wav"))));
        app.state.raise(Win::Playlist);
        assert!(app.focused_hosted_keyboard().is_none());
    }

    struct ResizableEditor(Cell<(u32, u32)>);

    impl api::Editor for ResizableEditor {
        fn size(&self) -> (u32, u32) {
            self.0.get()
        }
        fn resize_capabilities(&self) -> Option<api::ResizeCapabilities> {
            Some(api::ResizeCapabilities::variable((100, 80)))
        }
        fn set_size(&mut self, size: (u32, u32)) -> (u32, u32) {
            let size = (size.0.max(100), size.1.max(80));
            self.0.set(size);
            size
        }
        fn paint(&mut self, _: &mut Canvas, _: &theme::Palette) {}
        fn input(&mut self, _: api::Input) -> Vec<api::Output> {
            Vec::new()
        }
        fn capturing(&self) -> bool {
            false
        }
        fn revision(&self) -> u64 {
            0
        }
    }

    fn hosted_test_app(factory: api::EditorFactory) -> App {
        let mut app = App::new(None);
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        let index = app
            .state
            .session
            .plugins
            .available
            .iter()
            .position(|p| p.desc.name == crate::plugins::HAZE_SAMPLER)
            .unwrap();
        app.state.session.plugins.create(0, index).unwrap();
        app.state.session.plugins.hosted.get_mut(&0).unwrap().inline =
            Some(std::sync::Arc::new(factory));
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, 0)
            .unwrap();
        app.state.raise(Win::Hosted(0));
        app
    }

    #[test]
    fn instrument_focus_plays_notes_and_escape_returns_focus_without_closing() {
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let factory = api::EditorFactory(std::sync::Arc::new({
            let events = events.clone();
            move || Box::new(KeyboardEditor(events.clone(), false))
        }));
        let mut app = hosted_test_app(factory);
        assert!(app.state.session.project.channels.len() > 1);
        app.state.selected_channel = 1;
        if !app.typing_on() {
            app.toggle_typing();
        }

        assert!(app.typing_key(crate::keys::KeyCode::KeyZ, true, false, false));
        assert_eq!(app.typing_held.len(), 1);
        assert_eq!(
            app.typing_held[0].1, 0,
            "the focused instrument receives the note"
        );
        assert!(app.typing_key(crate::keys::KeyCode::KeyZ, true, false, false));
        assert_eq!(
            app.typing_held.len(),
            1,
            "repeats do not retrigger the note"
        );

        app.key(
            &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
            false,
            false,
        );
        assert!(app.state.shown(Win::Hosted(0)));
        assert!(app.focused_hosted_keyboard().is_none());
        assert!(app.state.no_focus);
        assert_eq!(app.typing_held.len(), 1, "Escape keeps the sustained note");
        assert!(app.typing_key(crate::keys::KeyCode::KeyZ, true, false, false));
        assert_eq!(
            app.typing_held.len(),
            1,
            "a held key cannot retrigger after focus changes"
        );
        assert!(app.typing_key(crate::keys::KeyCode::KeyZ, false, false, false));
        assert!(
            app.typing_held.is_empty(),
            "key-up survives the focus change"
        );
        assert!(app.typing_key(crate::keys::KeyCode::KeyX, true, false, false));
        assert_eq!(
            app.typing_held[0].1, 1,
            "the rack selection resumes after Escape"
        );
        assert!(app.typing_key(crate::keys::KeyCode::KeyX, false, false, false));
        assert!(
            events
                .lock()
                .unwrap()
                .iter()
                .any(|event| matches!(event, api::Input::Cancel))
        );

        app.state.raise(Win::Hosted(0));
        assert_eq!(app.focused_hosted_keyboard(), Some(0));
    }

    #[test]
    fn escape_leaves_editor_text_focus_without_closing_the_window() {
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let factory = api::EditorFactory(std::sync::Arc::new({
            let events = events.clone();
            move || Box::new(KeyboardEditor(events.clone(), true))
        }));
        let mut app = hosted_test_app(factory);
        if !app.typing_on() {
            app.toggle_typing();
        }
        assert!(!app.typing_key(crate::keys::KeyCode::KeyZ, true, false, false));
        app.key(
            &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
            false,
            false,
        );
        assert!(app.state.shown(Win::Hosted(0)));
        assert!(app.focused_hosted_keyboard().is_none());
        assert!(events.lock().unwrap().iter().any(|event| matches!(
            event,
            api::Input::Key {
                key: api::EditorKey::Escape,
                ..
            }
        )));
    }

    #[test]
    fn escape_releases_an_editor_without_keyboard_shortcuts() {
        let factory = api::EditorFactory(std::sync::Arc::new(|| {
            Box::new(ResizableEditor(Cell::new((300, 200))))
        }));
        let mut app = hosted_test_app(factory);
        assert!(app.focused_hosted_keyboard().is_none());
        app.key(
            &crate::keys::Key::Named(crate::keys::NamedKey::Escape),
            false,
            false,
        );
        assert!(app.state.shown(Win::Hosted(0)));
        assert!(app.state.no_focus);
    }

    #[test]
    fn fixed_editor_keeps_its_content_geometry_and_has_no_resize_or_maximize_controls() {
        use crate::app::{Action, EDGE_B, EDGE_R};
        let factory = api::EditorFactory(std::sync::Arc::new(|| {
            Box::new(KeyboardEditor(
                std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                true,
            ))
        }));
        let mut app = hosted_test_app(factory);
        let win = Win::Hosted(0);
        let before = app.state.float_rect(win);
        assert_eq!((before.w, before.h), (314.0, 235.0));
        assert!(!app.state.window_can_resize(win));
        assert!(!app.state.window_can_maximize(win));

        let mut canvas = Canvas::new(1600, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        assert!(
            !app.hits
                .iter()
                .any(|h| h.action == Action::WinResize(win, EDGE_R | EDGE_B))
        );
        app.act(Action::WinResize(win, EDGE_R | EDGE_B));
        app.act(Action::MaxWin(win));
        assert!(!app.state.is_max(win));
        assert_eq!(app.state.float_rect(win), before);
    }

    #[test]
    fn built_in_editors_use_their_real_fixed_content_sizes() {
        let mut app = App::new(None);
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        app.state.session.plugins.effects = crate::plugins::builtin_effects();
        let mut rows = Vec::new();
        for (row, name) in [crate::plugins::HAZEUM, crate::osc3::LEMON_TRIO]
            .into_iter()
            .enumerate()
        {
            let index = app
                .state
                .session
                .plugins
                .available
                .iter()
                .position(|p| p.desc.name == name)
                .unwrap();
            app.state.session.plugins.create(row, index).unwrap();
            rows.push(row);
        }
        for name in [crate::plugins::HAZE_VERB, crate::plugins::HAZE_EQ] {
            let index = app.state.session.plugins.effect_index(name).unwrap();
            let slot = rows.len() as u8;
            app.state
                .session
                .plugins
                .create_effect(0, slot, index, None)
                .unwrap();
            rows.push(crate::plugins::fx_key(0, slot));
        }

        for row in rows {
            app.state
                .editor_host
                .open_inline(&app.state.session.plugins, row)
                .unwrap();
            let win = Win::Hosted(row);
            let editor = app.state.editor_host.inline(row).unwrap().borrow();
            let content = editor.size();
            assert!(
                editor.resize_capabilities().is_none(),
                "{row} keeps its fixed editor size"
            );
            drop(editor);
            let frame = app.state.float_rect(win);
            assert_eq!(
                (frame.w, frame.h),
                (content.0 as f32 + 14.0, content.1 as f32 + 35.0),
                "{row}"
            );
            assert!(!app.state.window_can_maximize(win), "{row}");
        }
    }

    #[cfg(feature = "stock-hazeum")]
    #[test]
    fn repeated_rack_selection_does_not_submit_the_hazeum_graph() {
        use crate::app::Action;

        let mut app = App::new(None);
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        let index = app
            .state
            .session
            .plugins
            .index_of(crate::plugins::HAZEUM)
            .unwrap();
        app.state.session.plugins.create(0, index).unwrap();
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, 0)
            .unwrap();
        let updates = app.state.session.transport.updates_for_tests();
        for n in 0..1000 {
            let row = n % 2;
            assert!(app.rack_act(&Action::RackSelect(row)));
            assert_eq!(app.state.selected_channel, row);
        }
        assert_eq!(app.state.session.transport.updates_for_tests(), updates);
        assert!(app.state.editor_host.inline(0).is_some());
    }

    #[cfg(feature = "stock-hazeum")]
    #[test]
    fn rack_and_playlist_interaction_preserve_a_sustained_hazeum_note() {
        use crate::app::Action;
        use std::time::{Duration, Instant};

        let _exclusive = crate::app::SIM_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        struct Sim;
        impl Drop for Sim {
            fn drop(&mut self) {
                session::device::sim::set(None);
            }
        }
        session::device::sim::set(Some(session::device::sim::Config {
            block: 512,
            rate: 48_000,
        }));
        let _sim = Sim;
        let mut app = App::new(None);
        let project = app.state.session.project.project_mut_for_test();
        let row = session::projects::add_plugin_channel(project, crate::plugins::HAZEUM);
        let channel = project.channels[row].index;
        project.patterns[0].length = Some(96 * 32);
        project.patterns[0].notes = vec![model::Note {
            length: 96 * 32,
            key: 60,
            velocity: 100,
            ..model::Note::step(channel, 0)
        }];
        project.arrangements = vec![model::Arrangement {
            clips: (0..2000)
                .map(|i| {
                    model::Clip::new(
                        (i / 32) * 384,
                        384,
                        (i % 32) as u16,
                        model::ClipSource::Pattern(1),
                    )
                })
                .collect(),
            ..Default::default()
        }];
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        let index = app
            .state
            .session
            .plugins
            .index_of(crate::plugins::HAZEUM)
            .unwrap();
        app.state.session.plugins.create(row, index).unwrap();
        app.state.session.hosted_rows.push(row);
        app.state
            .session
            .transport
            .set_instruments(app.state.session.plugins.instruments());
        for _ in 0..5 {
            app.tick();
        }
        let play = crate::rack::play_project_in(&app.state.session);
        app.state
            .session
            .transport
            .play(&play, engine::PlayMode::Pattern(1), 0.0);
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut peak = 0.0f32;
        while peak <= 0.01 && Instant::now() < deadline {
            // Retain peaks from every block since the last poll, including
            // blocks rendered between two test-thread wakeups.
            peak = peak.max(app.state.session.transport.take_peaks().0);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            peak > 0.01,
            "Hazeum did not start: peak={peak}, state={:?}, tick={}, drops={:?}, error={:?}",
            app.state.session.transport.state(),
            app.state.session.transport.tick(),
            app.state.session.transport.drops(),
            app.state.session.transport.take_error()
        );
        let updates = app.state.session.transport.updates_for_tests();
        let drops_before = app.state.session.transport.drops().plugin;
        let mut canvas = Canvas::new(960, 540, 1.0).unwrap();
        app.state.session.transport.start_signal_check();
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, row)
            .unwrap();
        app.state.raise(Win::Hosted(row));
        assert!(app.state.session.plugins.hosted[&row].mailbox.is_some());
        let cutoff = super::super::plugin::param_index(&app.state, row, "cutoff").unwrap();
        let cutoff_id = app.state.session.params.lists[&row].params[cutoff].id;
        app.hosted_outputs(
            row,
            vec![api::Output::Gesture {
                id: "cutoff".into(),
                phase: api::Gesture::Begin,
            }],
        );
        for frame in 0..40 {
            assert!(app.rack_act(&Action::RackSelect(if frame % 2 == 0 { 0 } else { row })));
            app.hosted_outputs(
                row,
                vec![api::Output::Param {
                    id: "cutoff".into(),
                    value: 0.5 + (frame % 10) as f32 * 0.001,
                }],
            );
            app.state.playlist_bar_w =
                crate::playlist::BAR_W * if frame % 2 == 0 { 0.8 } else { 1.2 };
            app.state.playlist_scroll.0 = (frame * 32) as f32;
            app.tick();
            app.paint(&mut canvas, None);
            std::thread::sleep(Duration::from_millis(5));
        }
        app.hosted_outputs(
            row,
            vec![api::Output::Gesture {
                id: "cutoff".into(),
                phase: api::Gesture::End,
            }],
        );
        let (blocks, silent) = app.state.session.transport.finish_signal_check();
        assert!(blocks >= 8, "observed {blocks} sustained output blocks");
        assert_eq!(
            silent, 0,
            "the sustained note has no silent output blocks during selection"
        );
        assert_eq!(
            app.state.session.transport.updates_for_tests(),
            updates,
            "visual changes kept the graph"
        );
        assert_eq!(
            app.state.session.transport.drops().plugin,
            drops_before,
            "UI polling did not interrupt Hazeum"
        );
        app.state.session.transport.stop();
        let hosted = &app.state.session.plugins.hosted[&row];
        let mut plugin = hosted.plugin.lock().unwrap();
        plugin.flush_pending();
        assert!(
            (plugin.param_value(cutoff_id).unwrap() - 0.509).abs() < 0.001,
            "the last edit reached the DSP"
        );
        drop(plugin);
        let editor = app.state.editor_host.inline(row).unwrap().borrow();
        let InlineEditor::Plugin(editor) = &*editor else {
            panic!("Hazeum editor")
        };
        let snapshot = editor
            .known
            .as_deref()
            .expect("gesture kept an undo snapshot");
        let mut copy = crate::plugins::Plugins::builtins();
        let index = copy.index_of(crate::plugins::HAZEUM).unwrap();
        copy.create_with(0, index, Some(snapshot)).unwrap();
        let copied = copy.hosted[&0]
            .plugin
            .lock()
            .unwrap()
            .param_value(cutoff_id)
            .unwrap();
        assert!(
            (copied - 0.509).abs() < 0.001,
            "undo snapshot kept the final edit"
        );
    }

    #[test]
    fn declared_variable_editor_respects_its_minimum_and_accepts_maximize_size() {
        let factory = api::EditorFactory(std::sync::Arc::new(|| {
            Box::new(ResizableEditor(Cell::new((300, 200))))
        }));
        let mut app = hosted_test_app(factory);
        let win = Win::Hosted(0);
        assert!(app.state.window_can_resize(win));
        assert!(app.state.window_can_maximize(win));
        assert_eq!(app.state.window_min_size(win), (114.0, 115.0));
        app.act(crate::app::Action::MaxWin(win));
        assert!(app.state.is_max(win));
        let editor = app.state.editor_host.inline(0).unwrap();
        let size = editor.borrow().size();
        let work = app.state.work_rect();
        assert_eq!(size, ((work.w - 14.0) as u32, (work.h - 35.0) as u32));
    }

    #[test]
    fn maximized_hosted_editor_tracks_main_window_resizes() {
        let factory = api::EditorFactory(std::sync::Arc::new(|| {
            Box::new(ResizableEditor(Cell::new((300, 200))))
        }));
        let mut app = hosted_test_app(factory);
        let win = Win::Hosted(0);
        app.act(crate::app::Action::MaxWin(win));
        let resized = crate::viewport::WindowMetrics {
            window_size_px: (900, 650),
            canvas_size_px: (900, 650),
            logical_size: (900.0, 650.0),
            maximized: false,
            ..Default::default()
        };
        assert!(app.update_viewport(crate::viewport::WindowChange::Resized, resized));

        let editor = app.state.editor_host.inline(0).unwrap();
        let work = app.state.work_rect();
        assert!(app.state.is_max(win));
        assert_eq!(
            editor.borrow().size(),
            (
                (work.w - 14.0).round() as u32,
                (work.h - 35.0).round() as u32
            )
        );
    }

    struct FixedResponseEditor;

    impl api::Editor for FixedResponseEditor {
        fn size(&self) -> (u32, u32) {
            (300, 200)
        }
        fn resize_capabilities(&self) -> Option<api::ResizeCapabilities> {
            Some(api::ResizeCapabilities::variable((100, 80)))
        }
        fn set_size(&mut self, _: (u32, u32)) -> (u32, u32) {
            self.size()
        }
        fn paint(&mut self, _: &mut Canvas, _: &theme::Palette) {}
        fn input(&mut self, _: api::Input) -> Vec<api::Output> {
            Vec::new()
        }
        fn capturing(&self) -> bool {
            false
        }
        fn revision(&self) -> u64 {
            0
        }
    }

    #[test]
    fn editor_that_rejects_maximize_size_keeps_a_content_sized_frame() {
        let factory = api::EditorFactory(std::sync::Arc::new(|| Box::new(FixedResponseEditor)));
        let mut app = hosted_test_app(factory);
        let win = Win::Hosted(0);
        app.act(crate::app::Action::MaxWin(win));

        assert!(!app.state.is_max(win));
        let frame = app.state.float_rect(win);
        assert_eq!((frame.w, frame.h), (314.0, 235.0));
        assert_eq!(
            app.state.editor_host.inline(0).unwrap().borrow().size(),
            (300, 200)
        );
    }

    struct BoundedEditor(Cell<(u32, u32)>, api::ResizeCapabilities);

    impl api::Editor for BoundedEditor {
        fn size(&self) -> (u32, u32) {
            self.0.get()
        }
        fn resize_capabilities(&self) -> Option<api::ResizeCapabilities> {
            Some(self.1)
        }
        fn set_size(&mut self, size: (u32, u32)) -> (u32, u32) {
            let width = size
                .0
                .clamp(self.1.min.0, self.1.max.map_or(u32::MAX, |max| max.0));
            let height = size
                .1
                .clamp(self.1.min.1, self.1.max.map_or(u32::MAX, |max| max.1));
            self.0.set((width, height));
            (width, height)
        }
        fn paint(&mut self, _: &mut Canvas, _: &theme::Palette) {}
        fn input(&mut self, _: api::Input) -> Vec<api::Output> {
            Vec::new()
        }
        fn capturing(&self) -> bool {
            false
        }
        fn revision(&self) -> u64 {
            0
        }
    }

    #[test]
    fn finite_maximum_limits_the_frame_and_disables_maximize() {
        use crate::app::{Action, EDGE_B, EDGE_R};
        let caps = api::ResizeCapabilities {
            min: (100, 80),
            max: Some((500, 300)),
            aspect_ratio: None,
        };
        let factory = api::EditorFactory(std::sync::Arc::new(move || {
            Box::new(BoundedEditor(Cell::new((300, 200)), caps))
        }));
        let mut app = hosted_test_app(factory);
        let win = Win::Hosted(0);
        assert!(app.state.window_can_resize(win));
        assert!(!app.state.window_can_maximize(win));
        assert_eq!(app.state.window_max_size(win), Some((514.0, 335.0)));
        assert_eq!(
            app.state
                .constrain_window_size(win, (900.0, 900.0), EDGE_R | EDGE_B),
            (514.0, 335.0)
        );
        app.act(Action::MaxWin(win));
        assert!(!app.state.is_max(win));
    }

    #[test]
    fn finite_maximum_that_covers_the_workspace_allows_maximize() {
        let caps = api::ResizeCapabilities {
            min: (100, 80),
            max: Some((2400, 1600)),
            aspect_ratio: None,
        };
        let factory = api::EditorFactory(std::sync::Arc::new(move || {
            Box::new(BoundedEditor(Cell::new((300, 200)), caps))
        }));
        let mut app = hosted_test_app(factory);
        let win = Win::Hosted(0);
        let work = app.state.work_rect();
        assert!(app.state.window_can_maximize(win));
        app.act(crate::app::Action::MaxWin(win));

        assert!(app.state.is_max(win));
        let size = app.state.editor_host.inline(0).unwrap().borrow().size();
        assert_eq!(
            size,
            (
                (work.w - 14.0).round() as u32,
                (work.h - 35.0).round() as u32
            )
        );
    }

    #[test]
    fn aspect_ratio_is_preserved_during_frame_resize() {
        use crate::app::{EDGE_R};
        let caps = api::ResizeCapabilities {
            min: (100, 80),
            max: None,
            aspect_ratio: Some(2.0),
        };
        let factory = api::EditorFactory(std::sync::Arc::new(move || {
            Box::new(BoundedEditor(Cell::new((300, 200)), caps))
        }));
        let app = hosted_test_app(factory);
        let win = Win::Hosted(0);
        let constrained = app.state.constrain_window_size(win, (414.0, 300.0), EDGE_R);
        assert_eq!(constrained, (414.0, 235.0));
        assert!(!app.state.window_can_maximize(win));
    }

    struct TestEditor {
        capturing: bool,
        revision: u64,
        published: std::sync::Arc<std::sync::atomic::AtomicU64>,
        ticks: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        texts: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>,
    }

    impl api::Editor for TestEditor {
        fn size(&self) -> (u32, u32) {
            (300, 200)
        }
        fn paint(&mut self, canvas: &mut Canvas, palette: &theme::Palette) {
            canvas.fill_rect(Rect::new(0.0, 0.0, 300.0, 200.0), palette.window_title);
        }
        fn input(&mut self, event: api::Input) -> Vec<api::Output> {
            use api::{Gesture, Output};
            match event {
                api::Input::Down { .. } => {
                    self.revision += 1;
                    self.capturing = true;
                    vec![
                        Output::Gesture {
                            id: "loop_use".into(),
                            phase: Gesture::Begin,
                        },
                        Output::Param {
                            id: "loop_use".into(),
                            value: 1.0,
                        },
                        Output::Note {
                            key: 60,
                            velocity: 100,
                            on: true,
                        },
                    ]
                }
                api::Input::Cancel | api::Input::Up(_) => {
                    self.revision += 1;
                    self.capturing = false;
                    vec![Output::Gesture {
                        id: "loop_use".into(),
                        phase: Gesture::End,
                    }]
                }
                api::Input::Tick => {
                    self.ticks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Vec::new()
                }
                api::Input::TextNamed { id, value } => {
                    self.texts.lock().unwrap().push((id, value));
                    vec![Output::Edited]
                }
                _ => Vec::new(),
            }
        }
        fn capturing(&self) -> bool {
            self.capturing
        }
        fn revision(&self) -> u64 {
            self.revision + self.published.load(std::sync::atomic::Ordering::SeqCst)
        }
        fn text(&self, id: &str) -> Option<String> {
            (id == "formula").then(|| "a+b".into())
        }
    }

    #[test]
    fn linked_factory_routes_parameters_and_cancels_held_notes() {
        let mut app = App::new(None);
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        let index = app
            .state
            .session
            .plugins
            .available
            .iter()
            .position(|p| p.desc.name == crate::plugins::HAZE_SAMPLER)
            .unwrap();
        app.state.session.plugins.create(0, index).unwrap();
        use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
        let published = std::sync::Arc::new(AtomicU64::new(0));
        let ticks = std::sync::Arc::new(AtomicUsize::new(0));
        let texts = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let factory = api::EditorFactory(std::sync::Arc::new({
            let published = published.clone();
            let ticks = ticks.clone();
            let texts = texts.clone();
            move || {
                Box::new(TestEditor {
                    capturing: false,
                    revision: 0,
                    published: published.clone(),
                    ticks: ticks.clone(),
                    texts: texts.clone(),
                })
            }
        }));
        app.state.session.plugins.hosted.get_mut(&0).unwrap().inline =
            Some(std::sync::Arc::new(factory));
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, 0)
            .unwrap();
        app.state.raise(Win::Hosted(0));
        let mut canvas = Canvas::new(1600, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        app.hosted_tick(0);
        app.hosted_tick(0);
        assert_eq!(ticks.load(Ordering::SeqCst), 1);
        published.store(1, Ordering::SeqCst);
        assert!(
            app.state
                .editor_host
                .inline(0)
                .unwrap()
                .borrow()
                .needs_paint()
        );
        app.hosted_tick(0);
        assert_eq!(ticks.load(Ordering::SeqCst), 2);
        let index = super::super::plugin::param_index(&app.state, 0, "loop_use").unwrap();
        let plugin = app.state.session.plugins.hosted[&0].plugin.clone();
        let id = plugin.lock().unwrap().param_info(index).unwrap().id;
        {
            let editor = app.state.editor_host.inline(0).unwrap();
            let mut editor = editor.borrow_mut();
            let InlineEditor::Plugin(editor) = &mut *editor else {
                panic!("expected linked editor")
            };
            editor.input(api::Input::Down {
                x: 0.0,
                y: 0.0,
                button: api::Button::Left,
                mods: api::Mods::default(),
                double: false,
            });
            let canceled = editor.input(api::Input::Cancel);
            assert!(canceled.iter().any(|o| matches!(
                o,
                api::Output::Note {
                    key: 60,
                    on: false,
                    ..
                }
            )));
        }
        app.inline_input(0, InlineInput::Down(sampler::Btn::Left, false));
        assert!((plugin.lock().unwrap().param_value(id).unwrap() - 1.0).abs() < 1e-6);
        assert!(app.state.editor_host.inline(0).unwrap().borrow().dragging());
        app.release_transport_keys();
        app.cancel_inline_previews();
        assert!(!app.state.editor_host.inline(0).unwrap().borrow().dragging());
        assert!(app.drag.is_none());
        app.hosted_outputs(
            0,
            vec![api::Output::TypeIn {
                id: "formula".into(),
                x: 10.0,
                y: 20.0,
            }],
        );
        let edit = app.state.playlist.edit.as_mut().unwrap();
        assert_eq!(edit.text, "a+b");
        edit.text = "a*b".into();
        crate::playlist::commit_edit(&mut app.state);
        assert_eq!(
            *texts.lock().unwrap(),
            vec![("formula".into(), "a*b".into())]
        );
    }
}
