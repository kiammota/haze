// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use super::data::PAT_CMDS;

// Row heights follow the display scale like FL's popup menus (spec: ui/ui-scaling.md §2).
fn row_h(m: &ui::kit::menu::Metrics, it: &Item) -> f32 {
    match it.kind {
        Kind::Item => m.row,
        Kind::Head => m.head,
        Kind::Sep => m.sep,
    }
}

/// Paints menu `menu`'s dropdown under its title. `k`: the canvas is at the Pop-ups scaling, a window position `x` is
/// `x / k` (see `Ui::scaled`).
pub fn paint_dropdown(ui: &mut Ui, s: &State, menu: usize, k: f32) {
    let Some(m) = MENUS.get(menu) else { return };
    let x0 = bar_layout(ui.c)[menu].0;
    let t = ui.t;
    let mt = ui::kit::menu::metrics(ui.c.scale);
    let (row, border) = (mt.row, mt.border);

    // Pattern list column: one row per project pattern (spec: ui/menus.md, PROJECT > patterns).
    // spec: ui/pattern-menu.md §2: only used patterns, the column as wide as the longest name.
    let pats: Vec<(u16, String)> = if menu == PROJECT_MENU {
        crate::patterns::listed(s)
            .into_iter()
            .map(|n| (n, crate::patterns::name_of(&s.session, n)))
            .collect()
    } else {
        Vec::new()
    };
    let list_w = pats
        .iter()
        .map(|(_, n)| ui.c.text_width(Font::new(14), n) + 28.0)
        .fold(88.0f32, f32::max)
        .ceil();
    // FILE's Recent projects section (spec: ui/recent-projects.md §2).
    let recent = if menu == FILE_MENU {
        recent_rows()
    } else {
        Vec::new()
    };
    let recent_h: f32 = recent
        .iter()
        .map(|r| if *r == Recent::Head { mt.head } else { row })
        .sum();
    let has_recent = |items: &[Item]| (0..items.len()).any(|i| recent_before(menu, items, i));
    // Each column fits its widest entry label + shortcut/submenu arrow with generous breathing room.
    let mut col_ws = Vec::with_capacity(m.cols.len());
    for (ci, (w, items)) in m.cols.iter().enumerate() {
        if menu == PROJECT_MENU && ci == 0 {
            col_ws.push(list_w);
            continue;
        }
        let f = Font::new(14);
        let mut need = *w;
        for it in items
            .iter()
            .filter(|it| matches!(it.kind, Kind::Item) && in_menu(s, menu, it))
        {
            let key = ui.c.text_width(f.italic(), &shortcut_for(s, it));
            let key = if key == 0.0 { 0.0 } else { key + 18.0 };
            need = need.max(
                22.0 + ui.c.text_width(f, &label_now(s, menu, it))
                    + key
                    + if it.sub { 20.0 } else { 10.0 },
            );
        }
        if has_recent(items) {
            for r in recent.iter().filter(|r| **r != Recent::Head) {
                let (label, key, sub) = recent_text(s, r);
                let key = if key.is_empty() {
                    0.0
                } else {
                    ui.c.text_width(f.italic(), &key) + 18.0
                };
                need = need
                    .max(22.0 + ui.c.text_width(f, &label) + key + if sub { 20.0 } else { 10.0 });
            }
        }
        col_ws.push(need.ceil());
    }

    let width: f32 = col_ws.iter().sum::<f32>() + border * 2.0;
    let col_h = |items: &[Item]| {
        items
            .iter()
            .filter(|it| in_menu(s, menu, it))
            .map(|it| row_h(&mt, it))
            .sum::<f32>()
    };
    let body_h = m
        .cols
        .iter()
        .enumerate()
        .map(
            |(ci, (_, items))| match (menu == PROJECT_MENU && ci == 0, has_recent(items)) {
                (true, _) => pats.len() as f32 * row,
                (false, true) => col_h(items) + recent_h,
                (false, false) => col_h(items),
            },
        )
        .fold(0.0, f32::max);
    // Under its title in the menu bar, wherever the toolbar's layout puts it, at Toolbars scaling (`super::super::band_rect`;
    // spec: ui/ui-scaling.md §1, ui/toolbar-menu.md §8).
    let (ax, ay) = match (menu == PROJECT_MENU, s.pat_ui.menu_at) {
        (true, Some(at)) => at,
        _ => {
            let at =
                super::super::band_rect(s, Rect::new(x0, MENU_BAR_HOME.bottom() + 1.0, 0.0, 0.0));
            (at.x, at.y)
        }
    };
    let r = Rect::new(
        (ax / k).min(s.screen.0 / k - width).max(0.0),
        ay / k,
        width,
        body_h + border * 2.0,
    );
    let away = !r.contains(ui.mouse.0, ui.mouse.1);
    // It drops from its title (spec: ui/animations.md §4.2).
    use crate::motion::Slot;
    let key = crate::motion::key((menu, ax.to_bits(), ay.to_bits()));
    let mut draw = s
        .motion
        .borrow_mut()
        .menu_begin(ui.c, Slot::Dropdown, key, r, (r.x, r.y), k);
    let behind = s.menu_sub.is_some() && s.playlist.popup.is_some();
    s.motion
        .borrow_mut()
        .menu_behind(ui.c, &mut draw, Slot::Dropdown, behind, r, k);
    s.motion.borrow_mut().captions_live(Slot::Dropdown, r, k);
    super::super::playlist::menu_panel(ui, r, &mt);
    ui.hit(r, Action::Swallow, "");
    let font = Font::new(14);
    // Text sits where it does at 100 %, moved by half of what the row lost.
    let dy = (row - ui::kit::menu::ROW) / 2.0;
    // The ▸ entry whose submenu is open stays lit, as in the app's popups.
    let open = s.menu_sub.filter(|_| s.playlist.popup.is_some());
    let rows = |ui: &mut Ui, lit: &mut Lit| {
        let mut cx = r.x + border;
        let mut flat = 0usize;
        for (ci, (_, items)) in m.cols.iter().enumerate() {
            let cw = &col_ws[ci];
            let col = Rect::new(cx, r.y + border, *cw, body_h);
            if ci > 0 {
                ui.c.fill_rect(Rect::new(cx - 1.0, col.y, 1.0, body_h), t.menu_pop_head);
            }
            let mut y = col.y;
            if menu == PROJECT_MENU && ci == 0 {
                for (n, name) in &pats {
                    let rr = Rect::new(col.x, y, col.w, row);
                    let hov = ui.hit(
                        rr,
                        Action::MenuItem(menu, PATTERN_PICK + *n as usize),
                        "Select pattern",
                    );
                    ui.menu_row(crate::app::MENU_DROPDOWN);
                    let on = hov || (*n == s.pattern() && away);
                    if hov && lit.glide {
                        lit.hot = Some(rr);
                    } else if on {
                        ui.c.fill_rect(rr, ui.t.s(0x03080c));
                    }
                    let col = if *n == s.pattern() {
                        t.glyph
                    } else {
                        t.menu_pop_text
                    };
                    let dx = if on { 22.0 } else { 20.0 };
                    ui.c.text_clip(font, rr.x + dx, rr.y + 2.0 + dy, rr.w - dx - 4.0, col, name);
                    y += row;
                }
            }
            for (i, item) in items.iter().enumerate() {
                if recent_before(menu, items, i) {
                    y = paint_recent(ui, s, &recent, Rect::new(col.x, y, col.w, 0.0), open, lit);
                }
                if !in_menu(s, menu, item) {
                    flat += 1;
                    continue;
                }
                let h = row_h(&mt, item);
                let rr = Rect::new(col.x, y, col.w, h);
                match item.kind {
                    Kind::Sep => ui.c.fill_rect(
                        Rect::new(col.x, y + mt.sep_line, col.w, mt.line),
                        t.menu_pop_head,
                    ),
                    Kind::Head => head_row(ui, rr, &label_now(s, menu, item)),
                    Kind::Item => {
                        let ok = active(s, menu, item);
                        // Greyed-out entries never light up; they only say they are not available yet.
                        if ok {
                            let hov = ui.hit(rr, item_action(menu, flat, item), item.label);
                            ui.menu_row(crate::app::MENU_DROPDOWN);
                            let selected = open == Some(flat) || s.menu_sel == Some(flat);
                            lit.row(ui, rr, hov, selected);
                        } else if !works(menu, item) {
                            ui.off(rr, item.label);
                        }
                        let mark = mark_of(s, menu, item);
                        let (mx, my) = (rr.x + 10.0, rr.y + row / 2.0);
                        match mark {
                            Mark::Check(true) => {
                                ui.c.line(mx - 4.0, my, mx - 1.0, my + 3.0, 1.5, t.menu_pop_text);
                                ui.c.line(
                                    mx - 1.0,
                                    my + 3.0,
                                    mx + 4.0,
                                    my - 3.0,
                                    1.5,
                                    t.menu_pop_text,
                                );
                            }
                            Mark::Radio(on) => {
                                if on {
                                    ui.c.fill_circle(mx, my, 3.0, t.menu_pop_text);
                                } else {
                                    ui.c.stroke_circle(mx, my, 3.5, 1.0, t.menu_pop_dim);
                                }
                            }
                            _ => {}
                        }
                        let key = shortcut_for(s, item);
                        let caption = s.motion.borrow().caption(Slot::Dropdown, lit.next());
                        let hover = ok && ui.hovers(rr, &item_action(menu, flat, item));
                        row_text(
                            ui,
                            rr,
                            &label_now(s, menu, item),
                            &key,
                            item.sub,
                            ok,
                            caption,
                            hover,
                            open == Some(flat),
                        );
                    }
                }
                flat += 1;
                y += h;
            }
            cx += cw;
        }
    };
    // From Polished up the highlight bar glides from row to row under the rows' text, so it is painted before them. Text
    // only blends over what is already there; going through the rows once without painting says where the bar goes.
    let glide = crate::motion::glides();
    if glide {
        let mut dry = Lit {
            glide,
            hot: None,
            shown: 0,
        };
        ui.dry(|ui| rows(ui, &mut dry));
        let up = Rect::new(r.x * k, r.y * k, r.w * k, r.h * k);
        if let Some(b) = s
            .motion
            .borrow_mut()
            .glide(Slot::Dropdown, key, dry.hot, up)
        {
            light(ui, b);
        }
    }
    rows(
        ui,
        &mut Lit {
            glide,
            hot: None,
            shown: 0,
        },
    );
    crate::motion::Motion::menu_end(ui.c, draw);
}

