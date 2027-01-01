//! MPRIS (D-Bus) : touches média globales (précédent / lecture-pause / suivant) et intégration
//! du bureau (KDE Plasma : tooltip de la barre des tâches avec pochette et boutons, widget
//! multimédia ; GNOME, etc.). Le lecteur apparaît comme `org.mpris.MediaPlayer2.singalong`.

use std::sync::Arc;
use std::thread;

use mpris_server::{LoopStatus, Metadata, PlaybackStatus, Player, Time, TrackId};
use singalong_core::queue::RepeatMode;

/// Demandes venant du bureau (touches média, widgets, `playerctl`…).
#[derive(Debug, Clone)]
pub enum MediaCmd {
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    /// Déplacement relatif en microsecondes.
    SeekRelative(i64),
    /// Position absolue en microsecondes.
    SetPosition(i64),
    SetVolume(f64),
    SetShuffle(bool),
    SetRepeat(RepeatMode),
    Raise,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Playing,
    Paused,
    Stopped,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackMeta {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub length_us: i64,
    /// URL `file://` de la pochette.
    pub art_url: Option<String>,
}

/// Mises à jour envoyées au bureau.
#[derive(Debug, Clone)]
pub enum Update {
    Status(Status),
    Track(TrackMeta),
    Position(i64),
    Seeked(i64),
    Shuffle(bool),
    Repeat(RepeatMode),
    Volume(f64),
}

pub struct MprisHandle {
    tx: async_channel::Sender<Update>,
}

impl MprisHandle {
    pub fn send(&self, u: Update) {
        let _ = self.tx.try_send(u);
    }
}

/// `file:///chemin/avec%20espaces.png`
pub fn file_url(path: &std::path::Path) -> String {
    let mut out = String::from("file://");
    for b in path.to_string_lossy().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn metadata_of(t: &TrackMeta) -> Metadata {
    let mut b =
        Metadata::builder().title(t.title.clone()).album(t.album.clone()).length(Time::from_micros(t.length_us));
    if !t.artist.is_empty() {
        b = b.artist([t.artist.clone()]);
    }
    if let Some(art) = &t.art_url {
        b = b.art_url(art.clone());
    }
    if let Ok(id) = TrackId::try_from(format!("/org/singalong/track/{}", t.id)) {
        b = b.trackid(id);
    }
    b.build()
}

/// Démarre le serveur MPRIS dans un thread dédié. Si D-Bus est indisponible, rien ne se passe
/// (un message est affiché sur la sortie d'erreur).
pub fn start(on_cmd: impl Fn(MediaCmd) + Send + Sync + 'static) -> MprisHandle {
    let (tx, rx) = async_channel::unbounded::<Update>();
    let cmd: Arc<dyn Fn(MediaCmd) + Send + Sync> = Arc::new(on_cmd);

    let _ = thread::Builder::new().name("mpris".into()).spawn(move || {
        futures_lite::future::block_on(async move {
            let player = match Player::builder("singalong")
                .identity("SingAlong")
                .desktop_entry("singalong")
                .can_play(true)
                .can_pause(true)
                .can_go_next(true)
                .can_go_previous(true)
                .can_seek(true)
                .can_raise(true)
                .can_quit(true)
                .build()
                .await
            {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("MPRIS indisponible : {e}");
                    return;
                }
            };

            macro_rules! on {
                ($connect:ident, [$($a:pat_param),*] => $body:expr) => {{
                    let cmd = cmd.clone();
                    player.$connect(move |_, $($a),*| {
                        let c: MediaCmd = $body;
                        cmd(c)
                    });
                }};
            }
            on!(connect_play, [] => MediaCmd::Play);
            on!(connect_pause, [] => MediaCmd::Pause);
            on!(connect_play_pause, [] => MediaCmd::PlayPause);
            on!(connect_stop, [] => MediaCmd::Stop);
            on!(connect_next, [] => MediaCmd::Next);
            on!(connect_previous, [] => MediaCmd::Previous);
            on!(connect_raise, [] => MediaCmd::Raise);
            on!(connect_quit, [] => MediaCmd::Quit);
            on!(connect_seek, [offset] => MediaCmd::SeekRelative(offset.as_micros()));
            on!(connect_set_position, [_id, pos] => MediaCmd::SetPosition(pos.as_micros()));
            on!(connect_set_volume, [v] => MediaCmd::SetVolume(v));
            on!(connect_set_shuffle, [on] => MediaCmd::SetShuffle(on));
            on!(connect_set_loop_status, [l] => MediaCmd::SetRepeat(match l {
                LoopStatus::None => RepeatMode::Off,
                LoopStatus::Track => RepeatMode::One,
                LoopStatus::Playlist => RepeatMode::All,
            }));

            let run = player.run();
            let updates = async {
                while let Ok(u) = rx.recv().await {
                    let _ = match u {
                        Update::Status(s) => {
                            player
                                .set_playback_status(match s {
                                    Status::Playing => PlaybackStatus::Playing,
                                    Status::Paused => PlaybackStatus::Paused,
                                    Status::Stopped => PlaybackStatus::Stopped,
                                })
                                .await
                        }
                        Update::Track(t) => player.set_metadata(metadata_of(&t)).await,
                        Update::Position(us) => {
                            player.set_position(Time::from_micros(us));
                            Ok(())
                        }
                        Update::Seeked(us) => {
                            player.set_position(Time::from_micros(us));
                            player.seeked(Time::from_micros(us)).await
                        }
                        Update::Shuffle(b) => player.set_shuffle(b).await,
                        Update::Repeat(r) => {
                            player
                                .set_loop_status(match r {
                                    RepeatMode::Off => LoopStatus::None,
                                    RepeatMode::One => LoopStatus::Track,
                                    RepeatMode::All => LoopStatus::Playlist,
                                })
                                .await
                        }
                        Update::Volume(v) => player.set_volume(v).await,
                    };
                }
            };
            futures_lite::future::zip(run, updates).await;
        });
    });
    MprisHandle { tx }
}
