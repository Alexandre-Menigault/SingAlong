//! Arguments de la ligne de commande.

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};
use singalong_core::library::SortKey;
use singalong_core::queue::RepeatMode;

#[derive(Parser)]
#[command(name = "singalong", about = "Cœur du lecteur audio (CLI de test)")]
pub(crate) struct Cli {
    /// Base SQLite (défaut : ~/.local/share/singalong/library.db)
    #[arg(long, global = true)]
    pub(crate) db: Option<PathBuf>,
    #[command(subcommand)]
    pub(crate) cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum SortArg {
    Artist,
    Album,
    Title,
    Track,
    Year,
}

impl From<SortArg> for SortKey {
    fn from(s: SortArg) -> Self {
        match s {
            SortArg::Artist => SortKey::Artist,
            SortArg::Album => SortKey::Album,
            SortArg::Title => SortKey::Title,
            SortArg::Track => SortKey::TrackNo,
            SortArg::Year => SortKey::Year,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum RepeatArg {
    Off,
    One,
    All,
}

impl From<RepeatArg> for RepeatMode {
    fn from(r: RepeatArg) -> Self {
        match r {
            RepeatArg::Off => RepeatMode::Off,
            RepeatArg::One => RepeatMode::One,
            RepeatArg::All => RepeatMode::All,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum Cmd {
    /// Scanne des dossiers (incrémental) ; sans argument : les dossiers enregistrés
    Scan { dirs: Vec<PathBuf> },
    /// Gère les dossiers de musique enregistrés
    Dirs {
        #[command(subcommand)]
        cmd: DirsCmd,
    },
    /// Affiche les tags, la pochette et les paroles d'un fichier
    Info { file: PathBuf },
    /// Liste artistes -> albums
    Artists,
    /// Liste les pistes
    Tracks {
        #[arg(long, value_enum, default_value = "artist")]
        sort: SortArg,
    },
    /// Recherche piste/album/artiste
    Search {
        query: Vec<String>,
        #[arg(long, value_enum, default_value = "artist")]
        sort: SortArg,
    },
    /// Vérifie quelles pistes du cache sont indisponibles
    Check,
    /// Calcule et écrit les tags ReplayGain absents ou vides de la bibliothèque
    Replaygain,
    /// Joue des fichiers/dossiers, un résultat de recherche ou une playlist
    Play {
        paths: Vec<PathBuf>,
        #[arg(long)]
        search: Option<String>,
        /// Nom ou identifiant d'une playlist
        #[arg(long)]
        playlist: Option<String>,
        /// Force l'aléatoire (true/false) ; sinon valeur des préférences
        #[arg(long)]
        shuffle: Option<bool>,
        #[arg(long, value_enum)]
        repeat: Option<RepeatArg>,
    },
    /// Reprend le dernier album écouté
    Resume,
    /// Gestion des playlists
    Playlist {
        #[command(subcommand)]
        cmd: PlaylistCmd,
    },
    /// Affiche les préférences enregistrées
    Prefs,
}

#[derive(Subcommand)]
pub(crate) enum DirsCmd {
    List,
    /// Enregistre des dossiers (sans les scanner)
    Add {
        dirs: Vec<PathBuf>,
    },
    /// Oublie des dossiers (les pistes déjà en cache restent)
    Remove {
        dirs: Vec<PathBuf>,
    },
}

#[derive(Subcommand)]
pub(crate) enum PlaylistCmd {
    Create {
        name: String,
    },
    List,
    Show {
        playlist: String,
    },
    /// Ajoute des fichiers/dossiers ou le résultat d'une recherche
    Add {
        playlist: String,
        paths: Vec<PathBuf>,
        #[arg(long)]
        search: Option<String>,
    },
    /// Retire la piste à cette position (à partir de 1)
    Remove {
        playlist: String,
        position: usize,
    },
    /// Déplace une piste (positions à partir de 1)
    Move {
        playlist: String,
        from: usize,
        to: usize,
    },
    Rename {
        playlist: String,
        name: String,
    },
    Delete {
        playlist: String,
    },
}
