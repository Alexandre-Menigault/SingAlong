//! Reprise des données écrites sous l'ancien nom de l'application.

use std::fs;
use std::path::Path;

use directories::ProjectDirs;

const PREVIOUS_NAME: &str = "lecteur";

/// Déplace bibliothèque, préférences et cache de l'ancien emplacement vers le nouveau.
/// Sans effet si le nouveau existe déjà. À appeler avant tout accès à ces dossiers.
pub fn adopt_previous_data() {
    let (Some(old), Some(new)) = (ProjectDirs::from("", "", PREVIOUS_NAME), ProjectDirs::from("", "", "singalong"))
    else {
        return;
    };
    adopt(old.data_dir(), new.data_dir());
    adopt(old.config_dir(), new.config_dir());
    adopt(old.cache_dir(), new.cache_dir());
}

fn adopt(old: &Path, new: &Path) {
    if !old.is_dir() || new.exists() {
        return;
    }
    if let Err(e) = fs::rename(old, new) {
        eprintln!("singalong: {} -> {}: {e}", old.display(), new.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_folder_is_moved_once_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        fs::create_dir(&old).unwrap();
        fs::write(old.join("library.db"), "v1").unwrap();
        adopt(&old, &new);
        assert!(!old.exists());
        assert_eq!(fs::read_to_string(new.join("library.db")).unwrap(), "v1");

        fs::create_dir(&old).unwrap();
        fs::write(old.join("library.db"), "older").unwrap();
        adopt(&old, &new);
        assert_eq!(fs::read_to_string(new.join("library.db")).unwrap(), "v1");
    }
}