/// The dropdown's highlight: the row under the mouse goes to the gliding bar (`glide`), or is lit where it is.
struct Lit {
    glide: bool,
    hot: Option<Rect>,
    /// The captions drawn so far, for their entrance (`Motion::caption`).
    shown: usize,
}

impl Lit {
    /// The next caption's place in the order.
    fn next(&mut self) -> usize {
        self.shown += 1;
        self.shown - 1
    }

    /// Row `rr`, under the mouse (`hov`) or lit anyway (`stays`: its submenu is open).
    fn row(&mut self, ui: &mut Ui, rr: Rect, hov: bool, stays: bool) {
        if hov && self.glide {
            self.hot = Some(rr);
        } else if hov || stays {
            light(ui, rr);
        }
    }
}

/// A heading row: its band and small text.
fn head_row(ui: &mut Ui, rr: Rect, label: &str) {
    let t = ui.t;
    ui.c.fill_rect(rr, t.menu_pop_head);
    ui.c.text(
        Font::new(12),
        rr.x + 4.0,
        rr.y + 1.0 + (rr.h - ui::kit::menu::HEAD) / 2.0,
        t.menu_pop_head_text,
        label,
    );
}

/// A row under the mouse, or the ▸ row whose submenu is open.
fn light(ui: &mut Ui, rr: Rect) {
    super::super::playlist::menu_highlight(ui, rr, false);
}

