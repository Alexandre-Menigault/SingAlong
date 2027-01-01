//! Sélection de plusieurs pistes dans la liste (l'état vit dans les lignes affichées).

use std::path::PathBuf;

use singalong_core::i18n::tr;
use singalong_core::i18n::trf;
use singalong_core::player::Command;
use slint::Model;

use super::format::plural;
use super::types::Item;
use super::App;

/// Valeurs du mode de `select-row`.
const TOGGLE: i32 = 1; // Ctrl
const RANGE: i32 = 2; // Maj
const ADD_RANGE: i32 = 3; // Ctrl + Maj

/// Applique un clic sur la ligne `index` à la sélection. Retourne la nouvelle ancre (origine
/// des plages).
fn apply(selected: &mut [bool], anchor: Option<usize>, index: usize, mode: i32) -> Option<usize> {
    if index >= selected.len() {
        return anchor;
    }
    let anchor = anchor.filter(|&a| a < selected.len());
    match mode {
        TOGGLE => {
            selected[index] = !selected[index];
            Some(index)
        }
        RANGE | ADD_RANGE => {
            let from = anchor.unwrap_or(index);
            if mode == RANGE {
                selected.fill(false);
            }
            selected[from.min(index)..=from.max(index)].fill(true);
            Some(from)
        }
        _ => {
            selected.fill(false);
            selected[index] = true;
            Some(index)
        }
    }
}

impl App {
    fn selection(&self) -> Vec<bool> {
        self.rows_model.iter().map(|r| r.selected).collect()
    }

    fn set_selection(&mut self, selected: &[bool]) {
        for (i, &on) in selected.iter().enumerate() {
            if let Some(mut row) = self.rows_model.row_data(i) {
                if row.selected != on {
                    row.selected = on;
                    self.rows_model.set_row_data(i, row);
                }
            }
        }
        let count = selected.iter().filter(|s| **s).count() as i32;
        self.with_state(|s| s.set_selected_count(count));
    }

    pub(super) fn select_row(&mut self, index: i32, mode: i32) {
        let Ok(index) = usize::try_from(index) else { return };
        let mut selected = self.selection();
        self.select_anchor = apply(&mut selected, self.select_anchor, index, mode);
        self.set_selection(&selected);
    }

    pub(super) fn select_all(&mut self) {
        let all = vec![true; self.rows_model.row_count()];
        self.set_selection(&all);
    }

    /// Lignes sélectionnées, dans l'ordre affiché ; à défaut la ligne `fallback`.
    fn selected_rows(&self, fallback: i32) -> Vec<usize> {
        let rows: Vec<usize> = self.selection().iter().enumerate().filter(|(_, s)| **s).map(|(i, _)| i).collect();
        if rows.is_empty() {
            usize::try_from(fallback).into_iter().collect()
        } else {
            rows
        }
    }

    pub(super) fn selected_paths(&self, fallback: i32) -> Vec<PathBuf> {
        self.selected_rows(fallback).iter().filter_map(|&i| self.shown.get(i)).map(|i| i.path.clone()).collect()
    }

    /// « Ajouter à la file d'attente » (les pistes indisponibles sont écartées).
    pub(super) fn queue_selected(&mut self, fallback: i32) {
        let items: Vec<Item> = self
            .selected_rows(fallback)
            .iter()
            .filter_map(|&i| self.shown.get(i))
            .filter(|i| i.playable())
            .cloned()
            .collect();
        if items.is_empty() {
            self.status(tr("No track available to play"));
            return;
        }
        let paths = items.iter().map(|i| i.path.clone()).collect();
        let added = plural(items.len(), "track", "tracks");
        self.queue.extend(items);
        self.send(Command::Enqueue(paths));
        self.status(trf("Added to the queue: {n}", &[("n", &added)]));
    }

    pub(super) fn playlist_selected(&mut self, fallback: i32) {
        let paths = self.selected_paths(fallback);
        self.pick_playlist_for(paths);
    }

    pub(super) fn remove_selected(&mut self, fallback: i32) {
        let rows = self.selected_rows(fallback);
        self.remove_rows(&rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picked(s: &[bool]) -> Vec<usize> {
        s.iter().enumerate().filter(|(_, s)| **s).map(|(i, _)| i).collect()
    }

    #[test]
    fn click_ctrl_and_shift() {
        let mut s = vec![false; 8];
        let a = apply(&mut s, None, 2, 0);
        assert_eq!(picked(&s), [2]);
        let a = apply(&mut s, a, 4, RANGE);
        assert_eq!(picked(&s), [2, 3, 4]);
        // la plage repart de la même ancre
        let a = apply(&mut s, a, 0, RANGE);
        assert_eq!(picked(&s), [0, 1, 2]);
        let a = apply(&mut s, a, 6, TOGGLE);
        assert_eq!(picked(&s), [0, 1, 2, 6]);
        let a = apply(&mut s, a, 7, ADD_RANGE);
        assert_eq!(picked(&s), [0, 1, 2, 6, 7]);
        let a = apply(&mut s, a, 1, TOGGLE);
        assert_eq!(picked(&s), [0, 2, 6, 7]);
        apply(&mut s, a, 3, 0);
        assert_eq!(picked(&s), [3]);
        // ancre ou ligne hors de la liste
        assert_eq!(apply(&mut s, Some(20), 5, RANGE), Some(5));
        assert_eq!(picked(&s), [5]);
        apply(&mut s, None, 99, 0);
        assert_eq!(picked(&s), [5]);
    }
}
