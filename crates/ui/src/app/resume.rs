//! Reprise de l'écoute à la fermeture / au lancement.

use std::path::Path;
use std::time::Duration;

use singalong_core::player::Command;
use singalong_core::session;
use singalong_core::session::PlayContext;
use singalong_core::session::SavedPosition;
use singalong_core::session::SavedQueue;

use super::types::Item;
use super::types::View;
use super::App;

impl App {
    /// Enregistre la file, son ordre et son origine (à chaque changement de l'un d'eux).
    pub(super) fn save_queue(&self) {
        let queue = SavedQueue {
            tracks: self.queue.iter().map(|i| i.path.clone()).collect(),
            order: self.queue_order.clone(),
            context: self.play_context.clone(),
        };
        if let Err(e) = self.session.save_queue(&queue) {
            eprintln!("singalong: {e}");
        }
    }

    /// Enregistre la piste en cours et la position (chaque seconde, à la pause, à la fermeture).
    pub(super) fn save_position(&self) {
        let (Some(index), Some(path)) = (self.current_index, self.playing_path.clone()) else { return };
        let position = SavedPosition { index, path, position_ms: self.lyr_pos_ms() };
        if let Err(e) = self.session.save_position(&position) {
            eprintln!("singalong: {e}");
        }
    }

    fn item_for(&self, path: &Path) -> Item {
        match self.lib.track_by_path(path).ok().flatten() {
            Some(track) => Item::of_track(track),
            None => Item { path: path.to_owned(), track: None, pl_pos: None, lyric: None },
        }
    }

    /// Recharge la session précédente, en pause. `false` s'il n'y a rien à reprendre.
    pub(super) fn restore_session(&mut self) -> bool {
        let Some((queue, position)) = self.session.load() else { return false };
        let Some(resume) = session::resume(&queue, &position, |p| self.item_for(p).playable()) else {
            return false;
        };
        self.queue = resume.tracks.iter().map(|p| self.item_for(p)).collect();
        self.play_context = queue.context.clone();
        match queue.context {
            PlayContext::All => self.view = View::All,
            PlayContext::Artist(artist) => {
                self.expanded.insert(artist.clone());
                self.view = View::Artist(artist);
            }
            PlayContext::Album(artist, album) => {
                self.expanded.insert(artist.clone());
                self.sort = singalong_core::library::SortKey::TrackNo;
                self.view = View::Album(artist, album);
            }
            PlayContext::Playlist(id) => {
                if self.lib.playlists().unwrap_or_default().iter().any(|p| p.id == id) {
                    self.view = View::Playlist(id);
                }
            }
        }
        self.send(Command::Restore {
            tracks: resume.tracks,
            order: resume.order,
            start: resume.start,
            position: Duration::from_millis(resume.position_ms),
        });
        true
    }
}
