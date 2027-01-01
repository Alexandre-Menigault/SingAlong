//! Session de synchronisation (tap-sync), indépendante de l'interface et donc testable.

use singalong_core::lyrics::{self, LyricLine, Lyrics};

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

    /// Ligne sans repère à poser : vide, ou tag de bloc autre que `#INSTRUMENTAL`.
    pub(super) fn skipped(&self) -> bool {
        self.blank() || !lyrics::syncable(&self.text)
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
#[derive(Clone, Default)]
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

    /// Remplace le texte ; les lignes inchangées gardent leur repère, même déplacées par un ajout
    /// ou un retrait (plus longue sous-suite commune).
    /// `false` (rien n'est modifié) s'il n'y a aucune ligne à synchroniser.
    pub(super) fn set_text(&mut self, text: &str) -> bool {
        let mut new: Vec<EditLine> =
            text.lines().map(|l| EditLine { text: l.trim_end().to_owned(), time: None }).collect();
        if new.iter().all(EditLine::skipped) {
            return false;
        }
        let old = std::mem::take(&mut self.lines);
        // common[i][j] : longueur commune entre old[i..] et new[j..].
        let mut common = vec![vec![0usize; new.len() + 1]; old.len() + 1];
        for i in (0..old.len()).rev() {
            for j in (0..new.len()).rev() {
                common[i][j] = if old[i].text == new[j].text {
                    common[i + 1][j + 1] + 1
                } else {
                    common[i + 1][j].max(common[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < old.len() && j < new.len() {
            if old[i].text == new[j].text {
                new[j].time = old[i].time;
                i += 1;
                j += 1;
            } else if common[i + 1][j] >= common[i][j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
        self.cursor = new.iter().position(|l| !l.skipped() && l.time.is_none()).unwrap_or(new.len());
        self.lines = new;
        true
    }

    pub(super) fn has_marks(&self) -> bool {
        self.lines.iter().any(|l| l.time.is_some())
    }

    /// Nombre de lignes qui resteraient à repérer avec ce texte, sans modifier la session.
    /// `None` s'il n'y a aucune ligne à synchroniser.
    pub(super) fn unmarked_in(&self, text: &str) -> Option<usize> {
        let mut candidate = self.clone();
        if !candidate.set_text(text) {
            return None;
        }
        let (marked, total) = candidate.progress();
        Some(total - marked)
    }

    pub(super) fn text(&self) -> String {
        self.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
    }

    /// (lignes repérées, lignes à repérer).
    pub(super) fn progress(&self) -> (usize, usize) {
        let filled = self.lines.iter().filter(|l| !l.skipped());
        (filled.clone().filter(|l| l.time.is_some()).count(), filled.count())
    }

    fn next_syncable(&self, mut i: usize) -> usize {
        while i < self.lines.len() && self.lines[i].skipped() {
            i += 1;
        }
        i
    }

    /// Pose un repère sur la ligne courante puis passe à la suivante. `offset_ms` compense le temps
    /// de réaction ; un repère ne passe jamais avant le précédent.
    pub(super) fn tap(&mut self, pos_ms: u64, offset_ms: i32) {
        let i = self.next_syncable(self.cursor);
        if i >= self.lines.len() {
            return;
        }
        let floor = self.lines[..i].iter().rev().find_map(|l| l.time).unwrap_or(0);
        self.lines[i].time = Some(pos_ms.saturating_add_signed(offset_ms.into()).max(floor));
        self.cursor = self.next_syncable(i + 1);
    }

    /// Retire le repère de la ligne précédente et y revient. Retourne l'instant où reprendre la
    /// lecture (dernier repère restant, sinon le début), ou `None` s'il n'y a pas de ligne avant.
    pub(super) fn untap(&mut self) -> Option<u64> {
        let end = self.cursor.min(self.lines.len());
        let prev = (0..end).rev().find(|&i| !self.lines[i].skipped())?;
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
        self.cursor = self.next_syncable(0);
    }

    /// Lignes prêtes à écrire : toutes les lignes à synchroniser repérées, dans l'ordre. Les tags
    /// sans repère sont conservés à leur place.
    pub(super) fn finish(&self) -> Result<Vec<LyricLine>, SyncError> {
        let lines: Vec<&EditLine> = self.lines.iter().filter(|l| !l.blank()).collect();
        if let Some(n) = lines.iter().position(|l| !l.skipped() && l.time.is_none()) {
            return Err(SyncError::Unmarked(n + 1));
        }
        let mut last = None;
        for (n, line) in lines.iter().enumerate().filter(|(_, l)| !l.skipped()) {
            if line.time < last {
                return Err(SyncError::OutOfOrder(n + 1));
            }
            last = line.time;
        }
        Ok(lines
            .iter()
            .map(|l| LyricLine { time_ms: l.time.filter(|_| !l.skipped()), text: l.text.trim().to_owned() })
            .collect())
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
    fn unmarked_lines_are_counted_without_touching_the_session() {
        let mut s = session("a\nb");
        s.tap(1000, 0);
        s.tap(2000, 0);
        assert!(s.has_marks());
        assert_eq!(s.unmarked_in("a\n\n#CHORUS\nb"), Some(0));
        assert_eq!(s.unmarked_in("a\n#INSTRUMENTAL\nautre"), Some(2));
        assert_eq!(s.unmarked_in("#OUTRO"), None);
        assert_eq!(times(&s), [Some(1000), Some(2000)]);
        s.clear_marks();
        assert!(!s.has_marks());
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

    #[test]
    fn only_the_instrumental_tag_is_synchronised() {
        let mut s = session("#CHORUS\na\n#INSTRUMENTAL\n#OUTRO\nb");
        assert_eq!(s.progress(), (0, 3));
        s.tap(1000, 0);
        s.tap(2000, 0);
        s.tap(3000, 0);
        assert_eq!(times(&s), [None, Some(1000), Some(2000), None, Some(3000)]);
        assert_eq!(s.untap(), Some(2000));
        s.tap(3000, 0);
        assert_eq!(s.finish().map(|l| l.len()), Ok(5));
        assert!(!SyncSession::default().set_text("#CHORUS\n#OUTRO"));
    }

    #[test]
    fn inserting_a_tag_keeps_the_markers() {
        let mut s = session("a\nb");
        s.tap(1000, 0);
        s.tap(2000, 0);
        assert!(s.set_text("#VERSE\na\n#CHORUS\nb"));
        assert_eq!(times(&s), [None, Some(1000), None, Some(2000)]);
        assert_eq!(s.cursor, 4);
    }
}
