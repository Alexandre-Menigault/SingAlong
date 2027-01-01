//! Types renvoyés par la bibliothèque.

use std::path::PathBuf;

use super::labels::{album_label, artist_label};

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub id: i64,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album_artist: String,
    pub album: String,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<u32>,
    pub duration_ms: u64,
    pub has_cover: bool,
    pub has_lyrics: bool,
    /// `false` si le fichier n'existe plus / n'est pas monté.
    pub available: bool,
}

impl Track {
    pub fn artist_label(&self) -> String {
        artist_label(&self.artist)
    }

    pub fn album_artist_label(&self) -> String {
        artist_label(&self.album_artist)
    }

    pub fn album_label(&self) -> String {
        album_label(&self.album)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AlbumSummary {
    pub album_artist: String,
    pub album: String,
    pub year: Option<u32>,
    pub track_count: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArtistSummary {
    pub name: String,
    pub album_count: u32,
    pub track_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    Artist,
    Album,
    Title,
    TrackNo,
    Year,
}

impl SortKey {
    pub(super) fn order_by(self) -> &'static str {
        match self {
            SortKey::Artist => "artist_label(album_artist) COLLATE FOLDED, COALESCE(year,9999), album_label(album) COLLATE FOLDED, COALESCE(disc_no,1), COALESCE(track_no,9999), title COLLATE FOLDED",
            SortKey::Album => "album_label(album) COLLATE FOLDED, artist_label(album_artist) COLLATE FOLDED, COALESCE(disc_no,1), COALESCE(track_no,9999), title COLLATE FOLDED",
            SortKey::Title => "title COLLATE FOLDED, artist_label(album_artist) COLLATE FOLDED",
            SortKey::TrackNo => "COALESCE(disc_no,1), COALESCE(track_no,9999), title COLLATE FOLDED",
            SortKey::Year => "COALESCE(year,9999), artist_label(album_artist) COLLATE FOLDED, album_label(album) COLLATE FOLDED, COALESCE(disc_no,1), COALESCE(track_no,9999)",
        }
    }
}

#[derive(Debug, Default)]
pub struct ScanReport {
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    /// Pistes de ce dossier présentes en base mais introuvables sur disque.
    pub missing: usize,
    pub errors: Vec<(PathBuf, String)>,
}
