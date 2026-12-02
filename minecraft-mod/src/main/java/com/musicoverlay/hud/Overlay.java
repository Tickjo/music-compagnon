package com.musicoverlay.hud;

import com.musicoverlay.config.ConfigManager;
import com.musicoverlay.config.ModConfig;
import com.musicoverlay.config.ModConfig.OverlayStyle;
import com.musicoverlay.core.ConnectionStatus;
import com.musicoverlay.core.MusicManager;
import com.musicoverlay.core.MusicProvider;
import com.musicoverlay.core.MusicState;
import com.musicoverlay.cover.CoverCache;
import com.musicoverlay.screens.MusicScreen;
import com.musicoverlay.screens.OverlayMoveScreen;
import com.musicoverlay.screens.PlaylistScreen;
import com.musicoverlay.screens.SettingsScreen;
import com.musicoverlay.ui.Anim;
import com.musicoverlay.ui.Icon;
import com.musicoverlay.ui.Theme;
import com.musicoverlay.ui.Ui;
import net.minecraft.client.DeltaTracker;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Component;

import java.util.ArrayList;
import java.util.List;

/**
 * Overlay HUD : affichage permanent ou lié à la lecture, animé, personnalisable (style, couleurs, position libre).
 * Il est cliquable dès qu'un écran est ouvert (chat, inventaire, menu pause…) : en jeu la souris est
 * capturée par Minecraft, donc le clic passe par {@link #handleClick}, branché sur les écrans par
 * {@code MusicOverlayClient}. Les raccourcis clavier couvrent le reste du temps.
 *
 * <p>Chaque style dessine ses éléments ET enregistre leurs zones cliquables pendant le rendu : la géométrie des clics
 * est donc toujours celle de ce qui est affiché. L'overlay ne se déplace jamais en jeu normal : seul
 * {@link OverlayMoveScreen} peut le faire glisser.</p>
 */
public final class Overlay {
    private static final Overlay INSTANCE = new Overlay();
    public static Overlay get() { return INSTANCE; }

    private static final int BTN = 14;
    private static final int VOL_W = 124, VOL_H = 18;

    // Identifiants des zones cliquables
    private static final int PREV = 0, PLAY = 1, NEXT = 2, VOL = 3, MENU = 4, BAR = 5, VBAR = 6, PANEL = 7, PLIST = 8;

    private record Hit(int id, int x, int y, int w, int h) {}

    private final List<Hit> hits = new ArrayList<>();
    private final List<Hit> scratch = new ArrayList<>(); // zones de l'aperçu (jamais cliquables)
    private List<Hit> cur = hits;

    // Dernière géométrie dessinée (coordonnées GUI), réutilisée par les clics
    private float lastX, lastY, lastScale = 1f;
    private int lastW, lastH;
    private boolean lastBottom, lastPopup;
    private long lastRenderMs;
    private double mouseX = -10000, mouseY = -10000;
    private boolean volOpen;
    private long volOpenedAt;
    private volatile String reason = "jamais dessiné";
    /** Position en pixels pendant un glissement (écran de déplacement) ; null en temps normal. */
    private volatile float[] dragPos;

    private final Anim visible = new Anim();
    private final Anim volAnim = new Anim();
    private final Anim[] hov = {new Anim(), new Anim(), new Anim(), new Anim(), new Anim(), new Anim(), new Anim(), new Anim(), new Anim()};

    private Overlay() {}

    /** Raison pour laquelle l'overlay est visible ou masqué (affichée dans Paramètres > Deezer). */
    public String reason() { return reason; }

    /** Position de la souris en coordonnées GUI, fournie par les écrans ouverts (null écran = souris capturée). */
    public void setMouse(double x, double y) { mouseX = x; mouseY = y; }

    /** Zone occupée par l'overlay {x, y, largeur, hauteur} en pixels GUI, ou null s'il n'est pas affiché. */
    public float[] bounds() {
        if (System.currentTimeMillis() - lastRenderMs > 300) return null;
        return new float[]{lastX, lastY, lastW * lastScale, lastH * lastScale};
    }

    /** Écran de déplacement : position provisoire en pixels GUI (null = revenir à la position enregistrée). */
    public void setDragPosition(Float x, Float y) { dragPos = x == null || y == null ? null : new float[]{x, y}; }

    private static boolean ownScreen(Screen s) {
        return s instanceof MusicScreen || s instanceof PlaylistScreen || s instanceof SettingsScreen;
    }

    // ── Dimensions par style ────────────────────────────────────────────────

    private static String minimalLine(MusicState s) {
        String a = s.artist() == null || s.artist().isBlank() ? "" : "  ·  " + s.artist();
        return s.title() + a;
    }

