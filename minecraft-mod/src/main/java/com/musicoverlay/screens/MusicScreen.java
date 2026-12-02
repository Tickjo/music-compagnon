package com.musicoverlay.screens;

import com.musicoverlay.core.ConnectionStatus;
import com.musicoverlay.core.MusicManager;
import com.musicoverlay.core.MusicProvider;
import com.musicoverlay.core.MusicState;
import com.musicoverlay.cover.CoverCache;
import com.musicoverlay.input.ModKeyBindings;
import com.musicoverlay.ui.Icon;
import com.musicoverlay.ui.Ui;
import com.musicoverlay.ui.Widgets;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.KeyEvent;
import net.minecraft.network.chat.Component;

/** Menu principal : lecture en cours, commandes, volume, accès aux playlists et aux paramètres. */
public final class MusicScreen extends ModScreen {
    private static final int PW = 344, PH = 206;

    public MusicScreen(Screen parent) {
        super(Component.translatable("musicoverlay.title"), parent);
    }

    private MusicProvider p() { return MusicManager.get().provider(); }

    @Override
    protected void init() {
        layoutPanel(PW, PH);
        MusicManager m = MusicManager.get();
        int tx = px + 128, tw = pw - 128 - 16;
        int cx = tx + tw / 2, cy = py + 126;

        widgets.add(new Widgets.IconButton(() -> Icon.CLOSE, 8, false, this::onClose, () -> Component.translatable("musicoverlay.close"))
                .bounds(px + pw - 26, py + 8, 18, 18));
        widgets.add(new Widgets.IconButton(() -> Icon.GEAR, 10, false, () -> minecraft.setScreen(new SettingsScreen(this)),
                () -> Component.translatable("musicoverlay.settings")).bounds(px + pw - 48, py + 8, 18, 18));

        widgets.add(new Widgets.IconButton(() -> Icon.PREV, 9, false, m::previous, null).bounds(cx - 44, cy - 9, 18, 18));
        widgets.add(new Widgets.IconButton(() -> {
            MusicState s = p().state();
            return s != null && s.playing() ? Icon.PAUSE : Icon.PLAY;
        }, 10, true, m::toggle, null).bounds(cx - 14, cy - 14, 28, 28));
        widgets.add(new Widgets.IconButton(() -> Icon.NEXT, 9, false, m::next, null).bounds(cx + 26, cy - 9, 18, 18));

        // Progression : envoyée au relâchement seulement (un seul « seek » par glissement)
        widgets.add(new Widgets.BarSlider(() -> {
            MusicState s = p().state();
            return s == null ? 0 : s.progressAt(System.currentTimeMillis());
        }, f -> {
            MusicState s = p().state();
            if (s != null && s.durationSec() > 0) p().seek(f * s.durationSec());
        }, () -> {
            MusicState s = p().state();
            return s != null && s.hasTrack() && s.canSeek() && s.durationSec() > 0;
        }, true).bounds(tx, py + 96, tw, 10));

        // Volume (volume du lecteur Deezer dans l'onglet, pas celui du système)
        widgets.add(new Widgets.IconButton(() -> {
            MusicState s = p().state();
            return s != null && s.canVolume() && s.volume() <= 0.001 ? Icon.MUTE : Icon.VOLUME;
        }, 9, false, () -> m.volumeStep(-0.05), () -> Component.translatable("musicoverlay.volume")).bounds(tx, py + 156, 18, 18));
        widgets.add(new Widgets.BarSlider(() -> {
            MusicState s = p().state();
            return s != null && s.canVolume() ? s.volume() : 0;
        }, v -> p().setVolume(v), () -> {
            MusicState s = p().state();
            return s != null && s.canVolume();
        }, false).bounds(tx + 24, py + 160, tw - 24 - 34, 10));
        widgets.add(new Widgets.IconButton(() -> Icon.VOLUME, 9, false, () -> m.volumeStep(0.05), null).bounds(tx + tw - 18, py + 156, 18, 18));

        widgets.add(new Widgets.TextButton(() -> Component.translatable("musicoverlay.playlists"), true, () -> minecraft.setScreen(new PlaylistScreen(this)))
                .bounds(px + 16, py + ph - 30, 96, 20));
        widgets.add(new Widgets.TextButton(() -> Component.translatable("musicoverlay.settings.reconnect"), false, m::connectNow)
                .bounds(px + 118, py + ph - 30, 96, 20));
    }

