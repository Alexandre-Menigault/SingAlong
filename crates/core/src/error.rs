use std::fmt;
use std::path::PathBuf;

use crate::i18n::{tr, trf};

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Db(rusqlite::Error),
    Tags(lofty::error::LoftyError),
    Json(serde_json::Error),
    Invalid(String),
    Audio(String),
    BadPath(PathBuf),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Error::Io(e) => trf("I/O error: {e}", &[("e", &e.to_string())]),
            Error::Db(e) => trf("database error: {e}", &[("e", &e.to_string())]),
            Error::Tags(e) => trf("tag error: {e}", &[("e", &e.to_string())]),
            Error::Json(e) => trf("JSON error: {e}", &[("e", &e.to_string())]),
            Error::Invalid(m) => m.clone(),
            Error::Audio(m) => trf("audio error: {e}", &[("e", m)]),
            Error::BadPath(p) => trf("non-UTF-8 path not supported: {p}", &[("p", &p.display().to_string())]),
        };
        let _ = tr; // keep import used if the arms change
        f.write_str(&s)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            Error::Db(e) => Some(e),
            Error::Tags(e) => Some(e),
            Error::Json(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}
impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e)
    }
}
impl From<lofty::error::LoftyError> for Error {
    fn from(e: lofty::error::LoftyError) -> Self {
        Error::Tags(e)
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Json(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
