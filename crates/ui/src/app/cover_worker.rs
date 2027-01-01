//! Pochettes : décodage dans un thread dédié, puis application à l'interface.

use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;

use singalong_core::covers::Accent;
use singalong_core::covers::CoverCache;
use singalong_core::covers::Thumb;
use slint::Image;
use slint::Model;
use slint::Rgba8Pixel;
use slint::SharedPixelBuffer;

use super::with_app;
use super::App;
use crate::mpris;

#[derive(Clone, Copy)]
pub(super) enum CoverKind {
    Grid { gen: u64, index: usize },
    Header { gen: u64 },
    NowPlaying,
}

pub(super) struct CoverJob {
    pub(super) kind: CoverKind,
    pub(super) tracks: Vec<PathBuf>,
}

/// Messages du thread des pochettes, traités dans l'ordre d'envoi.
enum Message {
    Load(CoverJob),
    /// Des fichiers ont pu changer : les dossiers seront relus.
    ForgetFolders,
}

pub(super) struct CoverWorker {
    tx: Sender<Message>,
    pub(super) latest_grid: Arc<AtomicU64>,
    pub(super) latest_header: Arc<AtomicU64>,
}

impl CoverWorker {
    pub(super) fn request(&self, job: CoverJob) {
        // Le thread ne s'arrête qu'avec l'application : un échec d'envoi est sans conséquence.
        let _ = self.tx.send(Message::Load(job));
    }

    /// Les demandes suivantes reliront les images des dossiers.
    pub(super) fn forget_folders(&self) {
        let _ = self.tx.send(Message::ForgetFolders);
    }

    pub(super) fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Message>();
        let latest_grid = Arc::new(AtomicU64::new(0));
        let latest_header = Arc::new(AtomicU64::new(0));
        let (lg, lh) = (latest_grid.clone(), latest_header.clone());
        thread::Builder::new()
            .name("covers".into())
            .spawn(move || {
                let cache = CoverCache::new();
                for message in rx {
                    let job = match message {
                        Message::Load(job) => job,
                        Message::ForgetFolders => {
                            cache.forget_folders();
                            continue;
                        }
                    };
                    // Les demandes d'une vue déjà quittée sont ignorées.
                    let stale = match job.kind {
                        CoverKind::Grid { gen, .. } => gen < lg.load(Ordering::Relaxed),
                        CoverKind::Header { gen } => gen < lh.load(Ordering::Relaxed),
                        CoverKind::NowPlaying => false,
                    };
                    if stale || job.tracks.is_empty() {
                        continue;
                    }
                    let thumb = match job.kind {
                        CoverKind::NowPlaying => cache.track_thumb(&job.tracks[0], 512),
                        CoverKind::Header { .. } => cache.album_thumb(&job.tracks, 360),
                        CoverKind::Grid { .. } => cache.album_thumb(&job.tracks, 320),
                    };
                    // Pochette de la piste en cours : exportée en PNG pour MPRIS (tooltip KDE…).
                    let art = match job.kind {
                        CoverKind::NowPlaying => thumb.as_ref().and_then(|t| cache.export_art(&job.tracks[0], t)),
                        _ => None,
                    };
                    // … et floutée ici, hors du thread d'interface, pour le fond des paroles.
                    let backdrop = match job.kind {
                        CoverKind::NowPlaying => thumb.as_ref().and_then(Thumb::backdrop),
                        _ => None,
                    };
                    let accent = match job.kind {
                        CoverKind::NowPlaying => thumb.as_ref().and_then(Thumb::accent),
                        _ => None,
                    };
                    let (kind, first) = (job.kind, job.tracks.first().cloned());
                    with_app(move |app| app.apply_cover(kind, first, thumb, art, backdrop, accent));
                }
            })
            .expect("thread des pochettes");
        Self { tx, latest_grid, latest_header }
    }
}

fn to_image(t: &Thumb) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&t.rgba, t.width, t.height))
}

impl App {
    fn apply_cover(
        &mut self,
        kind: CoverKind,
        path: Option<PathBuf>,
        thumb: Option<Thumb>,
        art: Option<PathBuf>,
        backdrop: Option<Thumb>,
        accent: Option<Accent>,
    ) {
        match kind {
            CoverKind::Grid { gen, index } => {
                if gen != self.grid_gen {
                    return;
                }
                if let (Some(t), Some(mut card)) = (thumb, self.albums_model.row_data(index)) {
                    card.cover = to_image(&t);
                    card.has_cover = true;
                    self.albums_model.set_row_data(index, card);
                }
            }
            CoverKind::Header { gen } => {
                if gen == self.header_gen {
                    self.with_state(|s| match &thumb {
                        Some(t) => {
                            s.set_view_cover(to_image(t));
                            s.set_view_has_cover(true);
                        }
                        None => s.set_view_has_cover(false),
                    });
                }
            }
            CoverKind::NowPlaying => {
                if self.playing_path.as_deref() == path.as_deref() {
                    self.with_state(|s| match &thumb {
                        Some(t) => {
                            s.set_np_cover(to_image(t));
                            s.set_np_has_cover(true);
                        }
                        None => s.set_np_has_cover(false),
                    });
                    self.accent = accent;
                    self.apply_accent();
                    self.mini_set_cover(thumb.as_ref().map(to_image));
                    // Le même voile que celui posé par l'interface sert à choisir la couleur du texte.
                    let shade = self.lyr_backdrop_shade();
                    self.lyr_set_backdrop(backdrop.map(|b| (to_image(&b), b.is_dark(shade))));
                    // Même piste, avec la pochette : mise à jour des métadonnées MPRIS.
                    if let Some(meta) = self.np_meta.as_mut() {
                        meta.art_url = art.as_deref().map(mpris::file_url);
                        let m = meta.clone();
                        self.mpris_send(mpris::Update::Track(m));
                    }
                }
            }
        }
    }
}
