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

/// Réponse : texte et « visible par la seule personne qui a tapé la commande ».
type Answer = (String, bool);

fn done(text: impl Into<String>) -> Answer {
    (text.into(), false)
}

fn refused(text: &str) -> Answer {
    (tr(text).to_string(), true)
}

impl Inner {
    pub(super) fn on_command(self: &Arc<Self>, name: &str, arg: Option<&str>) -> Answer {
        if !self.session_is_mine() {
            return refused("Le bot n'est dans aucun salon.");
        }
        let now = lock(&self.view).now.clone();
        let stopped = now.state == PlayState::Stopped;
        let arg = arg.map(str::trim).filter(|a| !a.is_empty());
        match name {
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
                let all = self.all_playlists();
                let lower = wanted.to_lowercase();
                let found = all.iter().find(|(n, _)| n.to_lowercase() == lower).or_else(|| all.iter().find(|(n, _)| matches(n, wanted)));
                match found {
                    Some((n, index)) => self.start_from_discord(*index, 0, &tr(&format!("▶ Playlist : {}", md(n)))),
                    None => refused("Aucune playlist de ce nom : regarde la liste avec /playlists."),
                }
            }
            "play" => {
                let Some(wanted) = arg else { return refused("Quel titre ?") };
                for (_, index) in self.all_playlists() {
                    let files = self.library.tracks(index);
                    let found = files.iter().enumerate().find_map(|(i, p)| {
                        let title = crate::audiolib::entry_from_path(p).title;
                        matches(&title, wanted).then_some((i, title))
                    });
                    if let Some((i, title)) = found {
                        return self.start_from_discord(index, i, &format!("▶ **{}**", md(&title)));
                    }
                }
                refused("Aucun fichier de ce nom chez l'hôte.")
            }
            "lyrics" => {
                let on = !lock(&self.settings).status_lyrics;
                self.set_status_lyrics(on);
                done(tr(if on { "🎤 Paroles affichées sous le nom du salon." } else { "Paroles masquées." }).to_string())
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

    fn playlists_text(&self) -> Answer {
        let all = self.all_playlists();
        if all.is_empty() {
            return refused("L'hôte n'a pas encore ajouté de musique.");
        }
        let mut out = tr("**Playlists**").to_string();
        for (name, index) in all.iter().take(25) {
            out.push_str(&format!("\n• {} ({})", md(name), self.library.tracks(*index).len()));
        }
        (out, true)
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
