//! Moteur de lecture : un thread dédié possède le flux de sortie (non `Send`)
//! et la file de lecture. L'UI lui envoie des `Command` et reçoit des `Event`.
//!
//! Lecture en continu / gapless : la piste suivante est toujours déjà ajoutée
//! à la file du `Sink` pendant que la courante joue.

use crate::i18n::{tr, trf};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};

use crate::error::{Error, Result};
use crate::queue::{RepeatMode, Sequencer};
use crate::replaygain::{self, ReplayGainMode};

#[derive(Debug, Clone)]
pub enum Command {
    /// Remplace la file de lecture et démarre à l'index `start`.
    SetQueue {
        tracks: Vec<PathBuf>,
        start: usize,
        autoplay: bool,
    },
    /// Recharge une file enregistrée, en pause à `position` dans la piste `start`.
    Restore {
        tracks: Vec<PathBuf>,
        order: Vec<usize>,
        start: usize,
        position: Duration,
    },
    /// Ajoute des pistes à la fin de la file, sans toucher à la lecture en cours. Lecteur
    /// arrêté : la première ajoutée est chargée, en pause.
    Enqueue(Vec<PathBuf>),
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Previous,
    Seek(Duration),
    /// Arrête la lecture et ferme tous les fichiers ouverts (réponse : `Event::Released`),
    /// pour pouvoir les modifier sans risque. La file est conservée.
    Release,
    /// Joue tout de suite la piste d'index source `src` de la file.
    PlayIndex(usize),
    /// Déplace une piste à venir (indices relatifs à la liste « à venir », 0 = prochaine).
    MoveUpcoming {
        from: usize,
        to: usize,
    },
    /// 0.0 ..= 1.0 (au-delà = amplification).
    SetVolume(f32),
    SetShuffle(bool),
    SetRepeat(RepeatMode),
    /// Normalisation du volume ; appliquée aussitôt, à la piste en cours comprise.
    SetReplayGain(ReplayGainMode),
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
}

#[derive(Debug, Clone)]
pub enum Event {
    StateChanged(PlaybackState),
    /// Index de la piste qui vient de démarrer, dans la liste donnée à `SetQueue`
    /// (indépendant de l'ordre aléatoire).
    TrackStarted {
        index: usize,
    },
    /// Position dans la piste courante, émise ~25 fois par seconde pendant la lecture.
    Position(Duration),
    QueueEnded,
    /// Tous les fichiers sont fermés (réponse à `Command::Release`).
    Released,
    /// Ordre de lecture (indices source) et position de la piste courante dans cet ordre.
    QueueOrder {
        order: Vec<usize>,
        current_pos: usize,
    },
    /// Erreur non fatale (fichier introuvable/illisible : la piste est sautée).
    Error {
        path: Option<PathBuf>,
        message: String,
    },
}

pub struct Player {
    tx: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    pub fn spawn() -> Result<(Self, Receiver<Event>)> {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<()>>();

        let thread = thread::Builder::new().name("audio-engine".into()).spawn(move || match Engine::new(ev_tx) {
            Ok(mut engine) => {
                let _ = ready_tx.send(Ok(()));
                engine.run(cmd_rx);
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e));
            }
        })?;

        ready_rx.recv().map_err(|_| Error::Audio(tr("the audio engine stopped at startup")))??;
        Ok((Self { tx: cmd_tx, thread: Some(thread) }, ev_rx))
    }

    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }

    /// Clone de l'émetteur de commandes (pour un autre thread, ex. UI/entrées).
    pub fn sender(&self) -> Sender<Command> {
        self.tx.clone()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.tx.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Engine {
    stream: OutputStream,
    sink: Sink,
    events: Sender<Event>,
    seq: Sequencer,
    /// Dernière piste jouée (index source), pour « Play » après un arrêt.
    last_src: usize,
    state: PlaybackState,
    volume: f32,
    replay_gain: ReplayGainMode,
}

fn open(path: &Path) -> std::result::Result<Decoder<std::io::BufReader<File>>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    // `try_from(File)` renseigne la taille du fichier : sans elle, le déplacement dans la piste
    // (seek) échoue sur plusieurs formats (FLAC…).
    Decoder::try_from(file).map_err(|e| e.to_string())
}

