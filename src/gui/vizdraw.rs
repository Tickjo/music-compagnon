//! Dessin du visualiseur audio, commun à l'overlay et au panneau de la barre des tâches : cinq styles qui partagent les mêmes niveaux
//! (`visualizer::levels`, 0 à 1 par bande).

use crate::config::VizStyle;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};

/// Dessine `lv` dans `r` avec la couleur `col` (son alpha est conservé).
pub fn paint(p: &Painter, style: VizStyle, lv: &[f32], r: Rect, col: Color32) {
    if lv.is_empty() || r.width() < 2.0 || r.height() < 2.0 {
        return;
    }
    let n = lv.len() as f32;
    let bw = r.width() / n;
    let level = |i: usize| lv[i].clamp(0.0, 1.0);
    match style {
        VizStyle::Bars => {
            for i in 0..lv.len() {
                let bh = (r.height() * level(i)).max(1.0);
                let x = r.left() + i as f32 * bw;
                p.rect_filled(Rect::from_min_size(Pos2::new(x + 0.5, r.bottom() - bh), Vec2::new((bw - 1.0).max(1.0), bh)), 1.0, col);
            }
        }
        VizStyle::Mirror => {
            let mid = r.center().y;
            for i in 0..lv.len() {
                let half = (r.height() * 0.5 * level(i)).max(0.75);
                let x = r.left() + i as f32 * bw;
                p.rect_filled(Rect::from_min_max(Pos2::new(x + 0.5, mid - half), Pos2::new(x + (bw - 0.5).max(1.0), mid + half)), 1.0, col);
            }
        }
        VizStyle::Wave => {
            let pts: Vec<Pos2> = (0..lv.len()).map(|i| Pos2::new(r.left() + (i as f32 + 0.5) * bw, r.bottom() - (r.height() * level(i)).max(1.0))).collect();
            // aire sous la courbe (translucide) puis la courbe
            let mut mesh = egui::Mesh::default();
            let fill = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), col.a() / 3);
            for (i, q) in pts.iter().enumerate() {
                mesh.colored_vertex(*q, fill);
                mesh.colored_vertex(Pos2::new(q.x, r.bottom()), fill);
                if i > 0 {
                    let k = (i * 2) as u32;
                    mesh.add_triangle(k - 2, k - 1, k);
                    mesh.add_triangle(k - 1, k + 1, k);
                }
            }
            p.add(Shape::mesh(mesh));
            p.add(Shape::line(pts, Stroke::new((r.height() * 0.06).clamp(1.0, 2.5), col)));
        }
        VizStyle::Dots => {
            let rows = 6usize;
            let step = r.height() / rows as f32;
            let rad = (bw * 0.32).min(step * 0.34).max(0.8);
            for i in 0..lv.len() {
                let lit = (level(i) * rows as f32).ceil() as usize;
                for j in 0..lit.min(rows) {
                    p.circle_filled(Pos2::new(r.left() + (i as f32 + 0.5) * bw, r.bottom() - (j as f32 + 0.5) * step), rad, col);
                }
            }
        }
        VizStyle::Blocks => {
            let rows = 8usize;
            let step = r.height() / rows as f32;
            for i in 0..lv.len() {
                let lit = (level(i) * rows as f32).ceil() as usize;
                let x = r.left() + i as f32 * bw;
                for j in 0..lit.min(rows) {
                    let y1 = r.bottom() - j as f32 * step;
                    p.rect_filled(Rect::from_min_max(Pos2::new(x + 0.5, y1 - step + 1.0), Pos2::new(x + (bw - 0.5).max(1.0), y1)), 0.5, col);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_paints_something_for_a_loud_signal_and_nothing_for_bad_input() {
        let lv = vec![0.9f32; 24];
        let r = Rect::from_min_size(Pos2::ZERO, Vec2::new(120.0, 30.0));
        for style in VizStyle::ALL {
            let count = |lv: &[f32], r: Rect| {
                let ctx = egui::Context::default();
                let mut out = ctx.run_ui(Default::default(), |ui| paint(ui.painter(), style, lv, r, Color32::WHITE));
                out.textures_delta.clear();
                out.shapes.len()
            };
            let base = count(&[], r);
            assert!(count(&lv, r) > base, "{style:?} ne dessine rien");
            assert_eq!(count(&lv, Rect::from_min_size(Pos2::ZERO, Vec2::new(1.0, 1.0))), base, "{style:?} dessine dans une zone minuscule");
        }
    }
}
