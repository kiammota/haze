// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// Layout combo: Wide, Wide 2 and Wide 3 give 66, 74 and 82 px pitches
/// (Haze's widths), the strip's controls centred; the other five stay greyed and cannot be taken.
#[test]
fn layout_menu_width_variants() {
    use crate::views::mixer::{docks, meter_left, STRIP_W};
    let mut a = app();
    let mut seen = Vec::new();
    for (i, &l) in LAYOUTS.iter().enumerate() {
        let i = i as u8;
        let items = layout_menu(&a.state, 0.0, 0.0).items;
        let it = items.iter().find(|it| it.label == l).unwrap();
        let drawn = [WIDE, WIDE_2, WIDE_3, WIDE_ALT].contains(&i);
        assert_eq!(meter_left(i), i == WIDE_ALT, "{l}: alternate meter position");
        assert_eq!(it.enabled, drawn, "{l}");
        let before = a.state.mixer.layout;
        run(&mut a, MCmd::Layout(i));
        if !drawn {
            assert_eq!(a.state.mixer.layout, before, "{l} is not taken");
            continue;
        }
        assert_eq!(a.state.mixer.layout, i);
        assert_eq!(MixerUi::default().layout, i, "{l} is kept for the next start");
        let on = layout_menu(&a.state, 0.0, 0.0).items.into_iter().find(|it| it.label == l).unwrap().mark;
        assert_eq!(on, Mark::Radio(true), "{l} ticked");
        let d = docks(&a.state);
        // Painted: the strip and its hit rect take the width, the LED sits on the centred knob column.
        let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        let ws = &mut a.state.wins[crate::app::Win::Mixer.slot().unwrap()];
        (ws.maxed, ws.rect) = (false, ui::Rect::new(100.0, 100.0, 900.0, 500.0));
        a.state.z = vec![crate::app::Win::Mixer];
        a.paint(&mut c, None);
        let hit = |a: &App, h: MHit| {
            a.hits.iter().rev().find(|x| x.action == crate::app::Action::Mix(h)).map(|x| x.rect).unwrap()
        };
        let (s1, s2, led) = (hit(&a, MHit::Strip(1)), hit(&a, MHit::Strip(2)), hit(&a, MHit::Led(1)));
        assert_eq!((s1.w, s2.x - s1.x), (d.w - 6.0, d.w), "{l}");
        assert_eq!(led.cx(), s1.cx(), "{l}");
        assert_eq!(hit(&a, MHit::Strip(0)).w, STRIP_W - 6.0, "the master keeps Wide's width");
        seen.push(d.w);
    }
    assert_eq!(seen, [STRIP_W, 74.0, 82.0, STRIP_W]);
    let led_at = |a: &mut App, l: u8| {
        run(a, MCmd::Layout(l));
        let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        a.paint(&mut c, None);
        let led =
            a.hits.iter().rev().find(|x| x.action == crate::app::Action::Mix(MHit::Led(1))).map(|x| x.rect).unwrap();
        Some(led)
    };
    // The mute and solo controls stay put when the meter changes sides.
    assert_eq!(led_at(&mut a, WIDE), led_at(&mut a, WIDE_ALT));
    assert_eq!(
        layout_menu(&a.state, 0.0, 0.0).items.iter().find(|it| it.label == "Wide alt").unwrap().mark,
        Mark::Radio(true)
    );
    run(&mut a, MCmd::Layout(WIDE));
    assert_eq!(docks(&a.state).w, STRIP_W);
}

