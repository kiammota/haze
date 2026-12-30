// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! In-process editors for linked plugins on backends without native child-window embedding.
//!
//! The sampler uses its existing view and interaction logic. One scratch canvas is shared by
//! all editors, and the main surface owns the resulting composition and clipping.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;

use haze_sampler::{editor as sampler, params::SamplerParams, view, Shared};
use ui::{Canvas, RasterImage, Rect};

use crate::app::WinState;
use crate::views::sampler_route::SamplerViewport;

#[cfg(test)]
mod raster_tests;

type SamplerScratch = RefCell<Option<(Canvas, Vec<u32>)>>;

thread_local! {
    static SCRATCH: SamplerScratch = const { RefCell::new(None) };
}

pub(crate) struct InlineSampler {
    pub window: Cell<WinState>,
    viewport: Cell<Rect>,
    pub logic: sampler::Logic,
    params: Arc<SamplerParams>,
    shared: Arc<Shared>,
    near: sampler::NearCache,
    spectrum: sampler::SpectrumCache,
    tones: sampler::ToneCache,
    menu: Option<(sampler::MenuReq, Vec<sampler::Cmd>, f32, f32)>,
    locked: bool,
    last_paint: Option<(u64, u64, u32)>,
    paint_key: Option<SamplerPaintKey>,
    raster: Option<RasterImage>,
    pending: BTreeMap<String, (f64, f64)>,
    updates: Vec<(String, f64)>,
    completed: Vec<(String, f64, f64)>,
    last_press: Option<(std::time::Instant, (f32, f32))>,
}

/// Inputs to the fixed-size sampler view. Window movement and DPI affect only its
/// destination rectangle and never require rerasterizing the source.
#[derive(PartialEq)]
struct SamplerPaintKey {
    stamp: (u64, u64, u32),
    view: view::ViewState,
    hint: String,
    palette: theme::Palette,
    wave_generation: u64,
    path: String,
}

#[derive(Clone, Copy)]
pub(crate) enum Input {
    Down(sampler::Btn, bool),
    Move(f32, f32),
    Up(sampler::Btn),
    Wheel(f32),
}

