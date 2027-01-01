//! Paroles : affichage synchronisé avec la lecture.

use super::LyricsMode;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use singalong_core::i18n::tr;
use singalong_core::i18n::trf;
use singalong_core::lyrics;
use singalong_core::lyrics::BlockTag;
use singalong_core::lyrics::Lyrics;
use slint::ComponentHandle;
use slint::Image;
use slint::SharedString;

use crate::app::format::fmt_secs;
use crate::app::types::View;
use crate::app::with_app;
use crate::app::App;
use crate::{LyricRow, LyricsState};

/// Libellé affiché à la place du tag brut.
pub(super) fn tag_label(tag: BlockTag) -> SharedString {
    match tag {
        BlockTag::Intro => tr("Intro"),
        BlockTag::Verse => tr("Verse"),
        BlockTag::PreChorus => tr("Pre-chorus"),
        BlockTag::Chorus => tr("Chorus"),
        BlockTag::Hook => tr("Hook"),
        BlockTag::Bridge => tr("Bridge"),
        BlockTag::Instrumental => tr("Instrumental"),
        BlockTag::Outro => tr("Outro"),
    }
    .to_uppercase()
    .into()
}

fn rows_for(lyrics: &Lyrics) -> Vec<LyricRow> {
    lyrics
        .lines
        .iter()
        .map(|l| LyricRow {
            text: l.text.as_str().into(),
            tag: l.tag().map(tag_label).unwrap_or_default(),
            timed: l.time_ms.is_some(),
        })
        .collect()
}

fn set_backdrop(s: &LyricsState<'_>, backdrop: Option<&(Image, bool)>) {
    if let Some((image, dark)) = backdrop {
        s.set_backdrop(image.clone());
        s.set_backdrop_dark(*dark);
    }
    s.set_has_backdrop(backdrop.is_some());
}

