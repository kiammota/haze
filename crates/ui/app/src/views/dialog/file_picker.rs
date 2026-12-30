// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! File dialog layout and rendering.

use super::*;

// ---------------------------------------------------------------- file dialog

/// Where the file dialog's parts sit (spec §4a).
struct Layout {
    panel: Rect,
    back: Rect,
    up: Rect,
    new_folder: Option<Rect>,
    path: Rect,
    places: Rect,
    list: Rect,
    name_y: f32,
    name: Rect,
    combo: Option<Rect>,
}

fn layout(r: Rect, f: &FileDlg) -> Layout {
    let panel = Rect::new(r.x + 8.0, r.y + 32.0, r.w - 16.0, r.h - 32.0 - 44.0);
    let ty = panel.y + 30.0;
    let back = Rect::new(panel.x + 8.0, ty, 26.0, 26.0);
    let up = Rect::new(back.right() + 4.0, ty, 26.0, 26.0);
    let new_folder =
        (f.mode != Mode::Open).then(|| Rect::new(panel.right() - 34.0, ty, 26.0, 26.0));
    let path = Rect::span(
        up.right() + 6.0,
        new_folder.map_or(panel.right() - 8.0, |n| n.x - 4.0),
        ty,
        ty + 26.0,
    );
    let name_y = panel.bottom() - 34.0;
    let combo = (f.mode != Mode::Folder && !f.filters.is_empty())
        .then(|| Rect::new(panel.right() - 238.0, name_y, 230.0, 26.0));
    let name = Rect::span(
        panel.x + 84.0,
        combo.map_or(panel.right() - 8.0, |c| c.x - 8.0),
        name_y,
        name_y + 26.0,
    );
    let (y0, y1) = (ty + 34.0, name_y - 8.0);
    let places = Rect::span(panel.x + 8.0, panel.x + 158.0, y0, y1);
    let list = Rect::span(places.right() + 8.0, panel.right() - 8.0, y0, y1);
    Layout {
        panel,
        back,
        up,
        new_folder,
        path,
        places,
        list,
        name_y,
        name,
        combo,
    }
}

pub(super) fn file_box(ui: &mut Ui, s: &State, m: &Modal, f: &FileDlg) {
    let t = ui.t;
    let (sw, sh) = s.screen;
    let w = 760.0_f32.min(sw - 80.0).max(560.0_f32.min(sw));
    let h = 500.0_f32.min(sh - 80.0).max(360.0_f32.min(sh));
    let r = place(s, m, w, h);
    frame(ui, r, &f.title);
    let l = layout(r, f);
    section(ui, l.panel, "Location");
    tool(
        ui,
        l.back,
        Icon::Back,
        DHit::Back,
        "Back (Alt+Left)",
        f.can_go_back(),
    );
    tool(
        ui,
        l.up,
        Icon::ArrowUp,
        DHit::Up,
        "Up to the folder above (Alt+Up)",
        f.can_go_up(),
    );
    if let Some(n) = l.new_folder {
        tool(ui, n, Icon::FolderPlus, DHit::NewFolder, "New folder", true);
    }
    field(
        ui,
        l.path,
        &f.path,
        f.focus == Focus::Path,
        DHit::PathField,
        "The folder shown: type a path and press Enter to go there",
    );
    places(ui, f, l.places);
    list(ui, f, l.list);
    let font = Font::new(13);
    let lh = ui.c.line_height(font);
    let label = if f.mode == Mode::Folder {
        "Folder"
    } else {
        "File name"
    };
    ui.c.text(
        font,
        l.panel.x + 10.0,
        (l.name_y + 13.0 - lh / 2.0).round(),
        t.text,
        label,
    );
    field(
        ui,
        l.name,
        &f.name,
        f.focus == Focus::Name,
        DHit::NameField,
        "",
    );
    if let Some(c) = l.combo {
        let hov = hit(ui, c, DHit::Filter, "The type of file listed");
        let label = f.chosen().map(fd::Filter::label).unwrap_or_default();
        crate::views::menu_combo(
            ui,
            c,
            &label,
            font,
            kit::State::new(hov, f.filter_open, false),
        );
    }
    // The band: the status, then the main button and Cancel.
    let main = match f.mode {
        Mode::Open => "Open",
        Mode::Save => "Save",
        Mode::Folder => "Select folder",
    };
    let bw = |ui: &mut Ui, s: &str| (ui.c.text_width(font, s) + 28.0).max(84.0).round();
    let (mw, cw) = (bw(ui, main), bw(ui, "Cancel"));
    let cancel = Rect::new(r.right() - 12.0 - cw, r.bottom() - 37.0, cw, 30.0);
    let ok = Rect::new(cancel.x - 6.0 - mw, cancel.y, mw, 30.0);
    let col = if f.status.is_some() {
        t.h(0xff9e00)
    } else {
        t.text_dim
    };
    ui.c.text_clip(
        font,
        r.x + 14.0,
        (cancel.cy() - lh / 2.0).round(),
        ok.x - r.x - 26.0,
        col,
        &f.status_text(),
    );
    for (b, label, h, is_main) in [
        (ok, main, DHit::Accept, true),
        (cancel, "Cancel", DHit::Cancel, false),
    ] {
        let act = Action::Dlg(h);
        let down = ui.down(b, &act);
        let hov = ui.hit(b, act, if is_main { "Enter" } else { "Esc" });
        button(ui, b, label, is_main, hov, down, false);
    }
    if let (Some(c), true) = (l.combo, f.filter_open) {
        filter_list(ui, s, f, c, r);
    }
}

