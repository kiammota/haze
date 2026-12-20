use super::*;

pub fn velocity_at(panel: Rect, y: f32) -> u8 {
    ((panel.bottom() - y) / panel.h * 128.0).round().clamp(0.0, 128.0) as u8
}

/// The channel index (`Note::channel`) the piano roll edits.
pub fn channel(s: &State) -> Option<u16> {
    s.session.project.channels.get(s.selected_channel).map(|c| c.index)
}

/// Undo the newest step of the project's history; returns false when there is nothing to undo.
#[cfg(test)]
pub fn undo(s: &mut State) -> bool {
    crate::history_ui::undo(s).is_some()
}

/// The timebase changed from `from` to `to` ticks per quarter (`Project::set_ppq` rescaled the project): the scroll,
/// the last note length, the play-start marker, the time selection, the clipboard and the undo steps follow, so the
/// view stays on the same beats and an undo brings back nothing of the old timebase.
pub fn rescale(s: &mut State, from: u16, to: u16) {
    use model::{rescale_length, rescale_tick};
    let k = f32::from(to.max(1)) / f32::from(from.max(1));
    s.session.pat_pos = rescale_tick(s.session.pat_pos, from, to);
    let p = &mut s.piano;
    p.scroll_x *= k;
    p.last_len = rescale_length(p.last_len, from, to);
    p.range = p.range.map(|(a, b)| (rescale_tick(a, from, to), rescale_tick(b, from, to)));
    p.clipboard.iter_mut().for_each(|n| n.rescale(from, to));
    if let Some((_, x, _)) = &mut p.zoom_back {
        *x *= k;
    }
}

/// Add a note with the defaults of a step (patterns.md) at `tick`/`key`; returns its index.
pub fn add_note(s: &mut State, channel: u16, tick: u32, key: i32) -> usize {
    let ppq = u32::from(s.session.project.ppq.max(4));
    let length = if s.piano.last_len > 0 { s.piano.last_len } else { ppq / 2 };
    let mut note = Note { length, key: key.clamp(0, TOP_KEY) as u16, ..Note::step(channel, tick) };
    if let Some(t) = s.piano.last_controls {
        copy_controls(&t, &mut note);
    }
    let p = pattern_mut(&mut s.session);
    p.notes.push(note);
    p.notes.len() - 1
}

/// "Monophonic painting in piano roll" (spec: ui/settings-choices.md "Miscellaneous: seven more checks"): with the
/// check on, painting note `i` (a draw-tool click, each note a paint drag lays) deletes the notes of other keys of its
/// channel whose time overlaps it (start before its end, end after its start; a step counts one step long). Notes on
/// its own key are left to the paint rules. Run after the paint's snapshot, so the deletion undoes with the paint.
/// Returns note `i`'s index after the deletion.
pub fn paint_mono(s: &mut State, i: usize) -> usize {
    if !crate::prefs::check(&crate::prefs::MONO_PAINTING) {
        return i;
    }
    let Some(&n) = notes(&s.session).get(i) else { return i };
    let (start, end) = (n.position, n.position + shown_len(&s.session, &n));
    let gone: Vec<usize> = notes(&s.session)
        .iter()
        .enumerate()
        .filter(|&(j, m)| {
            j != i
                && m.channel == n.channel
                && m.key != n.key
                && m.position < end
                && m.position + shown_len(&s.session, m) > start
        })
        .map(|(j, _)| j)
        .collect();
    if gone.is_empty() {
        return i;
    }
    let p = pattern_mut(&mut s.session);
    for &j in gone.iter().rev() {
        p.notes.remove(j);
    }
    s.piano.clear_selection();
    s.session.dirty = true;
    i - gone.iter().filter(|&&j| j < i).count()
}

/// The controls a new note takes from the last one touched, its slide and portamento switches too (FL, measured for
/// issue #381); never its place, length, key or mute.
pub fn copy_controls(from: &Note, to: &mut Note) {
    to.velocity = from.velocity;
    to.pan = from.pan;
    to.release = from.release;
    to.mod_x = from.mod_x;
    to.mod_y = from.mod_y;
    to.fine_pitch = from.fine_pitch;
    to.repeat = from.repeat;
    to.group = (to.group & Note::MUTED) | (from.group & !Note::MUTED);
    to.flags = (to.flags & !Note::SLIDE) | (from.flags & Note::SLIDE);
}

/// The note type new notes get (the colour tab's Slide and Portamento toggles, keys S and O; spec:
/// ui/piano-note-properties.md §5): the last clicked note's, as its other controls are.
pub fn new_type(s: &State) -> (bool, bool) {
    s.piano.last_controls.map_or((false, false), |n| (n.slide(), n.porta()))
}

