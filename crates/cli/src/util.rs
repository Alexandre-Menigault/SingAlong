//! Fonctions communes aux commandes.

use std::path::{Path, PathBuf};

use singalong_core::library::{Library, SortKey, Track};
use singalong_core::playlists::Playlist;
use singalong_core::prefs::{default_music_dir, Preferences};
use singalong_core::{tags, Error};

use crate::Res;

pub(crate) fn open_lib(db: Option<&Path>) -> Res<Library> {
    match db {
        Some(p) => Library::open(p),
        None => Library::open_default(),
    }
}

pub(crate) fn fmt_dur(ms: u64) -> String {
    format!("{}:{:02}", ms / 60000, (ms / 1000) % 60)
}

pub(crate) fn print_track(t: &Track) {
    let flag = if t.available { "" } else { "  [INDISPONIBLE]" };
    println!(
        "{:<22} {:<5} {:<24} {:>3} {:<28} {}{}",
        t.album_artist_label(),
        t.year.map(|y| y.to_string()).unwrap_or_default(),
        t.album_label(),
        t.track_no.map(|n| n.to_string()).unwrap_or_default(),
        t.title,
        fmt_dur(t.duration_ms),
        flag
    );
}

pub(crate) fn audio_files_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(audio_files_in(&p));
            } else if tags::is_audio_file(&p) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Fichiers/dossiers + résultat de recherche -> liste de chemins lisibles.
pub(crate) fn gather(lib: &Library, paths: Vec<PathBuf>, search: Option<String>) -> Res<Vec<PathBuf>> {
    let mut files = Vec::new();
    if let Some(q) = search {
        files.extend(lib.search(&q, SortKey::Artist)?.into_iter().filter(|t| t.available).map(|t| t.path));
    }
    for p in paths {
        if p.is_dir() {
            files.extend(audio_files_in(&p));
        } else {
            files.push(p);
        }
    }
    Ok(files)
}

pub(crate) fn find_playlist(lib: &Library, key: &str) -> Res<Playlist> {
    lib.find_playlist(key)?.ok_or_else(|| Error::Invalid(format!("playlist « {key} » introuvable")))
}

/// Les positions saisies à l'écran commencent à 1.
pub(crate) fn one_based(n: usize) -> Res<usize> {
    n.checked_sub(1).ok_or_else(|| Error::Invalid("les positions commencent à 1".into()))
}

/// Chemin absolu sans résoudre les liens symboliques (les chemins en base restent stables).
pub(crate) fn absolute(p: PathBuf) -> PathBuf {
    std::path::absolute(&p).unwrap_or(p)
}

/// Dossiers à scanner quand aucun n'est donné : ceux enregistrés ; à défaut, ceux
/// déduits du cache (cas d'un scan fait avant l'enregistrement des dossiers) ;
/// à défaut, le dossier Musique de l'utilisateur.
pub(crate) fn default_scan_dirs(lib: &Library, prefs: &Preferences) -> Res<Vec<PathBuf>> {
    if !prefs.library_dirs.is_empty() {
        return Ok(prefs.library_dirs.clone());
    }
    let inferred = lib.track_roots()?;
    if !inferred.is_empty() {
        println!("Aucun dossier enregistré : dossiers déduits de la bibliothèque (et enregistrés) :");
        inferred.iter().for_each(|d| println!("  {}", d.display()));
        return Ok(inferred);
    }
    if let Some(music) = default_music_dir() {
        println!("Aucun dossier enregistré : utilisation de {}", music.display());
        return Ok(vec![music]);
    }
    Err(Error::Invalid("aucun dossier à scanner : lance par exemple `singalong scan ~/Musique`".into()))
}