/// A row's background: selected or hovered.
fn row_bg(ui: &mut Ui, row: Rect, sel: bool, hov: bool) {
    let t = ui.t;
    if sel {
        ui.c.fill_rect(row, t.s(0x2f4a63));
    } else if hov {
        ui.c.fill_rect(row, t.s(0x24292b));
    }
}

/// Row text colour.
fn row_ink(ui: &Ui, sel: bool, hov: bool) -> Color {
    let t = ui.t;
    if sel || hov { t.glyph } else { t.text }
}

fn places(ui: &mut Ui, f: &FileDlg, r: Rect) {
    let t = ui.t;
    well(ui, r, None);
    let font = Font::new(13);
    let lh = ui.c.line_height(font);
    let now = f.place_now();
    let clip = r.inset(1.0);
    ui.c.push_clip(clip);
    let mut y = r.y + 4.0;
    for (i, p) in f.places.iter().enumerate() {
        if i > 0 && p.kind == PlaceKind::Drive && f.places[i - 1].kind != PlaceKind::Drive {
            ui.c.fill_rect(
                Rect::new(r.x + 8.0, y + 3.0, r.w - 16.0, 1.0),
                t.s(0x2a2e30),
            );
            y += 7.0;
        }
        if y > clip.bottom() {
            break;
        }
        let row = Rect::new(clip.x, y, clip.w, 22.0);
        let hov = ui.hit(
            row.intersect(&clip),
            Action::Dlg(DHit::Place(i)),
            p.path.display().to_string(),
        );
        let sel = now == Some(i);
        row_bg(ui, row, sel, hov);
        let shape = match p.kind {
            PlaceKind::Home => &tabler::USER,
            PlaceKind::Desktop => &tabler::LAYOUT_ROWS,
            PlaceKind::Documents => &tabler::FILE_TEXT,
            PlaceKind::Downloads => &tabler::DOWNLOAD,
            PlaceKind::Music => &tabler::MUSIC,
            PlaceKind::Start => &tabler::FOLDER_OPEN,
            PlaceKind::Drive => &tabler::BOX,
        };
        let ink = row_ink(ui, sel, hov);
        let ic = if sel || hov { t.glyph } else { t.text_dim };
        ui.c.icon(shape, Rect::new(row.x + 8.0, row.y + 3.0, 16.0, 16.0), ic);
        ui.c.text_clip(
            font,
            row.x + 30.0,
            (row.cy() - lh / 2.0).round(),
            row.w - 36.0,
            ink,
            &p.label,
        );
        y += 22.0;
    }
    ui.c.pop_clip();
}

