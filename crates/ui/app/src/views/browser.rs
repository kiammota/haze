// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Docked browser (left): four tabs, a tree of the project / plugin database / folders / favorites, drag sources.
// spec: ui/main-window.md §4, ui/browser.md (§4 options menu, §5 search, §6 dropped folders, §10 favorites, §11 index)

use std::path::{Path, PathBuf};

use ui::Rect;

use crate::app::{Action, State, Ui};
pub use crate::browser::{default_open, list_dir, Entry, Marquee};
use crate::icons::{self, Icon};

/// Row pitch and indent per depth level (spec: ui/browser.md §2).
pub const ROW_H: f32 = 23.0;
const INDENT: f32 = 13.0;
/// Top of the list area.
pub const LIST_Y: f32 = 142.0;
/// Bottom padding below the list or preview panel.
pub const FOOTER_H: f32 = 4.0;

pub use crate::browser::row_model::*;
pub use crate::browser::tree::*;

/// Height of the list viewport for a browser of height `h` (from `WORK_Y`).
pub fn list_h(s: &State) -> f32 {
    (s.browser_rect().bottom() - list_top(s) - FOOTER_H - info_h(&rows_cached(s), s)).max(0.0)
}

/// The selected disk entry, shown in the info panel (spec §6), unless it is a sample (its waveform panel, §7b).
fn info_path(rows: &[Row], s: &State) -> Option<PathBuf> {
    let k = s.browser_sel.as_deref()?;
    rows.iter()
        .find(|r| r.key == k && !matches!(r.item, Item::Sample(_)))?
        .path
        .clone()
}

/// The selected sample, whose waveform panel shows above the footer (spec §7b).
fn wave_of(rows: &[Row], s: &State) -> Option<String> {
    let k = s.browser_sel.as_deref()?;
    match &rows.iter().find(|r| r.key == k)?.item {
        Item::Sample(p) => Some(p.clone()),
        _ => None,
    }
}

/// The sample the waveform panel shows, if any (spec §7b).
pub fn wave_sample(s: &State) -> Option<String> {
    wave_of(&rows_cached(s), s)
}

/// The height the panel above the footer takes: the waveform panel's or the info panel's, else none.
fn info_h(rows: &[Row], s: &State) -> f32 {
    if wave_of(rows, s).is_some() {
        WAVE_SLOT
    } else if info_path(rows, s).is_some() {
        INFO_H
    } else {
        0.0
    }
}

/// The room the waveform panel takes above the footer (spec §7b): 4 px, the 101 px panel, 4 px.
const WAVE_SLOT: f32 = 109.0;
/// The waveform panel's height with its border.
const WAVE_H: f32 = 101.0;

