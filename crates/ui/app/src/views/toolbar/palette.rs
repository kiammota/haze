// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The editor's outline around something that can be dragged.
pub(super) fn frame(ui: &mut Ui, r: Rect) {
    let c = ui.t.glyph_dim.with_alpha(130);
    ui.c.stroke_rrect(r, 3.0, 1.0, c);
}

/// While editing, a panel on the toolbar is one thing to drag: its controls' hits are dropped (`Ui::forget`) for one of
/// its own, and it is framed. The spaces show as hatched boxes.
pub(super) fn item_frame(ui: &mut Ui, l: &crate::toolbar::Layout, p: &Placed) {
    let r = p.rect(l);
    let name = p.panel.name();
    ui.hit(
        r,
        Action::Bar(BarHit::Item(p.row, p.idx)),
        format!("{name} - drag to move it, onto the palette to take it off"),
    );
    if p.panel.repeats() {
        space_picture(ui, r.inset(3.0), p.panel);
    }
    frame(ui, r.inset(1.0));
}

/// A space: a hatched box, a flexible one with arrows to both sides.
pub(super) fn space_picture(ui: &mut Ui, r: Rect, p: Panel) {
    let t = ui.t;
    ui.c.push_clip(r);
    let mut x = r.x - r.h;
    while x < r.right() {
        ui.c.line(x, r.bottom(), x + r.h, r.y, 1.0, t.glyph_dim.with_alpha(60));
        x += 6.0;
    }
    ui.c.pop_clip();
    if p == Panel::Flex && r.w >= 24.0 {
        use ui::kit::{triangle, Dir};
        triangle(ui.c, r.x + 6.0, r.cy(), 3.5, Dir::Left, t.glyph_dim);
        triangle(ui.c, r.right() - 6.0, r.cy(), 3.5, Dir::Right, t.glyph_dim);
    }
}

/// While editing, each row starts with a grip (a column of short dashes) that drags the row.
pub(super) fn grips(ui: &mut Ui, s: &State) {
    let t = ui.t;
    let l = &s.bar.layout;
    for row in 0..l.rows.len() {
        let (top, bottom) = l.row_span(row);
        let r = Rect::new(0.0, top, crate::toolbar::GRIP_W, bottom - top);
        let hov = ui.hit(
            r,
            Action::Bar(BarHit::Grip(row)),
            "Row - drag onto the other row to swap them",
        );
        let c = if hov { t.glyph } else { t.glyph_dim };
        let mut y = top + 6.0;
        while y + 2.0 <= bottom - 5.0 {
            ui.c.fill_rect(Rect::new(3.0, y, 4.0, 1.0), c);
            y += 4.0;
        }
    }
}

/// Palette spacing (band px): padding, the gap between tiles, the label under a tile, a line of tiles, the bottom bar.
const PAD: f32 = 10.0;
const GAP: f32 = 14.0;
const LABEL_H: f32 = 16.0;
const LINE_H: f32 = ROW_H + LABEL_H + 8.0;
const BAR_H: f32 = 30.0;

/// The editor's palette under the band (band px): where it is, its tiles (each the picture's rect, its name under it)
/// and its bottom bar.
pub struct PaletteLayout {
    pub rect: Rect,
    pub tiles: Vec<(Tile, Rect)>,
    pub bar: Rect,
}

/// A tile's picture width.
pub(super) fn tile_w(t: Tile) -> f32 {
    match t {
        Tile::Panel(p) => p.width().max(64.0),
        Tile::Logo => 92.0,
    }
}

