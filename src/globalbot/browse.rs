//! Playlists de l'hôte vues par un ami autorisé, et file d'attente. L'ami demande une page (dossiers, titres d'un dossier ou file),
//! le serveur vérifie son autorisation et l'application de l'hôte répond : rien de la bibliothèque n'est envoyé sans demande.

use super::*;
use base64::Engine as _;
use mc_bot::proto::{BROWSE_PAGE, clean_text};

/// Ce que l'on demande à voir chez l'hôte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Browse {
    /// Les playlists (dossiers, puis fichiers isolés).
    Lists,
    /// Les titres de la playlist de ce numéro.
    Tracks(usize),
    /// Le titre en cours, puis les suivants.
    Queue,
}

impl Browse {
    fn wire(self) -> (&'static str, usize) {
        match self {
            Browse::Lists => ("lists", 0),
            Browse::Tracks(n) => ("tracks", n),
            Browse::Queue => ("queue", 0),
        }
    }

    fn from_wire(kind: &str, list: usize) -> Option<Browse> {
        match kind {
            "lists" => Some(Browse::Lists),
            "tracks" => Some(Browse::Tracks(list)),
            "queue" => Some(Browse::Queue),
            _ => None,
        }
    }

    /// Au bout de combien de temps une page reçue est redemandée (la file avance, les dossiers changent peu).
    fn fresh_for(self) -> Duration {
        match self {
            Browse::Queue => Duration::from_secs(3),
            _ => Duration::from_secs(20),
        }
    }
}

/// Une ligne : une playlist (`sub` : nombre de titres, `index` : son numéro), un titre, ou une entrée de la file (`index` : rang à partir
/// du titre en cours, qui est le 0).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Item {
    pub name: String,
    pub sub: String,
    pub index: usize,
    /// Identifiant de la pochette chez l'hôte (vide : aucune), voir `friend_cover`.
    pub cover: String,
}

/// Seuls les identifiants que l'hôte fabrique (16 chiffres hexadécimaux) sont acceptés.
fn art_id(s: &str) -> Option<&str> {
    mc_bot::proto::valid_art_id(s).then_some(s)
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Page {
    pub total: usize,
    pub items: Vec<Item>,
}

#[derive(Default)]
pub(super) struct Cached {
    page: Option<Page>,
    received: Option<Instant>,
    asked: Option<Instant>,
}

impl GlobalBot {
    /// Ami : page commençant à `offset` (multiple de `BROWSE_PAGE`). `None` : pas encore reçue ; elle est demandée au passage.
    pub fn browse(&self, what: Browse, offset: usize) -> Option<Page> {
        let i = &self.inner;
        let mut cache = lock(&i.library_cache);
        let c = cache.entry((what, offset)).or_default();
        let stale = c.received.is_none_or(|t| t.elapsed() > what.fresh_for());
        if stale && c.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            c.asked = Some(Instant::now());
            let (kind, list) = what.wire();
            i.send_quiet(json!({"t": "browse", "kind": kind, "list": list, "offset": offset}));
        }
        c.page.clone()
    }

    /// Ami : adresse affichable de la pochette `id`. `None` : pas encore reçue ; elle est demandée au passage.
    pub fn friend_cover(&self, id: &str) -> Option<String> {
        let id = art_id(id)?;
        if let Some(url) = crate::cover::friend_url(id) {
            return Some(url);
        }
        let mut asked = lock(&self.inner.art_asked);
        if asked.get(id).is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            asked.insert(id.to_string(), Instant::now());
            self.inner.send_quiet(json!({"t": "browse", "kind": "art", "art": id}));
        }
        None
    }

    /// Ami : lance une playlist de l'hôte à partir d'un titre (ou au hasard).
    pub fn remote_play(&self, list: usize, track: usize, shuffle: bool) {
        self.inner.send(json!({"t": "ctl", "a": if shuffle { "shuffled" } else { "playlist" }, "list": list, "i": track}));
    }

    /// Ami : saute au n-ième titre à venir de la file de l'hôte.
    pub fn remote_jump(&self, n: usize) {
        self.inner.send(json!({"t": "ctl", "a": "jump", "i": n}));
    }

    /// Hôte : le titre en cours (le premier, quand il y en a un) puis les suivants.
    pub fn queue(&self) -> Vec<(String, String, PathBuf)> {
        self.inner.queue_rows()
    }

    /// Hôte : saute au n-ième titre à venir.
    pub fn jump(&self, n: usize) {
        self.inner.switch(|q| q.jump(n).is_some());
    }

    /// Hôte : fichier en cours de lecture dans le salon.
    pub fn current_path(&self) -> Option<PathBuf> {
        lock(&self.inner.eng).queue.as_ref().and_then(|q| q.current()).map(|t| t.path.clone())
    }
}

impl Inner {
    fn queue_rows(&self) -> Vec<(String, String, PathBuf)> {
        let e = lock(&self.eng);
        let Some(q) = e.queue.as_ref() else { return Vec::new() };
        q.current().into_iter().chain(q.upcoming(usize::MAX)).map(|t| (t.title.clone(), t.artist.clone(), t.path.clone())).collect()
    }

