//! Paroles : publication sur LRCLIB des paroles du fichier, quand il n'en a aucune.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

use singalong_core::i18n::{tr, trf};
use singalong_core::lrclib::{self, Submission};
use singalong_core::tags;

use super::LyricsMode;
use crate::app::format::fmt_secs;
use crate::app::{with_app, App};

#[derive(Default)]
pub(super) struct Publish {
    /// Ce qui a été montré à l'utilisateur, prêt à partir.
    ready: Option<Submission>,
    /// Envoi en cours (il survit à un changement de piste) ; vrai = annulé.
    sending: Option<Arc<AtomicBool>>,
}

impl App {
    /// Montre ce qui partirait et vérifie que LRCLIB n'a encore rien.
    pub(in crate::app) fn lyr_publish_open(&mut self) {
        let Some(path) = self.lyr.path.clone() else { return };
        self.lyr.edit_path = Some(path.clone());
        self.lyr_online_reset();
        self.lyr.publish.ready = None;
        self.lyr_apply(|s| {
            s.set_publish_ready(false);
            s.set_publish_info("".into());
            s.set_online_preview("".into());
        });
        self.lyr_set_mode(LyricsMode::Publish);

        // Les tags du fichier, pas les libellés de remplacement de la bibliothèque.
        let meta = tags::read_meta(&path).unwrap_or_default();
        let (Some(title), Some(artist), Some(album)) = (meta.title, meta.artist, meta.album) else {
            return self.lyr_online_message(tr("Publishing needs the title, artist and album tags."));
        };
        // LRCLIB ne connaît pas les tags de blocs.
        let lyrics = self.lyr.lyrics.without_tags();
        if lyrics.lines.is_empty() {
            return self.lyr_online_message(tr("This file has no lyrics to publish."));
        }
        let submission = Submission {
            track_name: title,
            artist_name: artist,
            album_name: album,
            duration: (meta.duration_ms + 500) / 1000,
            plain_lyrics: lyrics.plain_text(),
            synced_lyrics: if lyrics.synced { lyrics.to_text() } else { String::new() },
        };
        let kind = if lyrics.synced { tr("synchronised") } else { tr("plain text") };
        let info = format!(
            "{} · {} · {} · {} · {kind}",
            submission.track_name,
            submission.artist_name,
            submission.album_name,
            fmt_secs(submission.duration)
        );
        let preview = if lyrics.synced { &submission.synced_lyrics } else { &submission.plain_lyrics };
        self.lyr_apply(|s| {
            s.set_publish_info(info.as_str().into());
            s.set_online_preview(preview.as_str().into());
            s.set_online_busy(true);
        });
        self.lyr_online_message(tr("Checking lrclib.net…"));
        let generation = self.lyr.online.generation;
        thread::spawn(move || {
            let result = lrclib::already_published(lrclib::BASE_URL, &submission);
            with_app(move |app| app.lyr_publish_checked(generation, submission, result));
        });
    }

    fn lyr_publish_checked(&mut self, generation: u64, submission: Submission, result: Result<bool, String>) {
        if generation != self.lyr.online.generation {
            return;
        }
        self.lyr_apply(|s| s.set_online_busy(false));
        let message = match result {
            Ok(false) if self.lyr.publish.sending.is_some() => tr("Another publication is still in progress."),
            Ok(false) => {
                self.lyr.publish.ready = Some(submission);
                self.lyr_apply(|s| s.set_publish_ready(true));
                tr("LRCLIB has no lyrics for this track yet.")
            }
            Ok(true) => tr("LRCLIB already has lyrics for this track: nothing to publish."),
            Err(e) => trf("Search failed: {e}", &[("e", &e)]),
        };
        self.lyr_online_message(message);
    }

    /// Confirmation : envoi en arrière-plan.
    pub(in crate::app) fn lyr_publish_send(&mut self) {
        let Some(submission) = self.lyr.publish.ready.take() else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        self.lyr.publish.sending = Some(cancel.clone());
        self.lyr_apply(|s| {
            s.set_publish_ready(false);
            s.set_online_busy(true);
        });
        self.lyr_online_message(tr("Publishing… this can take a few seconds."));
        let generation = self.lyr.online.generation;
        thread::spawn(move || {
            let result = lrclib::publish(lrclib::BASE_URL, &submission, &cancel);
            with_app(move |app| app.lyr_publish_done(generation, result));
        });
    }

    fn lyr_publish_done(&mut self, generation: u64, result: Result<bool, String>) {
        self.lyr.publish.sending = None;
        let message = match result {
            Ok(true) => tr("Lyrics published on LRCLIB"),
            Ok(false) => tr("Publication cancelled"),
            Err(e) => trf("Publication failed: {e}", &[("e", &e)]),
        };
        if generation == self.lyr.online.generation {
            self.lyr_apply(|s| s.set_online_busy(false));
            self.lyr_online_message(message.clone());
        }
        self.status(message);
    }

    /// Bouton « Annuler » : sans effet si la requête d'envoi est déjà partie.
    pub(super) fn lyr_publish_cancel(&mut self) {
        if let (true, Some(cancel)) = (self.lyr.mode == LyricsMode::Publish, &self.lyr.publish.sending) {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}
