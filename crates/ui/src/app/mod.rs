//! Logique de l'interface : état de l'application et démarrage.

mod accent;
mod content;
mod cover_worker;
mod dialog;
mod events;
mod favorites;
mod format;
mod lyrics;
mod media_keys;
mod mini;
mod model_sync;
mod navigation;
mod playback;
mod playlists;
mod queue_panel;
mod replaygain;
mod resume;
mod rows;
mod selection;
mod settings;
mod sources;
mod types;
mod wiring;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::collections::HashSet;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use singalong_core::covers::Accent;
use singalong_core::i18n::trf;
use singalong_core::library::Library;
use singalong_core::library::PlayCounter;
use singalong_core::library::SortKey;
use singalong_core::player::Command;
use singalong_core::player::PlaybackState;
use singalong_core::player::Player;
use singalong_core::playlists::Playlist;
use singalong_core::prefs::AlbumRef;
use singalong_core::prefs::Preferences;
use singalong_core::session::PlayContext;
use singalong_core::session::SessionStore;
use singalong_core::tags::TrackDetails;
use singalong_core::watch::FolderWatcher;
use slint::ComponentHandle;
use slint::ModelRc;
use slint::VecModel;
use slint::Weak;

use crate::mpris;
use crate::single_instance;
use crate::{
    AlbumCard, AppState, AppWindow, KeyValue, LyricsState, MiniWindow, NavItem, PlaylistItem, QueueRow, SourceDir,
    TrackRow,
};
use cover_worker::CoverWorker;
use lyrics::LyricsData;
use rows::repeat_index;
use settings::set_language;
use types::{Dialog, Item, NavNode, View};

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) };
}

/// Exécute `f` sur l'application depuis le thread de l'interface.
pub(super) fn with_app(f: impl FnOnce(&mut App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        APP.with(|a| {
            if let Some(app) = a.borrow().as_ref() {
                f(&mut app.borrow_mut());
            }
        });
    });
}

pub struct App {
    win: Weak<AppWindow>,
    db_path: PathBuf,
    lib: Library,
    prefs: Preferences,
    player: Option<Player>,
    covers: CoverWorker,

    view: View,
    query: String,
    sort: SortKey,
    album_sort: i32,
    shown: Vec<Item>,
    /// Origine des plages de sélection (Maj + clic).
    select_anchor: Option<usize>,
    queue: Vec<Item>,
    session: SessionStore,
    play_context: PlayContext,
    /// Index de la piste en cours dans `queue`.
    current_index: Option<usize>,
    playing_path: Option<PathBuf>,
    state: PlaybackState,
    duration: f32,
    last_pos_sec: u64,
    muted: bool,
    expanded: HashSet<String>,
    nav_nodes: Vec<NavNode>,
    playlists: Vec<Playlist>,
    grid_albums: Vec<(String, String)>,
    grid_gen: u64,
    header_gen: u64,
    scroll_token: i32,
    dialog: Dialog,
    scanning: bool,
    /// Dossiers à rescanner dès que le scan en cours sera fini.
    pending_scan: BTreeSet<PathBuf>,
    watcher: Option<FolderWatcher>,
    /// Analyse ReplayGain en cours.
    analysis: Option<replaygain::Analysis>,
    /// Couleurs tirées de la pochette en cours.
    accent: Option<Accent>,
    mini: Option<MiniWindow>,
    favorites: HashSet<PathBuf>,
    play_counter: PlayCounter,
    lyr: LyricsData,

    rows_model: Rc<VecModel<TrackRow>>,
    nav_model: Rc<VecModel<NavItem>>,
    pl_model: Rc<VecModel<PlaylistItem>>,
    albums_model: Rc<VecModel<AlbumCard>>,
    sources_model: Rc<VecModel<SourceDir>>,
    details_model: Rc<VecModel<KeyValue>>,
    queue_model: Rc<VecModel<QueueRow>>,
    queue_order: Vec<usize>,
    queue_cur: usize,
    mpris: Option<mpris::MprisHandle>,
    np_meta: Option<mpris::TrackMeta>,
    np_id: u64,
    /// Dernières infos de la piste en cours (pour les retraduire au changement de langue).
    np_details: Option<(PathBuf, TrackDetails)>,
}