    /** {largeur, hauteur} du panneau (unités avant échelle). */
    static int[] size(ModConfig cfg, Font font, MusicState s, boolean hasTrack, String lyric) {
        OverlayStyle st = cfg.style;
        if (!hasTrack) return st == OverlayStyle.COMPACT || st == OverlayStyle.MINIMAL ? new int[]{150, 26} : new int[]{232, 40};
        // bande de paroles : seulement sous classique / étendu / moderne, quand l'option est active et que des paroles existent
        int extra = lyric != null && cfg.showLyrics && (st == OverlayStyle.CLASSIC || st == OverlayStyle.EXTENDED || st == OverlayStyle.MODERN) ? LYRICS_H : 0;
        return switch (st) {
            case COMPACT -> new int[]{150, 30};
            case MINIMAL -> new int[]{Math.max(90, Math.min(230, font.width(minimalLine(s)) + 34)), 18};
            case EXTENDED -> new int[]{280, 112 + extra};
            case MODERN -> new int[]{250, (cfg.showProgress ? 100 : 78) + extra};
            default -> new int[]{232, (cfg.showProgress ? 84 : 64) + extra};
        };
    }

    private static final int LYRICS_H = 16;

    /** Ligne de paroles à la position courante (null = pas de paroles). Légèrement en avance, comme l'overlay Windows. */
    private static String lyricNow(MusicProvider p, MusicState s, long now) {
        return s == null || !s.hasTrack() ? null : p.lyricAt(s.positionAt(now) + 0.15);
    }

    /** Séparateur fin puis la ligne en cours, centrée, en couleur d'accent. */
    private void drawLyrics(GuiGraphics g, Font font, MusicState s, String lyric, int w, int h, float al, float fade) {
        if (lyric == null) return;
        int y = h - LYRICS_H;
        g.fill(8, y, w - 8, y + 1, Ui.a(Ui.BORDER, al));
        String t = Ui.fit(font, lyric, w - 16);
        int col = s.playing() ? Ui.ACCENT_HI : Ui.MUTED;
        Ui.text(g, font, t, (w - font.width(t)) / 2, y + 4, Ui.a(col, al * (0.4f + 0.6f * fade)));
    }

    // ── Rendu HUD ────────────────────────────────────────────────────────────

    public void render(GuiGraphics g, DeltaTracker dt) {
        render(g);
    }

    /** Dessine l'overlay (HUD en jeu, ou par-dessus un écran quand aucun monde n'est chargé : écran titre, options…). */
    public void render(GuiGraphics g) {
        Minecraft mc = Minecraft.getInstance();
        ModConfig cfg = ConfigManager.get();
        Theme.apply(cfg);
        MusicManager mgr = MusicManager.get();
        MusicProvider provider = mgr.provider();
        long now = System.currentTimeMillis();
        boolean anim = cfg.animations;

        MusicState s = provider.state();
        boolean hasTrack = s != null && s.hasTrack();
        boolean moving = mc.screen instanceof OverlayMoveScreen; // pendant le déplacement : toujours visible
        boolean wanted = moving || (cfg.enabled && cfg.overlayEnabled && mgr.overlayToggle() && !ownScreen(mc.screen));
        boolean recentlyPlaying = hasTrack && (s.playing() || now - mgr.lastPlayingAtMs() < 4000);
        boolean show = moving || (wanted && (!cfg.onlyWhenPlaying || recentlyPlaying));

        reason = !cfg.enabled ? "mod désactivé"
                : !cfg.overlayEnabled ? "overlay désactivé (Paramètres)"
                : !mgr.overlayToggle() ? "masqué par la touche P"
                : ownScreen(mc.screen) ? "masqué (menu du mod ouvert)"
                : cfg.onlyWhenPlaying && !recentlyPlaying ? "masqué : pas de lecture (option « seulement en lecture »)"
                : "visible";
        float v = visible.update(show ? 1f : 0f, 9f, !anim);
        if (mc.screen == null) { mouseX = mouseY = -10000; }
        if (v <= 0.005f) { lastRenderMs = 0; return; }

        Font font = mc.font;
        String lyric = lyricNow(provider, s, now);
        int[] size = size(cfg, font, s, hasTrack, lyric);
        int w = size[0], h = size[1];
        int sw = g.guiWidth(), sh = g.guiHeight();
        // L'échelle choisie est réduite si l'overlay ne tient pas dans l'écran (petite fenêtre, grande échelle d'interface)
        float sc = Math.max(0.3f, Math.min(cfg.scale, Math.min(sw / (float) w, sh / (float) h)));
        int pw = Math.round(w * sc), ph = Math.round(h * sc);

        float[] drag = dragPos;
        float[] pos = drag != null
                ? new float[]{Math.max(0f, Math.min(Math.max(0, sw - pw), drag[0])), Math.max(0f, Math.min(Math.max(0, sh - ph), drag[1]))}
                : Placement.resolve(cfg, sw, sh, pw, ph);
        float x = pos[0], y = pos[1];
        boolean bottom = y + ph / 2f > sh / 2f; // le popup de volume s'ouvre du côté où il y a de la place
        float slide = (1f - v) * 16f * sc;
        y += bottom ? slide : -slide;

        lastX = x; lastY = y; lastScale = sc; lastW = w; lastH = h; lastBottom = bottom;
        lastRenderMs = now;

        float al = cfg.opacity * v;
        double lmx = (mouseX - x) / sc, lmy = (mouseY - y) / sc;

        hits.clear();
        cur = hits;
        g.pose().pushMatrix();
        g.pose().translate(x, y);
        g.pose().scale(sc, sc);
        draw(g, font, cfg, s, hasTrack, mgr, provider.status(), w, h, al, lmx, lmy, anim, now, lyric);
        lastPopup = hasTrack && (cfg.style == OverlayStyle.CLASSIC || cfg.style == OverlayStyle.MODERN) && (cfg.showButtons);
        if (lastPopup) drawVolumePopup(g, font, s, w, h, al, lmx, lmy, anim, bottom);
        g.pose().popMatrix();
    }