/// Dock to ▸ (radio) and Allow threaded processing (check), saved in the track; docked strips are drawn after the
/// master (left) or at the right edge (right) and do not scroll; a separator's gap is 6 px (spec: ui/mixer.md §6.1).
#[test]
fn docking_and_threading_entries() {
    use crate::views::mixer::{docks, SEP_W, STRIP_INSET, STRIP_W};
    let mut a = app();
    assert_eq!(track_entry(&a, 4, "Middle"), (true, Cmd::Mixer(MCmd::Dock(4, model::DOCK_MIDDLE)), Mark::Radio(true)));
    assert_eq!(track_entry(&a, 4, "Right").2, Mark::Radio(false));
    assert!(!track_entry(&a, 0, "Dock to").0, "the master stays put");
    assert_eq!(
        track_entry(&a, 4, "Allow threaded processing"),
        (true, Cmd::Mixer(MCmd::Threaded(4)), Mark::Check(true))
    );
    run(&mut a, MCmd::Dock(4, model::DOCK_RIGHT));
    run(&mut a, MCmd::Dock(2, model::DOCK_LEFT));
    run(&mut a, MCmd::Separator(7));
    run(&mut a, MCmd::Threaded(4));
    assert_eq!(track_entry(&a, 4, "Right").2, Mark::Radio(true));
    assert!(!track(&a.state.session, 4).unwrap().threaded);
    assert_eq!(track_entry(&a, 4, "Allow threaded processing").2, Mark::Check(false));
    let d = docks(&a.state);
    let ids = |p: usize| d.parts[p].iter().map(|e| e.0).collect::<Vec<_>>();
    assert_eq!((ids(0), ids(2)), (vec![2], vec![4]));
    assert_eq!(ids(1), vec![1, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]);
    // 1, 3, 5, 6 before 7: its gap.
    assert_eq!(d.place(7), Some((1, 4.0 * STRIP_W + SEP_W)));
    assert_eq!(d.widths, [STRIP_W, 14.0 * STRIP_W + SEP_W, STRIP_W]);
    // Painted: the right-docked strip at the right end of the strips, the left-docked one after the master.
    let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let ws = &mut a.state.wins[crate::app::Win::Mixer.slot().unwrap()];
    (ws.maxed, ws.rect) = (false, ui::Rect::new(100.0, 100.0, 900.0, 500.0));
    a.state.z = vec![crate::app::Win::Mixer];
    a.paint(&mut c, None);
    let at = |a: &App, n: u16| {
        a.hits.iter().rev().find(|h| h.action == crate::app::Action::Mix(MHit::Strip(n))).map(|h| h.rect).unwrap()
    };
    let (master, left, first, right) = (at(&a, 0), at(&a, 2), at(&a, 1), at(&a, 4));
    assert_eq!(left.x, master.right() + 2.0 * STRIP_INSET, "left-docked right after the master");
    assert_eq!(first.x, left.right() + 9.0 + 2.0 * STRIP_INSET, "then the gap and the middle strips");
    assert!(right.x > at(&a, 3).x && right.right() > 700.0, "right-docked at the right end: {right:?}");
    // Scrolling moves the middle strips only.
    a.state.mixer_scroll = 2.0 * STRIP_W;
    a.paint(&mut c, None);
    assert_eq!((at(&a, 2), at(&a, 4)), (left, right));
    assert_eq!(at(&a, 5).x, first.x, "Bus 5 where Bus 1 was");
    a.state.mixer_scroll = STRIP_W / 2.0;
    a.paint(&mut c, None);
    let clipped = at(&a, 1);
    assert_eq!(clipped.x, first.x - STRIP_INSET, "scrolled strips stop at the viewport edge");
    assert!(clipped.w < first.w, "the hidden part cannot receive pointer events");
}

#[test]
fn add_move_delete_tracks() {
    let mut a = app();
    let len = a.state.session.project.mixer.len();
    hit(&mut a, MHit::Add);
    assert_eq!(a.state.session.project.mixer.len(), len + 1);
    assert_eq!(a.state.selected_mixer, 17);
    track_mut(&mut a.state.session, 2).unwrap().name = Some("Two".into());
    a.state.session.project.project_mut_for_test().channels[0].mixer_track = 2;
    run(&mut a, MCmd::MoveRight(2));
    assert_eq!(name(&a.state.session, 3), "Two");
    assert_eq!(a.state.session.project.channels[0].mixer_track, 3, "channels follow their track");
    run(&mut a, MCmd::Delete(1));
    assert_eq!(name(&a.state.session, 2), "Two", "later tracks move left");
    assert_eq!(a.state.session.project.channels[0].mixer_track, 2);
    assert_eq!(a.state.session.project.mixer.len(), len, "deleted track is actually removed");
    run(&mut a, MCmd::InsertOne(2));
    assert_eq!(name(&a.state.session, 3), "Two");
    assert!(
        a.state.session.project.mixer.iter().enumerate().all(|(i, m)| usize::from(m.index) == i),
        "indices stay in order"
    );
}