/// The selected sample's waveform panel (spec §7b): the file's waveform, a loop and its cue markers when the file has
/// them, the play / stop button, the rate and bit depth, and the play cursor while the preview sounds.
fn paint_wave(ui: &mut Ui, s: &State, sample: &str, slot: Rect, list: Rect) {
    let t = ui.t;
    ui.c.fill_rect(slot, t.browser_tabs);
    let outer = Rect::new(list.x, slot.y + 4.0, list.w, WAVE_H);
    s.browser_wave_rect.set(Some(outer));
    let inner = Rect::new(outer.x + 1.0, outer.y + 1.0, outer.w - 2.0, outer.h - 2.0);
    let file = crate::plugins::resolve_sample(&s.session.settings, sample);
    let facts = {
        let mut cache = s.browser_facts.borrow_mut();
        match cache.as_ref() {
            Some((p, f)) if p == sample => f.clone(),
            _ => {
                let f = std::rc::Rc::new(crate::wav_facts::read(Path::new(&file)));
                *cache = Some((sample.to_string(), f.clone()));
                f
            }
        }
    };
    let looped = facts.sample_loop.is_some();
    ui.c.fill_rect(outer, t.s(0x0b1419));
    ui.c.fill_rect(inner, if looped { t.s(0x261c21) } else { t.s(0x131c21) });
    let hov = ui.hit(
        inner,
        Action::BrowserWave,
        "Click to play the sample from its start",
    );
    let wave = s.session.samples.display_wave(&s.session.settings, sample);
    let frames = wave.as_ref().map_or(0, |w| w.frames);
    let x_of = |frame: f64| inner.x + (frame / frames.max(1) as f64 * f64::from(inner.w)) as f32;
    if let Some(w) = &wave {
        // Shared multiresolution waveform painter: sample this overview at the canvas's device pixel density.
        let base = if looped { t.h(0xd68863) } else { t.h(0xb8856b) };
        let col = if hov {
            base.mix(t.s(0x131c21), 0.3)
        } else {
            base
        };
        let pcm = w.pcm();
        ui::kit::waveform::draw(
            ui.c,
            inner,
            f64::from(inner.x),
            w.frames,
            w.per,
            w.peaks.len(),
            pcm.as_ref().map(|sample| ui::kit::waveform::Pcm {
                left: &sample.left,
                right: &sample.right,
                mode: ui::kit::waveform::PcmMode::Stereo,
            }),
            0.0,
            w.frames as f64 / f64::from(inner.w.max(1.0)),
            (inner.h * 0.5 - 2.0).max(1.0),
            1.5,
            |_| 1.0,
            col.with_alpha(180),
            None,
            |a, b| w.range(a, b),
        );
        // The loop's ends, red; the cue markers, small orange triangles along the top.
        if let Some((a, b)) = facts.sample_loop {
            for f in [f64::from(a), f64::from(b) + 1.0] {
                let x = x_of(f).clamp(inner.x, inner.right() - 1.0).floor();
                ui.c.fill_rect(Rect::new(x, inner.y, 1.0, inner.h), t.s(0xed1313));
            }
        }
        for &c in &facts.cues {
            let x = x_of(f64::from(c)).floor() + 0.5;
            let y = inner.y;
            ui.c.fill_polygon(&[(x - 3.5, y), (x + 3.5, y), (x, y + 4.5)], t.h(0xea9049));
        }
    }
    // Canonical playhead cursor while the preview of this sample sounds.
    let play = s.browser_play.as_ref().filter(|p| p.path == sample);
    let at = play.and_then(|p| p.at(crate::anim::now()).map(|t| (t, p.file_secs)));
    if let Some((secs, len)) = at.filter(|(_, len)| *len > 0.0) {
        let x = (inner.x + secs / len * inner.w).clamp(inner.x + 1.0, inner.right() - 1.0);
        ui.c.push_clip(inner);
        ui::kit::playhead::draw_compact(
            ui.c,
            t,
            x,
            inner.y,
            inner.bottom(),
            true,
            ui::kit::playhead::phase(f64::from(secs) * 96.0),
        );
        ui.c.pop_clip();
    }
    // The button: ▶, or a square while the preview sounds.
    let b = Rect::new(outer.x + 4.0, outer.bottom() - 16.0, 24.0, 14.0);
    let bhov = ui.hit(
        b,
        Action::BrowserWavePlay,
        if at.is_some() && play.is_some_and(|p| p.full) {
            "Stop the preview"
        } else {
            "Play the sample"
        },
    );
    ui.c.fill_rrect(b, 2.0, t.s(0x0f1519));
    let face = if at.is_some() && play.is_some_and(|p| p.full) {
        t.h(0xda833a)
    } else {
        t.s(0x878787)
    };
    ui.c.fill_rrect(
        Rect::new(b.x + 1.0, b.y + 1.0, b.w - 2.0, b.h - 2.0),
        2.0,
        if bhov { face.shade(0.15) } else { face },
    );
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    if at.is_some() && play.is_some_and(|p| p.full) {
        ui.c.fill_rect(Rect::new(cx - 3.0, cy - 2.5, 6.0, 5.0), t.s(0x000000));
    } else {
        ui.c.fill_polygon(
            &[(cx - 2.5, cy - 3.0), (cx + 2.5, cy), (cx - 2.5, cy + 3.0)],
            t.s(0x000000),
        );
    }
    // Duration, sample rate, channels, BPM (when `acid` provides it), and bit depth, bottom right.
    if let Some(w) = &wave {
        let mut parts = Vec::new();
        if w.secs() > 0.0 {
            parts.push(crate::wav_facts::duration_text(w.secs()));
        }
        parts.push(crate::wav_facts::rate_text(w.rate));
        if let Some(ch) = facts.channels {
            parts.push(crate::wav_facts::channels_text(ch));
        }
        if let Some(beats) = facts.beats.filter(|_| w.secs() > 0.0) {
            parts.push(format!(
                "{} BPM",
                (f64::from(beats) * 60.0 / w.secs()).round()
            ));
        }
        parts.push(format!("{}bit", facts.pcm_bits.unwrap_or(32)));
        let info = parts.join(" · ");
        let f = ui::Font::new(12);
        ui.c.text_right(
            f,
            inner.right() - 5.0,
            outer.bottom() - 16.0,
            t.text_dim,
            &info,
        );
    }
}

