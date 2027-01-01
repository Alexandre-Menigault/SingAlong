//! Paroles : état partagé par l'affichage, l'éditeur et la fenêtre détachée.

mod display;
mod editor;
mod idle;
mod online;
mod publish;
mod session;
mod window;

use std::path::PathBuf;
use std::rc::Rc;

use singalong_core::lyrics::Lyrics;
use slint::{ModelRc, VecModel};

use crate::{EditRow, LyricRow, LyricsState, LyricsWindow};
use session::SyncSession;

/// Les valeurs correspondent à la propriété Slint `mode`.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum LyricsMode {
    #[default]
    Read = 0,
    Text = 1,
    Sync = 2,
    Online = 3,
    Publish = 4,
}

pub(super) struct LyricsData {
    /// Paroles de la piste en cours.
    lyrics: Lyrics,
    /// Pochette floutée de la piste en cours, et si elle appelle un texte clair.
    backdrop: Option<(slint::Image, bool)>,
    path: Option<PathBuf>,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
    pos_ms: u64,
    last_pos_sec: u64,
    last_current: i32,
    mode: LyricsMode,
    session: SyncSession,
    online: online::Online,
    publish: publish::Publish,
    /// Piste à laquelle se rapporte l'édition en cours.
    edit_path: Option<PathBuf>,
    pending_save: Option<(PathBuf, String)>,
    window: Option<LyricsWindow>,
    fullscreen: bool,
    /// Inactivité du curseur sur la fenêtre détachée.
    idle: Option<idle::IdleWatch>,
    rows: Rc<VecModel<LyricRow>>,
    edit_rows: Rc<VecModel<EditRow>>,
}

impl LyricsData {
    pub(super) fn new() -> Self {
        Self {
            lyrics: Lyrics::default(),
            backdrop: None,
            path: None,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            duration_ms: 0,
            pos_ms: 0,
            last_pos_sec: u64::MAX,
            last_current: -1,
            mode: LyricsMode::default(),
            session: SyncSession::default(),
            online: online::Online::default(),
            publish: publish::Publish::default(),
            edit_path: None,
            pending_save: None,
            window: None,
            fullscreen: false,
            idle: None,
            rows: Rc::default(),
            edit_rows: Rc::default(),
        }
    }

    pub(super) fn attach_models(&self, s: &LyricsState<'_>) {
        s.set_rows(ModelRc::from(self.rows.clone()));
        s.set_edit_rows(ModelRc::from(self.edit_rows.clone()));
        s.set_online_results(ModelRc::from(self.online.rows.clone()));
    }
}