#[test]
fn add_button_warps_cursor_and_scrolls_to_keep_plus_under_pointer() {
    use crate::views::mixer::{STRIP_INSET, STRIP_W};
    let mut a = app();
    let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let ws = &mut a.state.wins[crate::app::Win::Mixer.slot().unwrap()];
    (ws.maxed, ws.rect) = (false, ui::Rect::new(40.0, 40.0, 1800.0, 500.0));
    a.state.z = vec![crate::app::Win::Mixer];
    a.paint(&mut c, None);
    let pb = a.hits.iter().rev().find(|h| h.action == crate::app::Action::Mix(MHit::Add)).unwrap().rect;
    let last_strip = a
        .hits
        .iter()
        .rev()
        .find(|h| h.action == crate::app::Action::Mix(MHit::Strip(crate::mixer::inserts(&a.state.session))))
        .unwrap()
        .rect;
    assert!(
        (pb.cx() - (last_strip.right() + STRIP_INSET + STRIP_W / 2.0)).abs() < 0.01,
        "add button is centred in the next strip"
    );
    let start = (pb.cx() - 2.0, pb.cy() + 1.0);
    a.mouse_move(start.0, start.1);
    a.mouse_down();
    a.mouse_up();
    let w1 = a.warp.take().expect("warp after first add");
    assert_eq!(w1.1, start.1, "vertical coordinate preserved");
    assert!((w1.0 - (start.0 + STRIP_W)).abs() < 0.01, "warped by exact strip width");

    // Simulate OS cursor moving to w1 and clicking '+' again.
    a.mouse_move(w1.0, w1.1);
    a.paint(&mut c, None);
    let pb2 = a.hits.iter().rev().find(|h| h.action == crate::app::Action::Mix(MHit::Add)).unwrap().rect;
    assert!(pb2.contains(w1.0, w1.1), "warped cursor lands inside '+'");
    a.mouse_down();
    a.mouse_up();
    let w2 = a.warp.take().expect("warp after second add");
    assert!((w2.0 - (w1.0 + STRIP_W)).abs() < 0.01);

    // Narrow the mixer window so '+' hits the right edge: scroll adjusts to keep '+' visible.
    let docks = crate::views::mixer::docks(&a.state);
    let (plus, right) = crate::views::mixer::add_button_rect(&a.state, &docks);
    let width = 1800.0 - (right - plus.right()) + 2.0;
    a.state.wins[crate::app::Win::Mixer.slot().unwrap()].rect = ui::Rect::new(40.0, 40.0, width, 500.0);
    a.paint(&mut c, None);
    let pb3 = a.hits.iter().rev().find(|h| h.action == crate::app::Action::Mix(MHit::Add)).unwrap().rect;
    let scroll_before = a.state.mixer_scroll;
    a.mouse_move(pb3.cx(), pb3.cy());
    a.mouse_down();
    a.mouse_up();
    assert!(a.state.mixer_scroll > scroll_before, "scrolled right to keep '+' visible");
    if let Some(w3) = a.warp.take() {
        a.mouse_move(w3.0, w3.1);
    }
    a.paint(&mut c, None);
    let pb4 = a.hits.iter().rev().find(|h| h.action == crate::app::Action::Mix(MHit::Add)).unwrap().rect;
    assert!(pb4.contains(a.mouse.0, a.mouse.1), "'+' remains under cursor after scroll");
}

#[test]
fn add_button_warps_cursor_across_layouts_without_hardcoded_width() {
    let mut a = app();
    let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let ws = &mut a.state.wins[crate::app::Win::Mixer.slot().unwrap()];
    (ws.maxed, ws.rect) = (false, ui::Rect::new(40.0, 40.0, 1900.0, 500.0));
    a.state.z = vec![crate::app::Win::Mixer];

    // Switch to Wide 3 (88 px strips instead of 72 px) and verify the cursor warp follows the layout width.
    run(&mut a, MCmd::Layout(crate::mixer::WIDE_3));
    let expected_w = crate::views::mixer::strip_w(&a.state);
    assert!(expected_w > crate::views::mixer::STRIP_W);
    a.paint(&mut c, None);
    let pb = a.hits.iter().rev().find(|h| h.action == crate::app::Action::Mix(MHit::Add)).unwrap().rect;
    a.mouse_move(pb.cx(), pb.cy());
    a.mouse_down();
    a.mouse_up();
    let warp = a.warp.take().expect("warp in Wide 3 layout");
    assert!((warp.0 - (pb.cx() + expected_w)).abs() < 0.01);
    assert_eq!(warp.1, pb.cy());
}