/// A row's text: its label, its key (italic, at the right) and its ▸ (`sub`); dim when it cannot be chosen (`ok`).
#[allow(clippy::too_many_arguments)]
fn row_text(
    ui: &mut Ui,
    rr: Rect,
    label: &str,
    key: &str,
    sub: bool,
    ok: bool,
    caption: (f32, f32),
    hover: bool,
    open: bool,
) {
    let t = ui.t;
    let font = Font::new(14);
    // Text sits where it does at 100 %, moved by half of what the row lost.
    let (dy, my) = ((rr.h - ui::kit::menu::ROW) / 2.0, rr.cy());
    let color = if ok { t.menu_pop_text } else { t.menu_pop_dim };
    let color = color.with_alpha((f32::from(color.a) * caption.1) as u8);
    ui.c.text_clip(
        font,
        rr.x + 20.0 - caption.0,
        rr.y + 2.0 + dy,
        rr.w - 24.0,
        color,
        label,
    );
    let right = rr.right() - if sub { 16.0 } else { 8.0 };
    if !key.is_empty() {
        let sc = if ok {
            t.menu_pop_shortcut
        } else {
            t.menu_pop_dim.mix(t.menu_pop, 0.35)
        };
        ui.c.text_right(font.italic(), right, rr.y + 3.0 + dy, sc, key);
    }
    if sub {
        let caret = Rect::new(rr.right() - 15.0, my - 6.0, 12.0, 12.0);
        ui.menu_caret(caret, rr, hover, open, t.menu_pop_dim);
    }
}

