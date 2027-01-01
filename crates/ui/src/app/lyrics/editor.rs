//! Paroles : édition du texte, tap-sync et écriture dans le fichier.

use std::path::PathBuf;
use std::thread;

use singalong_core::i18n::{tr, trf};
use singalong_core::lyrics::{self, format_timestamp, BlockTag, Lyrics};
use singalong_core::player::Command;
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString, Timer};

use super::display::tag_label;
use super::session::{SyncError, SyncSession};
use super::LyricsMode;
use crate::app::{with_app, App};
use crate::{AppWindow, EditRow, LyricsWindow};

/// Fenêtre où l'éditeur est affiché.
enum EditorWindow {
    Main(slint::Weak<AppWindow>),
    Detached(slint::Weak<LyricsWindow>),
}

/// Bornes du décalage de saisie réglable dans l'éditeur.
const TAP_OFFSET_RANGE_MS: std::ops::RangeInclusive<i32> = -1500..=500;

impl App {
    pub(super) fn lyr_set_mode(&mut self, mode: LyricsMode) {
        self.lyr.mode = mode;
        self.lyr_apply(|s| {
            s.set_mode(mode as i32);
            s.set_plain_warning(false);
            s.set_error(SharedString::default());
        });
    }

    pub(super) fn lyr_error(&self, msg: &str) {
        self.lyr_apply(|s| s.set_error(msg.into()));
    }

    pub(super) fn lyr_reset_edit(&mut self) {
        self.lyr.session = SyncSession::default();
        self.lyr.edit_path = None;
        self.lyr_online_reset();
        self.lyr_set_mode(LyricsMode::Read);
    }

    pub(in crate::app) fn lyr_edit(&mut self) {
        let Some(path) = self.lyr.path.clone() else { return };
        self.lyr.edit_path = Some(path);
        // Les repères existants sont conservés tant que le texte des lignes ne change pas.
        self.lyr.session = SyncSession::from_lyrics(&self.lyr.lyrics);
        let text = self.lyr.lyrics.plain_text();
        self.lyr_apply(|s| s.set_edit_text(text.as_str().into()));
        self.lyr_set_mode(LyricsMode::Text);
    }

    pub(in crate::app) fn lyr_edit_cancel(&mut self) {
        self.lyr_publish_cancel();
        self.lyr_reset_edit();
    }

    pub(in crate::app) fn lyr_to_sync(&mut self, text: SharedString) {
        if !self.lyr.session.set_text(&text) {
            self.lyr_error(&tr("Write at least one line of lyrics."));
            return;
        }
        self.lyr_set_mode(LyricsMode::Sync);
        self.lyr_push_edit();
    }

    pub(in crate::app) fn lyr_to_text(&mut self) {
        let text = self.lyr.session.text();
        self.lyr_apply(|s| s.set_edit_text(text.as_str().into()));
        self.lyr_set_mode(LyricsMode::Text);
    }

    /// Insère un tag de bloc au-dessus de la ligne du curseur. Slint n'expose pas la position du
    /// curseur : on tape dans l'éditeur (Début, puis le tag), ce qui reste annulable par Ctrl+Z.
    pub(in crate::app) fn lyr_insert_tag(&mut self, tag: SharedString) {
        let window = match (&self.lyr.window, self.win.upgrade()) {
            (Some(w), _) => Some(EditorWindow::Detached(w.as_weak())),
            (None, Some(w)) => Some(EditorWindow::Main(w.as_weak())),
            (None, None) => None,
        };
        let Some(window) = window else { return };
        // Hors de l'emprunt de l'application, une fois le focus rendu à l'éditeur.
        Timer::single_shot(Default::default(), move || {
            let type_text = |w: &slint::Window| {
                for text in [SharedString::from(Key::Home), slint::format!("{tag}\n")] {
                    w.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                    w.dispatch_event(WindowEvent::KeyReleased { text });
                }
            };
            match window {
                EditorWindow::Main(w) => {
                    if let Some(w) = w.upgrade() {
                        type_text(w.window());
                    }
                }
                EditorWindow::Detached(w) => {
                    if let Some(w) = w.upgrade() {
                        type_text(w.window());
                    }
                }
            }
        });
    }

    // ------------------------------------------------------------ tap-sync

    fn lyr_push_edit(&self) {
        let rows: Vec<EditRow> = self
            .lyr
            .session
            .lines
            .iter()
            .map(|l| EditRow {
                text: l.text.trim().into(),
                time_text: l.time.map(format_timestamp).unwrap_or_default().into(),
                marked: l.time.is_some(),
                blank: l.blank(),
                tag: BlockTag::parse(&l.text).map(tag_label).unwrap_or_default(),
                syncable: !l.skipped(),
            })
            .collect();
        self.lyr.edit_rows.set_vec(rows);
        let (marked, total) = self.lyr.session.progress();
        let cursor = self.lyr.session.cursor as i32;
        self.lyr_apply(|s| {
            s.set_edit_total(total as i32);
            s.set_edit_marked(marked as i32);
            s.set_edit_cursor(cursor);
        });
    }

    /// ↓ : pose un repère à l'instant courant sur la ligne ▶ puis passe à la suivante.
    pub(in crate::app) fn lyr_tap_down(&mut self) {
        if self.lyr.mode != LyricsMode::Sync {
            return;
        }
        self.lyr.session.tap(self.lyr.pos_ms, self.prefs.lyrics_tap_offset_ms);
        self.lyr_push_edit();
    }

    /// ↑ : retire le repère de la ligne précédente, revient sur cette ligne et ramène la
    /// lecture au dernier repère restant (ou au début).
    pub(in crate::app) fn lyr_tap_up(&mut self) {
        if self.lyr.mode != LyricsMode::Sync {
            return;
        }
        let Some(back_to) = self.lyr.session.untap() else { return };
        self.seek_to_ms(back_to);
        self.lyr_push_edit();
    }

