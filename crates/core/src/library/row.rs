//! Lecture d'une ligne SQL en [`Track`].

use std::path::PathBuf;

use rusqlite::Row;

use super::Track;

pub(crate) const COLS: &str = "id, path, title, artist, album_artist, album, track_no, disc_no, year, duration_ms, has_cover, has_lyrics, available";

pub(crate) fn track_at(r: &Row, o: usize) -> rusqlite::Result<Track> {
    Ok(Track {
        id: r.get(o)?,
        path: PathBuf::from(r.get::<_, String>(o + 1)?),
        title: r.get(o + 2)?,
        artist: r.get(o + 3)?,
        album_artist: r.get(o + 4)?,
        album: r.get(o + 5)?,
        track_no: r.get(o + 6)?,
        disc_no: r.get(o + 7)?,
        year: r.get(o + 8)?,
        duration_ms: r.get::<_, i64>(o + 9)? as u64,
        has_cover: r.get(o + 10)?,
        has_lyrics: r.get(o + 11)?,
        available: r.get(o + 12)?,
    })
}

pub(super) fn row_to_track(r: &Row) -> rusqlite::Result<Track> {
    track_at(r, 0)
}
