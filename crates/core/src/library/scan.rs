//! Scan des dossiers et disponibilité des fichiers.

use std::collections::{BTreeSet, HashSet};
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rusqlite::{params, OptionalExtension, Transaction};
use walkdir::WalkDir;

use super::{lyrics_index, Library, ScanReport};
use crate::error::{Error, Result};
use crate::tags::{self, TrackMeta};

impl Library {
    // ---------------------------------------------------------------- scan

    /// Scan incrémental d'un dossier : n'ouvre que les fichiers nouveaux ou modifiés.
    pub fn scan(&mut self, root: &Path) -> Result<ScanReport> {
        self.scan_with_progress(root, &mut |_| {})
    }

    /// Comme `scan`, en appelant `progress(nombre_de_fichiers_audio_vus)` tous les 25 fichiers.
    pub fn scan_with_progress(&mut self, root: &Path, progress: &mut dyn FnMut(usize)) -> Result<ScanReport> {
        let mut report = ScanReport::default();
        let mut processed = 0usize;
        let mut seen: HashSet<String> = HashSet::new();
        let tx = self.conn.transaction()?;

        for entry in WalkDir::new(root).follow_links(true).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            if !entry.file_type().is_file() || !tags::is_audio_file(path) {
                continue;
            }
            let Some(path_str) = path.to_str() else {
                report.errors.push((path.to_owned(), "chemin non UTF-8".into()));
                continue;
            };
            seen.insert(path_str.to_owned());
            processed += 1;
            if processed.is_multiple_of(25) {
                progress(processed);
            }

            let md = match entry.metadata() {
                Ok(md) => md,
                Err(e) => {
                    report.errors.push((path.to_owned(), e.to_string()));
                    continue;
                }
            };
            let mtime = modified_secs(&md);
            let size = md.len() as i64;

            let existing: Option<(i64, i64, bool)> = tx
                .query_row("SELECT mtime, size, available FROM tracks WHERE path = ?1", [path_str], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .optional()?;

            if let Some((m, s, avail)) = existing {
                if m == mtime && s == size {
                    if !avail {
                        tx.execute("UPDATE tracks SET available = 1 WHERE path = ?1", [path_str])?;
                    }
                    report.unchanged += 1;
                    continue;
                }
            }

            match tags::read_meta(path) {
                Ok(meta) => {
                    upsert(&tx, path, path_str, mtime, size, &meta)?;
                    if existing.is_some() {
                        report.updated += 1;
                    } else {
                        report.added += 1;
                    }
                }
                Err(e) => report.errors.push((path.to_owned(), e.to_string())),
            }
        }

        // Pistes connues sous ce dossier mais absentes du disque -> indisponibles.
        let known: Vec<(i64, String)> = {
            let mut stmt = tx.prepare("SELECT id, path FROM tracks WHERE available = 1")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for (id, p) in known {
            if Path::new(&p).starts_with(root) && !seen.contains(&p) {
                tx.execute("UPDATE tracks SET available = 0 WHERE id = ?1", [id])?;
                report.missing += 1;
            }
        }

        tx.commit()?;
        Ok(report)
    }

    /// À appeler au lancement : met à jour le drapeau `available` de toutes les
    /// pistes sans relire les tags (ex. disque externe débranché / remonté).
    /// Retourne le nombre de pistes indisponibles.
    pub fn refresh_availability(&mut self) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let all: Vec<(i64, String, bool)> = {
            let mut stmt = tx.prepare("SELECT id, path, available FROM tracks")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        let mut unavailable = 0;
        for (id, p, was) in all {
            let now = Path::new(&p).is_file();
            if !now {
                unavailable += 1;
            }
            if now != was {
                tx.execute("UPDATE tracks SET available = ?1 WHERE id = ?2", params![now, id])?;
            }
        }
        tx.commit()?;
        Ok(unavailable)
    }

    /// Dossiers « racines » déduits des pistes déjà en cache (les plus hauts
    /// dossiers existants qui les contiennent). Sert à retrouver quoi rescanner
    /// quand aucun dossier n'a été enregistré.
    pub fn track_roots(&self) -> Result<Vec<PathBuf>> {
        let mut stmt = self.conn.prepare("SELECT path FROM tracks")?;
        let paths = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut dirs: BTreeSet<PathBuf> = BTreeSet::new();
        for p in paths {
            if let Some(parent) = Path::new(&p?).parent() {
                dirs.insert(parent.to_owned());
            }
        }
        let all: Vec<PathBuf> = dirs.into_iter().collect();
        Ok(all
            .iter()
            .filter(|d| !all.iter().any(|o| o != *d && d.starts_with(o)))
            .filter(|d| d.is_dir())
            .cloned()
            .collect())
    }

    /// Relit les tags d'un fichier modifié (ex. paroles écrites) et met la base à jour.
    pub fn refresh_track(&mut self, path: &Path) -> Result<()> {
        let path_str = path.to_str().ok_or_else(|| Error::BadPath(path.to_owned()))?;
        let md = fs::metadata(path)?;
        let mtime = modified_secs(&md);
        let meta = tags::read_meta(path)?;
        let tx = self.conn.transaction()?;
        upsert(&tx, path, path_str, mtime, md.len() as i64, &meta)?;
        tx.commit()?;
        Ok(())
    }

    /// Nombre de pistes en cache situées sous `root`.
    pub fn count_tracks_under(&self, root: &Path) -> Result<u64> {
        let Some(r) = root.to_str() else { return Ok(0) };
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM tracks WHERE path = ?1 OR substr(path, 1, length(?1) + 1) = ?1 || '/'",
            [r],
            |row| row.get(0),
        )?;
        Ok(n as u64)
    }

