//! Types partagés par les modules de l'application.

use std::path::{Path, PathBuf};

use singalong_core::library::Track;
use singalong_core::playlists::PlaylistEntry;

/// Ce qu'affiche la vue centrale.
#[derive(Clone, PartialEq)]
pub(super) enum View {
    All,
    Artist(String),
    Album(String, String),
    Playlist(i64),
    Favorites,
    MostPlayed,
    Recent,
    Sources,
    Lyrics,
    Settings,
}

/// Nœud de la barre latérale.
#[derive(Clone)]
pub(super) enum NavNode {
    All,
    Favorites,
    MostPlayed,
    Recent,
    Artist(String),
    Album(String, String),
}

/// Une piste affichée ou mise en file.
#[derive(Clone)]
pub(super) struct Item {
    pub(super) path: PathBuf,
    pub(super) track: Option<Track>,
    /// Position dans la playlist affichée (vue playlist uniquement).
    pub(super) pl_pos: Option<usize>,
    /// Ligne de paroles qui a fait correspondre la recherche.
    pub(super) lyric: Option<String>,
}

impl Item {
    pub(super) fn of_track(t: Track) -> Self {
        Item { path: t.path.clone(), track: Some(t), pl_pos: None, lyric: None }
    }

    pub(super) fn of_entry(e: PlaylistEntry) -> Self {
        Item { path: e.path, track: e.track, pl_pos: Some(e.position), lyric: None }
    }

    pub(super) fn playable(&self) -> bool {
        match &self.track {
            Some(t) => t.available,
            None => self.path.is_file(),
        }
    }

    /// Titre affiché : celui des tags, sinon le nom du fichier.
    pub(super) fn title(&self) -> String {
        match &self.track {
            Some(t) => t.title.clone(),
            None => file_stem(&self.path),
        }
    }
}

/// Nom du fichier sans extension (`?` si illisible).
pub(super) fn file_stem(path: &Path) -> String {
    path.file_stem().and_then(|s| s.to_str()).unwrap_or("?").to_owned()
}

/// Boîte de dialogue ouverte et contexte de son action.
pub(super) enum Dialog {
    None,
    NewPlaylist { then_add: Vec<PathBuf> },
    RenamePlaylist(i64),
    DeletePlaylist(i64),
    ChoosePlaylist(Vec<PathBuf>),
    AddSource,
    RemoveSource(usize),
    AnalyzeReplayGain,
}
