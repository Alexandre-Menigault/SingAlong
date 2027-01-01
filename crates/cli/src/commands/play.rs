//! Lecture interactive au clavier.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use singalong_core::library::Library;
use singalong_core::player::{Command, Event, PlaybackState, Player};
use singalong_core::prefs::{AlbumRef, Preferences};
use singalong_core::Error;

use crate::args::RepeatArg;
use crate::util::{find_playlist, gather, open_lib};
use crate::Res;

pub(crate) fn play(
    db: Option<&Path>,
    paths: Vec<PathBuf>,
    search: Option<String>,
    playlist: Option<String>,
    shuffle: Option<bool>,
    repeat: Option<RepeatArg>,
) -> Res<()> {
    let lib = open_lib(db)?;
    let mut prefs = Preferences::load();
    let mut files = gather(&lib, paths, search)?;
    if let Some(key) = playlist {
        let pl = find_playlist(&lib, &key)?;
        files.extend(lib.playlist_paths(pl.id)?);
        prefs.last_playlist = Some(pl.id);
    }
    if let Some(s) = shuffle {
        prefs.shuffle = s;
    }
    if let Some(r) = repeat {
        prefs.repeat = r.into();
    }
    play_files(&lib, files, prefs)?;

    Ok(())
}

pub(crate) fn resume(db: Option<&Path>) -> Res<()> {
    let lib = open_lib(db)?;
    let mut prefs = Preferences::load();
    let Some(AlbumRef { album_artist, album }) = prefs.last_album.clone() else {
        return Err(Error::Invalid("aucun album écouté récemment".into()));
    };
    let files: Vec<PathBuf> =
        lib.tracks_of_album(&album_artist, &album)?.into_iter().filter(|t| t.available).map(|t| t.path).collect();
    if files.is_empty() {
        return Err(Error::Invalid(format!("« {album} » ({album_artist}) n'est plus disponible")));
    }
    println!("Reprise de « {album} » — {album_artist}");
    prefs.last_playlist = None;
    play_files(&lib, files, prefs)?;

    Ok(())
}

fn play_files(lib: &Library, files: Vec<PathBuf>, mut prefs: Preferences) -> Res<()> {
    if files.is_empty() {
        eprintln!("Rien à jouer.");
        return Ok(());
    }

    // « Dernier album écouté » : mémorisé quand la liste est un album de la bibliothèque.
    {
        if let Ok(Some(first)) = lib.track_by_path(&files[0]) {
            let same_album = files.iter().all(|f| {
                matches!(lib.track_by_path(f), Ok(Some(t)) if t.album == first.album && t.album_artist == first.album_artist)
            });
            if same_album {
                prefs.last_album = Some(AlbumRef { album_artist: first.album_artist, album: first.album });
            }
        }
    }

    let (player, events) = Player::spawn()?;
    let tx = player.sender();
    tx.send(Command::SetVolume(prefs.volume)).ok();
    tx.send(Command::SetShuffle(prefs.shuffle)).ok();
    tx.send(Command::SetRepeat(prefs.repeat)).ok();
    tx.send(Command::SetQueue { tracks: files.clone(), start: 0, autoplay: true }).ok();

    println!("p pause/lecture · n suivant · b précédent · +/- volume · x aléatoire · r répétition · s <sec> aller à · q quitter");
    println!(
        "Aléatoire : {} · Répétition : {:?} · Volume : {:.0} %",
        prefs.shuffle,
        prefs.repeat,
        prefs.volume * 100.0
    );

    let prefs = Arc::new(Mutex::new(prefs));
    spawn_keyboard(Arc::clone(&prefs), tx.clone());

    let mut last_sec = u64::MAX;
    for ev in events {
        match ev {
            Event::TrackStarted { index } => {
                println!("\n▶ [{}/{}] {}", index + 1, files.len(), files[index].display())
            }
            Event::Position(p) if p.as_secs() != last_sec => {
                last_sec = p.as_secs();
                print!("\r  {}:{:02}   ", last_sec / 60, last_sec % 60);
                std::io::stdout().flush().ok();
            }
            Event::StateChanged(s) => println!(
                "\n[{}]",
                match s {
                    PlaybackState::Playing => "lecture",
                    PlaybackState::Paused => "pause",
                    PlaybackState::Stopped => "arrêt",
                }
            ),
            Event::Error { path, message } => {
                eprintln!("\n! {} {message}", path.map(|p| p.display().to_string()).unwrap_or_default())
            }
            Event::QueueEnded => {
                println!("\nFin de la file.");
                tx.send(Command::Shutdown).ok();
            }
            Event::Position(_) | Event::Released | Event::QueueOrder { .. } => {}
        }
    }

    // Sauvegarde des préférences (volume, aléatoire, répétition, dernier album/playlist).
    prefs.lock().unwrap_or_else(PoisonError::into_inner).save()?;
    Ok(())
}

/// Lit les commandes clavier (une par ligne) et les transmet au moteur audio.
fn spawn_keyboard(shared: Arc<Mutex<Preferences>>, input_tx: Sender<Command>) {
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let line = line.trim();
            // Un verrou empoisonné ne rend pas les préférences inutilisables.
            let mut p = shared.lock().unwrap_or_else(PoisonError::into_inner);
            let cmd = match line {
                "p" => Command::Toggle,
                "n" => Command::Next,
                "b" => Command::Previous,
                "+" | "-" => {
                    let delta = if line == "+" { 0.1 } else { -0.1 };
                    p.volume = (((p.volume + delta) * 10.0).round() / 10.0).clamp(0.0, 2.0);
                    println!("Volume : {:.0} %", p.volume * 100.0);
                    Command::SetVolume(p.volume)
                }
                "x" => {
                    p.shuffle = !p.shuffle;
                    println!("Aléatoire : {}", p.shuffle);
                    Command::SetShuffle(p.shuffle)
                }
                "r" => {
                    p.repeat = p.repeat.cycle();
                    println!("Répétition : {:?}", p.repeat);
                    Command::SetRepeat(p.repeat)
                }
                "q" => Command::Shutdown,
                l if l.starts_with("s ") => match l[2..].trim().parse::<f32>() {
                    Ok(s) => Command::Seek(Duration::from_secs_f32(s)),
                    Err(_) => continue,
                },
                _ => continue,
            };
            drop(p);
            let quit = matches!(cmd, Command::Shutdown);
            let _ = input_tx.send(cmd);
            if quit {
                break;
            }
        }
    });
}
