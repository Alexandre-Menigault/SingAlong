//! Favoris et historique d'écoute.

use std::path::PathBuf;

use slint::Model;

use super::types::View;
use super::App;

impl App {
    /// Cœur d'une ligne : bascule cette piste seule.
    pub(super) fn toggle_favorite(&mut self, row: i32) {
        let Some(item) = usize::try_from(row).ok().and_then(|i| self.shown.get(i)) else { return };
        let on = !self.favorites.contains(&item.path);
        let paths = vec![item.path.clone()];
        self.set_favorites(paths, on);
    }

    /// Menu et clavier : applique à toute la sélection.
    pub(super) fn favorite_selected(&mut self, fallback: i32, on: bool) {
        let paths = self.selected_paths(fallback);
        self.set_favorites(paths, on);
    }

    fn set_favorites(&mut self, paths: Vec<PathBuf>, on: bool) {
        if paths.is_empty() {
            return;
        }
        if let Err(e) = self.lib.set_favorite(&paths, on) {
            self.status(e.to_string());
            return;
        }
        for p in paths {
            if on {
                self.favorites.insert(p);
            } else {
                self.favorites.remove(&p);
            }
        }
        self.refresh_nav();
        if self.view == View::Favorites {
            self.refresh_view(false);
            return;
        }
        for (i, item) in self.shown.iter().enumerate() {
            if let Some(mut row) = self.rows_model.row_data(i) {
                let favorite = self.favorites.contains(&item.path);
                if row.favorite != favorite {
                    row.favorite = favorite;
                    self.rows_model.set_row_data(i, row);
                }
            }
        }
    }

    /// La piste en cours vient d'être assez écoutée.
    pub(super) fn count_play(&mut self) {
        let Some(path) = self.playing_path.clone() else { return };
        if let Err(e) = self.lib.record_play(&path) {
            self.status(e.to_string());
        } else if matches!(self.view, View::MostPlayed | View::Recent) {
            self.refresh_view(false);
        }
    }
}
