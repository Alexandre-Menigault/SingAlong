//! Analyse ReplayGain de la bibliothèque, dans un thread à part.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use singalong_core::i18n::{tr, trf};
use singalong_core::library::SortKey;
use singalong_core::replaygain_scan::{self, Report};
use singalong_core::tags;
use slint::SharedString;

use super::dialog::DIALOG_CONFIRM;
use super::types::Dialog;
use super::with_app;
use super::App;

pub(super) struct Analysis {
    cancel: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl App {
    /// Bouton des paramètres : demande confirmation, ou arrête l'analyse en cours.
    pub(super) fn analyze_replay_gain(&mut self) {
        if let Some(analysis) = &self.analysis {
            analysis.cancel.store(true, Ordering::Relaxed);
            self.show_analysis_progress(tr("Stopping…"));
            return;
        }
        self.dialog = Dialog::AnalyzeReplayGain;
        self.show_dialog(
            DIALOG_CONFIRM,
            &tr("Analyze the library?"),
            &tr("Missing ReplayGain tags will be written into your audio files. This can take a long time on a large library."),
            "",
            false,
        );
        self.with_state(|s| s.set_dialog_ok(tr("Analyze").into()));
    }

    pub(super) fn start_analysis(&mut self) {
        if self.analysis.is_some() {
            return;
        }
        let tracks = match self.lib.all_tracks(SortKey::Album) {
            Ok(tracks) => tracks,
            Err(e) => return self.status(trf("Analysis failed: {e}", &[("e", &e.to_string())])),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let thread = thread::spawn(move || {
            let report = replaygain_scan::analyze(&tracks, &flag, &|done, total| {
                with_app(move |app| app.analysis_advanced(done, total));
            });
            with_app(move |app| app.analysis_finished(report));
        });
        self.analysis = Some(Analysis { cancel, thread });
        self.with_state(|s| s.set_analyzing(true));
        self.show_analysis_progress(tr("Checking tags…"));
    }

    /// À la fermeture : attend la fin de l'écriture en cours.
    pub(super) fn stop_analysis(&mut self) {
        if let Some(analysis) = self.analysis.take() {
            analysis.cancel.store(true, Ordering::Relaxed);
            let _ = analysis.thread.join();
        }
    }

    fn show_analysis_progress(&self, text: String) {
        self.with_state(|s| s.set_analysis_progress(text.into()));
    }

    fn analysis_advanced(&mut self, done: usize, total: usize) {
        if self.analysis.as_ref().is_some_and(|a| !a.cancel.load(Ordering::Relaxed)) {
            let args = [("done", done.to_string()), ("total", total.to_string())];
            let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
            self.show_analysis_progress(trf("Analyzing… {done}/{total}", &args));
        }
    }

    fn analysis_finished(&mut self, report: Report) {
        self.analysis = None;
        self.with_state(|s| {
            s.set_analyzing(false);
            s.set_analysis_progress(SharedString::default());
        });
        for (path, e) in &report.errors {
            eprintln!("singalong: ReplayGain {} : {e}", path.display());
        }
        let updated = report.updated.to_string();
        self.status(if report.cancelled {
            trf("Analysis stopped: {updated} file(s) updated", &[("updated", &updated)])
        } else {
            trf(
                "Analysis finished: {updated} file(s) updated, {silent} not measurable, {errors} error(s)",
                &[
                    ("updated", &updated),
                    ("silent", &report.unmeasurable.to_string()),
                    ("errors", &report.errors.len().to_string()),
                ],
            )
        });
        if report.updated > 0 {
            self.start_scan(self.source_dirs()); // taille et date des fichiers ont changé
            self.reload_details();
        }
    }

    /// Relit les informations de la piste en cours (valeurs ReplayGain affichées).
    fn reload_details(&self) {
        let Some(path): Option<PathBuf> = self.playing_path.clone() else { return };
        thread::spawn(move || {
            let details = tags::read_details(&path).ok();
            with_app(move |app| app.apply_details(path, details));
        });
    }
}
