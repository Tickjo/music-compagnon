//! Commandes tapées sur Discord (« /pause », « /jouer »…) : le serveur a vérifié qui les tape, l'application de l'hôte les exécute
//! et compose la réponse affichée dans le salon.

use super::*;
use crate::i18n::tr;

/// Titres listés par réponse.
const LISTED: usize = 10;

/// Nom de fichier ou titre inséré dans un message Discord : sans mise en forme involontaire.
fn md(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().filter(|c| !c.is_control()).take(100) {
        if matches!(c, '\\' | '*' | '_' | '~' | '`' | '|' | '>' | '<' | '@' | '#' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn time(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn repeat_name(r: Repeat) -> String {
    tr(match r {
        Repeat::Off => "désactivée",
        Repeat::All => "toute la liste",
        Repeat::One => "le titre en cours",
    })
    .to_string()
}

/// Tous les mots cherchés sont dans le nom, sans tenir compte des majuscules.
fn matches(name: &str, words: &str) -> bool {
    let name = name.to_lowercase();
    words.to_lowercase().split_whitespace().all(|w| name.contains(w))
}

/// Titres par page de /playlist-voir.
const PAGE: usize = 20;

/// Réponse à une commande, à des propositions de saisie ou à un bouton de page.
#[derive(Default)]
pub(super) struct Answer {
    text: String,
    /// Visible par la seule personne qui a tapé la commande.
    private: bool,
    choices: Vec<(String, String)>,
    prev: Option<String>,
    next: Option<String>,
}

impl Answer {
    pub(super) fn message(self, rid: u64) -> Value {
        json!({"t": "reply", "rid": rid, "text": self.text, "private": self.private, "choices": self.choices, "prev": self.prev, "next": self.next})
    }
}

fn done(text: impl Into<String>) -> Answer {
    Answer { text: text.into(), ..Answer::default() }
}

fn private(text: impl Into<String>) -> Answer {
    Answer { private: true, ..done(text) }
}

fn refused(text: &str) -> Answer {
    private(tr(text).to_string())
}

/// Un nom tel que Discord l'accepte en proposition (100 caractères).
fn choice(name: &str) -> (String, String) {
    let n: String = name.chars().filter(|c| !c.is_control()).take(100).collect();
    (n.clone(), n)
}

impl Inner {
    pub(super) fn on_command(self: &Arc<Self>, name: &str, target: &str, arg: Option<&str>) -> Answer {
        if !self.session_is_mine() {
            return refused("Le bot n'est dans aucun salon.");
        }
        let now = lock(&self.view).now.clone();
        let stopped = now.state == PlayState::Stopped;
        let arg = arg.map(str::trim).filter(|a| !a.is_empty());
        match name {
            "complete" => Answer { choices: self.suggestions(target, arg.unwrap_or("")), ..Answer::default() },
            "playlist-view" => self.view_playlist(arg.unwrap_or("")),
            "pause" | "resume" => {
                if stopped {
                    return refused("Rien en lecture.");
                }
                let pause = name == "pause";
                self.pause_resume(pause);
                done(tr(if pause { "⏸ En pause." } else { "▶ Lecture reprise." }).to_string())
            }
            "stop" => {
                self.reset_engine();
                self.send_quiet(json!({"t": "stop"}));
                self.publish_state();
                done(tr("⏹ Musique arrêtée.").to_string())
            }
            "next" | "previous" => {
                let forward = name == "next";
                if stopped && lock(&self.eng).queue.is_none() {
                    return refused("Rien en lecture.");
                }
                if !self.step(forward) {
                    return refused("C'était le dernier titre.");
                }
                self.announce_current(if forward { "⏭" } else { "⏮" })
            }
            "restart" => {
                let (slot, generation) = {
                    let e = lock(&self.eng);
                    (e.cur.clone(), e.generation)
                };
                let Some(slot) = slot else { return refused("Rien en lecture.") };
                self.play_slot(slot, generation);
                self.announce_current("↩")
            }
            "jump" => {
                let n = arg.and_then(|a| a.parse::<usize>().ok()).unwrap_or(1);
                if !self.switch(|q| q.jump(n).is_some()) {
                    return refused("Pas de titre à ce numéro : regarde la file avec /file.");
                }
                self.announce_current("⏭")
            }
            "queue" => self.queue_text(),
            "nowplaying" => {
                if stopped {
                    return refused("Rien en lecture.");
                }
                let position = lock(&self.clock).position();
                let (volume, shuffle, repeat) = {
                    let s = lock(&self.settings);
                    (s.volume, s.shuffle, s.repeat)
                };
                let artist = if now.artist.is_empty() { String::new() } else { format!(" — {}", md(&now.artist)) };
                let length = now.duration.map_or_else(|| time(position), |d| format!("{} / {}", time(position.min(d)), time(d)));
                let state = if now.state == PlayState::Paused { "⏸" } else { "🎵" };
                done(format!(
                    "{state} **{}**{artist}\n{length} · {}/{}\n{}",
                    md(&now.title),
                    now.number,
                    now.total,
                    tr(&format!("Volume {} % · aléatoire : {} · répétition : {}", (volume * 100.0).round() as u32, tr(if shuffle { "oui" } else { "non" }), repeat_name(repeat)))
                ))
            }
            "volume" => match arg.and_then(|a| a.parse::<u32>().ok()) {
                Some(v) => {
                    let v = v.min(100);
                    self.set_volume(v as f32 / 100.0);
                    done(tr(&format!("🔊 Volume : {} %", v)).to_string())
                }
                None => done(tr(&format!("🔊 Volume : {} %", (lock(&self.settings).volume * 100.0).round() as u32)).to_string()),
            },
            "shuffle" => {
                self.toggle_shuffle();
                done(tr(if lock(&self.settings).shuffle { "🔀 Lecture aléatoire activée." } else { "Lecture aléatoire désactivée." }).to_string())
            }
            "repeat" => {
                let r = match arg {
                    Some("off") => Repeat::Off,
                    Some("all") => Repeat::All,
                    Some("one") => Repeat::One,
                    _ => lock(&self.settings).repeat.cycle(),
                };
                self.set_repeat(r);
                done(tr(&format!("🔁 Répétition : {}", repeat_name(r))).to_string())
            }
            "playlists" => self.playlists_text(),
            "playlist" => {
                let Some(wanted) = arg else { return refused("Quelle playlist ?") };
                match self.find_playlist(wanted) {
                    Some((n, index)) => self.start_from_discord(index, 0, &tr(&format!("▶ Playlist : {}", md(&n)))),
                    None => refused("Aucune playlist de ce nom : regarde la liste avec /playlists."),
                }
            }
            "play" => {
                let Some(wanted) = arg else { return refused("Quel titre ?") };
                self.play_named(wanted)
            }
            "status" => {
                let mode = match arg {
                    Some("lyrics") => StatusMode::Lyrics,
                    Some("title") => StatusMode::Title,
                    Some("off") => StatusMode::Off,
                    _ => lock(&self.settings).status(),
                };
                if arg.is_some() {
                    self.set_status(mode);
                }
                done(tr(match mode {
                    StatusMode::Lyrics => "🎤 Statut du salon : les paroles.",
                    StatusMode::Title => "🎵 Statut du salon : le titre et l'artiste.",
                    StatusMode::Off => "Statut du salon : rien.",
                })
                .to_string())
            }
            _ => refused("Commande inconnue : mets l'application à jour."),
        }
    }

    fn announce_current(&self, icon: &str) -> Answer {
        let title = lock(&self.eng).queue.as_ref().and_then(|q| q.current().map(|e| e.title.clone())).unwrap_or_default();
        done(format!("{icon} **{}**", md(&title)))
    }

    fn start_from_discord(self: &Arc<Self>, index: usize, start: usize, text: &str) -> Answer {
        let tracks: Vec<Entry> = self.library.tracks(index).iter().map(|p| crate::audiolib::entry_from_path(p)).collect();
        if tracks.is_empty() {
            return refused("Cette playlist est vide");
        }
        self.play_queue(tracks, start);
        done(text)
    }

    /// Playlists (dossiers) puis fichiers isolés : (nom, numéro).
    fn all_playlists(&self) -> Vec<(String, usize)> {
        let mut all: Vec<(String, usize)> = self.library.playlists().into_iter().enumerate().map(|(i, p)| (p.name, i)).collect();
        if self.library.single_files() > 0 {
            all.push((tr("Fichiers ajoutés").to_string(), self.library.files_index()));
        }
        all
    }

    fn find_playlist(&self, wanted: &str) -> Option<(String, usize)> {
        let all = self.all_playlists();
        let lower = wanted.to_lowercase();
        all.iter().find(|(n, _)| n.to_lowercase() == lower).or_else(|| all.iter().find(|(n, _)| matches(n, wanted))).cloned()
    }

    /// Titres (noms de fichiers) de la playlist en cours ; vide : rien n'est en file.
    fn queued_titles(&self) -> Vec<String> {
        lock(&self.eng).queue.as_ref().map_or_else(Vec::new, |q| q.entries().iter().map(|e| e.title.clone()).collect())
    }

    fn suggestions(&self, target: &str, typed: &str) -> Vec<(String, String)> {
        let names: Vec<String> = if target == "play" {
            let mut titles = self.queued_titles();
            if titles.is_empty() {
                titles = self.all_playlists().iter().flat_map(|(_, i)| self.library.tracks(*i)).map(|p| crate::audiolib::entry_from_path(&p).title).collect();
            }
            titles
        } else {
            self.all_playlists().into_iter().map(|(n, _)| n).collect()
        };
        let mut seen = std::collections::HashSet::new();
        names.iter().filter(|n| matches(n, typed)).map(|n| choice(n)).filter(|c| !c.0.is_empty() && seen.insert(c.0.clone())).take(mc_bot::proto::MAX_CHOICES).collect()
    }

    /// /jouer : le titre exact d'abord (celui d'une proposition), dans la playlist en cours puis ailleurs ; sinon les mots tapés.
    fn play_named(self: &Arc<Self>, wanted: &str) -> Answer {
        let exact = |title: &str| choice(title).0 == wanted;
        let queued = lock(&self.eng).queue.as_ref().map(|q| q.entries().to_vec()).unwrap_or_default();
        if let Some(i) = queued.iter().position(|e| exact(&e.title)) {
            let title = queued[i].title.clone();
            self.play_queue(queued, i);
            return done(format!("▶ **{}**", md(&title)));
        }
        let titles: Vec<(usize, usize, String)> = self
            .all_playlists()
            .iter()
            .flat_map(|(_, index)| self.library.tracks(*index).iter().enumerate().map(|(i, p)| (*index, i, crate::audiolib::entry_from_path(p).title)).collect::<Vec<_>>())
            .collect();
        match titles.iter().find(|t| exact(&t.2)).or_else(|| titles.iter().find(|t| matches(&t.2, wanted))) {
            Some((index, i, title)) => self.start_from_discord(*index, *i, &format!("▶ **{}**", md(title))),
            None => refused("Aucun fichier de ce nom chez l'hôte."),
        }
    }

    /// `arg` : un nom de playlist, ou « @numéro/page » (bouton).
    fn view_playlist(&self, arg: &str) -> Answer {
        let all = self.all_playlists();
        let from_button = arg.strip_prefix('@').and_then(|r| r.split_once('/')).and_then(|(i, p)| Some((i.parse::<usize>().ok()?, p.parse::<usize>().ok()?)));
        let found = match from_button {
            Some((index, page)) => all.iter().find(|(_, i)| *i == index).map(|(n, i)| (n.clone(), *i, page)),
            None => self.find_playlist(arg).map(|(n, i)| (n, i, 0)),
        };
        let Some((name, index, page)) = found.filter(|_| !arg.is_empty()) else { return refused("Aucune playlist de ce nom : regarde la liste avec /playlists.") };
        let tracks = self.library.tracks(index);
        if tracks.is_empty() {
            return refused("Cette playlist est vide");
        }
        let pages = tracks.len().div_ceil(PAGE);
        let page = page.min(pages - 1);
        let mut out = format!("**{}** · {}/{}", md(&name), page + 1, pages);
        for (i, p) in tracks.iter().enumerate().skip(page * PAGE).take(PAGE) {
            let title: String = crate::audiolib::entry_from_path(p).title.chars().take(70).collect();
            out.push_str(&format!("\n{}. {}", i + 1, md(&title)));
        }
        Answer {
            prev: (page > 0).then(|| format!("@{index}/{}", page - 1)),
            next: (page + 1 < pages).then(|| format!("@{index}/{}", page + 1)),
            ..private(out)
        }
    }

    fn playlists_text(&self) -> Answer {
        let all = self.all_playlists();
        if all.is_empty() {
            return refused("L'hôte n'a pas encore ajouté de musique.");
        }
        let mut out = tr("**Playlists**").to_string();
        for (name, index) in all.iter().take(25) {
            out.push_str(&format!("\n• {} ({})", md(name), self.library.tracks(*index).len()));
        }
        private(out)
    }

    fn queue_text(&self) -> Answer {
        let e = lock(&self.eng);
        let Some(q) = e.queue.as_ref() else { return refused("La file est vide.") };
        let Some(current) = q.current() else { return refused("La file est vide.") };
        let mut out = format!("🎵 **{}** ({}/{})", md(&current.title), q.number(), q.len());
        let next = q.upcoming(LISTED + 1);
        for (i, t) in next.iter().take(LISTED).enumerate() {
            out.push_str(&format!("\n{}. {}", i + 1, md(&t.title)));
        }
        if next.len() > LISTED {
            out.push_str("\n…");
        }
        done(out)
    }
}
