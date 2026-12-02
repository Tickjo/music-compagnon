package com.musicoverlay.screens;

import com.musicoverlay.core.MusicManager;
import com.musicoverlay.core.MusicProvider;
import com.musicoverlay.core.MusicState;
import com.musicoverlay.core.PlaylistInfo;
import com.musicoverlay.core.TrackInfo;
import com.musicoverlay.cover.CoverCache;
import com.musicoverlay.providers.DeezerProvider;
import com.musicoverlay.ui.Anim;
import com.musicoverlay.ui.Icon;
import com.musicoverlay.ui.Ui;
import com.musicoverlay.ui.Widgets;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Component;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;

/**
 * Playlists du compte Deezer (colonne de gauche) et titres de la playlist choisie (colonne de droite).
 * Un clic sur un titre le lance dans Deezer. Les requêtes sont asynchrones ; l'écran interroge l'état
 * des futurs à chaque image, sans jamais bloquer.
 */
public final class PlaylistScreen extends ModScreen {
    private static final long CACHE_MS = 120_000;
    private static final int ROW_PL = 26, ROW_TR = 24, LEFT_W = 158;
    /** Identifiant réservé de la « liste de lecture actuelle » (file d'attente de Deezer) : jamais un vrai identifiant de playlist. */
    private static final String QUEUE_ID = "0";

    // Caches conservés entre deux ouvertures de l'écran
    private static List<PlaylistInfo> cachedPlaylists;
    private static long cachedPlaylistsAt;
    private static final Map<String, List<TrackInfo>> cachedTracks = new HashMap<>();
    private static final Map<String, Long> cachedTracksAt = new HashMap<>();

    private CompletableFuture<List<PlaylistInfo>> plFuture;
    private CompletableFuture<List<TrackInfo>> trFuture;
    private List<PlaylistInfo> playlists;
    private List<TrackInfo> tracks;
    private PlaylistInfo selected;
    private String plError, trError;
    private int plScroll, trScroll;
    private final Anim[] rowHover = new Anim[64];

    public PlaylistScreen(Screen parent) {
        super(Component.translatable("musicoverlay.playlists"), parent);
        for (int i = 0; i < rowHover.length; i++) rowHover[i] = new Anim();
    }

    private MusicProvider p() { return MusicManager.get().provider(); }

    @Override
    protected void init() {
        layoutPanel(430, 250);
        widgets.add(new Widgets.IconButton(() -> Icon.BACK, 9, false, this::onClose, () -> Component.translatable("musicoverlay.back"))
                .bounds(px + 8, py + 8, 18, 18));
        widgets.add(new Widgets.IconButton(() -> Icon.CLOSE, 8, false, () -> minecraft.setScreen(null), () -> Component.translatable("musicoverlay.close"))
                .bounds(px + pw - 26, py + 8, 18, 18));
        widgets.add(new Widgets.TextButton(() -> Component.translatable("musicoverlay.retry"), false, this::loadPlaylists, () -> p().supportsPlaylists())
                .bounds(px + pw - 100, py + 8, 66, 18));
        widgets.add(new Widgets.TextButton(() -> Component.translatable("musicoverlay.shuffle_playlist"), true,
                () -> { if (selected != null) p().shufflePlaylist(selected.id()); }, () -> p().supportsPlaylists() && selected != null && !QUEUE_ID.equals(selected.id()))
                .bounds(px + pw - 186, py + 8, 80, 18));
        if (!p().supportsPlaylists()) return; // Spotify : rien à charger, l'écran n'affiche que le message
        if (playlists == null) {
            if (cachedPlaylists != null && System.currentTimeMillis() - cachedPlaylistsAt < CACHE_MS) playlists = withQueue(cachedPlaylists);
            else loadPlaylists();
        }
    }

    /** Ajoute en tête la liste de lecture actuelle (file d'attente en cours dans Deezer). */
    private static List<PlaylistInfo> withQueue(List<PlaylistInfo> list) {
        List<PlaylistInfo> out = new java.util.ArrayList<>(list.size() + 1);
        out.add(new PlaylistInfo(QUEUE_ID, Component.translatable("musicoverlay.queue").getString(), null, 0));
        out.addAll(list);
        return out;
    }

    private void loadPlaylists() {
        plError = null;
        playlists = null;
        plFuture = p().playlists();
    }

    private void select(PlaylistInfo pl) {
        selected = pl;
        tracks = null;
        trError = null;
        trScroll = 0;
        Long at = QUEUE_ID.equals(pl.id()) ? null : cachedTracksAt.get(pl.id()); // la file d'attente change : jamais mise en cache
        if (at != null && System.currentTimeMillis() - at < CACHE_MS) { tracks = cachedTracks.get(pl.id()); return; }
        trFuture = p().tracks(pl.id());
    }

