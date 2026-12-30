//! Fenêtre des playlists (Deezer) : MÊME mise en page que l'écran de playlists du mod Minecraft (`PlaylistScreen`) :
//! panneau 430 × 250 (mis à l'échelle), colonne de gauche = playlists (pochette, titre, nombre de titres), colonne de droite =
//! titres de la playlist choisie (pochette, titre, artiste, durée), boutons Aléatoire / Réessayer / Fermer en haut à droite,
//! clic sur un titre = lecture à partir de ce titre. Tout passe par le `Hub` (`gui_request` → extension Brave → Deezer).

use crate::LockExt as _;
use super::covers::CoverSet;
use super::theme::{self, MUTED, TEXT};
use crate::config::Platform;
use crate::manager::Manager;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2, ViewportBuilder, ViewportId};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Dimensions du mod (unités = pixels GUI Minecraft)
const PW: f32 = 430.0;
const PH: f32 = 250.0;
const ROW_PL: f32 = 26.0;
const ROW_TR: f32 = 24.0;
const LEFT_W: f32 = 158.0;
const FONT: f32 = 9.0;
/// Identifiant réservé de la « liste de lecture actuelle » (file d'attente de Deezer).
const QUEUE_ID: &str = "0";
/// Entrée « File d'attente » des onglets Spotify (jamais un identifiant de playlist) et Fichier local.
const SPOTIFY_QUEUE: &str = "__queue";
const LOCAL_QUEUE: usize = usize::MAX;
/// Délai avant de redemander une liste restée sans réponse.
const RETRY: Duration = Duration::from_secs(8);
const ERROR: Color32 = Color32::from_rgb(0xFF, 0x7B, 0x7B);

#[derive(Default)]
struct St {
    selected: Option<String>,
    list_req: Option<(String, Instant)>,
    tracks_req: HashMap<String, (String, Instant)>,
    play_req: Option<String>,
    error: Option<String>,
    pl_scroll: f32,
    tr_scroll: f32,
    /// Source affichée : `None` = choix automatique (Deezer si actif, sinon « Fichier local »).
    local_source: Option<bool>,
    /// Playlist locale choisie (indice dans la bibliothèque).
    local_sel: Option<usize>,
    /// Ami : playlist de l'hôte choisie (ou sa file).
    remote_sel: Option<usize>,
    /// L'onglet Spotify est affiché (quand il est proposé).
    spotify_source: bool,
    /// Playlist Spotify choisie.
    spotify_sel: Option<String>,
    /// Onglet dessiné à l'image précédente (`None` après une ouverture) : à chaque changement, on se replace sur le titre en cours.
    tab: Option<(bool, bool)>,
    /// À faire : choisir la liste en cours, puis amener à l'écran la liste choisie et le titre en cours.
    pick: bool,
    show_list: bool,
    show_track: bool,
}

pub struct Playlists {
    mgr: Arc<Manager>,
    covers: CoverSet,
    open: AtomicBool,
    /// Ouverte depuis le bot Discord : un clic lance la musique dans le salon vocal (au lieu du lecteur intégré), et seul « Fichier local » est proposé.
    bot: AtomicBool,
    /// La fenêtre a été mise à sa taille depuis son ouverture.
    placed: AtomicBool,
    /// À remettre au premier plan à la prochaine image (ouverture ou nouveau clic sur « Playlists »).
    raise: AtomicBool,
    family: Mutex<FontFamily>,
    st: Mutex<St>,
    /// Ajout de dossiers locaux (sélecteur Windows, glisser-déposer).
    adder: super::local_ui::LocalAdder,
}

/// Messages d'erreur : mêmes textes que le mod (`musicoverlay.error.*`).
fn explain(code: &str) -> String {
    match code {
        "gw_unavailable" => crate::i18n::ts("Accès aux playlists indisponible"),
        "queue_unavailable" => crate::i18n::ts("Liste de lecture indisponible (le lecteur Deezer ne l'expose pas)"),
        "no_player" => crate::i18n::ts("Lecteur Deezer introuvable"),
        "no_deezer_tab" => crate::i18n::ts("Aucun onglet Deezer ouvert dans ton navigateur"),
        "tab_unreachable" => crate::i18n::ts("Onglet Deezer injoignable (recharge-le)"),
        "timeout" => crate::i18n::ts("Pas de réponse (délai dépassé)"),
        "invalid_command" => crate::i18n::ts("Commande refusée par Music Compagnon"),
        "track_not_found_on_page" => crate::i18n::ts("Titre introuvable sur la page Deezer"),
        "track_not_found_in_playlist" => crate::i18n::ts("Titre introuvable dans cette playlist"),
        "track_not_started" => crate::i18n::ts("Le titre ne s'est pas lancé"),
        "player_api_failed" => crate::i18n::ts("Deezer a ignoré la demande de lecture"),
        "no_page_api" => crate::i18n::ts("Lecteur Deezer non exposé par la page (rien n'a été modifié)"),
        "busy" => crate::i18n::ts("Un autre titre est déjà en cours de lancement"),
        other => return crate::i18n::tr(&format!("Erreur : {other}")),
    }
    .into()
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn fmt_dur(secs: f64) -> String {
    let t = secs.max(0.0) as u64;
    format!("{}:{:02}", t / 60, t % 60)
}

fn a(c: [u8; 3], mul: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (255.0 * mul.clamp(0.0, 1.0)).round() as u8)
}

/// Pinceau en « pixels GUI » : tout est dessiné en unités du mod puis multiplié par `k`.
struct G<'a> {
    p: &'a egui::Painter,
    o: Pos2,
    k: f32,
    fam: FontFamily,
}

impl G<'_> {
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.o + Vec2::new(x, y) * self.k, Vec2::new(w, h) * self.k)
    }
    fn rad(&self, r: f32, w: f32, h: f32) -> CornerRadius {
        CornerRadius::same(((r.clamp(0.0, w.min(h) / 2.0)) * self.k).round().clamp(0.0, 255.0) as u8)
    }
    fn rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color32) {
        if w > 0.0 && h > 0.0 {
            self.p.rect_filled(self.r(x, y, w, h), self.rad(r, w, h), c);
        }
    }
    fn font(&self) -> FontId {
        FontId::new(FONT * self.k, self.fam.clone())
    }
    fn width(&self, t: &str) -> f32 {
        self.p.layout_no_wrap(t.to_string(), self.font(), Color32::WHITE).size().x / self.k
    }
    fn text(&self, x: f32, y: f32, t: &str, c: Color32) {
        self.p.text(self.o + Vec2::new(x, y - 1.0) * self.k, egui::Align2::LEFT_TOP, t, self.font(), c);
    }
    fn text_c(&self, cx: f32, y: f32, t: &str, c: Color32) {
        self.text(cx - self.width(t) / 2.0, y, t, c);
    }
    /// Une icône (carrée de côté `size`, teintée de `c`).
    fn icon(&self, ctx: &egui::Context, icon: super::icons::Icon, x: f32, y: f32, size: f32, c: Color32) {
        let tex = super::icons::texture(ctx, icon);
        self.p.image(tex.id(), self.r(x, y, size, size), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), c);
    }
    /// Tronque avec « … » (comme `Ui.fit`).
    fn fit(&self, t: &str, max_w: f32) -> String {
        if max_w <= 0.0 {
            return String::new();
        }
        if self.width(t) <= max_w {
            return t.to_string();
        }
        let chars: Vec<char> = t.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let cand: String = chars[..mid].iter().collect::<String>() + "…";
            if self.width(&cand) <= max_w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        chars[..lo].iter().collect::<String>() + "…"
    }
    fn note(&self, cx: f32, cy: f32, size: f32, c: Color32) {
        // même croix de croches que l'icône « note » du mod : tête + hampe + drapeau
        let h = size / 2.0;
        self.rrect(cx - h, cy + h / 2.0 - 1.0, h + 1.0, h / 2.0 + 2.0, 2.0, c);
        self.rrect(cx - 1.0, cy - h, 2.0, h * 1.5 + 1.0, 0.0, c);
        self.rrect(cx - 1.0, cy - h, h + 1.0, 2.0, 0.0, c);
    }
    fn close(&self, cx: f32, cy: f32, size: f32, c: Color32) {
        let h = size / 2.0;
        let pts = |a: Vec2, b: Vec2| Shape::line_segment([self.o + a * self.k, self.o + b * self.k], Stroke::new(1.4 * self.k, c));
        let (cx, cy) = (cx, cy);
        self.p.add(pts(Vec2::new(cx - h, cy - h), Vec2::new(cx + h, cy + h)));
        self.p.add(pts(Vec2::new(cx - h, cy + h), Vec2::new(cx + h, cy - h)));
    }
}

impl Playlists {
    pub fn new(mgr: Arc<Manager>, covers: CoverSet) -> Arc<Self> {
        Arc::new(Self { mgr, covers, open: AtomicBool::new(false), bot: AtomicBool::new(false), placed: AtomicBool::new(false), raise: AtomicBool::new(false), family: Mutex::new(FontFamily::Proportional), st: Mutex::default(), adder: Default::default() })
    }

    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    pub fn open(&self, ctx: &egui::Context) {
        self.bot.store(false, Ordering::SeqCst);
        self.show(ctx);
    }

    /// S'ouvre directement sur l'onglet « Fichier local » (là où se choisissent les dossiers de musique).
    pub fn open_local(&self, ctx: &egui::Context) {
        self.st.relock().local_source = Some(true);
        self.open(ctx);
    }

    /// Même fenêtre, mais pour le bot Discord : les playlists locales se lancent dans le salon vocal.
    pub fn open_for_bot(&self, ctx: &egui::Context) {
        self.bot.store(true, Ordering::SeqCst);
        self.show(ctx);
    }

