//! Analyse ReplayGain 2.0 (EBU R128, référence -18 LUFS) des pistes dont les tags sont absents
//! ou vides. Seuls les champs manquants sont écrits ; les valeurs existantes ne changent pas.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

use ebur128::{EbuR128, Mode};
use lofty::config::{ParseOptions, WriteOptions};
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{ItemKey, Tag};
use rodio::{Decoder, Source};

use crate::error::{Error, Result};
use crate::i18n::tr;
use crate::library::Track;

mod write;

/// Niveau visé par ReplayGain 2.0, en LUFS.
const REFERENCE_LUFS: f64 = -18.0;

/// Champs absents ou vides dans tous les tags du fichier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Missing {
    track_gain: bool,
    track_peak: bool,
    album_gain: bool,
    album_peak: bool,
}

fn missing(path: &Path) -> Result<Missing> {
    let tagged = lofty::read_from_path(path)?;
    let empty = |key: ItemKey| !tagged.tags().iter().any(|t| t.get_string(&key).is_some_and(|v| !v.trim().is_empty()));
    Ok(Missing {
        track_gain: empty(ItemKey::ReplayGainTrackGain),
        track_peak: empty(ItemKey::ReplayGainTrackPeak),
        album_gain: empty(ItemKey::ReplayGainAlbumGain),
        album_peak: empty(ItemKey::ReplayGainAlbumPeak),
    })
}

/// Mesure d'une piste décodée.
struct Measure {
    state: EbuR128,
    peak: f64,
}

/// Décode tout le fichier. `None` si l'analyse a été interrompue.
fn measure(path: &Path, cancel: &AtomicBool) -> Result<Option<Measure>> {
    let audio = |e: &dyn std::fmt::Display| Error::Audio(e.to_string());
    let mut source = Decoder::try_from(File::open(path)?).map_err(|e| audio(&e))?;
    let channels = source.channels();
    let mode = Mode::I | Mode::SAMPLE_PEAK | Mode::HISTOGRAM;
    let mut state = EbuR128::new(channels.into(), source.sample_rate(), mode).map_err(|e| audio(&e))?;
    let chunk = usize::from(channels) * 4096;
    let mut buffer: Vec<f32> = Vec::with_capacity(chunk);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        buffer.clear();
        buffer.extend(source.by_ref().take(chunk));
        // Une trame incomplète (fichier tronqué) est ignorée.
        buffer.truncate(buffer.len() - buffer.len() % usize::from(channels));
        if buffer.is_empty() {
            break;
        }
        state.add_frames_f32(&buffer).map_err(|e| audio(&e))?;
    }
    let mut peak = 0f64;
    for channel in 0..u32::from(channels) {
        peak = peak.max(state.sample_peak(channel).map_err(|e| audio(&e))?);
    }
    Ok(Some(Measure { state, peak }))
}

/// Gain à appliquer pour atteindre la référence. `None` pour un silence (ou un extrait trop court).
fn gain(loudness: std::result::Result<f64, ebur128::Error>) -> Option<f64> {
    loudness.ok().map(|l| REFERENCE_LUFS - l).filter(|g| g.is_finite() && g.abs() <= 60.0)
}

/// Valeurs à écrire dans un fichier ; `None` = ne pas toucher au champ.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Values {
    track_gain: Option<f64>,
    track_peak: Option<f64>,
    album_gain: Option<f64>,
    album_peak: Option<f64>,
}

impl Values {
    fn fields(&self) -> Vec<(&'static str, String)> {
        let db = |g: f64| format!("{g:.2} dB");
        let amplitude = |p: f64| format!("{p:.6}");
        [
            ("REPLAYGAIN_TRACK_GAIN", self.track_gain.map(db)),
            ("REPLAYGAIN_TRACK_PEAK", self.track_peak.map(amplitude)),
            ("REPLAYGAIN_ALBUM_GAIN", self.album_gain.map(db)),
            ("REPLAYGAIN_ALBUM_PEAK", self.album_peak.map(amplitude)),
        ]
        .into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
        .collect()
    }
}

/// Pistes à traiter ensemble : un album, ou une piste isolée.
struct Job {
    tracks: Vec<(PathBuf, Missing)>,
    /// Gain d'album à calculer (il manque à au moins une piste et tout l'album est lisible).
    album: bool,
}

#[derive(Debug, Default)]
pub struct Report {
    /// Fichiers dont les tags ont été complétés.
    pub updated: usize,
    /// Pistes silencieuses ou trop courtes pour être mesurées.
    pub unmeasurable: usize,
    pub errors: Vec<(PathBuf, String)>,
    pub cancelled: bool,
}