/// `35 B`, `12.4 KB`, `2.29 MB` (spec §6).
pub fn size_text(n: u64) -> String {
    let f = n as f64;
    if n < 1024 {
        format!("{n} B")
    } else if f < 1024.0 * 1024.0 {
        format!("{:.2} KB", f / 1024.0)
    } else if f < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} MB", f / 1024.0 / 1024.0)
    } else {
        format!("{:.2} GB", f / 1024.0 / 1024.0 / 1024.0)
    }
}

/// Local `M/D/YYYY h:mm:ss AM` (spec §6).
pub fn date_text(t: std::time::SystemTime) -> String {
    let Some((y, mo, d, h, mi, se)) = local_time(t) else {
        return String::new();
    };
    let (h12, ap) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!("{mo}/{d}/{y} {h12}:{mi:02}:{se:02} {ap}")
}

/// A file time in the local time zone: (year, month, day, hour, minute, second).
fn local_time(t: std::time::SystemTime) -> Option<(u16, u16, u16, u16, u16, u16)> {
    use chrono::{Datelike, Timelike};
    let l = chrono::DateTime::<chrono::Local>::from(t);
    let n = |v: u32| u16::try_from(v).ok();
    Some((
        u16::try_from(l.year()).ok()?,
        n(l.month())?,
        n(l.day())?,
        n(l.hour())?,
        n(l.minute())?,
        n(l.second())?,
    ))
}

/// The info panel above the footer: title, date, size, path of the selected disk entry (spec §6).
fn paint_info(ui: &mut Ui, s: &State, path: &Path, r: Rect) {
    let t = ui.t;
    ui.c.fill_rect(r, t.browser_tabs);
    icons::draw(
        ui.c,
        Icon::FolderPlus,
        Rect::new(r.right() - 52.0, r.bottom() - 50.0, 44.0, 44.0),
        t.browser_tabs.shade(0.1),
    );
    let md = std::fs::metadata(path).ok();
    let dir = md.as_ref().is_some_and(|m| m.is_dir());
    let size = if dir {
        list_dir(s, path)
            .iter()
            .filter(|e| !e.dir)
            .map(|e| e.size)
            .sum()
    } else {
        md.as_ref().map_or(0, |m| m.len())
    };
    let date = md
        .and_then(|m| m.modified().ok())
        .map(date_text)
        .unwrap_or_default();
    let f = ui::Font::new(13);
    let (lx, vx, lh) = (r.x + 5.0, r.x + 40.0, 15.0);
    let vw = r.right() - vx - 4.0;
    let mut y = r.y + 3.0;
    let title = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    for (k, v) in [("Title", title), ("Date", date), ("Size", size_text(size))] {
        ui.c.text(f, lx, y, t.text_dim, k);
        ui.c.text_clip(f, vx, y, vw, t.text, &v);
        y += lh;
    }
    ui.c.text(f, lx, y, t.text_dim, "Path");
    // Wrap the path at any character (FL breaks mid-word too).
    let mut line = String::new();
    for ch in path.display().to_string().chars() {
        line.push(ch);
        if ui.c.text_width(f, &line) > vw {
            let last = line.pop().unwrap_or(' ');
            ui.c.text(f, vx, y, t.text, &line);
            y += lh;
            line = last.to_string();
            if y + lh > r.bottom() {
                return;
            }
        }
    }
    ui.c.text(f, vx, y, t.text, &line);
}

/// Top of the rows, below the category tabs and search field.
pub fn list_top(s: &State) -> f32 {
    s.browser_rect().y + LIST_Y + SEARCH_ROW - super::WORK_Y
}

const SEARCH_ROW: f32 = 38.0;

/// Largest useful scroll offset.
pub fn max_scroll(s: &State) -> f32 {
    {
        let r = rows_cached(s);
        (r.len() as f32 * ROW_H
            - (s.browser_rect().bottom() - list_top(s) - FOOTER_H - info_h(&r, s)).max(0.0))
        .max(0.0)
    }
}