    fn show(&self, ctx: &egui::Context) {
        // déjà ouverte : on ne la recentre pas (elle a pu être déplacée), on la remet seulement au premier plan
        if !self.open.swap(true, Ordering::SeqCst) {
            self.placed.store(false, Ordering::SeqCst);
        }
        self.raise.store(true, Ordering::SeqCst);
        self.st.relock().tab = None;
        // la liste de lecture de Deezer a pu changer depuis la dernière ouverture : on la redemande
        self.mgr.hub.forget_gui_tracks(QUEUE_ID);
        self.st.relock().tracks_req.remove(QUEUE_ID);
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    /// Appelé à chaque image de la fenêtre principale : affiche la fenêtre des playlists tant qu'elle est ouverte.
    pub fn update(self: &Arc<Self>, ctx: &egui::Context, family: FontFamily) {
        if !self.is_open() {
            return;
        }
        *self.family.relock() = family;
        let me = self.clone();
        let builder = ViewportBuilder::default()
            .with_title("Music Compagnon — Playlists")
            .with_decorations(false)
            .with_transparent(true)
            .with_inner_size([1.0, 1.0]);
        ctx.show_viewport_deferred(ViewportId::from_hash_of("music-compagnon-playlists"), builder, move |ui, _class| {
            // Sous Windows, la zone de la taille INITIALE d'une fenêtre transparente reste blanche (voir l'overlay) : on la crée
            // minuscule puis on la met à sa vraie taille, centrée sur l'écran, dès la première image.
            if !me.placed.swap(true, Ordering::SeqCst) {
                let size = Vec2::new(PW * 1.5, PH * 1.5);
                let mon = ui.ctx().input(|i| i.viewport().monitor_size).unwrap_or(Vec2::new(1920.0, 1080.0));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(((mon.x - size.x) / 2.0).max(0.0), ((mon.y - size.y) / 2.0).max(0.0))));
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
            if me.raise.swap(false, Ordering::SeqCst) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(true)); // réouverture avant la destruction de l'ancienne fenêtre
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            // Fermée : on CACHE la fenêtre tout de suite et on ne dessine plus rien (sinon une image de plus, vide ou
            // redimensionnée, clignote avant que la fenêtre soit détruite par la fenêtre principale).
            if !me.open.load(Ordering::SeqCst) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(false));
                return;
            }
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                me.open.store(false, Ordering::SeqCst);
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(false));
                ui.ctx().request_repaint_of(ViewportId::ROOT);
                return;
            }
            if me.ui(ui) {
                me.open.store(false, Ordering::SeqCst);
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(false));
                ui.ctx().request_repaint_of(ViewportId::ROOT);
                return;
            }
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        });
    }

    /// Une lecture lancée d'ici a réussi : la liste de lecture de Deezer n'est plus la même, on la redemandera.
    fn queue_changed(&self, st: &mut St) {
        st.play_req = None;
        st.tracks_req.remove(QUEUE_ID);
        self.mgr.hub.forget_gui_tracks(QUEUE_ID);
    }

    fn request(&self, msg: Value) -> Option<String> {
        match self.mgr.hub.gui_request(msg) {
            Ok(id) => Some(id),
            Err(e) => {
                self.st.relock().error = Some(e.to_string());
                None
            }
        }
    }

    /// Choisit la liste où se trouve le titre en cours, sans remplacer un choix qui le contient déjà.
    fn pick_current(&self, st: &mut St, view: &crate::state::View, local_mode: bool, spotify_mode: bool, bot: bool) {
        let playing = view.state.as_ref().is_some_and(|v| v.get("title").and_then(Value::as_str).is_some_and(|t| !t.is_empty()));
        if spotify_mode {
            if st.spotify_sel.is_none() && playing {
                st.spotify_sel = Some(SPOTIFY_QUEUE.to_string());
            }
        } else if !local_mode {
            if st.selected.is_none() && playing {
                st.selected = Some(QUEUE_ID.to_string());
            }
        } else if bot {
            if st.local_sel.is_none() && !self.mgr.global.queue().is_empty() {
                st.local_sel = Some(LOCAL_QUEUE);
            }
        } else {
            let lv = self.mgr.local.view();
            let Some(path) = lv.path.filter(|_| lv.active) else { return };
            let lib = &self.mgr.library;
            let has = |i: usize| lib.tracks(i).contains(&path);
            if st.local_sel == Some(LOCAL_QUEUE) || st.local_sel.is_some_and(has) {
                return;
            }
            st.local_sel = Some((0..=lib.files_index()).find(|i| has(*i)).unwrap_or(LOCAL_QUEUE));
            st.tr_scroll = 0.0;
        }
    }

    /// Dessine la fenêtre ; renvoie vrai quand l'utilisateur la ferme.
    fn ui(&self, ui: &mut egui::Ui) -> bool {
        let pal = theme::get();
        let full = ui.max_rect();
        let k = (full.width() / PW).min(full.height() / PH).max(0.5);
        let origin = full.center() - Vec2::new(PW, PH) * k / 2.0;
        let painter = ui.painter().clone();
        // fond transparent : seul le panneau arrondi est dessiné
        // fenêtre sans barre Windows : on la déplace en la saisissant sur tout endroit libre (les boutons et lignes passent devant)
        if ui.interact(full, ui.make_persistent_id("pl-drag"), Sense::drag()).drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let g = G { p: &painter, o: origin, k, fam: self.family.relock().clone() };
        g.p.rect(g.r(0.0, 0.0, PW, PH), g.rad(8.0, PW, PH), a(pal.bg, 1.0), Stroke::new(k.max(1.0), a(pal.border, 1.0)), StrokeKind::Inside);
        let mut closed = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let mut retry = false;
        let mut shuffle = false;

        let view = self.mgr.hub.view();
        let deezer = view.active.contains(&Platform::Deezer);
        let supported = deezer && view.status.extensions > 0;
        let mut st = self.st.relock();
        #[allow(deprecated)]
        let hit = |ui: &mut egui::Ui, id: &str, x: f32, y: f32, w: f32, h: f32| ui.interact(g.r(x, y, w, h), egui::Id::new(("pl", id)), Sense::click());

        // ── en-tête ────────────────────────────────────────────────────────────────────────────────────────────────────
        g.text(14.0, 13.0, "Playlists", a(TEXT, 1.0));
        // fermer
        let r = hit(ui, "close", PW - 26.0, 8.0, 18.0, 18.0);
        if r.hovered() {
            g.rrect(PW - 26.0, 8.0, 18.0, 18.0, 9.0, Color32::from_white_alpha(0x30));
        }
        g.close(PW - 17.0, 17.0, 8.0, a(if r.hovered() { TEXT } else { MUTED }, 1.0));
        closed |= r.clicked();
        // source : Deezer ou fichiers locaux (menus séparés) ; ouverte depuis le bot Discord, seulement les fichiers locaux
        let bot = self.bot.load(Ordering::SeqCst);
        let local_on = view.active.contains(&Platform::Local);
        let local_mode = bot || st.local_source.unwrap_or(!deezer && local_on);
        // l'onglet Spotify n'existe que si un compte Premium est relié par l'API officielle
        let spotify_tab = !bot && self.mgr.spotify_playlists_available();
        let spotify_mode = spotify_tab && st.spotify_source;
        // à l'ouverture et à chaque changement d'onglet : on se replace là où l'on en est
        if st.tab != Some((local_mode, spotify_mode)) {
            st.tab = Some((local_mode, spotify_mode));
            (st.pick, st.show_list, st.show_track) = (true, true, true);
        }
        if std::mem::take(&mut st.pick) {
            self.pick_current(&mut st, &view, local_mode, spotify_mode, bot);
        }
        if bot {
            g.text(70.0, 13.0, crate::i18n::ts("Bot Discord"), a(pal.accent_hi, 1.0));
        } else {
            // (identifiant, libellé, x, largeur) ; plus serrés quand il y a trois onglets, pour ne pas toucher « Aléatoire »
            let tabs: Vec<(&str, &str, f32, f32)> = if spotify_tab {
                vec![("src-deezer", crate::i18n::ts("Deezer"), 66.0, 48.0), ("src-local", crate::i18n::ts("Fichier local"), 117.0, 70.0), ("src-spotify", crate::i18n::ts("Spotify"), 190.0, 48.0)]
            } else {
                vec![("src-deezer", crate::i18n::ts("Deezer"), 70.0, 54.0), ("src-local", crate::i18n::ts("Fichier local"), 130.0, 74.0)]
            };
            for (id, label, x, w) in tabs {
                let r = hit(ui, id, x, 8.0, w, 18.0);
                let on = match id {
                    "src-spotify" => spotify_mode,
                    "src-local" => !spotify_mode && local_mode,
                    _ => !spotify_mode && !local_mode,
                };
                g.rrect(x, 8.0, w, 18.0, 9.0, if on { a(pal.accent, 1.0) } else if r.hovered() { a(pal.border, 1.0) } else { a(pal.panel_hi, 1.0) });
                g.text_c(x + w / 2.0, 13.0, label, if on { a(pal.on_accent, 1.0) } else { a(MUTED, 1.0) });
                if r.clicked() && !on {
                    st.spotify_source = id == "src-spotify";
                    if id != "src-spotify" {
                        st.local_source = Some(id == "src-local");
                    }
                    st.pl_scroll = 0.0;
                    st.tr_scroll = 0.0;
                }
            }
        }
        if spotify_mode {
            return closed | self.ui_spotify(ui, &g, &mut st);
        }
        // ami autorisé sur la session d'un autre : ce sont les playlists de l'hôte
        if bot && self.mgr.global.view().session.is_some_and(|s| !s.mine) {
            return closed | self.ui_remote(ui, &g, &mut st);
        }
        if local_mode {
            return closed | self.ui_local(ui, &g, &mut st, local_on, bot);
        }
        // réessayer
        let r = hit(ui, "retry", PW - 100.0, 8.0, 66.0, 18.0);
        g.rrect(PW - 100.0, 8.0, 66.0, 18.0, 9.0, if !supported { a(pal.panel_hi, 0.5) } else if r.hovered() { a(pal.border, 1.0) } else { a(pal.panel_hi, 1.0) });
        g.text_c(PW - 67.0, 13.0, crate::i18n::ts("Réessayer"), a(MUTED, if supported { 1.0 } else { 0.5 }));
        retry |= supported && r.clicked();
        // aléatoire (bouton principal)
        let sel_id = st.selected.clone();
        let can_shuffle = supported && sel_id.as_deref().is_some_and(|i| i != QUEUE_ID);
        let r = hit(ui, "shuffle", PW - 186.0, 8.0, 80.0, 18.0);
        let fill = if can_shuffle { if r.hovered() { a(pal.accent_hi, 1.0) } else { a(pal.accent, 1.0) } } else { a(pal.panel_hi, 0.5) };
        g.rrect(PW - 186.0, 8.0, 80.0, 18.0, 9.0, fill);
        let ink = if can_shuffle { a(pal.on_accent, 1.0) } else { a(MUTED, 0.5) };
        g.icon(ui.ctx(), super::icons::Icon::Shuffle, PW - 180.0, 10.0, 14.0, ink);
        g.text_c(PW - 133.0, 13.0, crate::i18n::ts("Aléatoire"), ink);
        shuffle |= can_shuffle && r.clicked();

        // ── message unique quand Deezer n'est pas utilisable ─────────────────────────────────────────────────────────────
        if !supported {
            let msg = if !deezer { crate::i18n::ts("Uniquement disponible pour Deezer") } else { crate::i18n::ts("Extension non connectée") };
            g.text_c(PW / 2.0, PH / 2.0 - 4.0, msg, a(MUTED, 1.0));
            return closed;
        }

        // ── résultats des commandes en attente (erreurs) ──────────────────────────────────────────────────────────────
        let mut pl_err: Option<String> = None;
        let mut tr_err: Option<String> = None;
        if let Some(Err(e)) = st.list_req.as_ref().and_then(|r| self.mgr.hub.gui_result(&r.0)) {
            pl_err = Some(explain(&e));
        }
        if let Some(Err(e)) = sel_id.as_ref().and_then(|i| st.tracks_req.get(i)).and_then(|r| self.mgr.hub.gui_result(&r.0)) {
            tr_err = Some(explain(&e));
        }
        match st.play_req.as_ref().and_then(|i| self.mgr.hub.gui_result(i)) {
            Some(Err(e)) => st.error = Some(explain(&e)),
            Some(Ok(())) => self.queue_changed(&mut st),
            None => {}
        }
        if let Some(e) = &st.error {
            let t = g.fit(e, PW - 320.0);
            g.text(120.0, 13.0, &t, ERROR);
        }

        // ── données ────────────────────────────────────────────────────────────────────────────────────────────────────
        let playlists = self.mgr.hub.gui_playlists();
        if retry {
            st.error = None;
            st.list_req = None;
            st.tracks_req.clear();
            self.mgr.hub.clear_gui_cache();
        }
        let stale = st.list_req.as_ref().is_none_or(|r| r.1.elapsed() > RETRY);
        if (playlists.is_none() || retry) && stale && pl_err.is_none() || retry {
            drop(st);
            let id = self.request(json!({"action": "getPlaylists"}));
            st = self.st.relock();
            st.list_req = id.map(|i| (i, Instant::now()));
        }
        let playlists = if retry { None } else { playlists };
        let mut entries: Option<Vec<(String, String, Option<String>, u64)>> = None;
        if let Some(list) = playlists.as_ref().and_then(Value::as_array) {
            let mut v = vec![(QUEUE_ID.to_string(), crate::i18n::ts("Liste de lecture actuelle").to_string(), None, 0u64)];
            v.extend(list.iter().map(|p| {
                let c = s(p, "cover");
                (s(p, "id"), s(p, "title"), (!c.is_empty()).then_some(c), p.get("count").and_then(Value::as_u64).unwrap_or(0))
            }));
            entries = Some(v);
        }

        let (list_top, list_bot) = (36.0, PH - 10.0);
        let list_h = list_bot - list_top;
        let ctx = ui.ctx().clone();
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let wheel = ctx.input(|i| i.smooth_scroll_delta.y);
        let panel = a(pal.panel, 1.0);
        let accent = pal.accent;

        // ── colonne de gauche : playlists ───────────────────────────────────────────────────────────────────────────────
        let lx = 12.0;
        g.rrect(lx, list_top, LEFT_W, list_h, 6.0, panel);
        let rows = (list_h / ROW_PL).floor().max(1.0) as usize;
        match &entries {
            None => draw_loading(&g, ui, lx, list_top, LEFT_W, list_top, list_bot, pl_err.as_deref(), pal.accent),
            Some(list) => {
                if wheel != 0.0 && pointer.is_some_and(|p| g.r(lx, list_top, LEFT_W, list_h).contains(p)) {
                    st.pl_scroll -= wheel / (ROW_PL * k);
                }
                let max = list.len().saturating_sub(rows) as f32;
                st.pl_scroll = st.pl_scroll.clamp(0.0, max);
                if st.show_list
                    && let Some(sel) = st.selected.as_deref()
                    && let Some(at) = list.iter().position(|(id, ..)| id == sel)
                {
                    st.pl_scroll = scroll_to(at, list.len(), rows);
                    st.show_list = false;
                }
                let first = st.pl_scroll.floor() as usize;
                for i in 0..rows {
                    let Some((id, title, cover, count)) = list.get(first + i) else { break };
                    let ry = list_top + 2.0 + i as f32 * ROW_PL;
                    let r = hit(ui, &format!("pl{i}"), lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0);
                    let sel = sel_id.as_deref() == Some(id.as_str());
                    if sel {
                        g.rrect(lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0, 4.0, a(accent, 0.35));
                    } else if r.hovered() {
                        g.rrect(lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0, 4.0, Color32::from_white_alpha(0x30));
                    }
                    draw_cover(&g, &ctx, &self.covers, cover.as_deref(), lx + 5.0, ry + 1.0, 22.0);
                    if cover.is_none() {
                        g.rrect(lx + 5.0, ry + 1.0, 22.0, 22.0, 3.0, a(pal.panel_hi, 1.0));
                        let special = id == QUEUE_ID || title == crate::i18n::ts("Titres favoris");
                        g.note(lx + 16.0, ry + 12.0, 9.0, a(if special { accent } else { MUTED }, 1.0));
                    }
                    let t = g.fit(title, LEFT_W - 40.0);
                    g.text(lx + 32.0, ry + 3.0, &t, a(TEXT, 1.0));
                    if *count > 0 {
                        g.text(lx + 32.0, ry + 13.0, &crate::i18n::tr(&format!("{count} titres")), a(MUTED, 1.0));
                    }
                    if r.clicked() {
                        st.selected = Some(id.clone());
                        st.tr_scroll = 0.0; st.show_track = true;
                        st.show_list = false;
                    }
                }
                scrollbar(&g, ui, "left", lx + LEFT_W - 3.0, list_top + 2.0, list_h - 4.0, &mut st.pl_scroll, list.len(), rows);
            }
        }

        // ── colonne de droite : titres ──────────────────────────────────────────────────────────────────────────────────
        let rx = 12.0 + LEFT_W + 10.0;
        let rw = PW - 12.0 - LEFT_W - 10.0 - 12.0;
        g.rrect(rx, list_top, rw, list_h, 6.0, panel);
        let sel_id = st.selected.clone();
        match &sel_id {
            None => g.text_c(rx + rw / 2.0, (list_top + list_bot) / 2.0 - 4.0, crate::i18n::ts("Choisis une playlist"), a(MUTED, 1.0)),
            Some(sel) => {
                let tracks = self.mgr.hub.gui_tracks(sel);
                let t_stale = st.tracks_req.get(sel).is_none_or(|r| r.1.elapsed() > RETRY);
                if tracks.is_none() && t_stale && tr_err.is_none() {
                    drop(st);
                    let id = self.request(json!({"action": "getTracks", "playlistId": sel}));
                    st = self.st.relock();
                    if let Some(i) = id {
                        st.tracks_req.insert(sel.clone(), (i, Instant::now()));
                    }
                }
                match tracks.as_ref().and_then(Value::as_array) {
                    None => draw_loading(&g, ui, rx, list_top, rw, list_top, list_bot, tr_err.as_deref(), pal.accent),
                    Some(items) if items.is_empty() => g.text_c(rx + rw / 2.0, (list_top + list_bot) / 2.0 - 4.0, crate::i18n::ts("Cette playlist est vide"), a(MUTED, 1.0)),
                    Some(items) => {
                        let now = view.state.clone();
                        let rows = (list_h / ROW_TR).floor().max(1.0) as usize;
                        if wheel != 0.0 && pointer.is_some_and(|p| g.r(rx, list_top, rw, list_h).contains(p)) {
                            st.tr_scroll -= wheel / (ROW_TR * k);
                        }
                        if st.show_track {
                            if let Some(at) = items.iter().position(|t| is_current(now.as_ref(), t)) {
                                st.tr_scroll = scroll_to(at, items.len(), rows);
                            }
                            st.show_track = false;
                        }
                        st.tr_scroll = st.tr_scroll.clamp(0.0, items.len().saturating_sub(rows) as f32);
                        let first = st.tr_scroll.floor() as usize;
                        let mut play: Option<String> = None;
                        for i in 0..rows {
                            let Some(t) = items.get(first + i) else { break };
                            let ry = list_top + 2.0 + i as f32 * ROW_TR;
                            let r = hit(ui, &format!("tr{i}"), rx + 2.0, ry, rw - 10.0, ROW_TR - 2.0);
                            let playing = is_current(now.as_ref(), t);
                            if playing {
                                g.rrect(rx + 2.0, ry, rw - 8.0, ROW_TR - 2.0, 4.0, a(accent, 0.30));
                            } else if r.hovered() {
                                g.rrect(rx + 2.0, ry, rw - 8.0, ROW_TR - 2.0, 4.0, Color32::from_white_alpha(0x30));
                            }
                            let c = s(t, "cover");
                            draw_cover(&g, &ctx, &self.covers, (!c.is_empty()).then_some(c.as_str()), rx + 5.0, ry + 1.0, 20.0);
                            let dur = t.get("duration").and_then(Value::as_f64).filter(|d| *d > 0.0).map(fmt_dur).unwrap_or_default();
                            let text_w = rw - 8.0 - 30.0 - g.width(&dur) - 12.0;
                            let title = g.fit(&s(t, "title"), text_w);
                            let artist = g.fit(&s(t, "artist"), text_w);
                            g.text(rx + 30.0, ry + 2.0, &title, if playing { a(pal.accent_hi, 1.0) } else { a(TEXT, 1.0) });
                            g.text(rx + 30.0, ry + 12.0, &artist, a(MUTED, 1.0));
                            g.text(rx + rw - 14.0 - g.width(&dur), ry + 7.0, &dur, a(MUTED, 1.0));
                            if r.clicked() {
                                play = Some(s(t, "id"));
                            }
                        }
                        scrollbar(&g, ui, "right", rx + rw - 5.0, list_top + 2.0, list_h - 4.0, &mut st.tr_scroll, items.len(), rows);
                        if let Some(track) = play {
                            let msg = json!({"action": "playPlaylist", "playlistId": sel, "trackId": track});
                            drop(st);
                            let id = self.request(msg);
                            st = self.st.relock();
                            st.play_req = id;
                            st.error = None;
                        }
                    }
                }
            }
        }
        if shuffle
            && let Some(sel) = st.selected.clone() {
                drop(st);
                let id = self.request(json!({"action": "playPlaylist", "playlistId": sel, "shuffle": true}));
                let mut st = self.st.relock();
                st.play_req = id;
                st.error = None;
            }
        closed
    }

    /// Playlists du compte Spotify : mêmes colonnes que Deezer. Un clic sur un titre lance la playlist à partir de ce titre sur l'appareil Spotify actif.
    fn ui_spotify(&self, ui: &mut egui::Ui, g: &G, st: &mut St) -> bool {
        let pal = theme::get();
        let k = g.k;
        #[allow(deprecated)]
        let hit = |ui: &mut egui::Ui, id: &str, x: f32, y: f32, w: f32, h: f32| ui.interact(g.r(x, y, w, h), egui::Id::new(("pl-spotify", id)), Sense::click());
        let link = &self.mgr.spotify;
        self.mgr.spotify_load_playlists(false);
        let lists = link.playlists();
        let (list_top, list_bot) = (36.0, PH - 10.0);
        let list_h = list_bot - list_top;
        let ctx = ui.ctx().clone();
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let wheel = ctx.input(|i| i.smooth_scroll_delta.y);
        let panel = a(pal.panel, 1.0);
        let accent = pal.accent;
        let mut shuffle = false;
        let mut refresh = false;

        // actualiser
        let r = hit(ui, "refresh", PW - 100.0, 8.0, 66.0, 18.0);
        g.rrect(PW - 100.0, 8.0, 66.0, 18.0, 9.0, if r.hovered() { a(pal.border, 1.0) } else { a(pal.panel_hi, 1.0) });
        g.text_c(PW - 67.0, 13.0, crate::i18n::ts("Actualiser"), a(MUTED, 1.0));
        refresh |= r.clicked();
        // aléatoire : lance la playlist choisie en ordre mélangé
        let can_shuffle = st.spotify_sel.as_deref().is_some_and(|i| i != SPOTIFY_QUEUE);
        let r = hit(ui, "shuffle", PW - 186.0, 8.0, 80.0, 18.0);
        g.rrect(PW - 186.0, 8.0, 80.0, 18.0, 9.0, if can_shuffle { if r.hovered() { a(pal.accent_hi, 1.0) } else { a(pal.accent, 1.0) } } else { a(pal.panel_hi, 0.5) });
        let ink = if can_shuffle { a(pal.on_accent, 1.0) } else { a(MUTED, 0.5) };
        g.icon(&ctx, super::icons::Icon::Shuffle, PW - 180.0, 10.0, 14.0, ink);
        g.text_c(PW - 133.0, 13.0, crate::i18n::ts("Aléatoire"), ink);
        shuffle |= can_shuffle && r.clicked();
        if refresh {
            self.mgr.spotify_load_playlists(true);
            match st.spotify_sel.as_deref() {
                Some(SPOTIFY_QUEUE) => self.mgr.spotify_load_queue(true),
                Some(sel) => self.mgr.spotify_load_tracks(sel, true),
                None => {}
            }
        }

        // ── colonne de gauche : playlists ───────────────────────────────────────────────────────────────────────────────
        let lx = 12.0;
        g.rrect(lx, list_top, LEFT_W, list_h, 6.0, panel);
        let rows = (list_h / ROW_PL).floor().max(1.0) as usize;
        match &lists {
            None => draw_loading(g, ui, lx, list_top, LEFT_W, list_top, list_bot, None, pal.accent),
            Some(Err(e)) => draw_loading(g, ui, lx, list_top, LEFT_W, list_top, list_bot, Some(&crate::i18n::tr(e)), pal.accent),
            Some(Ok(list)) => {
                // la file d'attente en tête, puis les playlists
                let total = list.len() + 1;
                if wheel != 0.0 && pointer.is_some_and(|p| g.r(lx, list_top, LEFT_W, list_h).contains(p)) {
                    st.pl_scroll -= wheel / (ROW_PL * k);
                }
                st.pl_scroll = st.pl_scroll.clamp(0.0, total.saturating_sub(rows) as f32);
                if st.show_list && let Some(sel) = st.spotify_sel.as_deref() {
                    st.pl_scroll = list.iter().position(|p| p.id == sel).map_or(0.0, |at| scroll_to(at + 1, total, rows));
                    st.show_list = false;
                }
                let first = st.pl_scroll.floor() as usize;
                for i in 0..rows {
                    let ry = list_top + 2.0 + i as f32 * ROW_PL;
                    if first + i == 0 {
                        let r = hit(ui, "queue", lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0);
                        queue_row(g, lx, ry, st.spotify_sel.as_deref() == Some(SPOTIFY_QUEUE), r.hovered());
                        if r.clicked() {
                            st.spotify_sel = Some(SPOTIFY_QUEUE.to_string());
                            st.tr_scroll = 0.0;
                            self.mgr.spotify_load_queue(true);
                        }
                        continue;
                    }
                    let Some(p) = list.get(first + i - 1) else { break };
                    let r = hit(ui, &format!("pl{i}"), lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0);
                    if st.spotify_sel.as_deref() == Some(p.id.as_str()) {
                        g.rrect(lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0, 4.0, a(accent, 0.35));
                    } else if r.hovered() {
                        g.rrect(lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0, 4.0, Color32::from_white_alpha(0x30));
                    }
                    g.rrect(lx + 5.0, ry + 1.0, 22.0, 22.0, 3.0, a(pal.panel_hi, 1.0));
                    draw_cover(g, &ctx, &self.covers, p.image.as_deref(), lx + 5.0, ry + 1.0, 22.0);
                    g.text(lx + 32.0, ry + 3.0, &g.fit(&p.name, LEFT_W - 40.0), a(TEXT, 1.0));
                    g.text(lx + 32.0, ry + 13.0, &crate::i18n::tr(&format!("{} titres", p.tracks)), a(MUTED, 1.0));
                    if r.clicked() {
                        st.spotify_sel = Some(p.id.clone());
                        st.tr_scroll = 0.0; st.show_track = true;
                        st.show_list = false;
                    }
                }
                scrollbar(g, ui, "left", lx + LEFT_W - 3.0, list_top + 2.0, list_h - 4.0, &mut st.pl_scroll, total, rows);
            }
        }

        // ── colonne de droite : titres ──────────────────────────────────────────────────────────────────────────────────
        let rx = 12.0 + LEFT_W + 10.0;
        let rw = PW - 12.0 - LEFT_W - 10.0 - 12.0;
        g.rrect(rx, list_top, rw, list_h, 6.0, panel);
        match st.spotify_sel.clone() {
            None => g.text_c(rx + rw / 2.0, (list_top + list_bot) / 2.0 - 4.0, crate::i18n::ts("Choisis une playlist"), a(MUTED, 1.0)),
            Some(sel) => {
                let queue = sel == SPOTIFY_QUEUE;
                let content = if queue {
                    self.mgr.spotify_load_queue(false);
                    // la file avance toute seule : on revient la demander tant qu'elle est affichée
                    ctx.request_repaint_after(std::time::Duration::from_secs(2));
                    link.queue()
                } else {
                    self.mgr.spotify_load_tracks(&sel, false);
                    link.tracks(&sel)
                };
                match content {
                    None | Some(crate::spotify_api::TrackList::Loading) => draw_loading(g, ui, rx, list_top, rw, list_top, list_bot, None, pal.accent),
                    Some(crate::spotify_api::TrackList::Failed(e)) => draw_loading(g, ui, rx, list_top, rw, list_top, list_bot, Some(&crate::i18n::tr(&e)), pal.accent),
                    Some(crate::spotify_api::TrackList::Ready(items)) if items.is_empty() => g.text_c(rx + rw / 2.0, (list_top + list_bot) / 2.0 - 4.0, if queue { crate::i18n::ts("La file d'attente est vide") } else { crate::i18n::ts("Cette playlist est vide") }, a(MUTED, 1.0)),
                    Some(crate::spotify_api::TrackList::Ready(items)) => {
                        let now = self.mgr.hub.view().state.clone();
                        let rows = (list_h / ROW_TR).floor().max(1.0) as usize;
                        if wheel != 0.0 && pointer.is_some_and(|p| g.r(rx, list_top, rw, list_h).contains(p)) {
                            st.tr_scroll -= wheel / (ROW_TR * k);
                        }
                        if st.show_track {
                            // la file d'attente commence déjà au titre suivant
                            if !queue && let Some(at) = items.iter().position(|t| is_current(now.as_ref(), &json!({"title": t.title, "artist": t.artist}))) {
                                st.tr_scroll = scroll_to(at, items.len(), rows);
                            }
                            st.show_track = false;
                        }
                        st.tr_scroll = st.tr_scroll.clamp(0.0, items.len().saturating_sub(rows) as f32);
                        let first = st.tr_scroll.floor() as usize;
                        let mut play: Option<String> = None;
                        for i in 0..rows {
                            let Some(t) = items.get(first + i) else { break };
                            let ry = list_top + 2.0 + i as f32 * ROW_TR;
                            let r = hit(ui, &format!("tr{i}"), rx + 2.0, ry, rw - 10.0, ROW_TR - 2.0);
                            let playing = !queue && is_current(now.as_ref(), &json!({"title": t.title, "artist": t.artist}));
                            if playing {
                                g.rrect(rx + 2.0, ry, rw - 8.0, ROW_TR - 2.0, 4.0, a(accent, 0.30));
                            } else if r.hovered() {
                                g.rrect(rx + 2.0, ry, rw - 8.0, ROW_TR - 2.0, 4.0, Color32::from_white_alpha(0x30));
                            }
                            draw_cover(g, &ctx, &self.covers, t.image.as_deref(), rx + 5.0, ry + 1.0, 20.0);
                            let dur = if t.duration > 0.0 { fmt_dur(t.duration) } else { String::new() };
                            let text_w = rw - 8.0 - 30.0 - g.width(&dur) - 12.0;
                            g.text(rx + 30.0, ry + 2.0, &g.fit(&t.title, text_w), if playing { a(pal.accent_hi, 1.0) } else { a(TEXT, 1.0) });
                            g.text(rx + 30.0, ry + 12.0, &g.fit(&t.artist, text_w), a(MUTED, 1.0));
                            g.text(rx + rw - 14.0 - g.width(&dur), ry + 7.0, &dur, a(MUTED, 1.0));
                            // file d'attente : affichage seul (Spotify ne permet pas d'y sauter)
                            if r.clicked() && !queue {
                                play = Some(t.id.clone());
                            }
                        }
                        scrollbar(g, ui, "right", rx + rw - 5.0, list_top + 2.0, list_h - 4.0, &mut st.tr_scroll, items.len(), rows);
                        if let Some(track) = play {
                            self.mgr.spotify_play_playlist(&sel, Some(&track), false);
                        }
                    }
                }
            }
        }
        if shuffle && let Some(sel) = st.spotify_sel.clone().filter(|s| s != SPOTIFY_QUEUE) {
            self.mgr.spotify_play_playlist(&sel, None, true);
        }
        // erreur de lancement (aucun appareil actif, Premium requis…) : en bas de la colonne des titres
        if let Some(e) = link.play_error() {
            g.rrect(rx + 4.0, list_bot - 18.0, rw - 8.0, 14.0, 4.0, a(pal.bg, 0.9));
            g.text(rx + 8.0, list_bot - 16.0, &g.fit(&crate::i18n::tr(&e), rw - 16.0), ERROR);
        }
        false
    }

    /// Playlists locales : mêmes colonnes que Deezer (dossiers à gauche, titres à droite). Un clic sur un titre lance le lecteur intégré.
    fn ui_local(&self, ui: &mut egui::Ui, g: &G, st: &mut St, local_on: bool, bot: bool) -> bool {
        let pal = theme::get();
        let k = g.k;
        #[allow(deprecated)]
        let hit = |ui: &mut egui::Ui, id: &str, x: f32, y: f32, w: f32, h: f32| ui.interact(g.r(x, y, w, h), egui::Id::new(("pl-local", id)), Sense::click());
        let lists = self.mgr.library.playlists();
        let lv = self.mgr.local.view();
        let (list_top, list_bot) = (36.0, PH - 10.0);
        let list_h = list_bot - list_top;
        let ctx = ui.ctx().clone();
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let wheel = ctx.input(|i| i.smooth_scroll_delta.y);
        let panel = a(pal.panel, 1.0);
        let accent = pal.accent;
        let mut shuffle = false;

        // aléatoire : lance la playlist choisie en ordre mélangé
        let can_shuffle = st.local_sel.is_some_and(|i| lists.get(i).is_some_and(|p| p.tracks > 0 && !p.missing) || (i == self.mgr.library.files_index() && self.mgr.library.single_files() > 0));
        let r = hit(ui, "shuffle", PW - 186.0, 8.0, 80.0, 18.0);
        g.rrect(PW - 186.0, 8.0, 80.0, 18.0, 9.0, if can_shuffle { if r.hovered() { a(pal.accent_hi, 1.0) } else { a(pal.accent, 1.0) } } else { a(pal.panel_hi, 0.5) });
        let ink = if can_shuffle { a(pal.on_accent, 1.0) } else { a(MUTED, 0.5) };
        g.icon(&ctx, super::icons::Icon::Shuffle, PW - 180.0, 10.0, 14.0, ink);
        g.text_c(PW - 133.0, 13.0, crate::i18n::ts("Aléatoire"), ink);
        shuffle |= can_shuffle && r.clicked();
        // dossiers déposés sur la fenêtre
        let dropped: Vec<String> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_string_lossy().into_owned()).collect());
        self.adder.add_paths(&self.mgr.library, &ctx, dropped);

        // ── colonne de gauche : dossiers (et, en bas, les boutons d'ajout) ──────────────────────────────────────────────
        let lx = 12.0;
        let left_h = list_h - 28.0;
        g.rrect(lx, list_top, LEFT_W, left_h, 6.0, panel);
        let rows = (left_h / ROW_PL).floor().max(1.0) as usize;
        let mut entries: Vec<(usize, String, usize, bool)> = lists.iter().enumerate().map(|(i, p)| (i, p.name.clone(), p.tracks, p.missing)).collect();
        let files = self.mgr.library.single_files();
        if files > 0 {
            entries.push((self.mgr.library.files_index(), crate::i18n::ts("Fichiers isolés").to_string(), files, false));
        }
        // la file d'attente en tête : celle du lecteur, ou celle du salon vocal quand la fenêtre vient du bot
        if !entries.is_empty() {
            entries.insert(0, (LOCAL_QUEUE, String::new(), 0, false));
        }
        if entries.is_empty() {
            g.text_c(lx + LEFT_W / 2.0, list_top + 30.0, crate::i18n::ts("Aucun dossier"), a(MUTED, 1.0));
            g.text_c(lx + LEFT_W / 2.0, list_top + 44.0, crate::i18n::ts("Clique sur « + Dossier » ou glisses-en un ici"), a(MUTED, 1.0));
        } else {
            if wheel != 0.0 && pointer.is_some_and(|p| g.r(lx, list_top, LEFT_W, left_h).contains(p)) {
                st.pl_scroll -= wheel / (ROW_PL * k);
            }
            st.pl_scroll = st.pl_scroll.clamp(0.0, entries.len().saturating_sub(rows) as f32);
            if st.show_list && let Some(sel) = st.local_sel {
                if let Some(at) = entries.iter().position(|e| e.0 == sel) {
                    st.pl_scroll = scroll_to(at, entries.len(), rows);
                }
                st.show_list = false;
            }
            let first = st.pl_scroll.floor() as usize;
            for i in 0..rows {
                let Some((idx, name, count, missing)) = entries.get(first + i) else { break };
                let ry = list_top + 2.0 + i as f32 * ROW_PL;
                let r = hit(ui, &format!("pl{i}"), lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0);
                if *idx == LOCAL_QUEUE {
                    queue_row(g, lx, ry, st.local_sel == Some(LOCAL_QUEUE), r.hovered());
                    if r.clicked() {
                        st.local_sel = Some(LOCAL_QUEUE);
                        st.tr_scroll = 0.0;
                    }
                    continue;
                }
                if st.local_sel == Some(*idx) {
                    g.rrect(lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0, 4.0, a(accent, 0.35));
                } else if r.hovered() {
                    g.rrect(lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0, 4.0, Color32::from_white_alpha(0x30));
                }
                g.rrect(lx + 5.0, ry + 1.0, 22.0, 22.0, 3.0, a(pal.panel_hi, 1.0));
                g.note(lx + 16.0, ry + 12.0, 9.0, a(MUTED, 1.0));
                g.text(lx + 32.0, ry + 3.0, &g.fit(name, LEFT_W - 56.0), if *missing { ERROR } else { a(TEXT, 1.0) });
                let sub = if *missing { crate::i18n::ts("Dossier introuvable").to_string() } else { crate::i18n::tr(&format!("{count} titres")).to_string() };
                g.text(lx + 32.0, ry + 13.0, &sub, if *missing { ERROR } else { a(MUTED, 1.0) });
                if r.clicked() {
                    st.local_sel = Some(*idx);
                    st.tr_scroll = 0.0; st.show_track = true;
                        st.show_list = false;
                }
                // retirer ce dossier de la bibliothèque (les fichiers ne sont pas touchés)
                let rm = hit(ui, &format!("rm{i}"), lx + LEFT_W - 22.0, ry + 4.0, 16.0, 16.0);
                if r.hovered() || rm.hovered() {
                    g.close(lx + LEFT_W - 14.0, ry + 12.0, 7.0, if rm.hovered() { ERROR } else { a(MUTED, 1.0) });
                }
                if rm.clicked() {
                    let lib = self.mgr.library.clone();
                    let idx = *idx;
                    if idx == lib.files_index() {
                        std::thread::spawn(move || lib.clear_files());
                    } else {
                        std::thread::spawn(move || lib.remove_folder(idx));
                    }
                    if st.local_sel == Some(idx) {
                        st.local_sel = None;
                    }
                }
            }
            scrollbar(g, ui, "left", lx + LEFT_W - 3.0, list_top + 2.0, left_h - 4.0, &mut st.pl_scroll, entries.len(), rows);
        }

        // boutons : choisir des dossiers (sélecteur Windows ; glisser-déposer aussi) et actualiser
        let busy = self.adder.busy();
        let by = list_bot - 22.0;
        let r = hit(ui, "add-folder", lx, by, 90.0, 20.0);
        let can_pick = cfg!(windows) && !busy;
        g.rrect(lx, by, 90.0, 20.0, 10.0, if !can_pick { a(pal.panel_hi, 0.5) } else if r.hovered() { a(pal.accent_hi, 1.0) } else { a(pal.accent, 1.0) });
        g.text_c(lx + 45.0, by + 5.0, if busy { crate::i18n::ts("Ajout…") } else { crate::i18n::ts("+ Dossier") }, if can_pick { a(pal.on_accent, 1.0) } else { a(MUTED, 0.6) });
        #[cfg(windows)]
        if r.clicked() && can_pick {
            self.adder.pick_folders(&self.mgr.library, &ctx);
        }
        let r = hit(ui, "rescan", lx + 94.0, by, 64.0, 20.0);
        g.rrect(lx + 94.0, by, 64.0, 20.0, 10.0, if r.hovered() { a(pal.border, 1.0) } else { a(pal.panel_hi, 1.0) });
        g.text_c(lx + 126.0, by + 5.0, crate::i18n::ts("Actualiser"), a(MUTED, 1.0));
        if r.clicked() && !busy {
            let lib = self.mgr.library.clone();
            std::thread::spawn(move || lib.rescan());
        }

        // ── colonne de droite : titres ──────────────────────────────────────────────────────────────────────────────────
        let rx = 12.0 + LEFT_W + 10.0;
        let rw = PW - 12.0 - LEFT_W - 10.0 - 12.0;
        g.rrect(rx, list_top, rw, list_h, 6.0, panel);
        match st.local_sel {
            None => g.text_c(rx + rw / 2.0, (list_top + list_bot) / 2.0 - 4.0, crate::i18n::ts("Choisis une playlist"), a(MUTED, 1.0)),
            Some(LOCAL_QUEUE) => {
                // le titre en cours, puis les suivants ; un clic sur un titre à venir y saute
                let mut items: Vec<(String, String, Option<std::path::PathBuf>)> = Vec::new();
                let head;
                if bot {
                    items = self.mgr.global.queue().into_iter().map(|(t, a, p)| (t, a, Some(p))).collect();
                    head = items.len().min(1);
                } else {
                    if !lv.title.is_empty() {
                        items.push((lv.title.clone(), lv.artist.clone(), lv.path.clone()));
                    }
                    head = items.len();
                    items.extend(lv.upcoming.iter().enumerate().map(|(n, (t, a))| (t.clone(), a.clone(), lv.upcoming_paths.get(n).cloned())));
                }
                if items.is_empty() {
                    g.text_c(rx + rw / 2.0, (list_top + list_bot) / 2.0 - 4.0, crate::i18n::ts("La file d'attente est vide"), a(MUTED, 1.0));
                } else {
                    let rows = (list_h / ROW_TR).floor().max(1.0) as usize;
                    if wheel != 0.0 && pointer.is_some_and(|p| g.r(rx, list_top, rw, list_h).contains(p)) {
                        st.tr_scroll -= wheel / (ROW_TR * k);
                    }
                    st.tr_scroll = st.tr_scroll.clamp(0.0, items.len().saturating_sub(rows) as f32);
                    let first = st.tr_scroll.floor() as usize;
                    for i in 0..rows {
                        let Some((title, artist, path)) = items.get(first + i) else { break };
                        let ry = list_top + 2.0 + i as f32 * ROW_TR;
                        let r = hit(ui, &format!("tr{i}"), rx + 2.0, ry, rw - 10.0, ROW_TR - 2.0);
                        let current = first + i < head;
                        if current {
                            g.rrect(rx + 2.0, ry, rw - 8.0, ROW_TR - 2.0, 4.0, a(accent, 0.30));
                        } else if r.hovered() {
                            g.rrect(rx + 2.0, ry, rw - 8.0, ROW_TR - 2.0, 4.0, Color32::from_white_alpha(0x30));
                        }
                        g.rrect(rx + 5.0, ry + 1.0, 20.0, 20.0, 3.0, a(pal.panel_hi, 1.0));
                        match path.as_ref().and_then(|p| self.mgr.covers.url(p)) {
                            Some(url) => draw_cover(g, &ctx, &self.covers, Some(&url), rx + 5.0, ry + 1.0, 20.0),
                            None => g.note(rx + 15.0, ry + 11.0, 8.0, a(if current { pal.accent_hi } else { MUTED }, 1.0)),
                        }
                        g.text(rx + 30.0, ry + 2.0, &g.fit(title, rw - 44.0), if current { a(pal.accent_hi, 1.0) } else { a(TEXT, 1.0) });
                        g.text(rx + 30.0, ry + 12.0, &g.fit(artist, rw - 44.0), a(MUTED, 1.0));
                        if r.clicked() && !current {
                            if bot { self.mgr.global.jump(first + i + 1 - head) } else { self.mgr.local.jump(first + i + 1 - head) }
                        }
                    }
                    scrollbar(g, ui, "right", rx + rw - 5.0, list_top + 2.0, list_h - 4.0, &mut st.tr_scroll, items.len(), rows);
                }
            }
            Some(sel) => {
                let tracks = self.mgr.library.tracks(sel);
                if tracks.is_empty() {
                    g.text_c(rx + rw / 2.0, (list_top + list_bot) / 2.0 - 4.0, crate::i18n::ts("Cette playlist est vide"), a(MUTED, 1.0));
                } else {
                    let rows = (list_h / ROW_TR).floor().max(1.0) as usize;
                    if wheel != 0.0 && pointer.is_some_and(|p| g.r(rx, list_top, rw, list_h).contains(p)) {
                        st.tr_scroll -= wheel / (ROW_TR * k);
                    }
                    let playing_path = if bot { self.mgr.global.current_path() } else { lv.path.clone().filter(|_| lv.active) };
                    if st.show_track {
                        if let Some(at) = tracks.iter().position(|p| Some(p) == playing_path.as_ref()) {
                            st.tr_scroll = scroll_to(at, tracks.len(), rows);
                        }
                        st.show_track = false;
                    }
                    st.tr_scroll = st.tr_scroll.clamp(0.0, tracks.len().saturating_sub(rows) as f32);
                    let first = st.tr_scroll.floor() as usize;
                    let mut play: Option<usize> = None;
                    for i in 0..rows {
                        let Some(path) = tracks.get(first + i) else { break };
                        let ry = list_top + 2.0 + i as f32 * ROW_TR;
                        let r = hit(ui, &format!("tr{i}"), rx + 2.0, ry, rw - 10.0, ROW_TR - 2.0);
                        let name = crate::audiolib::entry_from_path(path).title;
                        let current = playing_path.as_ref() == Some(path);
                        if current {
                            g.rrect(rx + 2.0, ry, rw - 8.0, ROW_TR - 2.0, 4.0, a(accent, 0.30));
                        } else if r.hovered() {
                            g.rrect(rx + 2.0, ry, rw - 8.0, ROW_TR - 2.0, 4.0, Color32::from_white_alpha(0x30));
                        }
                        g.rrect(rx + 5.0, ry + 1.0, 20.0, 20.0, 3.0, a(pal.panel_hi, 1.0));
                        match self.mgr.covers.url(path) {
                            Some(url) => draw_cover(g, &ctx, &self.covers, Some(&url), rx + 5.0, ry + 1.0, 20.0),
                            None => g.note(rx + 15.0, ry + 11.0, 8.0, a(if current { pal.accent_hi } else { MUTED }, 1.0)),
                        }
                        let ext = path.extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
                        g.text(rx + 30.0, ry + 2.0, &g.fit(&name, rw - 70.0), if current { a(pal.accent_hi, 1.0) } else { a(TEXT, 1.0) });
                        g.text(rx + 30.0, ry + 12.0, &ext, a(MUTED, 1.0));
                        if r.clicked() {
                            play = Some(first + i);
                        }
                    }
                    scrollbar(g, ui, "right", rx + rw - 5.0, list_top + 2.0, list_h - 4.0, &mut st.tr_scroll, tracks.len(), rows);
                    if let Some(t) = play {
                        self.start_local(sel, t, false, local_on, bot);
                    }
                }
            }
        }
        if let Some((done, total)) = self.mgr.covers.progress() {
            g.rrect(rx + 4.0, list_bot - 18.0, rw - 8.0, 14.0, 4.0, a(pal.bg, 0.9));
            let t = ui.input(|i| i.time) as f32;
            let centre = g.o + Vec2::new(rx + 13.0, list_bot - 11.0) * g.k;
            for n in 0..8 {
                let angle = t * 6.0 + n as f32 * std::f32::consts::TAU / 8.0;
                g.p.circle_filled(centre + Vec2::new(angle.cos(), angle.sin()) * 3.5 * g.k, g.k, Color32::from_white_alpha(30 + n * 28));
            }
            g.text(rx + 22.0, list_bot - 16.0, &g.fit(&crate::i18n::tr(&format!("Chargement des pochettes : {done} / {total}")), rw - 30.0), a(TEXT, 1.0));
            ui.ctx().request_repaint();
        }

        // erreur de lecture ou d'ajout : en bas de la colonne des titres (l'en-tête est occupé par les onglets)
        if let Some(e) = lv.error.clone().or_else(|| self.adder.error()) {
            g.rrect(rx + 4.0, list_bot - 18.0, rw - 8.0, 14.0, 4.0, a(pal.bg, 0.9));
            g.text(rx + 8.0, list_bot - 16.0, &g.fit(&crate::i18n::tr(&e), rw - 16.0), ERROR);
        }
        if shuffle && let Some(sel) = st.local_sel.filter(|s| *s != LOCAL_QUEUE) {
            self.start_local(sel, 0, true, local_on, bot);
        }
        false
    }

    /// Playlists et file d'attente de l'hôte, pour un ami autorisé : reçues page par page à la demande.
    fn ui_remote(&self, ui: &mut egui::Ui, g: &G, st: &mut St) -> bool {
        use crate::globalbot::Browse;
        const PAGE: usize = mc_bot::proto::BROWSE_PAGE;
        let pal = theme::get();
        let k = g.k;
        #[allow(deprecated)]
        let hit = |ui: &mut egui::Ui, id: &str, x: f32, y: f32, w: f32, h: f32| ui.interact(g.r(x, y, w, h), egui::Id::new(("pl-remote", id)), Sense::click());
        let bot = &self.mgr.global;
        let (list_top, list_bot) = (36.0, PH - 10.0);
        let list_h = list_bot - list_top;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let wheel = ui.input(|i| i.smooth_scroll_delta.y);
        let panel = a(pal.panel, 1.0);
        let accent = pal.accent;
        // la page qui contient la ligne demandée (`None` : pas encore arrivée)
        let row = |what: Browse, n: usize| bot.browse(what, n / PAGE * PAGE).and_then(|p| p.items.get(n % PAGE).cloned());

        let can_shuffle = st.remote_sel.is_some_and(|s| s != LOCAL_QUEUE);
        let r = hit(ui, "shuffle", PW - 186.0, 8.0, 80.0, 18.0);
        g.rrect(PW - 186.0, 8.0, 80.0, 18.0, 9.0, if can_shuffle { if r.hovered() { a(pal.accent_hi, 1.0) } else { a(pal.accent, 1.0) } } else { a(pal.panel_hi, 0.5) });
        let ink = if can_shuffle { a(pal.on_accent, 1.0) } else { a(MUTED, 0.5) };
        g.icon(ui.ctx(), super::icons::Icon::Shuffle, PW - 180.0, 10.0, 14.0, ink);
        g.text_c(PW - 133.0, 13.0, crate::i18n::ts("Aléatoire"), ink);
        if can_shuffle && r.clicked() && let Some(s) = st.remote_sel {
            bot.remote_play(s, 0, true);
        }

        // ── colonne de gauche : la file, puis les playlists de l'hôte ─────────────────────────────────────────────────
        let lx = 12.0;
        g.rrect(lx, list_top, LEFT_W, list_h, 6.0, panel);
        let rows = (list_h / ROW_PL).floor().max(1.0) as usize;
        let lists = bot.browse(Browse::Lists, 0);
        let total = lists.as_ref().map_or(0, |p| p.total) + 1;
        if wheel != 0.0 && pointer.is_some_and(|p| g.r(lx, list_top, LEFT_W, list_h).contains(p)) {
            st.pl_scroll -= wheel / (ROW_PL * k);
        }
        st.pl_scroll = st.pl_scroll.clamp(0.0, total.saturating_sub(rows) as f32);
        let first = st.pl_scroll.floor() as usize;
        for i in 0..rows.min(total - first) {
            let ry = list_top + 2.0 + i as f32 * ROW_PL;
            let r = hit(ui, &format!("pl{i}"), lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0);
            if first + i == 0 {
                queue_row(g, lx, ry, st.remote_sel == Some(LOCAL_QUEUE), r.hovered());
                if r.clicked() {
                    (st.remote_sel, st.tr_scroll) = (Some(LOCAL_QUEUE), 0.0);
                }
                continue;
            }
            let Some(p) = row(Browse::Lists, first + i - 1) else { continue };
            if st.remote_sel == Some(p.index) {
                g.rrect(lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0, 4.0, a(accent, 0.35));
            } else if r.hovered() {
                g.rrect(lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0, 4.0, Color32::from_white_alpha(0x30));
            }
            g.rrect(lx + 5.0, ry + 1.0, 22.0, 22.0, 3.0, a(pal.panel_hi, 1.0));
            g.note(lx + 16.0, ry + 12.0, 9.0, a(MUTED, 1.0));
            g.text(lx + 32.0, ry + 3.0, &g.fit(&p.name, LEFT_W - 40.0), a(TEXT, 1.0));
            g.text(lx + 32.0, ry + 13.0, &crate::i18n::tr(&format!("{} titres", p.sub)), a(MUTED, 1.0));
            if r.clicked() {
                (st.remote_sel, st.tr_scroll) = (Some(p.index), 0.0);
            }
        }
        scrollbar(g, ui, "left", lx + LEFT_W - 3.0, list_top + 2.0, list_h - 4.0, &mut st.pl_scroll, total, rows);

        // ── colonne de droite : titres ──────────────────────────────────────────────────────────────────────────────────
        let rx = 12.0 + LEFT_W + 10.0;
        let rw = PW - 12.0 - LEFT_W - 10.0 - 12.0;
        g.rrect(rx, list_top, rw, list_h, 6.0, panel);
        let middle = (list_top + list_bot) / 2.0 - 4.0;
        let Some(sel) = st.remote_sel else {
            g.text_c(rx + rw / 2.0, middle, crate::i18n::ts("Choisis une playlist"), a(MUTED, 1.0));
            return false;
        };
        let queue = sel == LOCAL_QUEUE;
        let what = if queue { Browse::Queue } else { Browse::Tracks(sel) };
        let Some(page) = bot.browse(what, 0) else {
            draw_loading(g, ui, rx, list_top, rw, list_top, list_bot, None, pal.accent);
            return false;
        };
        if page.total == 0 {
            g.text_c(rx + rw / 2.0, middle, if queue { crate::i18n::ts("La file d'attente est vide") } else { crate::i18n::ts("Cette playlist est vide") }, a(MUTED, 1.0));
            return false;
        }
        let rows = (list_h / ROW_TR).floor().max(1.0) as usize;
        if wheel != 0.0 && pointer.is_some_and(|p| g.r(rx, list_top, rw, list_h).contains(p)) {
            st.tr_scroll -= wheel / (ROW_TR * k);
        }
        st.tr_scroll = st.tr_scroll.clamp(0.0, page.total.saturating_sub(rows) as f32);
        let first = st.tr_scroll.floor() as usize;
        for i in 0..rows.min(page.total - first) {
            let ry = list_top + 2.0 + i as f32 * ROW_TR;
            let r = hit(ui, &format!("tr{i}"), rx + 2.0, ry, rw - 10.0, ROW_TR - 2.0);
            let n = first + i;
            let item = row(what, n);
            let current = queue && n == 0;
            if current {
                g.rrect(rx + 2.0, ry, rw - 8.0, ROW_TR - 2.0, 4.0, a(accent, 0.30));
            } else if r.hovered() {
                g.rrect(rx + 2.0, ry, rw - 8.0, ROW_TR - 2.0, 4.0, Color32::from_white_alpha(0x30));
            }
            g.rrect(rx + 5.0, ry + 1.0, 20.0, 20.0, 3.0, a(pal.panel_hi, 1.0));
            match item.as_ref().and_then(|t| bot.friend_cover(&t.cover)) {
                Some(url) => draw_cover(g, ui.ctx(), &self.covers, Some(&url), rx + 5.0, ry + 1.0, 20.0),
                None => g.note(rx + 15.0, ry + 11.0, 8.0, a(if current { pal.accent_hi } else { MUTED }, 1.0)),
            }
            let name = item.as_ref().map_or("…", |t| t.name.as_str());
            g.text(rx + 30.0, ry + if queue { 2.0 } else { 7.0 }, &g.fit(name, rw - 44.0), if current { a(pal.accent_hi, 1.0) } else { a(TEXT, 1.0) });
            if queue && let Some(t) = &item {
                g.text(rx + 30.0, ry + 12.0, &g.fit(&t.sub, rw - 44.0), a(MUTED, 1.0));
            }
            if r.clicked() && item.is_some() {
                if !queue {
                    bot.remote_play(sel, n, false);
                } else if n > 0 {
                    bot.remote_jump(n);
                }
            }
        }
        scrollbar(g, ui, "right", rx + rw - 5.0, list_top + 2.0, list_h - 4.0, &mut st.tr_scroll, page.total, rows);
        false
    }

    /// Lance une playlist locale : dans le lecteur intégré (la plateforme « Fichier local » est activée au passage si besoin) ou, quand la
    /// fenêtre vient du bot Discord, dans le salon vocal. `shuffle` : aléatoire, en démarrant sur un titre au hasard.
    fn start_local(&self, index: usize, track: usize, shuffle: bool, local_on: bool, bot: bool) {
        let files = index == self.mgr.library.files_index();
        if bot {
            let n = self.mgr.library.tracks(index).len();
            if shuffle && !self.mgr.global.view().settings.shuffle {
                self.mgr.global.toggle_shuffle();
            }
            let start = if shuffle { crate::local::random_start(n) } else { track };
            if files { self.mgr.global.play_files(start) } else { self.mgr.global.play_playlist(index, start) }
            return;
        }
        if !local_on {
            self.mgr.set_platform_enabled(Platform::Local, true);
        }
        let mode = shuffle.then_some(true);
        if files { self.mgr.local.play_files_with(track, mode) } else { self.mgr.local.play_playlist_with(index, track, mode) }
    }
}

