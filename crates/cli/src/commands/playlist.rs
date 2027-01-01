//! Commandes de gestion des playlists.

use std::path::Path;

use crate::args::PlaylistCmd;
use crate::util::{find_playlist, gather, one_based, open_lib};
use crate::Res;

pub(crate) fn run(db: Option<&Path>, cmd: PlaylistCmd) -> Res<()> {
    let mut lib = open_lib(db)?;
    match cmd {
        PlaylistCmd::Create { name } => {
            let id = lib.create_playlist(&name)?;
            println!("Playlist « {} » créée (id {id})", name.trim());
        }
        PlaylistCmd::List => {
            for p in lib.playlists()? {
                println!("{:>3}  {}  ({} pistes)", p.id, p.name, p.track_count);
            }
        }
        PlaylistCmd::Show { playlist } => {
            let pl = find_playlist(&lib, &playlist)?;
            println!("{} ({} pistes)", pl.name, pl.track_count);
            for e in lib.playlist_entries(pl.id)? {
                match e.track {
                    Some(t) => println!(
                        "{:>3}. {} — {} [{}]{}",
                        e.position + 1,
                        t.artist_label(),
                        t.title,
                        t.album_label(),
                        if t.available { "" } else { "  [INDISPONIBLE]" }
                    ),
                    None => println!("{:>3}. {}  [hors bibliothèque]", e.position + 1, e.path.display()),
                }
            }
        }
        PlaylistCmd::Add { playlist, paths, search } => {
            let pl = find_playlist(&lib, &playlist)?;
            let files = gather(&lib, paths, search)?;
            lib.playlist_add(pl.id, &files)?;
            println!("{} piste(s) ajoutée(s) à « {} »", files.len(), pl.name);
        }
        PlaylistCmd::Remove { playlist, position } => {
            let pl = find_playlist(&lib, &playlist)?;
            lib.playlist_remove(pl.id, one_based(position)?)?;
        }
        PlaylistCmd::Move { playlist, from, to } => {
            let pl = find_playlist(&lib, &playlist)?;
            lib.playlist_move(pl.id, one_based(from)?, one_based(to)?)?;
        }
        PlaylistCmd::Rename { playlist, name } => {
            let pl = find_playlist(&lib, &playlist)?;
            lib.rename_playlist(pl.id, &name)?;
        }
        PlaylistCmd::Delete { playlist } => {
            let pl = find_playlist(&lib, &playlist)?;
            lib.delete_playlist(pl.id)?;
            println!("Playlist « {} » supprimée", pl.name);
        }
    }
    Ok(())
}