impl InlineSampler {
    pub(crate) fn new(params: Arc<SamplerParams>, shared: Arc<Shared>, offset: f32) -> Self {
        let mut logic = sampler::Logic::new(params.clone(), shared.clone(), None);
        logic.hosted = true;
        Self {
            window: Cell::new(WinState {
                rect: Rect::new(
                    240.0 + offset,
                    120.0 + offset,
                    view::EDITOR_W as f32 + 14.0,
                    view::EDITOR_H as f32 + 35.0,
                ),
                maxed: false,
                mini: false,
            }),
            viewport: Cell::new(Rect::default()),
            logic,
            params,
            shared,
            near: Default::default(),
            spectrum: Default::default(),
            tones: Default::default(),
            menu: None,
            locked: false,
            last_paint: None,
            paint_key: None,
            raster: None,
            pending: BTreeMap::new(),
            updates: Vec::new(),
            completed: Vec::new(),
            last_press: None,
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        (view::EDITOR_W, view::EDITOR_H)
    }

    fn stamp(&self) -> (u64, u64, u32) {
        (
            self.logic.vals.signature(),
            self.shared.version(),
            self.shared.bits.load(std::sync::atomic::Ordering::Relaxed),
        )
    }

    pub(crate) fn needs_paint(&self) -> bool {
        // Native editors poll this too. Inline editors must rebuild even when transport is stopped
        // and no audio callback is available to request a new processed sample.
        if self.shared.stale(&self.params) {
            self.shared.precompute_async(&self.params);
        }
        self.near.ready() || self.last_paint != Some(self.stamp())
    }

    /// Paint the same sampler view used by its native editor into the shared workspace.
    pub(crate) fn paint(&mut self, canvas: &mut Canvas, body: Rect, palette: &theme::Palette) {
        self.logic.vals.expire();
        let near_changed = self.near.poll();
        let stamp = self.stamp();
        self.last_paint = Some(stamp);
        let Some(viewport) = SamplerViewport::new(body) else {
            self.viewport.set(Rect::default());
            return;
        };
        self.viewport.set(viewport.rect);
        canvas.push_clip(body);
        canvas.fill_rect(body, palette.window_title);
        let path = self
            .params
            .sample_path
            .read()
            .map(|p| p.clone())
            .unwrap_or_default();
        let key = SamplerPaintKey {
            stamp,
            view: self.logic.view.clone(),
            hint: self.logic.hint.clone(),
            palette: palette.clone(),
            wave_generation: theme::waves::generation(),
            path,
        };
        if near_changed || self.paint_key.as_ref() != Some(&key) || self.raster.is_none() {
            SCRATCH.with(|scratch| {
                let mut scratch = scratch.borrow_mut();
                let (c, full) = scratch.get_or_insert_with(|| {
                    (
                        Canvas::new(view::W, view::H, 1.0).expect("sampler editor canvas"),
                        vec![0; (view::W * view::H) as usize],
                    )
                });
                let shown = sampler::Shown::live(
                    &self.shared,
                    &self.params,
                    &self.logic.view,
                    Some(&mut self.near),
                );
                let bits =
                    (self.shared.bits.load(std::sync::atomic::Ordering::Relaxed) & 0x1ff) as u16;
                let ver = self.shared.version();
                let spectrum = if self.logic.view.spectrum {
                    shown.spectrum(&mut self.spectrum, ver, &self.logic.view)
                } else {
                    None
                };
                let waves = theme::waves::current();
                let tones = if waves.on() {
                    shown.tones(&mut self.tones, ver)
                } else {
                    None
                };
                let sv = view::SampleView {
                    sample: shown.wave(),
                    path: &key.path,
                    bits,
                    spectrum,
                    tones: tones.map(|t| (t, &*waves)),
                };
                self.logic.hits = view::paint(
                    c,
                    palette,
                    &self.logic.vals,
                    &self.logic.view,
                    &sv,
                    &self.logic.hint,
                    false,
                );
                c.copy_to_xrgb(full);
                let image = self.raster.get_or_insert_with(|| {
                    RasterImage::new(view::EDITOR_W, view::EDITOR_H)
                        .expect("bounded sampler raster")
                });
                update_raster(image, full);
            });
            self.paint_key = Some(key);
        }
        if let Some(image) = &self.raster {
            // RasterImage records the same geometry for the GPU and CPU paths.
            canvas.raster(viewport.rect, image);
        }
        canvas.pop_clip();
    }

    fn local(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let r = self.viewport.get();
        let k = if r.w > 0.0 {
            view::EDITOR_W as f32 / r.w
        } else {
            1.0
        };
        (
            (x - r.x) * k + view::CROP_X as f32,
            (y - r.y) * k + view::CROP_Y as f32,
        )
    }

    pub(crate) fn input(
        &mut self,
        plugin: &host::SharedPlugin,
        at: (f32, f32),
        input: Input,
        mods: sampler::Mods,
    ) -> (Vec<sampler::Act>, bool) {
        let (x, y) = self.local(at);
        let input = match input {
            Input::Down(sampler::Btn::Left, double) => {
                let now = std::time::Instant::now();
                let repeated = self.last_press.is_some_and(|(t, p)| {
                    now.duration_since(t).as_millis() < 400
                        && (p.0 - at.0).abs() < 4.0
                        && (p.1 - at.1).abs() < 4.0
                });
                self.last_press = (!repeated).then_some((now, at));
                Input::Down(sampler::Btn::Left, double || repeated)
            }
            other => other,
        };
        let result = self.edit(plugin, |logic, scale| match input {
            Input::Down(btn, double) => logic.down(x, y, btn, mods, double),
            Input::Move(dx, dy) => {
                let mut acts = logic.moved(x, y, mods);
                if logic.dragging() {
                    acts.extend(logic.delta(dx / scale, dy / scale, mods));
                }
                acts
            }
            Input::Up(btn) => logic.up(btn),
            Input::Wheel(d) => logic.wheel(x, y, d, mods),
        });
        if result.0.contains(&sampler::Act::Lock) {
            self.locked = true;
        }
        if matches!(input, Input::Up(_)) {
            self.locked = false;
        }
        result
    }

    /// Commit editor changes to the hosted instance as well as its live preview.
    fn edit(
        &mut self,
        plugin: &host::SharedPlugin,
        f: impl FnOnce(&mut sampler::Logic, f32) -> Vec<sampler::Act>,
    ) -> (Vec<sampler::Act>, bool) {
        use view::Model;
        let before: Vec<_> = self
            .logic
            .vals
            .ptrs
            .keys()
            .map(|id| (id.clone(), self.logic.vals.norm(id)))
            .collect();
        let scale = self.viewport.get().w.max(1.0) / view::EDITOR_W as f32;
        let acts = f(&mut self.logic, scale);
        let edits: Vec<_> = before
            .into_iter()
            .filter_map(|(id, old)| {
                let v = self.logic.vals.norm(&id);
                ((v - old).abs() > 1e-6).then_some((id, old, v))
            })
            .collect();
        let changed = !edits.is_empty()
            && plugin.lock().is_ok_and(|mut plugin| {
                let mut changed = false;
                for (id, old, v) in edits {
                    let hash = haze_sampler::params::parameter_id(&id);
                    if plugin.set_param(hash, f64::from(v)) {
                        changed = true;
                        let (old, value) = (f64::from(old), f64::from(v));
                        self.pending
                            .entry(id.clone())
                            .and_modify(|p| p.1 = value)
                            .or_insert((old, value));
                        self.updates.push((id, value));
                    }
                }
                changed
            });
        if !self.logic.dragging() {
            self.completed.extend(
                std::mem::take(&mut self.pending)
                    .into_iter()
                    .map(|(id, (a, b))| (id, a, b)),
            );
        }
        (acts, changed)
    }

    pub(crate) fn dragging(&self) -> bool {
        self.logic.dragging()
    }

    pub(crate) fn locked(&self) -> bool {
        self.locked
    }

    fn screen(&self, x: f32, y: f32) -> (f32, f32) {
        let r = self.viewport.get();
        let scale = r.w / view::EDITOR_W as f32;
        (
            r.x + (x - view::CROP_X as f32) * scale,
            r.y + (y - view::CROP_Y as f32) * scale,
        )
    }

    /// Convert the sampler's menus to workspace popups, retaining its original commands.
    fn popup(
        &mut self,
        row: usize,
        req: sampler::MenuReq,
        x: f32,
        y: f32,
    ) -> crate::playlist::Popup {
        let mut commands = Vec::new();
        let def = self.logic.menu(&req);
        let items = menu_items(row, &def, &mut commands);
        self.menu = Some((req, commands, x, y));
        let (x, y) = self.screen(x, y);
        crate::playlist::Popup {
            x,
            y,
            items,
            sub: None,
            scroll: [0; 2],
        }
    }

    fn pick(&mut self, plugin: &host::SharedPlugin, index: usize) -> (Vec<sampler::Act>, bool) {
        let Some((req, cmds, x, y)) = self.menu.take() else {
            return (Vec::new(), false);
        };
        let Some(cmd) = cmds.get(index).cloned() else {
            return (Vec::new(), false);
        };
        self.edit(plugin, |logic, _| logic.pick(&req, cmd, x, y))
    }
}

/// Copy only changed sampler pixels into the revisioned image. Unchanged frames
/// keep their revision, allowing the GPU backend to reuse its existing texture.
fn update_raster(image: &mut RasterImage, full: &[u32]) {
    let width = view::EDITOR_W as usize;
    let height = view::EDITOR_H as usize;
    let stride = view::W as usize;
    let row = |y: usize| {
        let start = (y + view::CROP_Y as usize) * stride + view::CROP_X as usize;
        &full[start..start + width]
    };
    let changed = (0..height).any(|y| image.pixels()[y * width..(y + 1) * width] != *row(y));
    if changed {
        let pixels = image.pixels_mut();
        for y in 0..height {
            pixels[y * width..(y + 1) * width].copy_from_slice(row(y));
        }
    }
}

fn menu_items(
    row: usize,
    menu: &sampler::MenuDef,
    commands: &mut Vec<sampler::Cmd>,
) -> Vec<crate::playlist::PItem> {
    use crate::playlist::{Cmd, Mark, PItem};
    use ui::kit::menu::{Mark as M, MenuItem};
    menu.items
        .iter()
        .enumerate()
        .map(|(i, item)| match item {
            MenuItem::Head(label) => PItem::head(label.clone()),
            MenuItem::Sep => PItem::sep(),
            MenuItem::Column => PItem::col(),
            MenuItem::Item {
                label,
                mark,
                enabled,
                ..
            } => {
                let n = commands.len();
                commands.push(menu.cmds[i].clone());
                let mut item = PItem::new(label.clone(), Cmd::InlinePlugin(row, n));
                item.enabled = *enabled;
                item.mark = match mark {
                    M::None => Mark::None,
                    M::Check(on) => Mark::Check(*on),
                    M::Radio(on) => Mark::Radio(*on),
                };
                if let Some(sub) = menu.sub(i) {
                    item.children = menu_items(row, sub, commands);
                }
                item
            }
        })
        .collect()
}

pub(super) fn param_index(s: &crate::app::State, row: usize, id: &str) -> Option<usize> {
    let hash = id
        .strip_prefix('#')
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or_else(|| haze_sampler::params::parameter_id(id));
    if let Some(list) = s.session.params.lists.get(&row) {
        return list.params.iter().position(|p| p.id == hash);
    }
    let p = s.session.plugins.hosted.get(&row)?.plugin.lock().ok()?;
    (0..p.param_count()).find(|&i| p.param_info(i).is_some_and(|v| v.id == hash))
}

impl crate::app::App {
    /// Record changes through the same parameter history and automation paths as native editors.
    fn inline_record(
        &mut self,
        row: usize,
        updates: Vec<(String, f64)>,
        completed: Vec<(String, f64, f64)>,
    ) {
        if updates.is_empty() && completed.is_empty() {
            return;
        }
        if !updates.is_empty() {
            self.state.session.mark_plugin_edited();
        }
        if !self.state.session.params.lists.contains_key(&row) {
            self.params_tick();
        }
        for (id, value) in updates {
            if let Some(index) = param_index(&self.state, row, &id) {
                self.record_plugin_param(row, index, value);
            }
        }
        let edits = completed
            .into_iter()
            .filter_map(|(id, from, to)| {
                Some((param_index(&self.state, row, &id)?, Some(from), to))
            })
            .collect();
        crate::control_ui::param_set_many(&mut self.state, row, edits);
    }

