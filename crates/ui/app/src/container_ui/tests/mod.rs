// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

mod automation;
mod editing;
mod wrapping;

use super::*;
use std::sync::Arc;
use engine::chain;
use model::target::{self, MEMBER_WET};
use model::{Id, SlotPlugin};
use crate::mixer::{run, MCmd};
use crate::app::Win;
use crate::knobs::KnobUi;
use crate::plugins::MEMBER_KEY;

/// The links of a serial chain through `n` nodes of [`patcher_state`], each at `level`.
fn chain_links(n: u32, level: f32) -> Vec<(u32, u32, f32)> {
    let (input, output) = (|k: u32| 1003 + 3 * k, |k: u32| 1004 + 3 * k);
    let mut l = vec![(if n == 0 { 1001 } else { input(0) }, 1000, level)];
    l.extend((1..n).map(|k| (input(k), output(k - 1), level)));
    if n > 0 {
        l.push((1001, output(n - 1), level));
    }
    l
}

/// The command of entry `label` of a menu's items.
fn cmd_of(items: &[PItem], label: &str) -> Cmd {
    items
        .iter()
        .find(|i| i.label == label)
        .unwrap_or_else(|| panic!("no {label:?}"))
        .cmd
        .clone()
}

/// The original's Patcher state built by hand (spec: plugins/patcher/state.md §1 to §5): `nodes` as (plugin, the
/// node's own name, its state), node k with id 1002 + 3k, its audio input 1003 + 3k and output 1004 + 3k; Audio
/// input 1000 and Audio output 1001; then `links` as (to, from, level).
fn patcher_state(nodes: &[(&str, &str, &[u8])], links: &[(u32, u32, f32)]) -> Vec<u8> {
    let chunk = |id: u32, body: &[u8]| -> Vec<u8> {
        [
            &id.to_le_bytes()[..],
            &(body.len() as u64).to_le_bytes(),
            body,
        ]
        .concat()
    };
    let utf16 = |s: &str| -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    };
    let words = |w: &[u32]| -> Vec<u8> { w.iter().flat_map(|x| x.to_le_bytes()).collect() };
    let mut b = 4u32.to_le_bytes().to_vec();
    b.extend(chunk(1000, &[0; 64]));
    for (k, &(plugin, name, state)) in nodes.iter().enumerate() {
        let id = 1002 + 3 * k as u32;
        let mut g = chunk(5000, &words(&[2, id, 0, 0, 1, 5, 0, 0, 0, 0]));
        g.extend(chunk(5004, &utf16(plugin)));
        g.extend(chunk(5008, &utf16(plugin)));
        g.extend(chunk(5010, &utf16(name)));
        g.extend(chunk(5005, state));
        g.extend(chunk(
            5009,
            &words(&[
                0,
                0,
                id + 1,
                0,
                model::plugin_state::patcher::AUDIO_IN,
                0,
                0,
            ]),
        ));
        g.extend(chunk(
            5009,
            &words(&[
                0,
                0,
                id + 2,
                0,
                model::plugin_state::patcher::AUDIO_OUT,
                0,
                0,
            ]),
        ));
        g.extend(chunk(5001, &[]));
        b.extend(chunk(0, &g));
    }
    for (id, name) in [(1000, "Audio input"), (1001, "Audio output")] {
        b.extend(chunk(
            0,
            &[
                chunk(1400, &words(&[id, 0, 0, 7, 2, 0, 0])),
                chunk(1402, &utf16(name)),
                chunk(1401, &[]),
            ]
            .concat(),
        ));
    }
    for &(to, from, level) in links {
        let d = [
            words(&[to, 0, from, 0]),
            level.to_le_bytes().to_vec(),
            words(&[2, 0, 0]),
        ]
        .concat();
        b.extend(chunk(0, &[chunk(1300, &d), chunk(1301, &[])].concat()));
    }
    b.extend(chunk(1001, &[]));
    b
}

/// A tick as the program runs it for the mixer: ids for new slots, the mixer's requests, instances following ids.
fn tick(a: &mut App) {
    a.state
        .session
        .control
        .settle(a.state.session.project.project_mut_for_test());
    a.mixer_tick();
    a.follow_ids(false, true);
}

/// An app with Haze's effects, the limiter in slot 1 and the delay in slot 2 of track 2; the two names.
fn two_effects() -> (App, String, String) {
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    a.reset_hosted();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    a.state.plugdb.rebuild(&a.state.session.plugins);
    let find = |a: &App, n: &str| {
        a.state
            .session
            .plugins
            .effects
            .iter()
            .position(|e| e.desc.name.contains(n))
            .unwrap()
    };
    let (lim, del) = (find(&a, "HazeComp"), find(&a, "HazeLay"));
    let names = (
        a.state.session.plugins.effects[lim].desc.name.clone(),
        a.state.session.plugins.effects[del].desc.name.clone(),
    );
    crate::mixer::select(&mut a.state, 2, false);
    run(&mut a, MCmd::AddEffect(0, lim));
    run(&mut a, MCmd::AddEffect(1, del));
    tick(&mut a);
    (a, names.0, names.1)
}

fn names(a: &App, slot: u8) -> Vec<String> {
    members(&a.state.session, 2, slot)
        .unwrap_or_default()
        .into_iter()
        .map(|m| m.name)
        .collect()
}

/// The container window's menu of member `i`, the window showing the container in slot 1 of track 2.
fn menu_of(a: &mut App, i: usize) -> Vec<PItem> {
    show(&mut a.state, 2, 0);
    a.container_act(CAct::Menu(i));
    a.state
        .playlist
        .popup
        .take()
        .expect("the member's menu")
        .items
}

/// An app with Haze's instruments and effects, rack row 0 played by Lemon Trio; its ticks.
fn trio_channel() -> App {
    let mut a = App::new(None);
    a.state.session.plugins = crate::plugins::Plugins::default();
    a.state.session.plugins.available = crate::plugins::builtin();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    a.state.session.plugins.set_rate(48000);
    a.state.plugdb.rebuild(&a.state.session.plugins);
    a.plugin_tick();
    a.plugin_tick();
    let trio = a
        .state
        .session
        .plugins
        .index_of(crate::osc3::LEMON_TRIO)
        .unwrap();
    crate::plugin_menu::replace_generator(&mut a, trio, 0);
    ticks(&mut a);
    a
}

fn ticks(a: &mut App) {
    (0..3).for_each(|_| a.plugin_tick());
}

// spec: plugins/patcher/README.md "3.3 Patcherize (slot menu, channel menu)" (Shift+drop), "2.8 Presets and Patcherize"