    @Override
    protected void draw(GuiGraphics g, int mx, int my) {
        MusicProvider prov = p();
        MusicState s = prov.state();
        ConnectionStatus st = prov.status();
        long now = System.currentTimeMillis();
        int tx = px + 128, tw = pw - 128 - 16;

        Ui.panel(g, px, py, pw, ph, 8, Ui.BG, Ui.BORDER);
        Icon.NOTE.draw(g, px + 22, py + 18, 11, Ui.ACCENT);
        Ui.text(g, font, Component.translatable("musicoverlay.title").getString(), px + 34, py + 13, Ui.TEXT);
        boolean ok = st.isOk();
        int dot = ok ? Ui.OK : Ui.ERROR;
        Ui.rrect(g, px + 130, py + 15, 6, 6, 3, dot);
        Ui.text(g, font, Ui.fit(font, Component.translatable(st.translationKey()).getString(), pw - 130 - 56), px + 142, py + 13, Ui.MUTED);

        boolean has = s != null && s.hasTrack();
        CoverCache.get().draw(g, has ? s.coverUrl() : null, px + 16, py + 40, 96, 1f);

        if (has) {
            g.pose().pushMatrix();
            g.pose().translate(tx, py + 42);
            g.pose().scale(1.4f, 1.4f);
            Ui.text(g, font, Ui.fit(font, s.title(), (int) (tw / 1.4f)), 0, 0, Ui.TEXT);
            g.pose().popMatrix();
            String artist = s.artist() == null || s.artist().isBlank() ? Component.translatable("musicoverlay.unknown_artist").getString() : s.artist();
            Ui.text(g, font, Ui.fit(font, artist, tw), tx, py + 62, Ui.MUTED);
            if (s.album() != null && !s.album().isBlank()) Ui.text(g, font, Ui.fit(font, s.album(), tw), tx, py + 74, 0xFF6F6F85);
            Ui.text(g, font, Ui.time(s.positionAt(now)), tx, py + 108, Ui.MUTED);
            String total = Ui.time(s.durationSec());
            Ui.text(g, font, total, tx + tw - font.width(total), py + 108, Ui.MUTED);
        } else {
            Ui.text(g, font, Component.translatable("musicoverlay.nothing").getString(), tx, py + 44, Ui.TEXT);
            Ui.text(g, font, Ui.fit(font, Component.translatable(st.translationKey()).getString(), tw), tx, py + 60, ok ? Ui.MUTED : Ui.ERROR);
        }

        renderWidgets(g, mx, my);

        // Pourcentage ou mention « volume non contrôlable »
        if (s != null && s.canVolume()) {
            String pct = Math.round(s.volume() * 100) + "%";
            Ui.text(g, font, pct, tx + tw - font.width(pct), py + 144, Ui.MUTED);
        } else if (has) {
            Ui.text(g, font, Ui.fit(font, Component.translatable("musicoverlay.volume_unavailable").getString(), tw), tx, py + 144, 0xFF6F6F85);
        }

        String err = prov.lastError();
        if (err != null) {
            Component c = Component.translatableWithFallback("musicoverlay.error." + err, err);
            Ui.text(g, font, Ui.fit(font, c.getString(), pw - 232), px + 222, py + ph - 25, Ui.ERROR);
        }
    }

    @Override
    public boolean keyPressed(KeyEvent event) {
        if (ModKeyBindings.isBoundTo(ModKeyBindings.MENU, event.key())) { onClose(); return true; } // même touche pour fermer
        return super.keyPressed(event);
    }
}