    /// Bouton lecture d'une ligne : la ligne ▶ y revient et la piste reprend à son repère.
    pub(in crate::app) fn lyr_replay_line(&mut self, row: i32) {
        if self.lyr.mode != LyricsMode::Sync {
            return;
        }
        let Some(time) = usize::try_from(row).ok().and_then(|i| self.lyr.session.jump(i)) else { return };
        // Lecture d'abord : une piste terminée doit être rechargée avant de pouvoir s'y déplacer.
        self.send(Command::Play);
        self.seek_to_ms(time);
        self.lyr_push_edit();
    }

    pub(in crate::app) fn lyr_set_tap_offset(&mut self, ms: i32) {
        let offset = ms.clamp(*TAP_OFFSET_RANGE_MS.start(), *TAP_OFFSET_RANGE_MS.end());
        self.prefs.lyrics_tap_offset_ms = offset;
        self.lyr_apply(|s| s.set_tap_offset(offset));
        self.save_prefs();
    }

    pub(in crate::app) fn lyr_seek_relative(&mut self, ms: i32) {
        let target = self.lyr.pos_ms.saturating_add_signed(ms.into()).min(self.lyr.duration_ms.max(1));
        self.seek_to_ms(target);
    }

    pub(in crate::app) fn lyr_clear_marks(&mut self) {
        self.lyr.session.clear_marks();
        self.lyr_push_edit();
    }

    // ------------------------------------------------------------ enregistrement

    pub(in crate::app) fn lyr_save(&mut self) {
        let Some(path) = self.lyr.edit_path.clone() else { return };
        let lines = match self.lyr.session.finish() {
            Ok(lines) => lines,
            Err(SyncError::Unmarked(n)) => {
                self.lyr_error(&trf("Line {n} has no marker.", &[("n", &n.to_string())]));
                return;
            }
            Err(SyncError::OutOfOrder(n)) => {
                self.lyr_error(&trf(
                    "Markers are out of order at line {n}: redo the synchronisation from there.",
                    &[("n", &n.to_string())],
                ));
                return;
            }
        };
        let header = if self.lyr.lyrics.synced { self.lyr.lyrics.header.clone() } else { Vec::new() };
        let out = Lyrics { header, lines, synced: true };
        self.lyr_begin_save(path, out.to_text());
    }

    /// Enregistrement en texte simple ; s'il ferait perdre des repères, demande d'abord confirmation.
    pub(in crate::app) fn lyr_save_plain(&mut self, text: SharedString) {
        if !self.lyr.lyrics.synced && !self.lyr.session.has_marks() {
            self.lyr_write_plain(text);
            return;
        }
        let unmarked = self.lyr.session.unmarked_in(&text);
        self.lyr_apply(|s| {
            s.set_error(SharedString::default());
            s.set_plain_can_sync(unmarked.is_some());
            s.set_plain_unmarked(unmarked.unwrap_or(0) as i32);
            s.set_plain_warning(true);
        });
    }

    /// Depuis l'alerte : garde la synchronisation et l'enregistre (toutes les lignes sont repérées).
    pub(in crate::app) fn lyr_save_synced(&mut self, text: SharedString) {
        self.lyr_to_sync(text);
        if self.lyr.mode == LyricsMode::Sync {
            self.lyr_save();
        }
    }

    /// Enregistre le texte sans aucun repère.
    pub(in crate::app) fn lyr_write_plain(&mut self, text: SharedString) {
        let Some(path) = self.lyr.edit_path.clone() else { return };
        self.lyr_apply(|s| s.set_plain_warning(false));
        let text = text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_owned();
        if text.is_empty() {
            self.lyr_error(&tr("The text is empty."));
            return;
        }
        self.lyr_begin_save(path, text);
    }

    /// Les fichiers sont d'abord libérés par le moteur audio (réécrire un fichier en cours de
    /// lecture peut le corrompre ou perturber le décodage), puis écrits hors du thread de l'interface.
    pub(super) fn lyr_begin_save(&mut self, path: PathBuf, text: String) {
        self.lyr_apply(|s| {
            s.set_saving(true);
            s.set_error(SharedString::default());
        });
        self.lyr.pending_save = Some((path, text));
        if self.player.is_some() {
            self.send(Command::Release);
        } else {
            self.lyr_on_released();
        }
    }

    pub(in crate::app) fn lyr_on_released(&mut self) {
        let Some((path, text)) = self.lyr.pending_save.take() else { return };
        thread::spawn(move || {
            let result = lyrics::write(&path, &text).map_err(|e| e.to_string());
            with_app(move |app| app.lyr_saved(path, result));
        });
    }

    fn lyr_saved(&mut self, path: PathBuf, result: Result<(), String>) {
        self.lyr_apply(|s| s.set_saving(false));
        // Remet la piste en file (en pause) : la lecture avait été libérée pour l'écriture.
        if let Some(idx) = self.queue.iter().position(|i| i.path == path) {
            let tracks = self.queue.iter().map(|i| i.path.clone()).collect();
            self.send(Command::SetQueue { tracks, start: idx, autoplay: false });
        }
        match result {
            Ok(()) => {
                if let Err(e) = self.lib.refresh_track(&path) {
                    eprintln!("singalong: {e}");
                }
                self.lyr_reset_edit();
                self.status(tr("Lyrics saved to the file"));
                self.refresh_view(false);
            }
            Err(e) => self.lyr_error(&trf("Could not write: {e}", &[("e", &e)])),
        }
    }
}