impl Engine {
    fn new(events: Sender<Event>) -> Result<Self> {
        let stream =
            OutputStreamBuilder::open_default_stream().map_err(|e| Error::Audio(format!("sortie audio : {e}")))?;
        let sink = Sink::connect_new(stream.mixer());
        Ok(Self {
            stream,
            sink,
            events,
            seq: Sequencer::default(),
            last_src: 0,
            state: PlaybackState::Stopped,
            volume: 1.0,
            replay_gain: ReplayGainMode::Off,
        })
    }

    fn emit(&self, ev: Event) {
        let _ = self.events.send(ev);
    }

    fn set_state(&mut self, state: PlaybackState) {
        if self.state != state {
            self.state = state;
            self.emit(Event::StateChanged(state));
        }
    }

    fn run(&mut self, rx: Receiver<Command>) {
        loop {
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.tick();
        }
        self.sink.stop();
    }

    fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::SetQueue { tracks, start, autoplay } => {
                if tracks.is_empty() {
                    self.seq.set_queue(Vec::new(), 0);
                    self.stop();
                } else {
                    let pos = self.seq.set_queue(tracks, start);
                    self.load(pos, autoplay);
                }
            }
            Command::Restore { tracks, order, start, position } => {
                if tracks.is_empty() {
                    return;
                }
                let pos = self.seq.restore_queue(tracks, order, start);
                self.load(pos, false);
                // Si la piste voulue n'a pas pu être ouverte, on reste au début de la suivante.
                if self.seq.current().is_some_and(|c| c.src == start) && !position.is_zero() {
                    match self.sink.try_seek(position) {
                        Ok(()) => self.emit(Event::Position(position)),
                        Err(e) => self.emit(Event::Error {
                            path: None,
                            message: trf("could not resume: {e}", &[("e", &e.to_string())]),
                        }),
                    }
                }
            }
            Command::Play => match self.state {
                PlaybackState::Paused => {
                    self.sink.play();
                    self.set_state(PlaybackState::Playing);
                }
                PlaybackState::Stopped if !self.seq.is_empty() => {
                    let pos = self.seq.pos_of(self.last_src);
                    self.load(pos, true);
                }
                _ => {}
            },
            Command::Pause => {
                if self.state == PlaybackState::Playing {
                    self.sink.pause();
                    self.set_state(PlaybackState::Paused);
                }
            }
            Command::Toggle => match self.state {
                PlaybackState::Playing => self.handle(Command::Pause),
                _ => self.handle(Command::Play),
            },
            Command::Stop => self.stop(),
            Command::Next => {
                if self.seq.current().is_some() {
                    match self.seq.manual_next() {
                        Some(pos) => self.load(pos, self.state != PlaybackState::Paused),
                        None => {
                            self.stop();
                            self.emit(Event::QueueEnded);
                        }
                    }
                }
            }
            Command::Previous => {
                if self.seq.current().is_some() {
                    if self.sink.get_pos() > Duration::from_secs(3) {
                        self.seek(Duration::ZERO);
                    } else {
                        match self.seq.manual_prev() {
                            Some(pos) => self.load(pos, self.state != PlaybackState::Paused),
                            None => self.seek(Duration::ZERO),
                        }
                    }
                }
            }
            Command::Seek(pos) => self.seek(pos),
            Command::Enqueue(tracks) => self.enqueue(tracks),
            Command::Release => {
                self.stop();
                self.emit(Event::Released);
            }
            Command::PlayIndex(src) => {
                if src < self.seq.track_count() {
                    let pos = self.seq.pos_of(src);
                    self.load(pos, true);
                }
            }
            Command::MoveUpcoming { from, to } => {
                if self.seq.move_upcoming(from, to) {
                    self.rebuild_preload();
                }
                self.emit_order();
            }
            Command::SetVolume(v) => {
                self.volume = v.max(0.0);
                self.sink.set_volume(self.volume);
            }
            // Ces deux réglages s'appliquent à partir de la piste préchargée :
            // la piste en cours et la suivante déjà dans le lecteur ne sont pas touchées.
            Command::SetShuffle(on) => {
                self.seq.set_shuffle(on);
                self.emit_order();
            }
            Command::SetRepeat(r) => self.seq.set_repeat(r),
            Command::SetReplayGain(mode) => {
                if mode != self.replay_gain {
                    self.replay_gain = mode;
                    self.rebuild_preload(); // le gain est fixé à l'ouverture de chaque piste
                }
            }
            Command::Shutdown => {}
        }
    }

    fn enqueue(&mut self, tracks: Vec<PathBuf>) {
        if tracks.is_empty() {
            return;
        }
        let (first, stale_preload) = self.seq.enqueue(tracks);
        if self.state == PlaybackState::Stopped {
            let pos = self.seq.pos_of(first);
            self.load(pos, false);
            return;
        }
        if stale_preload {
            self.rebuild_preload();
        } else {
            self.refill(); // la piste en cours était la dernière : précharger la nouvelle
        }
        self.emit_order();
    }

    fn emit_order(&self) {
        if let Some(current_pos) = self.seq.current_pos() {
            self.emit(Event::QueueOrder { order: self.seq.order().to_vec(), current_pos });
        }
    }

    /// Refait le préchargement (piste courante + suivante) après un changement de « la suivante »,
    /// sans changer de piste : la lecture reprend à la même position.
    fn rebuild_preload(&mut self) {
        let Some(cur) = self.seq.current() else { return };
        let pos = self.sink.get_pos();
        let was_playing = self.state == PlaybackState::Playing;
        self.sink.stop();
        self.sink = Sink::connect_new(self.stream.mixer());
        self.sink.set_volume(self.volume);
        self.sink.pause();
        self.seq.restart_at(cur.pos);
        self.refill();
        if self.seq.current().is_none() {
            self.set_state(PlaybackState::Stopped);
            self.emit(Event::QueueEnded);
            return;
        }
        if pos > Duration::from_millis(50) {
            if let Err(e) = self.sink.try_seek(pos) {
                self.emit(Event::Error { path: None, message: trf("could not resume: {e}", &[("e", &e.to_string())]) });
            }
        }
        if was_playing {
            self.sink.play();
        }
    }

    fn seek(&mut self, pos: Duration) {
        if self.seq.current().is_none() {
            return;
        }
        if let Err(e) = self.sink.try_seek(pos) {
            self.emit(Event::Error { path: None, message: trf("could not move: {e}", &[("e", &e.to_string())]) });
        }
    }

    fn stop(&mut self) {
        self.sink.stop();
        self.seq.clear_loaded();
        self.set_state(PlaybackState::Stopped);
    }

    /// Repart d'un `Sink` neuf à la position `pos` de l'ordre de lecture.
    fn load(&mut self, pos: usize, play: bool) {
        self.sink.stop();
        self.sink = Sink::connect_new(self.stream.mixer());
        self.sink.set_volume(self.volume);
        self.sink.pause(); // on remplit avant de démarrer
        self.seq.restart_at(pos);
        self.refill();

        let Some(cur) = self.seq.current() else {
            self.set_state(PlaybackState::Stopped);
            self.emit(Event::QueueEnded);
            return;
        };
        self.last_src = cur.src;
        self.emit(Event::TrackStarted { index: cur.src });
        self.emit_order();
        if play {
            self.sink.play();
            self.set_state(PlaybackState::Playing);
        } else {
            self.set_state(PlaybackState::Paused);
        }
    }

    /// Garde la piste courante + la suivante dans le lecteur (lecture sans coupure).
    /// Les pistes illisibles sont signalées puis sautées.
    fn refill(&mut self) {
        let mut failures = 0;
        while self.seq.loaded_len() < 2 && failures < self.seq.len() + 2 {
            let Some(slot) = self.seq.candidate() else { break };
            let path = self.seq.path(slot.src).to_owned();
            match open(&path) {
                Ok(source) => {
                    let factor = match self.replay_gain {
                        ReplayGainMode::Off => 1.0,
                        mode => replaygain::read(&path).factor(mode),
                    };
                    self.sink.append(source.amplify(factor));
                    self.seq.confirm(slot);
                }
                Err(message) => {
                    failures += 1;
                    self.emit(Event::Error { path: Some(path), message });
                }
            }
        }
    }

    fn tick(&mut self) {
        if self.state == PlaybackState::Stopped {
            return;
        }
        // Une source terminée disparaît du compteur du lecteur : la suivante a pris le relais.
        if self.seq.advance_to(self.sink.len()) {
            self.refill();
            match self.seq.current() {
                Some(cur) => {
                    self.last_src = cur.src;
                    self.emit(Event::TrackStarted { index: cur.src });
                    self.emit_order();
                }
                None => {
                    self.set_state(PlaybackState::Stopped);
                    self.emit(Event::QueueEnded);
                    return;
                }
            }
        }
        if self.state == PlaybackState::Playing {
            self.emit(Event::Position(self.sink.get_pos()));
        }
    }
}
