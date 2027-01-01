//! CLI de validation du cœur : scan, listing, recherche, playlists, lecture au clavier.

mod args;
mod commands;
mod util;

use clap::Parser;
use singalong_core::i18n;
use singalong_core::prefs::Preferences;

use args::{Cli, Cmd};
use commands::{library, play, playlist};

type Res<T> = singalong_core::Result<T>;

fn main() {
    if let Err(e) = run() {
        eprintln!("Erreur : {e}");
        std::process::exit(1);
    }
}

fn run() -> Res<()> {
    singalong_core::rename::adopt_previous_data();
    // « Artiste / album inconnu » et les erreurs du cœur suivent la langue réglée.
    i18n::set_lang(i18n::resolve(&Preferences::load().language));
    let cli = Cli::parse();
    let db = cli.db.as_deref();
    match cli.cmd {
        Cmd::Scan { dirs } => library::scan(db, dirs),
        Cmd::Dirs { cmd } => library::dirs(cmd),
        Cmd::Info { file } => library::info(&file),
        Cmd::Artists => library::artists(db),
        Cmd::Tracks { sort } => library::tracks(db, sort.into()),
        Cmd::Search { query, sort } => library::search(db, &query, sort.into()),
        Cmd::Check => library::check(db),
        Cmd::Replaygain => library::replaygain(db),
        Cmd::Prefs => {
            println!("{:#?}", Preferences::load());
            Ok(())
        }
        Cmd::Playlist { cmd } => playlist::run(db, cmd),
        Cmd::Play { paths, search, playlist, shuffle, repeat } => {
            play::play(db, paths, search, playlist, shuffle, repeat)
        }
        Cmd::Resume => play::resume(db),
    }
}
