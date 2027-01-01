//! Paramètres : langue et disposition.

use singalong_core::i18n;
use singalong_core::player::Command;
use singalong_core::replaygain::ReplayGainMode;
use slint::SharedString;

use super::rows::details_rows;
use super::types::View;
use super::App;
use crate::mpris;

/// Applique la langue (réglage "auto" | "en" | "fr") au code Rust et aux textes Slint.
pub(super) fn set_language(setting: &str) {
    let l = i18n::resolve(setting);
    i18n::set_lang(l);
    let _ = slint::select_bundled_translation(l.code());
}

impl App {
    pub(super) fn toggle_right_panel(&mut self) {
        self.prefs.right_panel_open = !self.prefs.right_panel_open;
        let open = self.prefs.right_panel_open;
        self.with_state(|s| s.set_right_panel_open(open));
        self.save_prefs();
    }

    pub(super) fn open_settings(&mut self) {
        self.clear_search();
        self.view = View::Settings;
        self.push_language_state();
        self.refresh_all(true);
    }

    /// Retraduit « artiste / album inconnu » pour la piste en cours (lecteur, paroles, MPRIS).
    fn refresh_now_playing_names(&mut self) {
        let playing = self.queue.iter().find(|i| Some(&i.path) == self.playing_path.as_ref());
        let Some(track) = playing.and_then(|i| i.track.as_ref()) else { return };
        let (artist, album) = (track.artist_label(), track.album_label());
        self.with_state(|s| {
            s.set_np_artist(artist.as_str().into());
            s.set_np_album(album.as_str().into());
        });
        self.lyr_rename(&artist, &album);
        if let Some(meta) = &mut self.np_meta {
            meta.artist = artist;
            meta.album = album;
            let meta = meta.clone();
            self.mpris_send(mpris::Update::Track(meta));
        }
    }

    /// Reflète le réglage de langue et la langue détectée dans l'état Slint.
    fn push_language_state(&self) {
        let setting = self.prefs.language.clone();
        let detected = i18n::detect_system().native_name().to_owned();
        self.with_state(|s| {
            s.set_language(setting.as_str().into());
            s.set_system_language(detected.as_str().into());
        });
    }

    /// Choix de langue : "auto", "en" ou "fr" — enregistré dans les préférences et appliqué à chaud.
    pub(super) fn replay_gain_selected(&mut self, setting: SharedString) {
        let mode = match setting.as_str() {
            "track" => ReplayGainMode::Track,
            "album" => ReplayGainMode::Album,
            _ => ReplayGainMode::Off,
        };
        self.prefs.replay_gain = mode;
        self.save_prefs();
        self.send(Command::SetReplayGain(mode));
        self.push_replay_gain_state();
    }

    pub(super) fn push_replay_gain_state(&self) {
        let setting = match self.prefs.replay_gain {
            ReplayGainMode::Off => "off",
            ReplayGainMode::Track => "track",
            ReplayGainMode::Album => "album",
        };
        self.with_state(|s| s.set_replay_gain(setting.into()));
    }

    pub(super) fn language_selected(&mut self, setting: SharedString) {
        let setting = match setting.as_str() {
            "en" | "fr" => setting.to_string(),
            _ => "auto".to_owned(),
        };
        if setting == self.prefs.language {
            return;
        }
        self.prefs.language = setting;
        self.save_prefs();
        set_language(&self.prefs.language);
        self.push_language_state();
        self.refresh_all(false);
        self.refresh_queue_panel();
        self.refresh_now_playing_names();
        if let Some((path, details)) = self.np_details.clone() {
            self.details_model.set_vec(details_rows(&details, &path));
        }
    }
}
