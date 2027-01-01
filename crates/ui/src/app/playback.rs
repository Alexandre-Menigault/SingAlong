//! Commandes de lecture et volume.

use std::time::Duration;

use singalong_core::i18n::tr;
use singalong_core::library::SortKey;
use singalong_core::library::Track;
use singalong_core::player::Command;
use singalong_core::prefs::AlbumRef;
use singalong_core::queue::random_index;
use singalong_core::session::PlayContext;

use super::format::fmt_secs;
use super::rows::repeat_index;
use super::types::Item;
use super::types::View;
use super::App;
use crate::mpris;

/// Longueur des listes « Les plus écoutées » et « Écoutées récemment ».
pub(super) const SMART_LIMIT: usize = 100;

impl App {
    /// Toutes les pistes d'une vue, dans l'ordre de lecture naturel.
    pub(super) fn items_for(&self, view: &View) -> Vec<Item> {
        let from_tracks = |tracks: Vec<Track>| tracks.into_iter().map(Item::of_track).collect();
        match view {
            View::All => from_tracks(self.lib.all_tracks(SortKey::Artist).unwrap_or_default()),
            View::Artist(a) => {
                let mut tracks = self.lib.all_tracks(SortKey::Artist).unwrap_or_default();
                tracks.retain(|t| &t.album_artist == a);
                from_tracks(tracks)
            }
            View::Album(a, al) => from_tracks(self.lib.tracks_of_album(a, al).unwrap_or_default()),
            View::Playlist(id) => {
                self.lib.playlist_entries(*id).unwrap_or_default().into_iter().map(Item::of_entry).collect()
            }
            View::Favorites => {
                let mut tracks = self.lib.all_tracks(SortKey::Artist).unwrap_or_default();
                tracks.retain(|t| self.favorites.contains(&t.path));
                from_tracks(tracks)
            }
            View::MostPlayed => from_tracks(self.lib.most_played(SMART_LIMIT).unwrap_or_default()),
            View::Recent => from_tracks(self.lib.recently_played(SMART_LIMIT).unwrap_or_default()),
            View::Sources | View::Lyrics | View::Settings => Vec::new(),
        }
    }

    /// Ce que jouent les boutons de l'en-tête : la discographie d'un artiste ou la liste affichée.
    fn header_items(&self) -> Vec<Item> {
        match &self.view {
            View::Artist(_) if self.query.trim().is_empty() => self.items_for(&self.view),
            _ => self.shown.clone(),
        }
    }

    /// Remplace la file de lecture par `items` (pistes indisponibles écartées) et démarre.
    pub(super) fn play_items(&mut self, items: &[Item], start: usize, ctx: &View) {
        let mut queue = Vec::new();
        let mut start_q = None;
        for (j, it) in items.iter().enumerate() {
            if it.playable() {
                if start_q.is_none() && j >= start {
                    start_q = Some(queue.len());
                }
                queue.push(it.clone());
            }
        }
        let Some(start_q) = start_q else {
            self.status(tr("No track available to play"));
            return;
        };
        self.queue = queue;
        self.play_context = match ctx {
            View::Artist(a) => PlayContext::Artist(a.clone()),
            View::Album(a, al) => PlayContext::Album(a.clone(), al.clone()),
            View::Playlist(id) => PlayContext::Playlist(*id),
            View::All
            | View::Favorites
            | View::MostPlayed
            | View::Recent
            | View::Sources
            | View::Lyrics
            | View::Settings => PlayContext::All,
        };
        // L'ordre émis par le moteur sera forcément « nouveau » : la file sera enregistrée.
        self.queue_order.clear();
        let paths = self.queue.iter().map(|i| i.path.clone()).collect();
        self.send(Command::SetQueue { tracks: paths, start: start_q, autoplay: true });
        self.remember_context(ctx);
    }

    pub(super) fn play_row(&mut self, index: i32) {
        let i = index as usize;
        let Some(item) = self.shown.get(i) else { return };
        if !item.playable() {
            self.status(tr("This file is unavailable"));
            return;
        }
        let items = self.shown.clone();
        let view = self.view.clone();
        self.play_items(&items, i, &view);
    }

    /// Bouton « Lire » de l'en-tête.
    pub(super) fn play_all(&mut self) {
        let (view, items) = (self.view.clone(), self.header_items());
        self.play_items(&items, 0, &view);
    }

    /// Bouton « Aléatoire » : active l'aléatoire et démarre sur une piste tirée au hasard.
    pub(super) fn play_all_shuffled(&mut self) {
        let (view, items) = (self.view.clone(), self.header_items());
        let playable: Vec<usize> = items.iter().enumerate().filter(|(_, i)| i.playable()).map(|(j, _)| j).collect();
        if playable.is_empty() {
            self.status(tr("No track available to play"));
            return;
        }
        let start = playable[random_index(playable.len())];
        self.prefs.shuffle = true;
        self.send(Command::SetShuffle(true));
        self.with_state(|s| s.set_shuffle(true));
        self.mpris_send(mpris::Update::Shuffle(true));
        self.play_items(&items, start, &view);
    }

