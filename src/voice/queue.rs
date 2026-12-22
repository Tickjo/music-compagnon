//! File de lecture du bot : ordre, aléatoire, répétition, précédent / suivant. Pur (sans audio ni réseau), donc testable.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Un fichier audio à lire.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    /// Secondes (si connue).
    pub duration: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    /// Toute la file recommence à la fin.
    All,
    /// Le titre en cours se répète.
    One,
}

impl Repeat {
    pub fn cycle(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Queue {
    tracks: Vec<Entry>,
    /// Ordre de lecture : indices dans `tracks`.
    order: Vec<usize>,
    /// Position dans `order`.
    pos: usize,
    shuffle: bool,
    repeat: Repeat,
}

fn shuffled_with_first(n: usize, first: usize) -> Vec<usize> {
    use rand::seq::SliceRandom;
    let mut rest: Vec<usize> = (0..n).filter(|&i| i != first).collect();
    rest.shuffle(&mut rand::thread_rng());
    let mut order = Vec::with_capacity(n);
    order.push(first);
    order.extend(rest);
    order
}

impl Queue {
    /// `start` : indice du titre de départ dans `tracks` (borné).
    pub fn new(tracks: Vec<Entry>, start: usize, shuffle: bool, repeat: Repeat) -> Queue {
        let n = tracks.len();
        let start = start.min(n.saturating_sub(1));
        let (order, pos) = if n == 0 {
            (vec![], 0)
        } else if shuffle {
            (shuffled_with_first(n, start), 0)
        } else {
            ((0..n).collect(), start)
        };
        Queue { tracks, order, pos, shuffle, repeat }
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }
    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }
    pub fn shuffle(&self) -> bool {
        self.shuffle
    }
    pub fn repeat(&self) -> Repeat {
        self.repeat
    }
    /// Numéro (à partir de 1) du titre en cours dans l'ordre de lecture.
    pub fn number(&self) -> usize {
        if self.is_empty() { 0 } else { self.pos + 1 }
    }
    pub fn current(&self) -> Option<&Entry> {
        self.order.get(self.pos).and_then(|&i| self.tracks.get(i))
    }
    /// Indice du titre en cours dans la liste d'origine.
    pub fn current_index(&self) -> Option<usize> {
        self.order.get(self.pos).copied()
    }

    /// Titre suivant. `auto` : la fin du titre précédent (la répétition d'un seul titre s'applique) ; sinon l'utilisateur a demandé « suivant ».
    /// `None` : la file est terminée.
    pub fn next(&mut self, auto: bool) -> Option<&Entry> {
        if self.is_empty() {
            return None;
        }
        if auto && self.repeat == Repeat::One {
            return self.current();
        }
        if self.pos + 1 < self.order.len() {
            self.pos += 1;
        } else if self.repeat == Repeat::All || (!auto && self.repeat == Repeat::One) {
            if self.shuffle && self.order.len() > 1 {
                // nouveau tour : nouvel ordre, sans rejouer tout de suite le dernier titre
                let last = self.order[self.pos];
                let mut o = shuffled_with_first(self.order.len(), (last + 1) % self.order.len());
                if o[0] == last {
                    o.swap(0, 1);
                }
                self.order = o;
            }
            self.pos = 0;
        } else {
            return None;
        }
        self.current()
    }

    /// Titre précédent ; au tout début, le titre en cours recommence (ou la fin de la file si elle se répète).
    pub fn previous(&mut self) -> Option<&Entry> {
        if self.is_empty() {
            return None;
        }
        if self.pos > 0 {
            self.pos -= 1;
        } else if self.repeat == Repeat::All {
            self.pos = self.order.len() - 1;
        }
        self.current()
    }

    /// Les titres qui viennent après le titre en cours, dans l'ordre de lecture (au plus `max`). Quand toute la file se répète,
    /// le début suit la fin (en aléatoire, le prochain tour sera mélangé de nouveau : seul le tour en cours est annoncé).
    pub fn upcoming(&self, max: usize) -> Vec<&Entry> {
        if self.is_empty() {
            return Vec::new();
        }
        let after = self.order.len() - self.pos - 1;
        let wrap = if self.repeat == Repeat::All && !self.shuffle { self.pos } else { 0 };
        (1..=after + wrap).take(max).map(|d| &self.tracks[self.order[(self.pos + d) % self.order.len()]]).collect()
    }

    /// Saute au titre qui vient `offset` places après le titre en cours (1 = le suivant), dans l'ordre de `upcoming`.
    pub fn jump(&mut self, offset: usize) -> Option<&Entry> {
        if offset == 0 || offset > self.upcoming(usize::MAX).len() {
            return None;
        }
        self.pos = (self.pos + offset) % self.order.len();
        self.current()
    }

    /// Active / désactive l'aléatoire sans changer le titre en cours.
    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle || self.is_empty() {
            self.shuffle = on;
            return;
        }
        let cur = self.order[self.pos];
        if on {
            self.order = shuffled_with_first(self.tracks.len(), cur);
            self.pos = 0;
        } else {
            self.order = (0..self.tracks.len()).collect();
            self.pos = cur;
        }
        self.shuffle = on;
    }

    pub fn set_repeat(&mut self, r: Repeat) {
        self.repeat = r;
    }

