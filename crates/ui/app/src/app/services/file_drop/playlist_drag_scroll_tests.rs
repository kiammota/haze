use super::*;
use std::time::Duration;

#[test]
fn edge_scroll_refreshes_the_native_preview_and_stops_on_exit() {
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
    app.paint(&mut canvas, None);
    let grid = app.pl_grid().expect("Playlist grid");
    let y = grid.cy();
    app.hover_file(PathBuf::from("scroll-preview.wav"));
    app.external_drop_move(grid.right() - 2.0, y);
    let start = app.playlist_drag_scroll_at.expect("edge scroll scheduled");
    let before = app.external_drop_preview.as_ref().expect("placement preview").tick;
    app.playlist_drag_scroll_tick(start + Duration::from_millis(40));
    assert!(app.scroll_get(Scroll::PlaylistX) > 0.0);
    assert!(app.external_drop_preview.as_ref().unwrap().tick > before);

    app.external_drop_move(grid.cx(), y);
    assert!(app.playlist_drag_scroll_at.is_none());
    app.external_drop_move(grid.right() - 2.0, y);
    assert!(app.playlist_drag_scroll_at.is_some());
    app.cancel_hovered_file();
    assert!(app.playlist_drag_scroll_at.is_none());
    assert!(app.external_drop_preview.is_none());
}