/// The scroll's pause at either end (s) and speed (px/s).
const MARQUEE_WAIT: f32 = 1.0;
const MARQUEE_SPEED: f32 = 30.0;

/// How far a label cut by `over` px is scrolled `t` s into the hover: still, to its end, still, back to its start, and
/// again; whole px.
pub fn marquee_offset(t: f32, over: f32) -> f32 {
    if over <= 0.0 {
        return 0.0;
    }
    let run = over / MARQUEE_SPEED;
    let p = t.max(0.0) % (2.0 * (MARQUEE_WAIT + run));
    let out = (p - MARQUEE_WAIT).clamp(0.0, run);
    let back = (p - 2.0 * MARQUEE_WAIT - run).clamp(0.0, run);
    ((out - back) * MARQUEE_SPEED).round()
}

pub fn paint(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    // Measured with the browser top at `WORK_Y`; it moves up with a hidden toolbar (spec: ui/toolbar-menu.md §5).
    let dy = r.y - super::WORK_Y;
    let legacy = s.browser_legacy();
    let bw = (r.w - if legacy { SPLITTER } else { 0.0 }).max(0.0);
    let left = r.x;
    let right = left + bw;
    ui.hit(r, Action::Swallow, "");
    // Title bar (anchored to the browser top rect, uniform non-overlapping action buttons).
    let title_bar = Rect::new(left, 83.0 + dy, (bw - 1.0).max(0.0), 22.0);
    ui.c.fill_rect(title_bar, t.toolbar.mix(t.window_body, 0.35));
    let at = menu_at(s);
    let menu_open = s
        .playlist
        .popup
        .as_ref()
        .is_some_and(|p| p.x == at.0 && p.y == at.1);
    let btn_size = 18.0;
    let btn_y = (title_bar.cy() - btn_size * 0.5).round();
    let title_btns = [
        (
            Icon::ArrowRight,
            Action::BrowserMenu,
            "Browser options",
            menu_open,
        ),
        (
            Icon::ArrowUp,
            Action::BrowserCollapse,
            "Collapse structure (Ctrl+Up)",
            false,
        ),
        (
            Icon::Back,
            Action::BrowserReread,
            "Reread structure (Ctrl+R)",
            false,
        ),
    ];
    let mut bx = title_bar.x + 4.0;
    for (icon, action, hint, forced_on) in title_btns {
        let br = Rect::new(bx, btn_y, btn_size, btn_size);
        let is_menu = action == Action::BrowserMenu;
        let hov = ui.hit(br, action, hint);
        if hov || forced_on {
            ui.c.fill_rrect(br.inset(1.0), 3.0, t.browser_tab_outline.with_alpha(38));
            ui.c.stroke_rrect(br.inset(1.0), 3.0, 1.0, t.browser_tab_outline);
        }
        let icon_r = Rect::new((br.cx() - 6.0).round(), (br.cy() - 6.0).round(), 12.0, 12.0);
        let ink = if hov || forced_on {
            t.glyph
        } else {
            t.text_dim
        };
        if is_menu {
            ui.menu_caret(icon_r, br, hov, forced_on, ink);
        } else {
            icons::draw(ui.c, icon, icon_r, ink);
        }
        bx += btn_size + 2.0;
    }
    let title_x = bx + 4.0;
    let close_width = if legacy { 0.0 } else { 21.0 };
    ui.hit(
        Rect::new(
            title_x,
            title_bar.y,
            (title_bar.right() - title_x - close_width).max(0.0),
            title_bar.h,
        ),
        Action::WinDrag(crate::app::Win::Browser),
        "Drag to dock or float Browser",
    );
    let title_w = (title_bar.right() - title_x - close_width - 4.0).max(0.0);
    let title_font = ui::Font::new(14);
    let title_y = (title_bar.cy() - ui.c.line_height(title_font) * 0.5).round();
    ui.c.text_clip(title_font, title_x, title_y, title_w, t.text_dim, "Browser");
    if !legacy {
        let close = Rect::new(title_bar.right() - 20.0, btn_y, btn_size, btn_size);
        let action = Action::ToggleWin(crate::app::Win::Browser);
        let down = ui.down(close, &action);
        let hover = ui.hit(close, action, "Close Browser");
        ui::kit::title_button_back(ui.c, t, close, true, hover || down, down);
        icons::draw(
            ui.c,
            Icon::Close,
            close.inset(4.0),
            if hover { t.glyph } else { t.text_dim },
        );
    }

    // Tabs (spec ui/browser.md §1): evenly anchored across the browser strip width in both icon and label modes.
    let tabs_bar = Rect::new(left, 106.0 + dy, (bw - 1.0).max(0.0), 35.0);
    ui.c.fill_rect(tabs_bar, t.sunken.mix(t.window_body, 0.45));
    const TIPS: [&str; 4] = ["All", "Current project", "Plugin library", "Favorites"];
    let tab_font = ui::Font::new(13);
    let tab_pad_x = 4.0;
    let tab_w = ((tabs_bar.w - tab_pad_x * 2.0) / 4.0).max(16.0);
    let fits = TIPS
        .iter()
        .all(|n| ui.c.text_width(tab_font, n) + 10.0 <= tab_w);
    let names = match tabs_mode(s) {
        1 => false,
        2 => true,
        _ => fits,
    };
    for (i, icon) in [Icon::Wave, Icon::Page, Icon::Speaker, Icon::Star]
        .into_iter()
        .enumerate()
    {
        let cell = Rect::new(
            tabs_bar.x + tab_pad_x + tab_w * i as f32,
            tabs_bar.y + 3.0,
            tab_w,
            tabs_bar.h - 6.0,
        );
        let rr = if names {
            cell.inset(1.0)
        } else {
            let w = (tab_w - 6.0).clamp(28.0, 40.0);
            Rect::new((cell.cx() - w * 0.5).round(), cell.y, w, cell.h)
        };
        let hov = ui.hit(rr, Action::BrowserTab(i), TIPS[i]);
        let selected = i == s.browser_tab;
        if selected {
            ui.c.fill_rrect(rr, 4.0, t.accent.with_alpha(34));
            ui.c.stroke_rrect(rr, 4.0, 1.0, t.accent.with_alpha(95));
        } else if hov {
            ui.c.fill_rrect(rr, 4.0, t.window_border.with_alpha(46));
        }
        let c = if hov || selected {
            t.glyph
        } else {
            t.glyph.shade(-0.1)
        };
        if names {
            ui.c.push_clip(rr.inset(2.0));
            ui.c.text_center(tab_font, rr, c, TIPS[i]);
            ui.c.pop_clip();
        } else {
            let ir = Rect::new((rr.cx() - 9.0).round(), (rr.cy() - 9.0).round(), 18.0, 18.0);
            icons::draw(ui.c, icon, ir, c);
        }
    }
    // List.
    let top = list_top(s);
    let search_y = LIST_Y + dy + 5.0;
    ui.c.fill_rect(Rect::new(left, LIST_Y + dy, bw, SEARCH_ROW), t.window_body);
    let search = Rect::new(left + 13.0, search_y, (bw - 45.0).max(0.0), 28.0);
    crate::line_edit::SearchInput {
        rect: search,
        text: &s.browser_search,
        cursor: s.browser_search_cursor,
        anchor: s.browser_search_anchor,
        focused: s.browser_search_focus,
        placeholder: "Search...",
        action: Action::BrowserSearch,
        clear_action: Action::BrowserClear,
        hint: "Search the browser (Enter = find next, Esc = clear)".into(),
        view: &s.browser_search_view,
    }
    .paint(ui);
    let folders = Rect::new(search.right() + 4.0, search_y + 2.0, 24.0, 24.0);
    let hov = ui.hit(
        folders,
        Action::BrowserConfigure,
        "Configure browser extra search folders",
    );
    ui::kit::button(ui.c, t, folders, ui::kit::State::hover(hov));
    icons::draw(
        ui.c,
        Icon::FolderPlus,
        folders.inset(5.0),
        if hov { t.glyph } else { t.text_dim },
    );
    let rows = rows_cached(s);
    let info = info_path(&rows, s);
    let wave = wave_of(&rows, s);
    let ih = info_h(&rows, s);
    let list = Rect::span(left + 13.0, right - 1.0, top, r.bottom() - FOOTER_H - ih);
    ui.c.fill_rect(Rect::new(left, top, 13.0, list.h), t.window_body);
    ui.c.fill_rect(list, t.window_body);
    ui.hit(Rect::new(left, top, bw, list.h), Action::BrowserList, "");
    ui.c.push_clip(Rect::new(left, top, bw, list.h));
    let scroll = s
        .browser_scroll
        .min((rows.len() as f32 * ROW_H - list.h).max(0.0))
        .max(0.0);
    let sel = s.browser_sel.as_deref();
    let mut marquee = None;
    let search_pq = (!s.browser_search.trim().is_empty())
        .then(|| crate::fuzzy::PreparedQuery::new(&s.browser_search));
    let start = ((scroll / ROW_H).floor().max(0.0) as usize).min(rows.len());
    let end = (((scroll + list.h) / ROW_H).ceil().max(0.0) as usize + 1).min(rows.len());
    let mut root_group = rows[..start]
        .iter()
        .rev()
        .find(|row| row.depth == 0)
        .map(|row| row.cat);
    for (i, row) in rows[start..end]
        .iter()
        .enumerate()
        .map(|(k, r)| (start + k, r))
    {
        let y = top + ROW_H * i as f32 - scroll;
        if y + ROW_H < list.y || y > list.bottom() {
            continue;
        }
        let x = left + 13.0 + INDENT * f32::from(row.depth);
        let rect = Rect::new(left + 13.0, y, bw - 13.0, ROW_H);
        // A parameter row's hint carries its value (spec: plugins/plugin-parameters.md §6); read for the hovered row only.
        let hint = match row.item {
            Item::Param(key, index) if ui.hovering(rect) => {
                crate::params_ui::row_hint(s, key, index)
            }
            _ => row.label.clone(),
        };
        let hov = ui.hit(Rect::new(left, y, bw, ROW_H), Action::BrowserRow(i), hint);
        let is_selected = sel == Some(row.key.as_str());
        let selected = is_selected || crate::browser_pick::selected(s, &row.key);
        if selected {
            ui.c.fill_rrect(rect.inset(1.0), 4.0, t.accent.with_alpha(34));
        } else if hov {
            ui.c.fill_rrect(rect.inset(1.0), 4.0, t.window_border.with_alpha(46));
        }
        if row.depth == 0 {
            if root_group.is_some_and(|group| group != row.cat)
                && s.browser_search.trim().is_empty()
            {
                ui.c.fill_rect(
                    Rect::new(left + 16.0, y, (bw - 24.0).max(0.0), 1.0),
                    t.window_border.mix(t.window_body, 0.55),
                );
            }
            root_group = Some(row.cat);
        }
        let c = if matches!(row.item, Item::History(e) if s.session.history.undone(e)) {
            t.text_faint
        } else {
            t.text
        };
        if let Some(open) = row.open {
            let bounds = Rect::new(x - 12.0, y + ROW_H / 2.0 - 6.0, 12.0, 12.0);
            let angle = if open {
                std::f32::consts::FRAC_PI_2
            } else {
                0.0
            };
            ui::kit::menu_caret(ui.c, bounds, angle, t.text_dim);
        }
        icons::draw(ui.c, row.icon, Rect::new(x + 6.0, y + 3.0, 17.0, 17.0), c);
        if let Item::Sample(path) = &row.item {
            let level = s
                .browser_play
                .as_ref()
                .or(s.browser_fade.as_ref())
                .filter(|p| p.is_sample(path))
                .map_or(0.0, |p| p.level.sqrt());
            let cx = right - 8.0 - if is_favorite(s, row) { 16.0 } else { 0.0 };
            ui::kit::led_level(ui.c, t, cx, y + ROW_H / 2.0, 4.0, level);
        }
        // A favorite's star at the row's right end (§10); the label stops before it.
        let fav = is_favorite(s, row);
        if fav {
            let sc = if hov || sel == Some(row.key.as_str()) {
                t.glyph
            } else {
                t.text_dim
            };
            icons::draw(
                ui.c,
                Icon::Star,
                Rect::new(right - 19.0, y + 5.0, 13.0, 13.0),
                sc,
            );
        }
        let indicator_w = if matches!(row.item, Item::Sample(_)) {
            14.0
        } else {
            0.0
        };
        let font = ui::Font::new(14);
        let f = if row.bright { font.bold() } else { font };
        let w = right - 1.0 - x - 27.0 - if fav { 16.0 } else { 0.0 } - indicator_w;
        // The label level with the icon (both are centred on the row).
        let ty = y + ROW_H / 2.0 - ui.c.cap_mid(f);
        let over = ui.c.text_width(f, &row.label) - w;
        // Hovered, a label that does not fit scrolls (§9) rather than being cut.
        if hov && over > 0.0 {
            let now = crate::anim::now();
            let since = s
                .browser_marquee
                .borrow()
                .as_ref()
                .filter(|m| m.key == row.key)
                .map_or(now, |m| m.since);
            let off = marquee_offset(now.duration_since(since).as_secs_f32(), over);
            let lr = Rect::new(x + 25.0, y, w, ROW_H);
            ui.c.push_clip(lr);
            ui.c.text(f, lr.x - off, ty, c, &row.label);
            ui.c.pop_clip();
            marquee = Some(Marquee {
                key: row.key.clone(),
                since,
                rect: lr,
                over,
                off,
            });
            continue;
        }
        let label: std::borrow::Cow<'_, str> = if over > 0.0 && row.path.is_some() {
            std::borrow::Cow::Owned(middle_cut(ui, f, &row.label, w))
        } else {
            std::borrow::Cow::Borrowed(&row.label)
        };
        if let Some(ref pq) = search_pq
            && label.as_ref() == row.label.as_str()
        {
            let hi = crate::fuzzy::match_query(pq, &label, "")
                .map_or_else(Vec::new, |m| m.title_indices);
            super::draw_highlighted_text(ui.c, f, x + 25.0, ty, w, c, t.accent, &label, &hi);
        } else {
            ui.c.text_clip(f, x + 25.0, ty, w, c, &label);
        }
    }
    *s.browser_marquee.borrow_mut() = marquee;
    let indexing = opt(s, OPT_INDEX) && s.browser_index.building();
    let empty: &[&str] = if s.browser_search.is_empty() {
        &[
            "No favorites yet: right-click a",
            "file or a plugin, tick Favorite",
        ]
    } else if indexing {
        &["No matches yet (indexing folders)"]
    } else {
        &["No matches"]
    };
    if rows.is_empty() && (s.browser_tab == FAV_TAB || !s.browser_search.is_empty()) {
        for (k, line) in empty.iter().enumerate() {
            ui.c.text(
                ui::Font::new(14).italic(),
                left + 22.0,
                top + 6.0 + 18.0 * k as f32,
                t.text_faint,
                line,
            );
        }
    }
    ui.c.pop_clip();
    if let Some(sample) = &wave {
        paint_wave(ui, s, sample, Rect::new(left, list.bottom(), bw, ih), list);
    } else if let Some(p) = &info {
        s.browser_wave_rect.set(None);
        paint_info(ui, s, p, Rect::new(left, list.bottom(), bw, ih));
    } else {
        s.browser_wave_rect.set(None);
    }
    // The tree owns the divider for a docked browser.
    if !legacy {
        if s.browser_float.is_some() && !s.dock_manages(crate::app::Win::Browser) {
            use crate::app::{EDGE_B, EDGE_L, EDGE_R, EDGE_T};
            let edge = 5.0;
            for (rect, edges) in [
                (Rect::new(r.x, r.y, edge, r.h), EDGE_L),
                (Rect::new(r.x, r.y, r.w, edge), EDGE_T),
                (Rect::new(r.right() - edge, r.y, edge, r.h), EDGE_R),
                (Rect::new(r.x, r.bottom() - edge, r.w, edge), EDGE_B),
                (Rect::new(r.x, r.y, edge, edge), EDGE_L | EDGE_T),
                (
                    Rect::new(r.right() - edge, r.y, edge, edge),
                    EDGE_R | EDGE_T,
                ),
                (
                    Rect::new(r.x, r.bottom() - edge, edge, edge),
                    EDGE_L | EDGE_B,
                ),
                (
                    Rect::new(r.right() - edge, r.bottom() - edge, edge, edge),
                    EDGE_R | EDGE_B,
                ),
            ] {
                ui.hit(rect, Action::BrowserFloatResize(edges), "Resize Browser");
            }
        }
        return;
    }
    // Splitter: drags the browser's width (§9).
    ui.c.fill_rect(Rect::new(bw, r.y, 6.0, r.h), t.splitter);
    ui.c.fill_rect(Rect::new(bw + 6.0, r.y, 2.0, r.h), t.splitter_dark);
    ui.hit(
        Rect::new(bw, r.y, SPLITTER, r.h),
        Action::BrowserSplitter,
        "Browser: drag to resize, double-click for the default width",
    );
}

