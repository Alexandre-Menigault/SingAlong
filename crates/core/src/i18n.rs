//! Internationalisation : les textes sources sont en anglais ; le catalogue français
//! (`i18n/fr/LC_MESSAGES/singalong-ui.po`) est partagé avec Slint (`@tr`).
//! Langue inconnue ou clé absente => l'anglais (le texte source).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Fr,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Fr];

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Fr => "fr",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        let primary = code.split(['_', '-', '.', '@']).next()?.trim().to_ascii_lowercase();
        Lang::ALL.into_iter().find(|l| l.code() == primary)
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Fr => "Français",
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn lang() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == 1 {
        Lang::Fr
    } else {
        Lang::En
    }
}

pub fn set_lang(l: Lang) {
    CURRENT.store(if l == Lang::Fr { 1 } else { 0 }, Ordering::Relaxed);
}

/// Détecte la langue depuis des variables d'environnement (`get`), dans l'ordre POSIX.
/// `LANGUAGE` peut contenir une liste (`fr:en`). `None` si rien d'exploitable.
pub fn detect_from(get: impl Fn(&str) -> Option<String>) -> Option<Lang> {
    for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        let Some(value) = get(var).filter(|v| !v.trim().is_empty()) else { continue };
        for item in value.split(':') {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            if item == "C" || item == "POSIX" || item.starts_with("C.") {
                return Some(Lang::En);
            }
            if let Some(l) = Lang::from_code(item) {
                return Some(l);
            }
        }
    }
    None
}

pub fn detect_system_opt() -> Option<Lang> {
    detect_from(|k| std::env::var(k).ok())
}

/// Langue du système, anglais par défaut.
pub fn detect_system() -> Lang {
    detect_system_opt().unwrap_or(Lang::En)
}

/// Réglage (`"auto"`, `"en"`, `"fr"`) -> langue effective.
pub fn resolve(setting: &str) -> Lang {
    match setting {
        "auto" | "" => detect_system(),
        other => Lang::from_code(other).unwrap_or_else(detect_system),
    }
}

/// Analyse minimale d'un fichier `.po` (msgid / msgstr, avec continuations et échappements).
pub fn parse_po(text: &str) -> HashMap<String, String> {
    fn unquote(s: &str) -> String {
        let s = s.trim();
        let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s);
        let mut out = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => {}
            }
        }
        out
    }
    let mut map = HashMap::new();
    let (mut id, mut s, mut target) = (String::new(), String::new(), 0u8);
    let mut flush = |id: &mut String, s: &mut String| {
        if !id.is_empty() && !s.is_empty() {
            map.insert(std::mem::take(id), std::mem::take(s));
        }
        id.clear();
        s.clear();
    };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("msgid ") {
            flush(&mut id, &mut s);
            id = unquote(rest);
            target = 1;
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            s = unquote(rest);
            target = 2;
        } else if line.starts_with('"') {
            match target {
                1 => id.push_str(&unquote(line)),
                2 => s.push_str(&unquote(line)),
                _ => {}
            }
        }
    }
    flush(&mut id, &mut s);
    map
}

fn french() -> &'static HashMap<String, String> {
    static CAT: OnceLock<HashMap<String, String>> = OnceLock::new();
    CAT.get_or_init(|| parse_po(include_str!("../i18n/fr/LC_MESSAGES/singalong-ui.po")))
}

/// Traduit un texte source (anglais) dans la langue courante.
pub fn tr(msgid: &str) -> String {
    match lang() {
        Lang::En => msgid.to_owned(),
        Lang::Fr => french().get(msgid).cloned().unwrap_or_else(|| msgid.to_owned()),
    }
}

/// Comme [`tr`], puis remplace chaque `{nom}` par sa valeur.
pub fn trf(msgid: &str, args: &[(&str, &str)]) -> String {
    let mut out = tr(msgid);
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    #[test]
    fn detection() {
        assert_eq!(detect_from(env(&[("LANG", "fr_FR.UTF-8")])), Some(Lang::Fr));
        assert_eq!(detect_from(env(&[("LANG", "en_US.UTF-8")])), Some(Lang::En));
        assert_eq!(detect_from(env(&[("LANGUAGE", "de:fr:en"), ("LANG", "en_US")])), Some(Lang::Fr));
        assert_eq!(detect_from(env(&[("LANG", "de_DE.UTF-8")])), None);
        assert_eq!(detect_from(env(&[("LANG", "C")])), Some(Lang::En));
        assert_eq!(detect_from(env(&[])), None);
    }

    #[test]
    fn po_parsing() {
        let m =
            parse_po("# c\nmsgid \"\"\nmsgstr \"\"\n\nmsgid \"Hello \\\"you\\\"\\n\"\nmsgstr \"Salut\"\n\" toi\"\n");
        assert_eq!(m.get("Hello \"you\"\n").map(String::as_str), Some("Salut toi"));
    }

    #[test]
    fn translate_and_fallback() {
        set_lang(Lang::Fr);
        assert_eq!(tr("not in the catalogue xyz"), "not in the catalogue xyz");
        assert_eq!(trf("a {x} b", &[("x", "1")]), "a 1 b");
        set_lang(Lang::En);
        assert_eq!(tr("Cancel"), "Cancel");
    }
}
