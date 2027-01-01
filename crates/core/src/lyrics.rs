//! Paroles : format LRC (lignes synchronisées) ou texte simple, lecture et écriture
//! dans le champ « paroles » standard des fichiers (USLT, LYRICS, ©lyr…).

use crate::i18n::tr;
use std::path::Path;

use lofty::config::WriteOptions;
use lofty::file::TaggedFileExt;
use lofty::tag::{ItemKey, Tag, TagExt};

use crate::error::{Error, Result};
use crate::tags;

/// Tag de bloc, à la Musixmatch : une ligne à lui seul (`#CHORUS`, `#INSTRUMENTAL`…).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockTag {
    Intro,
    Verse,
    PreChorus,
    Chorus,
    Hook,
    Bridge,
    Instrumental,
    Outro,
}

impl BlockTag {
    pub const ALL: [BlockTag; 8] = [
        BlockTag::Intro,
        BlockTag::Verse,
        BlockTag::PreChorus,
        BlockTag::Chorus,
        BlockTag::Hook,
        BlockTag::Bridge,
        BlockTag::Instrumental,
        BlockTag::Outro,
    ];

    /// Forme écrite dans les paroles.
    pub fn name(self) -> &'static str {
        match self {
            BlockTag::Intro => "#INTRO",
            BlockTag::Verse => "#VERSE",
            BlockTag::PreChorus => "#PRE-CHORUS",
            BlockTag::Chorus => "#CHORUS",
            BlockTag::Hook => "#HOOK",
            BlockTag::Bridge => "#BRIDGE",
            BlockTag::Instrumental => "#INSTRUMENTAL",
            BlockTag::Outro => "#OUTRO",
        }
    }

    /// La ligne est-elle un tag connu (sans tenir compte de la casse) ?
    pub fn parse(line: &str) -> Option<BlockTag> {
        let line = line.trim();
        Self::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(line))
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LyricLine {
    /// Instant d'apparition en millisecondes (`None` pour des paroles non synchronisées).
    pub time_ms: Option<u64>,
    pub text: String,
}

impl LyricLine {
    pub fn tag(&self) -> Option<BlockTag> {
        BlockTag::parse(&self.text)
    }

    /// Peut porter un repère : tout sauf les tags autres que `#INSTRUMENTAL`.
    pub fn syncable(&self) -> bool {
        syncable(&self.text)
    }
}

