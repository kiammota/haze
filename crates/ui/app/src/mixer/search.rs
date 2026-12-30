// Copyright (C) 2026 Haze contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Mixer track search uses the shared Settings search field and text editor.

use super::*;
use crate::keys::{Key, NamedKey};

pub(crate) fn open_find(app: &mut App) {
    let m = &mut app.state.mixer;
    m.finding = true;
    crate::line_edit::select_all(&m.find, &mut m.find_cursor, &mut m.find_anchor);
    app.invalidate();
}

pub fn clear_find(s: &mut State) {
    s.mixer.find.clear();
    s.mixer.find_cursor = 0;
    s.mixer.find_anchor = None;
    s.mixer.find_view.reset_scroll();
}

/// Select and reveal the best matching strip without changing the audio model.
pub fn select_find_match(s: &mut State) {
    let query = s.mixer.find.trim();
    if query.is_empty() {
        return;
    }
    let number = query.parse::<u16>().ok();
    let prepared = crate::fuzzy::PreparedQuery::new(query);
    let best = if let Some(n) = number.filter(|&n| n <= inserts(&s.session)) {
        Some(n)
    } else {
        (0..=inserts(&s.session))
            .filter_map(|n| {
                let label = name(&s.session, n);
                let score = crate::fuzzy::match_query(&prepared, &label, "")?.score;
                Some((n, score, label.eq_ignore_ascii_case(query)))
            })
            .max_by_key(|&(n, score, exact)| (exact, score, std::cmp::Reverse(n)))
            .map(|(n, _, _)| n)
    };
    let Some(n) = best else { return };
    select(s, n, false);
    let docks = crate::views::mixer::docks(s);
    let Some((1, left)) = docks.place(n) else {
        return;
    };
    let (r, _) = crate::views::frame_rects(
        s,
        crate::app::Win::Mixer,
        s.win_rect(crate::app::Win::Mixer),
    );
    let area = docks.area(crate::views::mixer::strips_rect(r));
    let scroll = s.mixer_scroll;
    if left < scroll {
        s.mixer_scroll = left;
    } else if left + docks.w > scroll + area.w {
        s.mixer_scroll = (left + docks.w - area.w).max(0.0);
    }
}

pub fn find_key(app: &mut App, key: &Key, ctrl: bool, alt: bool, shift: bool) {
    if matches!(key, Key::Named(NamedKey::Enter | NamedKey::Escape)) {
        app.state.mixer.finding = false;
    } else {
        let m = &mut app.state.mixer;
        let outcome = crate::line_edit::handle_key(
            &mut m.find,
            &mut m.find_cursor,
            &mut m.find_anchor,
            key,
            ctrl,
            alt,
            shift,
        );
        if outcome == crate::line_edit::KeyOutcome::Changed {
            select_find_match(&mut app.state);
        }
    }
    app.invalidate();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_selects_by_name_and_number_and_keeps_selection_on_close() {
        let mut app = App::new(None);
        crate::edit::mixer::track_mut(&mut app.state.session, 3)
            .unwrap()
            .name = Some("Snare room".into());
        open_find(&mut app);
        find_key(
            &mut app,
            &Key::Character("Snare room".into()),
            false,
            false,
            false,
        );
        assert_eq!(app.state.selected_mixer, 3);
        find_key(&mut app, &Key::Character("a".into()), true, false, false);
        find_key(&mut app, &Key::Character("7".into()), false, false, false);
        assert_eq!(app.state.selected_mixer, 7);
        find_key(&mut app, &Key::Named(NamedKey::Escape), false, false, false);
        assert!(!app.state.mixer.finding);
        assert_eq!(app.state.selected_mixer, 7);
    }
}
