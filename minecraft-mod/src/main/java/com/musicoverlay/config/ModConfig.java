package com.musicoverlay.config;

/** Réglages du mod, sérialisés en JSON dans config/musicoverlay.json. Champs publics pour Gson. */
public class ModConfig {

    public enum OverlayPosition {
        TOP_LEFT, TOP_CENTER, TOP_RIGHT, BOTTOM_LEFT, BOTTOM_CENTER, BOTTOM_RIGHT,
        /** Position libre, définie en déplaçant l'overlay à la souris ({@link ModConfig#posX}, {@link ModConfig#posY}). */
        CUSTOM;

        public String translationKey() {
            return "musicoverlay.pos." + name().toLowerCase();
        }
    }

    /** Styles d'overlay : mêmes fonctions musicales, apparences et dispositions différentes. */
    public enum OverlayStyle {
        COMPACT, MINIMAL, CLASSIC, EXTENDED, MODERN;

        public String translationKey() { return "musicoverlay.style." + name().toLowerCase(); }
    }

    /** Version du fichier : permet de migrer d'anciens réglages (v2 : l'overlay reste visible même en pause). */
    public int configVersion; // 0 = ancien fichier sans version → migré par sanitize()

    // Général
    public boolean enabled = true;
    public boolean overlayEnabled = true;
    public String preferredService = "deezer";
    public boolean autoConnect = true;

    // Overlay
    public OverlayPosition position = OverlayPosition.TOP_RIGHT;
    /**
     * Position libre (position == CUSTOM) : fraction de l'espace libre de l'écran, 0 = bord gauche/haut, 1 = bord droit/bas.
     * Indépendante de la résolution et de l'échelle de l'interface : l'overlay reste au même endroit relatif.
     */
    public float posX = 1f, posY = 0f;
    public OverlayStyle style = OverlayStyle.CLASSIC;
    public ColorPreset colorPreset = ColorPreset.VIOLET;
    /** Teinte 0..1 utilisée par le preset CUSTOM. */
    public float customHue = 0.75f;
    public float scale = 1.0f;
    public float opacity = 0.92f;
    public boolean animations = true;
    public boolean onlyWhenPlaying = false;
    /** Affiche l'overlay sur l'écran titre et les menus hors partie (aucun monde chargé). */
    public boolean showInMenus = true;
    public boolean showCover = true;
    public boolean showTitle = true;
    public boolean showArtist = true;
    public boolean showAlbum = true;
    public boolean showProgress = true;
    public boolean showButtons = true;
    public boolean showService = true;
    /** Paroles synchronisées sous l'overlay (classique, étendu, moderne) quand l'application en fournit. */
    public boolean showLyrics = true;

    // Deezer / bridge. L'adresse est volontairement fixée à 127.0.0.1 (aucune exposition réseau).
    public int bridgePort = 47653;
    /** Vide = lu automatiquement dans ~/.music-overlay/bridge.json (écrit par le bridge). */
    public String bridgeToken = "";

    /** Ramène chaque valeur dans une plage valide (fichier édité à la main, ancienne version…). */
    public void sanitize() {
        if (configVersion < 2) { onlyWhenPlaying = false; }
        configVersion = 3; // v3 : style, couleurs, position libre (valeurs par défaut = apparence d'avant)
        if (position == null) position = OverlayPosition.TOP_RIGHT;
        if (style == null) style = OverlayStyle.CLASSIC;
        if (colorPreset == null) colorPreset = ColorPreset.VIOLET;
        posX = Float.isFinite(posX) ? Math.max(0f, Math.min(1f, posX)) : 1f;
        posY = Float.isFinite(posY) ? Math.max(0f, Math.min(1f, posY)) : 0f;
        customHue = Float.isFinite(customHue) ? Math.max(0f, Math.min(1f, customHue)) : 0.75f;
        scale = Math.max(0.6f, Math.min(2.0f, scale));
        opacity = Math.max(0.2f, Math.min(1.0f, opacity));
        if (bridgePort < 1024 || bridgePort > 65535) bridgePort = 47653;
        if (bridgeToken == null) bridgeToken = "";
        if (preferredService == null) preferredService = "deezer";
    }
}