    /**
     * Aperçu de l'overlay avec les réglages ACTUELS (style, couleurs, options), pour les écrans de paramètres.
     * Utilise la vraie lecture si elle existe ; sinon un exemple clairement étiqueté par l'écran appelant.
     * @return {largeur, hauteur} dessinées en pixels GUI
     */
    public int[] renderPreview(GuiGraphics g, int x, int y, float maxW) {
        Minecraft mc = Minecraft.getInstance();
        ModConfig cfg = ConfigManager.get();
        Theme.apply(cfg);
        long now = System.currentTimeMillis();
        MusicManager mgr = MusicManager.get();
        MusicState s = mgr.provider().state();
        boolean real = s != null && s.hasTrack();
        if (!real) {
            s = new MusicState("deezer", Component.translatable("musicoverlay.preview.title").getString(),
                    Component.translatable("musicoverlay.preview.artist").getString(),
                    Component.translatable("musicoverlay.preview.album").getString(),
                    null, true, 83, 215, 0.6, true, true, null, now);
        }
        String lyric = real ? lyricNow(mgr.provider(), s, now) : Component.translatable("musicoverlay.preview.lyric").getString();
        int[] size = size(cfg, mc.font, s, true, lyric);
        float sc = Math.min(1f, maxW / size[0]);
        scratch.clear();
        List<Hit> saved = cur;
        cur = scratch;
        g.pose().pushMatrix();
        g.pose().translate(x, y);
        g.pose().scale(sc, sc);
        draw(g, mc.font, cfg, s, true, mgr, ConnectionStatus.CONNECTED, size[0], size[1], cfg.opacity, -10000, -10000, cfg.animations, now, lyric);
        g.pose().popMatrix();
        cur = saved;
        return new int[]{Math.round(size[0] * sc), Math.round(size[1] * sc)};
    }

    // ── Dessin commun ────────────────────────────────────────────────────────

    private void draw(GuiGraphics g, Font font, ModConfig cfg, MusicState s, boolean hasTrack, MusicManager mgr, ConnectionStatus status,
                      int w, int h, float al, double lmx, double lmy, boolean anim, long now, String lyric) {
        OverlayStyle st = cfg.style;
        if (!hasTrack) {
            boolean small = st == OverlayStyle.COMPACT || st == OverlayStyle.MINIMAL;
            Ui.panel(g, 0, 0, w, h, small ? 5 : 6, Ui.a(Ui.BG, al), Ui.a(Ui.BORDER, al));
            if (small) drawStatusSmall(g, font, status, w, h, al);
            else drawStatus(g, font, status, w, al, lmx, lmy, anim);
            return;
        }
        float fade = anim ? Math.min(1f, (now - mgr.trackChangedAtMs()) / 350f) : 1f; // fondu à chaque changement de piste
        switch (st) {
            case COMPACT -> drawCompact(g, font, cfg, s, w, h, al, lmx, lmy, anim, now, fade);
            case MINIMAL -> drawMinimal(g, font, s, w, h, al, anim, now);
            case EXTENDED -> drawExtended(g, font, cfg, s, w, h, al, lmx, lmy, anim, now, fade);
            case MODERN -> drawModern(g, font, cfg, s, w, h, al, lmx, lmy, anim, now, fade);
            default -> drawClassic(g, font, cfg, s, w, h, al, lmx, lmy, anim, now, fade);
        }
        if (st == OverlayStyle.CLASSIC || st == OverlayStyle.EXTENDED || st == OverlayStyle.MODERN) {
            if (cfg.showLyrics) drawLyrics(g, font, s, lyric, w, h, al, fade);
        }
    }