    /// Forward hover changes to the composed editor without reprocessing its parameters.
    pub(crate) fn inline_hover(&mut self, previous: (f32, f32)) {
        use crate::app::Action;
        let row_at = |at: (f32, f32)| match self.top_hit(at.0, at.1).map(|h| &h.action) {
            Some(Action::InlinePlugin(row)) => Some(*row),
            _ => None,
        };
        let (old, new) = (row_at(previous), row_at(self.mouse));
        if old != new
            && let Some(e) = old.and_then(|r| self.state.editor_host.inline(r))
        {
            let generic = e.borrow().sampler().is_none();
            if generic {
                self.hosted_hover(old.unwrap(), true);
            } else if let Some(sampler) = e.borrow_mut().sampler_mut() {
                let _ = sampler.logic.leave();
            }
            self.damage_rect(self.state.win_area(crate::app::Win::Hosted(old.unwrap())));
        }
        if let Some(e) = new.and_then(|r| self.state.editor_host.inline(r)) {
            let mut guard = e.borrow_mut();
            let Some(e) = guard.sampler_mut() else {
                drop(guard);
                self.hosted_hover(new.unwrap(), false);
                return;
            };
            let (x, y) = e.local(self.mouse);
            let hit = |p: (f32, f32)| e.logic.hits.iter().rposition(|h| h.r.contains(p.0, p.1));
            let before = e.logic.view.mouse.and_then(hit);
            let after = hit((x, y));
            if before != after || e.logic.view.mouse.is_none() {
                let mods = sampler::Mods {
                    ctrl: self.ctrl,
                    shift: self.shift,
                    alt: self.alt,
                };
                let _ = e.logic.moved(x, y, mods);
                drop(guard);
                self.damage_rect(self.state.win_area(crate::app::Win::Hosted(new.unwrap())));
            }
        }
    }