pub fn run(
    win: AppWindow,
    db: Option<PathBuf>,
    launches: Option<UnixListener>,
) -> Result<(), Box<dyn std::error::Error>> {
    let db_path = match db {
        Some(p) => p,
        None => Library::default_path()?,
    };
    let lib = Library::open(&db_path)?;
    let prefs = Preferences::load();
    let favorites = lib.favorite_paths().unwrap_or_default();
    set_language(&prefs.language);

    let (player, events) = match Player::spawn() {
        Ok((p, ev)) => (Some(p), Some(ev)),
        Err(e) => {
            win.global::<AppState>().set_status(trf("Audio output unavailable: {e}", &[("e", &e.to_string())]).into());
            (None, None)
        }
    };

    let rows_model = Rc::new(VecModel::default());
    let nav_model = Rc::new(VecModel::default());
    let pl_model = Rc::new(VecModel::default());
    let albums_model = Rc::new(VecModel::default());
    let sources_model = Rc::new(VecModel::default());
    let details_model = Rc::new(VecModel::default());
    let queue_model = Rc::new(VecModel::default());
    {
        let s = win.global::<AppState>();
        s.set_rows(ModelRc::from(rows_model.clone()));
        s.set_nav(ModelRc::from(nav_model.clone()));
        s.set_playlists(ModelRc::from(pl_model.clone()));
        s.set_albums(ModelRc::from(albums_model.clone()));
        s.set_sources(ModelRc::from(sources_model.clone()));
        s.set_np_details(ModelRc::from(details_model.clone()));
        s.set_queue(ModelRc::from(queue_model.clone()));
    }

    let app = Rc::new(RefCell::new(App {
        win: win.as_weak(),
        db_path,
        lib,
        prefs,
        player,
        covers: CoverWorker::spawn(),
        view: View::All,
        query: String::new(),
        sort: SortKey::Artist,
        album_sort: 0,
        shown: Vec::new(),
        queue: Vec::new(),
        session: SessionStore::default(),
        play_context: PlayContext::All,
        current_index: None,
        playing_path: None,
        state: PlaybackState::Stopped,
        duration: 0.0,
        last_pos_sec: u64::MAX,
        muted: false,
        expanded: HashSet::new(),
        nav_nodes: Vec::new(),
        playlists: Vec::new(),
        grid_albums: Vec::new(),
        grid_gen: 0,
        header_gen: 0,
        scroll_token: 0,
        select_anchor: None,
        dialog: Dialog::None,
        scanning: false,
        pending_scan: BTreeSet::new(),
        watcher: None,
        analysis: None,
        accent: None,
        mini: None,
        favorites,
        play_counter: PlayCounter::default(),
        lyr: LyricsData::new(),
        rows_model,
        nav_model,
        pl_model,
        albums_model,
        sources_model,
        details_model,
        queue_model,
        queue_order: Vec::new(),
        queue_cur: 0,
        mpris: None,
        np_meta: None,
        np_id: 0,
        np_details: None,
    }));
    APP.with(|a| *a.borrow_mut() = Some(app.clone()));

    // Événements du moteur audio -> thread de l'interface.
    if let Some(events) = events {
        thread::spawn(move || {
            for ev in events {
                with_app(move |app| app.on_event(ev));
            }
        });
    }

    {
        let a = app.borrow();
        let st = win.global::<LyricsState>();
        a.lyr.attach_models(&st);
        wiring::wire_lyrics(&st, &app);
    }
    wiring::wire_window(&win, &app);
    // Fermer la fenêtre principale ferme aussi la fenêtre détachée des paroles.
    {
        let app = app.clone();
        win.window().on_close_requested(move || {
            app.borrow_mut().lyr_close_window();
            slint::CloseRequestResponse::HideWindow
        });
    }
    // Touches média globales / intégration du bureau (MPRIS).
    app.borrow_mut().mpris = Some(mpris::start(|cmd| with_app(move |a| a.media_cmd(cmd))));
    app.borrow_mut().init();
    if let Some(listener) = launches {
        single_instance::listen(listener, |token| with_app(move |a| a.raise_window(token.as_deref())));
    }
    crate::icon::apply_when_ready(win.as_weak(), 50);
    win.run()?;
    app.borrow_mut().shutdown();
    Ok(())
}