    private void drawStatus(GuiGraphics g, Font font, ConnectionStatus st, int w, float al, double lmx, double lmy, boolean anim) {
        Icon.NOTE.draw(g, 20, 20, 14, Ui.a(Ui.ACCENT, al));
        String msg = Component.translatable(st.translationKey()).getString();
        Ui.text(g, font, Ui.fit(font, "Music Overlay", w - 36 - 40), 36, 11, Ui.a(Ui.TEXT, al));
        Ui.text(g, font, Ui.fit(font, msg, w - 36 - 40), 36, 22, Ui.a(st.isOk() ? Ui.OK : Ui.MUTED, al));
        drawButton(g, MENU, w - 8 - BTN, 13, BTN, Icon.LIST, 9, false, al, lmx, lmy, anim);
    }

    private void drawStatusSmall(GuiGraphics g, Font font, ConnectionStatus st, int w, int h, float al) {
        Icon.NOTE.draw(g, 13, h / 2, 10, Ui.a(Ui.ACCENT, al));
        String msg = Component.translatable(st.translationKey()).getString();
        Ui.text(g, font, Ui.fit(font, msg, w - 30), 24, (h - 8) / 2, Ui.a(st.isOk() ? Ui.OK : Ui.MUTED, al));
        cur.add(new Hit(PANEL, 0, 0, w, h));
    }

    // ── Classique : affichage complet (apparence d'origine) ──────────────────

    private void drawClassic(GuiGraphics g, Font font, ModConfig cfg, MusicState s, int w, int h, float al, double lmx, double lmy,
                             boolean anim, long now, float fade) {
        Ui.panel(g, 0, 0, w, h, 6, Ui.a(Ui.BG, al), Ui.a(Ui.BORDER, al));
        boolean cover = cfg.showCover;
        int textX = cover ? 64 : 8;
        float tal = al * (0.25f + 0.75f * fade);

        if (cover) CoverCache.get().draw(g, s.coverUrl(), 8, 8, 48, al * (0.3f + 0.7f * fade));

        int pillW = 0;
        if (cfg.showService) {
            String name = Component.translatable("musicoverlay.service." + s.service()).getString();
            pillW = font.width(name);
            Ui.text(g, font, name, w - 8 - pillW, 9, Ui.a(Ui.ACCENT_HI, al));
            drawEqualizer(g, w - 8 - pillW - 12, 17, 3, 5, s.playing(), anim, al, now);
            pillW += 16;
        }
        int ty = 9;
        int maxW = w - textX - 8;
        if (cfg.showTitle) {
            Ui.text(g, font, Ui.fit(font, s.title(), maxW - pillW), textX, ty, Ui.a(Ui.TEXT, tal));
            ty += 11;
        }
        if (cfg.showArtist) {
            Ui.text(g, font, Ui.fit(font, artistOf(s), maxW), textX, ty, Ui.a(Ui.MUTED, tal));
            ty += 11;
        }
        if (cfg.showAlbum && s.album() != null && !s.album().isBlank()) {
            Ui.text(g, font, Ui.fit(font, s.album(), maxW), textX, ty, Ui.a(0xFF6F6F85, tal));
        }

        if (cfg.showButtons) {
            int by = 42;
            drawButton(g, PREV, textX, by, BTN, Icon.PREV, 8, false, al, lmx, lmy, anim);
            drawButton(g, PLAY, textX + 17, by, BTN, s.playing() ? Icon.PAUSE : Icon.PLAY, 8, true, al, lmx, lmy, anim);
            drawButton(g, NEXT, textX + 34, by, BTN, Icon.NEXT, 8, false, al, lmx, lmy, anim);
            drawButton(g, VOL, textX + 56, by, BTN, volIcon(s), 9, false, al, lmx, lmy, anim);
            drawButton(g, MENU, w - 8 - BTN, by, BTN, Icon.LIST, 9, false, al, lmx, lmy, anim);
            drawButton(g, PLIST, w - 8 - BTN * 2 - 3, by, BTN, Icon.PLAYLIST, 9, false, al, lmx, lmy, anim);
        }
        if (cfg.showProgress) drawProgress(g, font, s, 8, 63, w - 16, 4, 71, al, lmx, lmy, anim, now, false);
    }

    // ── Compact : petit et discret ───────────────────────────────────────────

