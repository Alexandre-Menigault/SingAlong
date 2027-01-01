//! Session de synchronisation (tap-sync), indépendante de l'interface et donc testable.

use singalong_core::lyrics::{LyricLine, Lyrics};

/// Une ligne en cours de synchronisation.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct EditLine {
    pub(super) text: String,
    pub(super) time: Option<u64>,
}

impl EditLine {
    pub(super) fn blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// Pourquoi la synchronisation ne peut pas être enregistrée (numéro de ligne à partir de 1,
/// lignes vides ignorées).
#[derive(Debug, PartialEq)]
pub(super) enum SyncError {
    Unmarked(usize),
    OutOfOrder(usize),
}

/// Lignes à synchroniser et ligne courante.
#[derive(Default)]
pub(super) struct SyncSession {
    pub(super) lines: Vec<EditLine>,
    pub(super) cursor: usize,
}

impl SyncSession {
    /// Reprend les paroles existantes, avec leurs repères si elles sont synchronisées.
    pub(super) fn from_lyrics(lyrics: &Lyrics) -> Self {
        let lines = lyrics
            .lines
            .iter()
            .map(|l| EditLine { text: l.text.clone(), time: l.time_ms.filter(|_| lyrics.synced) })
            .collect();
        SyncSession { lines, cursor: 0 }
    }

    /// Remplace le texte ; une ligne inchangée à la même place garde son repère.
    /// `false` (rien n'est modifié) si le texte est vide.
    pub(super) fn set_text(&mut self, text: &str) -> bool {
        let new: Vec<&str> = text.lines().map(str::trim_end).collect();
        if new.iter().all(|l| l.trim().is_empty()) {
            return false;
        }
        let old = std::mem::take(&mut self.lines);
        self.lines = new
            .iter()
            .enumerate()
            .map(|(i, l)| EditLine {
                text: (*l).to_owned(),
                time: old.get(i).filter(|o| o.text == *l).and_then(|o| o.time),
            })
            .collect();
        self.cursor = self.lines.iter().position(|l| !l.blank() && l.time.is_none()).unwrap_or(self.lines.len());
        true
    }

    pub(super) fn text(&self) -> String {
        self.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    /// (lignes repérées, lignes à repérer).
    pub(super) fn progress(&self) -> (usize, usize) {
        let filled = self.lines.iter().filter(|l| !l.blank());
        (filled.clone().filter(|l| l.time.is_some()).count(), filled.count())
    }

    fn skip_blanks(&self, mut i: usize) -> usize {
        while i < self.lines.len() && self.lines[i].blank() {
            i += 1;
        }
        i
    }

    /// Pose un repère sur la ligne courante puis passe à la suivante. `offset_ms` compense le temps
    /// de réaction ; un repère ne passe jamais avant le précédent.
    pub(super) fn tap(&mut self, pos_ms: u64, offset_ms: i32) {
        let i = self.skip_blanks(self.cursor);
        if i >= self.lines.len() {
            return;
        }
        let floor = self.lines[..i].iter().rev().find_map(|l| l.time).unwrap_or(0);
        self.lines[i].time = Some(pos_ms.saturating_add_signed(offset_ms.into()).max(floor));
        self.cursor = self.skip_blanks(i + 1);
    }

    /// Retire le repère de la ligne précédente et y revient. Retourne l'instant où reprendre la
    /// lecture (dernier repère restant, sinon le début), ou `None` s'il n'y a pas de ligne avant.
    pub(super) fn untap(&mut self) -> Option<u64> {
        let end = self.cursor.min(self.lines.len());
        let prev = (0..end).rev().find(|&i| !self.lines[i].blank())?;
        self.lines[prev].time = None;
        self.cursor = prev;
        Some(self.lines[..prev].iter().rev().find_map(|l| l.time).unwrap_or(0))
    }

    /// Revient sur une ligne repérée, sans toucher aux repères. Retourne son instant, ou `None`
    /// (rien ne change) si elle n'a pas de repère.
    pub(super) fn jump(&mut self, i: usize) -> Option<u64> {
        let time = self.lines.get(i)?.time?;
        self.cursor = i;
        Some(time)
    }

    pub(super) fn clear_marks(&mut self) {
        self.lines.iter_mut().for_each(|l| l.time = None);
        self.cursor = self.skip_blanks(0);
    }

    /// Lignes prêtes à écrire : toutes repérées, dans l'ordre.
    pub(super) fn finish(&self) -> Result<Vec<LyricLine>, SyncError> {
        let lines: Vec<&EditLine> = self.lines.iter().filter(|l| !l.blank()).collect();
        if let Some(n) = lines.iter().position(|l| l.time.is_none()) {
            return Err(SyncError::Unmarked(n + 1));
        }
        if let Some(n) = lines.windows(2).position(|w| w[1].time < w[0].time) {
            return Err(SyncError::OutOfOrder(n + 2));
        }
        Ok(lines.iter().map(|l| LyricLine { time_ms: l.time, text: l.text.trim().to_owned() }).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(text: &str) -> SyncSession {
        let mut s = SyncSession::default();
        assert!(s.set_text(text));
        s
    }

    fn times(s: &SyncSession) -> Vec<Option<u64>> {
        s.lines.iter().map(|l| l.time).collect()
    }

    #[test]
    fn tap_skips_blank_lines_and_never_goes_backwards() {
        let mut s = session("a\n\nb\nc");
        s.tap(1000, -150);
        s.tap(900, -150);
        assert_eq!(times(&s), [Some(850), None, Some(850), None]);
        assert_eq!(s.cursor, 3);
        assert_eq!(s.progress(), (2, 3));
    }

    #[test]
    fn untap_returns_to_the_last_remaining_marker() {
        let mut s = session("a\nb");
        s.tap(1000, 0);
        s.tap(2000, 0);
        assert_eq!(s.untap(), Some(1000));
        assert_eq!(s.untap(), Some(0));
        assert_eq!(s.untap(), None);
        assert_eq!(times(&s), [None, None]);
    }

    #[test]
    fn jump_only_goes_to_marked_lines_and_keeps_markers() {
        let mut s = session("a\nb\nc");
        s.tap(1000, 0);
        s.tap(2000, 0);
        assert_eq!(s.jump(2), None);
        assert_eq!(s.jump(9), None);
        assert_eq!(s.cursor, 2);
        assert_eq!(s.jump(0), Some(1000));
        assert_eq!(s.cursor, 0);
        assert_eq!(times(&s), [Some(1000), Some(2000), None]);
    }

    #[test]
    fn unchanged_lines_keep_their_marker() {
        let mut s = session("a\nb");
        s.tap(1000, 0);
        assert!(s.set_text("a\nautre"));
        assert_eq!(times(&s), [Some(1000), None]);
        assert_eq!(s.cursor, 1);
        assert!(!s.set_text("  \n"));
        assert_eq!(s.text(), "a\nautre");
    }

    #[test]
    fn finish_requires_every_line_marked_and_ordered() {
        let mut s = session("a\n\nb");
        s.tap(1000, 0);
        assert_eq!(s.finish().map(|_| ()), Err(SyncError::Unmarked(2)));
        s.tap(2000, 0);
        assert_eq!(s.finish().map(|l| l.len()), Ok(2));
        s.lines[2].time = Some(1);
        assert_eq!(s.finish().map(|_| ()), Err(SyncError::OutOfOrder(2)));
    }
}
