use super::{Engine, MixTrack, Glide, notes, pdc};

/// A send to another track: its gain and the gain as it glides there (spec: audio/mixer.md "Sends", "Gains ramp").
pub(super) struct Route {
    pub(super) dest: usize,
    pub(super) gain: f32,
    pub(super) glide: Glide,
    /// Delay compensation: the send, after its level, waits here for the latest path into `dest`.
    pub(super) pad: pdc::Pad,
}

impl Engine {
    /// Channel `c` plays into mixer track `track` from this tick on (the rack's mixer box): its voices, those under way
    /// included, and its instrument's output go there. Haze's design, as for an edit of the box while the song
    /// plays (heard from the next tick, `continue_from`): the move is made at the tick's start and nothing crossfades;
    /// what the track left holds rings out there. A hosted instrument's channel has its delay compensation worked out
    /// again before the tick renders (spec: audio/delay-compensation.md).
    pub(super) fn route_channel(&mut self, c: usize, track: usize) {
        let last = self.tracks.len() - 1;
        let Some(ch) = self.channels.get_mut(c) else { return };
        if ch.insert != track.min(last) {
            ch.insert = track.min(last);
            if ch.instrument.0.is_some() {
                self.replan();
            }
        }
    }

    /// Works the delay compensation out again now (on a pass's first tick `first_plan` does it).
    pub(super) fn replan(&mut self) {
        self.pdc.due = true;
        if !self.pdc.first {
            self.plan_delays();
        }
    }

    /// Channel `c` switched on or off from this tick (the rack's LED; spec: audio/voice-levels.md "The other ids of a
    /// channel", the switch). Off, its sounding notes end on this tick as a note's end ends them (a sampler voice
    /// without the volume envelope plays on) and its level goes to 0, so nothing of it is heard; an audio clip under way
    /// is silenced with it, not ended. On again, its later notes play. A channel that is off starts no notes
    /// (`start_trigger`), so a note under way when it comes on stays silent (Haze's reading of the spec).
    pub(super) fn switch_channel(&mut self, c: usize, on: bool) {
        let Some(ch) = self.channels.get_mut(c) else { return };
        if ch.enabled == on {
            return;
        }
        ch.enabled = on;
        ch.volume = ch.vol_gain(ch.vol_v);
        if on {
            return;
        }
        if ch.vol_env.is_some() {
            for v in self
                .voices
                .iter_mut()
                .filter(|v| v.channel == c && v.cut.is_none() && v.live.is_none() && v.off.is_none())
            {
                v.off = Some(v.age);
            }
        }
        // Its instrument's notes get their note offs now; its audio clips' voices play on.
        let events = &mut self.inst_events;
        self.inst_offs.retain(|&(_, ch, key, voice, _, _)| {
            if ch != c || voice.is_some() {
                return true;
            }
            events.push(notes::Event::off(ch, 0, key));
            false
        });
        self.sounding.retain(|s| s.0 != c || s.2 == u64::MAX);
    }
}

/// Input `k` (from 1) of track `t`: the tracks routed into it in track order, whatever the route's level, a number past
/// the end meaning the last one; `None` when nothing is routed into it (spec: audio/sidechain.md "Settings").
pub(super) fn input(tracks: &[MixTrack], t: usize, k: usize) -> Option<usize> {
    let mut ins = (0..tracks.len()).filter(|&s| s != t && tracks[s].routes.iter().any(|r| r.dest == t));
    let last = ins.clone().next_back();
    ins.nth(k.max(1) - 1).or(last)
}

/// Input `k` (from 1) of track `t` with no stand-in: `None` past the last input, as for a hosted plugin's port (spec:
/// audio/sidechain.md "Hosted plugins' input buses").
pub(super) fn input_at(tracks: &[MixTrack], t: usize, k: usize) -> Option<usize> {
    (0..tracks.len()).filter(|&s| s != t && tracks[s].routes.iter().any(|r| r.dest == t)).nth(k.checked_sub(1)?)
}

/// Output `k` (from 1) of track `t`: the tracks it is routed to in track order, a number past the end meaning the last
/// one; a track routed nowhere (the master) is its own only output (spec: audio/sidechain.md "Settings").
pub(super) fn output(routes: &[Route], t: usize, k: usize) -> usize {
    let mut at = None;
    for _ in 0..k.max(1) {
        match routes.iter().map(|r| r.dest).filter(|&d| at.is_none_or(|a| d > a)).min() {
            Some(d) => at = Some(d),
            None => break,
        }
    }
    at.unwrap_or(t)
}

/// Orders tracks so that every track is processed before any track it routes to.
pub(super) fn processing_order(tracks: &[MixTrack]) -> Vec<usize> {
    fn visit(t: usize, tracks: &[MixTrack], state: &mut [u8], order: &mut Vec<usize>) {
        if state[t] != 0 {
            return; // done, or a cycle (ignored)
        }
        state[t] = 1;
        for r in &tracks[t].routes {
            visit(r.dest, tracks, state, order);
        }
        state[t] = 2;
        order.push(t);
    }
    let mut state = vec![0u8; tracks.len()];
    let mut order = Vec::with_capacity(tracks.len());
    for t in 0..tracks.len() {
        visit(t, tracks, &mut state, &mut order);
    }
    order.reverse(); // sources first, destinations (Master) last
    order
}
