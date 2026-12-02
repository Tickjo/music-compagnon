package com.musicoverlay.screens;

import com.musicoverlay.config.ColorPreset;
import com.musicoverlay.config.ConfigManager;
import com.musicoverlay.config.ModConfig;
import com.musicoverlay.hud.Overlay;
import com.musicoverlay.ui.Theme;
import com.musicoverlay.core.ConnectionStatus;
import com.musicoverlay.core.MusicManager;
import com.musicoverlay.input.ModKeyBindings;
import com.musicoverlay.ui.Ui;
import com.musicoverlay.ui.Widget;
import com.musicoverlay.ui.Widgets;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.network.chat.Component;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Paramètres du mod en six onglets (général, overlay, couleurs, affichage, Deezer, raccourcis).
 * Les onglets Overlay et Couleurs montrent un aperçu en direct de l'overlay avec les réglages choisis.
 * La configuration est enregistrée à chaque relâchement de la souris et à la fermeture de l'écran.
 */
public final class SettingsScreen extends ModScreen {
    /** Service de la source en cours ("deezer" par défaut, "spotify" quand l'application est réglée sur Spotify). */
    private static String currentService() {
        var st = MusicManager.get().provider().state();
        return st != null && st.service() != null ? st.service() : "deezer";
    }

    private static final String[] TABS = {"musicoverlay.settings.general", "musicoverlay.settings.overlay", "musicoverlay.settings.colors",
            "musicoverlay.settings.show", "musicoverlay.settings.deezer", "musicoverlay.settings.keys"};
    private static final int T_GENERAL = 0, T_OVERLAY = 1, T_COLORS = 2, T_SHOW = 3, T_DEEZER = 4, T_KEYS = 5;
    private static final int COL_W = 232; // largeur de la colonne de réglages quand un aperçu est affiché à droite
    private static int tab = 0; // onglet mémorisé entre deux ouvertures

    private final List<Widget> tabWidgets = new ArrayList<>();

    public SettingsScreen(Screen parent) {
        super(Component.translatable("musicoverlay.settings"), parent);
    }

    private static Component t(String key) { return Component.translatable(key); }

    @Override
    protected void init() {
        layoutPanel(450, 252);
        widgets.add(new Widgets.IconButton(() -> com.musicoverlay.ui.Icon.BACK, 9, false, this::onClose, () -> t("musicoverlay.back"))
                .bounds(px + 8, py + 8, 18, 18));
        int tw = (pw - 24) / TABS.length;
        for (int i = 0; i < TABS.length; i++) {
            final int idx = i;
            widgets.add(new Widgets.TextButton(() -> t(TABS[idx]), idx == tab, () -> { tab = idx; rebuild(); })
                    .bounds(px + 12 + i * tw, py + 34, tw - 4, 18));
        }
        buildTab();
    }

    private void rebuild() {
        init();
    }

    private boolean hasPreview() { return tab == T_OVERLAY || tab == T_COLORS; }

    private void row(Widget w, int i) {
        w.bounds(px + 14, py + 62 + i * 22, hasPreview() ? COL_W : pw - 28, 20);
        tabWidgets.add(w);
        widgets.add(w);
    }