impl App {
    /// Applique `f` à l'état des paroles de la fenêtre principale et de la fenêtre détachée.
    pub(in crate::app) fn lyr_apply(&self, f: impl Fn(&LyricsState<'_>)) {
        if let Some(w) = self.win.upgrade() {
            f(&w.global::<LyricsState>());
        }
        if let Some(w) = &self.lyr.window {
            f(&w.global::<LyricsState>());
        }
        if let Some(w) = &self.mini {
            f(&w.global::<LyricsState>());
        }
    }

    /// Recopie tout l'état courant dans un `LyricsState` (création de la fenêtre détachée).
    pub(in crate::app) fn lyr_push_state(&self, s: &LyricsState<'_>) {
        set_backdrop(s, self.lyr.backdrop.as_ref());
        s.set_current(self.lyr.last_current);
        s.set_synced(self.lyr.lyrics.synced);
        s.set_has_lyrics(!self.lyr.lyrics.lines.is_empty());
        s.set_mode(self.lyr.mode as i32);
        s.set_tap_offset(self.prefs.lyrics_tap_offset_ms);
        s.set_detached(self.lyr.window.is_some());
        s.set_fullscreen(self.lyr.fullscreen);
        s.set_has_track(self.lyr.path.is_some());
        s.set_title(self.lyr.title.as_str().into());
        s.set_artist(self.lyr.artist.as_str().into());
        s.set_album(self.lyr.album.as_str().into());
        s.set_playing(self.state == singalong_core::player::PlaybackState::Playing);
        s.set_position(self.lyr.pos_ms as f32 / 1000.0);
        s.set_position_text(fmt_secs(self.lyr.pos_ms / 1000).into());
        s.set_duration(self.lyr.duration_ms as f32 / 1000.0);
        s.set_duration_text(fmt_secs(self.lyr.duration_ms / 1000).into());
    }

    /// Fond des paroles : pochette floutée de la piste en cours, ou rien.
    pub(in crate::app) fn lyr_set_backdrop(&mut self, backdrop: Option<(Image, bool)>) {
        self.lyr_apply(|s| set_backdrop(s, backdrop.as_ref()));
        self.lyr.backdrop = backdrop;
    }

    pub(in crate::app) fn lyr_backdrop_shade(&self) -> f32 {
        self.win.upgrade().map_or(0.0, |w| w.global::<LyricsState>().get_backdrop_shade())
    }

    pub(in crate::app) fn open_lyrics(&mut self) {
        self.clear_search();
        self.view = View::Lyrics;
        self.refresh_all(true);
    }

    pub(in crate::app) fn lyr_track_started(
        &mut self,
        path: PathBuf,
        title: &str,
        artist: &str,
        album: &str,
        dur_ms: u64,
    ) {
        // Une édition en cours est liée à une piste précise : si la piste change, on l'abandonne.
        if self.lyr.mode != LyricsMode::Read && self.lyr.edit_path.as_deref() != Some(path.as_path()) {
            self.lyr_reset_edit();
            self.status(tr("Lyrics editing cancelled: the track changed"));
        }
        self.lyr.path = Some(path.clone());
        self.lyr.title = title.to_owned();
        self.lyr.artist = artist.to_owned();
        self.lyr.album = album.to_owned();
        self.lyr.duration_ms = dur_ms;
        self.lyr.pos_ms = 0;
        self.lyr.last_pos_sec = u64::MAX;
        self.lyr_apply(|s| {
            s.set_has_track(true);
            s.set_title(title.into());
            s.set_artist(artist.into());
            s.set_album(album.into());
            s.set_duration(dur_ms as f32 / 1000.0);
            s.set_duration_text(fmt_secs(dur_ms / 1000).into());
            s.set_position(0.0);
            s.set_position_text("0:00".into());
        });
        thread::spawn(move || {
            let result = lyrics::read(&path).map_err(|e| e.to_string());
            with_app(move |app| app.lyr_loaded(path, result));
        });
    }

    fn lyr_loaded(&mut self, path: PathBuf, result: Result<Option<Lyrics>, String>) {
        if self.lyr.path.as_deref() != Some(path.as_path()) {
            return; // la piste a changé entre-temps
        }
        match result {
            Ok(l) => self.lyr.lyrics = l.unwrap_or_default(),
            Err(e) => {
                self.lyr.lyrics = Lyrics::default();
                self.status(trf("Could not read the lyrics: {e}", &[("e", &e.to_string())]));
            }
        }
        self.lyr.rows.set_vec(rows_for(&self.lyr.lyrics));
        self.lyr.last_current = -1;
        let (synced, has) = (self.lyr.lyrics.synced, !self.lyr.lyrics.lines.is_empty());
        self.lyr_apply(|s| {
            s.set_synced(synced);
            s.set_has_lyrics(has);
            s.set_current(-1);
        });
        self.lyr_update_current();
    }

    /// Met à jour les noms d'artiste et d'album affichés (changement de langue).
    pub(in crate::app) fn lyr_rename(&mut self, artist: &str, album: &str) {
        self.lyr.artist = artist.to_owned();
        self.lyr.album = album.to_owned();
        self.lyr.rows.set_vec(rows_for(&self.lyr.lyrics)); // libellés des tags
        self.lyr_apply(|s| {
            s.set_artist(artist.into());
            s.set_album(album.into());
        });
    }

    pub(in crate::app) fn lyr_position(&mut self, d: Duration) {
        self.lyr.pos_ms = d.as_millis() as u64;
        let secs = d.as_secs();
        let new_sec = secs != self.lyr.last_pos_sec;
        self.lyr.last_pos_sec = secs;
        self.lyr_apply(|s| {
            s.set_position(d.as_secs_f32());
            if new_sec {
                s.set_position_text(fmt_secs(secs).into());
            }
        });
        self.lyr_update_current();
    }

    pub(in crate::app) fn lyr_set_playing(&self, playing: bool) {
        self.lyr_apply(|s| s.set_playing(playing));
    }

    fn lyr_update_current(&mut self) {
        let idx = self.lyr.lyrics.current_index(self.lyr.pos_ms).map(|i| i as i32).unwrap_or(-1);
        if idx != self.lyr.last_current {
            self.lyr.last_current = idx;
            self.lyr_apply(|s| s.set_current(idx));
        }
    }

    pub(in crate::app) fn lyr_line_clicked(&mut self, i: i32) {
        if let Some(Some(t)) = self.lyr.lyrics.lines.get(i as usize).map(|l| l.time_ms) {
            self.seek_to_ms(t);
        }
    }

    /// ↑ ↓ : va à la ligne repérée précédente ou suivante, en sautant les tags sans repère.
    pub(in crate::app) fn lyr_step_line(&mut self, direction: i32) {
        let current = self.lyr.last_current;
        let mut timed = self.lyr.lyrics.lines.iter().enumerate().filter_map(|(i, l)| Some((i as i32, l.time_ms?)));
        let target = if direction > 0 {
            timed.find(|(i, _)| *i > current)
        } else {
            let first = timed.clone().next();
            timed.take_while(|(i, _)| *i < current).last().or(first)
        };
        if let Some((_, time)) = target {
            self.seek_to_ms(time);
        }
    }

    pub(in crate::app) fn lyr_pos_ms(&self) -> u64 {
        self.lyr.pos_ms
    }
}
