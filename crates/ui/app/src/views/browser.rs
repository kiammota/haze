// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Docked browser (left): four tabs, a tree of the project / plugin database / folders / favorites, drag sources.
// spec: ui/main-window.md §4, ui/browser.md (§4 options menu, §5 search, §6 dropped folders, §10 favorites, §11 index)

use std::path::{Path, PathBuf};

use ui::{Color, Rect};

use crate::app::{Action, State, Ui};
pub use crate::browser::{default_open, list_dir, Entry, Marquee};
use crate::icons::{self, Icon};

/// Row pitch and indent per depth level (spec: ui/browser.md §2).
pub const ROW_H: f32 = 23.0;
const INDENT: f32 = 13.0;
/// Top of the list area.
pub const LIST_Y: f32 = 142.0;
/// Footer height below the list.
pub const FOOTER_H: f32 = 28.0;

pub use crate::browser::row_model::*;
pub use crate::browser::tree::*;
use crate::browser::{FILE, FOLDER};

/// Height of the list viewport for a browser of height `h` (from `WORK_Y`).
pub fn list_h(s: &State) -> f32 {
    (s.screen.1 - list_top(s) - FOOTER_H - info_h(&rows(s), s)).max(0.0)
}

/// The selected disk entry, shown in the info panel (spec §6), unless it is a sample (its waveform panel, §7b).
fn info_path(rows: &[Row], s: &State) -> Option<PathBuf> {
    let k = s.browser_sel.as_deref()?;
    rows.iter().find(|r| r.key == k && !matches!(r.item, Item::Sample(_)))?.path.clone()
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
    wave_of(&rows(s), s)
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
    let hov = ui.hit(inner, Action::BrowserWave, "Click to play the sample from its start");
    let wave = s.session.samples.wave(&s.session.settings, sample);
    let frames = wave.as_ref().map_or(0, |w| w.frames);
    let x_of = |frame: f64| inner.x + (frame / frames.max(1) as f64 * f64::from(inner.w)) as f32;
    if let Some(w) = &wave {
        // One column per pixel: the lowest to the highest value under it, as one band about the middle row.
        let base = if looped { t.h(0xd68863) } else { t.h(0xb8856b) };
        let col = if hov { base.mix(t.s(0x131c21), 0.3) } else { base };
        let mid = inner.y + inner.h * 0.5;
        let amp = (inner.h * 0.5 - 2.0).max(1.0);
        let n = (inner.w.ceil() as usize).max(1);
        if !w.peaks.is_empty() {
            let mut upper = Vec::with_capacity(n);
            let mut lower = Vec::with_capacity(n);
            let mut trace = Vec::with_capacity(n);
            for i in 0..n {
                let a = (i * w.peaks.len() / n).min(w.peaks.len() - 1);
                let b = (((i + 1) * w.peaks.len() / n).max(a + 1)).min(w.peaks.len());
                let (lo, hi) = w.range(a, b).expect("a waveform column has at least one peak");
                let x = inner.x + i as f32 + 0.5;
                let y_hi = mid - hi.clamp(-1.0, 1.0) * amp;
                let y_lo = mid - lo.clamp(-1.0, 1.0) * amp;
                upper.push((x, y_hi));
                lower.push((x, y_lo));
                trace.push((x, (y_hi + y_lo) * 0.5));
            }
            ui.c.push_clip(inner);
            let mut poly = upper;
            poly.extend(lower.into_iter().rev());
            ui.c.fill_polygon(&poly, col.with_alpha(180));
            ui.c.polyline_smooth(&trace, 1.5, col);
            ui.c.pop_clip();
        }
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
    // The play cursor, with a trail fading behind it, while the preview of this sample sounds.
    let play = s.browser_play.as_ref().filter(|p| p.path == sample);
    let at = play.and_then(|p| p.at(crate::anim::now()).map(|t| (t, p.file_secs)));
    if let Some((secs, len)) = at.filter(|(_, len)| *len > 0.0) {
        let x = (inner.x + secs / len * inner.w).floor().min(inner.right() - 1.0);
        ui.c.push_clip(inner);
        const TRAIL: usize = 24;
        for k in 1..=TRAIL {
            let u = 1.0 - k as f32 / (TRAIL + 1) as f32;
            ui.c.fill_rect(
                Rect::new(x - k as f32, inner.y, 1.0, inner.h),
                t.h(0x9d7a54).with_alpha((u * u * 150.0) as u8),
            );
        }
        ui.c.fill_rect(Rect::new(x, inner.y, 1.0, inner.h), t.h(0xf8bc7e));
        ui.c.pop_clip();
    }
    // The button: ▶, or a square while the preview sounds.
    let b = Rect::new(outer.x + 4.0, outer.bottom() - 16.0, 24.0, 14.0);
    let bhov = ui.hit(b, Action::BrowserWavePlay, if at.is_some() { "Stop the preview" } else { "Play the sample" });
    ui.c.fill_rrect(b, 2.0, t.s(0x0f1519));
    let face = if at.is_some() { t.h(0xda833a) } else { t.s(0x878787) };
    ui.c.fill_rrect(
        Rect::new(b.x + 1.0, b.y + 1.0, b.w - 2.0, b.h - 2.0),
        2.0,
        if bhov { face.shade(0.15) } else { face },
    );
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    if at.is_some() {
        ui.c.fill_rect(Rect::new(cx - 3.0, cy - 2.5, 6.0, 5.0), t.s(0x000000));
    } else {
        ui.c.fill_polygon(&[(cx - 2.5, cy - 3.0), (cx + 2.5, cy), (cx - 2.5, cy + 3.0)], t.s(0x000000));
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
            parts.push(format!("{} BPM", (f64::from(beats) * 60.0 / w.secs()).round()));
        }
        parts.push(format!("{}bit", facts.pcm_bits.unwrap_or(32)));
        let info = parts.join(" · ");
        let f = ui::Font::new(12);
        ui.c.text_right(f, inner.right() - 5.0, outer.bottom() - 16.0, t.text_dim, &info);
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
    let Some((y, mo, d, h, mi, se)) = local_time(t) else { return String::new() };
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
    Some((u16::try_from(l.year()).ok()?, n(l.month())?, n(l.day())?, n(l.hour())?, n(l.minute())?, n(l.second())?))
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
        list_dir(s, path).iter().filter(|e| !e.dir).map(|e| e.size).sum()
    } else {
        md.as_ref().map_or(0, |m| m.len())
    };
    let date = md.and_then(|m| m.modified().ok()).map(date_text).unwrap_or_default();
    let f = ui::Font::new(13);
    let (lx, vx, lh) = (r.x + 5.0, r.x + 40.0, 15.0);
    let vw = r.right() - vx - 4.0;
    let mut y = r.y + 3.0;
    let title =
        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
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

/// Top of the rows: below the search box when "Search box on top" is on (spec §4).
pub fn list_top(s: &State) -> f32 {
    let lift = super::work_y(s) - super::WORK_Y;
    lift + if opt(s, OPT_TOP) { LIST_Y + SEARCH_ROW } else { LIST_Y }
}

/// Height of the search row above the list ("Search box on top").
const SEARCH_ROW: f32 = 27.0;

/// Largest useful scroll offset.
pub fn max_scroll(s: &State) -> f32 {
    (rows(s).len() as f32 * ROW_H - list_h(s)).max(0.0)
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
    // The panel left of the splitter: 201 px measured, wider as the splitter is dragged (§9).
    let bw = r.w - SPLITTER;
    ui.hit(r, Action::Swallow, "");
    // Title bar.
    ui.c.fill_rect(Rect::span(0.0, bw - 1.0, 83.0 + dy, 105.0 + dy), t.browser_title);
    let at = menu_at(s);
    let menu_open = s.playlist.popup.as_ref().is_some_and(|p| p.x == at.0 && p.y == at.1);
    let mhov = ui.hit(Rect::new(2.0, 85.0 + dy, 16.0, 18.0), Action::BrowserMenu, "Browser options");
    if mhov || menu_open {
        ui.c.stroke_rrect(Rect::new(3.0, 86.0 + dy, 15.0, 16.0), 2.0, 1.2, t.browser_tab_outline);
    }
    icons::draw(
        ui.c,
        Icon::ArrowRight,
        Rect::new(5.0, 87.0 + dy, 12.0, 14.0),
        if mhov || menu_open { t.glyph } else { t.text_dim },
    );
    // Collapse structure and Reread structure (spec §4, "Title-bar icons"): outlined like the ▸ while hovered.
    for (r, icon, action, hint) in [
        (
            Rect::new(17.0, 85.0 + dy, 16.0, 18.0),
            Icon::ArrowUp,
            Action::BrowserCollapse,
            "Collapse structure (Ctrl+Up)",
        ),
        (Rect::new(33.0, 85.0 + dy, 15.0, 18.0), Icon::Back, Action::BrowserReread, "Reread structure (Ctrl+R)"),
    ] {
        let hov = ui.hit(r, action, hint);
        if hov {
            ui.c.stroke_rrect(Rect::new(r.x + 1.0, 86.0 + dy, r.w - 1.0, 16.0), 2.0, 1.2, t.browser_tab_outline);
        }
        icons::draw(ui.c, icon, Rect::new(r.x + 1.0, 87.0 + dy, 12.0, 14.0), if hov { t.glyph } else { t.text_dim });
    }
    // Level with the arrows before it (their middle is y 94).
    ui.c.text_mid(ui::Font::new(14), 52.0, 94.0 + dy, t.text_dim, "Browser");
    // Tabs (spec ui/browser.md §1): FL's five without Online content, sharing the strip.
    ui.c.fill_rect(Rect::span(0.0, bw - 1.0, 106.0 + dy, 141.0 + dy), t.browser_tabs);
    const TIPS: [&str; 4] = ["All", "Current project", "Plugin library", "Favorites"];
    // Show icons and text on tabs ▸ (§4): names share the strip's width; Auto shows them once every name fits its
    // tab, icons otherwise.
    let tab_font = ui::Font::new(13);
    let tab_w = (bw - 4.0) / 4.0;
    let fits = TIPS.iter().all(|n| ui.c.text_width(tab_font, n) + 10.0 <= tab_w);
    let names = match tabs_mode(s) {
        1 => false,
        2 => true,
        _ => fits,
    };
    for (i, icon) in [Icon::Wave, Icon::Page, Icon::Speaker, Icon::Star].into_iter().enumerate() {
        let cx = if names { 2.0 + tab_w * (i as f32 + 0.5) } else { 25.0 + 50.0 * i as f32 };
        let rr = if names {
            Rect::new(cx - tab_w / 2.0 + 1.0, 108.0 + dy, tab_w - 2.0, 30.0)
        } else {
            Rect::new(cx - 18.0, 108.0 + dy, 36.0, 30.0)
        };
        let hov = ui.hit(rr, Action::BrowserTab(i), TIPS[i]);
        if i == s.browser_tab {
            ui.c.stroke_rrect(rr, 4.0, 1.5, t.browser_tab_outline);
        }
        let c = if hov || i == s.browser_tab { t.glyph } else { t.glyph.shade(-0.1) };
        if names {
            let w = ui.c.text_width(tab_font, TIPS[i]).min(rr.w - 6.0);
            ui.c.push_clip(rr.inset(2.0));
            ui.c.text_mid(tab_font, cx - w / 2.0, 123.0 + dy, c, TIPS[i]);
            ui.c.pop_clip();
        } else {
            icons::draw(ui.c, icon, Rect::new(cx - 9.0, 114.0 + dy, 18.0, 18.0), c);
        }
    }
    // List.
    let top = list_top(s);
    let search_on_top = opt(s, OPT_TOP);
    if search_on_top {
        ui.c.fill_rect(Rect::new(0.0, LIST_Y + dy, bw, SEARCH_ROW), t.browser_footer);
        search_box(ui, s, Rect::new(13.0, LIST_Y + dy + 4.0, bw - 38.0, 20.0));
    }
    let rows = rows(s);
    let info = info_path(&rows, s);
    let wave = wave_of(&rows, s);
    let ih = info_h(&rows, s);
    let list = Rect::span(13.0, bw - 1.0, top, r.bottom() - FOOTER_H - ih);
    ui.c.fill_rect(Rect::new(0.0, top, 13.0, list.h), t.browser_tabs.shade(0.02));
    ui.c.fill_rect(list, t.browser_list);
    ui.hit(Rect::new(0.0, top, bw, list.h), Action::BrowserList, "");
    ui.c.push_clip(Rect::new(0.0, top, bw, list.h));
    let cats: [Color; 2] = [t.cat_project, t.cat_plugin_db];
    let scroll = s.browser_scroll.min((rows.len() as f32 * ROW_H - list.h).max(0.0)).max(0.0);
    let sel = s.browser_sel.as_deref();
    let mut marquee = None;
    for (i, row) in rows.iter().enumerate() {
        let y = top + ROW_H * i as f32 - scroll;
        if y + ROW_H < list.y || y > list.bottom() {
            continue;
        }
        let x = 13.0 + INDENT * f32::from(row.depth);
        let rect = Rect::new(13.0, y, bw - 13.0, ROW_H);
        // A parameter row's hint carries its value (spec: plugins/plugin-parameters.md §6); read for the hovered row only.
        let hint = match row.item {
            Item::Param(key, index) if ui.hovering(rect) => crate::params_ui::row_hint(s, key, index),
            _ => row.label.clone(),
        };
        let hov = ui.hit(rect, Action::BrowserRow(i), hint);
        let is_selected = sel == Some(row.key.as_str());
        if is_selected || hov || crate::browser_pick::selected(s, &row.key) {
            ui.c.fill_rect(rect, t.browser_row_hi);
        }
        if is_selected {
            // FL Studio-style selection triangle in the left gutter, aligned with the selected row.
            let cy = y + ROW_H / 2.0;
            ui.c.fill_polygon(&[(4.0, cy - 4.0), (4.0, cy + 4.0), (9.0, cy)], t.browser_search);
        }
        let base = match row.cat {
            FOLDER => t.browser_folder,
            FILE => t.text.shade(-0.08),
            c => cats[usize::from(c).min(1)],
        };
        let c = if row.bright {
            base.shade(0.12)
        } else if row.depth > 0 {
            base.shade(-0.06)
        } else {
            base
        };
        let c = if matches!(row.item, Item::History(e) if s.session.history.undone(e)) { t.text_faint } else { c };
        // Expander: only an opened node shows its ▾ in the gutter (FL screenshots, spec §2).
        if row.open == Some(true) && s.browser_search.is_empty() {
            let (ax, cy) = (x - 9.0, y + ROW_H / 2.0);
            for k in 0..4 {
                let k = k as f32;
                ui.c.fill_rect(Rect::new(ax + k, cy - 2.0 + k, 7.0 - 2.0 * k, 1.0), t.text_dim);
            }
        }
        // File-type tints (spec §6): audio / project orange, MIDI blue.
        let ic = match row.icon {
            Icon::FileAudio | Icon::FileProject => t.browser_search,
            Icon::PianoRoll if row.cat == FILE => t.cat_plugin_db,
            _ => c,
        };
        icons::draw(ui.c, row.icon, Rect::new(x + 6.0, y + 3.0, 17.0, 17.0), ic);
        if let Item::Sample(path) = &row.item {
            let level = s
                .browser_play
                .as_ref()
                .or(s.browser_fade.as_ref())
                .filter(|p| p.is_sample(path))
                .map_or(0.0, |p| p.level.sqrt());
            let cx = bw - 8.0 - if is_favorite(s, row) { 16.0 } else { 0.0 };
            ui::kit::led_level(ui.c, t, cx, y + ROW_H / 2.0, 4.0, level);
        }
        // A favorite's star at the row's right end (§10); the label stops before it.
        let fav = is_favorite(s, row);
        if fav {
            let sc = if hov || sel == Some(row.key.as_str()) { t.glyph } else { t.text_dim };
            icons::draw(ui.c, Icon::Star, Rect::new(bw - 19.0, y + 5.0, 13.0, 13.0), sc);
        }
        let indicator_w = if matches!(row.item, Item::Sample(_)) { 14.0 } else { 0.0 };
        let (f, w) = (ui::Font::new(17), bw - 1.0 - x - 27.0 - if fav { 16.0 } else { 0.0 } - indicator_w);
        // The label level with the icon (both are centred on the row).
        let ty = y + ROW_H / 2.0 - ui.c.cap_mid(f);
        let over = ui.c.text_width(f, &row.label) - w;
        // Hovered, a label that does not fit scrolls (§9) rather than being cut.
        if hov && over > 0.0 {
            let now = crate::anim::now();
            let since = s.browser_marquee.borrow().as_ref().filter(|m| m.key == row.key).map_or(now, |m| m.since);
            let off = marquee_offset(now.duration_since(since).as_secs_f32(), over);
            let lr = Rect::new(x + 25.0, y, w, ROW_H);
            ui.c.push_clip(lr);
            ui.c.text(f, lr.x - off, ty, c, &row.label);
            ui.c.pop_clip();
            marquee = Some(Marquee { key: row.key.clone(), since, rect: lr, over, off });
            continue;
        }
        let label = if row.path.is_some() { middle_cut(ui, f, &row.label, w) } else { row.label.clone() };
        ui.c.text_clip(f, x + 25.0, ty, w, c, &label);
    }
    *s.browser_marquee.borrow_mut() = marquee;
    let indexing = opt(s, OPT_INDEX) && s.browser_index.building();
    let empty: &[&str] = if s.browser_search.is_empty() {
        &["No favorites yet: right-click a", "file or a plugin, tick Favorite"]
    } else if indexing {
        &["No matches yet (indexing folders)"]
    } else {
        &["No matches"]
    };
    if rows.is_empty() && (s.browser_tab == FAV_TAB || !s.browser_search.is_empty()) {
        for (k, line) in empty.iter().enumerate() {
            ui.c.text(ui::Font::new(14).italic(), 22.0, top + 6.0 + 18.0 * k as f32, t.text_faint, line);
        }
    }
    ui.c.pop_clip();
    if let Some(sample) = &wave {
        paint_wave(ui, s, sample, Rect::new(0.0, list.bottom(), bw, ih), list);
    } else if let Some(p) = &info {
        s.browser_wave_rect.set(None);
        paint_info(ui, s, p, Rect::new(0.0, list.bottom(), bw, ih));
    } else {
        s.browser_wave_rect.set(None);
    }
    // Footer: the search field takes the width the splitter adds.
    let fy = r.bottom() - 27.0;
    ui.c.fill_rect(Rect::new(0.0, fy, bw, 27.0), t.browser_footer);
    // Tags: not available yet, greyed out.
    let tags = Rect::new(13.0, fy + 4.0, 41.0, 20.0);
    ui.off(tags, "Tags");
    ui.c.fill_rrect(tags, 3.0, t.sunken);
    ui.c.text_center(ui::Font::condensed(11, 6).bold(), tags, ui.t.tx(0xc0c8cc), "TAGS");
    ui.veil(tags, t.browser_footer);
    let field = Rect::new(57.0, fy + 4.0, bw - 82.0, 20.0);
    if !search_on_top {
        search_box(ui, s, field);
    } else {
        ui.c.fill_rrect(field, 3.0, t.sunken);
    }
    icons::draw(ui.c, Icon::Folder, Rect::new(field.right() - 18.0, fy + 7.0, 14.0, 14.0), t.text_faint);
    let glass = Rect::new(bw - 23.0, fy + 3.0, 21.0, 21.0);
    // With text in the box the magnifier becomes a cross that clears it (§5).
    if s.browser_search.is_empty() {
        let hov = ui.hit(glass, Action::BrowserSearch, "Search the browser (Enter = find next, Esc = clear)");
        icons::draw(
            ui.c,
            Icon::Search,
            Rect::new(glass.x + 2.0, fy + 5.0, 17.0, 17.0),
            if hov { t.browser_search.shade(0.2) } else { t.browser_search },
        );
    } else {
        let hov = ui.hit(glass, Action::BrowserClear, "Clear the search");
        icons::draw(
            ui.c,
            Icon::Close,
            Rect::new(glass.x + 3.0, fy + 6.0, 15.0, 15.0),
            if hov { t.browser_search.shade(0.2) } else { t.browser_search },
        );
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
        let s: String = ch[..head].iter().chain([&'.', &'.']).chain(&ch[ch.len() - (keep - head)..]).collect();
        if ui.c.text_width(f, &s) <= w {
            return s;
        }
    }
    String::new()
}

/// Where the options menu opens (just below the title bar's ▸, spec §4).
pub fn menu_at(s: &State) -> (f32, f32) {
    (1.0, 105.0 + super::work_y(s) - super::WORK_Y)
}

/// The search field (spec §5): editable text with caret, selection highlight, and cursor-following scroll.
fn search_box(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    ui.hit(r, Action::BrowserSearch, "Search the browser (Enter = find next, Esc = clear)");
    ui.c.fill_rrect(r, 3.0, t.sunken);
    if s.browser_search_focus {
        ui.c.stroke_rrect(r, 3.0, 1.0, t.browser_search);
    }
    let style = crate::line_edit::Style {
        font: ui::Font::new(14),
        text: t.glyph,
        sel_bg: t.browser_search.with_alpha(96),
        sel_text: None,
        caret: t.glyph,
        caret_w: 1.5,
        sel_pad_x: 0.0,
        sel_inset_y: 2.0,
        caret_inset_y: 2.0,
    };
    let clip = Rect::new(r.x + 5.0, r.y + 1.0, (r.w - 26.0).max(0.0), r.h - 2.0);
    let cache = crate::line_edit::ViewCache {
        rect: &s.browser_search_rect,
        scroll: &s.browser_search_scroll,
        xs: &s.browser_search_xs,
        hit_rect: r,
    };
    crate::line_edit::draw(
        ui,
        style,
        clip,
        r.y + 1.0,
        &s.browser_search,
        s.browser_search_cursor,
        s.browser_search_anchor,
        s.browser_search_focus,
        Some(cache),
    );
}

/// Everything the drag tag can cover with the mouse at (x, y), however it swings.
pub fn ghost_rect(x: f32, y: f32) -> Rect {
    crate::motion::tag_reach(x, y)
}

/// The tag that follows the cursor during a browser drag (spec §3): a card with the item's name hanging by its top
/// centre just below and right of the mouse, slightly see-through, with a soft shadow. From Animations ▸ Polished up
/// it swings after the mouse like a sign on a nail (spec: ui/animations.md §4.1, `crate::motion`); below, it hangs
/// rigid.
pub fn paint_ghost(ui: &mut Ui, s: &State) {
    if let Some((label, x, y)) = &s.browser_drag {
        let angle = s.motion.borrow().tag_angle();
        paint_tag(ui, label, *x, *y, angle, 0.9);
    }
}

/// Unified FL Studio-style placement preview bar for the Playlist, shared by internal Browser drags
/// and external OS file drops. Uses 1 px columns with smoothstep easing for a seamless fade-out tail.
pub fn paint_playlist_drop_preview(ui: &mut Ui, r: Rect, alpha: f32) {
    if r.w < 1.0 || r.h < 1.0 || alpha <= 0.0 {
        return;
    }
    let base = ui.t.tx(0xd8dee2);
    let peak_alpha = (alpha * 68.0).clamp(0.0, 255.0);
    let fade_w = (r.w * 0.24).clamp(0.0, 36.0).min(r.w);
    let solid_w = (r.w - fade_w).max(0.0);
    if solid_w > 0.0 {
        ui.c.fill_rect(Rect::new(r.x, r.y, solid_w, r.h), base.with_alpha(peak_alpha.round() as u8));
    }
    let cols = fade_w.ceil() as usize;
    if cols > 0 {
        let inv = 1.0 / cols as f32;
        for i in 0..cols {
            let u = (i as f32 + 0.5) * inv;
            let ease = 1.0 - u * u * (3.0 - 2.0 * u);
            let col_x = r.x + solid_w + i as f32;
            let col_w = (r.right() - col_x).min(1.0);
            if col_w <= 0.0 {
                break;
            }
            let a = (peak_alpha * ease).round() as u8;
            if a > 0 {
                ui.c.fill_rect(Rect::new(col_x, r.y, col_w, r.h), base.with_alpha(a));
            }
        }
    }
    ui.c.fill_rect(Rect::new(r.x, r.y, 1.0, r.h), ui.t.tx(0xeaf0f4).with_alpha((alpha * 120.0).round() as u8));
}

/// The preview/glow on where a browser drag would drop in window `win`:
/// - on the Playlist, delegates to `paint_playlist_drop_preview` (same renderer as OS file drops);
/// - on the Mixer or Channel Rack, keeps a faint accent wash with an outline.
pub fn paint_drop_glows(ui: &mut Ui, s: &State, win: crate::app::Win) {
    let glows = s.motion.borrow_mut().drop_glows(s.drop_on, win);
    for (r, a) in glows {
        if win == crate::app::Win::Playlist {
            paint_playlist_drop_preview(ui, r, a);
        } else {
            let c = ui.t.accent;
            ui.c.fill_rect(r, c.with_alpha((a * 26.0) as u8));
            ui.c.stroke_rrect(r.inset(0.75), 2.0, 1.5, c.with_alpha((a * 200.0) as u8));
        }
    }
}

/// The tag of a cancelled drag in window `win` (None: the main one), falling away (spec: ui/animations.md §4.1).
pub fn paint_fall(ui: &mut Ui, s: &State, win: Option<crate::app::Win>) {
    let fall = s.motion.borrow_mut().falling(win);
    if let Some((label, x, y, angle, alpha)) = fall {
        paint_tag(ui, &label, x, y, angle, 0.9 * alpha);
    }
}

/// The drag tag `label` hanging from the mouse at (`x`, `y`), turned by `angle` (radians, clockwise), at opacity
/// `alpha`.
fn paint_tag(ui: &mut Ui, label: &str, x: f32, y: f32, angle: f32, alpha: f32) {
    use crate::motion::{TAG_H, TAG_MAX_W, TAG_PIN};
    let t = ui.t;
    let f = ui::Font::new(15);
    let w = (ui.c.text_width(f, label) + 18.0).clamp(40.0, TAG_MAX_W).round();
    let (px, py) = ((x + TAG_PIN.0).round(), (y + TAG_PIN.1).round());
    let card = Rect::new((px - w / 2.0).round(), py, w, TAG_H);
    let layer = ui.c.begin_layer(Rect::new(card.x - 6.0, card.y - 2.0, card.w + 12.0, card.h + 10.0), true);
    // A soft shadow, from Subtle up (at Off the tag is the plain card).
    if crate::anim::level() > crate::anim::Level::Off {
        for (grow, alpha) in [(3.0, 28), (1.5, 42)] {
            let sh = Rect::new(card.x - grow, card.y + 2.0 - grow / 2.0, card.w + 2.0 * grow, card.h + grow);
            ui.c.fill_rrect(sh, 4.0 + grow, Color::rgb(0).with_alpha(alpha));
        }
    }
    ui.c.fill_rrect(card, 4.0, t.browser_row_hi.shade(0.08));
    ui.c.stroke_rrect(card, 4.0, 1.0, t.browser_tab_outline);
    // Text writes every pixel around it too: on the card, or it would leave a black line on the cleared layer.
    ui.c.push_clip(card.inset(1.0));
    ui.c.text_clip(f, card.x + 9.0, card.y + 3.0, card.w - 14.0, t.glyph, label);
    ui.c.pop_clip();
    if let Some(tag) = ui.c.take_layer(layer) {
        ui.c.sprite(&tag, px, py, angle, 1.0, 0.0, 0.0, alpha);
    }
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
        assert!(rows(&app.state).iter().any(|r| r.key == key), "a root of the All tab");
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
        assert!(text.contains("/2023 ") && (text.starts_with("11/14/") || text.starts_with("11/15/")), "{text}");
        assert!(text.ends_with(" AM") || text.ends_with(" PM"), "{text}");
        assert_eq!(size_text(1536), "1.50 KB");
    }

    /// A long label's scroll (§9): still for a second, 30 px/s to its end, still, back to its start, and again.
    #[test]
    fn long_labels_scroll_to_the_end_and_back() {
        let over = 60.0;
        let at = |t: f32| marquee_offset(t, over);
        assert_eq!([at(0.5), at(2.0), at(3.5), at(5.0), at(6.0), at(8.0)], [0.0, 30.0, 60.0, 30.0, 0.0, 30.0]);
        assert_eq!(marquee_offset(3.0, 0.0), 0.0, "a label that fits stays");
    }
}
