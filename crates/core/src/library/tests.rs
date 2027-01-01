use std::fs;
use std::path::{Path, PathBuf};

use super::{Library, SortKey};
use crate::test_support::write_wav;
use lofty::config::WriteOptions;
use lofty::tag::{Accessor, Tag, TagExt, TagType};

fn make_track(dir: &Path, file: &str, title: &str, artist: &str, album: &str, no: u32, year: u32) -> PathBuf {
    let p = dir.join(file);
    write_wav(&p);
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title(title.into());
    tag.set_artist(artist.into());
    tag.set_album(album.into());
    tag.set_track(no);
    tag.set_year(year);
    tag.save_to_path(&p, WriteOptions::default()).unwrap();
    p
}

#[test]
fn scan_query_search_and_availability() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    make_track(d, "a2.wav", "Deuxième", "Zoé", "Premier", 2, 2001);
    make_track(d, "a1.wav", "Première", "Zoé", "Premier", 1, 2001);
    let gone = make_track(d, "b1.wav", "Chanson", "Élodie", "Autre", 1, 1999);

    let mut lib = Library::open_in_memory().unwrap();
    let r = lib.scan(d).unwrap();
    assert_eq!((r.added, r.updated, r.unchanged, r.missing), (3, 0, 0, 0), "{:?}", r.errors);

    // Tri insensible aux accents : Élodie avant Zoé.
    let artists = lib.artists().unwrap();
    assert_eq!(artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Élodie", "Zoé"]);

    let tracks = lib.tracks_of_album("Zoé", "Premier").unwrap();
    assert_eq!(tracks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Première", "Deuxième"]);
    assert_eq!(tracks[0].duration_ms, 1000);

    // Recherche sans accents, multi-mots.
    assert_eq!(lib.search("elodie", SortKey::Title).unwrap().len(), 1);
    assert_eq!(lib.search("zoe premiere", SortKey::Title).unwrap().len(), 1);
    assert_eq!(lib.search("introuvable", SortKey::Title).unwrap().len(), 0);

    // Pistes sous un dossier : comptage et retrait.
    assert_eq!(lib.count_tracks_under(d).unwrap(), 3);
    assert_eq!(lib.count_tracks_under(&d.join("inexistant")).unwrap(), 0);

    // Dossiers racines déduits du cache.
    assert_eq!(lib.track_roots().unwrap(), vec![d.to_path_buf()]);

    // Rescan : rien n'a changé.
    let r = lib.scan(d).unwrap();
    assert_eq!((r.added, r.updated, r.unchanged), (0, 0, 3));

    // Fichier disparu -> indisponible (conservé en base), puis retrouvé.
    let backup = fs::read(&gone).unwrap();
    fs::remove_file(&gone).unwrap();
    assert_eq!(lib.refresh_availability().unwrap(), 1);
    assert!(!lib.track_by_path(&gone).unwrap().unwrap().available);
    fs::write(&gone, backup).unwrap();
    assert_eq!(lib.refresh_availability().unwrap(), 0);
    assert!(lib.track_by_path(&gone).unwrap().unwrap().available);
}

#[test]
fn untagged_files_are_stored_empty_and_legacy_labels_are_migrated() {
    let dir = tempfile::tempdir().unwrap();
    write_wav(&dir.path().join("sans_tags.wav"));
    let db = dir.path().join("library.db");

    let mut lib = Library::open(&db).unwrap();
    lib.scan(dir.path()).unwrap();
    let track = lib.all_tracks(SortKey::Title).unwrap().remove(0);
    assert_eq!((track.artist.as_str(), track.album_artist.as_str(), track.album.as_str()), ("", "", ""));
    assert_eq!(track.artist_label(), "Unknown artist");
    assert_eq!(lib.search("unknown artist", SortKey::Title).unwrap().len(), 1);
    assert_eq!(lib.tracks_of_album("", "").unwrap().len(), 1);

    // Base écrite par une version précédente.
    lib.conn
        .execute_batch(
            "UPDATE tracks SET artist = 'Artiste inconnu', album_artist = 'Artiste inconnu', album = 'Album inconnu';
             PRAGMA user_version = 0;",
        )
        .unwrap();
    drop(lib);
    let lib = Library::open(&db).unwrap();
    assert_eq!(lib.tracks_of_album("", "").unwrap().len(), 1);
    assert_eq!(lib.artists().unwrap()[0].name, "");
}
