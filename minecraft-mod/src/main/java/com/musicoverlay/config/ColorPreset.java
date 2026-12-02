package com.musicoverlay.config;

/** Presets de couleur d'accent de l'interface. CUSTOM utilise la teinte réglable ({@link ModConfig#customHue}). */
public enum ColorPreset {
    VIOLET(0xA238FF), BLUE(0x3B82F6), CYAN(0x06B6D4), GREEN(0x22C55E), YELLOW(0xFACC15),
    ORANGE(0xFB923C), RED(0xEF4444), PINK(0xEC4899), WHITE(0xE5E7EB), CUSTOM(0xA238FF);

    private final int rgb;

    ColorPreset(int rgb) { this.rgb = rgb; }

    /** Couleur d'accent ARGB opaque. */
    public int accent(float hue) {
        if (this == CUSTOM) return 0xFF000000 | (java.awt.Color.HSBtoRGB(Math.max(0f, Math.min(1f, hue)), 0.78f, 1f) & 0xFFFFFF);
        return 0xFF000000 | rgb;
    }

    public String translationKey() { return "musicoverlay.color." + name().toLowerCase(); }
}