/// The splitter's width right of the browser panel.
const SPLITTER: f32 = 8.0;

/// A long disk name shortened in the middle with ".." to fit `w` (FL screenshots, spec §6).
fn middle_cut(ui: &mut Ui, f: ui::Font, text: &str, w: f32) -> String {
    if ui.c.text_width(f, text) <= w {
        return text.to_string();
    }
    let ch: Vec<char> = text.chars().collect();
    for keep in (1..ch.len()).rev() {
        let head = keep.div_ceil(2);
        let s: String = ch[..head]
            .iter()
            .chain([&'.', &'.'])
            .chain(&ch[ch.len() - (keep - head)..])
            .collect();
        if ui.c.text_width(f, &s) <= w {
            return s;
        }
    }
    String::new()
}

/// Where the options menu opens (just below the title bar's ▸, spec §4).
pub fn menu_at(s: &State) -> (f32, f32) {
    let r = s.browser_rect();
    (r.x + 1.0, r.y + 105.0 - super::WORK_Y)
}

/// Conservative dirty rect for a drag card at `(x, y)` inside `screen`.
pub fn ghost_rect(x: f32, y: f32, has_waveform: bool, screen: (f32, f32)) -> Rect {
    super::drag_preview::damage_bounds(x, y, has_waveform, screen)
}

