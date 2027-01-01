//! Cœur du lecteur audio (sans UI) : lecture des tags, bibliothèque en cache
//! SQLite et moteur de lecture.

pub mod covers;
pub mod error;
pub mod i18n;
pub mod library;
pub mod lrclib;
pub mod lyrics;
pub mod player;
pub mod playlists;
pub mod prefs;
pub mod queue;
pub mod rename;
pub mod replaygain;
pub mod replaygain_scan;
pub mod session;
pub mod tags;
#[cfg(test)]
mod test_support;
pub mod watch;

pub use error::{Error, Result};