    /// End every active gesture in a composed editor. Safe to call on repeated focus loss.
    pub fn cancel_inline_previews(&mut self) {
        let rows: Vec<_> = self.state.editor_host.editors.keys().copied().collect();
        for row in rows {
            self.cancel_inline_editor(row);
        }
    }

    pub(crate) fn cancel_inline_editor(&mut self, row: usize) {
        let active = self
            .state
            .editor_host
            .inline(row)
            .is_some_and(|e| e.borrow().dragging());
        if active {
            if matches!(self.drag, Some(crate::app::Drag::InlinePlugin { row: r, .. }) if r == row)
            {
                self.drag = None;
            }
            let generic = self
                .state
                .editor_host
                .inline(row)
                .is_some_and(|e| e.borrow().sampler().is_none());
            if generic {
                self.hosted_input(row, None);
            } else {
                self.inline_input(row, Input::Up(sampler::Btn::Left));
            }
        }
    }

    pub(crate) fn inline_input(&mut self, row: usize, input: Input) {
        let Some(plugin) = self
            .state
            .session
            .plugins
            .hosted
            .get(&row)
            .map(|h| h.plugin.clone())
        else {
            return;
        };
        let Some(editor) = self.state.editor_host.inline(row) else {
            return;
        };
        if editor.borrow().sampler().is_none() {
            self.hosted_input(row, Some(input));
            return;
        }
        let mods = sampler::Mods {
            ctrl: self.ctrl,
            shift: self.shift,
            alt: self.alt,
        };
        let (acts, changed, dragging, updates, completed) = {
            let mut guard = editor.borrow_mut();
            let editor = guard.sampler_mut().unwrap();
            let (acts, changed) = editor.input(&plugin, self.mouse, input, mods);
            (
                acts,
                changed,
                editor.dragging(),
                std::mem::take(&mut editor.updates),
                std::mem::take(&mut editor.completed),
            )
        };
        self.inline_record(row, updates, completed);
        let opens_overlay = acts.iter().any(|a| {
            matches!(
                a,
                sampler::Act::Menu(..)
                    | sampler::Act::TypeIn(..)
                    | sampler::Act::OpenDialog
                    | sampler::Act::SaveAs
            )
        });
        if changed {
            self.state.session.dirty = true;
        }
        if matches!(input, Input::Down(sampler::Btn::Left, _)) && dragging {
            self.drag = Some(crate::app::Drag::InlinePlugin {
                row,
                last: self.mouse,
            });
        }
        self.inline_acts(row, acts);
        self.sync_sampler_waveforms_tick();
        if opens_overlay {
            self.invalidate();
        } else {
            self.damage_rect(self.state.win_area(crate::app::Win::Hosted(row)));
        }
    }