    private void drawCompact(GuiGraphics g, Font font, ModConfig cfg, MusicState s, int w, int h, float al, double lmx, double lmy,
                             boolean anim, long now, float fade) {
        Ui.panel(g, 0, 0, w, h, 5, Ui.a(Ui.BG, al), Ui.a(Ui.BORDER, al));
        float tal = al * (0.25f + 0.75f * fade);
        int textX = 6;
        if (cfg.showCover) { CoverCache.get().draw(g, s.coverUrl(), 4, 4, 20, al * (0.3f + 0.7f * fade)); textX = 29; }
        int maxW = w - textX - 18;
        Ui.text(g, font, Ui.fit(font, s.title(), maxW), textX, 5, Ui.a(Ui.TEXT, tal));
        Ui.text(g, font, Ui.fit(font, artistOf(s), maxW), textX, 15, Ui.a(Ui.MUTED, tal));
        drawEqualizer(g, w - 13, 13, 3, 6, s.playing(), anim, al, now);
        if (cfg.showProgress) {
            // Seek d'abord (prioritaire), puis tout le panneau : clic = lecture/pause, clic droit = menu
            drawThinBar(g, s, 4, 26, w - 8, 2, al, lmx, lmy, anim, now, 22, 8);
        }
        cur.add(new Hit(PANEL, 0, 0, w, h));
    }

    // ── Minimaliste : l'essentiel sur une ligne ──────────────────────────────

    private void drawMinimal(GuiGraphics g, Font font, MusicState s, int w, int h, float al, boolean anim, long now) {
        Ui.panel(g, 0, 0, w, h, 5, Ui.a(Ui.BG, al * 0.9f), Ui.a(Ui.BORDER, al * 0.9f));
        (s.playing() ? Icon.PLAY : Icon.PAUSE).draw(g, 11, h / 2, 7, Ui.a(Ui.ACCENT, al));
        int maxW = w - 22 - 6;
        String title = Ui.fit(font, s.title(), maxW);
        Ui.text(g, font, title, 22, (h - 8) / 2, Ui.a(Ui.TEXT, al));
        int used = font.width(title);
        if (s.artist() != null && !s.artist().isBlank() && used < maxW) {
            Ui.text(g, font, Ui.fit(font, "  ·  " + s.artist(), maxW - used), 22 + used, (h - 8) / 2, Ui.a(Ui.MUTED, al));
        }
        cur.add(new Hit(PANEL, 0, 0, w, h));
    }

    // ── Étendu : grand, avec plus d'informations et de contrôles ─────────────

    private void drawExtended(GuiGraphics g, Font font, ModConfig cfg, MusicState s, int w, int h, float al, double lmx, double lmy,
                              boolean anim, long now, float fade) {
        Ui.panel(g, 0, 0, w, h, 7, Ui.a(Ui.BG, al), Ui.a(Ui.BORDER, al));
        float tal = al * (0.25f + 0.75f * fade);
        int textX = 8;
        if (cfg.showCover) { CoverCache.get().draw(g, s.coverUrl(), 8, 8, 64, al * (0.3f + 0.7f * fade)); textX = 80; }
        int pillW = 0;
        if (cfg.showService) {
            String name = Component.translatable("musicoverlay.service." + s.service()).getString();
            pillW = font.width(name);
            Ui.text(g, font, name, w - 8 - pillW, 9, Ui.a(Ui.ACCENT_HI, al));
            drawEqualizer(g, w - 8 - pillW - 12, 17, 3, 5, s.playing(), anim, al, now);
            pillW += 16;
        }
        int maxW = w - textX - 8;
        Ui.text(g, font, Ui.fit(font, s.title(), maxW - pillW), textX, 9, Ui.a(Ui.TEXT, tal));
        Ui.text(g, font, Ui.fit(font, artistOf(s), maxW), textX, 20, Ui.a(Ui.MUTED, tal));
        if (s.album() != null && !s.album().isBlank()) Ui.text(g, font, Ui.fit(font, s.album(), maxW), textX, 31, Ui.a(0xFF6F6F85, tal));
        String state = Component.translatable(s.playing() ? "musicoverlay.overlay.playing" : "musicoverlay.overlay.paused").getString();
        Ui.text(g, font, Ui.fit(font, state, maxW), textX, 46, Ui.a(s.playing() ? Ui.ACCENT_HI : Ui.MUTED, al));

        if (cfg.showButtons) {
            int by = 64;
            drawButton(g, PREV, 8, by, 16, Icon.PREV, 9, false, al, lmx, lmy, anim);
            drawButton(g, PLAY, 28, by, 16, s.playing() ? Icon.PAUSE : Icon.PLAY, 9, true, al, lmx, lmy, anim);
            drawButton(g, NEXT, 48, by, 16, Icon.NEXT, 9, false, al, lmx, lmy, anim);
            // Volume toujours visible : icône + curseur + pourcentage
            boolean can = s.canVolume();
            Icon.VOLUME.draw(g, 88, by + 8, 9, Ui.a(can ? Ui.MUTED : 0xFF55556A, al));
            int vx = 98, vw = 96;
            boolean over = can && Ui.in(lmx, lmy, vx, by, vw, 16);
            float hv = hov[VBAR].update(over ? 1f : 0f, 14f, !anim);
            Ui.bar(g, vx, by + 6, vw, 4, can ? (float) s.volume() : 0f, Ui.TRACK, can ? Ui.ACCENT : Ui.MUTED, hv, al);
            Ui.text(g, font, can ? Math.round(s.volume() * 100) + "%" : "–", vx + vw + 6, by + 4, Ui.a(Ui.MUTED, al));
            cur.add(new Hit(VBAR, vx, by, vw, 16));
            drawButton(g, MENU, w - 8 - 16, by, 16, Icon.LIST, 9, false, al, lmx, lmy, anim);
            drawButton(g, PLIST, w - 8 - 16 * 2 - 4, by, 16, Icon.PLAYLIST, 9, false, al, lmx, lmy, anim);
        }
        if (cfg.showProgress) drawProgress(g, font, s, 8, 92, w - 16, 4, 100, al, lmx, lmy, anim, now, false);
    }