/// The icon a file row shows.
fn file_icon(name: &str) -> Icon {
    let ext = std::path::Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "flp" | "lemon" => Icon::FileProject,
        "wav" | "mp3" | "flac" | "ogg" | "aif" | "aiff" | "m4a" => Icon::FileAudio,
        "zip" => Icon::FileZip,
        "txt" | "flstheme" => Icon::FileText,
        e if e == crate::presets::EXT => Icon::FilePreset,
        _ => Icon::FileBlank,
    }
}

fn list(ui: &mut Ui, f: &FileDlg, r: Rect) {
    let t = ui.t;
    well(ui, r, None);
    hit(ui, r, DHit::List, "");
    let font = Font::new(13);
    let lh = ui.c.line_height(font);
    let head = Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, HEAD_H);
    let rows = Rect::span(r.x + 1.0, r.right() - 1.0, head.bottom(), r.bottom() - 1.0);
    f.view.set(rows);
    let total = f.entries.len() as f32 * ROW_H;
    let scroll = f.scroll.min((total - rows.h).max(0.0)).max(0.0);
    let bar = total > rows.h;
    let body = if bar {
        Rect::new(rows.x, rows.y, rows.w - 11.0, rows.h)
    } else {
        rows
    };
    let x_mod = body.right() - 128.0;
    let x_size = x_mod - 76.0;
    // Header: the sort column shows its direction.
    ui.c.fill_rect(head, t.s(0x23272a));
    ui.c.fill_rect(
        Rect::new(head.x, head.bottom() - 1.0, head.w, 1.0),
        t.s(WELL_LINE),
    );
    for (by, label, x0, x1, right) in [
        (SortBy::Name, "Name", head.x, x_size, false),
        (SortBy::Size, "Size", x_size, x_mod, true),
        (SortBy::Modified, "Modified", x_mod, head.right(), false),
    ] {
        let hr = Rect::span(x0, x1, head.y, head.bottom() - 1.0);
        let hov = hit(
            ui,
            hr,
            DHit::Header(by),
            "Sort by this column (again: the other way round)",
        );
        let col = if hov { t.glyph } else { t.text_dim };
        let tw = ui.c.text_width(font, label);
        let tx = if right {
            hr.right() - 8.0 - tw
        } else {
            hr.x + if by == SortBy::Name { 30.0 } else { 6.0 }
        };
        let ty = (hr.cy() - lh / 2.0).round();
        ui.c.text(font, tx, ty, col, label);
        if f.sort == by {
            let cx = if right { tx - 8.0 } else { tx + tw + 8.0 };
            kit::chevron(
                ui.c,
                cx,
                hr.cy(),
                3.0,
                if f.reversed {
                    kit::Dir::Up
                } else {
                    kit::Dir::Down
                },
                t.text_dim,
            );
        }
        if by != SortBy::Name {
            ui.c.fill_rect(Rect::new(x0, hr.y + 4.0, 1.0, hr.h - 8.0), t.s(WELL_LINE));
        }
    }
    // Rows.
    ui.c.push_clip(body);
    let first = (scroll / ROW_H).floor() as usize;
    let shown = (body.h / ROW_H).ceil() as usize + 1;
    for i in first..(first + shown).min(f.entries.len()) {
        let e = &f.entries[i];
        let row = Rect::new(
            body.x,
            (body.y + i as f32 * ROW_H - scroll).round(),
            body.w,
            ROW_H,
        );
        let hov = ui.hit(row.intersect(&body), Action::Dlg(DHit::Row(i)), "");
        let sel = f.sel == Some(i);
        row_bg(ui, row, sel, hov);
        let ink = row_ink(ui, sel, hov);
        let (ic, icol) = if e.dir {
            (Icon::Folder, t.browser_folder)
        } else {
            (
                file_icon(&e.name),
                if sel || hov { t.glyph } else { t.text_dim },
            )
        };
        icons::draw(
            ui.c,
            ic,
            Rect::new(row.x + 8.0, row.y + 2.0, 16.0, 16.0),
            icol,
        );
        let ty = (row.cy() - lh / 2.0).round();
        ui.c.text_clip(font, row.x + 30.0, ty, x_size - row.x - 36.0, ink, &e.name);
        if !e.dir {
            let size = fd::size_text(e.size);
            let sw = ui.c.text_width(font, &size);
            ui.c.text(
                font,
                x_mod - 8.0 - sw,
                ty,
                if sel { ink } else { t.text_dim },
                &size,
            );
        }
        if let Some(m) = e.modified {
            ui.c.text_clip(
                font,
                x_mod + 6.0,
                ty,
                body.right() - x_mod - 8.0,
                if sel { ink } else { t.text_dim },
                &fd::time_text(m),
            );
        }
    }
    if f.entries.is_empty() {
        let note = match &f.error {
            Some(e) => format!("This folder cannot be read: {e}"),
            None if f.mode == Mode::Folder => "No folders here".to_string(),
            None => "Nothing to list here".to_string(),
        };
        ui.c.text_clip(
            font,
            body.x + 12.0,
            body.y + 10.0,
            body.w - 24.0,
            if f.error.is_some() {
                t.h(0xff9e00)
            } else {
                t.text_dim
            },
            &note,
        );
    }
    ui.c.pop_clip();
    if bar {
        let track = Rect::new(body.right() + 1.0, rows.y + 1.0, 9.0, rows.h - 2.0);
        let act = Action::Dlg(DHit::Bar);
        let down = ui.down(track, &act);
        let hov = ui.hit(track, act, "");
        kit::scrollbar(
            ui.c,
            t,
            track,
            true,
            scroll,
            rows.h,
            total,
            kit::State::new(hov, down, false),
        );
    }
}

