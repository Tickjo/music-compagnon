package com.musicoverlay.ui;

import net.minecraft.client.gui.GuiGraphics;

/** Icônes vectorielles simples dessinées avec des rectangles : aucune texture à charger ni à fournir. */
public enum Icon {
    PLAY, PAUSE, NEXT, PREV, VOLUME, MUTE, LIST, PLAYLIST, GEAR, CLOSE, BACK, NOTE;

    /** Dessine l'icône centrée en (cx, cy), dans un carré de côté {@code s}. */
    public void draw(GuiGraphics g, int cx, int cy, int s, int c) {
        int h = s / 2;
        switch (this) {
            case PLAY -> tri(g, cx - s / 3, cy, s * 2 / 3, s, c, true);
            case PAUSE -> {
                int bw = Math.max(2, s / 4);
                g.fill(cx - bw - 1, cy - h, cx - 1, cy + h, c);
                g.fill(cx + 1, cy - h, cx + bw + 1, cy + h, c);
            }
            case NEXT -> {
                tri(g, cx - s / 2, cy, s / 2 + 1, s, c, true);
                g.fill(cx + s / 4, cy - h, cx + s / 4 + Math.max(2, s / 6), cy + h, c);
            }
            case PREV -> {
                tri(g, cx - 1, cy, s / 2 + 1, s, c, false);
                g.fill(cx - s / 4 - Math.max(2, s / 6), cy - h, cx - s / 4, cy + h, c);
            }
            case VOLUME, MUTE -> {
                g.fill(cx - h, cy - s / 6, cx - h + s / 4, cy + s / 6 + 1, c);
                tri(g, cx - h + s / 4, cy, s / 3, s * 2 / 3, c, false);
                if (this == VOLUME) {
                    g.fill(cx + s / 8 + 1, cy - s / 5, cx + s / 8 + 2, cy + s / 5 + 1, c);
                    g.fill(cx + s / 4 + 2, cy - s / 3, cx + s / 4 + 3, cy + s / 3 + 1, c);
                } else {
                    for (int i = -s / 5; i <= s / 5; i++) {
                        g.fill(cx + s / 8 + 3 + i, cy + i, cx + s / 8 + 4 + i, cy + i + 1, c);
                        g.fill(cx + s / 8 + 3 + i, cy - i, cx + s / 8 + 4 + i, cy - i + 1, c);
                    }
                }
            }
            case LIST -> {
                for (int i = -1; i <= 1; i++) {
                    g.fill(cx - h, cy + i * (s / 3) - 1, cx - h + 2, cy + i * (s / 3) + 1, c);
                    g.fill(cx - h + 4, cy + i * (s / 3) - 1, cx + h, cy + i * (s / 3) + 1, c);
                }
            }
            case PLAYLIST -> { // trois lignes + triangle « lecture » (même dessin que l'overlay Windows)
                for (int i = -1; i <= 1; i++) {
                    g.fill(cx - h, cy + i * (s / 3) - 1, cx + h / 2 + 1, cy + i * (s / 3) + 1, c);
                }
                int t = Math.max(2, s / 3);
                for (int i = 0; i < t; i++) {
                    g.fill(cx + h / 2 + 2 + i, cy - (t - i) / 2, cx + h / 2 + 3 + i, cy + (t - i) / 2 + 1, c);
                }
            }
            case GEAR -> {
                int r = Math.max(2, s / 4);
                g.fill(cx - r, cy - r, cx + r + 1, cy + r + 1, c);                 // corps
                g.fill(cx - h, cy - 1, cx + h + 1, cy + 2, c);                      // dents horizontales
                g.fill(cx - 1, cy - h, cx + 2, cy + h + 1, c);                      // dents verticales
                int d = Math.max(1, s / 3);
                g.fill(cx - d - 1, cy - d - 1, cx - d + 1, cy - d + 1, c);          // dents diagonales
                g.fill(cx + d, cy - d - 1, cx + d + 2, cy - d + 1, c);
                g.fill(cx - d - 1, cy + d, cx - d + 1, cy + d + 2, c);
                g.fill(cx + d, cy + d, cx + d + 2, cy + d + 2, c);
                g.fill(cx - 1, cy - 1, cx + 2, cy + 2, 0xFF16161E);                 // trou central
            }
            case CLOSE -> {
                for (int i = -h + 1; i <= h - 1; i++) {
                    g.fill(cx + i, cy + i, cx + i + 2, cy + i + 1, c);
                    g.fill(cx + i, cy - i, cx + i + 2, cy - i + 1, c);
                }
            }
            case BACK -> {
                tri(g, cx - h, cy, s / 2, s * 2 / 3, c, false);
                g.fill(cx - h / 2, cy - 1, cx + h, cy + 1, c);
            }
            case NOTE -> {
                g.fill(cx - h, cy + h / 2, cx - h + s / 3 + 1, cy + h / 2 + s / 4, c);   // tête
                g.fill(cx - h + s / 3, cy - h, cx - h + s / 3 + 1, cy + h / 2 + 1, c);   // hampe
                g.fill(cx - h + s / 3, cy - h, cx + h, cy - h + 2, c);                   // drapeau
                g.fill(cx + h - 1, cy - h, cx + h, cy - h + s / 3, c);
            }
        }
    }

    /** Triangle plein ; pointe à droite si {@code right}, sinon à gauche. x0 = bord gauche. */
    private static void tri(GuiGraphics g, int x0, int cy, int w, int h, int c, boolean right) {
        for (int i = 0; i < w; i++) {
            float k = right ? 1f - (float) i / w : (float) i / w;
            int half = Math.max(0, Math.round(h / 2f * k));
            if (half == 0 && k > 0.05f) half = 1;
            if (half > 0) g.fill(x0 + i, cy - half, x0 + i + 1, cy + half, c);
        }
    }
}
