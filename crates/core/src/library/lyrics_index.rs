//! Recherche dans les paroles : leur texte est indexé au scan.

use std::collections::HashMap;
use std::path::PathBuf;

use rusqlite::{params, Connection};

use super::{fold, Library};
use crate::error::Result;

/// En dessous, presque toutes les paroles correspondraient.
const MIN_CHARS: usize = 3;

/// Forme comparable : minuscules sans accents, apostrophes droites, espaces simples (une
/// expression peut donc enjamber deux lignes).
fn normalize(text: &str) -> String {
    fold(&text.replace('’', "'")).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` : paroles sans horodatage ; `None` retire la piste de l'index.
pub(super) fn store(conn: &Connection, path: &str, text: Option<&str>) -> Result<()> {
    match text {
        Some(text) => conn.execute(
            "INSERT OR REPLACE INTO track_lyrics (path, text, folded) VALUES (?1, ?2, ?3)",
            params![path, text, normalize(text)],
        )?,
        None => conn.execute("DELETE FROM track_lyrics WHERE path = ?1", [path])?,
    };
    Ok(())
}

impl Library {
    /// Pistes dont les paroles contiennent l'expression `query`, avec la ligne concernée.
    pub fn lyric_matches(&self, query: &str) -> Result<HashMap<PathBuf, String>> {
        let wanted = normalize(query);
        if wanted.chars().count() < MIN_CHARS {
            return Ok(HashMap::new());
        }
        let mut stmt = self.conn.prepare("SELECT path, text FROM track_lyrics WHERE instr(folded, ?1) > 0")?;
        let rows = stmt.query_map([&wanted], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut found = HashMap::new();
        for row in rows {
            let (path, text) = row?;
            found.insert(PathBuf::from(path), excerpt(&text, &wanted));
        }
        Ok(found)
    }
}

/// La ligne où commence l'expression.
fn excerpt(text: &str, wanted: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let folded: Vec<String> = lines.iter().map(|l| normalize(l)).collect();
    let start = folded.join(" ").find(wanted).unwrap_or(0);
    let mut end = 0;
    let index = folded.iter().position(|l| {
        end += l.len() + 1;
        start < end
    });
    index.and_then(|i| lines.get(i)).map(|l| l.trim().to_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phrase_is_found_across_lines_without_accents() {
        let lib = Library::open_in_memory().unwrap();
        store(&lib.conn, "/m/a.flac", Some("Premier couplet\nL’été s'en va\ntout doucement")).unwrap();
        let path = PathBuf::from("/m/a.flac");
        assert_eq!(lib.lyric_matches("l'ete S'EN").unwrap()[&path], "L’été s'en va");
        assert_eq!(lib.lyric_matches("va tout").unwrap()[&path], "L’été s'en va");
        assert_eq!(lib.lyric_matches("doucement").unwrap()[&path], "tout doucement");
        assert!(lib.lyric_matches("l'").unwrap().is_empty(), "trop court");
        store(&lib.conn, "/m/a.flac", None).unwrap();
        assert!(lib.lyric_matches("couplet").unwrap().is_empty());
    }
}
