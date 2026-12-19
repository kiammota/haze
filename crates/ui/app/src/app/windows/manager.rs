use crate::app::*;

impl App {
    /// Linux and macOS: mouse input on a lifted popup (`sync_lift`) goes to the app as if it happened in the main window.
    #[cfg(all(plugin_windows, not(windows)))]
    pub(in crate::app) fn lift_input(&mut self) {
        let input = self.state.editor_host.frames.take_lift_input();
        let k = self.state.session.plugins.scale;
        let (ox, oy) = self.canvas_off;
        for i in &input {
            match *i {
                crate::plugin_window::LiftInput::Move(x, y) => {
                    self.mouse_move((x - ox) as f32 / k, (y - oy) as f32 / k);
                }
                crate::plugin_window::LiftInput::Down(1) => self.mouse_down(),
                crate::plugin_window::LiftInput::Down(2) => self.mouse_down_middle(),
                crate::plugin_window::LiftInput::Down(3) => self.mouse_down_right(),
                crate::plugin_window::LiftInput::Down(_) => {}
                crate::plugin_window::LiftInput::Up => self.mouse_up(),
            }
        }
    }

    /// After a paint: a popup opened from a detached plugin window is shown above that window (it is painted in the
    /// main window, which the detached window covers).
    #[cfg(plugin_windows)]
    pub fn sync_lift(&mut self, canvas: &Canvas) {
        let lifted = self
            .popup_lift
            .filter(|_| self.state.playlist.popup.is_some())
            .and_then(|r| self.state.editor_host.window_of(r));
        let bounds = self.overlays.iter().copied().reduce(|a, b| a.union(&b));
        match (lifted, bounds) {
            (Some((frame, true)), Some(b)) => {
                let (x, y, w, h) = canvas.device_rect(b);
                let stride = canvas.pixmap.width() as usize;
                let px = canvas.pixmap.pixels();
                let mut buf = Vec::with_capacity(w * h);
                for row in y..y + h {
                    for p in &px[row * stride + x..row * stride + x + w] {
                        buf.push(u32::from(p.red()) << 16 | u32::from(p.green()) << 8 | u32::from(p.blue()));
                    }
                }
                let origin = (x as i32 + self.canvas_off.0, y as i32 + self.canvas_off.1);
                self.state.editor_host.frames.lift_show(
                    self.state.session.plugins.owner,
                    frame,
                    origin,
                    (w as i32, h as i32),
                    buf,
                );
            }
            _ => {
                self.popup_lift = None;
                self.state.editor_host.frames.lift_hide();
            }
        }
    }

    /// Docked plugin windows (native children) join `State::z` and are clipped to the workspace minus the drawn
    /// windows above them and the overlays (spec: ui/plugin-window.md "Docking"). Detached windows leave `State::z`.
    #[cfg(plugin_windows)]
    pub(in crate::app) fn clip_docked(&mut self) {
        let docked = self.state.editor_host.docked();
        self.state.z.retain(|w| !matches!(w, Win::Hosted(r) if !docked.contains(r)));
        for &r in &docked {
            if !self.state.z.contains(&Win::Hosted(r)) {
                self.state.z.push(Win::Hosted(r));
            }
        }
        let k = self.state.session.plugins.scale;
        let (ox, oy) = self.canvas_off;
        let px = |r: Rect| {
            [
                (r.x * k).floor() as i32 + ox,
                (r.y * k).floor() as i32 + oy,
                (r.right() * k).ceil() as i32 + ox,
                (r.bottom() * k).ceil() as i32 + oy,
            ]
        };
        let work = px(self.state.work_rect());
        let over: Vec<[i32; 4]> = self.overlays.iter().map(|&r| px(r.outset(2.0))).collect();
        let z = self.state.z.clone();
        let stacked: Vec<usize> =
            z.iter().filter_map(|w| if let Win::Hosted(r) = w { Some(*r) } else { None }).collect();
        self.state.editor_host.stack(&self.state.session.plugins, &stacked);
        let docked_at = z.iter().rposition(|&w| self.state.is_max(w));
        for (i, &w) in z.iter().enumerate() {
            let Win::Hosted(row) = w else { continue };
            let mut covers = over.clone();
            for &a in &z[i + 1..] {
                if !matches!(a, Win::Hosted(_)) && !self.state.is_detached(a) {
                    covers.push(px(self.win_bounds(a)));
                }
            }
            // Below a maximized window: covered entirely.
            if docked_at.is_some_and(|d| i < d) {
                covers.push(work);
            }
            self.state.editor_host.clip(row, work, &covers);
        }
    }

    /// VIEW > Close all windows (F12), Close all unfocused windows (Ctrl+F12), Close all plugin windows (Alt+F12)
    /// (spec: ui/close-windows.md). The browser is a panel and stays.
    pub fn close_windows(&mut self, what: CloseAll) {
        let plugin = |w: Win| matches!(w, Win::Plugin | Win::Hosted(_));
        // The focused window is the one in front, unless the empty workspace took the last click.
        let keep = match what {
            CloseAll::Unfocused if !self.state.no_focus => self.state.z.last().copied(),
            _ => None,
        };
        let closing: Vec<Win> = self
            .state
            .z
            .iter()
            .copied()
            .filter(|&w| Some(w) != keep && (what != CloseAll::Plugins || plugin(w)))
            .collect();
        // each as its × closes it: the monitor resets, a piano roll tool dialog puts the notes back
        for w in closing {
            self.act(Action::CloseWin(w));
        }
        // Hosted plugin windows (rack rows and mixer slots; detached ones are not in the stack).
        let rows: Vec<usize> = self.state.session.plugins.hosted.keys().copied().collect();
        for row in rows.into_iter().filter(|&r| keep != Some(Win::Hosted(r))) {
            self.state.editor_host.close_if_open(&mut self.state.session.plugins, row);
        }
        self.invalidate();
    }

