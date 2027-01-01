//! Reprise de l'écoute : file de lecture, ordre et position dans la piste.
//!
//! Deux fichiers : la file (potentiellement grosse, écrite quand elle change) et la position
//! (minuscule, réécrite chaque seconde pendant la lecture).

use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::Result;

/// D'où vient la file, pour réafficher la même vue.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayContext {
    #[default]
    All,
    Artist(String),
    Album(String, String),
    Playlist(i64),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedQueue {
    pub tracks: Vec<PathBuf>,
    /// Ordre de lecture (indices dans `tracks`), aléatoire compris.
    pub order: Vec<usize>,
    pub context: PlayContext,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedPosition {
    /// Index de la piste dans `SavedQueue::tracks`.
    pub index: usize,
    pub path: PathBuf,
    pub position_ms: u64,
}

/// File prête à être rechargée dans le moteur.
#[derive(Debug, Clone, PartialEq)]
pub struct Resume {
    pub tracks: Vec<PathBuf>,
    pub order: Vec<usize>,
    pub start: usize,
    pub position_ms: u64,
}

/// Écarte les pistes devenues injouables. Si la piste en cours en fait partie, on reprend au
/// début de la suivante dans l'ordre de lecture. `None` : plus rien à reprendre.
pub fn resume(queue: &SavedQueue, position: &SavedPosition, playable: impl Fn(&Path) -> bool) -> Option<Resume> {
    let mut new_index = Vec::with_capacity(queue.tracks.len());
    let mut tracks = Vec::new();
    for path in &queue.tracks {
        if playable(path) {
            new_index.push(Some(tracks.len()));
            tracks.push(path.clone());
        } else {
            new_index.push(None);
        }
    }
    if tracks.is_empty() {
        return None;
    }
    // La piste est repérée par son index ; le chemin le confirme (les deux fichiers sont écrits
    // séparément et peuvent diverger après un arrêt brutal).
    let current = if queue.tracks.get(position.index) == Some(&position.path) {
        Some(position.index)
    } else {
        queue.tracks.iter().position(|p| p == &position.path)
    };
    let order: Vec<usize> = queue.order.iter().filter_map(|&i| new_index.get(i).copied().flatten()).collect();
    let exact = current.and_then(|i| new_index[i]);
    let start = exact.or_else(|| {
        let from = queue.order.iter().position(|&i| Some(i) == current)?;
        queue.order[from..].iter().find_map(|&i| new_index.get(i).copied().flatten())
    });
    Some(Resume {
        tracks,
        order,
        start: start.unwrap_or(0),
        position_ms: if exact.is_some() { position.position_ms } else { 0 },
    })
}

pub struct SessionStore {
    dir: Option<PathBuf>,
}

impl Default for SessionStore {
    fn default() -> Self {
        Self { dir: ProjectDirs::from("", "", "singalong").map(|d| d.config_dir().to_path_buf()) }
    }
}

impl SessionStore {
    pub fn with_dir(dir: PathBuf) -> Self {
        Self { dir: Some(dir) }
    }

    /// `None` si rien n'a été enregistré (ou si les fichiers sont illisibles).
    pub fn load(&self) -> Option<(SavedQueue, SavedPosition)> {
        Some((self.read("queue.json")?, self.read("position.json")?))
    }

    pub fn save_queue(&self, queue: &SavedQueue) -> Result<()> {
        self.write("queue.json", queue)
    }

    pub fn save_position(&self, position: &SavedPosition) -> Result<()> {
        self.write("position.json", position)
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let text = fs::read_to_string(self.dir.as_ref()?.join(name)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Écriture atomique (fichier temporaire puis renommage).
    fn write<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        fs::create_dir_all(dir)?;
        let tmp = dir.join(format!("{name}.tmp"));
        fs::write(&tmp, serde_json::to_string(value)?)?;
        fs::rename(&tmp, dir.join(name))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue() -> SavedQueue {
        SavedQueue {
            tracks: ["a", "b", "c", "d"].map(PathBuf::from).to_vec(),
            order: vec![2, 0, 3, 1],
            context: PlayContext::Playlist(7),
        }
    }

    fn at(index: usize, path: &str) -> SavedPosition {
        SavedPosition { index, path: path.into(), position_ms: 83_450 }
    }

    #[test]
    fn roundtrip_and_resume_to_the_millisecond() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::with_dir(dir.path().to_owned());
        assert!(store.load().is_none());
        store.save_queue(&queue()).unwrap();
        store.save_position(&at(0, "a")).unwrap();
        let (q, p) = store.load().unwrap();
        assert_eq!((q.clone(), p.clone()), (queue(), at(0, "a")));
        let r = resume(&q, &p, |_| true).unwrap();
        assert_eq!((r.start, r.position_ms, r.order), (0, 83_450, vec![2, 0, 3, 1]));
    }

    #[test]
    fn missing_current_track_moves_to_the_next_one_in_play_order() {
        let r = resume(&queue(), &at(0, "a"), |p| p != Path::new("a")).unwrap();
        assert_eq!(r.tracks, ["b", "c", "d"].map(PathBuf::from).to_vec());
        assert_eq!((r.order, r.start, r.position_ms), (vec![1, 2, 0], 2, 0));
        assert!(resume(&queue(), &at(0, "a"), |_| false).is_none());
    }
}
