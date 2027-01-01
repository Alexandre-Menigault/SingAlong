//! Playlists persistantes (SQLite). Une playlist référence des chemins de
//! fichiers : elle survit à un rescan, et une entrée absente de la bibliothèque
//! ou du disque est simplement signalée (`track: None` / `available: false`).

use crate::i18n::{tr, trf};
use std::path::PathBuf;

use rusqlite::{params, OptionalExtension};

use crate::error::{Error, Result};
use crate::library::{track_at, Library, Track, COLS};

#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub track_count: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistEntry {
    pub position: usize,
    pub path: PathBuf,
    /// `None` si le fichier n'est plus connu de la bibliothèque.
    pub track: Option<Track>,
}

fn name_error(name: &str, e: rusqlite::Error) -> Error {
    match e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation => {
            Error::Invalid(trf("a playlist “{name}” already exists", &[("name", name)]))
        }
        e => e.into(),
    }
}

fn check_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        Err(Error::Invalid(tr("the playlist name is empty")))
    } else {
        Ok(name)
    }
}

const PL_SELECT: &str =
    "SELECT p.id, p.name, (SELECT COUNT(*) FROM playlist_items WHERE playlist_id = p.id) FROM playlists p";

impl Library {
    pub fn create_playlist(&mut self, name: &str) -> Result<i64> {
        let name = check_name(name)?;
        self.conn.execute("INSERT INTO playlists (name) VALUES (?1)", [name]).map_err(|e| name_error(name, e))?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_playlist(&mut self, id: i64, name: &str) -> Result<()> {
        let name = check_name(name)?;
        let n = self
            .conn
            .execute("UPDATE playlists SET name = ?1 WHERE id = ?2", params![name, id])
            .map_err(|e| name_error(name, e))?;
        if n == 0 {
            return Err(Error::Invalid("playlist introuvable".into()));
        }
        Ok(())
    }

    pub fn delete_playlist(&mut self, id: i64) -> Result<()> {
        self.conn.execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let mut stmt = self.conn.prepare(&format!("{PL_SELECT} ORDER BY p.name COLLATE FOLDED"))?;
        let rows = stmt.query_map([], |r| Ok(Playlist { id: r.get(0)?, name: r.get(1)?, track_count: r.get(2)? }))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Retrouve une playlist par identifiant (si `key` est numérique) ou par nom.
    pub fn find_playlist(&self, key: &str) -> Result<Option<Playlist>> {
        let map = |r: &rusqlite::Row| Ok(Playlist { id: r.get(0)?, name: r.get(1)?, track_count: r.get(2)? });
        if let Ok(id) = key.trim().parse::<i64>() {
            if let Some(p) = self.conn.query_row(&format!("{PL_SELECT} WHERE p.id = ?1"), [id], map).optional()? {
                return Ok(Some(p));
            }
        }
        Ok(self
            .conn
            .query_row(&format!("{PL_SELECT} WHERE p.name = ?1 COLLATE FOLDED"), [key.trim()], map)
            .optional()?)
    }

    pub fn playlist_paths(&self, id: i64) -> Result<Vec<PathBuf>> {
        let mut stmt = self.conn.prepare("SELECT path FROM playlist_items WHERE playlist_id = ?1 ORDER BY position")?;
        let rows = stmt.query_map([id], |r| Ok(PathBuf::from(r.get::<_, String>(0)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn playlist_entries(&self, id: i64) -> Result<Vec<PlaylistEntry>> {
        let cols = COLS.split(", ").map(|c| format!("t.{c}")).collect::<Vec<_>>().join(", ");
        let mut stmt = self.conn.prepare(&format!(
            "SELECT i.position, i.path, {cols} FROM playlist_items i
             LEFT JOIN tracks t ON t.path = i.path
             WHERE i.playlist_id = ?1 ORDER BY i.position"
        ))?;
        let rows = stmt.query_map([id], |r| {
            let track = match r.get::<_, Option<i64>>(2)? {
                Some(_) => Some(track_at(r, 2)?),
                None => None,
            };
            Ok(PlaylistEntry {
                position: r.get::<_, i64>(0)? as usize,
                path: PathBuf::from(r.get::<_, String>(1)?),
                track,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    fn set_items(&mut self, id: i64, paths: &[PathBuf]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM playlist_items WHERE playlist_id = ?1", [id])?;
        {
            let mut ins = tx.prepare("INSERT INTO playlist_items (playlist_id, position, path) VALUES (?1, ?2, ?3)")?;
            for (i, p) in paths.iter().enumerate() {
                let s = p.to_str().ok_or_else(|| Error::BadPath(p.clone()))?;
                ins.execute(params![id, i as i64, s])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn require_playlist(&self, id: i64) -> Result<()> {
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM playlists WHERE id = ?1", [id], |r| r.get(0))?;
        if n == 0 {
            Err(Error::Invalid("playlist introuvable".into()))
        } else {
            Ok(())
        }
    }

    /// Ajoute des pistes à la fin (les doublons sont autorisés).
    pub fn playlist_add(&mut self, id: i64, new: &[PathBuf]) -> Result<()> {
        self.require_playlist(id)?;
        let mut paths = self.playlist_paths(id)?;
        paths.extend_from_slice(new);
        self.set_items(id, &paths)
    }

    pub fn playlist_remove(&mut self, id: i64, position: usize) -> Result<()> {
        let mut paths = self.playlist_paths(id)?;
        if position >= paths.len() {
            return Err(Error::Invalid(trf(
                "position {n} is outside the playlist",
                &[("n", &(position + 1).to_string())],
            )));
        }
        paths.remove(position);
        self.set_items(id, &paths)
    }

    pub fn playlist_move(&mut self, id: i64, from: usize, to: usize) -> Result<()> {
        let mut paths = self.playlist_paths(id)?;
        if from >= paths.len() || to >= paths.len() {
            return Err(Error::Invalid(tr("position outside the playlist")));
        }
        let item = paths.remove(from);
        paths.insert(to, item);
        self.set_items(id, &paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn playlist_lifecycle_and_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("lib.db");
        let id;
        {
            let mut lib = Library::open(&db).unwrap();
            id = lib.create_playlist("  Route  ").unwrap();
            assert!(lib.create_playlist("route").is_err(), "nom en double (casse ignorée)");
            assert!(lib.create_playlist("   ").is_err());
            lib.playlist_add(id, &[p("/a.flac"), p("/b.flac")]).unwrap();
            lib.playlist_add(id, &[p("/c.flac"), p("/a.flac")]).unwrap();
            lib.playlist_move(id, 3, 0).unwrap();
            lib.playlist_remove(id, 2).unwrap();
            assert!(lib.playlist_remove(id, 9).is_err());
        }
        // Réouverture : tout est persisté.
        let mut lib = Library::open(&db).unwrap();
        assert_eq!(lib.playlist_paths(id).unwrap(), vec![p("/a.flac"), p("/a.flac"), p("/c.flac")]);
        let found = lib.find_playlist("ROUTE").unwrap().unwrap();
        assert_eq!((found.id, found.track_count), (id, 3));
        assert_eq!(lib.find_playlist(&id.to_string()).unwrap().unwrap().name, "Route");
        // Entrée inconnue de la bibliothèque -> track None.
        assert!(lib.playlist_entries(id).unwrap().iter().all(|e| e.track.is_none()));
        lib.rename_playlist(id, "Trajet").unwrap();
        lib.delete_playlist(id).unwrap();
        assert!(lib.playlists().unwrap().is_empty());
        assert!(lib.playlist_paths(id).unwrap().is_empty(), "suppression en cascade");
    }
}