/// Paints the active drag preview card beside the pointer.
pub fn paint_ghost(ui: &mut Ui, s: &State) {
    super::drag_preview::paint_cursor(ui, s);
}

/// Unified FL Studio-style placement preview bar for the Playlist.
pub fn paint_playlist_drop_preview(ui: &mut Ui, r: Rect, alpha: f32) {
    super::drag_preview::paint_playlist_clip_cue(ui, r, alpha, None);
}

/// The drop target outline/cue on window `win`.
pub fn paint_drop_glows(ui: &mut Ui, s: &State, win: crate::app::Win) {
    super::drag_preview::paint_drop_targets(ui, s, win);
}

/// In-place opacity fade-out for a cancelled drag in window `win`.
pub fn paint_fall(ui: &mut Ui, s: &State, win: Option<crate::app::Win>) {
    super::drag_preview::paint_cancel(ui, s, win);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// My projects lists the user's projects folder, as FL lists its own: each project's folder and the backups, which
    /// open like any folder.
    #[test]
    fn my_projects_lists_the_users_projects_folder() {
        let dir = std::env::temp_dir().join(format!("os_myprojects_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Song").join("Samples")).unwrap();
        std::fs::write(dir.join("Song").join("Song.lemon"), b"x").unwrap();
        std::fs::create_dir_all(dir.join("Backup")).unwrap();
        crate::save_form::TEST_ROOT.with(|d| *d.borrow_mut() = Some(dir.clone()));
        let mut app = crate::app::App::new(None);
        let key = format!("0:{MY_PROJECTS}");
        assert!(
            rows(&app.state).iter().any(|r| r.key == key),
            "a root of the All tab"
        );
        app.state.browser_open.insert(key.clone());
        app.state.browser_open.insert(format!("{key}/Song"));
        let labels: Vec<String> = rows(&app.state).into_iter().map(|r| r.label).collect();
        for want in ["Backup", "Song", "Song.lemon"] {
            assert!(labels.iter().any(|l| l == want), "{want} in {labels:?}");
        }
        crate::save_form::TEST_ROOT.with(|d| *d.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// File dates read in the local time zone on every platform (spec §6): within a day of the UTC date.
    #[test]
    fn dates_are_local_and_twelve_hour() {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000); // 2023-11-14 22:13:20 UTC
        let text = date_text(t);
        assert!(
            text.contains("/2023 ") && (text.starts_with("11/14/") || text.starts_with("11/15/")),
            "{text}"
        );
        assert!(text.ends_with(" AM") || text.ends_with(" PM"), "{text}");
        assert_eq!(size_text(1536), "1.50 KB");
    }

    /// A long label's scroll (§9): still for a second, 30 px/s to its end, still, back to its start, and again.
    #[test]
    fn long_labels_scroll_to_the_end_and_back() {
        let over = 60.0;
        let at = |t: f32| marquee_offset(t, over);
        assert_eq!(
            [at(0.5), at(2.0), at(3.5), at(5.0), at(6.0), at(8.0)],
            [0.0, 30.0, 60.0, 30.0, 0.0, 30.0]
        );
        assert_eq!(marquee_offset(3.0, 0.0), 0.0, "a label that fits stays");
    }
}