#[test]
fn delete_single_and_multiple_tracks_updates_routes_channels_and_undo_redo() {
    let mut a = app();
    let initial_len = a.state.session.project.mixer.len();
    {
        track_mut(&mut a.state.session, 2).unwrap().name = Some("Kick".into());
        track_mut(&mut a.state.session, 3).unwrap().name = Some("Snare".into());
        track_mut(&mut a.state.session, 4).unwrap().name = Some("Bus".into());
        track_mut(&mut a.state.session, 4).unwrap().routes = vec![0, 2];
        track_mut(&mut a.state.session, 2).unwrap().slots[0] =
            Some(model::SlotPlugin { id: model::Id::NONE, name: "FX".into(), state: Vec::new() });
        a.state.session.project.project_mut_for_test().channels[0].mixer_track = 2;
        a.state.session.project.project_mut_for_test().channels[1].mixer_track = 4;
    }

    // Attempting to delete Master alone is refused.
    select(&mut a.state, 0, false);
    assert!(run(&mut a, MCmd::Delete(0)).is_some_and(|m| m.contains("master")));
    assert_eq!(a.state.session.project.mixer.len(), initial_len);

    // Collective deletion of [0, 2, 3]: Master (0) stays protected, 2 and 3 are removed in one undo step.
    select(&mut a.state, 0, false);
    select(&mut a.state, 2, true);
    select(&mut a.state, 3, true);
    let steps = a.state.session.history.at();
    a.state.session.fx_requests.clear();
    run(&mut a, MCmd::Delete(2));

    assert_eq!(a.state.session.history.at(), steps + 1, "one undo step for collective delete");
    assert_eq!(a.state.session.project.mixer.len(), initial_len - 2);
    // Former track 4 ("Bus") moved to index 2; its route to deleted track 2 was dropped.
    assert_eq!(name(&a.state.session, 2), "Bus");
    assert_eq!(track(&a.state.session, 2).unwrap().routes, vec![0]);
    // Channel 0 (was on deleted track 2) falls back to Master (0); channel 1 (was on 4) follows to 2.
    assert_eq!(a.state.session.project.channels[0].mixer_track, 0);
    assert_eq!(a.state.session.project.channels[1].mixer_track, 2);
    assert!(a.state.session.fx_requests.contains(&FxReq::Delete { track: 2, slot: 0 }));
    assert!(a.state.selected_mixer <= inserts(&a.state.session));

    // Undo restores both tracks, their names, slots, routes, and channel assignments in one step; Redo re-deletes.
    crate::history_ui::undo(&mut a.state);
    assert_eq!(a.state.session.project.mixer.len(), initial_len);
    assert_eq!((name(&a.state.session, 2), name(&a.state.session, 3), name(&a.state.session, 4)), ("Kick".into(), "Snare".into(), "Bus".into()));
    assert_eq!(a.state.session.project.channels[0].mixer_track, 2);
    assert_eq!(a.state.session.project.channels[1].mixer_track, 4);
    crate::history_ui::redo(&mut a.state);
    assert_eq!(a.state.session.project.mixer.len(), initial_len - 2);
    assert_eq!(name(&a.state.session, 2), "Bus");
}

// spec: ui/mixer-track-commands.md §4, §6
#[test]
fn trim_unused_tracks() {
    let mut a = app();
    a.state.session.project.project_mut_for_test().channels[3].mixer_track = 5;
    a.state.session.project.project_mut_for_test().channels[4].mixer_track = 9;
    track_mut(&mut a.state.session, 9).unwrap().name = Some("Nine".into());
    // 12 holds an effect, 11 feeds nothing but 9 sends to 13.
    track_mut(&mut a.state.session, 12).unwrap().slots[0] =
        Some(model::SlotPlugin { id: model::Id::NONE, name: "FX".into(), state: Vec::new() });
    track_mut(&mut a.state.session, 9).unwrap().routes = vec![13];
    assert_eq!(trim_list(&a.state.session, false), vec![4, 6, 7, 8, 10, 11, 14, 15, 16]);
    assert_eq!(trim_list(&a.state.session, true), vec![4, 6, 7, 8, 10, 11, 12, 14, 15, 16]);
    let len = a.state.session.project.mixer.len();
    run(&mut a, MCmd::Trim { non_empty: true });
    assert_eq!(a.state.session.project.mixer.len(), len - 10);
    assert!(a.state.session.project.mixer.iter().enumerate().all(|(i, m)| usize::from(m.index) == i));
    let tracks: Vec<u16> = a.state.session.project.channels.iter().map(|c| c.mixer_track).collect();
    assert_eq!(tracks, vec![1, 2, 3, 4, 5]);
    assert_eq!(name(&a.state.session, 5), "Nine");
    assert_eq!(track(&a.state.session, 5).unwrap().routes, vec![6], "its send follows 13 to 6");
    assert!(a.state.session.project.mixer.last().unwrap().routes.is_empty(), "the hidden last track stays");
    assert!(trim_list(&a.state.session, true).is_empty());
    // Nothing uses any insert: one stays.
    for c in a.state.session.project.project_mut_for_test().channels.iter_mut() {
        c.mixer_track = 0;
    }
    track_mut(&mut a.state.session, 5).unwrap().routes = vec![0];
    assert_eq!(trim_list(&a.state.session, true), vec![2, 3, 4, 5, 6]);
}