/// Même règle que le mod (`isCurrent`) : titre identique et artiste contenant le premier artiste de la ligne.
fn is_current(now: Option<&Value>, t: &Value) -> bool {
    let Some(n) = now else { return false };
    let title = n.get("title").and_then(Value::as_str).unwrap_or("");
    if title.is_empty() || !title.eq_ignore_ascii_case(&s(t, "title")) && title.to_lowercase() != s(t, "title").to_lowercase() {
        return false;
    }
    let artist = n.get("artist").and_then(Value::as_str).unwrap_or("").to_lowercase();
    let ta = s(t, "artist").to_lowercase();
    artist.is_empty() || ta.is_empty() || artist.contains(ta.split(',').next().unwrap_or("").trim())
}

/// Ligne « File d'attente » en tête d'une liste de playlists.
fn queue_row(g: &G, lx: f32, ry: f32, selected: bool, hovered: bool) {
    let pal = theme::get();
    if selected {
        g.rrect(lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0, 4.0, a(pal.accent, 0.35));
    } else if hovered {
        g.rrect(lx + 2.0, ry, LEFT_W - 4.0, ROW_PL - 2.0, 4.0, Color32::from_white_alpha(0x30));
    }
    g.rrect(lx + 5.0, ry + 1.0, 22.0, 22.0, 3.0, a(pal.panel_hi, 1.0));
    g.note(lx + 16.0, ry + 12.0, 9.0, a(pal.accent, 1.0));
    g.text(lx + 32.0, ry + 8.0, crate::i18n::ts("File d'attente"), a(TEXT, 1.0));
}

