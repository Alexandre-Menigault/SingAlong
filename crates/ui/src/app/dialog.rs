//! Boîte de dialogue modale.

use std::path::PathBuf;

use singalong_core::i18n::trf;
use singalong_core::library::SortKey;
use slint::SharedString;

use super::types::Dialog;
use super::types::View;
use super::App;

/// Valeurs de la propriété Slint `dialog-kind` (0 = fermée).
pub(super) const DIALOG_INPUT: i32 = 1;
pub(super) const DIALOG_CONFIRM: i32 = 2;
pub(super) const DIALOG_PICK_PLAYLIST: i32 = 3;

fn expand_home(s: &str) -> PathBuf {
    if let Some(rest) = s.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(s)
}

impl App {
    pub(super) fn show_dialog(&self, kind: i32, title: &str, message: &str, text: &str, browse: bool) {
        self.with_state(|s| {
            s.set_dialog_title(title.into());
            s.set_dialog_message(message.into());
            s.set_dialog_text(text.into());
            s.set_dialog_error("".into());
            s.set_dialog_browse(browse);
            s.set_dialog_ok("OK".into());
            s.set_dialog_kind(kind);
        });
    }

    pub(super) fn hide_dialog(&mut self) {
        self.dialog = Dialog::None;
        self.with_state(|s| s.set_dialog_kind(0));
    }

    fn dialog_error(&self, msg: impl Into<String>) {
        let msg: String = msg.into();
        self.with_state(|s| s.set_dialog_error(msg.as_str().into()));
    }

    pub(super) fn dialog_cancelled(&mut self) {
        self.hide_dialog();
    }

    pub(super) fn dialog_accepted(&mut self, text: SharedString) {
        let text = text.trim().to_owned();
        match std::mem::replace(&mut self.dialog, Dialog::None) {
            Dialog::NewPlaylist { then_add } => match self.lib.create_playlist(&text) {
                Ok(id) => {
                    if !then_add.is_empty() {
                        let _ = self.lib.playlist_add(id, &then_add);
                        self.status(trf("Added to “{name}”", &[("name", &text)]));
                    } else {
                        self.clear_search();
                        self.view = View::Playlist(id);
                    }
                    self.refresh_all(true);
                    self.hide_dialog();
                }
                Err(e) => {
                    self.dialog = Dialog::NewPlaylist { then_add };
                    self.dialog_error(e.to_string());
                }
            },
            Dialog::RenamePlaylist(id) => match self.lib.rename_playlist(id, &text) {
                Ok(()) => {
                    self.refresh_all(false);
                    self.hide_dialog();
                }
                Err(e) => {
                    self.dialog = Dialog::RenamePlaylist(id);
                    self.dialog_error(e.to_string());
                }
            },
            Dialog::DeletePlaylist(id) => {
                match self.lib.delete_playlist(id) {
                    Ok(()) => {
                        self.view = View::All;
                        self.sort = SortKey::Artist;
                        self.refresh_all(true);
                    }
                    Err(e) => self.status(e.to_string()),
                }
                self.hide_dialog();
            }
            Dialog::AddSource => {
                let path = expand_home(&text);
                if !path.is_dir() {
                    self.dialog = Dialog::AddSource;
                    self.dialog_error(trf(
                        "“{name}” is not an existing folder",
                        &[("name", &path.display().to_string())],
                    ));
                    return;
                }
                let path = std::path::absolute(&path).unwrap_or(path);
                if !self.prefs.library_dirs.contains(&path) {
                    self.prefs.library_dirs.push(path.clone());
                    self.save_prefs();
                }
                self.hide_dialog();
                self.refresh_view(false);
                self.watch_folders();
                self.start_scan(vec![path]);
            }
            Dialog::RemoveSource(i) => {
                if i < self.prefs.library_dirs.len() {
                    let dir = self.prefs.library_dirs.remove(i);
                    self.save_prefs();
                    self.watch_folders();
                    match self.lib.remove_tracks_under(&dir) {
                        Ok(n) => self.status(trf(
                            "Folder removed ({n} tracks removed from the library)",
                            &[("n", &n.to_string())],
                        )),
                        Err(e) => self.status(e.to_string()),
                    }
                }
                self.hide_dialog();
                self.refresh_all(false);
            }
            Dialog::AnalyzeReplayGain => {
                self.hide_dialog();
                self.start_analysis();
            }
            Dialog::ChoosePlaylist(_) | Dialog::None => self.hide_dialog(),
        }
    }
}