/// A Recent projects row's label, key and whether it opens a submenu.
fn recent_text(s: &State, r: &Recent) -> (String, String, bool) {
    match r {
        Recent::Head => (crate::recent::HEADING.into(), String::new(), false),
        Recent::Project(n, p) => (
            crate::recent::hz_label(p),
            crate::recent::shortcut(&s.settings.bindings, *n),
            false,
        ),
        Recent::More => (crate::recent::MORE.into(), String::new(), true),
    }
}

/// Paints FILE's Recent projects section from the top of `at` (its x and width) down; `open`: the dropdown's open
/// submenu. Returns the y under it.
fn paint_recent(
    ui: &mut Ui,
    s: &State,
    rows: &[Recent],
    at: Rect,
    open: Option<usize>,
    lit: &mut Lit,
) -> f32 {
    let mt = ui::kit::menu::metrics(ui.c.scale);
    let mut y = at.y;
    for r in rows {
        let (label, key, sub) = recent_text(s, r);
        let (act, hint) = match r {
            Recent::Head => {
                head_row(ui, Rect::new(at.x, y, at.w, mt.head), &label);
                y += mt.head;
                continue;
            }
            Recent::Project(n, p) => (
                Action::MenuItem(0, RECENT_PICK + n),
                p.to_string_lossy().into_owned(),
            ),
            Recent::More => (
                Action::MenuSub(0, RECENT_MORE),
                "Older recent projects".to_string(),
            ),
        };
        let rr = Rect::new(at.x, y, at.w, mt.row);
        let hov = ui.hit(rr, act, hint);
        ui.menu_row(crate::app::MENU_DROPDOWN);
        lit.row(ui, rr, hov, sub && open == Some(RECENT_MORE));
        let caption = s
            .motion
            .borrow()
            .caption(crate::motion::Slot::Dropdown, lit.next());
        let is_more = matches!(r, Recent::More);
        row_text(
            ui,
            rr,
            &label,
            &key,
            sub,
            true,
            caption,
            hov,
            is_more && open == Some(RECENT_MORE),
        );
        if let Recent::Project(_, p) = r
            && crate::project_files::is_hz(p)
        {
            let font = Font::new(14);
            let cx = rr.x + 20.0 - caption.0 + ui.c.text_width(font, &label) + 10.0;
            let cy = rr.cy();
            let color = s
                .motion
                .borrow()
                .caption(crate::motion::Slot::Dropdown, lit.next())
                .1;
            ui.c.fill_circle(cx, cy, 5.0, ui.t.accent.with_alpha((255.0 * color) as u8));
            ui.c.polyline(
                &[(cx - 2.8, cy), (cx - 0.8, cy + 2.0), (cx + 3.2, cy - 2.8)],
                1.2,
                ui.t.menu_pop_text,
            );
        }
        y += mt.row;
    }
    y
}

