// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The plugin frame's title for a mixer slot: "Name (Insert N)" / "(Master)" (§7).
#[cfg(plugin_windows)]
pub fn fx_info(p: &model::Project, key: usize) -> Option<crate::plugin_window::ChannelInfo> {
    let (t, k) = crate::plugins::fx_of(key)?;
    let m = p.mixer.iter().find(|m| m.index == t)?;
    let name = m
        .slot_names
        .get(usize::from(k))
        .cloned()
        .flatten()
        .or_else(|| {
            m.slots
                .get(usize::from(k))?
                .as_ref()
                .map(crate::project_plugins::slot_title)
        })?;
    Some(crate::plugin_window::ChannelInfo {
        misc: None,
        icon: None,
        name,
        target: m.name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| {
            if t == 0 {
                "Master".into()
            } else {
                format!("Bus {t}")
            }
        }),
        enabled: m.slot_on[usize::from(k)],
        volume: 0.8,
        pan: 0.0,
        pitch_cents: 0,
        range: 2,
        track: t,
        max_track: t,
    })
}

/// The input choices for track `t`, as its input menu lists them; `marked`: the track's current input marked (an
/// audio track's Select audio input ▸, spec: ui/playlist.md §6c). `None` when the device has no inputs.
pub fn input_items(s: &crate::session::Session, t: u16, marked: bool) -> Option<Vec<PItem>> {
    let d = crate::device::input_source();
    let (pairs, monos) = input_choices(d.as_ref());
    let driver = d.map(|d| d.name).unwrap_or_default();
    if pairs.is_empty() && monos.is_empty() {
        return None;
    }
    let now = track(s, t).map_or(-1, |m| m.audio_in);
    let item = |(v, name): (i32, String)| {
        let it = PItem::new(name, Cmd::Mixer(MCmd::Input(t, v)));
        if marked {
            it.mark(Mark::Radio(v == now))
        } else {
            it
        }
    };
    let mut items = Vec::new();
    if !pairs.is_empty() {
        items.push(PItem::head(format!("{driver} - stereo")));
        items.extend(pairs.into_iter().map(item));
    }
    items.push(PItem::head(format!("{driver} - mono")));
    items.extend(monos.into_iter().map(item));
    items.extend([PItem::sep(), item((-1, "(none)".into()))]);
    Some(items)
}

/// The input clock's (`input`) or the track latency combo's menu (spec: audio/track-io.md §1.1, §2.6): Reset, Set in
/// ms / samples / beats, and the checks Adjust position of recorded audio (input) and Delay audio output (greyed on the
/// master, which has no direct output of its own). Set from ▸ and Bypass track latency compensation stay greyed at FL's
/// defaults: Lemon shows no track's measured plugin delay to set from, and the bypass needs engine states and a saved
/// place that are not established.
pub fn latency_menu(s: &crate::session::Session, t: u16, input: bool, x: f32, y: f32) -> Popup {
    use crate::typein::LatUnit;
    let now = track(s, t).map_or(0.0, |m| if input { m.latency_in } else { m.latency_out });
    let check = |on: bool| Cmd::Mixer(MCmd::LatencyCheck(t, input, !on));
    let set = |label: &'static str, u: LatUnit| {
        PItem::new(label, Cmd::Mixer(MCmd::Latency(t, input, Some(u))))
    };
    let reset = PItem::new("Reset", Cmd::Mixer(MCmd::Latency(t, input, None)));
    let mut items = vec![
        PItem::head(format!(
            "{} latency: {}",
            if input { "Input" } else { "Track" },
            latency_text(now)
        )),
        if now == 0.0 { reset.off() } else { reset },
        set("Set in ms...", LatUnit::Ms),
        set("Set in samples...", LatUnit::Samples),
        set("Set in beats...", LatUnit::Beats),
    ];
    if input {
        let on = track(s, t).is_none_or(|m| m.adjust_recorded);
        items.extend([
            PItem::sep(),
            PItem::new("Adjust position of recorded audio", check(on)).mark(Mark::Check(on)),
        ]);
    } else {
        let on = track(s, t).is_none_or(|m| m.delay_output);
        let delay = PItem::new("Delay audio output", check(on)).mark(Mark::Check(on));
        items.extend([
            PItem::sub("Set from", vec![PItem::not_yet("(nothing to set it from)")]),
            PItem::sep(),
            if t == 0 { delay.off() } else { delay },
            PItem::head("Bypass track latency compensation"),
            PItem::not_yet("Never").mark(Mark::Radio(true)),
            PItem::not_yet("Always").mark(Mark::Radio(false)),
            PItem::not_yet("When recording or not playing").mark(Mark::Radio(false)),
        ]);
    }
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

/// Trim unused tracks ▸ (spec: ui/mixer-track-commands.md §6): each choice with the number of tracks it deletes.
pub fn trim_items(s: &crate::session::Session) -> Vec<PItem> {
    [
        (false, "Unlinked tracks only"),
        (true, "Unlinked and non-empty tracks"),
    ]
    .into_iter()
    .map(|(non_empty, label)| {
        let k = trim_list(s, non_empty).len();
        let it = PItem::new(
            format!("{label} ({k})"),
            Cmd::Mixer(MCmd::Trim { non_empty }),
        );
        if k == 0 { it.off() } else { it }
    })
    .collect()
}