/// Voir [`LyricLine::syncable`].
pub fn syncable(text: &str) -> bool {
    matches!(BlockTag::parse(text), None | Some(BlockTag::Instrumental))
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lyrics {
    /// Lignes d'en-tête LRC conservées telles quelles (`[ar:…]`, `[ti:…]`…).
    pub header: Vec<String>,
    pub lines: Vec<LyricLine>,
    pub synced: bool,
}

/// `mm:ss`, `mm:ss.x`, `mm:ss.xx`, `mm:ss.xxx` (ou `:` avant les fractions) -> millisecondes.
fn parse_time(tag: &str) -> Option<u64> {
    let (min, rest) = tag.split_once(':')?;
    if min.is_empty() || !min.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (sec, frac) = match rest.find(['.', ':']) {
        Some(i) => (&rest[..i], &rest[i + 1..]),
        None => (rest, ""),
    };
    if sec.is_empty() || !sec.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ms_frac = if frac.is_empty() {
        0
    } else {
        let digits: String = frac.chars().take(3).collect();
        digits.parse::<u64>().ok()? * 10u64.pow(3 - digits.len() as u32)
    };
    Some(min.parse::<u64>().ok()? * 60_000 + sec.parse::<u64>().ok()? * 1000 + ms_frac)
}

/// Retire les marques mot à mot `<mm:ss.xx>` du LRC étendu (non gérées).
fn strip_word_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find('<') {
        match rest[start..].find('>') {
            Some(end) if parse_time(&rest[start + 1..start + end]).is_some() => {
                out.push_str(&rest[..start]);
                rest = &rest[start + end + 1..];
            }
            _ => {
                out.push_str(&rest[..start + 1]);
                rest = &rest[start + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub fn format_timestamp(ms: u64) -> String {
    let cs = (ms + 5) / 10;
    format!("{:02}:{:02}.{:02}", cs / 6000, (cs / 100) % 60, cs % 100)
}

impl Lyrics {
    /// Interprète du texte brut : LRC si des horodatages sont présents, sinon texte simple.
    pub fn parse(raw: &str) -> Lyrics {
        let raw = raw.trim_start_matches('\u{feff}');
        let mut header = Vec::new();
        let mut lines: Vec<LyricLine> = Vec::new();
        let mut offset: i64 = 0;
        let mut any_time = false;

        'lines: for line in raw.lines() {
            let line = line.trim_end();
            let mut rest = line.trim_start();
            let mut times = Vec::new();
            while rest.starts_with('[') {
                let Some(end) = rest.find(']') else { break };
                let tag = &rest[1..end];
                if let Some(ms) = parse_time(tag) {
                    times.push(ms);
                    rest = &rest[end + 1..];
                } else if times.is_empty() {
                    // Étiquette d'en-tête : [ar:Artiste], [offset:+300]…
                    if let Some((key, value)) = tag.split_once(':') {
                        if !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphabetic()) {
                            if key.eq_ignore_ascii_case("offset") {
                                offset = value.trim().parse().unwrap_or(0);
                            } else {
                                header.push(line.trim().to_owned());
                            }
                            continue 'lines;
                        }
                    }
                    break;
                } else {
                    break;
                }
            }
            let text = strip_word_tags(rest).trim().to_owned();
            if times.is_empty() {
                lines.push(LyricLine { time_ms: None, text });
            } else {
                any_time |= syncable(&text);
                for t in times {
                    let t = (t as i64 - offset).max(0) as u64;
                    lines.push(LyricLine { time_ms: Some(t), text: text.clone() });
                }
            }
        }

        if any_time {
            // Les lignes sans horodatage héritent de celui de la précédente.
            let mut last = 0;
            for l in lines.iter_mut().filter(|l| l.syncable()) {
                match l.time_ms {
                    Some(t) => last = t,
                    None => l.time_ms = Some(last),
                }
            }
            // Un tag sans repère reste devant la ligne qui le suit.
            let mut next = u64::MAX;
            for l in lines.iter_mut().rev() {
                next = *l.time_ms.get_or_insert(next);
            }
            lines.sort_by_key(|l| l.time_ms);
        } else {
            while lines.last().is_some_and(|l| l.text.is_empty()) {
                lines.pop();
            }
        }
        for l in lines.iter_mut().filter(|l| !l.syncable()) {
            l.time_ms = None;
        }
        Lyrics { header, lines, synced: any_time }
    }

    pub fn plain_text(&self) -> String {
        self.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    /// Texte sans les tags de blocs (recherche).
    pub fn sung_text(&self) -> String {
        self.lines.iter().filter(|l| l.tag().is_none()).map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    /// Paroles sans tags, pour les services qui ne les connaissent pas : un `#INSTRUMENTAL`
    /// repéré devient une ligne vide horodatée (l'usage en LRC), les autres disparaissent.
    pub fn without_tags(&self) -> Lyrics {
        let lines = self
            .lines
            .iter()
            .filter_map(|l| match l.tag() {
                None => Some(l.clone()),
                Some(BlockTag::Instrumental) => l.time_ms.map(|t| LyricLine { time_ms: Some(t), text: String::new() }),
                Some(_) => None,
            })
            .collect();
        Lyrics { header: self.header.clone(), lines, synced: self.synced }
    }

    /// LRC si toutes les lignes sont horodatées, sinon texte simple.
    pub fn to_text(&self) -> String {
        if self.synced && self.lines.iter().all(|l| l.time_ms.is_some() || !l.syncable()) {
            let mut out: Vec<String> = self.header.clone();
            out.extend(self.lines.iter().map(|l| match l.time_ms {
                Some(t) if l.syncable() => format!("[{}]{}", format_timestamp(t), l.text),
                _ => l.text.clone(),
            }));
            out.join("\n")
        } else {
            self.plain_text()
        }
    }

    /// Index de la ligne à afficher à l'instant `pos_ms` (la dernière commencée).
    pub fn current_index(&self, pos_ms: u64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        // Parcours linéaire : les tags sans repère empêchent une recherche dichotomique.
        self.lines.iter().rposition(|l| l.time_ms.is_some_and(|t| t <= pos_ms))
    }
}

/// Paroles intégrées au fichier (`None` s'il n'y en a pas).
pub fn read(path: &Path) -> Result<Option<Lyrics>> {
    Ok(tags::read_lyrics(path)?.map(|raw| Lyrics::parse(&raw)).filter(|l| !l.lines.is_empty()))
}

/// Écrit `text` (LRC ou texte simple) dans le champ paroles du fichier ; texte vide = suppression.
/// Le fichier est réécrit : à ne pas faire pendant qu'il est en cours de lecture.
pub fn write(path: &Path, text: &str) -> Result<()> {
    let mut tagged = lofty::read_from_path(path)?;
    if tagged.primary_tag().is_none() && tagged.first_tag().is_none() {
        let tag = Tag::new(tagged.primary_tag_type());
        tagged.insert_tag(tag);
    }
    let tag = if tagged.primary_tag().is_some() { tagged.primary_tag_mut() } else { tagged.first_tag_mut() }
        .ok_or_else(|| Error::Invalid(tr("no tag available in this file")))?;

    if text.trim().is_empty() {
        tag.remove_key(&ItemKey::Lyrics);
    } else if !tag.insert_text(ItemKey::Lyrics, text.to_owned()) {
        return Err(Error::Invalid(tr("this file format cannot store lyrics")));
    }
    tag.save_to_path(path, WriteOptions::default())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::write_wav;
    use lofty::tag::{Accessor, TagType};

    #[test]
    fn parses_lrc_variants_header_offset_and_word_tags() {
        let raw = "\u{feff}[ar:Zoé]\n[ti:Aube]\n[offset:+500]\n\
                   [00:10.50]Première\n[00:05]Intro\n[01:02:25]Troisième <01:02.25>mot\n\
                   [00:20.1][00:40.123]Refrain\nligne sans temps\n";
        let l = Lyrics::parse(raw);
        assert!(l.synced);
        assert_eq!(l.header, vec!["[ar:Zoé]", "[ti:Aube]"], "offset consommé, autres tags gardés");
        let got: Vec<(u64, &str)> = l.lines.iter().map(|x| (x.time_ms.unwrap(), x.text.as_str())).collect();
        assert_eq!(
            got,
            vec![
                (4_500, "Intro"),
                (10_000, "Première"),
                (19_600, "Refrain"),
                (39_623, "Refrain"),
                (39_623, "ligne sans temps"),
                (61_750, "Troisième mot"),
            ]
        );
        assert_eq!(l.current_index(0), None);
        assert_eq!(l.current_index(4_500), Some(0));
        assert_eq!(l.current_index(30_000), Some(2));
        assert_eq!(l.current_index(10_000_000), Some(5));
    }

    #[test]
    fn plain_text_round_trip_and_lrc_output() {
        let l = Lyrics::parse("Ligne 1\n\nLigne 3\n\n\n");
        assert!(!l.synced);
        assert_eq!(l.lines.len(), 3, "lignes vides finales retirées");
        assert_eq!(l.to_text(), "Ligne 1\n\nLigne 3");
        assert_eq!(l.current_index(5), None);

        let synced = Lyrics {
            header: vec!["[ar:X]".into()],
            lines: vec![
                LyricLine { time_ms: Some(1_230), text: "a".into() },
                LyricLine { time_ms: Some(3_723_450), text: "b".into() },
            ],
            synced: true,
        };
        assert_eq!(synced.to_text(), "[ar:X]\n[00:01.23]a\n[62:03.45]b");
        assert_eq!(Lyrics::parse(&synced.to_text()), synced);
        assert_eq!(format_timestamp(999), "00:01.00");
    }

    #[test]
    fn only_the_instrumental_tag_carries_a_time() {
        let raw = "#INTRO\n[00:01.00]#instrumental\n#CHORUS\n[00:10.00]a\n[00:12.00]#VERSE\n[00:20.00]b\n#OUTRO";
        let l = Lyrics::parse(raw);
        let got: Vec<(Option<u64>, &str)> = l.lines.iter().map(|x| (x.time_ms, x.text.as_str())).collect();
        assert_eq!(
            got,
            vec![
                (None, "#INTRO"),
                (Some(1_000), "#instrumental"),
                (None, "#CHORUS"),
                (Some(10_000), "a"),
                (None, "#VERSE"),
                (Some(20_000), "b"),
                (None, "#OUTRO"),
            ]
        );
        assert_eq!(l.current_index(500), None);
        assert_eq!(l.current_index(5_000), Some(1));
        assert_eq!(l.current_index(15_000), Some(3), "un tag sans repère n'est jamais courant");
        assert_eq!(l.current_index(99_000), Some(5));
        assert_eq!(Lyrics::parse(&l.to_text()), l);
        assert_eq!(l.sung_text(), "a\nb");
        assert_eq!(l.without_tags().to_text(), "[00:01.00]\n[00:10.00]a\n[00:20.00]b");

        let plain = Lyrics::parse("#CHORUS\n#hashtag\nla");
        assert!(!plain.synced);
        assert_eq!(plain.sung_text(), "#hashtag\nla", "seuls les tags connus sont des tags");
    }

    #[test]
    fn write_then_read_back_and_remove() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("t.wav");
        write_wav(&p);
        let mut tag = Tag::new(TagType::Id3v2);
        tag.set_title("Titre".into());
        tag.save_to_path(&p, WriteOptions::default()).unwrap();
        assert!(read(&p).unwrap().is_none());

        let lrc = "[00:01.00]Bonjour\n[00:03.50]Le monde";
        write(&p, lrc).unwrap();
        let got = read(&p).unwrap().unwrap();
        assert!(got.synced);
        assert_eq!(got.lines.len(), 2);
        assert_eq!(got.lines[1].time_ms, Some(3_500));
        assert!(tags::read_meta(&p).unwrap().has_lyrics);
        assert_eq!(tags::read_meta(&p).unwrap().title.as_deref(), Some("Titre"), "autres tags intacts");

        write(&p, "").unwrap();
        assert!(read(&p).unwrap().is_none());
    }
}