/// Regroupe les pistes par album et ne garde que ce qui a des valeurs manquantes.
fn plan(tracks: &[Track], cancel: &AtomicBool, report: &mut Report) -> Vec<Job> {
    let mut groups: BTreeMap<(&str, &str, i64), Vec<&Track>> = BTreeMap::new();
    for track in tracks {
        let key = if track.album.is_empty() {
            ("", "", track.id)
        } else {
            (track.album_artist.as_str(), track.album.as_str(), 0)
        };
        groups.entry(key).or_default().push(track);
    }

    let mut jobs = Vec::new();
    for ((_, album_name, _), group) in groups {
        let mut readable = Vec::new();
        let mut complete = true;
        for track in &group {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            if !track.available {
                complete = false;
                continue;
            }
            match missing(&track.path) {
                Ok(m) => readable.push((track.path.clone(), m)),
                Err(e) => {
                    complete = false;
                    report.errors.push((track.path.clone(), e.to_string()));
                }
            }
        }
        let album = !album_name.is_empty() && complete && readable.iter().any(|(_, m)| m.album_gain);
        if !album {
            readable.retain(|(_, m)| m.track_gain);
        }
        if !readable.is_empty() {
            jobs.push(Job { tracks: readable, album });
        }
    }
    jobs
}

fn run_job(job: &Job, cancel: &AtomicBool, report: &Mutex<Report>, advance: &dyn Fn()) {
    let mut measured = Vec::new();
    let mut complete = true;
    for (path, missing) in &job.tracks {
        let result = measure(path, cancel);
        match result {
            Ok(Some(m)) => measured.push((path, *missing, m)),
            Ok(None) => return,
            Err(e) => {
                complete = false;
                lock(report).errors.push((path.clone(), e.to_string()));
            }
        }
        advance();
    }

    let album = (job.album && complete)
        .then(|| {
            let loudness = EbuR128::loudness_global_multiple(measured.iter().map(|(_, _, m)| &m.state));
            let peak = measured.iter().fold(0f64, |p, (_, _, m)| p.max(m.peak));
            gain(loudness).map(|g| (g, peak))
        })
        .flatten();

    for (path, missing, m) in &measured {
        let track = gain(m.state.loudness_global());
        if track.is_none() {
            lock(report).unmeasurable += 1;
        }
        let values = Values {
            track_gain: track.filter(|_| missing.track_gain),
            track_peak: track.filter(|_| missing.track_peak).map(|_| m.peak),
            album_gain: album.filter(|_| missing.album_gain).map(|(g, _)| g),
            album_peak: album.filter(|_| missing.album_peak).map(|(_, p)| p),
        };
        // Rien de nouveau à apporter au-delà des crêtes : le fichier n'est pas réécrit.
        if values.track_gain.is_none() && values.album_gain.is_none() {
            continue;
        }
        let written = write::write(path, &values.fields());
        let mut report = lock(report);
        match written {
            Ok(()) => report.updated += 1,
            Err(e) => report.errors.push(((*path).clone(), e.to_string())),
        }
    }
}

fn lock(report: &Mutex<Report>) -> std::sync::MutexGuard<'_, Report> {
    report.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Analyse les pistes aux tags incomplets et écrit les valeurs dans les fichiers. Bloquant :
/// à lancer hors du thread de l'interface. `progress(faites, total)` est appelé depuis les
/// threads d'analyse. Un cœur reste libre pour la lecture.
pub fn analyze(tracks: &[Track], cancel: &AtomicBool, progress: &(dyn Fn(usize, usize) + Sync)) -> Report {
    let mut report = Report::default();
    let jobs = plan(tracks, cancel, &mut report);
    let total: usize = jobs.iter().map(|j| j.tracks.len()).sum();
    let report = Mutex::new(report);
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let workers = thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1).max(1));
    if total > 0 {
        progress(0, total);
    }
    thread::scope(|scope| {
        for _ in 0..workers.min(jobs.len()) {
            scope.spawn(|| {
                let advance = || progress(done.fetch_add(1, Ordering::Relaxed) + 1, total);
                while !cancel.load(Ordering::Relaxed) {
                    let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    run_job(job, cancel, &report, &advance);
                }
            });
        }
    });
    let mut report = report.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    report.cancelled = cancel.load(Ordering::Relaxed);
    report
}

#[cfg(test)]
mod tests;