    /// Mémorise l'album / la playlist en cours pour la prochaine ouverture.
    fn remember_context(&mut self, ctx: &View) {
        match ctx {
            View::Playlist(id) => self.prefs.last_playlist = Some(*id),
            View::Album(a, al) => self.prefs.last_album = Some(AlbumRef { album_artist: a.clone(), album: al.clone() }),
            _ => {
                let first = self.queue.first().and_then(|i| i.track.clone());
                if let Some(f) = first {
                    let same = self.queue.iter().all(|i| {
                        i.track
                            .as_ref()
                            .map(|t| t.album == f.album && t.album_artist == f.album_artist)
                            .unwrap_or(false)
                    });
                    if same {
                        self.prefs.last_album = Some(AlbumRef { album_artist: f.album_artist, album: f.album });
                    }
                }
            }
        }
        self.save_prefs();
    }

    pub(super) fn toggle_play(&mut self) {
        if self.queue.is_empty() {
            if let Some(i) = self.shown.iter().position(Item::playable) {
                self.play_row(i as i32);
            }
        } else {
            self.send(Command::Toggle);
        }
    }

    pub(super) fn next(&mut self) {
        self.send(Command::Next);
    }

    pub(super) fn previous(&mut self) {
        self.send(Command::Previous);
    }

    pub(super) fn toggle_shuffle(&mut self) {
        self.prefs.shuffle = !self.prefs.shuffle;
        self.send(Command::SetShuffle(self.prefs.shuffle));
        let on = self.prefs.shuffle;
        self.with_state(|s| s.set_shuffle(on));
        self.mpris_send(mpris::Update::Shuffle(on));
        self.save_prefs();
    }

    pub(super) fn cycle_repeat(&mut self) {
        self.prefs.repeat = self.prefs.repeat.cycle();
        self.send(Command::SetRepeat(self.prefs.repeat));
        let r = repeat_index(self.prefs.repeat);
        self.with_state(|s| s.set_repeat(r));
        self.mpris_send(mpris::Update::Repeat(self.prefs.repeat));
        self.save_prefs();
    }

    pub(super) fn seek(&mut self, fraction: f32) {
        if self.duration > 0.0 {
            let secs = (fraction.clamp(0.0, 1.0) * self.duration).max(0.0);
            self.seek_to_ms((secs * 1000.0) as u64);
        }
    }

    /// Déplace la lecture et met tout de suite l'affichage à jour (le moteur n'émet pas de
    /// position en pause).
    pub(super) fn seek_to_ms(&mut self, ms: u64) {
        self.send(Command::Seek(Duration::from_millis(ms)));
        self.with_state(|s| {
            s.set_position(ms as f32 / 1000.0);
            s.set_position_text(fmt_secs(ms / 1000).into());
        });
        self.lyr_position(Duration::from_millis(ms));
        self.mpris_send(mpris::Update::Seeked(ms as i64 * 1000));
        self.save_position();
    }

    pub(super) fn volume_changed(&mut self, v: f32) {
        self.prefs.volume = v.clamp(0.0, 1.0);
        if self.muted && v > 0.0 {
            self.muted = false;
            self.with_state(|s| s.set_muted(false));
        }
        let vol = if self.muted { 0.0 } else { self.prefs.volume };
        self.send(Command::SetVolume(vol));
        let shown = self.prefs.volume;
        self.with_state(|s| s.set_volume(shown));
        self.mpris_send(mpris::Update::Volume(vol as f64));
    }

    pub(super) fn volume_released(&mut self, v: f32) {
        self.volume_changed(v);
        self.save_prefs();
    }

    /// Molette sur le slider de volume : un cran = 5 %.
    pub(super) fn volume_wheel(&mut self, delta: f32) {
        let step = delta / 120.0 * 0.05;
        let v = (self.prefs.volume + step).clamp(0.0, 1.0);
        self.volume_released(v);
    }

    /// Clic sur l'icône de volume : coupe / rétablit le son (le niveau est conservé).
    pub(super) fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        if !self.muted && self.prefs.volume <= 0.0 {
            self.prefs.volume = 0.5;
        }
        let vol = if self.muted { 0.0 } else { self.prefs.volume };
        self.send(Command::SetVolume(vol));
        let (muted, shown) = (self.muted, self.prefs.volume);
        self.with_state(|s| {
            s.set_muted(muted);
            s.set_volume(shown);
        });
        self.mpris_send(mpris::Update::Volume(vol as f64));
    }
}
