//! Commandes de bibliothèque : scan, dossiers, listes, recherche.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use singalong_core::library::{album_label, artist_label, SortKey};
use singalong_core::prefs::Preferences;
use singalong_core::{replaygain_scan, tags, Error};

use crate::args::DirsCmd;
use crate::util::{absolute, default_scan_dirs, open_lib, print_track};
use crate::Res;

pub(crate) fn scan(db: Option<&Path>, dirs: Vec<PathBuf>) -> Res<()> {
    let mut prefs = Preferences::load();
    let mut lib = open_lib(db)?;
    let dirs: Vec<PathBuf> =
        if dirs.is_empty() { default_scan_dirs(&lib, &prefs)? } else { dirs.into_iter().map(absolute).collect() };
    for d in dirs {
        let r = lib.scan(&d)?;
        println!(
            "{} : {} ajoutées, {} mises à jour, {} inchangées, {} introuvables, {} erreurs",
            d.display(),
            r.added,
            r.updated,
            r.unchanged,
            r.missing,
            r.errors.len()
        );
        for (p, e) in r.errors {
            eprintln!("  ! {} : {e}", p.display());
        }
        if !prefs.library_dirs.contains(&d) {
            prefs.library_dirs.push(d);
        }
    }
    prefs.save()?;
    println!("Total en cache : {} pistes", lib.track_count()?);

    Ok(())
}

pub(crate) fn replaygain(db: Option<&Path>) -> Res<()> {
    let tracks = open_lib(db)?.all_tracks(SortKey::Album)?;
    let report = replaygain_scan::analyze(&tracks, &AtomicBool::new(false), &|done, total| {
        eprint!("\r{done}/{total}");
    });
    eprintln!();
    for (p, e) in &report.errors {
        eprintln!("  ! {} : {e}", p.display());
    }
    println!(
        "{} fichier(s) mis à jour, {} non mesurable(s), {} erreur(s)",
        report.updated,
        report.unmeasurable,
        report.errors.len()
    );

    Ok(())
}

pub(crate) fn dirs(cmd: DirsCmd) -> Res<()> {
    let mut prefs = Preferences::load();
    match cmd {
        DirsCmd::List => {
            if prefs.library_dirs.is_empty() {
                println!("Aucun dossier enregistré (singalong dirs add <dossier>, ou singalong scan <dossier>).");
            }
            for d in &prefs.library_dirs {
                println!("{}", d.display());
            }
        }
        DirsCmd::Add { dirs } => {
            for d in dirs.into_iter().map(absolute) {
                if !d.is_dir() {
                    return Err(Error::Invalid(format!("{} n'est pas un dossier", d.display())));
                }
                if !prefs.library_dirs.contains(&d) {
                    prefs.library_dirs.push(d);
                }
            }
            prefs.save()?;
        }
        DirsCmd::Remove { dirs } => {
            let remove: Vec<PathBuf> = dirs.into_iter().map(absolute).collect();
            prefs.library_dirs.retain(|d| !remove.contains(d));
            prefs.save()?;
        }
    }

    Ok(())
}

pub(crate) fn info(file: &Path) -> Res<()> {
    println!("{:#?}", tags::read_meta(file)?);
    if let Some(c) = tags::read_cover(file)? {
        println!("Pochette : {} ({} octets)", c.mime, c.data.len());
    }
    if let Some(l) = tags::read_lyrics(file)? {
        println!("--- paroles ---\n{l}");
    }

    Ok(())
}

pub(crate) fn artists(db: Option<&Path>) -> Res<()> {
    let lib = open_lib(db)?;
    for a in lib.artists()? {
        println!("{} ({} albums, {} pistes)", artist_label(&a.name), a.album_count, a.track_count);
        for al in lib.albums(Some(&a.name))? {
            println!(
                "    {} {} — {} pistes",
                al.year.map(|y| format!("[{y}]")).unwrap_or_else(|| "[----]".into()),
                album_label(&al.album),
                al.track_count
            );
        }
    }

    Ok(())
}

pub(crate) fn tracks(db: Option<&Path>, sort: SortKey) -> Res<()> {
    open_lib(db)?.all_tracks(sort)?.iter().for_each(print_track);
    Ok(())
}

pub(crate) fn search(db: Option<&Path>, query: &[String], sort: SortKey) -> Res<()> {
    open_lib(db)?.search(&query.join(" "), sort)?.iter().for_each(print_track);
    Ok(())
}

pub(crate) fn check(db: Option<&Path>) -> Res<()> {
    let mut lib = open_lib(db)?;
    let n = lib.refresh_availability()?;
    println!("{n} piste(s) indisponible(s) sur {}", lib.track_count()?);

    Ok(())
}
