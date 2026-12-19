use crate::app::*;

impl State {
    pub fn shown(&self, w: Win) -> bool {
        self.z.contains(&w)
    }

    /// The maximized window in front (the one filling the workspace), if any.
    pub fn docked(&self) -> Option<Win> {
        self.z.iter().rev().copied().find(|&w| self.is_max(w))
    }

    /// Show `w` and bring it to the front.
    pub fn raise(&mut self, w: Win) {
        if w.can_detach() && !self.shown(w) && WindowManagement::configured() == WindowManagement::Native {
            self.detach_window(w);
        }
        self.z.retain(|&o| o != w);
        self.z.push(w);
        self.no_focus = false;
    }

    pub fn hide(&mut self, w: Win) {
        self.z.retain(|&o| o != w);
    }
}
