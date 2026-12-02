package com.musicoverlay.ui;

import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;

/** Primitives de dessin et palette communes à l'overlay et aux écrans (cohérence visuelle). */
public final class Ui {
    // Palette : le fond et l'accent dépendent du preset de couleurs choisi (voir Theme.apply). Valeurs par défaut = violet.
    public static int BG = 0xFF14141B;
    public static int PANEL = 0xFF1B1B25;
    public static int PANEL_HI = 0xFF262634;
    public static int BORDER = 0xFF2E2E3E;
    public static final int TEXT = 0xFFF2F2F7;
    public static final int MUTED = 0xFF9A9AAE;
    public static int ACCENT = 0xFFA238FF;
    public static int ACCENT_HI = 0xFFB964FF;
    /** Couleur lisible posée sur l'accent (icônes des boutons principaux) : blanc, ou sombre si l'accent est clair. */
    public static int ON_ACCENT = 0xFFFFFFFF;
    public static int TRACK = 0xFF2C2C3B;
    public static final int ERROR = 0xFFFF7B7B;
    public static final int OK = 0xFF5BD68A;

    private Ui() {}

    /** Multiplie l'opacité d'une couleur ARGB. */
    public static int a(int argb, float mul) {
        int alpha = Math.round(((argb >>> 24) & 0xFF) * Math.max(0f, Math.min(1f, mul)));
        return (alpha << 24) | (argb & 0xFFFFFF);
    }

    public static int lerp(int c1, int c2, float t) {
        t = Math.max(0f, Math.min(1f, t));
        int out = 0;
        for (int shift = 24; shift >= 0; shift -= 8) {
            int a = (c1 >>> shift) & 0xFF, b = (c2 >>> shift) & 0xFF;
            out |= (Math.round(a + (b - a) * t) & 0xFF) << shift;
        }
        return out;
    }

    /** Rectangle à coins arrondis (rayon r, quelques pixels) dessiné ligne par ligne. */
    public static void rrect(GuiGraphics g, int x, int y, int w, int h, int r, int color) {
        if (w <= 0 || h <= 0) return;
        r = Math.max(0, Math.min(r, Math.min(w, h) / 2));
        if (r == 0) { g.fill(x, y, x + w, y + h, color); return; }
        for (int i = 0; i < r; i++) {
            double dy = r - i - 0.5;
            int inset = r - (int) Math.floor(Math.sqrt(Math.max(0, (double) r * r - dy * dy)));
            g.fill(x + inset, y + i, x + w - inset, y + i + 1, color);
            g.fill(x + inset, y + h - i - 1, x + w - inset, y + h - i, color);
        }
        g.fill(x, y + r, x + w, y + h - r, color);
    }

    /** Rectangle arrondi avec dégradé vertical (haut → bas). */
    public static void rrectGradient(GuiGraphics g, int x, int y, int w, int h, int r, int top, int bottom) {
        if (w <= 0 || h <= 0) return;
        r = Math.max(0, Math.min(r, Math.min(w, h) / 2));
        for (int i = 0; i < h; i++) {
            int inset = 0;
            int d = Math.min(i, h - 1 - i);
            if (d < r) {
                double dy = r - d - 0.5;
                inset = r - (int) Math.floor(Math.sqrt(Math.max(0, (double) r * r - dy * dy)));
            }
            g.fill(x + inset, y + i, x + w - inset, y + i + 1, lerp(top, bottom, h <= 1 ? 0f : i / (float) (h - 1)));
        }
    }

    /** Cadre arrondi : bordure de 1 px puis fond. */
    public static void panel(GuiGraphics g, int x, int y, int w, int h, int r, int fill, int border) {
        rrect(g, x - 1, y - 1, w + 2, h + 2, r + 1, border);
        rrect(g, x, y, w, h, r, fill);
    }

    /** Barre de progression / volume avec bouts arrondis et poignée optionnelle. */
    public static void bar(GuiGraphics g, int x, int y, int w, int h, float frac, int bg, int fg, float knob, float alpha) {
        rrect(g, x, y, w, h, h / 2, a(bg, alpha));
        int fw = Math.round(w * Math.max(0f, Math.min(1f, frac)));
        if (fw > 0) rrect(g, x, y, Math.max(fw, h), h, h / 2, a(fg, alpha));
        if (knob > 0.01f) {
            int k = h + 3;
            int kx = x + Math.max(0, Math.min(w - k, fw - k / 2));
            rrect(g, kx, y + h / 2 - k / 2, k, k, k / 2, a(0xFFFFFFFF, alpha * knob));
        }
    }

    public static String fit(Font font, String s, int maxW) {
        if (s == null) return "";
        if (maxW <= 0) return "";
        if (font.width(s) <= maxW) return s;
        int lo = 0, hi = s.length();
        while (lo < hi) {
            int mid = (lo + hi + 1) >>> 1;
            if (font.width(s.substring(0, mid) + "…") <= maxW) lo = mid; else hi = mid - 1;
        }
        return lo == 0 ? "" : s.substring(0, lo) + "…";
    }

    public static String time(double sec) {
        int s = (int) Math.max(0, Math.round(sec));
        return s >= 3600 ? String.format("%d:%02d:%02d", s / 3600, (s / 60) % 60, s % 60) : String.format("%d:%02d", s / 60, s % 60);
    }

    public static void text(GuiGraphics g, Font font, String s, int x, int y, int color) {
        g.drawString(font, s, x, y, color, false);
    }

    public static void textCentered(GuiGraphics g, Font font, String s, int cx, int y, int color) {
        g.drawString(font, s, cx - font.width(s) / 2, y, color, false);
    }

    /** Petits points qui tournent : indicateur de chargement. */
    public static void spinner(GuiGraphics g, int cx, int cy, int color) {
        long t = System.currentTimeMillis();
        int head = (int) ((t / 90) % 8);
        for (int i = 0; i < 8; i++) {
            double ang = i * Math.PI / 4;
            int px = cx + (int) Math.round(Math.cos(ang) * 6) - 1;
            int py = cy + (int) Math.round(Math.sin(ang) * 6) - 1;
            float fade = ((i - head + 8) % 8) / 8f;
            g.fill(px, py, px + 2, py + 2, a(color, 0.25f + 0.75f * (1f - fade)));
        }
    }

    public static boolean in(double mx, double my, int x, int y, int w, int h) {
        return mx >= x && mx < x + w && my >= y && my < y + h;
    }
}