/// A pattern's right-click menu in the playlist picker: the PATTERNS commands without the pattern list
/// (spec: ui/pattern-menu.md §3); commands not built yet are greyed out.
pub fn pattern_popup(x: f32, y: f32) -> crate::playlist::Popup {
    use crate::playlist::{Cmd, PItem, Popup};
    let items = PAT_CMDS
        .iter()
        .map(|it| match it.kind {
            Kind::Sep => PItem::sep(),
            Kind::Head => PItem::head(it.label),
            Kind::Item => match it.cmd {
                MenuCmd::Pattern(c) if it.works => {
                    PItem::new(it.label, Cmd::Pattern(c)).key(it.shortcut)
                }
                _ => PItem::not_yet(it.label).key(it.shortcut),
            },
        })
        .collect();
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// The Toolbars menu: the hint panel's and the bare toolbar's right-click menu (spec: ui/toolbar-menu.md §8).
pub fn hint_popup(s: &State, x: f32, y: f32) -> crate::playlist::Popup {
    crate::playlist::Popup {
        x,
        y,
        items: toolbar_items(s),
        sub: None,
        scroll: [0; 2],
    }
}

/// The Toolbars menu's entries, also VIEW > Toolbars ▸ (spec: ui/toolbar-menu.md §1, §8): Edit (the toolbar editor),
/// Separators, Flat buttons, Hint bar and Hide; the presets, the factory ones then the user's, the current layout's
/// checked.
pub fn toolbar_items(s: &State) -> Vec<crate::playlist::PItem> {
    use crate::playlist::{Cmd, Mark, PItem};
    use crate::views::toolbar::Switch;
    let o = s.toolbar;
    let switch = |label: &'static str, sw: Switch, on: bool| {
        PItem::new(label, Cmd::Toolbar(sw)).mark(Mark::Check(on))
    };
    let mut items = vec![
        PItem::head("Toolbars"),
        switch("Edit", Switch::Edit, s.bar.editing),
        switch("Separators", Switch::Separators, o.separators),
        switch("Flat buttons", Switch::Flat, o.flat),
        switch(
            "Show detected MIDI chords near the status bar",
            Switch::Chords,
            o.chords,
        ),
        PItem::sep(),
        switch("Status bar", Switch::HintBar, o.hint_bar),
        // A command: always the dim mark (§1).
        switch("Hide", Switch::Hide, false).key("Ctrl+F11"),
        PItem::col(),
    ];
    items.extend(preset_items(s));
    items
}

/// The toolbar presets as menu entries (spec: ui/toolbar-menu.md §8): "Presets" with the factory ones, then "User
/// presets" with the user's when there are any; the first one with the current layout checked.
pub fn preset_items(s: &State) -> Vec<crate::playlist::PItem> {
    use crate::playlist::{Cmd, Mark, PItem};
    use crate::toolbar::{PresetId, PRESETS};
    let factory = s.bar.layout.factory();
    let user = if factory.is_none() {
        s.bar.user_current().map(|p| p.name.clone())
    } else {
        None
    };
    let mut items = vec![PItem::head("Presets")];
    items.extend(PRESETS.iter().enumerate().map(|(i, p)| {
        PItem::new(p.name, Cmd::ToolbarPreset(PresetId::Factory(i)))
            .mark(Mark::Radio(factory == Some(i)))
    }));
    if !s.bar.user.is_empty() {
        items.push(PItem::head("User presets"));
        items.extend(s.bar.user.iter().map(|p| {
            let on = user.as_deref() == Some(p.name.as_str());
            PItem::new(
                p.name.clone(),
                Cmd::ToolbarPreset(PresetId::User(p.path.clone())),
            )
            .mark(Mark::Radio(on))
        }));
    }
    items
}