    /** Récupère les résultats des requêtes terminées (appelé à chaque image, jamais bloquant). */
    private void poll() {
        if (plFuture != null && plFuture.isDone()) {
            CompletableFuture<List<PlaylistInfo>> f = plFuture;
            plFuture = null;
            try {
                List<PlaylistInfo> raw = f.getNow(List.of());
                cachedPlaylists = raw;
                cachedPlaylistsAt = System.currentTimeMillis();
                playlists = withQueue(raw);
            } catch (Exception e) {
                plError = DeezerProvider.errorCode(e);
            }
        }
        if (trFuture != null && trFuture.isDone() && selected != null) {
            CompletableFuture<List<TrackInfo>> f = trFuture;
            trFuture = null;
            try {
                tracks = f.getNow(List.of());
                if (!QUEUE_ID.equals(selected.id())) {
                    cachedTracks.put(selected.id(), tracks);
                    cachedTracksAt.put(selected.id(), System.currentTimeMillis());
                }
            } catch (Exception e) {
                trError = DeezerProvider.errorCode(e);
            }
        }
    }

    private int listTop() { return py + 36; }

    private int listBottom() { return py + ph - 10; }

    private int visibleRows(int rowH) { return Math.max(1, (listBottom() - listTop()) / rowH); }

    private int rightX() { return px + 12 + LEFT_W + 10; }

    private int rightW() { return pw - 12 - LEFT_W - 10 - 12; }

    private static String errText(String code) {
        return Component.translatableWithFallback("musicoverlay.error." + code, code).getString();
    }

    @Override
    protected void draw(GuiGraphics g, int mx, int my) {
        Ui.panel(g, px, py, pw, ph, 8, Ui.BG, Ui.BORDER);
        Ui.text(g, font, Component.translatable("musicoverlay.playlists").getString(), px + 34, py + 13, Ui.TEXT);
        renderWidgets(g, mx, my);
        if (!p().supportsPlaylists()) { // Spotify : uniquement ce message
            Ui.textCentered(g, font, Component.translatable("musicoverlay.error.unsupported_platform").getString(), px + pw / 2, py + ph / 2 - 4, Ui.MUTED);
            return;
        }
        poll();

        // Colonne de gauche
        int lx = px + 12;
        Ui.rrect(g, lx, listTop(), LEFT_W, listBottom() - listTop(), 6, Ui.PANEL);
        if (playlists == null) {
            drawLoadingOrError(g, lx, listTop(), LEFT_W, plError);
        } else {
            int rows = visibleRows(ROW_PL);
            plScroll = Math.max(0, Math.min(plScroll, Math.max(0, playlists.size() - rows)));
            for (int i = 0; i < rows && plScroll + i < playlists.size(); i++) {
                PlaylistInfo pl = playlists.get(plScroll + i);
                int ry = listTop() + 2 + i * ROW_PL;
                boolean sel = selected != null && selected.id().equals(pl.id());
                boolean over = Ui.in(mx, my, lx + 2, ry, LEFT_W - 4, ROW_PL - 2);
                float hv = rowHover[i].update(over ? 1f : 0f, 14f, false);
                if (sel) Ui.rrect(g, lx + 2, ry, LEFT_W - 4, ROW_PL - 2, 4, Ui.a(Ui.ACCENT, 0.35f));
                else if (hv > 0.01f) Ui.rrect(g, lx + 2, ry, LEFT_W - 4, ROW_PL - 2, 4, Ui.a(0x30FFFFFF, hv));
                if (pl.coverUrl() != null) CoverCache.get().draw(g, pl.coverUrl(), lx + 5, ry + 1, 22, 1f);
                else {
                    Ui.rrect(g, lx + 5, ry + 1, 22, 22, 3, Ui.PANEL_HI);
                    Icon.NOTE.draw(g, lx + 16, ry + 12, 9, QUEUE_ID.equals(pl.id()) || (pl.id() != null && pl.title().equals("Titres favoris")) ? Ui.ACCENT : Ui.MUTED);
                }
                Ui.text(g, font, Ui.fit(font, pl.title(), LEFT_W - 40), lx + 32, ry + 3, Ui.TEXT);
                if (pl.trackCount() > 0) {
                    Ui.text(g, font, pl.trackCount() + " " + Component.translatable("musicoverlay.tracks").getString(), lx + 32, ry + 13, Ui.MUTED);
                }
            }
            drawScrollbar(g, lx + LEFT_W - 3, listTop() + 2, listBottom() - listTop() - 4, plScroll, playlists.size(), rows);
        }

        // Colonne de droite
        int rx = rightX(), rw = rightW();
        Ui.rrect(g, rx, listTop(), rw, listBottom() - listTop(), 6, Ui.PANEL);
        if (selected == null) {
            Ui.textCentered(g, font, Component.translatable("musicoverlay.select_playlist").getString(), rx + rw / 2, (listTop() + listBottom()) / 2 - 4, Ui.MUTED);
        } else if (tracks == null) {
            drawLoadingOrError(g, rx, listTop(), rw, trError);
        } else if (tracks.isEmpty()) {
            Ui.textCentered(g, font, Component.translatable("musicoverlay.empty_playlist").getString(), rx + rw / 2, (listTop() + listBottom()) / 2 - 4, Ui.MUTED);
        } else {
            MusicState now = p().state();
            int rows = visibleRows(ROW_TR);
            trScroll = Math.max(0, Math.min(trScroll, Math.max(0, tracks.size() - rows)));
            for (int i = 0; i < rows && trScroll + i < tracks.size(); i++) {
                TrackInfo t = tracks.get(trScroll + i);
                int ry = listTop() + 2 + i * ROW_TR;
                boolean playing = isCurrent(now, t);
                boolean over = Ui.in(mx, my, rx + 2, ry, rw - 10, ROW_TR - 2);
                float hv = rowHover[32 + (i % 30)].update(over ? 1f : 0f, 14f, false);
                if (playing) Ui.rrect(g, rx + 2, ry, rw - 8, ROW_TR - 2, 4, Ui.a(Ui.ACCENT, 0.30f));
                else if (hv > 0.01f) Ui.rrect(g, rx + 2, ry, rw - 8, ROW_TR - 2, 4, Ui.a(0x30FFFFFF, hv));
                CoverCache.get().draw(g, t.coverUrl(), rx + 5, ry + 1, 20, 1f);
                String dur = t.durationSec() > 0 ? Ui.time(t.durationSec()) : "";
                int textW = rw - 8 - 30 - font.width(dur) - 12;
                Ui.text(g, font, Ui.fit(font, t.title(), textW), rx + 30, ry + 2, playing ? Ui.ACCENT_HI : Ui.TEXT);
                Ui.text(g, font, Ui.fit(font, t.artist(), textW), rx + 30, ry + 12, Ui.MUTED);
                Ui.text(g, font, dur, rx + rw - 14 - font.width(dur), ry + 7, Ui.MUTED);
            }
            drawScrollbar(g, rx + rw - 5, listTop() + 2, listBottom() - listTop() - 4, trScroll, tracks.size(), rows);
        }

        String err = p().lastError();
        if (err != null) Ui.text(g, font, Ui.fit(font, errText(err), pw - 320), px + 120, py + 13, Ui.ERROR);
    }

