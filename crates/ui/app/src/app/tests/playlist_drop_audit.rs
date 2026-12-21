//! Browser-to-Playlist placement, history and project persistence.

use super::*;
use crate::views::browser::{self, Item};
use model::{ChannelKind, ClipSource};

fn open_browser_section(app: &mut App, canvas: &mut Canvas, name: &str) {
    let rows = browser::rows(&app.state);
    let row = rows.iter().position(|r| r.label == name && r.open.is_some()).expect(name);
    if rows[row].open == Some(false) {
        let rect = hit_rect(app, &Action::BrowserRow(row));
        click(app, canvas, rect);
    }
}

#[test]
fn browser_playlist_drops_match_preview_history_and_reopen() {
    let root = std::env::temp_dir().join(format!("haze-playlist-drop-audit-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let wave = root.join("Audio.wav");
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&wave).unwrap(), 48_000, &[0.25; 19_200]).unwrap();

    for case in 0..3 {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(test_project());
        let audio = crate::playlist::add_clip_channel(&mut app.state, ChannelKind::AudioClip);
        app.state.session.project.project_mut_for_test().channels[audio].sample_path =
            Some(wave.to_string_lossy().into_owned());
        let automation = crate::playlist::create_automation(&mut app.state, model::target::TEMPO, "Tempo curve", 0.5);
        let auto_row = app.state.session.project.channels.iter().position(|c| c.index == automation).unwrap();
        let (item, source) = match case {
            0 => (Item::Pattern(1), ClipSource::Pattern(1)),
            1 => (Item::Channel(audio), ClipSource::Channel(app.state.session.project.channels[audio].index)),
            _ => (Item::Channel(auto_row), ClipSource::Channel(automation)),
        };
        app.state.playlist.brush = None;
        // A stale source must never determine what the Browser places.
        app.state.playlist.source =
            Some(if case == 0 { ClipSource::Channel(automation) } else { ClipSource::Pattern(1) });
        app.state.z = vec![Win::Playlist];
        let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
        frame(&mut app, &mut canvas, None);
        let tab = hit_rect(&app, &Action::BrowserTab(1));
        click(&mut app, &mut canvas, tab);
        open_browser_section(&mut app, &mut canvas, if case == 0 { "Patterns" } else { "Generators" });
        let index = browser::rows(&app.state).iter().position(|r| r.item == item).expect("source row");
        let from = hit_rect(&app, &Action::BrowserRow(index));
        let grid = app.pl_grid().expect("Playlist grid");
        let (x, y) = (grid.x + 123.0, grid.y + app.state.playlist.row_h * 3.5);
        app.mouse_move(from.cx(), from.cy());
        app.mouse_down();
        app.mouse_move(from.cx() + 30.0, from.cy());
        app.mouse_move(x, y);

        let plan = app.playlist_transfer_target(&item).expect("a Playlist destination");
        let geom = crate::playlist::PGeom::new(&app.state, grid);
        assert_eq!(plan.source, source);
        assert_eq!(plan.track, geom.track_at(y));
        assert_eq!(plan.tick, crate::playlist::snap_place(&app.state, &geom, geom.tick_at(x), app.alt));
        let (win, ghost) = app.state.drop_on.expect("visible placement preview");
        assert_eq!(win, Win::Playlist);
        assert_eq!(
            ghost,
            crate::browser::playlist_drop_rect_geom(&geom, grid, plan.track, plan.tick, Some(plan.len_ticks)).unwrap()
        );
        let count = crate::playlist::clips(&app.state.session).len();
        let channels = app.state.session.project.channels.len();
        app.mouse_up();
        assert!(app.state.drop_on.is_none());
        let clips = crate::playlist::clips(&app.state.session);
        assert_eq!(clips.len(), count + 1, "{item:?}");
        let placed = *clips.last().unwrap();
        assert_eq!((placed.source, placed.track), (source, plan.track));
        if case == 1 {
            let (start, end) = placed.precise_range();
            assert!((start - plan.precise_tick).abs() <= 1.0 / 65536.0);
            assert!((end - start - f64::from(plan.len_ticks)).abs() <= 1.0 / 65536.0);
        } else {
            assert_eq!((placed.position, placed.length), (plan.tick, plan.len_ticks));
        }
        assert_eq!(app.state.session.project.channels.len(), channels, "existing sources are reused");
        assert!(crate::history_ui::undo(&mut app.state).is_some());
        assert_eq!(crate::playlist::clips(&app.state.session).len(), count);
        assert!(crate::history_ui::redo(&mut app.state).is_some());
        assert_eq!(*crate::playlist::clips(&app.state.session).last().unwrap(), placed);

        let project = root.join(format!("case-{case}.hz"));
        app.save_to_for_test(project.clone());
        let mut reopened = App::new(None);
        reopened.open_for_test(project);
        let clips = crate::playlist::clips(&reopened.state.session);
        assert!(
            clips.iter().any(|c| (c.source, c.track, c.position, c.length, c.subticks)
                == (placed.source, placed.track, placed.position, placed.length, placed.subticks)),
            "{item:?} survives reopening"
        );
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn picker_drag_previews_cancels_and_places_each_clip_kind() {
    use crate::playlist::PickKind;

    for kind in [PickKind::Pattern, PickKind::Audio, PickKind::Automation] {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(test_project());
        let audio = crate::playlist::add_clip_channel(&mut app.state, ChannelKind::AudioClip);
        let automation = crate::playlist::create_automation(&mut app.state, model::target::TEMPO, "Tempo curve", 0.5);
        let source = match kind {
            PickKind::Pattern => ClipSource::Pattern(1),
            PickKind::Audio => ClipSource::Channel(app.state.session.project.channels[audio].index),
            PickKind::Automation => ClipSource::Channel(automation),
        };
        app.state.playlist.brush = None;
        app.state.z = vec![Win::Playlist];
        let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
        frame(&mut app, &mut canvas, None);
        let tab = hit_rect(&app, &Action::PlPickTab(kind));
        click(&mut app, &mut canvas, tab);
        let from = hit_rect(&app, &Action::PlPick(source));
        let grid = app.pl_grid().expect("Playlist grid");
        let geom = crate::playlist::PGeom::new(&app.state, grid);
        let (x, y) = (grid.x + 123.0, grid.y + app.state.playlist.row_h * 3.5);
        let track = geom.track_at(y);
        let tick = crate::playlist::snap_place(&app.state, &geom, geom.tick_at(x), false);
        let precise_tick = crate::playlist::snap_place_precise(&app.state, &geom, geom.tick_at64(x), false);
        let before = crate::playlist::clips(&app.state.session).len();

        let start = |app: &mut App| {
            app.mouse_move(from.cx(), from.cy());
            app.mouse_down();
            app.mouse_move(from.cx() + 30.0, from.cy());
            app.mouse_move(x, y);
        };
        start(&mut app);
        let len = crate::playlist::source_len(&app.state.session, source).max(1);
        assert_eq!(
            app.state.drop_on,
            crate::browser::playlist_drop_rect_geom(&geom, grid, track, tick, Some(len)).map(|r| (Win::Playlist, r)),
            "{kind:?} preview"
        );
        named(&mut app, crate::keys::NamedKey::Escape);
        app.mouse_up();
        assert!(app.state.drop_on.is_none());
        assert_eq!(crate::playlist::clips(&app.state.session).len(), before, "Escape cancels {kind:?}");

        start(&mut app);
        app.mouse_up();
        let clips = crate::playlist::clips(&app.state.session);
        assert_eq!(clips.len(), before + 1, "{kind:?}");
        let placed = *clips.last().unwrap();
        assert_eq!((placed.source, placed.track), (source, track));
        if kind == PickKind::Audio {
            assert!((placed.precise_range().0 - precise_tick).abs() <= 1.0 / 65536.0);
        } else {
            assert_eq!(placed.position, tick);
        }
        assert!(crate::history_ui::undo(&mut app.state).is_some());
        assert_eq!(crate::playlist::clips(&app.state.session).len(), before);
        assert!(crate::history_ui::redo(&mut app.state).is_some());
        assert_eq!(*crate::playlist::clips(&app.state.session).last().unwrap(), placed);
    }
}
