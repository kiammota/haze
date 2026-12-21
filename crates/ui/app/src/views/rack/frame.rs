// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub fn paint(ui: &mut Ui, s: &State, f: &FrameInfo) {
    let t = ui.t;
    let win = rect(s);
    let (x, y, w, h) = (win.x, win.y, win.w, win.h);
    let c = cols(s);
    let lemon = super::super::lemon(ui);
    let hv = crate::high_visibility::on();
    // Frame (§1). Lemon (spec: ui/lemon-design.md §5): one rounded outlined panel.
    if lemon {
        lk::outlined(ui.c, win, lk::r_panel(t), t.window_border, t.window_body);
    } else {
        ui.c.fill_rect(win, t.window_border);
        let body = win.inset(1.0);
        ui.c.fill_rect(body, t.window_body);
        ui.c.fill_rect(Rect::new(body.x, body.y, body.w, 1.0), t.window_title_hi);
    }
    ui.hit(win, Action::RackArea, "Instrument rack");
    let bar = Rect::span(x + 1.0, x + w - 1.0, y + 1.0, y + 29.0);
    ui.hit(bar, Action::WinDrag(Win::ChannelRack), "Instrument rack - drag to move");
    title_bar(ui, s, win, c, f);

    // Rows panel (§1, §3).
    let inner = panel(win);
    if lemon {
        lk::outlined(ui.c, inner.outset(1.0), lk::r_btn(t), t.rack_inset_border, t.rack_inset);
    } else {
        ui.c.fill_rect(inner.outset(1.0), t.rack_inset_border);
        ui.c.fill_rect(inner, t.rack_inset);
    }
    let view_h = inner.h;
    let total_h = content_h(s);
    let vbar = total_h > view_h + 0.5;
    let rows_clip = if vbar { Rect::span(inner.x, inner.right() - 11.0, inner.y, inner.bottom()) } else { inner };
    let scroll = scroll(s);
    let steps_shown = visible_steps(s);
    let len = rk::pattern_steps(&s.session);
    let sx = sx(s);
    let total_steps = len.max(steps_shown) + 256;
    let first_step = (sx / STEP_W).floor() as u32;
    let per_step = rk::per_step(&s.session);
    let (group, bars) = (rk::beat_steps(&s.session), rk::pattern_bars(&s.session, len * per_step));
    let pat = s.session.project.pattern(s.pattern());
    let notes: &[model::Note] = pat.map_or(&[], |p| &p.notes);
    // Playback position (pattern mode): the current step (§16).
    let cur_step = (f.playing && !f.song).then(|| (f.tick / f64::from(per_step)).floor() as u32);
    let step_x0 = x + c.step_x;
    let steps_right = (step_x0 + steps_shown as f32 * STEP_W - 2.0).min(rows_clip.right());

    ui.c.push_clip(rows_clip);
    for p in layout(s) {
        let i = p.row;
        let ry = row_y(s, &p);
        if ry + p.pitch() < rows_clip.y - 4.0 || ry - 4.0 > rows_clip.bottom() {
            continue;
        }
        let ch = &s.session.project.channels[i];
        let focused = i == s.selected_channel;
        let selected = s.rack.sel.contains(&i);
        let nb = Rect::new(x + c.name_x, ry, c.name_w, 26.0);
        if p.zipped {
            // A zipped row: a 7 px bar in the name column (§17).
            let zr = Rect::new(nb.x, ry + 1.0, nb.w, 7.0);
            ui.hit(
                Rect::new(zr.x, zr.y - 2.0, zr.w, rk::ZIP_H),
                Action::ChannelSelect(i),
                "Collapsed channel - Alt+U expands all",
            );
            let col = ch.color.map(rgb).unwrap_or(t.name_button);
            ui.c.fill_rrect(zr, 2.0, if focused { col.shade(0.2) } else { col });
            if selected {
                ui.c.fill_rect(Rect::new(x + c.slot_x - 1.0, zr.y, 8.0, zr.h), t.accent);
            }
            continue;
        }
        // Mute LED, or the padlock of a locked channel (§10).
        let lr = Rect::new(x + 11.5, ry + 6.5, 12.0, 12.0);
        ui.hit(lr, Action::ChannelEnable(i), "Mute / solo  (shift/ctrl+)0..9");
        if ch.rack.locked {
            padlock(ui, x + 17.5, ry + 12.5, ch.enabled);
        } else {
            rack_led(ui, x + 17.5, ry + 12.5, ch.enabled);
        }
        // Pan and volume knobs (§11).
        ui.hit(
            Rect::new(x + 27.0, ry + 5.0, 15.0, 16.0),
            Action::Knob(KnobId::ChanPan(i)),
            s.knob_text(KnobId::ChanPan(i)),
        );
        row_knob(ui, x + 34.5, ry + 13.0, s.knob_at(KnobId::ChanPan(i), x + 34.5, ry + 13.0, 8.5));
        ui.hit(
            Rect::new(x + 44.0, ry + 5.0, 15.0, 16.0),
            Action::Knob(KnobId::ChanVol(i)),
            s.knob_text(KnobId::ChanVol(i)),
        );
        row_knob(ui, x + 51.5, ry + 13.0, s.knob_at(KnobId::ChanVol(i), x + 51.5, ry + 13.0, 8.5));
        // Mixer track box (§12).
        if s.rack.show_mixer {
            let mb = Rect::span(x + 66.0, x + 99.0, ry + 1.0, ry + 25.0);
            let mhov = ui.hit(
                mb,
                Action::RackMixer(i),
                format!("Target mixer track: {}  (double-click)", insert_name(ch.mixer_track)),
            );
            let face = match (s.rack.colorful, ch.color) {
                (true, Some(col)) => rgb(col).mix(t.rack_row_box, 0.5),
                _ => t.rack_row_box,
            };
            if lemon {
                lk::small_box(ui.c, t, mb, face, mhov);
            } else {
                ui.c.fill_rrect(mb, 3.0, t.rack_control_border);
                ui.c.fill_rect_gradient(mb.inset(1.0), face.shade(-0.04), face, 2.5);
            }
            // Brighter under High visibility (the Lemon look's brightest text colour, also on hover).
            let num_c =
                if mhov && !(hv && lemon) { t.glyph } else { crate::high_visibility::rack_number(t, lemon, hv) };
            let label = if ch.mixer_track == 0 { "M".to_string() } else { ch.mixer_track.to_string() };
            let nf = super::super::light(19.0);
            let lh = ui.c.line_height(nf);
            ui.c.text_right(nf, x + 91.0, (mb.cy() - lh / 2.0).round(), num_c, &label);
            spin_mark(ui, x + 94.0, ry + 13.0, t.text_dim.shade(-0.1));
        }
        // Name button (§13): the channel colour fills the face.
        let nhov = ui.hit(
            nb,
            Action::ChannelSelect(i),
            "Click: plugin window, Shift+click: rename, right-click: channel menu",
        );
        let base = ch.color.map_or(t.name_button, |col| {
            if lemon { lk::name_button_face(t, rgb(col)) } else { rgb(col).mix(t.name_button, NAME_MIX) }
        });
        let face = if focused { base.shade(0.18).mix(t.name_button_sel, 0.5) } else { base };
        let face = if nhov { face.shade(0.06) } else { face };
        // The name text is brighter under High visibility (`crate::high_visibility::rack_name`).
        let name_c = crate::high_visibility::rack_name(t, lemon, hv);
        let col = if lemon {
            let col = lk::name_button(ui.c, t, nb, ch.color.map(rgb), focused, nhov);
            if focused { col } else { theme::fl::readable(name_c, face, 0.45) }
        } else {
            ui.c.fill_rrect(nb, 3.0, t.rack_control_border.shade(0.08));
            ui.c.fill_rect(Rect::new(nb.x + 1.0, nb.y + 1.0, nb.w - 2.0, 1.0), face.shade(0.12));
            ui.c.fill_rect_gradient(
                Rect::new(nb.x + 1.0, nb.y + 2.0, nb.w - 2.0, nb.h - 4.0),
                face.shade(0.03),
                face.shade(-0.04),
                1.5,
            );
            let col = if ch.color.is_some() { name_c.shade(0.2) } else { name_c };
            if focused { col.shade(0.25) } else { col }
        };
        let label = ch.name.clone().unwrap_or_else(|| format!("Channel {}", ch.index + 1));
        let label =
            if ch.kind.is_sampler() { crate::project_plugins::display_name(&label).into_owned() } else { label };
        let nf = Font::new(14);
        // A channel locked to a note source shows a padlock at the button's right end (§18 Receive notes from ▸).
        let locked = s.rack.note_lock.contains(&Some(i));
        // Change icon... (§18, Haze's design): the icon at the button's left end, the name moved right of it.
        let icon = crate::playlist::window_icon(&s.session.project, i);
        let icon_lead = if icon.is_some() { 16.0 } else { 0.0 };
        // A channel with an instrument track (playlist §6c): the "I" disc before the name, as on the track header.
        let inst = crate::track_links::instrument_track_of(&s.session, ch.index).is_some();
        let lead = icon_lead + if inst { 14.0 } else { 0.0 };
        let tb = Rect::new(nb.x + lead, nb.y, nb.w - lead - if locked { 12.0 } else { 0.0 }, nb.h);
        let label = shorten(ui, nf, &label, tb.w - 8.0);
        ui.c.push_clip(nb.inset(1.0));
        // Show waveform preview (§18, Haze's design): the sample's waveform across the face, under the name.
        if let Some(w) = rk::wave_preview(s, i).and_then(|p| s.session.samples.display_wave(&s.session.settings, p)) {
            name_wave(ui, nb.inset(2.0), &w, col.mix(base, 0.6), ch.sound.fx.flags & model::SampleFx::REVERSE != 0);
        }
        if let Some(ic) = icon {
            icons::draw(ui.c, ic, Rect::new(nb.x + if lemon { 6.0 } else { 4.0 }, nb.cy() - 6.0, 12.0, 12.0), col);
        }
        if inst {
            let br = Rect::new(nb.x + icon_lead + if lemon { 6.0 } else { 4.0 }, nb.cy() - 5.5, 11.0, 11.0);
            ui.c.fill_circle(br.cx(), br.cy(), 5.5, col);
            ui.c.text_center(Font::new(10), br, base.shade(-0.25), "I");
        }
        if s.rack.align_left {
            let lh = ui.c.line_height(nf);
            ui.c.text(nf, nb.x + lead + if lemon { 9.0 } else { 5.0 }, (nb.cy() - lh / 2.0).round(), col, &label);
        } else {
            ui.c.text_center(nf, tb, col, &label);
        }
        if locked {
            icons::draw(ui.c, Icon::Lock, Rect::new(nb.right() - 17.0, nb.cy() - 6.0, 12.0, 12.0), col);
        }
        ui.c.pop_clip();
        // Activity / select slot (§8, §16).
        let slot = Rect::span(x + c.slot_x, x + c.slot_x + 6.0, ry + 2.0, ry + 24.0);
        let sel_hit = Rect::span(x + c.slot_x - 4.0, x + c.slot_x + 10.0, ry, ry + 26.0);
        ui.hit(sel_hit, Action::RackSelect(i), "Select (Up/Down)");
        ui.live(Live::Sounding, slot);
        let sounding = f.playing && !f.paused && f.sounding.iter().any(|&(n, _)| n == ch.index) && ch.enabled;
        if lemon {
            let fill = if sounding { t.accent } else { ui.t.s(0x2b2d2f) };
            lk::outlined(ui.c, slot, 3.0, ui.t.s(0x1f2224), fill);
            if selected {
                let fr = Rect::span(x + c.slot_x - 1.5, x + c.slot_x + 7.5, ry - 0.5, ry + 26.5);
                ui.c.stroke_rrect(fr, 4.0, 1.5, t.accent);
            }
        } else {
            ui.c.fill_rect(slot, ui.t.s(0x1f2224));
            let slot_fill = if sounding { ui.t.tx(0xd8dcde) } else { ui.t.s(0x2b2d2f) };
            ui.c.fill_rect(slot.inset(1.0), slot_fill);
        }
        if selected && !lemon {
            let fr = Rect::span(x + c.slot_x - 1.0, x + c.slot_x + 7.0, ry, ry + 26.0);
            ui.c.fill_rect(Rect::new(fr.x, fr.y, fr.w, 2.0), t.accent);
            ui.c.fill_rect(Rect::new(fr.x, fr.bottom() - 2.0, fr.w, 2.0), t.accent);
            ui.c.fill_rect(Rect::new(fr.x, fr.y, 1.0, fr.h), t.accent);
            ui.c.fill_rect(Rect::new(fr.right() - 1.0, fr.y, 1.0, fr.h), t.accent);
        }
        // Steps (§3, §9), clipped to the step area.
        let step_area = Rect::span(step_x0 - 1.0, steps_right, rows_clip.y, rows_clip.bottom());
        if s.rack_roll_view || !plain_steps(notes, ch.index) {
            let block = Rect::span(step_x0 - 2.0, steps_right + 2.0, ry - 2.0, ry + 28.0);
            // Show complete piano roll preview unticked: the preview follows the steps, showing the visible bars' notes.
            let grid =
                (!s.rack.opts.contains(rk::COMPLETE_PREVIEW)).then(|| (step_x0 - sx, STEP_W / per_step.max(1) as f32));
            mini_roll(ui, block, notes, ch.index, per_step, &bars, focused, grid);
            ui.hit(
                block.intersect(&rows_clip),
                Action::RackRoll(i),
                "Piano roll preview - click to open the Piano roll",
            );
            // Show a mute button on the piano roll preview (§17, on by default): the LED's switch at the preview's left
            // end (Haze's design: a speaker, struck through while the channel is muted).
            if s.rack.opts.contains(rk::PREVIEW_MUTE) {
                let mb = Rect::new(block.x + 4.0, block.cy() - 7.0, 14.0, 14.0);
                let hov = ui.hit(mb.intersect(&rows_clip), Action::ChannelEnable(i), "Mute / solo  (shift/ctrl+)0..9");
                let col = if hov {
                    ui.t.tx(0xffffff)
                } else if ch.enabled {
                    t.glyph
                } else {
                    t.glyph.shade(-0.3)
                };
                ui.c.icon(if ch.enabled { &ui::tabler::VOLUME } else { &ui::tabler::VOLUME_OFF }, mb, col);
            }
        } else {
            let row_len = rk::row_len(&s.session, i);
            ui.c.push_clip(step_area);
            for k in first_step..(first_step + steps_shown + 1) {
                let sr = Rect::new(step_x0 + STEP_W * k as f32 - sx, ry + 4.0, 13.0, 19.0);
                let on = rk::step_on(notes, ch.index, k, per_step);
                let hov = ui.hit(
                    sr.intersect(&step_area),
                    Action::Step(i, k),
                    "Step - click or drag to paint (left / right)",
                );
                step_button(
                    ui,
                    sr,
                    (k / group) % 2 == 1,
                    on,
                    k >= row_len,
                    hov,
                    on && cur_step.is_some_and(|c| c % len.max(1) == k),
                );
            }
            ui.c.pop_clip();
        }
        // Loop length box (§15), also with loop mode off while Always show advanced controls is ticked.
        if rk::loop_boxes(s) {
            let lb = Rect::new(steps_right + 10.0, ry + 2.0, 24.0, 22.0);
            let has = notes.iter().any(|n| n.channel == ch.index);
            let lhov = ui.hit(lb, Action::RackLoopBox(i), "Set loop point");
            if lemon {
                lk::small_box(ui.c, t, lb, t.rack_row_box, lhov);
            } else {
                ui.c.fill_rrect(lb, 3.0, t.rack_control_border);
                ui.c.fill_rect_gradient(lb.inset(1.0), t.rack_row_box.shade(-0.04), t.rack_row_box, 2.5);
            }
            let tc = if !has {
                t.text_dim.shade(-0.3)
            } else if lhov {
                t.glyph
            } else {
                t.text_dim.shade(0.08)
            };
            // Advanced looping's words ("Beat") take a smaller font to fit.
            let txt = rk::loop_box_text(&s.session, i);
            let font = if rk::advanced(&s.session) { Font::new(10) } else { Font::new(13) };
            ui.c.text_center(font, lb, tc, &txt);
        }
    }
    ui.c.pop_clip();
    if vbar {
        let track = Rect::span(inner.right() - 10.0, inner.right(), inner.y, inner.bottom());
        super::super::scrollbar(ui, track, true, scroll, view_h, total_h, Scroll::RackY);
    }

    // Footer (§4, §16).
    add_button(ui, x + c.name_x, c.name_w, y + h);
    if let Some(k) = cur_step {
        let k = k % len.max(1);
        let px = step_x0 + STEP_W * k as f32 - sx;
        if px >= step_x0 - 1.0 && px + 13.0 <= steps_right + 2.0 {
            if lemon {
                ui.c.fill_rrect(Rect::new(px, y + h - 30.0, 13.0, 7.0), 2.5, t.accent);
            } else {
                ui.c.fill_rect(Rect::new(px, y + h - 30.0, 13.0, 7.0), ui.t.s(0x5a6064));
            }
        }
    }
    let track = Rect::span(x + c.slot_x + 8.0, x + w - 2.0, y + h - 13.0, y + h - 6.0);
    let view = steps_shown as f32 * STEP_W;
    super::super::scrollbar(ui, track, false, sx, view, total_steps as f32 * STEP_W, Scroll::RackX);
    // Redraw the bar in the rack's own look: flat track, thin dark thumb, end chevrons (Classic only).
    if !lemon {
        ui.c.fill_rect(track, t.scrollbar);
        ui.c.fill_rect(Rect::new(track.x, track.y, 1.0, track.h), ui.t.s(0x181c1e));
        ui.c.fill_rect(Rect::new(track.right() - 1.0, track.y, 1.0, track.h), ui.t.s(0x181c1e));
        let total_px = total_steps as f32 * STEP_W;
        let tlen = (view / total_px * track.w).clamp(16.0f32.min(track.w), track.w.max(0.0));
        let max = (total_px - view).max(0.0);
        let off = if max > 0.0 { sx / max * (track.w - tlen) } else { 0.0 };
        // Light thumb and chevrons under High visibility (`ui::kit::scroll_thumb`, `scroll_arrow`).
        let thumb_c = if hv { ui::kit::scroll_thumb(t, ui::kit::State::NORMAL, true) } else { ui.t.s(0x14181a) };
        ui.c.fill_rect(Rect::new(track.x + off + 6.0, track.y + 2.0, (tlen - 12.0).max(8.0), 3.0), thumb_c);
        let chev = ui::kit::scroll_arrow(t, ui::kit::State::NORMAL, hv).unwrap_or(ui.t.s(0x3c4042));
        let cy = track.cy();
        ui.c.polyline(&[(track.x, cy - 3.0), (track.x - 3.0, cy), (track.x, cy + 3.0)], 1.3, chev);
        ui.c.polyline(&[(x + w - 23.0, cy - 3.0), (x + w - 20.0, cy), (x + w - 23.0, cy + 3.0)], 1.3, chev);
    }

    // Resize zones: right edge, bottom edge, corner (§5).
    let (r, b) = (win.right(), win.bottom());
    ui.hit(Rect::span(r - 3.0, r + 4.0, y + 29.0, b - 8.0), Action::RackResize(EDGE_RIGHT), "Drag to resize");
    ui.hit(Rect::span(x, r - 8.0, b - 3.0, b + 4.0), Action::RackResize(EDGE_BOTTOM), "Drag to resize");
    ui.hit(
        Rect::span(r - 10.0, r + 4.0, b - 10.0, b + 4.0),
        Action::RackResize(EDGE_RIGHT | EDGE_BOTTOM),
        "Drag to resize",
    );

    graph_editor(ui, s, sx, first_step, steps_shown);
}