    private void drawLoadingOrError(GuiGraphics g, int x, int y, int w, String err) {
        int cy = (listTop() + listBottom()) / 2;
        if (err != null) {
            Ui.textCentered(g, font, Ui.fit(font, errText(err), w - 16), x + w / 2, cy - 4, Ui.ERROR);
        } else {
            Ui.spinner(g, x + w / 2, cy - 8, Ui.ACCENT);
            Ui.textCentered(g, font, Component.translatable("musicoverlay.loading").getString(), x + w / 2, cy + 6, Ui.MUTED);
        }
    }

    private static void drawScrollbar(GuiGraphics g, int x, int y, int h, int scroll, int total, int rows) {
        if (total <= rows) return;
        int thumb = Math.max(12, h * rows / total);
        int ty = y + (h - thumb) * scroll / (total - rows);
        Ui.rrect(g, x, ty, 2, thumb, 1, Ui.a(Ui.MUTED, 0.6f));
    }

    private static boolean isCurrent(MusicState s, TrackInfo t) {
        if (s == null || !s.hasTrack()) return false;
        if (!s.title().equalsIgnoreCase(t.title())) return false;
        return s.artist() == null || t.artist().isEmpty() || s.artist().toLowerCase().contains(t.artist().toLowerCase().split(",")[0].trim());
    }

    @Override
    protected boolean clickContent(double mx, double my) {
        int lx = px + 12;
        if (!p().supportsPlaylists()) return false;
        if (playlists != null && Ui.in(mx, my, lx, listTop(), LEFT_W, listBottom() - listTop())) {
            int i = (int) ((my - listTop() - 2) / ROW_PL);
            int idx = plScroll + i;
            if (i >= 0 && i < visibleRows(ROW_PL) && idx < playlists.size()) select(playlists.get(idx));
            return true;
        }
        if (selected != null && tracks != null && Ui.in(mx, my, rightX(), listTop(), rightW(), listBottom() - listTop())) {
            int i = (int) ((my - listTop() - 2) / ROW_TR);
            int idx = trScroll + i;
            if (i >= 0 && i < visibleRows(ROW_TR) && idx < tracks.size()) p().playPlaylist(selected.id(), tracks.get(idx).id());
            return true;
        }
        return false;
    }

    @Override
    public boolean mouseScrolled(double mx, double my, double scrollX, double scrollY) {
        int step = scrollY > 0 ? -1 : 1;
        if (Ui.in(mx, my, px + 12, listTop(), LEFT_W, listBottom() - listTop())) { plScroll += step; return true; }
        if (Ui.in(mx, my, rightX(), listTop(), rightW(), listBottom() - listTop())) { trScroll += step; return true; }
        return super.mouseScrolled(mx, my, scrollX, scrollY);
    }
}