    // ── Moderne : dégradé, halo, animations ──────────────────────────────────

    private void drawModern(GuiGraphics g, Font font, ModConfig cfg, MusicState s, int w, int h, float al, double lmx, double lmy,
                            boolean anim, long now, float fade) {
        Ui.panel(g, 0, 0, w, h, 8, Ui.a(Ui.BG, al), Ui.a(Ui.lerp(Ui.BORDER, Ui.ACCENT, 0.45f), al));
        // Dégradé d'accent : bandes horizontales de plus en plus transparentes (hors coins arrondis)
        int top = 8, bottomY = h - 8;
        for (int yy = top; yy < bottomY; yy++) {
            float k = 1f - (yy - top) / (float) Math.max(1, bottomY - top);
            g.fill(1, yy, w - 1, yy + 1, Ui.a(Ui.ACCENT, al * 0.20f * k));
        }
        Ui.rrect(g, 1, 1, w - 2, 7, 6, Ui.a(Ui.ACCENT, al * 0.20f));
        float tal = al * (0.25f + 0.75f * fade);
        float pulse = s.playing() && anim ? 0.5f + 0.5f * (float) Math.sin(now / 450.0) : 0.5f;

        int textX = 10;
        if (cfg.showCover) {
            for (int k = 5; k >= 1; k--) Ui.rrect(g, 10 - k, 10 - k, 56 + 2 * k, 56 + 2 * k, 5 + k, Ui.a(Ui.ACCENT, al * (0.03f + 0.05f * pulse)));
            Ui.rrect(g, 9, 9, 58, 58, 5, Ui.a(Ui.ACCENT, al * 0.9f));
            CoverCache.get().draw(g, s.coverUrl(), 10, 10, 56, al * (0.3f + 0.7f * fade));
            textX = 76;
        }
        int pillW = 0;
        if (cfg.showService) {
            String name = Component.translatable("musicoverlay.service." + s.service()).getString();
            pillW = font.width(name);
            Ui.text(g, font, name, w - 10 - pillW, 11, Ui.a(Ui.ACCENT_HI, al));
            drawEqualizer(g, w - 10 - pillW - 17, 19, 5, 8, s.playing(), anim, al, now);
            pillW += 22;
        }
        int maxW = w - textX - 10;
        g.pose().pushMatrix();
        g.pose().translate(textX, 11);
        g.pose().scale(1.15f, 1.15f);
        Ui.text(g, font, Ui.fit(font, s.title(), (int) ((maxW - pillW) / 1.15f)), 0, 0, Ui.a(Ui.TEXT, tal));
        g.pose().popMatrix();
        Ui.text(g, font, Ui.fit(font, artistOf(s), maxW), textX, 26, Ui.a(Ui.lerp(Ui.MUTED, Ui.ACCENT_HI, 0.35f), tal));
        if (cfg.showAlbum && s.album() != null && !s.album().isBlank()) {
            Ui.text(g, font, Ui.fit(font, s.album(), maxW), textX, 37, Ui.a(0xFF77778C, tal));
        }

        if (cfg.showButtons) {
            int by = 50;
            drawButton(g, PREV, textX, by, 16, Icon.PREV, 9, false, al, lmx, lmy, anim);
            int px = textX + 20;
            if (s.playing() && anim) Ui.rrect(g, px - 3, by - 3, 24, 24, 12, Ui.a(Ui.ACCENT, al * 0.22f * pulse)); // halo qui pulse
            drawButton(g, PLAY, px, by, 18, s.playing() ? Icon.PAUSE : Icon.PLAY, 10, true, al, lmx, lmy, anim);
            drawButton(g, NEXT, px + 22, by, 16, Icon.NEXT, 9, false, al, lmx, lmy, anim);
            drawButton(g, VOL, px + 46, by, 16, volIcon(s), 9, false, al, lmx, lmy, anim);
            drawButton(g, MENU, w - 10 - 16, by, 16, Icon.LIST, 9, false, al, lmx, lmy, anim);
            drawButton(g, PLIST, w - 10 - 16 * 2 - 4, by, 16, Icon.PLAYLIST, 9, false, al, lmx, lmy, anim);
        }
        if (cfg.showProgress) drawProgress(g, font, s, 10, 80, w - 20, 4, 88, al, lmx, lmy, anim, now, true);
    }

