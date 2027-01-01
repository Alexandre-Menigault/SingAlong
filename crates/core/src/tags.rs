//! Lecture des métadonnées, de la pochette et des paroles intégrées.

use std::path::Path;

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::tag::{Accessor, ItemKey, Tag};

use crate::error::Result;
use crate::lyrics::Lyrics;
use crate::replaygain::{self, ReplayGain};

/// Extensions que le moteur de lecture (Symphonia) sait décoder.
pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "ogg", "oga", "m4a", "aac", "wav", "aif", "aiff"];

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
        .unwrap_or(false)
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackMeta {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub album: Option<String>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<u32>,
    pub duration_ms: u64,
    pub has_cover: bool,
    pub has_lyrics: bool,
    /// Paroles sans horodatage, pour la recherche.
    pub lyrics: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Cover {
    pub mime: String,
    pub data: Vec<u8>,
}

fn clean(s: Option<impl AsRef<str>>) -> Option<String> {
    s.map(|s| s.as_ref().trim().to_owned()).filter(|s| !s.is_empty())
}

fn pick_tag(tagged: &lofty::file::TaggedFile) -> Option<&Tag> {
    tagged.primary_tag().or_else(|| tagged.first_tag())
}

pub fn read_meta(path: &Path) -> Result<TrackMeta> {
    let tagged = lofty::read_from_path(path)?;
    let mut meta = TrackMeta { duration_ms: tagged.properties().duration().as_millis() as u64, ..Default::default() };
    if let Some(tag) = pick_tag(&tagged) {
        meta.title = clean(tag.title());
        meta.artist = clean(tag.artist());
        meta.album = clean(tag.album());
        meta.album_artist = clean(tag.get_string(&ItemKey::AlbumArtist));
        meta.track_no = tag.track();
        meta.disc_no = tag.disk();
        meta.year = tag.year();
        meta.has_cover = !tag.pictures().is_empty();
        let lyrics = clean(tag.get_string(&ItemKey::Lyrics));
        meta.has_lyrics = lyrics.is_some();
        meta.lyrics = lyrics.map(|raw| Lyrics::parse(&raw).plain_text());
    }
    Ok(meta)
}

/// Pochette intégrée (préfère la face avant, sinon la première image).
pub fn read_cover(path: &Path) -> Result<Option<Cover>> {
    let tagged = lofty::read_from_path(path)?;
    let Some(tag) = pick_tag(&tagged) else {
        return Ok(None);
    };
    let pic =
        tag.pictures().iter().find(|p| p.pic_type() == PictureType::CoverFront).or_else(|| tag.pictures().first());
    Ok(pic.map(|p| Cover {
        mime: p.mime_type().map(|m| m.as_str().to_owned()).unwrap_or_else(|| "application/octet-stream".into()),
        data: p.data().to_vec(),
    }))
}

/// Paroles brutes intégrées (texte simple ou LRC selon le fichier).
pub fn read_lyrics(path: &Path) -> Result<Option<String>> {
    let tagged = lofty::read_from_path(path)?;
    Ok(pick_tag(&tagged).and_then(|t| clean(t.get_string(&ItemKey::Lyrics))))
}

/// Informations détaillées d'un fichier (panneau « lecture en cours »).
#[derive(Debug, Clone, Default)]
pub struct TrackDetails {
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub track_no: Option<u32>,
    pub track_total: Option<u32>,
    pub disc_no: Option<u32>,
    pub disc_total: Option<u32>,
    pub year: Option<u32>,
    pub duration_ms: u64,
    /// Ex. « FLAC », « MP3 », « AAC / M4A »
    pub format: String,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    pub file_size: u64,
    pub replay_gain: ReplayGain,
}

fn format_name(ft: lofty::file::FileType) -> String {
    use lofty::file::FileType::*;
    match ft {
        Mpeg => "MP3".into(),
        Flac => "FLAC".into(),
        Vorbis => "Ogg Vorbis".into(),
        Opus => "Opus".into(),
        Mp4 => "AAC / M4A".into(),
        Wav => "WAV".into(),
        Aiff => "AIFF".into(),
        other => format!("{other:?}"),
    }
}

pub fn read_details(path: &Path) -> Result<TrackDetails> {
    let tagged = lofty::read_from_path(path)?;
    let props = tagged.properties();
    let mut d = TrackDetails {
        duration_ms: props.duration().as_millis() as u64,
        format: format_name(tagged.file_type()),
        bitrate_kbps: props.audio_bitrate().or_else(|| props.overall_bitrate()),
        sample_rate: props.sample_rate(),
        bit_depth: props.bit_depth(),
        channels: props.channels(),
        file_size: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        replay_gain: replaygain::read(path),
        ..Default::default()
    };
    if let Some(tag) = pick_tag(&tagged) {
        d.album_artist = clean(tag.get_string(&ItemKey::AlbumArtist));
        d.genre = clean(tag.genre());
        d.composer = clean(tag.get_string(&ItemKey::Composer));
        d.track_no = tag.track();
        d.track_total = tag.track_total();
        d.disc_no = tag.disk();
        d.disc_total = tag.disk_total();
        d.year = tag.year();
    }
    Ok(d)
}