/// Toggle new notes' slide (`slide`) or portamento switch; returns the new state.
pub fn toggle_new_type(s: &mut State, slide: bool) -> bool {
    let mut n = s.piano.last_controls.unwrap_or_else(|| Note::step(0, 0));
    let on = if slide { !n.slide() } else { !n.porta() };
    if slide {
        n.set_slide(on);
    } else {
        n.set_porta(on);
    }
    s.piano.last_controls = Some(n);
    on
}

/// Delete notes by index.
pub fn delete(s: &mut State, mut idx: Vec<usize>) {
    idx.sort_unstable();
    idx.dedup();
    let p = pattern_mut(&mut s.session);
    for &i in idx.iter().rev() {
        if i < p.notes.len() {
            p.notes.remove(i);
        }
    }
    s.piano.clear_selection();
}

/// Restore storage order (sorted by position, patterns.md) after an edit, keeping the selection.
pub fn finish_edit(s: &mut State) {
    let (pattern, sel_key) = (s.pattern(), s.piano.sel_key);
    let p = pattern_mut(&mut s.session);
    let mut order: Vec<usize> = (0..p.notes.len()).collect();
    order.sort_by_key(|&i| (p.notes[i].position, p.notes[i].channel));
    if order.iter().enumerate().all(|(a, &b)| a == b) {
        return;
    }
    let sorted: Vec<Note> = order.iter().map(|&i| p.notes[i]).collect();
    p.notes = sorted;
    if sel_key.0 == pattern {
        let mut new_index = vec![0; order.len()];
        for (new, &old) in order.iter().enumerate() {
            new_index[old] = new;
        }
        s.piano.sel = s.piano.sel.iter().filter(|&&i| i < new_index.len()).map(|&i| new_index[i]).collect();
    }
}

/// This channel's note under (x, y), topmost (last drawn) first.
pub fn note_at(s: &State, g: &Geom, x: f32, y: f32) -> Option<usize> {
    let ch = channel(s);
    notes(&s.session)
        .iter()
        .enumerate()
        .rev()
        .find(|(_, n)| Some(n.channel) == ch && g.note_rect(n).is_some_and(|r| r.contains(x, y)))
        .map(|(i, _)| i)
}

/// This channel's notes whose rect touches `r` (grid pixels).
pub fn notes_in(s: &State, g: &Geom, r: Rect) -> Vec<usize> {
    let ch = channel(s);
    notes(&s.session)
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            Some(n.channel) == ch
                && g.note_rect(n).is_some_and(|nr| nr.intersect(&r).w > 0.0 && nr.intersect(&r).h > 0.0)
        })
        .map(|(i, _)| i)
        .collect()
}

/// Select this channel's notes starting inside the time range `a..b` and remember the range (§10).
pub fn select_range(s: &mut State, a: u32, b: u32) {
    let Some(ch) = channel(s) else { return };
    let sel = notes(&s.session)
        .iter()
        .enumerate()
        .filter(|(_, n)| n.channel == ch && n.position >= a && n.position < b)
        .map(|(i, _)| i)
        .collect();
    s.piano.select(s.pattern(), ch, sel);
    s.piano.range = if b > a { Some((a, b)) } else { None };
}

/// The selection, or every note of the channel when nothing is selected (§9 selection editing).
pub fn targets(s: &State) -> Vec<usize> {
    let ch = channel(s);
    let sel = s.piano.selection(s.pattern(), ch);
    if !sel.is_empty() {
        return sel;
    }
    notes(&s.session).iter().enumerate().filter(|(_, n)| Some(n.channel) == ch).map(|(i, _)| i).collect()
}

/// Move notes by `dt` ticks and `dk` keys; refused (false) when any would leave tick 0 / the key range.
pub fn shift(s: &mut State, idx: &[usize], dt: i64, dk: i32) -> bool {
    let ok = idx
        .iter()
        .filter_map(|&i| notes(&s.session).get(i))
        .all(|n| i64::from(n.position) + dt >= 0 && (0..=TOP_KEY).contains(&(i32::from(n.key) + dk)));
    if !ok || idx.is_empty() {
        return false;
    }
    snapshot(&mut s.session);
    let p = pattern_mut(&mut s.session);
    for &i in idx {
        if let Some(n) = p.notes.get_mut(i) {
            n.position = (i64::from(n.position) + dt) as u32;
            n.key = (i32::from(n.key) + dk) as u16;
        }
    }
    finish_edit(s);
    true
}

