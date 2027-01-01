//! Paroles : recherche en ligne (LRCLIB), seulement à la demande.

use std::rc::Rc;
use std::thread;

use singalong_core::i18n::{tr, trf};
use singalong_core::lrclib::{self, OnlineLyrics};
use singalong_core::lyrics::Lyrics;
use slint::{SharedString, VecModel};

use super::LyricsMode;
use crate::app::format::fmt_secs;
use crate::app::{with_app, App};
use crate::OnlineRow;

#[derive(Default)]
pub(super) struct Online {
    /// Numéro de la demande en cours : les réponses dépassées sont ignorées.
    pub(super) generation: u64,
    results: Vec<OnlineLyrics>,
    picked: Option<usize>,
    pub(super) rows: Rc<VecModel<OnlineRow>>,
}

impl App {
    pub(super) fn lyr_online_reset(&mut self) {
        self.lyr.online.generation += 1;
        self.lyr.online.results.clear();
        self.lyr.online.picked = None;
        self.lyr.online.rows.set_vec(Vec::new());
        self.lyr_apply(|s| {
            s.set_online_busy(false);
            s.set_online_message(SharedString::default());
            s.set_online_picked(-1);
        });
    }

    /// Ouvre le formulaire, prérempli ; rien n'est encore envoyé.
    pub(in crate::app) fn lyr_online_open(&mut self) {
        let Some(path) = self.lyr.path.clone() else { return };
        self.lyr.edit_path = Some(path.clone());
        self.lyr_online_reset();
        let (title, known_artist) = match self.lib.search_path(&path) {
            Some(t) => (t.title, !t.artist.is_empty()),
            None => (self.lyr.title.clone(), false),
        };
        let artist = if known_artist { self.lyr.artist.clone() } else { String::new() };
        self.lyr_apply(|s| {
            s.set_online_title(title.as_str().into());
            s.set_online_artist(artist.as_str().into());
        });
        self.lyr_set_mode(LyricsMode::Online);
    }

    pub(in crate::app) fn lyr_online_search(&mut self, title: SharedString, artist: SharedString) {
        let (title, artist) = (title.trim().to_owned(), artist.trim().to_owned());
        self.lyr_online_reset();
        if title.is_empty() {
            self.lyr_online_message(tr("Enter a title."));
            return;
        }
        let (generation, duration) = (self.lyr.online.generation, self.lyr.duration_ms);
        self.lyr_apply(|s| s.set_online_busy(true));
        self.lyr_online_message(tr("Searching…"));
        thread::spawn(move || {
            let result = lrclib::search(lrclib::BASE_URL, &title, &artist, duration);
            with_app(move |app| app.lyr_online_found(generation, result));
        });
    }

    pub(super) fn lyr_online_message(&self, message: String) {
        self.lyr_apply(|s| s.set_online_message(message.as_str().into()));
    }

    fn lyr_online_found(&mut self, generation: u64, result: Result<Vec<OnlineLyrics>, String>) {
        if generation != self.lyr.online.generation {
            return;
        }
        self.lyr_apply(|s| s.set_online_busy(false));
        let results = match result {
            Ok(r) => r,
            Err(e) => return self.lyr_online_message(trf("Search failed: {e}", &[("e", &e)])),
        };
        let rows: Vec<OnlineRow> = results
            .iter()
            .map(|r| {
                let mut detail = vec![r.artist.clone(), r.album.clone()];
                if r.duration_s > 0 {
                    detail.push(fmt_secs(r.duration_s));
                }
                detail.retain(|d| !d.is_empty());
                OnlineRow {
                    title: r.title.as_str().into(),
                    detail: detail.join(" · ").into(),
                    kind: if r.synced { tr("synchronised") } else { tr("plain text") }.into(),
                }
            })
            .collect();
        self.lyr_online_message(if rows.is_empty() { tr("No lyrics found.") } else { String::new() });
        self.lyr.online.rows.set_vec(rows);
        self.lyr.online.results = results;
    }

    /// Aperçu d'une proposition (`-1` : retour à la liste).
    pub(in crate::app) fn lyr_online_pick(&mut self, index: i32) {
        let picked = usize::try_from(index).ok().filter(|i| *i < self.lyr.online.results.len());
        self.lyr.online.picked = picked;
        let preview = picked.map(|i| Lyrics::parse(&self.lyr.online.results[i].text).plain_text()).unwrap_or_default();
        self.lyr_apply(|s| {
            s.set_online_preview(preview.as_str().into());
            s.set_online_picked(picked.map_or(-1, |i| i as i32));
        });
    }

    /// Enregistre la proposition affichée dans le fichier.
    pub(in crate::app) fn lyr_online_apply(&mut self) {
        let Some(found) = self.lyr.online.picked.and_then(|i| self.lyr.online.results.get(i)) else { return };
        let text = Lyrics::parse(&found.text).to_text();
        let Some(path) = self.lyr.edit_path.clone() else { return };
        self.lyr_begin_save(path, text);
    }
}
