// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn popup_key(s: &State, item: &pl::PItem) -> String {
    use crate::shortcuts::bindings::Scope;
    if item.key.is_empty() {
        return String::new();
    }
    let scope = match &item.cmd {
        pl::Cmd::Mixer(_) => Scope::Mixer,
        pl::Cmd::Rack(_) => Scope::Rack,
        pl::Cmd::Piano(_) => Scope::Piano,
        pl::Cmd::Events(_) => Scope::Events,
        pl::Cmd::Browser(_) => Scope::Browser,
        _ => Scope::Playlist,
    };
    s.settings.bindings.scoped_key(scope, item.key)
}

/// The open playlist popup menu and its submenu, and the inline text box (drawn above everything).
pub fn paint_overlays(ui: &mut Ui, s: &State) {
    if let Some(p) = &s.playlist.popup {
        // At the Pop-ups scaling (spec: ui/ui-scaling.md §1).
        ui.scaled(crate::views::popup_scale(ui.c.scale), |ui, k| {
            let (w, h) = ui.c.size();
            // What the menu is: its entries, where it opened (spec: ui/animations.md §4.2).
            let key = crate::motion::key((
                p.x.to_bits(),
                p.y.to_bits(),
                p.items.iter().map(|it| &*it.label).collect::<Vec<_>>(),
            ));
            let fx = MenuFx {
                s,
                slot: crate::motion::Slot::Popup,
                key,
                anchor: (p.x / k, p.y / k),
                k,
            };
            let (_, rows) = popup_list(
                ui,
                &p.items,
                p.x / k,
                p.y / k,
                (w, h),
                p.sub,
                fx,
                p.scroll[0],
            );
            if let Some(i) = p.sub
                && let (Some(item), Some(rr)) = (p.items.get(i), rows.get(i))
            {
                let key = crate::motion::key((key, i));
                let fx = MenuFx {
                    s,
                    slot: crate::motion::Slot::Sub,
                    key,
                    anchor: (rr.right(), rr.y),
                    k,
                };
                popup_list(
                    ui,
                    &item.children,
                    rr.right(),
                    rr.y - 2.0,
                    (w, h),
                    None,
                    fx,
                    p.scroll[1],
                );
            }
        });
    }
    if let Some(e) = &s.playlist.edit
        && let pl::EditTarget::TypeIn(t, norm) = e.target
    {
        crate::views::typein::paint(ui, s, e, t, norm);
    } else if let Some(e) = &s.playlist.edit {
        let t = ui.t;
        let r = e.field_rect();
        let hint = match e.target {
            pl::EditTarget::MixerInsert(_) => {
                "How many mixer tracks to insert: type a number, Enter inserts, Esc cancels"
            }
            pl::EditTarget::MixerGroup(_) => {
                "Group name: type, Enter creates the group, Esc cancels"
            }
            pl::EditTarget::MixerSubmix(_) => {
                "Submix name: type, Enter names the routed tracks and this one, Esc keeps their names"
            }
            pl::EditTarget::Chords => {
                "Chords, one a bar (C G Am F, or I V vi IV; \"Am:\" first sets the key): Enter writes them into the piano roll, Esc cancels"
            }
            _ => "Type, Enter accepts, Esc cancels",
        };
        ui.hit(r, Action::Swallow, hint);
        ui.c.fill_rect(r, ui.t.s(0x0e1214));
        ui.c.stroke_rrect(r, 0.0, 1.0, t.glyph);
        let len = crate::line_edit::char_len(&e.text);
        let (cursor, anchor) = if e.sel {
            (len, (len > 0).then_some(0))
        } else {
            (e.cursor, e.anchor)
        };
        let style = crate::line_edit::Style {
            font: Font::new(14),
            text: t.text,
            sel_bg: Color::rgb(0x315d8a),
            sel_text: None,
            caret: t.text,
            caret_w: 1.0,
            sel_pad_x: 1.0,
            sel_inset_y: 2.0,
            caret_inset_y: 2.0,
        };
        let clip = Rect::new(r.x + 4.0, r.y + 1.0, (r.w - 8.0).max(0.0), r.h - 2.0);
        crate::line_edit::draw(
            ui,
            style,
            clip,
            r.y + 2.0,
            &e.text,
            cursor,
            anchor,
            true,
            None,
        );
    }
}