/// The type combo's list, under the combo (above it when there is no room).
fn filter_list(ui: &mut Ui, s: &State, f: &FileDlg, c: Rect, dlg: Rect) {
    let t = ui.t;
    let h = f.filters.len() as f32 * 22.0 + 6.0;
    let below = Rect::new(c.x, c.bottom() + 2.0, c.w, h);
    let p = if below.bottom() > dlg.bottom() - 4.0 {
        Rect::new(c.x, c.y - 2.0 - h, c.w, h)
    } else {
        below
    };
    let key = crate::motion::key(("file_filter", c.x.to_bits(), c.y.to_bits(), f.filters.len()));
    crate::views::animated_menu(ui, s, key, p, (c.x, c.cy()), 1.0, |ui| {
        ui.c.fill_rect(p, t.menu_pop_border);
        ui.c.fill_rect(p.inset(1.0), t.menu_pop);
        hit(ui, p, DHit::Body, "");
        let font = Font::new(13);
        let lh = ui.c.line_height(font);
        for (i, flt) in f.filters.iter().enumerate() {
            let row = Rect::new(p.x + 1.0, p.y + 3.0 + i as f32 * 22.0, p.w - 2.0, 22.0);
            let hov = hit(ui, row, DHit::FilterItem(i), "");
            if hov {
                ui.c.fill_rect(row, t.menu_pop_hi);
            }
            let col = if i == f.filter { t.glyph } else { t.text };
            ui.c.text_clip(
                font,
                row.x + 10.0,
                (row.cy() - lh / 2.0).round(),
                row.w - 16.0,
                col,
                &flt.label(),
            );
        }
    });
}
