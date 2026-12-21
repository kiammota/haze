use super::*;

/// Piano-roll tools (§9), with their shortcut letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Draw,
    Paint,
    Delete,
    Mute,
    Slice,
    Select,
    Zoom,
    Playback,
}

impl Tool {
    /// The tools in the title bar's order.
    pub const ALL: [Tool; 8] =
        [Tool::Draw, Tool::Paint, Tool::Delete, Tool::Mute, Tool::Slice, Tool::Select, Tool::Zoom, Tool::Playback];

    pub fn from_letter(c: &str) -> Option<Tool> {
        Some(match c.to_ascii_lowercase().as_str() {
            "p" => Tool::Draw,
            "b" => Tool::Paint,
            "d" => Tool::Delete,
            "t" => Tool::Mute,
            "c" => Tool::Slice,
            "e" => Tool::Select,
            "z" => Tool::Zoom,
            "y" => Tool::Playback,
            _ => return None,
        })
    }

    /// Tools whose left-drag on a selected note moves the whole selection (§9).
    pub fn moves_groups(self) -> bool {
        matches!(self, Tool::Draw | Tool::Select)
    }
}

/// What a tool drag draws over the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Overlay {
    /// Select tool: marquee in pattern coordinates.
    Marquee(crate::timeline_selection::TimelineSelection),
    /// Zoom tool: the box to zoom to.
    ZoomBox(Rect),
    /// Slice tool: the cut time (ticks).
    Slice(u32),
    /// Playback tool: the scrub line (ticks).
    Scrub(f32),
}