#[test]
fn mixer_keys() {
    use crate::keys::Key;
    let mut a = app();
    select(&mut a.state, 10, false);
    a.state.rack.sel = [1].into_iter().collect();
    assert!(key(&mut a, &Key::Character("l".into()), true, false));
    assert_eq!(a.state.session.project.channels[1].mixer_track, 10, "Ctrl+L");
    assert!(key(&mut a, &Key::Character("a".into()), true, false));
    assert_eq!(a.state.mixer.sel.len(), 17, "Ctrl+A");
    select(&mut a.state, 4, false);
    assert!(key(&mut a, &Key::Character("s".into()), false, true));
    assert!(!track(&a.state.session, 7).unwrap().enabled, "Alt+S");
    assert!(!key(&mut a, &Key::Character("q".into()), true, false));
}

/// Insert multiple... asks how many (a box opening on 2, selected) and inserts that many fresh tracks in front of
/// the track, one undo step; text that is not a number inserts none.
#[test]
fn insert_multiple_tracks() {
    let mut a = app();
    let len = a.state.session.project.mixer.len();
    let it = track_items(&a.state, 3).into_iter().find(|i| i.label == "Insert multiple...").unwrap();
    assert_eq!((it.enabled, it.cmd), (true, Cmd::Mixer(MCmd::InsertMultiple(3))));
    track_mut(&mut a.state.session, 3).unwrap().name = Some("Three".into());
    a.state.session.project.project_mut_for_test().channels[0].mixer_track = 3;
    run(&mut a, MCmd::InsertMultiple(3));
    let e = a.state.playlist.edit.clone().expect("the box");
    assert_eq!((e.target, e.text.as_str(), e.sel), (EditTarget::MixerInsert(3), "2", true));
    a.state.playlist.edit.as_mut().unwrap().text = "3".into();
    let steps = a.state.session.history.at();
    crate::playlist::commit_edit(&mut a.state);
    assert_eq!(a.state.session.project.mixer.len(), len + 3);
    assert_eq!(name(&a.state.session, 6), "Three");
    assert_eq!(a.state.session.project.channels[0].mixer_track, 6, "channels follow their track");
    assert_eq!((name(&a.state.session, 3), a.state.selected_mixer), ("Bus 3".to_string(), 3));
    assert_eq!(a.state.message.as_deref(), Some("Inserted 3 mixer tracks"));
    assert_eq!((a.state.session.history.at(), a.state.session.history.newest_done()), (steps + 1, Some(INSERT)));
    crate::history_ui::undo(&mut a.state);
    assert_eq!((a.state.session.project.mixer.len(), name(&a.state.session, 3)), (len, "Three".to_string()));
    assert_eq!(insert_many(&mut a.state, 3, "lots").as_deref(), Some("Insert multiple: \"lots\" is not a number"));
    assert_eq!(a.state.session.project.mixer.len(), len);
    insert_many(&mut a.state, 1, "1000");
    assert_eq!(a.state.session.project.mixer.len(), len + usize::from(INSERT_MAX), "at most INSERT_MAX at once");
}

