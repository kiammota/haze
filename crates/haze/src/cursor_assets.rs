//! Native editing cursors assembled from the same icons used by the toolbar.

use shell::cursor::{CursorManager, EditCursor};
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, Pixmap, Rect, Stroke, Transform};
use ui::tabler;
use winit::event_loop::ActiveEventLoop;

const SIZE: u16 = 32;
const HOTSPOT: (u16, u16) = (6, 6);

fn icon(tool: EditCursor) -> &'static tabler::TablerIcon {
    match tool {
        EditCursor::Draw => &tabler::PENCIL,
        EditCursor::Paint => &tabler::BRUSH,
        EditCursor::Delete => &tabler::ERASER,
        EditCursor::Mute => &tabler::VOLUME_OFF,
        EditCursor::Slip => &tabler::ARROWS_HORIZONTAL,
        EditCursor::Slice => &tabler::SLICE,
        EditCursor::Select => &tabler::MARQUEE_2,
        EditCursor::Zoom => &tabler::ZOOM_IN,
        EditCursor::Playback => &tabler::PLAYER_PLAY,
    }
}

/// Produce straight-alpha RGBA for the native cursor API into a freshly allocated buffer,
/// reusing the provided `Pixmap` to avoid repeated surface allocations across all tools.
fn render_into(tool: EditCursor, image: &mut Pixmap) -> Vec<u8> {
    image.data_mut().fill(0);
    let mut black = Paint::default();
    black.set_color(Color::BLACK);
    let mut white = Paint::default();
    white.set_color(Color::WHITE);
    let transform = Transform::identity();
    for (r, paint) in [
        ((4.0, 0.0, 5.0, 13.0), &black),
        ((0.0, 4.0, 13.0, 5.0), &black),
        ((6.0, 1.0, 1.0, 11.0), &white),
        ((1.0, 6.0, 11.0, 1.0), &white),
    ] {
        let rect = Rect::from_xywh(r.0, r.1, r.2, r.3).expect("valid cursor rectangle");
        image.fill_rect(rect, paint, transform, None);
    }
    let glyph = icon(tool);
    if let Some(path) = ui::path_data(glyph.d, 13.0, 13.0, 0.75) {
        let stroke =
            |width| Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        image.stroke_path(&path, &black, &stroke(3.5), transform, None);
        image.stroke_path(&path, &white, &stroke(1.25), transform, None);
        if glyph.filled {
            image.fill_path(&path, &white, FillRule::Winding, transform, None);
        }
    }
    let mut out = Vec::with_capacity(usize::from(SIZE) * usize::from(SIZE) * 4);
    for p in image.pixels() {
        let a = u32::from(p.alpha());
        let straight = |v: u8| (u32::from(v) * 255 + a / 2).checked_div(a).unwrap_or(0).min(255) as u8;
        out.extend_from_slice(&[straight(p.red()), straight(p.green()), straight(p.blue()), a as u8]);
    }
    out
}

#[cfg(test)]
fn render(tool: EditCursor) -> Vec<u8> {
    let mut image = Pixmap::new(u32::from(SIZE), u32::from(SIZE)).expect("valid cursor size");
    render_into(tool, &mut image)
}

pub fn register_tools(manager: &mut CursorManager, event_loop: &ActiveEventLoop) {
    if manager.has_tool(EditCursor::Draw) {
        return;
    }
    let mut image = Pixmap::new(u32::from(SIZE), u32::from(SIZE)).expect("valid cursor size");
    for tool in EditCursor::ALL {
        let rgba = render_into(tool, &mut image);
        let _ = manager.register_tool(event_loop, tool, rgba, (SIZE, SIZE), HOTSPOT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_images_are_distinct_and_keep_the_same_hotspot() {
        let mut images = std::collections::HashSet::new();
        for tool in EditCursor::ALL {
            let rgba = render(tool);
            assert_eq!(rgba.len(), usize::from(SIZE).pow(2) * 4);
            let hotspot = (usize::from(HOTSPOT.1) * usize::from(SIZE) + usize::from(HOTSPOT.0)) * 4;
            assert_eq!(&rgba[hotspot..hotspot + 4], &[255, 255, 255, 255]);
            assert!(images.insert(rgba), "duplicate image for {tool:?}");
        }
    }
}
