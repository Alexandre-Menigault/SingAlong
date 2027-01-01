//! Noms affichés des artistes et albums sans tag.
//!
//! La base et les préférences stockent une chaîne vide : le libellé dépend de la langue et n'est
//! appliqué qu'à l'affichage (ainsi qu'au tri et à la recherche).

use crate::i18n::tr;

/// Nom d'artiste à afficher.
pub fn artist_label(name: &str) -> String {
    if name.is_empty() {
        tr("Unknown artist")
    } else {
        name.to_owned()
    }
}

/// Titre d'album à afficher.
pub fn album_label(title: &str) -> String {
    if title.is_empty() {
        tr("Unknown album")
    } else {
        title.to_owned()
    }
}
