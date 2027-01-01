//! Favoris et statistiques d'écoute. Les deux sont rattachés au chemin du fichier : ils
//! survivent aux rescans et au retrait puis au retour d'un dossier source.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::params;

use super::{track_at, Library, Track, COLS};
use crate::error::{Error, Result};

impl Library {
    pub fn set_favorite(&mut self, paths: &[PathBuf], on: bool) -> Result<()> {
        let tx = self.conn.transaction()?;
        let sql = if on {
            "INSERT OR IGNORE INTO favorites (path) VALUES (?1)"
        } else {
            "DELETE FROM favorites WHERE path = ?1"
        };
        for p in paths {
            tx.execute(sql, [p.to_str().ok_or_else(|| Error::BadPath(p.clone()))?])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn favorite_paths(&self) -> Result<HashSet<PathBuf>> {
        let mut stmt = self.conn.prepare("SELECT path FROM favorites")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0).map(PathBuf::from))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Compte une écoute, datée de maintenant.
    pub fn record_play(&self, path: &Path) -> Result<()> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let path_str = path.to_str().ok_or_else(|| Error::BadPath(path.to_owned()))?;
        self.conn.execute(
            "INSERT INTO plays (path, count, last_played) VALUES (?1, 1, ?2)
             ON CONFLICT (path) DO UPDATE SET count = count + 1, last_played = ?2",
            params![path_str, now],
        )?;
        Ok(())
    }

    pub fn play_counts(&self) -> Result<HashMap<PathBuf, u64>> {
        let mut stmt = self.conn.prepare("SELECT path, count FROM plays")?;
        let rows = stmt.query_map([], |r| Ok((PathBuf::from(r.get::<_, String>(0)?), r.get::<_, i64>(1)? as u64)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Pistes de la bibliothèque les plus écoutées (à égalité : la plus récente d'abord).
    pub fn most_played(&self, limit: usize) -> Result<Vec<Track>> {
        self.played("p.count DESC, p.last_played DESC", limit)
    }

    /// Dernières pistes écoutées, la plus récente d'abord.
    pub fn recently_played(&self, limit: usize) -> Result<Vec<Track>> {
        self.played("p.last_played DESC", limit)
    }

    fn played(&self, order: &str, limit: usize) -> Result<Vec<Track>> {
        let cols = COLS.split(", ").map(|c| format!("t.{c}")).collect::<Vec<_>>().join(", ");
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {cols} FROM plays p JOIN tracks t ON t.path = p.path ORDER BY {order} LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit as i64], |r| track_at(r, 0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}

/// Décide quand une piste compte comme écoutée : la moitié de sa durée (ou 4 minutes)
/// réellement entendue. Les sauts dans la piste ne comptent pas.
#[derive(Debug, Default)]
pub struct PlayCounter {
    needed: Duration,
    heard: Duration,
    last: Duration,
    counted: bool,
}

impl PlayCounter {
    const LONG_ENOUGH: Duration = Duration::from_secs(240);
    /// Au-delà, l'écart entre deux positions est un saut.
    const MAX_STEP: Duration = Duration::from_secs(3);

    /// Nouvelle piste (`duration` nulle : inconnue).
    pub fn start(&mut self, duration: Duration) {
        let half = duration / 2;
        let needed = if half.is_zero() { Self::LONG_ENOUGH } else { half.min(Self::LONG_ENOUGH) };
        *self = Self { needed, ..Self::default() };
    }

    /// Position courante pendant la lecture. `true` une seule fois, quand l'écoute compte.
    pub fn advance(&mut self, position: Duration) -> bool {
        let step = position.saturating_sub(self.last);
        self.last = position;
        if step <= Self::MAX_STEP {
            self.heard += step;
        }
        let reached = !self.counted && !self.needed.is_zero() && self.heard >= self.needed;
        self.counted |= reached;
        reached
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn a_play_counts_once_after_half_the_track_was_heard() {
        let mut c = PlayCounter::default();
        assert!(!c.advance(secs(1)), "aucune piste");
        c.start(secs(10));
        assert!((1..5).all(|s| !c.advance(secs(s))));
        assert!(c.advance(secs(5)));
        assert!(!c.advance(secs(6)));
        // sauter près de la fin ne suffit pas
        c.start(secs(600));
        assert!(!c.advance(secs(590)));
        assert!(!c.advance(secs(591)));
        // morceau long : 4 minutes
        c.start(secs(3600));
        assert!((1..240).all(|s| !c.advance(secs(s))));
        assert!(c.advance(secs(240)));
    }

    #[test]
    fn favorites_and_plays_are_stored() {
        let mut lib = Library::open_in_memory().unwrap();
        let (a, b) = (PathBuf::from("/m/a.flac"), PathBuf::from("/m/b.flac"));
        lib.set_favorite(&[a.clone(), b.clone()], true).unwrap();
        lib.set_favorite(std::slice::from_ref(&a), true).unwrap();
        lib.set_favorite(&[b], false).unwrap();
        assert_eq!(lib.favorite_paths().unwrap(), HashSet::from([a.clone()]));
        lib.record_play(&a).unwrap();
        lib.record_play(&a).unwrap();
        assert_eq!(lib.play_counts().unwrap()[&a], 2);
        assert!(lib.most_played(10).unwrap().is_empty(), "hors bibliothèque : non listée");
    }
}