// Row heights follow the display scale like FL's popup menus (spec: ui/ui-scaling.md §2).
fn item_h(m: &ui::kit::menu::Metrics, it: &pl::PItem) -> f32 {
    if it.col {
        0.0
    } else if it.sep {
        m.sep
    } else if it.head {
        m.head
    } else {
        m.row
    }
}

/// Column and y offset of each item: a new column starts at a column break or when the next item would pass
/// `max_h` (long menus such as the channel rack's options wrap, spec: ui/channel-rack.md §17-18).
fn popup_layout(
    m: &ui::kit::menu::Metrics,
    items: &[pl::PItem],
    max_h: f32,
) -> (Vec<(usize, f32)>, usize, f32) {
    let (mut col, mut y, mut h) = (0usize, 0.0f32, 0.0f32);
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        let ih = item_h(m, it);
        if it.col || (y > 0.0 && y + ih > max_h) {
            col += 1;
            y = 0.0;
        }
        out.push((col, y));
        y += ih;
        h = h.max(y);
    }
    (out, col + 1, h)
}

/// Whether any entry of a submenu (or of its own submenus) does something.
fn any_enabled(items: &[pl::PItem]) -> bool {
    items.iter().any(|c| {
        !c.head
            && !c.sep
            && !c.col
            && c.enabled
            && (c.children.is_empty() || any_enabled(&c.children))
    })
}

/// Which menu a popup list is and how it moves (`crate::motion`): opened from `anchor`, painted at `k` times the
/// window's scale.
#[derive(Clone, Copy)]
pub struct MenuFx<'a> {
    pub s: &'a State,
    pub slot: crate::motion::Slot,
    pub key: u64,
    pub anchor: (f32, f32),
    pub k: f32,
}

impl MenuFx<'_> {
    /// `r` (the canvas's px) in the window's px.
    pub fn up(&self, r: Rect) -> Rect {
        Rect::new(r.x * self.k, r.y * self.k, r.w * self.k, r.h * self.k)
    }
}

/// A menu's panel. At Animations Off, menus take a plain look: square, with a 1 px grey border (spec:
/// ui/animations.md §4.2).
pub fn menu_panel(ui: &mut Ui, r: Rect, m: &ui::kit::menu::Metrics) {
    let t = ui.t;
    if crate::anim::level() == crate::anim::Level::Off {
        ui.c.fill_rect(r, t.menu_pop);
        ui.c.stroke_rrect(
            Rect::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0),
            0.0,
            1.0,
            t.menu_pop_dim,
        );
    } else {
        ui.c.fill_rect(r, t.menu_pop);
        ui.c.stroke_rrect(
            Rect::new(
                r.x + m.line,
                r.y + m.line,
                r.w - 2.0 * m.line,
                r.h - 2.0 * m.line,
            ),
            0.0,
            m.border,
            t.menu_pop_border,
        );
    }
}

/// A menu row's highlight bar.
pub fn menu_highlight(ui: &mut Ui, rr: Rect, _lemon: bool) {
    ui.c.fill_rect(rr, ui.t.menu_pop_hi);
}

