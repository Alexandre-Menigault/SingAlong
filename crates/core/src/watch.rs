//! Surveillance des dossiers sources : signale ceux où des fichiers ont changé, une fois
//! l'activité retombée (une copie en cours ne déclenche qu'un seul scan, à la fin).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use notify::event::{CreateKind, ModifyKind, RemoveKind};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::tags;

/// La surveillance s'arrête quand la valeur est détruite.
pub struct FolderWatcher {
    _watcher: RecommendedWatcher,
}

/// Le changement peut-il modifier la bibliothèque ou une pochette ?
fn relevant(event: &Event) -> bool {
    match event.kind {
        // lectures (dont nos propres scans)
        EventKind::Access(_) => false,
        // dossier ajouté, retiré ou renommé
        EventKind::Create(CreateKind::Folder)
        | EventKind::Remove(RemoveKind::Folder)
        | EventKind::Modify(ModifyKind::Name(_)) => true,
        _ => event.paths.iter().any(|p| tags::is_audio_file(p) || is_image(p)),
    }
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["jpg", "jpeg", "png"].iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Surveille `dirs` (sous-dossiers compris). `on_change` reçoit, depuis un thread dédié, les
/// dossiers de `dirs` touchés, après `quiet` sans nouvel événement. Retourne aussi les
/// dossiers impossibles à surveiller (absents, limite du système atteinte…).
pub fn watch(
    dirs: &[PathBuf],
    quiet: Duration,
    on_change: impl Fn(Vec<PathBuf>) + Send + 'static,
) -> notify::Result<(FolderWatcher, Vec<(PathBuf, notify::Error)>)> {
    let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher = notify::recommended_watcher(tx)?;
    let mut failed = Vec::new();
    for dir in dirs {
        if let Err(e) = watcher.watch(dir, RecursiveMode::Recursive) {
            failed.push((dir.clone(), e));
        }
    }
    let roots = dirs.to_vec();
    thread::Builder::new().name("folder-watch".into()).spawn(move || {
        let mut touched: BTreeSet<PathBuf> = BTreeSet::new();
        loop {
            let next = if touched.is_empty() {
                rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            } else {
                rx.recv_timeout(quiet)
            };
            match next {
                Ok(Ok(event)) if relevant(&event) => {
                    for root in &roots {
                        if event.paths.iter().any(|p| p.starts_with(root)) {
                            touched.insert(root.clone());
                        }
                    }
                }
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    on_change(std::mem::take(&mut touched).into_iter().collect());
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    })?;
    Ok((FolderWatcher { _watcher: watcher }, failed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_changes_are_reported_once_and_other_files_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        let (tx, rx) = mpsc::channel();
        let (_w, failed) = watch(std::slice::from_ref(&root), Duration::from_millis(200), move |d| {
            let _ = tx.send(d);
        })
        .unwrap();
        assert!(failed.is_empty());

        std::fs::write(root.join("notes.txt"), "x").unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(600)).is_err());

        std::fs::create_dir(root.join("album")).unwrap();
        std::fs::write(root.join("album/a.flac"), "x").unwrap();
        std::fs::write(root.join("album/b.flac"), "x").unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![root.clone()]);
        assert!(rx.recv_timeout(Duration::from_millis(600)).is_err(), "un seul signal");
    }
}