impl App {
    fn with_state<R>(&self, f: impl FnOnce(&AppState<'_>) -> R) -> Option<R> {
        let win = self.win.upgrade()?;
        let s = win.global::<AppState>();
        Some(f(&s))
    }

    fn send(&self, cmd: Command) {
        if let Some(p) = &self.player {
            p.send(cmd);
        }
    }

    fn save_prefs(&self) {
        if let Err(e) = self.prefs.save() {
            eprintln!("singalong: {e}");
        }
    }

    /// Message temporaire dans la barre de lecture (effacé après 8 s s'il n'a pas changé).
    fn status(&self, msg: impl Into<String>) {
        let msg: String = msg.into();
        self.with_state(|s| s.set_status(msg.as_str().into()));
        let weak = self.win.clone();
        slint::Timer::single_shot(Duration::from_secs(8), move || {
            if let Some(w) = weak.upgrade() {
                let s = w.global::<AppState>();
                if s.get_status().as_str() == msg {
                    s.set_status("".into());
                }
            }
        });
    }

    fn init(&mut self) {
        let (shuffle, repeat, volume, panel) =
            (self.prefs.shuffle, self.prefs.repeat, self.prefs.volume, self.prefs.right_panel_open);
        self.with_state(|s| {
            s.set_shuffle(shuffle);
            s.set_repeat(repeat_index(repeat));
            s.set_volume(volume.min(1.0));
            s.set_right_panel_open(panel);
        });
        let off = self.prefs.lyrics_tap_offset_ms;
        self.lyr_apply(|s| s.set_tap_offset(off));
        self.mpris_send(mpris::Update::Shuffle(shuffle));
        self.mpris_send(mpris::Update::Repeat(repeat));
        self.mpris_send(mpris::Update::Volume(volume.min(1.0) as f64));
        self.send(Command::SetVolume(volume));
        self.send(Command::SetReplayGain(self.prefs.replay_gain));
        self.push_replay_gain_state();
        self.send(Command::SetShuffle(shuffle));
        self.send(Command::SetRepeat(repeat));

        self.watch_folders();

        // Fichiers disparus / disque remonté depuis la dernière fois.
        if let Err(e) = self.lib.refresh_availability() {
            self.status(trf("Library check failed: {e}", &[("e", &e.to_string())]));
        }

        // Reprise là où l'écoute s'est arrêtée ; à défaut, dernier album écouté, chargé en pause.
        let resumed = self.restore_session();
        if let Some(AlbumRef { album_artist, album }) = self.prefs.last_album.clone().filter(|_| !resumed) {
            if let Ok(tracks) = self.lib.tracks_of_album(&album_artist, &album) {
                let items: Vec<Item> = tracks.into_iter().map(Item::of_track).filter(Item::playable).collect();
                if !items.is_empty() {
                    self.expanded.insert(album_artist.clone());
                    self.view = View::Album(album_artist, album);
                    self.sort = SortKey::TrackNo;
                    self.queue = items;
                    let paths = self.queue.iter().map(|i| i.path.clone()).collect();
                    self.send(Command::SetQueue { tracks: paths, start: 0, autoplay: false });
                }
            }
        }
        self.refresh_all(true);

        if self.lib.track_count().unwrap_or(0) == 0 && self.prefs.library_dirs.is_empty() {
            self.view = View::Sources;
            self.refresh_all(true);
        } else if !self.prefs.library_dirs.is_empty() {
            // Rescan incrémental au lancement (rapide : seuls les fichiers modifiés sont relus).
            let dirs = self.prefs.library_dirs.clone();
            self.start_scan(dirs);
        }
    }

    fn shutdown(&mut self) {
        self.save_prefs();
        self.save_position();
        self.stop_analysis();
        self.player = None; // arrête proprement le thread audio
    }
}
