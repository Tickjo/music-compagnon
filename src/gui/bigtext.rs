//! « Paroles en grand » : fenêtre à part (redimensionnable, plein écran avec F11 ou double-clic) qui affiche les paroles
//! synchronisées en gros, la ligne en cours mise en valeur au centre.

use super::theme;
use crate::manager::Manager;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Vec2, ViewportBuilder, ViewportCommand, ViewportId};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub struct BigLyrics {
    mgr: Arc<Manager>,
    open: AtomicBool,
    raise: AtomicBool,
    anim: std::sync::Mutex<Anim>,
    /// Vrai quand la dernière image montrait une animation en cours.
    animating: AtomicBool,
}

/// Une ligne affichée : une ligne de paroles, ou une note ♫ (introduction, passage instrumental, trou entre deux lignes).
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub time: f64,
    pub text: String,
    pub note: bool,
}

/// Trou minimal (en secondes) entre la fin estimée d'une ligne et la suivante pour afficher une note.
const GAP_NOTE: f64 = 4.5;
/// Les paroles qui commencent après ce délai sont précédées d'une note.
const INTRO_NOTE: f64 = 3.0;

/// Durée estimée pendant laquelle une ligne est chantée : le format LRC ne donne que les débuts.
fn sung_for(text: &str) -> f64 {
    (text.chars().count() as f64 * 0.07 + 1.5).clamp(2.5, 7.0)
}

/// Paroles + notes : une note avant la première ligne si elle arrive tard, à la place des lignes vides (instrumental)
/// et dans les trous entre deux lignes éloignées.
pub fn with_notes(lines: &[(f64, String)]) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    let push_note = |out: &mut Vec<Item>, time: f64| {
        if !out.last().is_some_and(|l| l.note) {
            out.push(Item { time, text: String::new(), note: true });
        }
    };
    let Some(first) = lines.first() else { return out };
    if first.0 >= INTRO_NOTE {
        push_note(&mut out, 0.0);
    }
    for (i, (t, text)) in lines.iter().enumerate() {
        if text.trim().is_empty() {
            push_note(&mut out, *t);
            continue;
        }
        out.push(Item { time: *t, text: text.trim().to_string(), note: false });
        if let Some((next, next_text)) = lines.get(i + 1) {
            let end = t + sung_for(text);
            if !next_text.trim().is_empty() && next - end >= GAP_NOTE {
                push_note(&mut out, end);
            }
        }
    }
    out
}

/// Indice de l'élément en cours à `pos` ; avant le premier, on regarde déjà vers lui (indice 0).
pub fn current_item(items: &[Item], pos: f64) -> usize {
    items.partition_point(|i| i.time <= pos).saturating_sub(1)
}