    pub(crate) fn inline_pick(&mut self, row: usize, index: usize) {
        let Some(plugin) = self
            .state
            .session
            .plugins
            .hosted
            .get(&row)
            .map(|h| h.plugin.clone())
        else {
            return;
        };
        let Some(editor) = self.state.editor_host.inline(row) else {
            return;
        };
        if editor.borrow().sampler().is_none() {
            self.hosted_pick(row, index as u32);
            return;
        }
        let (acts, changed, updates, completed) = {
            let mut guard = editor.borrow_mut();
            let editor = guard.sampler_mut().unwrap();
            let (acts, changed) = editor.pick(&plugin, index);
            (
                acts,
                changed,
                std::mem::take(&mut editor.updates),
                std::mem::take(&mut editor.completed),
            )
        };
        self.inline_record(row, updates, completed);
        if changed {
            self.state.session.dirty = true;
        }
        self.inline_acts(row, acts);
        self.invalidate();
    }

    fn inline_acts(&mut self, row: usize, acts: Vec<sampler::Act>) {
        use sampler::Act;
        for act in acts {
            match act {
                Act::Repaint | Act::Lock => {}
                Act::Menu(req, x, y) => {
                    if let Some(e) = self.state.editor_host.inline(row)
                        && let Some(s) = e.borrow_mut().sampler_mut()
                    {
                        self.state.playlist.popup = Some(s.popup(row, req, x, y));
                    }
                }
                Act::TypeIn(id, x, y) => {
                    let at = self
                        .state
                        .editor_host
                        .inline(row)
                        .and_then(|e| e.borrow().sampler().map(|s| s.screen(x, y)));
                    if let (Some(index), Some(at)) = (param_index(&self.state, row, &id), at) {
                        crate::typein_ui::open(
                            &mut self.state,
                            crate::typein::Target::Param(row, index),
                            at,
                        );
                    }
                }
                Act::Automate(id) => {
                    if let Some(index) = param_index(&self.state, row, &id)
                        && let Some(m) = self.params_automate(row, index)
                    {
                        self.state.message = Some(m);
                    }
                }
                Act::Note(key, velocity, on) => {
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
                Act::OpenDialog => {
                    let dlg = crate::filedlg::FileDlg::new(
                        crate::filedlg::Mode::Open,
                        "Load sample",
                        "audio",
                        crate::dialog::Then::RackSample(row),
                    )
                    .filter(
                        "Audio",
                        &["wav", "mp3", "flac", "ogg", "aif", "aiff", "m4a"],
                    )
                    .start(None);
                    self.file_dialog(dlg);
                }
                Act::Load(path) => crate::rack::sample_chosen(self, row, path.into()),
                Act::Clear => {
                    if row < self.state.session.project.channels.len() {
                        crate::control_ui::settle_ids(&mut self.state);
                        let channel = self.state.session.project.channels[row].id.0;
                        let cmd = crate::control::command::Command::LoadSample {
                            channel,
                            path: String::new(),
                            preserve_tuning: false,
                        };
                        if let Err(err) = crate::control_ui::command(
                            &mut self.state,
                            crate::history::LOAD_SAMPLE,
                            None,
                            vec![cmd],
                        ) {
                            self.state.message = Some(err);
                        }
                    }
                }
                Act::Reload => {
                    if let Some(e) = self.state.editor_host.inline(row) {
                        let e = e.borrow();
                        let Some(e) = e.sampler() else { continue };
                        let path = e
                            .params
                            .sample_path
                            .read()
                            .map(|p| p.clone())
                            .unwrap_or_default();
                        if !path.is_empty()
                            && let Err(err) = e.shared.load(&path, &e.params)
                        {
                            self.state.message = Some(err);
                        }
                    }
                }
                Act::Locate => {
                    if let Some(e) = self.state.editor_host.inline(row) {
                        let e = e.borrow();
                        let Some(e) = e.sampler() else { continue };
                        let path = e
                            .params
                            .sample_path
                            .read()
                            .map(|p| p.clone())
                            .unwrap_or_default();
                        let _ = crate::file_system::reveal_file(std::path::Path::new(&path));
                    }
                }
                Act::SaveAs => {
                    let dlg = crate::filedlg::FileDlg::new(
                        crate::filedlg::Mode::Save,
                        "Save sample as",
                        "audio",
                        crate::dialog::Then::InlineSampleSave(row),
                    )
                    .filter("Wave", &["wav"])
                    .start(None);
                    self.file_dialog(dlg);
                }
                // Clipboard audio is disabled by the sampler's menu on Linux.
                Act::CopyAudio | Act::PasteAudio => {}
            }
        }
    }

    pub(crate) fn inline_save(&mut self, row: usize, path: std::path::PathBuf) {
        let sample = self
            .state
            .editor_host
            .inline(row)
            .and_then(|e| e.borrow().sampler().and_then(|s| s.shared.whole()));
        if let Some(sample) = sample {
            let path = if path.extension().is_none() {
                path.with_extension("wav")
            } else {
                path
            };
            if let Err(err) = std::fs::write(path, sampler::wav_bytes(&sample, true)) {
                self.state.message = Some(format!("Could not save sample: {err}"));
            }
        }
    }
}

#[cfg(all(test, plugin_windows))]
mod tests {
    use super::*;
    use crate::app::{Action, App, Win};