    pub(super) fn forget_library(&self) {
        lock(&self.library_cache).clear();
        lock(&self.art_asked).clear();
    }

    /// Identifiant à donner à l'ami pour la pochette de ce fichier ; seuls les fichiers ainsi annoncés peuvent être redemandés.
    fn share_art(&self, path: &std::path::Path) -> String {
        let Some(id) = crate::coverstore::share_id(path) else { return String::new() };
        let mut shared = lock(&self.shared_art);
        if shared.len() >= 5000 {
            shared.clear();
        }
        shared.insert(id.clone(), path.to_path_buf());
        id
    }

    /// Hôte : envoie à un ami autorisé la vignette d'une pochette qu'il a vue dans une page.
    pub(super) fn on_art_request(&self, from: &str, id: &str) {
        let allowed = lock(&self.view).session.as_ref().is_some_and(|s| s.mine && s.allowed.iter().any(|p| p.id == from));
        let Some(path) = art_id(id).filter(|_| allowed).and_then(|id| lock(&self.shared_art).get(id).cloned()) else { return };
        let Some(jpeg) = crate::coverstore::thumbnail(&path) else { return };
        let data = base64::engine::general_purpose::STANDARD.encode(jpeg);
        self.send_quiet(json!({"t": "art", "to": from, "art": id, "d": data}));
    }

    /// Ami : vignette reçue de l'hôte (seulement si elle a été demandée).
    pub(super) fn on_art(&self, v: &Value) {
        let Some(id) = v["art"].as_str().and_then(art_id) else { return };
        if !lock(&self.art_asked).contains_key(id) {
            return;
        }
        let Some(data) = v["d"].as_str().filter(|d| d.len() <= 3600) else { return };
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) else { return };
        crate::cover::register_friend(id, bytes);
        self.notify();
    }

    /// Hôte : répond à la demande d'un ami (autorisé).
    pub(super) fn on_browse(&self, from: &str, kind: &str, list: usize, offset: usize) {
        let allowed = lock(&self.view).session.as_ref().is_some_and(|s| s.mine && s.allowed.iter().any(|p| p.id == from));
        let Some(what) = Browse::from_wire(kind, list).filter(|_| allowed) else { return };
        let rows: Vec<Item> = match what {
            Browse::Lists => {
                let mut all: Vec<Item> = self.library.playlists().into_iter().enumerate().map(|(n, p)| Item { name: p.name, sub: p.tracks.to_string(), index: n, cover: String::new() }).collect();
                let files = self.library.single_files();
                if files > 0 {
                    all.push(Item { name: crate::i18n::ts("Fichiers isolés").to_string(), sub: files.to_string(), index: self.library.files_index(), cover: String::new() });
                }
                all
            }
            Browse::Tracks(n) => {
                let tracks = self.library.tracks(n);
                let total = tracks.len();
                let items = tracks.iter().enumerate().skip(offset).take(BROWSE_PAGE).map(|(t, p)| Item { name: crate::audiolib::entry_from_path(p).title, sub: String::new(), index: t, cover: self.share_art(p) }).collect();
                return self.send_page(from, what, offset, total, items);
            }
            Browse::Queue => {
                let rows = self.queue_rows();
                let total = rows.len();
                let items = rows.into_iter().enumerate().skip(offset).take(BROWSE_PAGE).map(|(n, (name, sub, path))| Item { name, sub, index: n, cover: self.share_art(&path) }).collect();
                return self.send_page(from, what, offset, total, items);
            }
        };
        let total = rows.len();
        self.send_page(from, what, offset, total, rows.into_iter().skip(offset).take(BROWSE_PAGE).collect());
    }

    fn send_page(&self, to: &str, what: Browse, offset: usize, total: usize, items: Vec<Item>) {
        let (kind, list) = what.wire();
        let items: Vec<Value> = items.iter().map(|x| json!({"n": clean_text(&x.name, 70), "s": clean_text(&x.sub, 40), "i": x.index, "c": x.cover})).collect();
        self.send_quiet(json!({"t": "library", "to": to, "kind": kind, "list": list, "offset": offset, "total": total, "items": items}));
    }

    /// Ami : page reçue de l'hôte.
    pub(super) fn on_library(&self, v: &Value) {
        let n = |k: &str| v[k].as_u64().and_then(|x| usize::try_from(x).ok()).unwrap_or(0);
        let Some(what) = v["kind"].as_str().and_then(|k| Browse::from_wire(k, n("list"))) else { return };
        let items = v["items"]
            .as_array()
            .map(|a| a.iter().take(BROWSE_PAGE).map(|x| Item { name: clean_text(x["n"].as_str().unwrap_or(""), 70), sub: clean_text(x["s"].as_str().unwrap_or(""), 40), index: x["i"].as_u64().and_then(|i| usize::try_from(i).ok()).unwrap_or(0), cover: x["c"].as_str().and_then(art_id).unwrap_or("").to_string() }).collect())
            .unwrap_or_default();
        if let Some(c) = lock(&self.library_cache).get_mut(&(what, n("offset"))) {
            c.page = Some(Page { total: n("total"), items });
            c.received = Some(Instant::now());
        }
        self.notify();
    }
}
