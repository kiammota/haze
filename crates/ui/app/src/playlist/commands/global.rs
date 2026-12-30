// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use std::ops::ControlFlow;

pub(super) fn run_global(
    app: &mut App,
    cmd: Cmd,
    grid: Option<Rect>,
    was: Option<Popup>,
) -> ControlFlow<Option<String>, Cmd> {
    match cmd {
        Cmd::SettingsGroup(tab, group) => {
            app.open_settings_group(tab, group);
            ControlFlow::Break(None)
        }
        Cmd::GoStart => {
            app.state.session.song_pos = 0;
            if app.state.session.transport.playing() && app.state.session.transport.song() {
                app.play_song_from(0);
            } else if app.state.session.transport.paused() {
                app.state.session.transport.stop();
            }
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::SliceAtCursor => {
            if let Some(grid) = grid.filter(|g| g.contains(app.mouse.0, app.mouse.1)) {
                let g = PGeom::new(&app.state, grid);
                let tick = snap_round(&app.state, &g, g.tick_at(app.mouse.0), false);
                let track = g.track_at(app.mouse.1);
                if arr_edit(&mut app.state, ARRANGER_EDIT, |s| {
                    slice(&mut s.session, tick, track, track)
                }) == 0
                {
                    crate::history::unrecord(&mut app.state.session);
                }
            }
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::Browser(b) => ControlFlow::Break(app.browser_cmd(b)),
        // A handle's Type in value...: the box where its menu was (spec: ui/playlist-fades-gain.md §2).
        Cmd::Handle(i, crate::clip_handles::HCmd::TypeIn(h)) => {
            let at = was.as_ref().map_or(app.mouse, |p| (p.x, p.y));
            start_edit(&mut app.state, EditTarget::Handle(i, h), at);
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::Plugin(c) => ControlFlow::Break(crate::plugin_menu::run(app, c)),
        Cmd::PluginPalette {
            target,
            track,
            anchor,
            replacing,
        } => {
            let at = was.as_ref().map_or(app.mouse, |p| (p.x, p.y));
            app.open_plugin_palette_anchored(target, at, track, anchor, replacing);
            ControlFlow::Break(None)
        }
        Cmd::MergeAutomation => ControlFlow::Break(crate::playlist_merge::merge_automation(app)),
        Cmd::MergeClips(false) => {
            let kinds: Vec<_> = app
                .state
                .playlist
                .sel
                .iter()
                .filter_map(|&i| clips(&app.state.session).get(i))
                .map(|c| source_kind(&app.state.session, c.source))
                .collect();
            if kinds.len() < 2 {
                return ControlFlow::Break(Some("Merge: select two or more clips".into()));
            }
            if kinds.iter().all(|k| matches!(k, PickKind::Pattern)) {
                return ControlFlow::Break(crate::playlist_merge::merge_selected(
                    &mut app.state,
                    false,
                ));
            }
            if kinds.iter().all(|k| matches!(k, PickKind::Automation)) {
                return ControlFlow::Break(crate::playlist_merge::merge_automation(app));
            }
            // Audio and mixed sources are rendered together, preserving their audible result.
            let m = consolidate_at(app, false, true);
            app.invalidate();
            ControlFlow::Break(Some(m))
        }
        Cmd::Project(c) => ControlFlow::Break(crate::project_picker::run(app, c)),
        Cmd::Rack(c) => ControlFlow::Break(crate::rack::run(app, c)),
        Cmd::Tempo(c) => ControlFlow::Break(crate::tempo_menu::run(app, c)),
        Cmd::Mixer(c) => ControlFlow::Break(crate::mixer::run(app, c)),
        Cmd::TrackMode(t, crate::track_links::Mode::NewInstrument(i)) => {
            ControlFlow::Break(crate::track_links_ui::new_instrument(app, t, i))
        }
        Cmd::SlotWin(t, c) => {
            let was = std::mem::replace(&mut app.state.selected_mixer, t);
            let m = run(app, *c);
            app.state.selected_mixer = was;
            ControlFlow::Break(m)
        }
        Cmd::Param(c) => ControlFlow::Break(app.params_cmd(c)),
        Cmd::EditEvents(tgt, name, v, range) => {
            ControlFlow::Break(app.edit_events(tgt, &name, v, range))
        }
        Cmd::EditEventsWindow(tgt, name, v, range) => {
            ControlFlow::Break(app.edit_events_window(tgt, &name, v, range))
        }
        Cmd::Events(c) => ControlFlow::Break(app.events_cmd(c)),
        Cmd::Pattern(c) => {
            let m = app.pattern_cmd(c);
            app.invalidate();
            ControlFlow::Break(m)
        }
        Cmd::ClockMode(m) => {
            app.state.clock.mode = m;
            app.state.clock.save();
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::Toolbar(sw) => {
            app.toolbar_switch(sw);
            ControlFlow::Break(None)
        }
        Cmd::Arrange(l) => {
            app.arrange(l);
            ControlFlow::Break(None)
        }
        Cmd::Wallpaper => {
            app.wallpaper_dialog();
            ControlFlow::Break(None)
        }
        Cmd::BackColor(c) => {
            app.set_back_color(c);
            ControlFlow::Break(None)
        }
        Cmd::ToolbarPreset(id) => {
            app.toolbar_preset(id);
            ControlFlow::Break(None)
        }
        Cmd::ToolbarSave => {
            app.toolbar_save_as();
            ControlFlow::Break(None)
        }
        Cmd::ToolbarDelete => {
            app.toolbar_delete();
            ControlFlow::Break(None)
        }
        Cmd::ClockBeat(on) => {
            app.state.clock.beat = on;
            app.state.clock.save();
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::TimeSig(den, v) => {
            app.sig_pick(den, v);
            ControlFlow::Break(None)
        }
        // Prepare for performance mode asks first (spec: ui/performance-mode.md §1).
        Cmd::PerfPrepare => {
            app.ask_prepare();
            ControlFlow::Break(None)
        }
        Cmd::PerfMarkerPick(spacing, v) => {
            app.marker_pick(spacing, v);
            ControlFlow::Break(None)
        }
        // Time signature markers ask for their signature (§7a).
        Cmd::AddSignature | Cmd::MarkerSigAt(_) => {
            let pos = if let Cmd::MarkerSigAt(t) = cmd {
                t
            } else {
                app.state.session.song_pos
            };
            app.open_song_signature(crate::timesig::SongSig::At(pos));
            ControlFlow::Break(None)
        }
        Cmd::MarkerAction(i, TimeMarker::SIGNATURE) => {
            app.open_song_signature(crate::timesig::SongSig::Marker(i));
            ControlFlow::Break(None)
        }
        Cmd::MarkerEveryMenu => {
            let (x, y) = app.mouse;
            app.state.playlist.popup = Some(Popup {
                x,
                y,
                items: every_items(),
                sub: None,
                scroll: [0; 2],
            });
            app.invalidate();
            ControlFlow::Break(None)
        }
        // The key marker list opens as a menu of its own; a root note keeps it open where it was, as in FL.
        Cmd::KeyMarkerMenu | Cmd::KeyRoot(_) => {
            if let Cmd::KeyRoot(r) = cmd {
                app.state.playlist.key_root = r % 12;
            }
            let (x, y) = match (&was, cmd) {
                (Some(p), Cmd::KeyRoot(_)) if p.sub.is_none() => (p.x, p.y),
                _ => app.mouse,
            };
            app.state.playlist.popup = Some(Popup {
                x,
                y,
                items: key_items(&app.state),
                sub: None,
                scroll: [0; 2],
            });
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::Remote(c) => {
            app.remote_cmd(c);
            ControlFlow::Break(None)
        }
        Cmd::MidiExt(d) => ControlFlow::Break(app.set_ext_sync(d)),
        Cmd::Reset(c) => {
            app.reset_control(c);
            ControlFlow::Break(None)
        }
        Cmd::TypeIn(t) => {
            let at = app.mouse;
            crate::typein_ui::open(&mut app.state, t, at);
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::Preset(c) => ControlFlow::Break(crate::presets_ui::run(app, c)),
        Cmd::Piano(
            c @ (crate::piano_tools::NCmd::ScaleMenu | crate::piano_tools::NCmd::ScaleRoot(_)),
        ) => {
            crate::piano_tools::scale_menu(app, c, was.as_ref());
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::Piano(c) => {
            let m = crate::piano_tools::run(app, c);
            app.invalidate();
            ControlFlow::Break(m)
        }
        Cmd::Arp(c) => {
            app.arp_command(c);
            ControlFlow::Break(None)
        }
        Cmd::OpenRecent(n) => {
            app.open_recent(n);
            ControlFlow::Break(None)
        }
        Cmd::Web(url) => {
            app.open_web(url);
            ControlFlow::Break(None)
        }
        Cmd::MidiImport(piano) => {
            app.import_midi_dialog(piano);
            ControlFlow::Break(None)
        }
        Cmd::AudioImport => {
            app.import_audio_dialog();
            ControlFlow::Break(None)
        }
        Cmd::MidiExport(piano) => {
            app.export_midi_dialog(piano);
            ControlFlow::Break(None)
        }
        Cmd::FlamPreset(p) => {
            app.flam_preset(p);
            ControlFlow::Break(None)
        }
        Cmd::Limit(c) => {
            crate::piano_dlg::limit_cmd(&mut app.state, c);
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::Claw(c) => {
            crate::piano_dlg::claw_cmd(&mut app.state, c);
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::LfoShape(w) => {
            crate::piano_dlg::lfo_shape(&mut app.state, w);
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::Quant(c) => {
            app.quant_command(c);
            ControlFlow::Break(None)
        }
        Cmd::ChopPattern(p) => {
            app.chop_command(p);
            ControlFlow::Break(None)
        }
        Cmd::Misc(row, m, v) => {
            crate::misc_ui::set(app, row, m, v);
            ControlFlow::Break(None)
        }
        Cmd::PluginMenu(key, id, pick) => {
            app.plugin_menu_pick(key, id, pick);
            ControlFlow::Break(None)
        }
        Cmd::Audio(a) => {
            app.set_audio(a);
            ControlFlow::Break(None)
        }
        Cmd::Cpu(c) => ControlFlow::Break(app.cpu_cmd(c)),
        Cmd::Pref(c, i) => ControlFlow::Break(app.pref_choose(c, i)),
        Cmd::ShortcutPick(row, val) => ControlFlow::Break(app.shortcut_pick(row, val)),
        Cmd::Genre(g) => ControlFlow::Break(app.set_genre(g)),
        Cmd::Theme(c) => ControlFlow::Break(app.theme_cmd(c)),
        Cmd::Template(t) => ControlFlow::Break(app.set_template(&t)),
        Cmd::NewTemplate(t) => {
            app.pick_new_template(&t);
            ControlFlow::Break(None)
        }
        Cmd::Messages(p) => {
            app.invalidate();
            ControlFlow::Break(Some(crate::messages::pick(p)))
        }
        Cmd::DataFolder(c) => ControlFlow::Break(app.data_folder_cmd(c)),
        Cmd::Record(o) => {
            o.toggle(&app.state.session.settings);
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::OneClick(input, editor) => {
            app.one_click_start(input, editor);
            ControlFlow::Break(None)
        }
        Cmd::OneClickEditor => {
            app.one_click_editor_prompt();
            ControlFlow::Break(None)
        }
        Cmd::Rec(c) => ControlFlow::Break(app.rec_cmd(c)),
        Cmd::RecPrecountBars(bars) => {
            crate::record::set_precount_bars(&app.state.session.settings, bars);
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::MetronomeSound(sound) => {
            crate::metronome::set_sound(sound);
            app.invalidate();
            ControlFlow::Break(Some(format!("Metronome sound: {}", sound.label())))
        }
        Cmd::MetronomeVolume(db) => {
            crate::metronome::set_volume(db);
            app.invalidate();
            ControlFlow::Break(Some(format!(
                "Metronome volume: {}",
                engine::metronome::volume_label(db)
            )))
        }
        Cmd::Bar(beats, steps) => ControlFlow::Break(app.set_bar(beats, steps)),
        Cmd::TimeMode(signature) => ControlFlow::Break(app.set_time_mode(signature)),
        Cmd::Timebase(ppq) => ControlFlow::Break(app.set_timebase(ppq)),
        Cmd::PanningLaw(law) => ControlFlow::Break(app.set_panning_law(law)),
        Cmd::ContinuousScrolling => {
            let on = crate::autoscroll::toggle_continuous();
            app.invalidate();
            ControlFlow::Break(Some(
                if on {
                    "Continuous scrolling on"
                } else {
                    "Continuous scrolling off"
                }
                .into(),
            ))
        }
        Cmd::Detach(w, on) => {
            app.set_detached(w, on);
            ControlFlow::Break(None)
        }
        #[cfg(plugin_windows)]
        Cmd::PluginDetach(row, on) => {
            app.state
                .editor_host
                .set_detached(&mut app.state.session.plugins, row, on);
            app.state.raise(crate::app::Win::Hosted(row));
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::SetIcon(key, icon) => {
            set_icon(&mut app.state, key, icon);
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::ChannelState(c) => {
            let m = crate::channel_states::run(app, c);
            app.invalidate();
            ControlFlow::Break(m)
        }
        Cmd::PluginCpu(key, smart) => {
            flip_plugin_cpu(&mut app.state, key, smart);
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::Consolidate | Cmd::ConsolidateFromStart => {
            let m = consolidate_at(app, matches!(cmd, Cmd::ConsolidateFromStart), false);
            app.invalidate();
            ControlFlow::Break(Some(m))
        }
        Cmd::ExportTracks => {
            let m = export_tracks(app);
            app.invalidate();
            ControlFlow::Break(Some(m))
        }
        Cmd::QuantizeStarts => {
            let m = quantize_starts(&mut app.state);
            app.invalidate();
            ControlFlow::Break(Some(m))
        }
        Cmd::PointValue(ch, i) => {
            let at = app.mouse;
            start_edit(&mut app.state, EditTarget::PointValue(ch, i), at);
            app.invalidate();
            ControlFlow::Break(None)
        }
        Cmd::ClipPreview(i) => {
            if let Some(c) = clips(&app.state.session).get(i).copied() {
                app.preview_clip(&c);
            }
            ControlFlow::Break(None)
        }
        Cmd::Pick(c, ch) => {
            let m = pick(app, c, ch);
            app.invalidate();
            ControlFlow::Break(m)
        }
        other => ControlFlow::Continue(other),
    }
}
