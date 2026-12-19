//! Cursor shapes requested by the UI.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Cursor {
    #[default]
    Default,
    Pointer,
    Text,
    Crosshair,
    Cell,
    ZoomIn,
    NoDrop,
    Move,
    Grab,
    Grabbing,
    ResizeHorizontal,
    ResizeVertical,
    ResizeDiagonalNE,
    ResizeDiagonalNW,
    NotAllowed,
    Wait,
    Hidden,
    /// An image registered with the platform cursor manager.
    Custom(u64),
}

#[allow(non_upper_case_globals)]
impl Cursor {
    // Keep the previous public application cursor names usable.
    pub const EwResize: Self = Self::ResizeHorizontal;
    pub const NsResize: Self = Self::ResizeVertical;
    pub const NeswResize: Self = Self::ResizeDiagonalNE;
    pub const NwseResize: Self = Self::ResizeDiagonalNW;
}