/// File ▸ Save mixer track state writes the track's state under its name; Open mixer track state ▸ puts it on another
/// track (its old effects go, its name stays) and Insert from state ▸ inserts a track from it, each one undo step.
#[test]
fn mixer_track_states_save_open_and_insert() {
    let _ = std::fs::remove_dir_all(crate::mixer_state::dir().unwrap());
    let mut a = app();
    let file = |a: &App, n: u16| track_items(&a.state, n).into_iter().find(|i| i.label == "File").unwrap();
    let ins = |a: &App, n: u16| track_items(&a.state, n).into_iter().find(|i| i.label == "Insert from state").unwrap();
    assert_eq!(
        (file(&a, 2).children[0].children[0].label.as_ref(), file(&a, 2).children[0].children[0].enabled),
        ("(no saved states)", false)
    );
    assert!(!ins(&a, 2).children[0].enabled);
    let balance = engine::effects::balance::Settings { v: [0, 128] }.to_state();
    {
        let m = track_mut(&mut a.state.session, 2).unwrap();
        (m.name, m.color, m.volume) = (Some("Lead".into()), Some(Rgb::new(10, 20, 30)), Some(0.5));
        m.slots[1] =
            Some(model::SlotPlugin { id: model::Id::NONE, name: "Fruity Balance".into(), state: balance.clone() });
        m.slot_mix[1] = 0.6;
    }
    assert_eq!(run(&mut a, MCmd::SaveState(2)).as_deref(), Some("Saved the mixer track state \"Lead\""));
    let path = crate::mixer_state::list()[0].1.clone();
    assert_eq!(file(&a, 2).children[0].children[0].cmd, Cmd::Mixer(MCmd::OpenState(2, path.clone())));
    assert_eq!(ins(&a, 5).children[0].cmd, Cmd::Mixer(MCmd::InsertState(5, path.clone())));
    // Open on track 3: its own effect goes, its name stays.
    track_mut(&mut a.state.session, 3).unwrap().slots[0] =
        Some(model::SlotPlugin { id: model::Id::NONE, name: "Fruity Balance".into(), state: balance.clone() });
    let steps = a.state.session.history.at();
    a.state.session.fx_requests.clear();
    run(&mut a, MCmd::OpenState(3, path.clone()));
    let t3 = track(&a.state.session, 3).unwrap();
    assert_eq!((t3.name.as_deref(), t3.volume, t3.slots[0].is_none(), t3.slot_mix[1]), (None, Some(0.5), true, 0.6));
    assert_eq!(t3.slots[1].as_ref().map(|p| p.state.clone()), Some(balance.clone()));
    assert!(a.state.session.fx_requests.contains(&FxReq::Delete { track: 3, slot: 0 }));
    assert_eq!(a.state.session.history.at(), steps + 1);
    // Insert in front of track 5: a new track 5 named after the state; the old 5 is now 6.
    track_mut(&mut a.state.session, 5).unwrap().name = Some("Old five".into());
    run(&mut a, MCmd::InsertState(5, path));
    assert_eq!((name(&a.state.session, 5), name(&a.state.session, 6)), ("Lead".to_string(), "Old five".to_string()));
    assert_eq!(track(&a.state.session, 5).unwrap().color, Some(Rgb::new(10, 20, 30)));
    assert_eq!(a.state.session.history.at(), steps + 2);
    crate::history_ui::undo(&mut a.state);
    assert_eq!(name(&a.state.session, 5), "Old five");
    let _ = std::fs::remove_dir_all(crate::mixer_state::dir().unwrap());
}

#[test]
fn strip_mute_and_solo_buttons_control_the_track() {
    use crate::app::{Action, Win};
    let mut a = app();
    let mut c = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    a.state.z = vec![Win::Mixer];
    let click = |a: &mut App, c: &mut ui::Canvas, hit: MHit| {
        a.invalidate();
        a.paint(c, None);
        let r = a.hits.iter().rev().find(|h| h.action == Action::Mix(hit)).expect("strip control").rect;
        a.mouse_move(r.cx(), r.cy());
        a.mouse_down();
        a.mouse_up();
    };
    let enabled = |a: &App, n| track(&a.state.session, n).unwrap().enabled;
    assert!(enabled(&a, 1));
    click(&mut a, &mut c, MHit::Led(1));
    assert!(!enabled(&a, 1));
    click(&mut a, &mut c, MHit::Led(1));
    assert!(enabled(&a, 1));
    assert!(right(&mut a, MHit::Led(1)));
    assert!(solo_active(&a.state, 1));
    assert!(!solo_active(&a.state, 2));
    assert!(!enabled(&a, 2));
    assert!(right(&mut a, MHit::Led(1)));
    assert!(!solo_active(&a.state, 1));
    assert!(enabled(&a, 2));
}
