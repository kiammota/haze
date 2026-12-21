//! Adapt Browser and picker rows to Playlist transfers.

use model::{ChannelKind, ClipSource};

use crate::app::{Action, App, Drag, Win};
use crate::playlist as pl;
use crate::views::browser::Item;

impl App {
    /// Arm a picker row for the same transfer used by Browser rows. A click still selects the source.
    pub(crate) fn picker_transfer(&mut self, source: ClipSource) {
        self.act(Action::PlPick(source));
        let item = match source {
            ClipSource::Pattern(number) => Item::Pattern(number),
            ClipSource::Channel(index) => {
                let Some(row) = self.state.session.project.channels.iter().position(|c| c.index == index) else {
                    return;
                };
                Item::Channel(row)
            }
        };
        let label = pl::source_name(&self.state.session, source);
        self.drag = Some(Drag::Transfer { item, label, m0: self.mouse, started: false });
    }

    /// Resolve only the unobscured grid. The Playlist owns snapping and destination rules.
    pub(crate) fn playlist_spot(&self) -> Option<pl::PlaylistSpot> {
        let (x, y) = self.mouse;
        if self.top_hit(x, y)?.win != Some(Win::Playlist) {
            return None;
        }
        pl::PlaylistSpot::at(&self.state, self.pl_grid()?, x, y, self.alt)
    }

    pub(crate) fn audio_playlist_spot(&self) -> Option<pl::PlaylistSpot> {
        pl::audio_spot(&self.state, self.playlist_spot()?)
    }

    /// Convert a list item to a project source before resolving its Playlist destination.
    pub(crate) fn playlist_transfer_target(&self, item: &Item) -> Option<pl::PlaylistDrop> {
        let source = match item {
            Item::Pattern(number) => ClipSource::Pattern(*number),
            Item::Channel(row) => {
                let channel = self.state.session.project.channels.get(*row)?;
                if !matches!(channel.kind, ChannelKind::AudioClip | ChannelKind::Automation) {
                    return None;
                }
                ClipSource::Channel(channel.index)
            }
            _ => return None,
        };
        pl::PlaylistDrop::resolve(&self.state, source, self.playlist_spot()?)
    }
}
