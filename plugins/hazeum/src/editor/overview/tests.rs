// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[test]
fn selecting_envelopes_and_lfos_updates_the_visible_controls() {
    let params = crate::params::WaveParams::default();
    let vals = Vals::new(&params, params.live.clone(), None);
    let mut overview = State::default();

    let envelope_tab = State::tab(ENV, 2, 3);
    let lfo_tab = State::tab(LFO, 3, 4);
    assert_eq!(
        overview.click(envelope_tab.cx(), envelope_tab.cy()),
        Some(Action::Select)
    );
    assert_eq!(
        overview.click(lfo_tab.cx(), lfo_tab.cy()),
        Some(Action::Select)
    );
    assert_eq!(overview.env, 2);
    assert_eq!(overview.lfo, 3);
    let controls = overview.controls(&vals);
    for id in super::super::mod_page::ENVELOPES[2][..4]
        .iter()
        .chain([super::super::mod_page::LFOS[3][1]].iter())
    {
        assert!(
            controls.iter().any(|control| control.id == *id),
            "missing {id}"
        );
    }
}

#[test]
fn linked_oscillators_show_only_editable_frame_controls() {
    let params = crate::params::WaveParams::default();
    let mut vals = Vals::new(&params, params.live.clone(), None);
    let overview = State::default();
    vals.edit_plain("ob_follow", 1.0);
    let controls = overview.controls(&vals);
    assert!(controls.iter().any(|control| control.id == "ob_follow"));
    assert!(!controls.iter().any(|control| control.id == "ob_pos"));
    vals.edit_plain("ob_follow", 0.0);
    assert!(
        overview
            .controls(&vals)
            .iter()
            .any(|control| control.id == "ob_pos")
    );
}

#[test]
fn headings_open_the_corresponding_detail_page() {
    let mut overview = State::default();
    for (i, x) in OSC_X.into_iter().enumerate() {
        assert_eq!(overview.click(x + 10.0, 100.0), Some(Action::Osc(i)));
    }
    assert_eq!(
        overview.click(FILTER.x + 10.0, FILTER.y + 10.0),
        Some(Action::Page(Page::Mix))
    );
    assert_eq!(
        overview.click(FX.x + 10.0, FX.y + 10.0),
        Some(Action::Page(Page::Fx))
    );
}

#[test]
fn every_visible_control_has_a_registered_host_parameter() {
    let params = crate::params::WaveParams::default();
    let mut vals = Vals::new(&params, params.live.clone(), None);
    let mut overview = State::default();

    for linked in [false, true] {
        for id in [
            "ob_follow",
            "oc_follow",
            "ob_follow-table",
            "oc_follow-table",
        ] {
            vals.edit_plain(id, f32::from(u8::from(linked)));
        }
        for env in 0..3 {
            overview.env = env;
            for lfo in 0..4 {
                overview.lfo = lfo;
                let ids = super::super::mod_page::LFOS[lfo];
                for sync in [false, true] {
                    vals.edit_plain(ids[3], f32::from(u8::from(sync)));
                    for custom in [false, true] {
                        vals.edit_plain(ids[6], f32::from(u8::from(custom)));
                        for control in overview.controls(&vals) {
                            assert!(
                                vals.ptrs.contains_key(control.id),
                                "unregistered control {}",
                                control.id
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn lfo_rates_are_formatted_to_fit_the_overview() {
    let params = crate::params::WaveParams::default();
    let vals = Vals::new(&params, params.live.clone(), None);
    for id in ["lfo1_rate", "lfo2_rate", "lfo3_rate", "lfo4_rate"] {
        assert_eq!(compact_value_text(&vals, id), "1.00 Hz");
    }
}