/// The toolbar editor's preset menu (spec: ui/toolbar-menu.md §8): Save preset as..., Delete preset (the current
/// layout's user preset only), then the presets.
pub fn editor_presets_popup(s: &State, x: f32, y: f32) -> crate::playlist::Popup {
    use crate::playlist::{Cmd, PItem};
    let mut items = vec![PItem::new("Save preset as...", Cmd::ToolbarSave)];
    let delete = PItem::new("Delete preset", Cmd::ToolbarDelete);
    items.push(
        if s.bar.layout.factory().is_none() && s.bar.user_current().is_some() {
            delete
        } else {
            delete.off()
        },
    );
    items.push(PItem::sep());
    items.extend(preset_items(s));
    crate::playlist::Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// The time display's right-click menu: Mode and Middle unit, one dot each (spec: ui/time-display.md §1).
pub fn clock_popup(s: &State, x: f32, y: f32) -> crate::playlist::Popup {
    use crate::clock::{Mode, RATES};
    use crate::playlist::{Cmd, Mark, PItem, Popup};
    let c = s.clock;
    let mode = |m: Mode| PItem::new(m.label(), Cmd::ClockMode(m)).mark(Mark::Radio(c.mode == m));
    let mut items = vec![PItem::head("Mode"), mode(Mode::Bar), mode(Mode::Msc)];
    items.extend((0..RATES.len()).map(|i| mode(Mode::Smpte(i))));
    items.push(PItem::head("Middle unit"));
    items.push(PItem::new("Step", Cmd::ClockBeat(false)).mark(Mark::Radio(!c.beat)));
    items.push(PItem::new("Beat", Cmd::ClockBeat(true)).mark(Mark::Radio(c.beat)));
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn indices() {
        let l = |i| item_at(FILE_MENU, i).map(|it| it.label);
        assert_eq!(l(FILE_NEW), Some("New"));
        assert_eq!(l(FILE_OPEN), Some("Open..."));
        assert_eq!(l(FILE_SAVE), Some("Save"));
        assert_eq!(l(FILE_SAVE_AS), Some("Save as..."));
        assert_eq!(l(FILE_EXPORT), Some("Export audio..."));
        assert_eq!(l(FILE_EXPORT_MP3), Some("Export MP3..."));
        assert_eq!(l(FILE_EXPORT_MIDI), Some("Export MIDI..."));
        assert_eq!(l(FILE_SETTINGS), Some("Settings..."));
        assert_eq!(l(FILE_EXIT), Some("Exit"));
        assert_eq!(
            item_at(PROJECT_MENU, PROJECT_INFO).map(|it| it.label),
            Some("Project info")
        );
        assert_eq!(
            item_at(HELP_MENU, HELP_ABOUT).map(|it| it.label),
            Some("About...")
        );
        assert_eq!(
            MENUS.iter().map(|m| m.title).collect::<Vec<_>>(),
            ["File", "Edit", "View", "Project", "Plugins", "Help"]
        );
    }

    /// The native menu bar (macOS) mirrors the 6 dropdowns accurately.
    #[test]
    fn bar_model_follows_the_dropdowns() {
        let mut app = crate::app::App::new(None);
        let bar = bar_model(&app.state);
        assert_eq!(
            bar.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(),
            ["File", "Edit", "View", "Project", "Plugins", "Help"]
        );
        for (mi, m) in MENUS.iter().enumerate() {
            let items: Vec<&Item> = m.cols.iter().flat_map(|(_, items)| items.iter()).collect();
            let rows: Vec<&BarRow> = bar[mi]
                .rows
                .iter()
                .filter(|r| r.pick.is_none_or(|(_, i)| i < PATTERN_PICK))
                .collect();
            let rows: Vec<&BarRow> = rows
                .into_iter()
                .filter(|r| r.kind != Kind::Sep || items.iter().any(|it| it.kind == Kind::Sep))
                .collect();
            let named: Vec<(&str, bool)> = rows
                .iter()
                .filter(|r| r.kind == Kind::Item)
                .map(|r| (r.label.as_str(), r.enabled))
                .collect();
            let want: Vec<(String, bool)> = items
                .iter()
                .filter(|it| it.kind == Kind::Item && in_menu(&app.state, mi, it))
                .map(|it| {
                    (
                        label_now(&app.state, mi, it).into_owned(),
                        active(&app.state, mi, it) && !opens_sub(mi, it),
                    )
                })
                .collect();
            let want: Vec<(&str, bool)> = want.iter().map(|(l, w)| (l.as_str(), *w)).collect();
            assert_eq!(named, want, "{}", m.title);
        }
        let save = bar[FILE_MENU]
            .rows
            .iter()
            .find(|r| r.label == "Save")
            .unwrap();
        assert_eq!(
            (save.shortcut.as_str(), save.pick),
            ("Ctrl+S", Some((FILE_MENU, FILE_SAVE)))
        );
        let playlist = bar[VIEW]
            .rows
            .iter()
            .find(|r| r.label == "Arranger")
            .unwrap();
        assert_eq!(
            pick(VIEW, playlist.pick.unwrap().1),
            Action::ToggleWin(Win::Playlist)
        );
        assert_eq!(playlist.mark, Mark::Check(app.state.shown(Win::Playlist)));
        // Patterns in use head PROJECT > patterns column, the current one marked.
        assert_eq!(
            bar[PROJECT_MENU].rows[0].label, "New pattern",
            "a new project uses no pattern yet"
        );
        app.state
            .session
            .project
            .project_mut_for_test()
            .patterns
            .iter_mut()
            .find(|p| p.number == 1)
            .expect("pattern 1")
            .name = Some("Intro".into());
        let first = bar_model(&app.state)[PROJECT_MENU].rows[0].clone();
        assert_eq!(
            (first.label.as_str(), first.mark, first.pick),
            (
                "Intro",
                Mark::Radio(true),
                Some((PROJECT_MENU, PATTERN_PICK + 1))
            )
        );
        // Live state: hiding the playlist unticks it.
        app.state.hide(Win::Playlist);
        let playlist = bar_model(&app.state)[VIEW]
            .rows
            .iter()
            .find(|r| r.label == "Arranger")
            .unwrap()
            .clone();
        assert_eq!(playlist.mark, Mark::Check(false));
        let declick = bar[PROJECT_MENU]
            .rows
            .iter()
            .find(|r| r.label == DECLICK_LABEL)
            .unwrap();
        assert_eq!(
            (declick.enabled, declick.pick),
            (false, None),
            "no native submenus yet"
        );
    }

    /// Every entry that works says what it does (`MenuCmd`), but for FILE's place-dispatched entries.
    #[test]
    fn working_entries_have_their_command() {
        let by_place = [
            (0, FILE_NEW),
            (0, FILE_OPEN),
            (0, FILE_SAVE),
            (0, FILE_SAVE_AS),
            (0, FILE_SAVE_VERSION),
            (0, FILE_EXPORT),
            (0, FILE_EXPORT_MP3),
            (0, FILE_EXPORT_MIDI),
            (0, FILE_EXIT),
        ];
        for (mi, m) in MENUS.iter().enumerate() {
            for (i, it) in m
                .cols
                .iter()
                .flat_map(|(_, items)| items.iter())
                .enumerate()
                .filter(|(_, it)| it.kind == Kind::Item)
            {
                if works(mi, it) && !by_place.contains(&(mi, i)) {
                    assert_ne!(
                        it.cmd,
                        MenuCmd::None,
                        "{} works but has no command",
                        it.label
                    );
                }
            }
        }
    }

    /// The ▸ entries with a built submenu work, and open it; the others stay greyed out.
    #[test]
    fn built_submenus_work_the_others_stay_greyed() {
        let app = crate::app::App::new(None);
        let mut built = Vec::new();
        for (mi, m) in MENUS.iter().enumerate() {
            for (i, it) in m
                .cols
                .iter()
                .flat_map(|(_, items)| items.iter())
                .enumerate()
                .filter(|(_, it)| it.sub)
            {
                let built_here = submenu(mi, it.label).is_some();
                assert_eq!(
                    works(mi, it),
                    built_here || matches!(it.cmd, MenuCmd::Params(_)),
                    "{}",
                    it.label
                );
                assert_eq!(
                    item_action(mi, i, it) == Action::MenuSub(mi, i),
                    built_here,
                    "{}",
                    it.label
                );
                if built_here {
                    built.push(it.label);
                }
            }
        }
        assert_eq!(
            built,
            [
                "New from template",
                "Import",
                ONE_CLICK_LABEL,
                DUMP_LOG_LABEL,
                "Toolbars",
                "Arrange windows",
                "Background",
                CLIPS_ALL_LABEL,
                CLIPS_SEL_LABEL,
                DECLICK_LABEL,
                LOGGER_SETTINGS_LABEL,
                "Effect",
                EDITORS_LABEL,
                KEY_FOCUS_LABEL,
                "Tutorials"
            ]
        );
        let labels = |menu, label| {
            submenu(menu, label).unwrap()(&app.state)
                .iter()
                .map(|p| p.label.to_string())
                .collect::<Vec<_>>()
        };
        let modes = [
            "Fade out only",
            "Transient",
            "Transient (tail continues)",
            "Standard (tail continues)",
            "Smooth (tail continues)",
            "Crossfade (tail continues)",
        ];
        assert_eq!(
            labels(PROJECT_MENU, DECLICK_LABEL),
            modes,
            "the six declick modes in order (spec: audio/declick.md)"
        );
        assert_eq!(
            labels(PLUGINS_MENU, EDITORS_LABEL),
            ["Attached", "Detached"]
        );
        let fx = submenu(PLUGINS_MENU, "Effect").unwrap()(&app.state);
        assert_eq!(
            fx,
            crate::plugin_menu::items(&app.state, crate::plugin_menu::Target::Fx(None), true)
        );
        assert_eq!(
            labels(PLUGINS_MENU, KEY_FOCUS_LABEL),
            ["Enabled", "Disabled"]
        );
    }

    /// PLUGINS' Categories / Simple / By vendor are the plugin menus' display mode.
    #[test]
    fn plugins_radios_are_the_plugin_menus_display_mode() {
        use crate::plugin_db::MenuView;
        let mut app = crate::app::App::new(None);
        let index = |label: &str| {
            MENUS[PLUGINS_MENU]
                .cols
                .iter()
                .flat_map(|(_, items)| items.iter())
                .position(|it| it.label == label)
                .unwrap()
        };
        let radios = |app: &crate::app::App| {
            let add = &bar_model(&app.state)[PLUGINS_MENU];
            ["Categories", "Simple", "By vendor"].map(|l| {
                add.rows
                    .iter()
                    .find(|r| r.label == l)
                    .map(|r| (r.enabled, r.mark))
                    .unwrap()
            })
        };
        assert_eq!(app.state.plugdb.prefs.menu_view, MenuView::Categories);
        assert_eq!(
            radios(&app),
            [
                (true, Mark::Radio(true)),
                (true, Mark::Radio(false)),
                (true, Mark::Radio(false))
            ]
        );
        app.menu_item(PLUGINS_MENU, index("By vendor"));
        assert_eq!(app.state.plugdb.prefs.menu_view, MenuView::Vendor);
        assert_eq!(
            radios(&app),
            [
                (true, Mark::Radio(false)),
                (true, Mark::Radio(false)),
                (true, Mark::Radio(true))
            ]
        );
        let footer = crate::plugin_menu::items(&app.state, crate::plugin_menu::Target::All, false);
        assert_eq!(
            footer
                .iter()
                .find(|i| i.label == "By vendor")
                .map(|i| i.mark),
            Some(crate::playlist::Mark::Radio(true))
        );
        crate::plugin_menu::run(
            &mut app,
            crate::plugin_menu::PlugCmd::View(MenuView::Simple),
        );
        assert_eq!(radios(&app)[1], (true, Mark::Radio(true)));
        app.menu_item(PLUGINS_MENU, index("Categories"));
        assert_eq!(app.state.plugdb.prefs.menu_view, MenuView::Categories);
    }
}
