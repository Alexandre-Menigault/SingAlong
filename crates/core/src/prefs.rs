//! Préférences utilisateur (JSON dans `~/.config/singalong/preferences.json`).
//! Les playlists, elles, vivent dans la base SQLite.

use crate::i18n::tr;
use crate::library::migrations::{LEGACY_UNKNOWN_ALBUM, LEGACY_UNKNOWN_ARTIST};
use std::fs;
use std::path::{Path, PathBuf};

use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::queue::RepeatMode;
use crate::replaygain::ReplayGainMode;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumRef {
    pub album_artist: String,
    pub album: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)] // un champ absent (ancienne version) prend sa valeur par défaut
pub struct Preferences {
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub last_album: Option<AlbumRef>,
    pub last_playlist: Option<i64>,
    /// Dossiers de musique à rescanner au lancement.
    pub library_dirs: Vec<PathBuf>,
    /// Panneau « lecture en cours » (à droite) déplié ?
    pub right_panel_open: bool,
    /// Décalage appliqué aux repères posés au tap-sync (ms, négatif = repère placé plus tôt,
    /// pour compenser le temps de réaction).
    pub lyrics_tap_offset_ms: i32,
    /// Langue de l'interface : "auto" (système), "en" ou "fr".
    pub language: String,
    /// Normalisation du volume d'après les tags ReplayGain.
    pub replay_gain: ReplayGainMode,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: 1.0,
            shuffle: false,
            repeat: RepeatMode::Off,
            last_album: None,
            last_playlist: None,
            library_dirs: Vec::new(),
            right_panel_open: true,
            lyrics_tap_offset_ms: -150,
            language: "auto".into(),
            replay_gain: ReplayGainMode::Off,
        }
    }
}

/// Dossier « Musique » de l'utilisateur (XDG), s'il existe.
pub fn default_music_dir() -> Option<PathBuf> {
    UserDirs::new().and_then(|d| d.audio_dir().map(Path::to_path_buf)).filter(|p| p.is_dir())
}

impl Preferences {
    pub fn default_path() -> Result<PathBuf> {
        let dirs =
            ProjectDirs::from("", "", "singalong").ok_or_else(|| Error::Audio(tr("configuration folder not found")))?;
        Ok(dirs.config_dir().join("preferences.json"))
    }

    /// Fichier absent -> valeurs par défaut ; fichier invalide -> erreur.
    pub fn load_from(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => {
                let mut p: Preferences = serde_json::from_str(&text)?;
                p.migrate();
                p.volume = if p.volume.is_finite() { p.volume.clamp(0.0, 2.0) } else { 1.0 };
                Ok(p)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Met à jour les valeurs écrites par les versions précédentes (voir la migration de la base).
    fn migrate(&mut self) {
        if let Some(album) = &mut self.last_album {
            if album.album_artist == LEGACY_UNKNOWN_ARTIST {
                album.album_artist.clear();
            }
            if album.album == LEGACY_UNKNOWN_ALBUM {
                album.album.clear();
            }
        }
    }

    /// Ne échoue jamais : un fichier corrompu est mis de côté (`.bak`) et on repart des défauts.
    pub fn load() -> Self {
        let Ok(path) = Self::default_path() else { return Self::default() };
        match Self::load_from(&path) {
            Ok(p) => p,
            Err(_) => {
                let _ = fs::rename(&path, path.with_extension("json.bak"));
                Self::default()
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::default_path()?)
    }

    /// Écriture atomique (fichier temporaire puis renommage).
    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_defaults_and_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/preferences.json");
        assert_eq!(Preferences::load_from(&path).unwrap(), Preferences::default());

        let prefs = Preferences {
            volume: 0.4,
            shuffle: true,
            repeat: RepeatMode::All,
            last_album: Some(AlbumRef { album_artist: "Zoé".into(), album: "Premier".into() }),
            last_playlist: Some(3),
            library_dirs: vec![PathBuf::from("/musique")],
            right_panel_open: false,
            lyrics_tap_offset_ms: -250,
            language: "fr".into(),
            replay_gain: ReplayGainMode::Track,
        };
        prefs.save_to(&path).unwrap();
        assert_eq!(Preferences::load_from(&path).unwrap(), prefs);

        // Ancien fichier incomplet : les champs manquants prennent leur défaut.
        fs::write(&path, r#"{"volume": 0.7}"#).unwrap();
        let p = Preferences::load_from(&path).unwrap();
        assert_eq!((p.volume, p.shuffle, p.repeat), (0.7, false, RepeatMode::Off));

        fs::write(&path, "pas du json").unwrap();
        assert!(Preferences::load_from(&path).is_err());
    }

    #[test]
    fn legacy_unknown_names_are_migrated() {
        let mut p = Preferences {
            last_album: Some(AlbumRef { album_artist: "Artiste inconnu".into(), album: "Album inconnu".into() }),
            ..Preferences::default()
        };
        p.migrate();
        assert_eq!(p.last_album, Some(AlbumRef { album_artist: String::new(), album: String::new() }));
    }
}