    /// Options ▸ Detached on window `w` (the Mixer, the Channel rack; spec: ui/mixer.md §6.2, Haze's design):
    /// `on` shows it in a native window of its own, at the size it has in the main window, and brings it to the front;
    /// off puts it back in the main window where it was. A maximized or collapsed window detaches floating.
    pub fn set_detached(&mut self, w: Win, on: bool) {
        if on && !WindowManagement::native_allowed() {
            return;
        }
        let s = &mut self.state;
        if on == s.is_detached(w) {
            return;
        }
        if on {
            let r = s.float_rect(w);
            if let Some(i) = w.slot() {
                s.wins[i].rect = r;
                s.wins[i].maxed = false;
                s.wins[i].mini = false;
            }
            s.detached.push((w, (r.w, r.h)));
            self.screen_of(w);
        } else {
            s.detached.retain(|d| d.0 != w);
            // Re-attached from its own window (its menu): `on_surface` drops the surface once done with it.
            if s.surface != Some(w) {
                self.screens.retain(|d| d.0 != w);
            }
            if s.overlay_on == Some(w) {
                s.overlay_on = None;
            }
        }
        self.state.raise(w);
        self.drag = None;
        self.invalidate();
    }

    /// The detached windows that are shown: each needs its native window (the shell opens and closes them to match).
    pub fn detached_windows(&self) -> Vec<Win> {
        self.state.detached.iter().map(|d| d.0).filter(|&w| self.state.shown(w)).collect()
    }

    /// Where detached window `w` was in the main window (logical px), to open its native window over that place.
    pub fn detached_origin(&self, w: Win) -> Option<Rect> {
        let s = &self.state;
        match w {
            Win::ChannelRack => {
                let ((dx, dy), (aw, ah)) = s.rack_area();
                Some(Rect::new(s.rack_pos.0 - dx, s.rack_pos.1 - dy, aw, ah))
            }
            w => w.slot().map(|i| s.wins[i].rect),
        }
    }

    /// The native window that `w` was last in (outer x, y and inner w, h in window-system px), from this run or the
    /// settings.
    pub fn detached_frame(&self, w: Win) -> Option<[i32; 4]> {
        self.state.detached_frames.iter().find(|d| d.0 == w).map(|d| d.1)
    }

    /// The shell's native window for `w` now has this size (logical px): it is painted again at that size. The Channel
    /// rack takes it as its own size, less the graph editor below it.
    pub fn set_detached_size(&mut self, w: Win, size: (f32, f32)) {
        let s = &mut self.state;
        if w == Win::ChannelRack && s.is_detached(w) {
            let (_, (aw, ah)) = s.rack_area();
            let (ew, eh) = (aw - s.rack_size.0, ah - s.rack_size.1);
            let to = ((size.0 - ew).max(views::rack::min_w(s)), (size.1 - eh).max(views::rack::MIN_H));
            if to != s.rack_size {
                s.rack_size = to;
                self.mark_detached(Some(w));
            }
            return;
        }
        if let Some(d) = s.detached.iter_mut().find(|d| d.0 == w) {
            if d.1 != size {
                d.1 = size;
                self.mark_detached(Some(w));
            }
        }
    }

    /// The native window for `w` sits at `frame` (outer x, y and inner w, h in window-system px), kept for `layout`.
    pub fn set_detached_frame(&mut self, w: Win, frame: [i32; 4]) {
        let f = &mut self.state.detached_frames;
        f.retain(|d| d.0 != w);
        f.push((w, frame));
    }

    /// Marks detached window `w` (all of them with `None`) for painting again.
    pub fn mark_detached(&mut self, w: Option<Win>) {
        for (win, sc) in &mut self.screens {
            if w.is_none_or(|w| w == *win) {
                sc.dirty = true;
            }
        }
    }

    /// Detached window `w`'s surface (`Screen`), made on first use (a window detached by the settings at the start,
    /// `layout::restore`, has none yet).
    pub(in crate::app) fn screen_of(&mut self, w: Win) -> Option<usize> {
        if !self.state.is_detached(w) {
            return None;
        }
        Some(self.screens.iter().position(|d| d.0 == w).unwrap_or_else(|| {
            self.screens.push((w, Screen { mouse: (-1.0, -1.0), dirty: true, ..Screen::default() }));
            self.screens.len() - 1
        }))
    }

    /// How opaque detached window `w` shows now (General ▸ Display ▸ Transparent windows, spec: ui/animations.md §4.9).
    pub fn detached_opacity(&mut self, w: Win) -> f32 {
        let s = &self.state;
        let inactive = s.z.last() != Some(&w) && crate::prefs::index(&crate::prefs::TRANSPARENT_WINDOWS) == 1;
        let (width, height) = s.detached_size(w).unwrap_or((1.0, 1.0));
        s.motion.borrow_mut().window_opacity(w, Some(w), inactive, Rect::new(0.0, 0.0, width, height))
    }

    /// Whether detached window `w` has something new to show (painting it, `paint_detached`, clears that).
    pub fn detached_dirty(&self, w: Win) -> bool {
        self.state.is_detached(w) && self.screens.iter().find(|d| d.0 == w).is_none_or(|d| d.1.dirty)
    }

    /// Area a floating window paints (for damage).
    pub(in crate::app) fn win_bounds(&self, w: Win) -> Rect {
        crate::floating::placed(w).map_or_else(|| self.state.win_rect(w).outset(5.0), |p| (p.bounds)(&self.state))
    }
}
