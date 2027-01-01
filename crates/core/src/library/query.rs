//! Requêtes de lecture : pistes, artistes, albums, recherche.

use std::path::Path;

use rusqlite::{params_from_iter, OptionalExtension, Row};

use super::row::{row_to_track, COLS};
use super::{fold, AlbumSummary, ArtistSummary, Library, SortKey, Track};
use crate::error::Result;

impl Library {
    // ------------------------------------------------------------ requêtes

    pub fn track_count(&self) -> Result<u64> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get::<_, i64>(0))? as u64)
    }

    pub fn track_by_path(&self, path: &Path) -> Result<Option<Track>> {
        let Some(p) = path.to_str() else { return Ok(None) };
        Ok(self.conn.query_row(&format!("SELECT {COLS} FROM tracks WHERE path = ?1"), [p], row_to_track).optional()?)
    }

    pub fn artists(&self) -> Result<Vec<ArtistSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT album_artist, COUNT(DISTINCT album), COUNT(*) FROM tracks
             GROUP BY album_artist ORDER BY artist_label(album_artist) COLLATE FOLDED",
        )?;
        let rows = stmt
            .query_map([], |r| Ok(ArtistSummary { name: r.get(0)?, album_count: r.get(1)?, track_count: r.get(2)? }))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn albums(&self, album_artist: Option<&str>) -> Result<Vec<AlbumSummary>> {
        let sql = format!(
            "SELECT album_artist, album, MIN(year), COUNT(*) FROM tracks {}
             GROUP BY album_artist, album
             ORDER BY artist_label(album_artist) COLLATE FOLDED, COALESCE(MIN(year),9999), album_label(album) COLLATE FOLDED",
            if album_artist.is_some() { "WHERE album_artist = ?1" } else { "" }
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let map = |r: &Row| {
            Ok(AlbumSummary { album_artist: r.get(0)?, album: r.get(1)?, year: r.get(2)?, track_count: r.get(3)? })
        };
        let rows = match album_artist {
            Some(a) => stmt.query_map([a], map)?.collect::<std::result::Result<Vec<_>, _>>()?,
            None => stmt.query_map([], map)?.collect::<std::result::Result<Vec<_>, _>>()?,
        };
        Ok(rows)
    }

    pub fn tracks_of_album(&self, album_artist: &str, album: &str) -> Result<Vec<Track>> {
        let sql = format!(
            "SELECT {COLS} FROM tracks WHERE album_artist = ?1 AND album = ?2 ORDER BY {}",
            SortKey::TrackNo.order_by()
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([album_artist, album], row_to_track)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// La piste enregistrée pour ce fichier, s'il est dans la bibliothèque.
    pub fn search_path(&self, path: &std::path::Path) -> Option<Track> {
        let sql = format!("SELECT {COLS} FROM tracks WHERE path = ?1");
        self.conn.query_row(&sql, [path.to_str()?], row_to_track).ok()
    }

    pub fn all_tracks(&self, sort: SortKey) -> Result<Vec<Track>> {
        let sql = format!("SELECT {COLS} FROM tracks ORDER BY {}", sort.order_by());
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], row_to_track)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Recherche piste/album/artiste. Chaque mot doit apparaître quelque part
    /// (titre, artiste, artiste de l'album, album) ; insensible à la casse et aux accents.
    pub fn search(&self, query: &str, sort: SortKey) -> Result<Vec<Track>> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(|t| {
                let escaped = fold(t).replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
                format!("%{escaped}%")
            })
            .collect();
        if terms.is_empty() {
            return self.all_tracks(sort);
        }
        let clause = (1..=terms.len())
            .map(|i| {
                format!(
                    "(fold(title) LIKE ?{i} ESCAPE '\\' OR fold(artist_label(artist)) LIKE ?{i} ESCAPE '\\' \
                     OR fold(artist_label(album_artist)) LIKE ?{i} ESCAPE '\\' OR fold(album_label(album)) LIKE ?{i} ESCAPE '\\')"
                )
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let sql = format!("SELECT {COLS} FROM tracks WHERE {clause} ORDER BY {}", sort.order_by());
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(terms.iter()), row_to_track)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}