/// The palette of a band `width` px wide: every panel and the logo as tiles, line after line, the bottom bar below.
pub fn palette(s: &State, width: f32) -> PaletteLayout {
    let top = s.bar.layout.band_h();
    let (mut x, mut y) = (PAD, top + PAD);
    let mut tiles = Vec::new();
    let linux_window_manager = matches!(
        s.viewport.system,
        crate::viewport::WindowSystem::Wayland | crate::viewport::WindowSystem::X11
    );
    for tile in PANELS
        .iter()
        .filter(|&&p| !linux_window_manager || p != Panel::Caption)
        .map(|&p| Tile::Panel(p))
    {
        let w = tile_w(tile);
        if x > PAD && x + w > width - PAD {
            x = PAD;
            y += LINE_H;
        }
        tiles.push((tile, Rect::new(x, y, w, ROW_H)));
        x += w + GAP;
    }
    let bar = Rect::new(0.0, y + ROW_H + LABEL_H + PAD, width, BAR_H);
    PaletteLayout {
        rect: Rect::new(0.0, top, width, bar.bottom() - top),
        tiles,
        bar,
    }
}

/// Whether tile `tile` is on the toolbar already (dimmed: it cannot be added twice).
pub(super) fn placed_already(s: &State, tile: Tile) -> bool {
    match tile {
        Tile::Panel(p) => !p.repeats() && s.bar.layout.has(p),
        Tile::Logo => s.bar.layout.logo,
    }
}

/// The toolbar editor's palette (spec: ui/toolbar-menu.md §8), right under the band, the window's width: a tile for
/// every panel (a picture of it, its name under it), dimmed when it is on the toolbar already; at the bottom, what to
/// do, the layout's preset with its menu, the rows and Done. Then what a drag carries, under the mouse.
pub fn paint_palette(ui: &mut Ui, s: &State, f: &FrameInfo, width: f32) {
    let t = ui.t;
    let p = palette(s, width);
    let bg = t.toolbar.shade(-0.06);
    ui.c.fill_rect(p.rect, bg);
    ui.c.fill_rect(
        Rect::new(0.0, p.rect.bottom() - 1.0, width, 1.0),
        t.toolbar_line,
    );
    ui.hit(p.rect, Action::Bar(BarHit::Palette), "");
    for &(tile, r) in &p.tiles {
        let name = match tile {
            Tile::Panel(p) => p.name(),
            Tile::Logo => "Logo",
        };
        ui.c.fill_rrect(r, 3.0, t.toolbar);
        ui.c.push_clip(r);
        match tile {
            Tile::Panel(pn) if pn.repeats() => space_picture(ui, r.inset(4.0), pn),
            Tile::Panel(pn) => {
                let (row, x0, _) = pn.home();
                // Centred in a tile wider than the panel.
                let dx = ((r.w - pn.width()) / 2.0).floor();
                let a = At {
                    dx: r.x + dx - x0,
                    dy: r.y - ROW_H * row as f32,
                };
                let mark = ui.mark();
                panel(
                    ui,
                    &Ctx {
                        s,
                        f,
                        a,
                        fit: f32::INFINITY,
                        preview: true,
                    },
                    pn,
                );
                ui.forget(mark);
            }
            Tile::Logo => {}
        }
        ui.c.pop_clip();
        let label = Rect::new(r.x - GAP / 2.0, r.bottom() + 2.0, r.w + GAP, LABEL_H - 2.0);
        if placed_already(s, tile) {
            ui.veil(r.outset(1.0), bg);
            ui.hit(
                r,
                Action::Bar(BarHit::Palette),
                format!("{name} is on the toolbar"),
            );
            ui.c.text_center(Font::new(12), label, t.text_dim.mix(bg, 0.5), name);
        } else {
            let hov = ui.hit(
                r,
                Action::Bar(BarHit::Tile(tile)),
                format!("{name} - drag onto the toolbar"),
            );
            frame(ui, r.outset(1.0));
            ui.c.text_center(
                Font::new(12),
                label,
                if hov { t.text } else { t.text_dim },
                name,
            );
        }
    }

    // The bottom bar.
    let b = p.bar;
    ui.c.fill_rect(b, t.toolbar.shade(-0.1));
    ui.c.fill_rect(Rect::new(0.0, b.y, width, 1.0), t.toolbar_line);
    let font = Font::new(13);
    let text = "Drag panels to and from the toolbar";
    ui.c.text(font, PAD, b.y + 7.0, t.text_dim, text);
    let x = PAD + ui.c.text_width(font, text) + 24.0;
    let name = format!("Preset: {}", s.bar.name());
    let pr = Rect::new(
        x,
        b.y + 4.0,
        ui.c.text_width(font, &name) + 30.0,
        BAR_H - 8.0,
    );
    let hov = ui.hit(
        pr,
        Action::Bar(BarHit::Presets),
        "The toolbar presets, Save preset as... and Delete preset",
    );
    crate::views::menu_combo(ui, pr, &name, font, ui::kit::State::hover(hov));
    let done = Rect::new(width - PAD - 70.0, b.y + 4.0, 70.0, BAR_H - 8.0);
    let hov = ui.hit(
        done,
        Action::Bar(BarHit::Done),
        "Done: the toolbar keeps this layout",
    );
    ui::kit::button(ui.c, t, done, ui::kit::State::hover(hov));
    ui.c.text_center(font, done, t.text, "Done");
    let rows = s.bar.layout.rows.len();
    for (i, label) in ["1 row", "2 rows"].into_iter().enumerate() {
        let r = Rect::new(
            done.x - 24.0 - 64.0 * (2 - i) as f32,
            b.y + 5.0,
            60.0,
            BAR_H - 10.0,
        );
        let hov = ui.hit(
            r,
            Action::Bar(BarHit::Rows(i + 1)),
            format!("The toolbar in {label}"),
        );
        ui::kit::pill(
            ui.c,
            t,
            r,
            label,
            Font::new(12),
            ui::kit::State::new(hov, false, rows == i + 1),
        );
    }

    if let Some(d) = f.bar_drag {
        ghost(ui, s, &d, &p, width);
    }
}

