package com.musicoverlay.hud;

import com.musicoverlay.config.ModConfig;

/**
 * Calcul de la position de l'overlay, sans aucune dépendance à Minecraft (testable seul).
 * Les positions libres sont stockées en fraction de l'espace libre de l'écran : elles restent au même endroit relatif
 * quelle que soit la résolution, l'échelle de l'interface ou la taille de la fenêtre.
 */
public final class Placement {
    public static final int MARGIN = 6;
    /** Décalage des presets « bas centre » pour laisser la barre d'objets visible. */
    public static final int HOTBAR_OFFSET = 46;
    public static final int SNAP = 5;

    private Placement() {}

    /** @return {x, y} du coin haut-gauche en pixels GUI, toujours dans l'écran (sauf si l'overlay est plus grand que l'écran). */
    public static float[] resolve(ModConfig cfg, int sw, int sh, int pw, int ph) {
        float freeX = Math.max(0, sw - pw), freeY = Math.max(0, sh - ph);
        float x, y;
        switch (cfg.position) {
            case CUSTOM -> { x = cfg.posX * freeX; y = cfg.posY * freeY; }
            case TOP_LEFT -> { x = MARGIN; y = MARGIN; }
            case TOP_CENTER -> { x = (sw - pw) / 2f; y = MARGIN; }
            case BOTTOM_LEFT -> { x = MARGIN; y = sh - ph - MARGIN; }
            case BOTTOM_CENTER -> { x = (sw - pw) / 2f; y = sh - ph - MARGIN - HOTBAR_OFFSET; }
            case BOTTOM_RIGHT -> { x = sw - pw - MARGIN; y = sh - ph - MARGIN; }
            default -> { x = sw - pw - MARGIN; y = MARGIN; } // TOP_RIGHT
        }
        return new float[]{Math.max(0f, Math.min(freeX, x)), Math.max(0f, Math.min(freeY, y))};
    }

    /** Enregistre une position en pixels comme position libre (fractions de l'espace libre). */
    public static void setFromPixels(ModConfig cfg, float x, float y, int sw, int sh, int pw, int ph) {
        float freeX = Math.max(0, sw - pw), freeY = Math.max(0, sh - ph);
        cfg.position = ModConfig.OverlayPosition.CUSTOM;
        cfg.posX = freeX <= 0 ? 0f : Math.max(0f, Math.min(1f, x / freeX));
        cfg.posY = freeY <= 0 ? 0f : Math.max(0f, Math.min(1f, y / freeY));
    }

    /** Aimantation douce aux marges et au centre de l'écran (pour aligner facilement). */
    public static float[] snap(float x, float y, int sw, int sh, int pw, int ph) {
        return new float[]{snap1(x, sw, pw), snap1(y, sh, ph)};
    }

    private static float snap1(float v, int screen, int size) {
        if (size >= screen) return v;
        float[] targets = {MARGIN, (screen - size) / 2f, screen - size - MARGIN};
        for (float t : targets) if (Math.abs(v - t) <= SNAP) return t;
        return v;
    }
}
