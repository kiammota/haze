// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

impl App {
    /// A playlist render's export has finished (`App::export_tick`): Consolidate places its clip; Export all playlist
    /// tracks goes on to the next track.
    pub(crate) fn playlist_render_done(
        &mut self,
        r: Render,
        result: Result<(f64, Vec<PathBuf>), String>,
    ) {
        let msg = match (r, result) {
            // The claimed file holds nothing of use when the render failed: it goes, so it does not take a number.
            (Render::Consolidate { file, .. }, Err(e)) => {
                let _ = std::fs::remove_file(file);
                format!("Consolidate: {e}")
            }
            (Render::Tracks { .. }, Err(e)) => format!("Export tracks: {e}"),
            (Render::Armed { .. }, Err(e)) => format!("Render armed tracks: {e}"),
            (Render::Armed { at }, Ok((_, files))) => {
                crate::disk_rec_menu::place(&mut self.state, at, &files)
            }
            (
                Render::Consolidate {
                    a,
                    b,
                    used,
                    track,
                    file,
                },
                Ok((_, files)),
            ) => match files.first() {
                Some(f) => consolidate_place(&mut self.state, a, b, &used, track, f),
                None => {
                    let _ = std::fs::remove_file(file);
                    "Consolidate: no file was written".into()
                }
            },
            (
                Render::Tracks {
                    todo,
                    audible,
                    dir,
                    written,
                },
                Ok(_),
            ) => {
                self.playlist_render = Some(Render::Tracks {
                    todo,
                    audible,
                    dir,
                    written: written + 1,
                });
                next_track(self)
            }
        };
        self.state.message = Some(msg);
        self.invalidate();
    }
}