    private void buildTab() {
        tabWidgets.clear();
        ModConfig c = ConfigManager.get();
        int i = 0;
        switch (tab) {
            case T_GENERAL -> {
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.enabled"), () -> c.enabled, v -> c.enabled = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.overlay_enabled"), () -> c.overlayEnabled, v -> c.overlayEnabled = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.autoconnect"), () -> c.autoConnect, v -> c.autoConnect = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.only_playing"), () -> c.onlyWhenPlaying, v -> c.onlyWhenPlaying = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.animations"), () -> c.animations, v -> c.animations = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.show_in_menus"), () -> c.showInMenus, v -> c.showInMenus = v), i++);
                row(new Widgets.Cycle(() -> t("musicoverlay.settings.service"), () -> t("musicoverlay.service." + currentService()).getString(), () -> { /* la plateforme (Deezer / Spotify) se choisit dans l'application */ }), i++);
            }
            case T_OVERLAY -> {
                row(new Widgets.Cycle(() -> t("musicoverlay.settings.style"), () -> t(c.style.translationKey()).getString(), () -> {
                    ModConfig.OverlayStyle[] all = ModConfig.OverlayStyle.values();
                    c.style = all[(c.style.ordinal() + 1) % all.length];
                }), i++);
                row(new Widgets.Cycle(() -> t("musicoverlay.settings.position"), () -> t(c.position.translationKey()).getString(), () -> {
                    ModConfig.OverlayPosition[] all = ModConfig.OverlayPosition.values();
                    c.position = all[(c.position.ordinal() + 1) % all.length];
                }), i++);
                row(new Widgets.ValueSlider(() -> t("musicoverlay.settings.scale"), () -> c.scale, v -> c.scale = (float) (Math.round(v * 20) / 20.0), 0.6, 2.0,
                        v -> Math.round(v * 100) + "%"), i++);
                row(new Widgets.ValueSlider(() -> t("musicoverlay.settings.opacity"), () -> c.opacity, v -> c.opacity = (float) (Math.round(v * 20) / 20.0), 0.2, 1.0,
                        v -> Math.round(v * 100) + "%"), i++);
                Widget move = new Widgets.TextButton(() -> t("musicoverlay.settings.move"), true, () -> {
                    ConfigManager.save();
                    minecraft.setScreen(new OverlayMoveScreen(this));
                });
                move.bounds(px + 14, py + 62 + i * 22, COL_W - 78, 20);
                Widget reset = new Widgets.TextButton(() -> t("musicoverlay.settings.reset_position"), false, () -> {
                    c.position = ModConfig.OverlayPosition.TOP_RIGHT; c.posX = 1f; c.posY = 0f;
                });
                reset.bounds(px + 14 + COL_W - 74, py + 62 + i * 22, 74, 20);
                tabWidgets.add(move); widgets.add(move);
                tabWidgets.add(reset); widgets.add(reset);
                i++;
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.animations"), () -> c.animations, v -> c.animations = v), i++);
            }
            case T_COLORS -> {
                ColorPreset[] all = ColorPreset.values();
                int sw = (COL_W - 4 * 4) / 5;
                for (int k = 0; k < all.length; k++) {
                    ColorPreset p = all[k];
                    Widget sWidget = new Swatch(p, c);
                    sWidget.bounds(px + 14 + (k % 5) * (sw + 4), py + 62 + (k / 5) * 26, sw, 22);
                    tabWidgets.add(sWidget); widgets.add(sWidget);
                }
                row(new Widgets.ValueSlider(() -> t("musicoverlay.settings.hue"), () -> c.customHue, v -> { c.customHue = (float) v; c.colorPreset = ColorPreset.CUSTOM; },
                        0.0, 1.0, v -> Math.round(v * 360) + "°"), 3);
            }
            case T_SHOW -> {
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.show_cover"), () -> c.showCover, v -> c.showCover = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.show_title"), () -> c.showTitle, v -> c.showTitle = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.show_artist"), () -> c.showArtist, v -> c.showArtist = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.show_album"), () -> c.showAlbum, v -> c.showAlbum = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.show_progress"), () -> c.showProgress, v -> c.showProgress = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.show_buttons"), () -> c.showButtons, v -> c.showButtons = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.show_service"), () -> c.showService, v -> c.showService = v), i++);
                row(new Widgets.Toggle(() -> t("musicoverlay.settings.show_lyrics"), () -> c.showLyrics, v -> c.showLyrics = v), i++);
            }
            case T_DEEZER -> {
                Widget reconnect = new Widgets.TextButton(() -> t("musicoverlay.settings.reconnect"), true, () -> {
                    ConfigManager.save();
                    MusicManager.get().connectNow();
                });
                reconnect.bounds(px + 14, py + ph - 30, 120, 20);
                tabWidgets.add(reconnect);
                widgets.add(reconnect);
            }
            default -> { /* onglet raccourcis : lecture seule */ }
        }
    }

    @Override
    protected void draw(GuiGraphics g, int mx, int my) {
        Ui.panel(g, px, py, pw, ph, 8, Ui.BG, Ui.BORDER);
        Ui.text(g, font, t("musicoverlay.settings").getString(), px + 34, py + 13, Ui.TEXT);

        if (hasPreview()) drawPreview(g);

        if (tab == T_DEEZER) {
            var prov = MusicManager.get().provider();
            ConnectionStatus st = prov.status();
            com.musicoverlay.core.MusicState ms = prov.state();
            long now = System.currentTimeMillis();
            int y = py + 60;
            line(g, y, t("musicoverlay.settings.status").getString(), t(st.translationKey()).getString(), st.isOk() ? Ui.OK : Ui.ERROR);
            line(g, y += 13, t("musicoverlay.settings.port").getString(), "127.0.0.1:" + ConfigManager.get().bridgePort, Ui.MUTED);
            line(g, y += 13, "Overlay", com.musicoverlay.hud.Overlay.get().reason(), Ui.MUTED);
            if (ms == null) {
                line(g, y += 13, "Lecteur", "aucune donnée reçue", Ui.ERROR);
            } else {
                line(g, y += 13, "Dernier état", ((now - ms.receivedAtMs()) / 1000) + " s", (now - ms.receivedAtMs()) < 3500 ? Ui.OK : Ui.ERROR);
                line(g, y += 13, "Titre", ms.hasTrack() ? ms.title() : "—", Ui.MUTED);
                line(g, y += 13, "Lecture", ms.playing() ? "en lecture" : "en pause", Ui.MUTED);
                line(g, y += 13, "Temps", Ui.time(ms.positionAt(now)) + " / " + Ui.time(ms.durationSec()), ms.durationSec() > 0 ? Ui.MUTED : Ui.ERROR);
                line(g, y += 13, "Volume", ms.canVolume() ? Math.round(ms.volume() * 100) + " %" : "non contrôlable", ms.canVolume() ? Ui.MUTED : Ui.ERROR);
                if (ms.diag() == null) {
                    Ui.text(g, font, Ui.fit(font, "Script de page OBSOLETE : recharge l'extension, puis F5 sur Deezer", pw - 28), px + 20, y + 15, Ui.ERROR);
                } else {
                    Ui.text(g, font, Ui.fit(font, "Sources : " + ms.diag(), pw - 28), px + 20, y + 15, 0xFF6F6F85);
                }
            }
        } else if (tab == T_SHOW) {
            Ui.text(g, font, Ui.fit(font, t("musicoverlay.settings.show_hint").getString(), pw - 28), px + 20, py + ph - 16, 0xFF6F6F85);
        } else if (tab == T_COLORS) {
            drawColorInfo(g);
        } else if (tab == T_KEYS) {
            int y = py + 62;
            for (Map.Entry<String, KeyMapping> e : ModKeyBindings.all().entrySet()) {
                line(g, y, t(e.getKey()).getString(), e.getValue().getTranslatedKeyMessage().getString(), Ui.TEXT);
                y += 18;
            }
            Ui.text(g, font, Ui.fit(font, t("musicoverlay.settings.keys_hint").getString(), pw - 28), px + 20, y + 4, 0xFF6F6F85);
        }
        renderWidgets(g, mx, my);
    }

    /** Colonne de droite : aperçu en direct de l'overlay avec les réglages actuels. */
    private void drawPreview(GuiGraphics g) {
        int rx = px + 14 + COL_W + 12, rw = px + pw - 14 - rx;
        Ui.panel(g, rx, py + 60, rw, 160, 6, Ui.PANEL, Ui.BORDER);
        Ui.text(g, font, t("musicoverlay.settings.preview").getString(), rx + 6, py + 65, Ui.MUTED);
        int[] size = Overlay.get().renderPreview(g, rx + 6, py + 80, rw - 12);
        var st = MusicManager.get().provider().state();
        if (st == null || !st.hasTrack()) {
            Ui.text(g, font, Ui.fit(font, t("musicoverlay.settings.preview_sample").getString(), rw - 12), rx + 6, py + 80 + size[1] + 6, 0xFF6F6F85);
        }
        if (tab == T_COLORS) { // éléments types avec la palette : bouton principal, barre, interrupteur
            int ky = py + 170;
            Ui.rrect(g, rx + 6, ky, 70, 16, 4, Ui.ACCENT);
            Ui.textCentered(g, font, t("musicoverlay.settings.sample_button").getString(), rx + 6 + 35, ky + 4, Ui.ON_ACCENT);
            Ui.rrect(g, rx + 82, ky, 38, 16, 4, Ui.PANEL_HI);
            Ui.textCentered(g, font, "…", rx + 82 + 19, ky + 4, Ui.TEXT);
            Ui.bar(g, rx + 6, ky + 24, rw - 12, 4, 0.6f, Ui.TRACK, Ui.ACCENT, 1f, 1f);
            Ui.rrect(g, rx + 6, ky + 34, 24, 12, 6, Ui.ACCENT);
            Ui.rrect(g, rx + 6 + 12, ky + 36, 8, 8, 4, 0xFFFFFFFF);
            Ui.text(g, font, "Aa", rx + 38, ky + 36, Ui.ACCENT_HI);
        }
    }

    private void drawColorInfo(GuiGraphics g) {
        ModConfig c = ConfigManager.get();
        Ui.text(g, font, Ui.fit(font, t("musicoverlay.settings.color_current").getString() + " : " + t(c.colorPreset.translationKey()).getString(), COL_W),
                px + 20, py + 62 + 2 * 26 + 2, Ui.MUTED);
    }

    @Override
    public boolean mouseReleased(MouseButtonEvent event) {
        boolean r = super.mouseReleased(event);
        ConfigManager.save(); // chaque réglage est enregistré dès qu'il est modifié
        return r;
    }

    /** Pastille de couleur d'un preset : clic = appliquer à toute l'interface, contour = preset actif. */
    private static final class Swatch extends Widget {
        private final ColorPreset preset;
        private final ModConfig cfg;

        Swatch(ColorPreset preset, ModConfig cfg) { this.preset = preset; this.cfg = cfg; }

        @Override
        public void render(GuiGraphics g, net.minecraft.client.gui.Font font, int mx, int my) {
            float hv = hover.update(in(mx, my) ? 1f : 0f, 14f, false);
            int col = preset.accent(cfg.customHue);
            boolean sel = cfg.colorPreset == preset;
            if (sel || hv > 0.01f) Ui.rrect(g, x - 2, y - 2, w + 4, h + 4, 6, sel ? 0xFFFFFFFF : Ui.a(0xFFFFFFFF, 0.4f * hv));
            Ui.rrect(g, x, y, w, h, 4, col);
            if (preset == ColorPreset.CUSTOM) Ui.textCentered(g, font, "+", x + w / 2, y + (h - 8) / 2, Theme.luminance(col) > 0.58 ? 0xFF111116 : 0xFFFFFFFF);
        }

        @Override
        public boolean click(double mx, double my) {
            if (!in(mx, my)) return false;
            cfg.colorPreset = preset;
            Theme.apply(cfg);
            return true;
        }

        @Override public net.minecraft.network.chat.Component tooltip() { return net.minecraft.network.chat.Component.translatable(preset.translationKey()); }
    }

    private void line(GuiGraphics g, int y, String label, String value, int color) {
        Ui.text(g, font, label, px + 20, y, Ui.TEXT);
        Ui.text(g, font, Ui.fit(font, value, pw / 2 - 20), px + pw / 2, y, color);
    }
}
