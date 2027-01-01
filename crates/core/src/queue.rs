//! Logique pure de la file de lecture (ordre, aléatoire, répétition) :
//! indépendante de l'audio, donc testable. Le moteur s'en sert pour savoir
//! quelle piste précharger ensuite.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    #[default]
    Off,
    /// Répète la piste courante.
    One,
    /// Répète toute la file.
    All,
}

impl RepeatMode {
    pub fn cycle(self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        }
    }
}

/// Une piste chargée dans le moteur : `pos` = position dans l'ordre de lecture,
/// `src` = index dans la liste d'origine (celle passée à `set_queue`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub pos: usize,
    pub src: usize,
}

fn shuffled(mut v: Vec<usize>) -> Vec<usize> {
    v.shuffle(&mut rand::rng());
    v
}

/// Index tiré au hasard dans `0..len` (démarrage d'une lecture aléatoire).
pub fn random_index(len: usize) -> usize {
    if len <= 1 {
        0
    } else {
        rand::random_range(0..len)
    }
}

/// Ordre de lecture : naturel, ou aléatoire avec `first` (si donné) en tête.
pub fn make_order(len: usize, first: Option<usize>, shuffle: bool) -> Vec<usize> {
    if !shuffle {
        return (0..len).collect();
    }
    let rest = shuffled((0..len).filter(|i| Some(*i) != first).collect());
    first.into_iter().filter(|f| *f < len).chain(rest).collect()
}

#[derive(Debug, Default)]
pub struct Sequencer {
    tracks: Vec<PathBuf>,
    order: Vec<usize>,
    loaded: VecDeque<Slot>,
    next_pos: usize,
    shuffle: bool,
    repeat: RepeatMode,
}