    /// Retire du cache les pistes situées sous `root` (les fichiers ne sont pas touchés).
    pub fn remove_tracks_under(&mut self, root: &Path) -> Result<usize> {
        let Some(r) = root.to_str() else { return Ok(0) };
        let removed = self
            .conn
            .execute("DELETE FROM tracks WHERE path = ?1 OR substr(path, 1, length(?1) + 1) = ?1 || '/'", [r])?;
        self.drop_orphan_lyrics()?;
        Ok(removed)
    }

    /// Supprime définitivement de la base les pistes indisponibles.
    pub fn prune_unavailable(&mut self) -> Result<usize> {
        let removed = self.conn.execute("DELETE FROM tracks WHERE available = 0", [])?;
        self.drop_orphan_lyrics()?;
        Ok(removed)
    }

    fn drop_orphan_lyrics(&self) -> Result<()> {
        self.conn.execute("DELETE FROM track_lyrics WHERE path NOT IN (SELECT path FROM tracks)", [])?;
        Ok(())
    }
}

/// Date de modification en secondes depuis l'époque Unix (0 si inconnue).
fn modified_secs(md: &Metadata) -> i64 {
    md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

fn upsert(tx: &Transaction<'_>, path: &Path, path_str: &str, mtime: i64, size: i64, meta: &TrackMeta) -> Result<()> {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("?");
    let title = meta.title.as_deref().unwrap_or(stem);
    let artist = meta.artist.as_deref().or(meta.album_artist.as_deref()).unwrap_or_default();
    let album_artist = meta.album_artist.as_deref().unwrap_or(artist);
    let album = meta.album.as_deref().unwrap_or_default();
    tx.execute(
        "INSERT INTO tracks (path, mtime, size, title, artist, album_artist, album, track_no, disc_no, year, duration_ms, has_cover, has_lyrics, available)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 1)
         ON CONFLICT(path) DO UPDATE SET
             mtime = ?2, size = ?3, title = ?4, artist = ?5, album_artist = ?6, album = ?7,
             track_no = ?8, disc_no = ?9, year = ?10, duration_ms = ?11,
             has_cover = ?12, has_lyrics = ?13, available = 1",
        params![
            path_str, mtime, size, title, artist, album_artist, album,
            meta.track_no, meta.disc_no, meta.year, meta.duration_ms as i64,
            meta.has_cover, meta.has_lyrics
        ],
    )?;
    lyrics_index::store(tx, path_str, meta.lyrics.as_deref())
}