/// Draw a popup list at (x, y) kept on screen; returns its rect and each item's row rect. Columns wider than the
/// screen: the ones that fit from column `scroll` on, and a scroll bar under them (spec: ui/menus.md "Menus wider than
/// the window"). It appears and its highlight glides as `fx` says (spec: ui/animations.md §4.2).
#[allow(clippy::too_many_arguments)]
fn popup_list(
    ui: &mut Ui,
    items: &[pl::PItem],
    x: f32,
    y: f32,
    screen: (f32, f32),
    open: Option<usize>,
    fx: MenuFx,
    scroll: usize,
) -> (Rect, Vec<Rect>) {
    let sub = fx.slot == crate::motion::Slot::Sub;
    let t = ui.t;
    let font = Font::new(14);
    let mut lw: f32 = 80.0;
    let mut kw: f32 = 0.0;
    for it in items {
        lw = lw.max(ui.c.text_width(font, &it.label));
        let key = popup_key(fx.s, it);
        if !key.is_empty() {
            kw = kw.max(ui.c.text_width(font.italic(), &key));
        }
    }
    let icon_space = if items.iter().any(|item| item.icon.is_some()) {
        16.0
    } else {
        0.0
    };
    let cw = 20.0 + icon_space + lw + if kw > 0.0 { kw + 24.0 } else { 12.0 } + 14.0;
    let m = ui::kit::menu::metrics(ui.c.scale);
    // Text sits where it does at 100 %, moved by half of what the row lost.
    let dy = (m.row - ui::kit::menu::ROW) / 2.0;
    let max_h = (screen.1 - 8.0).max(m.row);
    let (mut layout, mut cols, mut body_h) = popup_layout(&m, items, max_h);
    // Wider than the screen: the columns wrap a scroll bar's height sooner, and as many as fit are shown.
    let room = screen.0 - 2.0;
    let bar_h = if cols > 1 && cw * cols as f32 > room {
        ui::kit::METRICS.scrollbar + 4.0
    } else {
        0.0
    };
    if bar_h > 0.0 {
        (layout, cols, body_h) = popup_layout(&m, items, (max_h - bar_h).max(m.row));
    }
    let shown = if bar_h > 0.0 {
        ((room / cw) as usize).clamp(1, cols)
    } else {
        cols
    };
    let first = scroll.min(cols - shown);
    let (w, h) = (cw * shown as f32, body_h + 2.0 * m.border + bar_h);
    let x = x.min(screen.0 - w - 2.0).max(0.0);
    let y = y.min(screen.1 - h - 2.0).max(0.0);
    let r = Rect::new(x, y, w, h);
    let menu = if sub {
        crate::app::MENU_SUB
    } else {
        crate::app::MENU_POPUP
    };
    let mut rows = Vec::with_capacity(items.len());
    let mut draw =
        fx.s.motion
            .borrow_mut()
            .menu_begin(ui.c, fx.slot, fx.key, r, fx.anchor, fx.k);
    fx.s.motion
        .borrow_mut()
        .menu_behind(ui.c, &mut draw, fx.slot, open.is_some(), r, fx.k);
    fx.s.motion.borrow_mut().captions_live(fx.slot, r, fx.k);
    menu_panel(ui, r, &m);
    ui.hit(r, Action::Swallow, "");
    // A column out of view is placed beside the shown ones.
    let at = |col: usize| r.x + m.border + (col as f32 - first as f32) * cw;
    let row_rect = |i: usize| {
        Rect::new(
            at(layout[i].0),
            r.y + m.border + layout[i].1,
            cw - 2.0 * m.border,
            item_h(&m, &items[i]),
        )
    };
    let action_of = |i: usize| {
        if sub {
            Action::PlPopupSub(i)
        } else {
            Action::PlPopup(i)
        }
    };
    let shows = |i: usize| layout[i].0 >= first && layout[i].0 < first + shown;
    // The highlight bar goes to the row under the mouse, gliding there from Polished up.
    let hot = (0..items.len()).find(|&i| {
        let it = &items[i];
        it.enabled
            && !it.head
            && !it.sep
            && !it.col
            && shows(i)
            && ui.hovers(row_rect(i), &action_of(i))
    });
    let bar =
        fx.s.motion
            .borrow_mut()
            .glide(fx.slot, fx.key, hot.map(row_rect), fx.up(r));
    if let Some(b) = bar {
        menu_highlight(ui, b, false);
    }
    for (i, it) in items.iter().enumerate() {
        let (col, _) = layout[i];
        let rr = row_rect(i);
        rows.push(rr);
        let action = action_of(i);
        let hover = ui.hovers(rr, &action);
        if col < first || col >= first + shown {
            // The wheel still steps to its rows: where the scroll that shows the column puts them.
            if it.enabled && !it.head && !it.sep && !it.col {
                let reveal = if col < first { col } else { col + 1 - shown };
                ui.hidden_menu_row(
                    Rect {
                        x: at(col + first - reveal),
                        ..rr
                    },
                    action,
                    menu,
                    reveal,
                );
            }
            continue;
        }
        if col > first && (i == 0 || layout[i - 1].0 != col) {
            ui.c.fill_rect(
                Rect::new(
                    rr.x - m.border,
                    r.y + m.border,
                    1.0,
                    r.h - 2.0 * m.border - bar_h,
                ),
                t.menu_pop_head,
            );
        }
        if it.col {
            continue;
        }
        if it.sep {
            ui.c.fill_rect(
                Rect::new(rr.x, rr.y + m.sep_line, rr.w, m.line),
                t.menu_pop_head,
            );
            continue;
        }
        if it.head {
            ui.c.fill_rect(rr, t.menu_pop_head);
            ui.c.text(
                Font::new(12),
                rr.x + 4.0,
                rr.y + 1.0 + (rr.h - ui::kit::menu::HEAD) / 2.0,
                t.menu_pop_head_text,
                &it.label,
            );
            continue;
        }
        // Greyed out: a disabled entry, or a submenu with nothing available in it (it still opens, to show what is
        // planned). Disabled entries never light up.
        let live = it.enabled && (it.children.is_empty() || any_enabled(&it.children));
        if it.enabled {
            let hint = if it.hint.is_empty() {
                &it.label
            } else {
                it.hint
            };
            ui.hit(rr, action, hint.to_string());
            ui.menu_row(menu);
            // The row whose submenu is open stays lit (the bar is on the row under the mouse).
            if open == Some(i) && hot != Some(i) {
                menu_highlight(ui, rr, false);
            }
        } else if matches!(it.cmd, pl::Cmd::NotYet(_)) {
            ui.hit(rr, action, crate::app::off_text(&it.label));
        } else {
            // Disabled here and now (nothing to merge, the last arrangement), not missing.
            ui.hit(rr, action, it.label.to_string());
        }
        // A working entry drawn dim: a Manage messages entry that is off (spec: ui/settings-choices.md "Hints and
        // warnings: Manage messages and Project data size warning (2026-10-16)").
        let color = if live && !it.dim {
            t.menu_pop_text
        } else {
            t.menu_pop_dim
        };
        let (mx, my) = (rr.x + 10.0, rr.y + m.row / 2.0);
        match it.mark {
            Mark::Check(true) => {
                ui.c.line(mx - 4.0, my, mx - 1.0, my + 3.0, 1.5, color);
                ui.c.line(mx - 1.0, my + 3.0, mx + 4.0, my - 3.0, 1.5, color);
            }
            // Unticked checks show a faint tick (FL browser options menu, spec ui/browser.md §4).
            Mark::Check(false) => {
                ui.c.line(
                    mx - 4.0,
                    my,
                    mx - 1.0,
                    my + 3.0,
                    1.5,
                    t.menu_pop_dim.shade(-0.15),
                );
                ui.c.line(
                    mx - 1.0,
                    my + 3.0,
                    mx + 4.0,
                    my - 3.0,
                    1.5,
                    t.menu_pop_dim.shade(-0.15),
                );
            }
            Mark::Radio(true) => ui.c.fill_circle(mx, my, 3.0, color),
            Mark::Radio(false) => ui.c.stroke_circle(mx, my, 3.5, 1.0, t.menu_pop_dim),
            Mark::Icon(icon) => {
                crate::icons::draw(ui.c, icon, Rect::new(mx - 6.0, my - 6.0, 12.0, 12.0), color);
            }
            _ => {}
        }
        if let Some(icon) = it.icon {
            crate::icons::draw(
                ui.c,
                icon,
                Rect::new(rr.x + 20.0, my - 6.0, 12.0, 12.0),
                color,
            );
        }
        // At Playful the captions enter one after another; the rest of a row is there at once.
        let (left, shows) = fx.s.motion.borrow().caption(fx.slot, i);
        let color = color.with_alpha((f32::from(color.a) * shows) as u8);
        ui.c.text_clip(
            font,
            rr.x + 20.0 + icon_space - left,
            rr.y + 2.0 + dy,
            lw + 4.0,
            color,
            &it.label,
        );
        let right = rr.right() - if it.children.is_empty() { 8.0 } else { 16.0 };
        let key = popup_key(fx.s, it);
        if !key.is_empty() {
            let sc = if live {
                t.menu_pop_shortcut
            } else {
                t.menu_pop_dim.mix(t.menu_pop, 0.35)
            };
            ui.c.text_right(font.italic(), right, rr.y + 3.0 + dy, sc, &key);
        }
        if !it.children.is_empty() {
            let caret = Rect::new(rr.right() - 15.0, my - 6.0, 12.0, 12.0);
            ui.menu_caret(caret, rr, hover, open == Some(i), t.menu_pop_dim);
        }
    }
    if bar_h > 0.0 {
        // In whole columns.
        let track = Rect::new(
            r.x + m.border + 2.0,
            r.bottom() - m.border - bar_h + 2.0,
            r.w - 2.0 * m.border - 4.0,
            bar_h - 4.0,
        );
        let target = if sub {
            crate::app::Scroll::PopupSub
        } else {
            crate::app::Scroll::Popup
        };
        crate::views::scrollbar(
            ui,
            track,
            false,
            first as f32,
            shown as f32,
            cols as f32,
            target,
        );
    }
    crate::motion::Motion::menu_end(ui.c, draw);
    (r, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::{AutoPoint, Automation};

    /// A spike narrower than the 2 px the line is sampled at is drawn whole at every zoom, and a jump stays upright:
    /// sampled alone, the spike showed or not as the samples moved over it, so it twitched while a zoom eased.
    #[test]
    fn narrow_automation_spikes_are_drawn_whole_at_any_zoom() {
        let points = vec![
            AutoPoint::new(0.0, 0.0),
            AutoPoint::new(1.0, 0.0),
            AutoPoint::new(1.001, 1.0),
            AutoPoint::new(1.002, 0.0),
            AutoPoint::new(2.0, 0.0),
            AutoPoint::new(2.0, 0.5),
            AutoPoint::new(4.0, 0.5),
        ];
        let a = Automation {
            channel: 0,
            targets: vec![],
            points,
            header: vec![],
            tail: vec![],
            lfo: Default::default(),
        };
        let y = |v: f64| 100.0 - 100.0 * v as f32;
        for step in 0..40 {
            // From about 20 to 60 px a beat, as an eased zoom passes through.
            let px = 20.0 + step as f32 * 1.013;
            let x_of = |b: f64| 3.7 + b as f32 * px;
            let sampled: Vec<(f32, f32)> = (0..=(4.0 * px / 2.0) as usize)
                .map(|k| {
                    let x = 3.7 + 2.0 * k as f32;
                    (x, y(a.value_at(f64::from((x - 3.7) / px)).unwrap_or(0.0)))
                })
                .collect();
            let pts = with_points(sampled, &a, (x_of(0.0), x_of(4.0)), x_of, y);
            let top = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
            assert_eq!(top, y(1.0), "the spike's top at {px} px a beat");
            assert!(pts.windows(2).all(|w| w[0].0 <= w[1].0), "in x order");
            let jump: Vec<f32> = pts
                .iter()
                .filter(|p| p.0 == x_of(2.0))
                .map(|p| p.1)
                .collect();
            assert!(
                jump.contains(&y(0.0)) && jump.contains(&y(0.5)),
                "both sides of the jump at its x: {jump:?}"
            );
        }
    }
}
