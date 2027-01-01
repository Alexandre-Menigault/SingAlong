//! Chaque texte source (anglais) utilisé avec `tr`, `trf` ou `@tr` doit exister dans le catalogue français.

use std::fs;
use std::path::{Path, PathBuf};

fn files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, ext, out);
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
}

/// Premier littéral de chaîne après `start` (gère les échappements simples).
fn literal(s: &str) -> Option<(String, usize)> {
    let mut chars = s.char_indices();
    let (_, q) = chars.next()?;
    if q != '"' {
        return None;
    }
    let mut out = String::new();
    let mut esc = false;
    for (i, c) in chars {
        if esc {
            out.push(match c {
                'n' => '\n',
                other => other,
            });
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == '"' {
            return Some((out, i + 1));
        } else {
            out.push(c);
        }
    }
    None
}

#[test]
fn every_source_string_has_a_french_translation() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let po = fs::read_to_string(root.join("core/i18n/fr/LC_MESSAGES/singalong-ui.po")).unwrap();
    let catalog = singalong_core::i18n::parse_po(&po);

    let mut found: Vec<(String, String)> = Vec::new();
    let mut rs = Vec::new();
    files(&root.join("ui/src"), "rs", &mut rs);
    files(&root.join("core/src"), "rs", &mut rs);
    let mut sl = Vec::new();
    files(&root.join("ui/ui"), "slint", &mut sl);

    for (list, needles) in [(&rs, &["tr(", "trf(", "plural("][..]), (&sl, &["@tr("][..])] {
        for f in list.iter() {
            if f.ends_with("i18n.rs") {
                continue;
            }
            let text = fs::read_to_string(f).unwrap();
            for n in needles {
                for (i, _) in text.match_indices(n) {
                    // « tr( » ne doit pas être la fin d'un autre identifiant (ex. `str(`)
                    if text[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') && *n != "@tr(" {
                        continue;
                    }
                    if text[..i].ends_with("fn ") {
                        continue; // définition de fonction
                    }
                    let mut rest = &text[i + n.len()..];
                    if *n == "plural(" {
                        // plural(n, "one", "many") : les deux derniers littéraux
                        let Some(p) = rest.find('"') else { continue };
                        rest = &rest[p..];
                        let Some((one, used)) = literal(rest) else { continue };
                        found.push((one, f.display().to_string()));
                        let rest2 = &rest[used..];
                        if let Some(p2) = rest2.find('"') {
                            if let Some((many, _)) = literal(&rest2[p2..]) {
                                found.push((many, f.display().to_string()));
                            }
                        }
                        continue;
                    }
                    let rest = rest.trim_start();
                    let rest = rest.strip_prefix('&').unwrap_or(rest);
                    if let Some((s, _)) = literal(rest) {
                        found.push((s, f.display().to_string()));
                    }
                }
            }
        }
    }

    assert!(found.len() > 100, "too few strings detected: {}", found.len());
    let missing: Vec<_> = found.iter().filter(|(s, _)| !catalog.contains_key(s)).collect();
    assert!(missing.is_empty(), "missing from the French catalogue: {missing:#?}");
}