    // ── Éléments communs ─────────────────────────────────────────────────────

    private static String artistOf(MusicState s) {
        return s.artist() == null || s.artist().isBlank() ? Component.translatable("musicoverlay.unknown_artist").getString() : s.artist();
    }

    private static Icon volIcon(MusicState s) {
        return s.canVolume() && s.volume() <= 0.001 ? Icon.MUTE : Icon.VOLUME;
    }

    /** Barre de progression cliquable + temps écoulé / durée. {@code glow} : tête lumineuse (style moderne). */
    private void drawProgress(GuiGraphics g, Font font, MusicState s, int bx, int by, int bw, int bh, int textY, float al,
                              double lmx, double lmy, boolean anim, long now, boolean glow) {
        boolean overBar = s.canSeek() && Ui.in(lmx, lmy, bx, by - 4, bw, 12);
        float hv = hov[BAR].update(overBar ? 1f : 0f, 14f, !anim);
        float frac = (float) s.progressAt(now);
        Ui.bar(g, bx, by, bw, bh, frac, Ui.TRACK, Ui.ACCENT, hv, al);
        if (glow) {
            int hx = bx + Math.round(bw * frac);
            Ui.rrect(g, hx - 5, by + bh / 2 - 5, 10, 10, 5, Ui.a(Ui.ACCENT, al * 0.28f));
        }
        Ui.text(g, font, Ui.time(s.positionAt(now)), bx, textY, Ui.a(Ui.MUTED, al));
        String total = Ui.time(s.durationSec());
        Ui.text(g, font, total, bx + bw - font.width(total), textY, Ui.a(Ui.MUTED, al));
        cur.add(new Hit(BAR, bx, by - 4, bw, 12));
    }

    /** Fine barre de progression (style compact), zone de clic plus haute que la barre. */
    private void drawThinBar(GuiGraphics g, MusicState s, int bx, int by, int bw, int bh, float al, double lmx, double lmy,
                             boolean anim, long now, int hitY, int hitH) {
        boolean overBar = s.canSeek() && Ui.in(lmx, lmy, bx, hitY, bw, hitH);
        float hv = hov[BAR].update(overBar ? 1f : 0f, 14f, !anim);
        Ui.bar(g, bx, by, bw, bh, (float) s.progressAt(now), Ui.TRACK, Ui.ACCENT, 0f, al * (0.8f + 0.2f * hv));
        cur.add(new Hit(BAR, bx, hitY, bw, hitH));
    }

    private void drawEqualizer(GuiGraphics g, int x, int baseline, int bars, int maxH, boolean playing, boolean anim, float al, long now) {
        for (int i = 0; i < bars; i++) {
            int h = playing && anim ? 2 + (int) Math.round((maxH - 2) * Math.abs(Math.sin(now / 170.0 + i * 1.9))) : (playing ? maxH : 2);
            g.fill(x + i * 3, baseline - h, x + i * 3 + 2, baseline, Ui.a(Ui.ACCENT, al));
        }
    }

    private void drawButton(GuiGraphics g, int id, int bx, int by, int size, Icon icon, int is, boolean primary, float al,
                            double lmx, double lmy, boolean anim) {
        cur.add(new Hit(id, bx, by, size, size));
        boolean over = Ui.in(lmx, lmy, bx, by, size, size);
        float hv = hov[id].update(over ? 1f : 0f, 14f, !anim);
        int bg = primary ? Ui.lerp(Ui.ACCENT, Ui.ACCENT_HI, hv) : Ui.lerp(0x00FFFFFF, 0x30FFFFFF, hv);
        if (primary || hv > 0.01f) {
            float grow = anim ? hv * 1.0f : 0f;
            int gi = Math.round(grow);
            Ui.rrect(g, bx - gi, by - gi, size + 2 * gi, size + 2 * gi, (size + 2 * gi) / 2, Ui.a(bg, al));
        }
        int fg = primary ? Ui.ON_ACCENT : Ui.lerp(Ui.MUTED, Ui.TEXT, hv);
        icon.draw(g, bx + size / 2, by + size / 2, is, Ui.a(fg, al));
    }