impl Sequencer {
    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }
    pub fn len(&self) -> usize {
        self.order.len()
    }
    pub fn loaded_len(&self) -> usize {
        self.loaded.len()
    }
    pub fn path(&self, src: usize) -> &Path {
        &self.tracks[src]
    }
    pub fn current(&self) -> Option<Slot> {
        self.loaded.front().copied()
    }
    pub fn pos_of(&self, src: usize) -> usize {
        self.order.iter().position(|&s| s == src).unwrap_or(0)
    }
    pub fn clear_loaded(&mut self) {
        self.loaded.clear();
    }

    /// Remplace la file. `start` = index source de la première piste à jouer.
    /// Retourne la position de lecture correspondante.
    pub fn set_queue(&mut self, tracks: Vec<PathBuf>, start: usize) -> usize {
        self.tracks = tracks;
        self.loaded.clear();
        let len = self.tracks.len();
        if len == 0 {
            self.order.clear();
            self.next_pos = 0;
            return 0;
        }
        let start = start.min(len - 1);
        self.order = make_order(len, Some(start), self.shuffle);
        self.next_pos = self.pos_of(start);
        self.next_pos
    }

    /// Ajoute des pistes à la fin de la file et de l'ordre de lecture. Retourne l'index source
    /// de la première, et `true` si la piste déjà préchargée n'est plus la suivante (« répéter
    /// tout » sur la dernière piste : le début de la file était préchargé).
    pub fn enqueue(&mut self, tracks: Vec<PathBuf>) -> (usize, bool) {
        let first = self.tracks.len();
        let stale = self.repeat == RepeatMode::All
            && self.loaded.len() > 1
            && self.current().is_some_and(|c| c.pos + 1 == self.order.len());
        self.tracks.extend(tracks);
        self.order.extend(first..self.tracks.len());
        (first, stale)
    }

    /// Comme `set_queue`, mais avec un ordre de lecture déjà établi (reprise d'une session).
    /// Un ordre qui n'est pas une permutation de la file est remplacé.
    pub fn restore_queue(&mut self, tracks: Vec<PathBuf>, order: Vec<usize>, start: usize) -> usize {
        let len = tracks.len();
        let mut sorted = order.clone();
        sorted.sort_unstable();
        let pos = self.set_queue(tracks, start);
        if !sorted.into_iter().eq(0..len) {
            return pos;
        }
        self.order = order;
        self.next_pos = self.pos_of(start.min(len.saturating_sub(1)));
        self.next_pos
    }

    /// Repart de la position `pos` (ce qui est préchargé est oublié).
    pub fn restart_at(&mut self, pos: usize) {
        self.loaded.clear();
        self.next_pos = pos;
    }

    /// Prochaine piste à précharger (sans la confirmer). `None` = fin de file.
    pub fn candidate(&mut self) -> Option<Slot> {
        if self.order.is_empty() {
            return None;
        }
        if self.repeat == RepeatMode::One {
            if let Some(&s) = self.loaded.back() {
                return Some(s);
            }
        }
        if self.next_pos >= self.order.len() {
            if self.repeat != RepeatMode::All {
                return None;
            }
            self.wrap();
        }
        let pos = self.next_pos;
        self.next_pos += 1;
        Some(Slot { pos, src: self.order[pos] })
    }

    /// À appeler quand la piste candidate a bien été ajoutée au lecteur.
    pub fn confirm(&mut self, slot: Slot) {
        self.loaded.push_back(slot);
    }

    /// Le lecteur n'a plus que `remaining` sources : retire les terminées.
    /// Retourne `true` si au moins une piste s'est terminée.
    pub fn advance_to(&mut self, remaining: usize) -> bool {
        let mut advanced = false;
        while self.loaded.len() > remaining {
            self.loaded.pop_front();
            advanced = true;
        }
        advanced
    }

    /// Fin de l'ordre atteinte en mode « répéter tout » : nouvel ordre
    /// (rebrassé en aléatoire, sans enchaîner deux fois la même piste).
    fn wrap(&mut self) {
        let last = self.loaded.back().map(|s| s.src);
        self.order = make_order(self.tracks.len(), None, self.shuffle);
        if self.shuffle && self.order.len() > 1 && Some(self.order[0]) == last {
            self.order.swap(0, 1);
        }
        self.next_pos = 0;
    }

    /// Position pour « suivant » manuel. `None` = fin de file.
    pub fn manual_next(&mut self) -> Option<usize> {
        let cur = self.current()?.pos;
        if cur + 1 < self.order.len() {
            return Some(cur + 1);
        }
        if self.repeat == RepeatMode::All {
            self.wrap();
            return Some(0);
        }
        None
    }

    /// Position pour « précédent » manuel. `None` = début de file.
    pub fn manual_prev(&self) -> Option<usize> {
        let cur = self.current()?.pos;
        if cur > 0 {
            Some(cur - 1)
        } else if self.repeat == RepeatMode::All {
            Some(self.order.len() - 1)
        } else {
            None
        }
    }

    /// Ordre de lecture actuel (indices source).
    pub fn order(&self) -> &[usize] {
        &self.order
    }

    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    pub fn current_pos(&self) -> Option<usize> {
        self.current().map(|s| s.pos)
    }

    /// Déplace une piste « à venir » (après la piste courante). Les indices sont relatifs à
    /// cette liste (0 = prochaine). Retourne `true` si la piste déjà préchargée (la suivante)
    /// n'est plus la bonne : le moteur doit alors refaire son préchargement.
    pub fn move_upcoming(&mut self, from: usize, to: usize) -> bool {
        let Some(cur) = self.current_pos() else { return false };
        let base = cur + 1;
        let len = self.order.len().saturating_sub(base);
        if from >= len || to >= len || from == to {
            return false;
        }
        let item = self.order.remove(base + from);
        self.order.insert(base + to, item);
        self.repeat != RepeatMode::One && self.loaded.get(1).map(|s| s.src) != self.order.get(base).copied()
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }
    pub fn repeat(&self) -> RepeatMode {
        self.repeat
    }
    pub fn set_repeat(&mut self, r: RepeatMode) {
        self.repeat = r;
    }

    /// Active/désactive l'aléatoire sans couper la lecture : ce qui est déjà
    /// préchargé (courante + suivante) reste en tête, le reste est réordonné.
    /// Désactivé : on reprend l'ordre de la liste après la dernière piste préchargée.
    pub fn set_shuffle(&mut self, on: bool) {
        if self.shuffle == on {
            return;
        }
        self.shuffle = on;
        if self.order.is_empty() {
            return;
        }
        let len = self.tracks.len();
        let mut head: Vec<usize> = Vec::new();
        for s in &self.loaded {
            if !head.contains(&s.src) {
                head.push(s.src);
            }
        }
        let rest: Vec<usize> = if on {
            shuffled((0..len).filter(|i| !head.contains(i)).collect())
        } else {
            let from = head.last().map(|l| l + 1).unwrap_or(0);
            (from..len).filter(|i| !head.contains(i)).collect()
        };
        for slot in self.loaded.iter_mut() {
            slot.pos = head.iter().position(|&h| h == slot.src).unwrap_or(0);
        }
        self.next_pos = head.len();
        self.order = head.into_iter().chain(rest).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seq(n: usize, shuffle: bool, repeat: RepeatMode, start: usize) -> Sequencer {
        let mut s = Sequencer { shuffle, repeat, ..Sequencer::default() };
        s.set_queue((0..n).map(|i| PathBuf::from(format!("{i}.flac"))).collect(), start);
        s
    }

    /// Simule le moteur : précharge 2 pistes, consomme la courante.
    fn play_srcs(s: &mut Sequencer, count: usize) -> Vec<usize> {
        let mut out = Vec::new();
        for _ in 0..count {
            while s.loaded_len() < 2 {
                let Some(c) = s.candidate() else { break };
                s.confirm(c);
            }
            let Some(cur) = s.current() else { break };
            out.push(cur.src);
            s.advance_to(s.loaded_len() - 1);
        }
        out
    }

    #[test]
    fn natural_order_and_end() {
        let mut s = seq(4, false, RepeatMode::Off, 1);
        assert_eq!(play_srcs(&mut s, 10), vec![1, 2, 3]);
    }

    #[test]
    fn shuffle_is_a_permutation_starting_with_start() {
        for _ in 0..50 {
            let mut s = seq(8, true, RepeatMode::Off, 3);
            let played = play_srcs(&mut s, 20);
            assert_eq!(played[0], 3);
            let mut sorted = played.clone();
            sorted.sort();
            assert_eq!(sorted, (0..8).collect::<Vec<_>>());
        }
    }

    #[test]
    fn repeat_all_wraps_and_repeat_one_loops() {
        let mut s = seq(3, false, RepeatMode::All, 0);
        assert_eq!(play_srcs(&mut s, 7), vec![0, 1, 2, 0, 1, 2, 0]);
        let mut s = seq(3, false, RepeatMode::One, 1);
        assert_eq!(play_srcs(&mut s, 4), vec![1, 1, 1, 1]);
    }

    #[test]
    fn shuffle_repeat_all_never_repeats_back_to_back() {
        for n in 2..6 {
            let mut s = seq(n, true, RepeatMode::All, 0);
            let played = play_srcs(&mut s, 60);
            assert!(played.windows(2).all(|w| w[0] != w[1]), "{played:?}");
        }
    }

    #[test]
    fn toggling_shuffle_keeps_preloaded_head() {
        let mut s = seq(6, false, RepeatMode::Off, 0);
        while s.loaded_len() < 2 {
            let c = s.candidate().unwrap();
            s.confirm(c);
        }
        s.set_shuffle(true);
        assert_eq!(s.current().unwrap().src, 0);
        assert_eq!(play_srcs(&mut s, 10).len(), 6);
        // retour à l'ordre naturel après les pistes préchargées
        let mut s = seq(6, true, RepeatMode::Off, 2);
        while s.loaded_len() < 2 {
            let c = s.candidate().unwrap();
            s.confirm(c);
        }
        let head: Vec<usize> = s.loaded.iter().map(|x| x.src).collect();
        s.set_shuffle(false);
        let played = play_srcs(&mut s, 10);
        assert_eq!(&played[..2], &head[..]);
        let last = head[1];
        let expected: Vec<usize> = ((last + 1)..6).filter(|i| !head.contains(i)).collect();
        assert_eq!(&played[2..], &expected[..]);
    }

    #[test]
    fn move_upcoming_reorders_and_detects_preload_change() {
        let mut s = seq(6, false, RepeatMode::Off, 0);
        while s.loaded_len() < 2 {
            let c = s.candidate().unwrap();
            s.confirm(c);
        }
        // à venir : [1, 2, 3, 4, 5] ; la suivante (1) est préchargée
        assert!(s.move_upcoming(3, 0), "la piste 4 devient la suivante");
        assert_eq!(s.order(), &[0, 4, 1, 2, 3, 5]);
        // reconstruction du préchargement, comme le fait le moteur
        let cur = s.current().unwrap();
        s.restart_at(cur.pos);
        for _ in 0..2 {
            let c = s.candidate().unwrap();
            s.confirm(c);
        }
        assert_eq!(s.loaded.iter().map(|x| x.src).collect::<Vec<_>>(), vec![0, 4]);
        // un déplacement plus loin ne touche pas la piste préchargée
        assert!(!s.move_upcoming(3, 1));
        assert_eq!(s.order(), &[0, 4, 3, 1, 2, 5]);
        // hors limites / sans effet
        assert!(!s.move_upcoming(9, 0));
        assert!(!s.move_upcoming(1, 1));
        assert_eq!(s.order(), &[0, 4, 3, 1, 2, 5]);
    }

    #[test]
    fn enqueue_plays_after_the_current_queue() {
        let paths = |r: std::ops::Range<usize>| r.map(|i| PathBuf::from(format!("{i}.flac"))).collect();
        let mut s = seq(2, false, RepeatMode::Off, 0);
        assert_eq!(s.enqueue(paths(2..4)), (2, false));
        assert_eq!(play_srcs(&mut s, 10), vec![0, 1, 2, 3]);

        // en aléatoire, les pistes ajoutées restent à la fin, dans leur ordre
        let mut s = seq(4, true, RepeatMode::Off, 0);
        s.enqueue(paths(4..6));
        assert_eq!(&s.order()[4..], &[4, 5]);

        // répéter tout, sur la dernière piste : la première était préchargée, il faut refaire
        let mut s = seq(2, false, RepeatMode::All, 1);
        while s.loaded_len() < 2 {
            let c = s.candidate().unwrap();
            s.confirm(c);
        }
        assert_eq!(s.enqueue(paths(2..3)), (2, true));
        s.restart_at(1);
        assert_eq!(play_srcs(&mut s, 3), vec![1, 2, 0]);
    }

    #[test]
    fn random_index_in_range() {
        for _ in 0..200 {
            assert!(random_index(7) < 7);
        }
        assert_eq!(random_index(1), 0);
        assert_eq!(random_index(0), 0);
    }

    #[test]
    fn manual_navigation() {
        let mut s = seq(3, false, RepeatMode::Off, 0);
        while s.loaded_len() < 2 {
            let c = s.candidate().unwrap();
            s.confirm(c);
        }
        assert_eq!(s.manual_prev(), None);
        assert_eq!(s.manual_next(), Some(1));
        s.restart_at(2);
        let c = s.candidate().unwrap();
        s.confirm(c);
        assert_eq!(s.manual_next(), None);
        s.set_repeat(RepeatMode::All);
        assert_eq!(s.manual_next(), Some(0));
    }
}