/// What a drag carries, under the mouse, and where it would land: a caret between the panels of a row.
pub(super) fn ghost(
    ui: &mut Ui,
    s: &State,
    d: &crate::toolbar::BarDrag,
    p: &PaletteLayout,
    width: f32,
) {
    let t = ui.t;
    let l = &s.bar.layout;
    let (name, w, h) = match d.moving {
        Moving::Item(r, i) => match l.rows.get(r).and_then(|row| row.get(i)) {
            Some(&pn) => (pn.name(), pn.width().max(40.0), ROW_H),
            None => return,
        },
        Moving::Tile(tile @ Tile::Panel(pn)) => (pn.name(), tile_w(tile), ROW_H),
        Moving::Tile(Tile::Logo) | Moving::Logo => ("Logo", tile_w(Tile::Logo), ROW_H),
        Moving::Row(_) => ("Row", width, ROW_H),
    };
    let (mx, my) = ui.mouse;
    let r = Rect::new(mx - d.grab.0, my - d.grab.1, w, h);
    ui.c.fill_rrect(r, 4.0, t.pill.with_alpha(50));
    ui.c.stroke_rrect(r, 4.0, 1.5, t.pill);
    ui.c.text_center(Font::new(13), r, t.text, name);
    let to = crate::toolbar::drop_at(&s.bar, width, d, (mx, my), (p.rect.y, p.rect.bottom()));
    let Target::Insert { row, idx } = to else {
        return;
    };
    if matches!(
        d.moving,
        Moving::Row(_) | Moving::Logo | Moving::Tile(Tile::Logo)
    ) {
        return;
    }
    let skip = match d.moving {
        Moving::Item(r, i) => Some((r, i)),
        _ => None,
    };
    let others: Vec<Placed> = place(l, width, true)
        .into_iter()
        .filter(|q| q.row == row && Some((q.row, q.idx)) != skip)
        .collect();
    let x = others.get(idx).map_or_else(
        || others.last().map_or(crate::toolbar::GRIP_W, |q| q.x + q.w),
        |q| q.x,
    );
    let (top, bottom) = l.row_span(row);
    ui.c.fill_rect(
        Rect::new(x - 1.0, top + 2.0, 2.0, bottom - top - 4.0),
        t.pill,
    );
}