    private int volX(int w) { return w - VOL_W - 8; }

    private int volY(int h, boolean bottom) { return bottom ? -VOL_H - 4 : h + 4; }

    private void drawVolumePopup(GuiGraphics g, Font font, MusicState s, int w, int h, float al, double lmx, double lmy,
                                 boolean anim, boolean bottom) {
        int vx = volX(w), vy = volY(h, bottom);
        if (volOpen && System.currentTimeMillis() - volOpenedAt > 4000 && !Ui.in(lmx, lmy, vx, vy, VOL_W, VOL_H)) volOpen = false;
        float va = volAnim.update(volOpen ? 1f : 0f, 12f, !anim);
        if (va < 0.01f) return;
        Ui.panel(g, vx, vy, VOL_W, VOL_H, 5, Ui.a(Ui.BG, al * va), Ui.a(Ui.BORDER, al * va));
        boolean can = s != null && s.canVolume();
        Icon.VOLUME.draw(g, vx + 11, vy + VOL_H / 2, 9, Ui.a(can ? Ui.MUTED : 0xFF55556A, al * va));
        float frac = can ? (float) s.volume() : 0f;
        boolean over = can && Ui.in(lmx, lmy, vx + 22, vy, VOL_W - 28, VOL_H);
        float hv = hov[VBAR].update(over ? 1f : 0f, 14f, !anim);
        Ui.bar(g, vx + 22, vy + VOL_H / 2 - 2, VOL_W - 36, 4, frac, Ui.TRACK, can ? Ui.ACCENT : Ui.MUTED, hv, al * va);
        Ui.text(g, font, can ? Math.round(frac * 100) + "" : "–", vx + VOL_W - 12 - (can && frac >= 0.995f ? 4 : 0), vy + 5, Ui.a(Ui.MUTED, al * va));
    }

    // ── Clics ────────────────────────────────────────────────────────────────

    /**
     * Gère un clic en coordonnées GUI.
     * @return true si le clic tombe sur l'overlay (il ne doit alors pas atteindre l'écran en dessous)
     */
    public boolean handleClick(double mx, double my, int button) {
        long now = System.currentTimeMillis();
        if (now - lastRenderMs > 300 || visible.v < 0.4f) return false;
        double lx = (mx - lastX) / lastScale, ly = (my - lastY) / lastScale;
        MusicManager mgr = MusicManager.get();
        MusicProvider p = mgr.provider();
        MusicState s = p.state();

        // Popup volume (hors du panneau)
        int vx = volX(lastW), vy = volY(lastH, lastBottom);
        if (lastPopup && volOpen && Ui.in(lx, ly, vx, vy, VOL_W, VOL_H)) {
            if (button == 0 && s != null && s.canVolume()) {
                double f = (lx - (vx + 22)) / (double) (VOL_W - 36);
                p.setVolume(Math.max(0, Math.min(1, f)));
                volOpenedAt = now;
            }
            return true;
        }
        if (!Ui.in(lx, ly, 0, 0, lastW, lastH)) return false;

        Minecraft mc = Minecraft.getInstance();
        for (Hit hit : hits) {
            if (!Ui.in(lx, ly, hit.x(), hit.y(), hit.w(), hit.h())) continue;
            switch (hit.id()) {
                case PANEL -> { // styles sans boutons : clic = lecture/pause (ou menu si rien ne joue), clic droit = menu
                    boolean hasTrack = s != null && s.hasTrack();
                    if (button == 1 || !hasTrack) mc.setScreen(new MusicScreen(mc.screen));
                    else if (button == 0) mgr.toggle();
                }
                case MENU -> { if (button == 0) mc.setScreen(new MusicScreen(mc.screen)); }
                case PLIST -> { if (button == 0) mc.setScreen(new PlaylistScreen(mc.screen)); }
                case PREV -> { if (button == 0) mgr.previous(); }
                case PLAY -> { if (button == 0) mgr.toggle(); }
                case NEXT -> { if (button == 0) mgr.next(); }
                case VOL -> { if (button == 0) { volOpen = !volOpen; volOpenedAt = now; } }
                case BAR -> {
                    if (button == 0 && s != null && s.canSeek() && s.durationSec() > 0) {
                        double f = Math.max(0, Math.min(1, (lx - hit.x()) / hit.w()));
                        p.seek(f * s.durationSec());
                    }
                }
                case VBAR -> {
                    if (button == 0 && s != null && s.canVolume()) p.setVolume(Math.max(0, Math.min(1, (lx - hit.x()) / hit.w())));
                }
                default -> { }
            }
            return true;
        }
        return true; // clic sur le panneau, hors des zones : absorbé (ne traverse pas vers l'écran en dessous)
    }
}
