//! Dossiers sources et scan de la bibliothèque.

use std::path::Path;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use singalong_core::i18n::tr;
use singalong_core::i18n::trf;
use singalong_core::library::Library;
use singalong_core::prefs::default_music_dir;
use singalong_core::watch;
use slint::ComponentHandle;
use slint::SharedString;
use slint::Weak;

use super::dialog::DIALOG_CONFIRM;
use super::types::Dialog;
use super::with_app;
use super::App;
use crate::{AppState, AppWindow};

/// Calme attendu après un changement de fichiers avant de rescanner.
const QUIET: Duration = Duration::from_secs(2);

#[derive(Default)]
struct ScanTotals {
    added: usize,
    updated: usize,
    missing: usize,
    errors: usize,
}

/// Scan hors du thread de l'interface, sur une connexion à part : l'interface reste fluide
/// (SQLite en mode WAL).
fn scan_dirs(db: &Path, dirs: &[PathBuf], win: &Weak<AppWindow>) -> singalong_core::Result<ScanTotals> {
    let mut lib = Library::open(db)?;
    let mut totals = ScanTotals::default();
    for dir in dirs {
        let win = win.clone();
        let report = lib.scan_with_progress(dir, &mut |n| {
            // Échec ignoré : la fenêtre a été fermée.
            let _ = win.upgrade_in_event_loop(move |w| {
                let status = trf("Scanning… {n} files", &[("n", &n.to_string())]);
                w.global::<AppState>().set_status(status.into());
            });
        })?;
        totals.added += report.added;
        totals.updated += report.updated;
        totals.missing += report.missing;
        totals.errors += report.errors.len();
    }
    Ok(totals)
}

impl App {
    pub(super) fn add_source(&mut self) {
        self.dialog = Dialog::AddSource;
        let suggestion = default_music_dir().map(|p| p.display().to_string()).unwrap_or_default();
        self.show_dialog(
            1,
            &tr("Add a music folder"),
            &tr("The folder is scanned now, then at every launch."),
            &suggestion,
            true,
        );
        self.with_state(|s| s.set_dialog_ok(tr("Add").into()));
    }

    pub(super) fn browse_folder(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().set_title(tr("Choose a music folder")).pick_folder() {
            self.with_state(|s| s.set_dialog_text(dir.display().to_string().into()));
        }
    }

    pub(super) fn rescan_all(&mut self) {
        let dirs = self.source_dirs();
        if dirs.is_empty() {
            self.add_source();
        } else {
            self.start_scan(dirs);
        }
    }

    pub(super) fn rescan_source(&mut self, index: i32) {
        if let Some(dir) = self.prefs.library_dirs.get(index as usize).cloned() {
            self.start_scan(vec![dir]);
        }
    }

    pub(super) fn remove_source(&mut self, index: i32) {
        let i = index as usize;
        if let Some(dir) = self.prefs.library_dirs.get(i).cloned() {
            self.dialog = Dialog::RemoveSource(i);
            let msg = trf(
                "“{name}” will no longer be scanned and its tracks will disappear from the library. Files are not deleted.",
                &[("name", &dir.display().to_string())],
            );
            self.show_dialog(DIALOG_CONFIRM, &tr("Remove this folder?"), &msg, "", false);
            self.with_state(|s| s.set_dialog_ok(tr("Remove").into()));
        }
    }

    pub(super) fn start_scan(&mut self, dirs: Vec<PathBuf>) {
        if dirs.is_empty() {
            return;
        }
        if self.scanning {
            self.pending_scan.extend(dirs);
            return;
        }
        self.scanning = true;
        self.with_state(|s| {
            s.set_scanning(true);
            s.set_status(tr("Scanning…").into());
        });
        let db = self.db_path.clone();
        let win = self.win.clone();
        thread::spawn(move || {
            let result = scan_dirs(&db, &dirs, &win).map_err(|e| e.to_string());
            with_app(move |app| app.scan_finished(result));
        });
    }

    fn scan_finished(&mut self, result: Result<ScanTotals, String>) {
        self.scanning = false;
        self.with_state(|s| {
            s.set_scanning(false);
            s.set_status(SharedString::default());
        });
        match result {
            Ok(t) if t.added + t.updated + t.missing + t.errors > 0 => self.status(trf(
                "Scan finished: {added} added, {updated} updated, {missing} missing, {errors} error(s)",
                &[
                    ("added", &t.added.to_string()),
                    ("updated", &t.updated.to_string()),
                    ("missing", &t.missing.to_string()),
                    ("errors", &t.errors.to_string()),
                ],
            )),
            Ok(_) => {}
            Err(e) => self.status(trf("Scan failed: {e}", &[("e", &e)])),
        }
        // Des images ont pu être ajoutées, renommées ou retirées : surveillance ou rescan.
        self.covers.forget_folders();
        self.refresh_all(false);
        self.request_now_playing_cover();
        let pending = std::mem::take(&mut self.pending_scan);
        self.start_scan(pending.into_iter().collect());
    }

    /// (Re)lance la surveillance des dossiers sources.
    pub(super) fn watch_folders(&mut self) {
        let dirs = self.source_dirs();
        self.pending_scan.retain(|d| dirs.contains(d));
        self.watcher = match watch::watch(&dirs, QUIET, |changed| with_app(move |a| a.start_scan(changed))) {
            Ok((watcher, failed)) => {
                // Un dossier absent (disque débranché) est normal et déjà signalé ailleurs.
                for (dir, e) in failed.iter().filter(|(d, _)| d.is_dir()) {
                    eprintln!("singalong: surveillance de {} impossible : {e}", dir.display());
                    self.status(trf("Cannot watch folder {name}", &[("name", &dir.display().to_string())]));
                }
                Some(watcher)
            }
            Err(e) => {
                eprintln!("singalong: surveillance des dossiers indisponible : {e}");
                None
            }
        };
    }

    pub(super) fn source_dirs(&self) -> Vec<PathBuf> {
        if self.prefs.library_dirs.is_empty() {
            self.lib.track_roots().unwrap_or_default()
        } else {
            self.prefs.library_dirs.clone()
        }
    }
}
