// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// Clone, move and delete renumber the channels' notes so each note keeps its channel (§17-18).
/// The container window of a channel's container follows the channel when it moves, and so does the palette
/// replacing a row's generator; both close when the row is deleted.
#[test]
fn the_container_window_follows_its_channel() {
    let mut app = App::new(None);
    app.state.container.at = (2, crate::container::CHANNEL);
    app.state.raise(Win::Container);
    app.state.palette.target = crate::plugin_menu::Target::Replace(2);
    app.state.raise(Win::PluginPalette);
    app.state.rack.select_only(2);
    move_selected(&mut app, -1);
    assert_eq!(
        (app.state.container.at, app.state.palette.target),
        ((1, crate::container::CHANNEL), crate::plugin_menu::Target::Replace(1))
    );
    delete_step(&mut app, &[1]);
    assert!(!app.state.shown(Win::Container) && !app.state.shown(Win::PluginPalette), "their row went");
}

/// The event editor shows its channel's events after the channel moves, and closes when the channel is deleted.
#[test]
fn the_event_editor_follows_its_channel() {
    use model::target::{channel, CHANNEL_VOLUME};
    let mut app = App::new(None);
    app.state.events.target = channel(2, CHANNEL_VOLUME);
    app.state.raise(Win::Events);
    app.state.rack.select_only(2);
    move_selected(&mut app, -1);
    assert_eq!(app.state.events.target, channel(1, CHANNEL_VOLUME));
    delete_step(&mut app, &[1]);
    assert!(!app.state.shown(Win::Events), "its channel went");
}

/// Undo and redo of a load reach the channel's Lemon Sampler on the next tick: its sample, root note and stretch
/// match the channel again, back to no sample at all; a channel a drop made loses its instrument and gets it back.
/// A clone's instrument is a copy of the original's as it plays now, not one made from the channel's settings: a
/// value set only on the instance comes along (`Command::CloneChannel`, hosted from the kept state on the tick).
#[test]
fn a_clone_copies_the_instrument_state() {
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    let r = sampler_row(&app);
    app.plugin_tick();
    assert!(app.state.session.plugins.set_param_named(r, crate::edit::rack::SAMPLER_DECLICK, 4.0));
    let params = |app: &App, r: usize| {
        let st = app.state.session.plugins.state(r).expect("hosted");
        let (_, json) = crate::plugins::state_json(&st);
        serde_json::from_slice::<serde_json::Value>(json).unwrap()["params"].clone()
    };
    let want = params(&app, r);
    clone_rows(&mut app, &[r]);
    app.plugin_tick();
    assert_eq!(params(&app, r + 1), want, "the clone plays as the original");
    assert_eq!(
        app.state.session.project.channels[r + 1].sound.declick,
        app.state.session.project.channels[r].sound.declick
    );
}
