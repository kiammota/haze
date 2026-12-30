// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Run a rack menu command. Returns a status message.
pub fn run(app: &mut App, c: RCmd) -> Option<String> {
    run_now(app, c)
}

pub(super) fn run_now(app: &mut App, c: RCmd) -> Option<String> {
    if let RCmd::Restretch = c {
        return restretch_all(app);
    }
    if let RCmd::Wrap(r) = c {
        let msg = app.wrap_channel(r);
        app.invalidate();
        return msg;
    }
    if let RCmd::AssignInstrument(r) = c {
        let rows = menu_rows(&app.state, r);
        let m = crate::track_links_ui::assign_instrument(&mut app.state, &rows);
        app.invalidate();
        return m;
    }
    if let RCmd::BurnMidi(r, new) = c {
        return app.burn_midi(r, new);
    }
    if let RCmd::Output(r, k, port) = c {
        return set_output(app, r, k, port);
    }
    if let RCmd::AutoMapOutputs(r) = c {
        return auto_map_outputs(app, r);
    }
    let mouse = app.mouse;
    let sel: Vec<usize> = app.state.rack.sel.iter().copied().collect();
    match c {
        RCmd::Clone(r) => clone_rows(app, &[r]),
        RCmd::CloneSel => clone_rows(app, &sel),
        RCmd::MoveSel(d) => return move_selected(app, d),
        RCmd::Sort(by) => return sort(app, by),
        RCmd::LoadSample(r) => {
            // Starts in the folder of the channel's sample, when it has one.
            let dir = app
                .state
                .session
                .project
                .channels
                .get(r)
                .and_then(|c| c.sample_path.as_deref())
                .map(|p| crate::plugins::resolve_sample(&app.state.session.settings, p))
                .map(std::path::PathBuf::from);
            let dlg = crate::filedlg::FileDlg::new(
                crate::filedlg::Mode::Open,
                "Load sample",
                "audio",
                crate::dialog::Then::RackSample(r),
            )
            .filter(
                "Audio",
                &["wav", "mp3", "flac", "ogg", "aif", "aiff", "m4a"],
            )
            .start(dir.as_deref().and_then(std::path::Path::parent));
            app.file_dialog(dlg);
        }
        RCmd::PianoRoll(r) => {
            app.focus_channel(r);
            app.state.raise(Win::PianoRoll);
        }
        RCmd::EventsInPiano(r, lane) => {
            app.focus_channel(r);
            let p = &mut app.state.piano;
            p.lane = lane;
            // A collapsed event panel comes back, as a double click on the splitter brings it.
            if p.split.panel_collapsed() {
                p.split = p.split.toggled();
                crate::piano_split::save(p.split);
            }
            app.state.raise(Win::PianoRoll);
        }
        RCmd::DeclickSel(mode) => return set_declick(app, &sel, mode),
        RCmd::ReceiveFrom(r, src) => lock_notes(app, &[src], Some(r)),
        RCmd::Unlock(r) => {
            let held: Vec<NoteSrc> = NoteSrc::ALL
                .into_iter()
                .filter(|&src| app.state.rack.note_lock[src as usize] == Some(r))
                .collect();
            lock_notes(app, &held, None);
        }
        RCmd::StretchClips(all, method) => ask_stretch(app, all, method, &sel),
        RCmd::WavePreview(r) => flip_id(&mut app.state, r, |k| &mut k.wave_preview),
        RCmd::Through(r) => {
            // Notes held from a device end first, so none hangs on the MIDI channel it started on.
            app.midi_release_all();
            flip_id(&mut app.state, r, |k| &mut k.through_off);
        }
        // spec: ui/plugin-window.md "Docking and the window menu"
        #[cfg(plugin_windows)]
        RCmd::DetachAll(on) => app
            .state
            .editor_host
            .set_all_detached(&mut app.state.session.plugins, on),
        // spec: ui/channel-switches.md §6
        #[cfg(any(windows, target_os = "macos"))]
        RCmd::EditorKeys(on) => crate::plugin_window::set_editor_keys(on),
        _ => {}
    }
    let s = &mut app.state;
    let msg = match c {
        RCmd::Graph(r) => {
            s.selected_channel = r;
            s.rack.select_only(r);
            s.rack.graph_open = true;
            None
        }
        RCmd::Rename(r) => {
            let at = box_at_row(s, r, mouse);
            open_box(s, RBox::Channel(r), at);
            None
        }
        RCmd::ChangeColor(r) => {
            let at = box_at_row(s, r, mouse);
            open_box(s, RBox::Channel(r), at);
            if let Some(b) = s.pat_ui.name_box.as_mut() {
                b.palette = true;
            }
            None
        }
        RCmd::RandomColor(r) => random_colors(s, &[r], 0),
        RCmd::Delete(r) => {
            ask_delete(s, vec![r]);
            None
        }
        RCmd::DeleteSel => {
            ask_delete(s, sel.clone());
            None
        }
        RCmd::Cut(r) => {
            cut_rows(s, &[r]);
            None
        }
        RCmd::Copy(r) => {
            copy_rows(s, &[r]);
            None
        }
        RCmd::Paste(r) => {
            paste_at(s, r);
            None
        }
        RCmd::CutSel => {
            cut_rows(s, &sel);
            None
        }
        RCmd::CopySel => {
            copy_rows(s, &sel);
            None
        }
        RCmd::PasteSel => {
            paste_at(s, sel.first().copied().unwrap_or(s.selected_channel));
            None
        }
        RCmd::Fill(r, n) => {
            let notes = filled(&s.session, r, n);
            set_rows_notes(s, vec![(r, notes)])
        }
        RCmd::AdvancedFill(r) => {
            open_fill(s, r);
            None
        }
        RCmd::Rotate(r, d) => {
            let notes = rotated(&s.session, r, d);
            set_rows_notes(s, vec![(r, notes)])
        }
        RCmd::Solo(r) => {
            solo(s, r);
            None
        }
        RCmd::Lock(r) => lock(s, r),
        RCmd::Reset(k) => {
            s.reset_knob(k);
            None
        }
        RCmd::CopyValue(k) => {
            s.value_clip = Some(f64::from(s.knob(k)));
            None
        }
        RCmd::PasteValue(k) => {
            if let Some(v) = s.value_clip {
                crate::history::knob(&mut s.session, k, false);
                s.set_knob(k, v as f32);
            }
            None
        }
        RCmd::SetValue(k, v) => {
            crate::history::knob(&mut s.session, k, false);
            s.set_knob(k, v);
            None
        }
        RCmd::CopyBox(t) => {
            s.value_clip = crate::typein_ui::position(s, t);
            None
        }
        RCmd::PasteBox(t) => {
            if let Some(p) = s.value_clip {
                let v = crate::typein_ui::at_position(s, t, p);
                crate::typein_ui::set_value(s, t, v);
            }
            None
        }
        RCmd::SetBox(t, v) => {
            crate::typein_ui::set_value(s, t, v);
            None
        }
        // The default target: the insert the channel was made with (its own number).
        RCmd::MixerReset(r) => {
            let max = crate::mixer::max_insert_of(&s.session.project.mixer);
            let t = s
                .session
                .project
                .channels
                .get(r)
                .map(|c| (c.index + 1).min(max));
            t.and_then(|t| set_mixer_track(s, r, t, None))
        }
        // spec: ui/mixer-track-commands.md §1
        RCmd::AssignFree(r) => crate::mixer::route_free(s, &[r]),
        RCmd::AssignFreeSel => crate::mixer::route_free(s, &sel),
        RCmd::SelectMixerTracks => {
            if let Some(t) = sel
                .first()
                .and_then(|&r| s.session.project.channels.get(r))
                .map(|c| c.mixer_track)
            {
                s.selected_mixer = t;
                s.raise(Win::Mixer);
            }
            None
        }
        RCmd::SetFilter(f) => {
            show_filter(s, f);
            s.rack_scroll = 0.0;
            autosize(s);
            None
        }
        RCmd::AddGroup => {
            open_box(s, RBox::NewGroup, crate::patterns::box_at_mouse(mouse));
            None
        }
        RCmd::DeleteGroup => {
            if let Filter::Group(g) = filter(&s.session.project) {
                delete_group(s, g);
            }
            None
        }
        RCmd::RenameGroup => {
            if let Filter::Group(g) = filter(&s.session.project) {
                open_box(
                    s,
                    RBox::RenameGroup(g),
                    crate::patterns::box_at_mouse(mouse),
                );
            }
            None
        }
        RCmd::GroupSel => {
            open_box(s, RBox::GroupSel, crate::patterns::box_at_mouse(mouse));
            None
        }
        RCmd::SetLen(v) => {
            set_length(s, v);
            None
        }
        RCmd::LoopType(t) => {
            let c = loop_type_change(&mut s.session, t);
            set_loops(s, crate::history::LOOP_MODE, None, c);
            None
        }
        RCmd::Burn(all) => burn(s, all),
        RCmd::SelectUnused => {
            s.rack.sel = unused(&s.session);
            Some(format!("{} unused channel(s) selected", s.rack.sel.len()))
        }
        RCmd::Purge => ask_purge(s),
        RCmd::ColorGradient => gradient(s),
        RCmd::ColorRandom => random_colors(s, &sel, 1),
        RCmd::MuteSel(mute) => {
            set_on(s, sel.iter().map(|&r| (r, !mute)));
            None
        }
        RCmd::TransposeSel => {
            open_box(s, RBox::Transpose, crate::patterns::box_at_mouse(mouse));
            None
        }
        RCmd::SwingSel(Some(p)) => swing_selected(s, f32::from(p) / 100.0)
            .or_else(|| Some(format!("Swing mix {p}% for {} channel(s)", sel.len()))),
        RCmd::TruncSel(on) => set_rows(
            s,
            SETTINGS,
            &sel,
            |s, r| set_channel!(s, r, truncate_swing: on),
        )
        .or_else(|| {
            Some(format!(
                "Truncate swing notes {} for {} channel(s)",
                if on { "on" } else { "off" },
                sel.len()
            ))
        }),
        RCmd::CutItself(r) => {
            let group = cut_itself_group(&s.session, r);
            group.and_then(|g| {
                set_rows(
                    s,
                    SETTINGS,
                    &[r],
                    |s, r| set_channel!(s, r, cut: g, cut_by: g),
                )
            })
        }
        RCmd::SwingSel(None) => {
            open_box(s, RBox::SwingMix, crate::patterns::box_at_mouse(mouse));
            None
        }
        RCmd::NameWidthBox => {
            open_box(s, RBox::NameWidth, crate::patterns::box_at_mouse(mouse));
            None
        }
        RCmd::ColorAll => {
            open_box(s, RBox::ColorSel, crate::patterns::box_at_mouse(mouse));
            if let Some(b) = s.pat_ui.name_box.as_mut() {
                b.palette = true;
            }
            None
        }
        RCmd::LayerSel => {
            crate::playlist::add_layer_channel(s);
            let view_h = crate::views::rack::panel(crate::views::rack::rect(s)).h;
            s.rack_scroll = (crate::views::rack::content_h(s) - view_h).max(0.0);
            None
        }
        RCmd::ZipSel => {
            let rows: BTreeSet<usize> = zipped_rows(&s.session.project)
                .into_iter()
                .chain(sel.iter().copied())
                .collect();
            zip_rows(s, &rows);
            autosize(s);
            None
        }
        RCmd::UnzipAll => {
            zip_rows(s, &BTreeSet::new());
            autosize(s);
            None
        }
        RCmd::AutoResize(a) => {
            s.rack.auto_resize = a;
            autosize(s);
            None
        }
        RCmd::ResizeNow => {
            let keep = s.rack.auto_resize;
            if keep == AutoResize::Off {
                s.rack.auto_resize = AutoResize::Min;
            }
            autosize(s);
            s.rack.auto_resize = keep;
            None
        }
        RCmd::NameWidth(p) => {
            relayout(s, |s| s.rack.name_pct = p);
            None
        }
        RCmd::SizeToFit => {
            let w = crate::views::rack::fit_name_w(s);
            relayout(s, |s| {
                s.rack.name_pct = ((w / NAME_W * 100.0).ceil() as u32).clamp(40, 400)
            });
            None
        }
        RCmd::AlignLeft(l) => {
            s.rack.align_left = l;
            None
        }
        RCmd::ShowMixer => {
            relayout(s, |s| s.rack.show_mixer = !s.rack.show_mixer);
            None
        }
        RCmd::Colorful => {
            s.rack.colorful = !s.rack.colorful;
            None
        }
        // The loop boxes take width (§15).
        RCmd::Opt(label) => {
            relayout(s, |s| {
                if !s.rack.opts.remove(label) {
                    s.rack.opts.insert(label);
                }
            });
            None
        }
        RCmd::Clone(_)
        | RCmd::CloneSel
        | RCmd::AssignInstrument(_)
        | RCmd::MoveSel(_)
        | RCmd::Sort(_)
        | RCmd::LoadSample(_)
        | RCmd::PianoRoll(_)
        | RCmd::EventsInPiano(..)
        | RCmd::DeclickSel(_)
        | RCmd::DetachAll(_)
        | RCmd::EditorKeys(_)
        | RCmd::StretchClips(..)
        | RCmd::ReceiveFrom(..)
        | RCmd::Unlock(_)
        | RCmd::WavePreview(_)
        | RCmd::Through(_)
        | RCmd::Restretch
        | RCmd::Wrap(_)
        | RCmd::BurnMidi(..)
        | RCmd::Output(..)
        | RCmd::AutoMapOutputs(_) => None,
    };
    // Channels let go without asking (`ask_delete`) are deleted now.
    let msg = match app.state.rack.delete_now.take() {
        Some(rows) => {
            delete_step(app, &rows);
            app.state.message.take().or(msg)
        }
        None => msg,
    };
    app.invalidate();
    msg
}