    #[test]
    fn linked_sampler_is_composited_and_edits_the_hosted_instance() {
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
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, 0)
            .unwrap();
        app.state.raise(Win::Hosted(0));

        let mut canvas = Canvas::new(1600, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let guard = app.state.editor_host.inline(0).unwrap().borrow();
        let editor = guard.sampler().unwrap();
        let toggle = editor
            .logic
            .hits
            .iter()
            .find(|h| matches!(&h.t, view::Target::Toggle(id) if id == "loop_use"))
            .unwrap();
        let at = editor.screen(toggle.r.cx(), toggle.r.cy());
        drop(guard);
        assert_eq!(
            app.top_hit(at.0, at.1).map(|h| &h.action),
            Some(&Action::InlinePlugin(0))
        );
        let index = param_index(&app.state, 0, "loop_use").unwrap();
        let plugin = app.state.session.plugins.hosted[&0].plugin.clone();
        let id = plugin.lock().unwrap().param_info(index).unwrap().id;
        let before = plugin.lock().unwrap().param_value(id).unwrap();
        app.mouse_move(at.0, at.1);
        app.mouse_down();
        app.mouse_up();
        let after = plugin.lock().unwrap().param_value(id).unwrap();
        assert!(
            (after - before).abs() > 0.5,
            "the hosted parameter follows the editor"
        );

        app.act(Action::MinWin(Win::Hosted(0)));
        assert!(app.state.window_state(Win::Hosted(0)).unwrap().mini);
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, 0)
            .unwrap();
        assert!(!app.state.window_state(Win::Hosted(0)).unwrap().mini);
        app.act(Action::MinWin(Win::Hosted(0)));
        app.act(Action::MaxWin(Win::Hosted(0)));
        assert!(
            !app.state.is_max(Win::Hosted(0)),
            "the fixed sampler editor cannot maximize"
        );
        app.act(Action::CloseWin(Win::Hosted(0)));
        assert!(app.state.editor_host.inline(0).is_none());
    }