    /// Complète les informations du titre en cours (titre, artiste, durée lus dans le fichier).
    pub fn update_current(&mut self, e: Entry) {
        if let Some(&i) = self.order.get(self.pos) {
            self.tracks[i] = e;
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.tracks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(n: usize) -> Vec<Entry> {
        (0..n).map(|i| Entry { path: PathBuf::from(format!("{i}.mp3")), title: format!("t{i}"), artist: String::new(), duration: None }).collect()
    }
    fn name(q: &Queue) -> String {
        q.current().map(|e| e.title.clone()).unwrap_or_default()
    }

    fn titles(v: Vec<&Entry>) -> Vec<String> {
        v.iter().map(|e| e.title.clone()).collect()
    }

    #[test]
    fn upcoming_lists_what_plays_next_and_jump_goes_there() {
        let mut q = Queue::new(entries(4), 1, false, Repeat::Off);
        assert_eq!(titles(q.upcoming(10)), ["t2", "t3"]);
        assert_eq!(titles(q.upcoming(1)), ["t2"]);
        q.set_repeat(Repeat::All);
        assert_eq!(titles(q.upcoming(10)), ["t2", "t3", "t0"]);
        assert!(q.jump(0).is_none() && q.jump(4).is_none());
        assert_eq!(q.jump(3).map(|e| e.title.clone()), Some("t0".into()));
        assert_eq!(name(&q), "t0");
        // en aléatoire : la liste annoncée est exactement ce qui sera joué
        let mut q = Queue::new(entries(6), 0, true, Repeat::Off);
        let announced = titles(q.upcoming(10));
        assert_eq!(announced.len(), 5);
        for want in announced {
            assert_eq!(q.next(true).map(|e| e.title.clone()), Some(want));
        }
        assert!(q.upcoming(10).is_empty());
        assert!(Queue::new(Vec::new(), 0, false, Repeat::All).upcoming(3).is_empty());
    }

    #[test]
    fn plays_in_order_and_ends() {
        let mut q = Queue::new(entries(3), 0, false, Repeat::Off);
        assert_eq!(name(&q), "t0");
        assert_eq!(q.next(true).map(|e| e.title.clone()), Some("t1".into()));
        assert_eq!(q.next(true).map(|e| e.title.clone()), Some("t2".into()));
        assert!(q.next(true).is_none(), "fin de la file");
        assert_eq!(name(&q), "t2", "la position ne sort pas de la file");
    }

    #[test]
    fn starts_where_asked_and_clamps() {
        assert_eq!(name(&Queue::new(entries(5), 3, false, Repeat::Off)), "t3");
        assert_eq!(name(&Queue::new(entries(5), 99, false, Repeat::Off)), "t4");
        let q = Queue::new(vec![], 0, true, Repeat::All);
        assert!(q.current().is_none() && q.is_empty() && q.number() == 0);
        let mut q = q;
        assert!(q.next(true).is_none() && q.previous().is_none());
    }

    #[test]
    fn repeat_all_wraps_and_repeat_one_only_loops_on_automatic_advance() {
        let mut q = Queue::new(entries(2), 1, false, Repeat::All);
        assert_eq!(q.next(true).map(|e| e.title.clone()), Some("t0".into()));
        let mut q = Queue::new(entries(3), 1, false, Repeat::One);
        assert_eq!(q.next(true).map(|e| e.title.clone()), Some("t1".into()), "fin d'un titre : il recommence");
        assert_eq!(q.next(false).map(|e| e.title.clone()), Some("t2".into()), "« suivant » passe bien au suivant");
        assert_eq!(q.next(false).map(|e| e.title.clone()), Some("t0".into()), "et revient au début à la fin");
    }

    #[test]
    fn previous_goes_back_then_restarts_the_first() {
        let mut q = Queue::new(entries(3), 2, false, Repeat::Off);
        assert_eq!(q.previous().map(|e| e.title.clone()), Some("t1".into()));
        q.previous();
        assert_eq!(q.previous().map(|e| e.title.clone()), Some("t0".into()), "au début : le titre en cours");
        let mut q = Queue::new(entries(3), 0, false, Repeat::All);
        assert_eq!(q.previous().map(|e| e.title.clone()), Some("t2".into()));
    }

    #[test]
    fn shuffle_plays_every_track_once_starting_with_the_chosen_one() {
        for _ in 0..30 {
            let mut q = Queue::new(entries(8), 5, true, Repeat::Off);
            assert_eq!(name(&q), "t5");
            let mut seen = vec![name(&q)];
            while let Some(e) = q.next(true) {
                seen.push(e.title.clone());
            }
            seen.sort();
            let mut all: Vec<String> = (0..8).map(|i| format!("t{i}")).collect();
            all.sort();
            assert_eq!(seen, all, "chaque titre une seule fois");
        }
    }

    #[test]
    fn toggling_shuffle_keeps_the_current_track() {
        let mut q = Queue::new(entries(6), 3, false, Repeat::Off);
        q.set_shuffle(true);
        assert_eq!(name(&q), "t3");
        assert!(q.shuffle());
        q.set_shuffle(false);
        assert_eq!(name(&q), "t3");
        assert_eq!(q.next(true).map(|e| e.title.clone()), Some("t4".into()), "l'ordre d'origine est revenu");
    }

    #[test]
    fn a_new_shuffled_round_does_not_replay_the_last_track_first() {
        for _ in 0..50 {
            let mut q = Queue::new(entries(4), 0, true, Repeat::All);
            let mut last = name(&q);
            for _ in 0..12 {
                let e = q.next(true).unwrap().title.clone();
                assert_ne!(e, last, "deux fois de suite le même titre");
                last = e;
            }
        }
    }

    #[test]
    fn repeat_cycles_and_current_can_be_refreshed() {
        assert_eq!(Repeat::Off.cycle().cycle().cycle(), Repeat::Off);
        let mut q = Queue::new(entries(2), 0, false, Repeat::Off);
        q.update_current(Entry { path: "0.mp3".into(), title: "Vrai titre".into(), artist: "Moi".into(), duration: Some(12.0) });
        assert_eq!(q.current().unwrap().artist, "Moi");
        assert_eq!(q.entries()[0].title, "Vrai titre");
    }
}