/// Rapproche `f` de `target` en douceur (lissage exponentiel indépendant du rythme d'affichage). Un grand saut (déplacement dans
/// le morceau) ne fait pas défiler des centaines de lignes : on démarre à quelques lignes de la cible.
pub fn ease(f: f32, target: f32, dt: f32) -> f32 {
    const RATE: f32 = 7.5;
    const MAX_TRAVEL: f32 = 5.0;
    let f = f.clamp(target - MAX_TRAVEL, target + MAX_TRAVEL);
    let next = f + (target - f) * (1.0 - (-RATE * dt.clamp(0.0, 0.1)).exp());
    if (target - next).abs() < 0.002 { target } else { next }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Taille et opacité d'une ligne selon sa distance `d` (signée, en lignes) au point de focus : tout varie de façon continue.
pub fn style_at(d: f32, big: f32, small: f32) -> (f32, f32, f32) {
    let a = d.abs();
    let near = small * 1.1;
    let size = if a < 1.0 { near + (big - near) * smooth(1.0 - a) } else { near + (small - near) * smooth(a - 1.0) };
    let side = if d > 0.0 { 190.0 } else { 120.0 };
    let alpha = if a < 1.0 { 255.0 + (side - 255.0) * smooth(a) } else { (side - 38.0 * (a - 1.0)).max(0.0) };
    (size, alpha.clamp(0.0, 255.0), smooth(1.0 - a))
}

/// Dessine une croche double ♫ centrée en `c`, de hauteur d'environ `s`.
fn draw_note(painter: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    let r = s * 0.2;
    let heads = [Pos2::new(c.x - s * 0.32, c.y + s * 0.3), Pos2::new(c.x + s * 0.3, c.y + s * 0.15)];
    let stems_top = [c.y - s * 0.42, c.y - s * 0.57];
    let stroke = egui::Stroke::new((s * 0.075).max(1.2), color);
    for (h, top) in heads.iter().zip(stems_top) {
        painter.circle_filled(*h, r, color);
        painter.line_segment([Pos2::new(h.x + r * 0.9, h.y), Pos2::new(h.x + r * 0.9, top)], stroke);
    }
    painter.line_segment([Pos2::new(heads[0].x + r * 0.9, stems_top[0]), Pos2::new(heads[1].x + r * 0.9, stems_top[1])], egui::Stroke::new((s * 0.17).max(2.0), color));
}

/// État de l'animation (point de focus fractionnaire parmi les lignes) d'une fenêtre de paroles.
#[derive(Default)]
struct Anim {
    key: String,
    focus: f32,
    last: Option<std::time::Instant>,
}

impl BigLyrics {
    pub fn new(mgr: Arc<Manager>) -> Arc<Self> {
        Arc::new(Self { mgr, open: AtomicBool::new(false), raise: AtomicBool::new(false), anim: Default::default(), animating: AtomicBool::new(false) })
    }

    pub fn open(&self, ctx: &egui::Context) {
        self.open.store(true, Ordering::SeqCst);
        self.raise.store(true, Ordering::SeqCst);
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    /// Appelé à chaque image de la fenêtre principale.
    pub fn update(self: &Arc<Self>, ctx: &egui::Context) {
        if !self.open.load(Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        let builder = ViewportBuilder::default().with_title("Paroles — Music Compagnon").with_inner_size([960.0, 600.0]).with_min_inner_size([420.0, 300.0]);
        ctx.show_viewport_deferred(ViewportId::from_hash_of("music-compagnon-big-lyrics"), builder, move |ui, _class| {
            if me.raise.swap(false, Ordering::SeqCst) {
                ui.ctx().send_viewport_cmd(ViewportCommand::Visible(true));
                ui.ctx().send_viewport_cmd(ViewportCommand::Focus);
            }
            if !me.open.load(Ordering::SeqCst) || ui.ctx().input(|i| i.viewport().close_requested()) {
                me.open.store(false, Ordering::SeqCst);
                ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
                ui.ctx().request_repaint_of(ViewportId::ROOT);
                return;
            }
            me.paint(ui);
            // 60 images par seconde tant que quelque chose bouge (défilement, note qui pulse), plus calme sinon
            ui.ctx().request_repaint_after(Duration::from_millis(if me.animating.load(Ordering::Relaxed) { 16 } else { 100 }));
        });
    }

    fn paint(&self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let (esc, f11) = ctx.input(|i| (i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::F11)));
        if f11 {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        }
        if esc {
            if full {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            } else {
                self.open.store(false, Ordering::SeqCst);
            }
        }
        let pal = theme::get();
        let rect = ui.max_rect();
        let painter = ui.painter();
        // fond : dégradé de l'application s'il y en a un, sinon la couleur de fond du thème
        if let Some(g) = theme::gradient() {
            let (a, b) = (theme::c32(g.a), theme::c32(g.b));
            let (tl, tr, bl, br) = if g.vertical { (a, a, b, b) } else { (a, b, a, b) };
            let mut m = egui::Mesh::default();
            let v = |pos: Pos2, color: Color32| egui::epaint::Vertex { pos, uv: egui::epaint::WHITE_UV, color };
            m.vertices.extend([v(rect.left_top(), tl), v(rect.right_top(), tr), v(rect.right_bottom(), br), v(rect.left_bottom(), bl)]);
            m.indices.extend([0, 1, 2, 0, 2, 3]);
            painter.add(egui::Shape::mesh(m));
        } else {
            painter.rect_filled(rect, 0.0, theme::c32(pal.bg));
        }
        let accent = theme::c32(pal.accent_hi);
        let view = self.mgr.hub.view();
        let st = view.state.as_ref();
        let title = st.and_then(|s| s.get("title")).and_then(|v| v.as_str()).unwrap_or("");
        let artist = st.and_then(|s| s.get("artist")).and_then(|v| v.as_str()).unwrap_or("");
        let h = rect.height();
        painter.text(Pos2::new(rect.center().x, rect.top() + h * 0.07), Align2::CENTER_CENTER, if artist.is_empty() { title.to_string() } else { format!("{title} — {artist}") }, FontId::proportional((h * 0.045).clamp(14.0, 34.0)), Color32::from_white_alpha(170));

        let lines = st.and_then(|s| {
            let (k, _) = crate::lyrics::track_key(s)?;
            view.lyrics.as_ref().filter(|(lk, _)| *lk == k).map(|(_, l)| l.clone())
        });
        let pos = st
            .map(|s| {
                let p = s.get("position").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let playing = s.get("playing").and_then(|v| v.as_bool()).unwrap_or(false);
                p + if playing { view.state_age_ms as f64 / 1000.0 } else { 0.0 } + 0.15
            })
            .unwrap_or(0.0);
        let Some(lines) = lines else {
            painter.text(rect.center(), Align2::CENTER_CENTER, crate::i18n::ts("Pas de paroles synchronisées pour ce morceau."), FontId::proportional((h * 0.05).clamp(14.0, 36.0)), Color32::from_white_alpha(130));
            self.controls(ui, rect, full);
            return;
        };
        let items = with_notes(&lines);
        if items.is_empty() {
            painter.text(rect.center(), Align2::CENTER_CENTER, crate::i18n::ts("Pas de paroles synchronisées pour ce morceau."), FontId::proportional((h * 0.05).clamp(14.0, 36.0)), Color32::from_white_alpha(130));
            self.controls(ui, rect, full);
            return;
        }
        let big = (h * 0.085).clamp(20.0, 80.0);
        let small = big * 0.58;
        let width = rect.width() * 0.86;
        let target = current_item(&items, pos) as f32;
        // point de focus : suit la ligne en cours en douceur ; il saute directement à la cible quand le morceau change
        let focus = {
            let mut a = self.anim.lock().unwrap_or_else(|e| e.into_inner());
            let now = std::time::Instant::now();
            let dt = a.last.map_or(0.0, |t| now.duration_since(t).as_secs_f32());
            let key = crate::lyrics::track_key(st.unwrap_or(&serde_json::Value::Null)).map(|(k, _)| k).unwrap_or_default();
            if a.key != key || dt > 1.0 {
                a.key = key;
                a.focus = target;
            } else {
                a.focus = ease(a.focus, target, dt);
            }
            a.last = Some(now);
            a.focus
        };
        let note_now = items.get(target as usize).is_some_and(|i| i.note);
        self.animating.store(note_now || (focus - target).abs() > 0.0, Ordering::Relaxed);

        // chaque ligne : taille, opacité et couleur calculées à partir de sa distance (continue) au focus
        let (lo, hi) = ((focus.floor() as i32 - 5).max(0) as usize, ((focus.ceil() as i32 + 6).max(0) as usize).min(items.len() - 1));
        let gap = h * 0.025;
        struct Row {
            idx: usize,
            h: f32,
            galley: Option<std::sync::Arc<egui::Galley>>,
            size: f32,
            alpha: u8,
            w: f32,
        }
        let mut rows: Vec<Row> = Vec::new();
        for (idx, it) in items.iter().enumerate().take(hi + 1).skip(lo) {
            let d = idx as f32 - focus;
            let (size, alpha, w) = style_at(d, big, small);
            let color = Color32::from_white_alpha(255).lerp_to_gamma(accent, w);
            let color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha as u8);
            if it.note {
                rows.push(Row { idx, h: size * 1.1, galley: None, size, alpha: alpha as u8, w });
            } else {
                let g = painter.layout(it.text.clone(), FontId::proportional(size), color, width);
                rows.push(Row { idx, h: g.size().y, galley: Some(g), size, alpha: alpha as u8, w });
            }
        }
        // empilement ; le centre de l'écran correspond au point situé entre les lignes `floor` et `ceil` du focus
        let mut tops = Vec::with_capacity(rows.len());
        let mut y = 0.0f32;
        for r in &rows {
            tops.push(y);
            y += r.h + gap;
        }
        let center_of = |i: usize| tops[i] + rows[i].h / 2.0;
        let i0 = (focus.floor() as usize).clamp(lo, hi) - lo;
        let t = (focus - focus.floor()).clamp(0.0, 1.0);
        let anchor = if i0 + 1 < rows.len() { center_of(i0) + (center_of(i0 + 1) - center_of(i0)) * t } else { center_of(i0) };
        let shift = rect.center().y - anchor;
        let pulse = 1.0 + 0.07 * (pos as f32 * 3.2).sin();
        for (r, top) in rows.iter().zip(&tops) {
            let top = top + shift;
            if top > rect.bottom() || top + r.h < rect.top() {
                continue;
            }
            match &r.galley {
                Some(g) => {
                    painter.galley(Pos2::new(rect.center().x - g.size().x / 2.0, top), g.clone(), Color32::WHITE);
                }
                None => {
                    let c = Color32::from_white_alpha(255).lerp_to_gamma(accent, r.w);
                    let c = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), r.alpha);
                    // la note de la position en cours pulse doucement
                    let k = if r.idx as f32 == target { 1.0 + (pulse - 1.0) * r.w } else { 1.0 };
                    draw_note(painter, Pos2::new(rect.center().x, top + r.h / 2.0), r.size * 0.95 * k, c);
                }
            }
        }
        self.controls(ui, rect, full);
    }

    /// Indication discrète en bas + double-clic pour le plein écran.
    fn controls(&self, ui: &mut egui::Ui, rect: Rect, full: bool) {
        let resp = ui.interact(rect, ui.make_persistent_id("big-lyrics-bg"), Sense::click());
        if resp.double_clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        }
        ui.painter().text(
            Pos2::new(rect.center().x, rect.bottom() - 14.0),
            Align2::CENTER_CENTER,
            if full { crate::i18n::ts("Échap : quitter le plein écran") } else { crate::i18n::ts("F11 ou double-clic : plein écran  ·  Échap : fermer") },
            FontId::proportional(12.0),
            Color32::from_white_alpha(70),
        );
        let _ = Vec2::ZERO;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lrc(s: &str) -> Vec<(f64, String)> {
        crate::lyrics::parse_lrc(s)
    }

    #[test]
    fn a_note_leads_late_lyrics_and_replaces_empty_lines() {
        let items = with_notes(&lrc("[00:12.00]a\n[00:15.00]b\n[00:20.00]\n[00:30.00]c"));
        let shape: Vec<(f64, bool)> = items.iter().map(|i| (i.time, i.note)).collect();
        assert_eq!(shape, vec![(0.0, true), (12.0, false), (15.0, false), (20.0, true), (30.0, false)], "{items:?}");
        // pas de note quand les paroles commencent tout de suite
        assert!(!with_notes(&lrc("[00:01.00]a\n[00:03.00]b"))[0].note);
    }

    #[test]
    fn a_note_fills_a_long_gap_between_two_lines_but_not_a_short_one() {
        // « Bonjour » est chantée environ 2,5 s : un trou de 12 s laisse de la place, un trou de 5 s non
        let items = with_notes(&lrc("[00:01.00]Bonjour\n[00:13.00]b\n[00:18.00]c"));
        let notes: Vec<f64> = items.iter().filter(|i| i.note).map(|i| i.time).collect();
        assert_eq!(notes.len(), 1, "{items:?}");
        assert!((3.4..=3.6).contains(&notes[0]), "la note commence quand la ligne est finie : {notes:?}");
        // deux lignes vides de suite ne font qu'une note ; liste vide : rien
        assert_eq!(with_notes(&lrc("[00:01.00]a\n[00:05.00]\n[00:06.00]\n[00:09.00]b")).iter().filter(|i| i.note).count(), 1);
        assert!(with_notes(&[]).is_empty());
    }

    #[test]
    fn the_current_item_follows_the_position() {
        let items = with_notes(&lrc("[00:12.00]a\n[00:20.00]b"));
        assert_eq!(current_item(&items, 0.0), 0, "l'introduction est une note");
        assert_eq!(current_item(&items, 12.5), 1);
        assert_eq!(current_item(&items, 99.0), items.len() - 1);
        let direct = with_notes(&lrc("[00:01.00]a\n[00:02.00]b"));
        assert_eq!(current_item(&direct, 0.2), 0, "avant la première ligne on regarde déjà vers elle");
    }

    #[test]
    fn the_focus_glides_smoothly_and_never_overshoots() {
        let (mut f, target) = (4.0f32, 5.0f32);
        let mut prev = f;
        for _ in 0..120 {
            f = ease(f, target, 1.0 / 60.0);
            assert!(f >= prev && f <= target, "monotone sans dépassement : {f}");
            prev = f;
        }
        assert_eq!(f, target, "elle finit par arriver exactement");
        // à 60 images/s, la moitié du chemin est faite en une dizaine d'images (environ 0,1 s) : pas de saut brutal ni de lenteur
        let mut g = 0.0f32;
        let mut frames = 0;
        while g < 0.5 {
            g = ease(g, 1.0, 1.0 / 60.0);
            frames += 1;
        }
        assert!((4..=14).contains(&frames), "{frames}");
        // un grand saut dans le morceau ne fait pas défiler plus de 5 lignes
        assert!(ease(0.0, 300.0, 1.0 / 60.0) >= 295.0);
        // l'écart d'image (fenêtre en veille) ne produit ni NaN ni retour en arrière
        assert!(ease(1.0, 2.0, 5.0) >= 1.0);
    }

    #[test]
    fn style_varies_continuously_and_highlights_the_focus() {
        let (big, small) = (60.0, 34.8);
        let at = |d: f32| style_at(d, big, small);
        assert_eq!(at(0.0), (big, 255.0, 1.0));
        let mut prev = at(-3.0);
        for k in -299..=300 {
            let cur = at(k as f32 / 100.0);
            assert!((cur.0 - prev.0).abs() < 2.0 && (cur.1 - prev.1).abs() < 12.0, "pas de saut brutal en {k} : {prev:?} → {cur:?}");
            prev = cur;
        }
        assert!(at(1.0).1 > at(-1.0).1, "la ligne qui vient est plus lisible que celle qui est passée");
        assert!(at(6.0).1 <= 1.0 && at(-6.0).1 <= 1.0, "les lignes lointaines disparaissent");
        assert!(at(0.5).0 < big && at(0.5).0 > at(1.0).0);
    }

    /// Dessine la fenêtre avec de vraies paroles (introduction, trou, ligne courante) sans paniquer, y compris quand le morceau change.
    #[tokio::test]
    async fn the_window_paints_lyrics_notes_and_changes_of_track() {
        use crate::config::{BridgeConfig, Settings};
        let dir = std::env::temp_dir().join(format!("bt-ui-{}", crate::config::random_token(6)));
        let mgr = Manager::new(tokio::runtime::Handle::current(), dir.clone(), BridgeConfig { port: 0, token: "t".into() }, Settings::default());
        let big = BigLyrics::new(mgr.clone());
        let ctx = egui::Context::default();
        let paint = |ctx: &egui::Context| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 560.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| big.paint(ui));
            out.textures_delta.clear();
        };
        // sans paroles
        paint(&ctx);
        // avec paroles : l'état fixe la position à 0 s (introduction → note)
        mgr.hub.set_flags(crate::state::Flags::ALL_ON);
        mgr.hub.set_active(&[crate::config::Platform::Spotify], crate::config::Platform::Spotify);
        mgr.hub.set_spotify_api(true, None);
        let state = serde_json::json!({ "title": "Titre", "artist": "Artiste", "album": "Album", "duration": 60, "position": 0.0, "playing": false });
        mgr.hub.from_spotify_api(Some(state.clone()));
        let key = crate::lyrics::track_key(&mgr.hub.view().state.expect("l'état est reçu")).expect("clé du morceau").0;
        let lines = std::sync::Arc::new(lrc("[00:10.00]Première ligne\n[00:14.00]Deuxième ligne\n[00:40.00]Troisième ligne"));
        mgr.hub.set_lyrics(Some((key, lines.clone())));
        for _ in 0..3 {
            paint(&ctx);
        }
        assert!(big.animating.load(Ordering::Relaxed), "une note en cours doit demander des images fluides");
        // changement de morceau : le focus saute à la cible, sans traverser toutes les lignes
        mgr.hub.set_lyrics(Some(("autre".into(), lines)));
        paint(&ctx);
        mgr.hub.set_lyrics(None);
        paint(&ctx);
        let _ = std::fs::remove_dir_all(dir);
    }
}
