//! Évolutions du schéma, numérotées par `PRAGMA user_version`.

use rusqlite::Connection;

use crate::error::Result;

const VERSION: i64 = 2;

/// Libellés que les versions précédentes écrivaient à la place d'un tag absent.
pub(crate) const LEGACY_UNKNOWN_ARTIST: &str = "Artiste inconnu";
pub(crate) const LEGACY_UNKNOWN_ALBUM: &str = "Album inconnu";

pub(super) fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version >= VERSION {
        return Ok(());
    }
    let tx = conn.transaction()?;
    if version < 1 {
        // v1 : un artiste ou un album inconnu est désormais une chaîne vide.
        for column in ["artist", "album_artist"] {
            tx.execute(&format!("UPDATE tracks SET {column} = '' WHERE {column} = ?1"), [LEGACY_UNKNOWN_ARTIST])?;
        }
        tx.execute("UPDATE tracks SET album = '' WHERE album = ?1", [LEGACY_UNKNOWN_ALBUM])?;
    }
    // v2 : les paroles sont indexées ; les fichiers qui en ont sont relus au prochain scan.
    tx.execute("UPDATE tracks SET mtime = -1 WHERE has_lyrics = 1", [])?;
    tx.pragma_update(None, "user_version", VERSION)?;
    tx.commit()?;
    Ok(())
}
