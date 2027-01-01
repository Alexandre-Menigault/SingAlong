//! Gestion des playlists.

use std::path::PathBuf;

use singalong_core::i18n::tr;
use singalong_core::i18n::trf;
use singalong_core::playlists::Playlist;

use super::dialog::DIALOG_CONFIRM;
use super::dialog::DIALOG_INPUT;
use super::dialog::DIALOG_PICK_PLAYLIST;
use super::types::Dialog;
use super::types::View;
use super::App;

impl App {
    fn current_playlist(&self) -> Option<Playlist> {
        match self.view {
            View::Playlist(id) => self.playlists.iter().find(|p| p.id == id).cloned(),
            _ => None,
        }
    }

    pub(super) fn add_row(&mut self, index: i32) {
        let Some(item) = self.shown.get(index as usize) else { return };
        self.pick_playlist_for(vec![item.path.clone()]);
    }

    pub(super) fn pick_playlist_for(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.dialog = Dialog::ChoosePlaylist(paths);
        self.show_dialog(DIALOG_PICK_PLAYLIST, &tr("Add to a playlist"), "", "", false);
    }

    /// Retire plusieurs pistes de la playlist affichée.
    pub(super) fn remove_rows(&mut self, rows: &[usize]) {
        let View::Playlist(id) = self.view else { return };
        let mut positions: Vec<usize> = rows.iter().filter_map(|&i| self.shown.get(i)?.pl_pos).collect();
        // de la fin vers le début : les positions restantes ne bougent pas
        positions.sort_unstable_by(|a, b| b.cmp(a));
        for pos in positions {
            if let Err(e) = self.lib.playlist_remove(id, pos) {
                self.status(e.to_string());
                break;
            }
        }
        self.refresh_playlists();
        self.refresh_view(false);
    }

    pub(super) fn remove_row(&mut self, index: i32) {
        let (View::Playlist(id), Some(pos)) =
            (self.view.clone(), self.shown.get(index as usize).and_then(|i| i.pl_pos))
        else {
            return;
        };
        match self.lib.playlist_remove(id, pos) {
            Ok(()) => {
                self.refresh_playlists();
                self.refresh_view(false);
            }
            Err(e) => self.status(e.to_string()),
        }
    }

    /// Glisser-déposer : déplace la piste de la position `from` vers `to` (positions de playlist).
    pub(super) fn reorder_row(&mut self, from: i32, to: i32) {
        let View::Playlist(id) = self.view else { return };
        if from < 0 || to < 0 || from == to {
            return;
        }
        match self.lib.playlist_move(id, from as usize, to as usize) {
            Ok(()) => self.refresh_view(false),
            Err(e) => self.status(e.to_string()),
        }
    }

    pub(super) fn new_playlist(&mut self) {
        self.dialog = Dialog::NewPlaylist { then_add: Vec::new() };
        self.show_dialog(DIALOG_INPUT, &tr("New playlist"), "", "", false);
    }

    pub(super) fn rename_playlist(&mut self) {
        if let Some(pl) = self.current_playlist() {
            self.dialog = Dialog::RenamePlaylist(pl.id);
            self.show_dialog(DIALOG_INPUT, &tr("Rename playlist"), "", &pl.name, false);
        }
    }

    pub(super) fn delete_playlist(&mut self) {
        if let Some(pl) = self.current_playlist() {
            self.dialog = Dialog::DeletePlaylist(pl.id);
            let msg = trf("“{name}” will be deleted. Audio files are not touched.", &[("name", &pl.name)]);
            self.show_dialog(DIALOG_CONFIRM, &tr("Delete playlist?"), &msg, "", false);
            self.with_state(|s| s.set_dialog_ok(tr("Delete").into()));
        }
    }

    pub(super) fn choose_playlist(&mut self, id: i32) {
        if let Dialog::ChoosePlaylist(paths) = std::mem::replace(&mut self.dialog, Dialog::None) {
            let name = self.playlists.iter().find(|p| p.id == id as i64).map(|p| p.name.clone()).unwrap_or_default();
            match self.lib.playlist_add(id as i64, &paths) {
                Ok(()) => self.status(trf("Added to “{name}”", &[("name", &name)])),
                Err(e) => self.status(e.to_string()),
            }
            self.refresh_playlists();
            if self.view == View::Playlist(id as i64) {
                self.refresh_view(false);
            }
        }
        self.hide_dialog();
    }

    pub(super) fn choose_new_playlist(&mut self) {
        if let Dialog::ChoosePlaylist(paths) = std::mem::replace(&mut self.dialog, Dialog::None) {
            self.dialog = Dialog::NewPlaylist { then_add: paths };
            self.show_dialog(DIALOG_INPUT, &tr("New playlist"), "", "", false);
        }
    }
}
