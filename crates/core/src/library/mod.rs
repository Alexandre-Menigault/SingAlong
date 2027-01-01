//! Bibliothèque : cache SQLite des pistes (artiste -> album -> piste) avec leur
//! chemin d'accès. Le scan est incrémental (mtime + taille) et les fichiers
//! disparus sont marqués « indisponibles » au lieu d'être supprimés.

mod labels;
mod listening;
mod lyrics_index;
pub(crate) mod migrations;
mod model;
mod query;
mod row;
mod scan;
#[cfg(test)]
mod tests;

use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use rusqlite::functions::FunctionFlags;
use rusqlite::Connection;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

pub use labels::{album_label, artist_label};
pub use listening::PlayCounter;
pub use model::{AlbumSummary, ArtistSummary, ScanReport, SortKey, Track};
pub(crate) use row::{track_at, COLS};

use crate::error::{Error, Result};
use crate::i18n::tr;

/// Minuscules + sans accents, pour tri et recherche insensibles à la casse/aux accents.
pub fn fold(s: &str) -> String {
    s.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

pub struct Library {
    pub(crate) conn: Connection,
}

impl Library {
    /// Emplacement par défaut : `~/.local/share/singalong/library.db` (XDG).
    pub fn default_path() -> Result<PathBuf> {
        let dirs = ProjectDirs::from("", "", "singalong").ok_or_else(|| Error::Audio(tr("data folder not found")))?;
        Ok(dirs.data_dir().join("library.db"))
    }

    pub fn open_default() -> Result<Self> {
        Self::open(&Self::default_path()?)
    }

    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.create_collation("FOLDED", |a, b| fold(a).cmp(&fold(b)))?;
        conn.create_scalar_function(
            "fold",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| Ok(fold(&ctx.get::<String>(0)?)),
        )?;
        // Libellés affichés, pour que tri et recherche suivent ce que voit l'utilisateur.
        register_text_function(&conn, "artist_label", artist_label)?;
        register_text_function(&conn, "album_label", album_label)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS playlists (
                 id   INTEGER PRIMARY KEY,
                 name TEXT NOT NULL UNIQUE COLLATE FOLDED
             );
             CREATE TABLE IF NOT EXISTS playlist_items (
                 playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                 position    INTEGER NOT NULL,
                 path        TEXT NOT NULL,
                 PRIMARY KEY (playlist_id, position)
             );
             CREATE TABLE IF NOT EXISTS tracks (
                 id           INTEGER PRIMARY KEY,
                 path         TEXT NOT NULL UNIQUE,
                 mtime        INTEGER NOT NULL,
                 size         INTEGER NOT NULL,
                 title        TEXT NOT NULL,
                 artist       TEXT NOT NULL,
                 album_artist TEXT NOT NULL,
                 album        TEXT NOT NULL,
                 track_no     INTEGER,
                 disc_no      INTEGER,
                 year         INTEGER,
                 duration_ms  INTEGER NOT NULL,
                 has_cover    INTEGER NOT NULL DEFAULT 0,
                 has_lyrics   INTEGER NOT NULL DEFAULT 0,
                 available    INTEGER NOT NULL DEFAULT 1
             );
             CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks (album_artist, album);
             CREATE TABLE IF NOT EXISTS favorites (path TEXT PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS plays (
                 path        TEXT PRIMARY KEY,
                 count       INTEGER NOT NULL,
                 last_played INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS track_lyrics (
                 path   TEXT PRIMARY KEY,
                 text   TEXT NOT NULL,
                 folded TEXT NOT NULL
             );",
        )?;
        migrations::migrate(&mut conn)?;
        Ok(Self { conn })
    }
}

/// Fonction SQL texte -> texte. Non déterministe : le résultat dépend de la langue.
fn register_text_function(conn: &Connection, name: &str, f: fn(&str) -> String) -> rusqlite::Result<()> {
    conn.create_scalar_function(name, 1, FunctionFlags::SQLITE_UTF8, move |ctx| Ok(f(&ctx.get::<String>(0)?)))
}
