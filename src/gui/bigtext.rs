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
}

/// Lignes à afficher autour de la ligne en cours : (texte, écart avec la ligne en cours). Les lignes vides (instrumental) sont gardées
/// mais représentées par « ♪ » pour la ligne en cours.
pub fn window(lines: &[(f64, String)], pos: f64, before: usize, after: usize) -> Vec<(String, i32)> {
    let cur = crate::lyrics::current(lines, pos).map_or(-1, |i| i as i32);
    ((cur - before as i32)..=(cur + after as i32))
        .filter(|i| *i >= 0 && (*i as usize) < lines.len())
        .map(|i| (lines[i as usize].1.clone(), i - cur))
        .collect()
}

impl BigLyrics {
    pub fn new(mgr: Arc<Manager>) -> Arc<Self> {
        Arc::new(Self { mgr, open: AtomicBool::new(false), raise: AtomicBool::new(false) })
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
            ui.ctx().request_repaint_after(Duration::from_millis(60));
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
        let big = (h * 0.085).clamp(20.0, 80.0);
        let small = big * 0.58;
        let width = rect.width() * 0.86;
        // lignes déjà passées au-dessus (de bas en haut), puis la ligne en cours, puis les suivantes
        let win = window(&lines, pos, 3, 4);
        let layout = |text: &str, size: f32, col: Color32| painter.layout(text.to_string(), FontId::proportional(size), col, width);
        let mut galleys = Vec::new();
        for (text, d) in &win {
            let text = if text.trim().is_empty() { "♪" } else { text.as_str() };
            let (size, col) = match d {
                0 => (big, accent),
                1 => (small * 1.1, Color32::from_white_alpha(190)),
                -1 => (small * 1.1, Color32::from_white_alpha(120)),
                d => (small, Color32::from_white_alpha((120 - d.unsigned_abs() as i32 * 22).clamp(25, 120) as u8)),
            };
            galleys.push((*d, layout(text, size, col)));
        }
        // ligne en cours centrée verticalement, les autres s'empilent autour
        let cur_h = galleys.iter().find(|(d, _)| *d == 0).map_or(big, |(_, g)| g.size().y);
        let y = rect.center().y - cur_h / 2.0;
        let gap = h * 0.025;
        let mut above = y;
        for (d, g) in galleys.iter().rev().filter(|(d, _)| *d < 0) {
            let _ = d;
            above -= g.size().y + gap;
            painter.galley(Pos2::new(rect.center().x - g.size().x / 2.0, above), g.clone(), Color32::WHITE);
        }
        let mut below = y;
        for (d, g) in galleys.iter() {
            if *d < 0 {
                continue;
            }
            painter.galley(Pos2::new(rect.center().x - g.size().x / 2.0, below), g.clone(), Color32::WHITE);
            below += g.size().y + gap;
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

    #[test]
    fn window_surrounds_the_current_line() {
        let l = crate::lyrics::parse_lrc("[00:01.00]a\n[00:02.00]b\n[00:03.00]c\n[00:04.00]d\n[00:05.00]e");
        let w = window(&l, 3.2, 1, 1);
        assert_eq!(w, vec![("b".into(), -1), ("c".into(), 0), ("d".into(), 1)]);
        let start = window(&l, 0.0, 2, 2);
        assert_eq!(start, vec![("a".into(), 1), ("b".into(), 2)], "avant la première ligne : seulement les suivantes");
        assert_eq!(window(&l, 99.0, 1, 3).last().unwrap().1, 0, "dernière ligne en cours : rien après");
    }
}