fn draw_cover(g: &G, ctx: &egui::Context, covers: &CoverSet, url: Option<&str>, x: f32, y: f32, size: f32) {
    let Some(url) = url else { return };
    let r = g.r(x, y, size, size);
    match covers.texture(ctx, url) {
        Some(tex) => {
            g.p.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        None => g.rrect(x, y, size, size, 3.0, Color32::from_white_alpha(0x18)),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_loading(g: &G, ui: &egui::Ui, x: f32, _y: f32, w: f32, top: f32, bot: f32, err: Option<&str>, accent: [u8; 3]) {
    let cy = (top + bot) / 2.0;
    match err {
        Some(e) => {
            let t = g.fit(e, w - 16.0);
            g.text_c(x + w / 2.0, cy - 4.0, &t, ERROR);
        }
        None => {
            // pastille tournante + « Chargement… »
            let t = ui.input(|i| i.time) as f32;
            let c = g.o + Vec2::new(x + w / 2.0, cy - 2.0) * g.k;
            for n in 0..8 {
                let ang = t * 6.0 + n as f32 * std::f32::consts::TAU / 8.0;
                let p = c + Vec2::new(ang.cos(), ang.sin()) * 6.0 * g.k;
                g.p.circle_filled(p, 1.3 * g.k, a(accent, 0.15 + 0.85 * (n as f32 / 8.0)));
            }
            g.text_c(x + w / 2.0, cy + 6.0 + 8.0, crate::i18n::ts("Chargement…"), a(MUTED, 1.0));
        }
    }
}

/// Barre de défilement : on peut la faire glisser, ou cliquer à l'endroit voulu. `scroll` est en lignes.
#[allow(clippy::too_many_arguments)]
fn scrollbar(g: &G, ui: &mut egui::Ui, id: &str, x: f32, y: f32, h: f32, scroll: &mut f32, total: usize, rows: usize) {
    if total <= rows {
        return;
    }
    let thumb = (h * rows as f32 / total as f32).max(12.0);
    let max = (total - rows) as f32;
    // zone saisissable plus large que le trait
    let r = ui.interact(g.r(x - 4.0, y, 9.0, h), egui::Id::unique(("pl-scroll", id)), Sense::click_and_drag());
    let held = r.is_pointer_button_down_on() || r.dragged();
    if held && let Some(p) = r.interact_pointer_pos() {
        let at = (p.y - g.r(x, y, 1.0, 1.0).top()) / g.k;
        *scroll = scroll_at(at, h, thumb, max);
    }
    let ty = y + (h - thumb) * scroll.floor().clamp(0.0, max) / max;
    let on = held || r.hovered();
    g.rrect(x - if on { 1.0 } else { 0.0 }, ty, if on { 4.0 } else { 2.0 }, thumb, 2.0, a(MUTED, if on { 1.0 } else { 0.6 }));
}

/// Position de défilement quand le pointeur est à `at` sous le haut de la barre (le curseur se centre sous le pointeur).
fn scroll_at(at: f32, h: f32, thumb: f32, max: f32) -> f32 {
    ((at - thumb / 2.0) / (h - thumb).max(1.0)).clamp(0.0, 1.0) * max
}

/// Défilement qui met la ligne `index` bien en vue (un tiers sous le haut de la liste).
fn scroll_to(index: usize, total: usize, rows: usize) -> f32 {
    index.saturating_sub(rows / 3).min(total.saturating_sub(rows)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{BridgeConfig, Settings};
    use crate::state::Role;
    use tokio::sync::mpsc;

    fn frame(pl: &Arc<Playlists>, ctx: &egui::Context, size: Vec2) -> bool {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut closed = false;
        let mut out = ctx.run_ui(input, |ui| closed = pl.ui(ui));
        out.textures_delta.clear();
        closed
    }

    #[tokio::test]
    async fn window_renders_every_state_without_panicking_and_requests_the_data() {
        let dir = std::env::temp_dir().join(format!("pl-ui-{}", crate::config::random_token(6)));
        let mgr = Manager::new(tokio::runtime::Handle::current(), dir.clone(), BridgeConfig { port: 0, token: "t".into() }, Settings::default());
        let pl = Playlists::new(mgr.clone(), CoverSet::new(tokio::runtime::Handle::current()));
        let ctx = egui::Context::default();
        let size = Vec2::new(645.0, 375.0);

        // Brave pas connecté : message clair, aucune requête
        assert!(!frame(&pl, &ctx, size));
        // extension connectée : les playlists sont demandées
        let (tx, mut rx) = mpsc::unbounded_channel();
        mgr.hub.register(Role::Extension, tx).unwrap();
        while rx.try_recv().is_ok() {}
        frame(&pl, &ctx, size);
        let mut asked = Vec::new();
        while let Ok(crate::state::Out::Text(t)) = rx.try_recv() {
            asked.push(serde_json::from_str::<Value>(&t).unwrap());
        }
        assert!(asked.iter().any(|m| m["action"] == "getPlaylists" && m["provider"] == "deezer"), "{asked:?}");
        // réception des playlists, sélection implicite impossible : « Choisis une playlist »
        let items: Vec<Value> = (0..30).map(|i| json!({"id": format!("{}", 100 + i), "title": format!("Playlist {i}"), "cover": "https://cdn-images.dzcdn.net/images/playlist/x/250x250-000000-80-0-0.jpg", "count": i})).collect();
        mgr.hub.from_extension(json!({"type": "playlists", "items": items}));
        frame(&pl, &ctx, size);
        pl.st.relock().selected = Some("100".into());
        frame(&pl, &ctx, size);
        let tracks: Vec<Value> = (0..40).map(|i| json!({"id": format!("{i}"), "title": format!("Titre très long numéro {i} pour tester la troncature"), "artist": "Artiste, Autre", "duration": 200 + i, "cover": "https://cdn-images.dzcdn.net/images/cover/y/120x120-000000-80-0-0.jpg"})).collect();
        mgr.hub.from_extension(json!({"type": "tracks", "playlistId": "100", "items": tracks}));
        for size in [size, Vec2::new(430.0, 250.0), Vec2::new(1200.0, 500.0)] {
            frame(&pl, &ctx, size);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn spotify_tab_is_offered_only_with_a_linked_account_and_renders() {
        let dir = std::env::temp_dir().join(format!("pl-sp-{}", crate::config::random_token(6)));
        let settings = Settings { spotify_official: true, spotify_client_id: "0123456789abcdef0123456789abcdef".into(), ..Settings::default() };
        let mgr = Manager::new(tokio::runtime::Handle::current(), dir.clone(), BridgeConfig { port: 0, token: "t".into() }, settings);
        let pl = Playlists::new(mgr.clone(), CoverSet::new(tokio::runtime::Handle::current()));
        let ctx = egui::Context::default();
        let size = Vec2::new(645.0, 375.0);
        // pas de compte relié : pas d'onglet, même si l'utilisateur l'avait choisi avant
        pl.st.relock().spotify_source = true;
        assert!(!mgr.spotify_playlists_available());
        frame(&pl, &ctx, size);
        // compte relié : l'onglet s'affiche (état d'attente, puis erreur de chargement sans réseau) sans plantage
        crate::spotify_api::save_tokens(&dir, &crate::spotify_api::Tokens { access: "A".into(), refresh: "R".into(), expires_at: u64::MAX / 2 }).unwrap();
        assert!(mgr.spotify_playlists_available());
        pl.st.relock().spotify_sel = Some("PL1".into());
        for size in [size, Vec2::new(430.0, 250.0)] {
            frame(&pl, &ctx, size);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn current_track_rule_matches_the_mod() {
        let t = json!({"title": "Hello", "artist": "Adele, Someone"});
        assert!(is_current(Some(&json!({"title": "hello", "artist": "Adele"})), &t));
        assert!(!is_current(Some(&json!({"title": "Other", "artist": "Adele"})), &t));
        assert!(!is_current(None, &t));
        assert_eq!(fmt_dur(125.0), "2:05");
    }

    #[test]
    fn the_scrollbar_maps_the_pointer_to_a_line_and_lists_open_on_the_current_title() {
        // barre de 200, curseur de 40, 90 lignes hors écran
        assert_eq!(scroll_at(0.0, 200.0, 40.0, 90.0), 0.0);
        assert_eq!(scroll_at(100.0, 200.0, 40.0, 90.0), 45.0);
        assert_eq!(scroll_at(500.0, 200.0, 40.0, 90.0), 90.0);
        assert_eq!(scroll_to(0, 100, 10), 0.0);
        assert_eq!(scroll_to(50, 100, 10), 47.0);
        assert_eq!(scroll_to(99, 100, 10), 90.0);
        assert_eq!(scroll_to(2, 4, 10), 0.0);
    }

    #[tokio::test]
    async fn a_started_playlist_makes_the_play_queue_be_read_again() {
        let dir = std::env::temp_dir().join(format!("pl-q-{}", crate::config::random_token(6)));
        let mgr = Manager::new(tokio::runtime::Handle::current(), dir, BridgeConfig { port: 0, token: "t".into() }, Settings::default());
        mgr.hub.set_flags(crate::state::Flags::ALL_ON);
        let (tx, _rx) = mpsc::unbounded_channel();
        mgr.hub.register(Role::Extension, tx).unwrap();
        mgr.hub.from_extension(json!({"type": "playlists", "items": []}));
        mgr.hub.from_extension(json!({"type": "tracks", "playlistId": QUEUE_ID, "items": [{"id": "1", "title": "avant"}]}));
        let pl = Playlists::new(mgr.clone(), CoverSet::new(tokio::runtime::Handle::current()));
        let ctx = egui::Context::default();
        let size = Vec2::new(PW, PH);
        let id = pl.request(json!({"action": "playPlaylist", "playlistId": "55", "shuffle": true})).unwrap();
        pl.st.relock().play_req = Some(id.clone());
        frame(&pl, &ctx, size);
        assert!(mgr.hub.gui_tracks(QUEUE_ID).is_some(), "pas encore de réponse : on garde la liste");
        mgr.hub.from_extension(json!({"type": "result", "id": id, "ok": true}));
        frame(&pl, &ctx, size);
        assert!(mgr.hub.gui_tracks(QUEUE_ID).is_none() && pl.st.relock().play_req.is_none());
    }

    /// Ouvrir la fenêtre pendant qu'un titre joue : la liste de lecture est choisie et placée sur ce titre ; faire glisser la
    /// barre de droite fait défiler.
    #[tokio::test]
    async fn opening_shows_the_current_title_and_the_scrollbar_can_be_dragged() {
        let dir = std::env::temp_dir().join(format!("pl-at-{}", crate::config::random_token(6)));
        let mgr = Manager::new(tokio::runtime::Handle::current(), dir.clone(), BridgeConfig { port: 0, token: "t".into() }, Settings::default());
        mgr.hub.set_flags(crate::state::Flags::ALL_ON);
        let (tx, _rx) = mpsc::unbounded_channel();
        mgr.hub.register(Role::Extension, tx).unwrap();
        mgr.hub.from_extension(json!({"type": "state", "state": {"title": "Titre 60", "artist": "Artiste", "duration": 200, "position": 1, "playing": true}}));
        mgr.hub.from_extension(json!({"type": "playlists", "items": []}));
        let pl = Playlists::new(mgr.clone(), CoverSet::new(tokio::runtime::Handle::current()));
        let ctx = egui::Context::default();
        let size = Vec2::new(PW * 1.5, PH * 1.5);
        pl.open(&ctx);
        frame(&pl, &ctx, size);
        assert_eq!(pl.st.relock().selected.as_deref(), Some(QUEUE_ID));
        let items: Vec<Value> = (0..100).map(|i| json!({"id": format!("{i}"), "title": format!("Titre {i}"), "artist": "Artiste", "duration": 200})).collect();
        mgr.hub.from_extension(json!({"type": "tracks", "playlistId": QUEUE_ID, "items": items}));
        frame(&pl, &ctx, size);
        frame(&pl, &ctx, size);
        let at = pl.st.relock().tr_scroll;
        assert!(at > 50.0 && at <= 60.0, "le titre 60 est à l'écran : {at}");

        // glisser la barre tout en bas
        let k = 1.5;
        let x = (PW - 12.0 - 5.0 + 1.0) * k;
        let press = |ctx: &egui::Context, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                pl.ui(ui);
            });
            out.textures_delta.clear();
        };
        let start = Pos2::new(x, 60.0 * k);
        let end = Pos2::new(x, (PH - 12.0) * k);
        press(&ctx, vec![egui::Event::PointerMoved(start)]);
        press(&ctx, vec![egui::Event::PointerButton { pos: start, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
        press(&ctx, vec![egui::Event::PointerMoved(end)]);
        press(&ctx, vec![egui::Event::PointerButton { pos: end, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
        let after = pl.st.relock().tr_scroll;
        assert!(after > 85.0, "tout en bas : {after}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
