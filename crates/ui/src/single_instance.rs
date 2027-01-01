//! Une seule instance par session : la première garde un verrou et écoute un socket Unix ;
//! les suivantes lui demandent de passer au premier plan puis se ferment.

use std::fs::File;
use std::fs::OpenOptions;
use std::fs::TryLockError;
use std::io;
use std::io::Read;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

/// Tant qu'il existe, aucune autre instance ne démarre. Le système libère le verrou même après
/// un arrêt brutal.
pub struct Guard {
    _lock: File,
}

pub enum Instance {
    /// Première instance. `listener` reçoit une connexion par lancement ultérieur.
    First { guard: Guard, listener: UnixListener },
    /// Une instance tourne déjà et a été prévenue.
    AlreadyRunning,
}

/// Dossier de session (`$XDG_RUNTIME_DIR`), à défaut le dossier temporaire propre à l'utilisateur.
fn runtime_dir() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => {
            let user = std::env::var("USER").unwrap_or_default();
            std::env::temp_dir().join(format!("singalong-{user}"))
        }
    }
}

/// Jeton d'activation Wayland donné par le bureau au programme qu'il lance.
fn activation_token() -> Option<String> {
    std::env::var("XDG_ACTIVATION_TOKEN").ok().filter(|t| !t.is_empty())
}

pub fn acquire() -> io::Result<Instance> {
    acquire_in(&runtime_dir(), activation_token().as_deref())
}

fn acquire_in(dir: &Path, token: Option<&str>) -> io::Result<Instance> {
    std::fs::create_dir_all(dir)?;
    let socket = dir.join("singalong.sock");
    let lock = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("singalong.lock"))?;
    match lock.try_lock() {
        Ok(()) => {
            // Le verrou est à nous : un socket présent est le reste d'une exécution précédente.
            let _ = std::fs::remove_file(&socket);
            let listener = UnixListener::bind(&socket)?;
            Ok(Instance::First { guard: Guard { _lock: lock }, listener })
        }
        Err(TryLockError::WouldBlock) => {
            notify(&socket, token);
            Ok(Instance::AlreadyRunning)
        }
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// La connexion vaut demande, son contenu est le jeton (éventuellement vide). Quelques essais : l'autre instance vient peut-être de démarrer.
fn notify(socket: &Path, token: Option<&str>) {
    for _ in 0..20 {
        if let Ok(mut stream) = UnixStream::connect(socket) {
            let _ = stream.write_all(token.unwrap_or_default().as_bytes());
            return;
        }
        thread::sleep(Duration::from_millis(50));
    }
    eprintln!("singalong: déjà lancé, mais injoignable");
}

fn read_token(stream: UnixStream) -> Option<String> {
    // Borné en temps et en taille : un client bloqué ne doit pas retenir les suivants.
    stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    let mut token = String::new();
    stream.take(4096).read_to_string(&mut token).ok()?;
    Some(token).filter(|t| !t.is_empty())
}

/// Appelle `on_launch` (depuis un thread dédié) à chaque lancement ultérieur.
pub fn listen(listener: UnixListener, on_launch: impl Fn(Option<String>) + Send + 'static) {
    let _ = thread::Builder::new().name("single-instance".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            on_launch(read_token(stream));
        }
    });
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn second_launch_is_refused_and_wakes_the_first() {
        let dir = tempfile::tempdir().unwrap();
        let Instance::First { guard, listener } = acquire_in(dir.path(), None).unwrap() else { panic!("premier") };
        let (tx, rx) = mpsc::channel();
        listen(listener, move |token| tx.send(token).unwrap());

        for token in [Some("jeton-1"), None] {
            assert!(matches!(acquire_in(dir.path(), token).unwrap(), Instance::AlreadyRunning));
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap().as_deref(), token);
        }

        // Après fermeture, le socket resté sur disque ne gêne pas.
        drop(guard);
        assert!(matches!(acquire_in(dir.path(), None).unwrap(), Instance::First { .. }));
    }
}