/// Cut this channel's notes that span `tick` in two (Slice tool, §9). Returns how many were cut.
pub fn slice(s: &mut State, tick: u32) -> usize {
    let ch = channel(s);
    let cut: Vec<usize> = notes(&s.session)
        .iter()
        .enumerate()
        .filter(|(_, n)| Some(n.channel) == ch && n.length > 0 && n.position < tick && tick < n.position + n.length)
        .map(|(i, _)| i)
        .collect();
    if cut.is_empty() {
        return 0;
    }
    snapshot(&mut s.session);
    let p = pattern_mut(&mut s.session);
    for &i in &cut {
        let n = p.notes[i];
        p.notes[i].length = tick - n.position;
        // The second half is a new note. Keeping the source id can make it take
        // the original's identity when the session assigns ids after the edit.
        p.notes.push(Note { position: tick, length: n.position + n.length - tick, id: model::Id::NONE, ..n });
    }
    s.piano.clear_selection();
    finish_edit(s);
    cut.len()
}

/// Where Ctrl+V puts the earliest note of `clip` (spec: ui/piano-keys.md §2 "Paste", §4 rule 7): at the play-start
/// marker once the user has placed it, else at that note's own place inside its bar, in bar 1. When a pasted note would
/// then start on or inside an unselected note of the same key, the whole paste goes one snap unit later (once).
pub fn paste_tick(s: &State, clip: &[Note]) -> u32 {
    let Some(first) = clip.iter().map(|n| n.position).min() else { return 0 };
    let at = if s.piano.marker_placed { s.session.pat_pos } else { first - bar_start(&s.session, first) };
    let ch = channel(s);
    let sel = s.piano.selection(s.pattern(), ch);
    let lands_on = |m: &Note| {
        clip.iter().any(|n| {
            n.key == m.key && (m.position..m.position + shown_len(&s.session, m)).contains(&(n.position - first + at))
        })
    };
    let hit =
        notes(&s.session).iter().enumerate().any(|(i, m)| Some(m.channel) == ch && !sel.contains(&i) && lands_on(m));
    if hit { at + crate::piano_snap::unit(s).unwrap_or(1) } else { at }
}

/// Move notes `dt` ticks inside 0 .. [`pattern_end`], a start that leaves it coming back in at the other end
/// (Ctrl+Shift+Left / Right, spec: ui/piano-keys.md §4 rule 9). False when there is nothing to move.
pub fn rotate(s: &mut State, idx: &[usize], dt: i64) -> bool {
    if idx.is_empty() || dt == 0 {
        return false;
    }
    let end = i64::from(pattern_end(&s.session));
    snapshot(&mut s.session);
    let p = pattern_mut(&mut s.session);
    for &i in idx {
        if let Some(n) = p.notes.get_mut(i) {
            n.position = (i64::from(n.position) + dt).rem_euclid(end) as u32;
        }
    }
    finish_edit(s);
    true
}

/// Paste `notes` so the earliest starts at `at`, on this channel; the pasted notes become the selection.
pub fn paste(s: &mut State, clip: &[Note], at: u32) {
    let Some(ch) = channel(s) else { return };
    let Some(first) = clip.iter().map(|n| n.position).min() else { return };
    snapshot(&mut s.session);
    let p = pattern_mut(&mut s.session);
    let start = p.notes.len();
    for n in clip {
        p.notes.push(Note { position: n.position - first + at, channel: ch, id: model::Id::NONE, ..*n });
    }
    // Copies of grouped notes make groups of their own (spec: ui/piano-note-groups.md §2).
    crate::note_groups::regroup_copies(&mut p.notes, start);
    let end = p.notes.len();
    s.piano.select(s.pattern(), ch, (start..end).collect());
    finish_edit(s);
}

/// Scroll vertically so the channel's notes (or C5) are centred in a grid `view_h` pixels tall.
pub fn center_keys(s: &mut State, view_h: f32) {
    let ch = channel(s);
    let keys: Vec<i32> = notes(&s.session).iter().filter(|n| Some(n.channel) == ch).map(|n| i32::from(n.key)).collect();
    let center = match (keys.iter().min(), keys.iter().max()) {
        (Some(lo), Some(hi)) => (lo + hi) as f32 / 2.0,
        _ => 60.0,
    };
    let row = s.piano.row_h;
    let max = (TOP_KEY + 1) as f32 * row - view_h;
    s.piano.scroll_y = ((TOP_KEY as f32 - center) * row - view_h / 2.0 + row / 2.0).clamp(0.0, max.max(0.0)).round();
    s.piano.scroll_x = 0.0;
}
