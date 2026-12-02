package com.musicoverlay.ui;

import com.musicoverlay.config.ColorPreset;
import com.musicoverlay.config.ModConfig;

/**
 * Applique le preset de couleurs à la palette commune {@link Ui} : accent, fonds, bordures et pistes sont dérivés
 * d'une seule couleur, donc l'overlay et tous les écrans changent ensemble et restent cohérents.
 */
public final class Theme {
    private Theme() {}

    private static ColorPreset appliedPreset;
    private static float appliedHue = -1f;

    /** À appeler avant de dessiner : ne recalcule que si le preset ou la teinte ont changé. */
    public static void apply(ModConfig cfg) {
        if (cfg.colorPreset == appliedPreset && (cfg.colorPreset != ColorPreset.CUSTOM || cfg.customHue == appliedHue)) return;
        apply(cfg.colorPreset, cfg.customHue);
    }

    public static void apply(ColorPreset preset, float hue) {
        appliedPreset = preset;
        appliedHue = hue;
        int accent = preset.accent(hue);
        Ui.ACCENT = accent;
        Ui.ACCENT_HI = Ui.lerp(accent, 0xFFFFFFFF, 0.28f);
        Ui.BG = Ui.lerp(0xFF121218, accent, 0.07f);
        Ui.PANEL = Ui.lerp(0xFF1A1A22, accent, 0.07f);
        Ui.PANEL_HI = Ui.lerp(0xFF262632, accent, 0.11f);
        Ui.BORDER = Ui.lerp(0xFF2E2E3A, accent, 0.22f);
        Ui.TRACK = Ui.lerp(0xFF2C2C38, accent, 0.12f);
        Ui.ON_ACCENT = luminance(accent) > 0.58 ? 0xFF111116 : 0xFFFFFFFF;
    }

    /** Luminance perçue 0..1. */
    public static double luminance(int argb) {
        double r = ((argb >> 16) & 0xFF) / 255.0, g = ((argb >> 8) & 0xFF) / 255.0, b = (argb & 0xFF) / 255.0;
        return 0.299 * r + 0.587 * g + 0.114 * b;
    }
}