    #[test]
    fn canceling_a_preview_gesture_is_idempotent() {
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
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, 0)
            .unwrap();
        app.state.raise(Win::Hosted(0));
        app.state
            .editor_host
            .inline(0)
            .unwrap()
            .borrow_mut()
            .sampler_mut()
            .unwrap()
            .logic
            .view
            .tab = 1;
        let mut canvas = Canvas::new(1600, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let guard = app.state.editor_host.inline(0).unwrap().borrow();
        let editor = guard.sampler().unwrap();
        let key = editor
            .logic
            .hits
            .iter()
            .find(|h| matches!(h.t, view::Target::Key(_)))
            .unwrap();
        let at = editor.screen(key.r.cx(), key.r.cy());
        drop(guard);
        app.mouse_move(at.0, at.1);
        app.mouse_down();
        assert!(app.state.editor_host.inline(0).unwrap().borrow().dragging());
        app.cancel_inline_previews();
        app.cancel_inline_previews();
        assert!(!app.state.editor_host.inline(0).unwrap().borrow().dragging());
        assert!(app.drag.is_none());
    }

    #[test]
    fn double_clicking_the_wave_resets_its_view() {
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
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, 0)
            .unwrap();
        app.state.raise(Win::Hosted(0));
        {
            let mut guard = app.state.editor_host.inline(0).unwrap().borrow_mut();
            let editor = guard.sampler_mut().unwrap();
            editor.logic.view.wave_start = 0.2;
            editor.logic.view.wave_len = 0.5;
        }
        let mut canvas = Canvas::new(1600, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let guard = app.state.editor_host.inline(0).unwrap().borrow();
        let editor = guard.sampler().unwrap();
        let wave = editor
            .logic
            .hits
            .iter()
            .find(|h| matches!(h.t, view::Target::Wave(_)))
            .unwrap();
        let at = editor.screen(wave.r.cx(), wave.r.cy());
        drop(guard);
        app.mouse_move(at.0, at.1);
        app.mouse_down();
        app.mouse_up();
        app.mouse_down();
        app.mouse_up();
        let guard = app.state.editor_host.inline(0).unwrap().borrow();
        let editor = guard.sampler().unwrap();
        assert_eq!(
            (editor.logic.view.wave_start, editor.logic.view.wave_len),
            (0.0, 1.0)
        );
    }
}
