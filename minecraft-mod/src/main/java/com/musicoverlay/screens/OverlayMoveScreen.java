package com.musicoverlay.screens;

import com.musicoverlay.config.ConfigManager;
import com.musicoverlay.config.ModConfig;
import com.musicoverlay.hud.Overlay;
import com.musicoverlay.hud.Placement;
import com.musicoverlay.ui.Ui;
import com.musicoverlay.ui.Widget;
import com.musicoverlay.ui.Widgets;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.network.chat.Component;

/**
 * Mode « déplacer l'overlay » : c'est le SEUL endroit où l'overlay peut être glissé (jamais en jeu normal, donc pas de
 * déplacement accidentel). L'overlay réel reste affiché sous l'écran ; on le saisit avec la souris, il s'aimante
 * doucement aux marges et au centre, et la position est enregistrée à chaque lâcher, en fraction de l'écran
 * (identique à toutes les résolutions et échelles d'interface).
 */
public final class OverlayMoveScreen extends ModScreen {
    private boolean dragging;
    private double offX, offY;
    private float curX, curY;
    private Widget done, reset;

    public OverlayMoveScreen(Screen parent) {
        super(Component.translatable("musicoverlay.move.title"), parent);
    }

    @Override protected float dim() { return 0f; }

    @Override protected boolean zoomIn() { return false; }

    @Override
    protected void init() {
        widgets.clear();
        done = new Widgets.TextButton(() -> Component.translatable("musicoverlay.move.done"), true, this::onClose);
        reset = new Widgets.TextButton(() -> Component.translatable("musicoverlay.move.reset"), false, this::resetPosition);
        widgets.add(done);
        widgets.add(reset);
    }

    private void resetPosition() {
        ModConfig c = ConfigManager.get();
        c.position = ModConfig.OverlayPosition.TOP_RIGHT;
        c.posX = 1f;
        c.posY = 0f;
        Overlay.get().setDragPosition(null, null);
        ConfigManager.save();
    }

    @Override
    protected void draw(GuiGraphics g, int mx, int my) {
        float[] b = Overlay.get().bounds();
        int panelW = Math.min(width - 16, 330), panelH = 52;
        int panelX = (width - panelW) / 2;
        // Le panneau d'aide se place du côté de l'écran opposé à l'overlay
        boolean overlayLow = b != null && b[1] + b[3] / 2 > height / 2f;
        int panelY = overlayLow ? 8 : height - panelH - 8;

        if (b != null) {
            int x0 = Math.round(b[0]) - 2, y0 = Math.round(b[1]) - 2, x1 = Math.round(b[0] + b[2]) + 2, y1 = Math.round(b[1] + b[3]) + 2;
            int c = dragging ? Ui.ACCENT_HI : Ui.ACCENT;
            g.fill(x0, y0, x1, y0 + 1, c);
            g.fill(x0, y1 - 1, x1, y1, c);
            g.fill(x0, y0, x0 + 1, y1, c);
            g.fill(x1 - 1, y0, x1, y1, c);
            if (dragging) { // repères de centre
                int cx = Math.round(b[0] + b[2] / 2), cy = Math.round(b[1] + b[3] / 2);
                if (Math.abs(cx - width / 2) <= 1) g.fill(width / 2, 0, width / 2 + 1, height, Ui.a(Ui.ACCENT, 0.5f));
                if (Math.abs(cy - height / 2) <= 1) g.fill(0, height / 2, width, height / 2 + 1, Ui.a(Ui.ACCENT, 0.5f));
            }
        }

        Ui.panel(g, panelX, panelY, panelW, panelH, 6, Ui.a(Ui.BG, 0.94f), Ui.BORDER);
        Ui.textCentered(g, font, Ui.fit(font, Component.translatable("musicoverlay.move.help").getString(), panelW - 12), width / 2, panelY + 6, Ui.TEXT);
        ModConfig cfg = ConfigManager.get();
        String pos = cfg.position == ModConfig.OverlayPosition.CUSTOM
                ? Component.translatable("musicoverlay.move.position", Math.round(cfg.posX * 100), Math.round(cfg.posY * 100)).getString()
                : Component.translatable(cfg.position.translationKey()).getString();
        Ui.textCentered(g, font, Ui.fit(font, pos, panelW - 12), width / 2, panelY + 17, Ui.MUTED);
        done.bounds(width / 2 - 96, panelY + 29, 92, 18);
        reset.bounds(width / 2 + 4, panelY + 29, 92, 18);
        renderWidgets(g, mx, my);
    }

    @Override
    public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
        if (event.button() == 1) { onClose(); return true; } // clic droit = terminer
        return super.mouseClicked(event, doubleClick);
    }

    /** Appelé par ModScreen quand aucun bouton n'a pris le clic : saisie de l'overlay. */
    @Override
    protected boolean clickContent(double mx, double my) {
        float[] b = Overlay.get().bounds();
        if (b == null || mx < b[0] || mx >= b[0] + b[2] || my < b[1] || my >= b[1] + b[3]) return false;
        dragging = true;
        offX = mx - b[0];
        offY = my - b[1];
        curX = b[0];
        curY = b[1];
        return true;
    }

    @Override
    public boolean mouseDragged(MouseButtonEvent event, double dx, double dy) {
        if (dragging) {
            float[] b = Overlay.get().bounds();
            if (b != null) {
                int pw = Math.round(b[2]), ph = Math.round(b[3]);
                float[] p = Placement.snap((float) (event.x() - offX), (float) (event.y() - offY), width, height, pw, ph);
                curX = Math.max(0f, Math.min(Math.max(0, width - pw), p[0]));
                curY = Math.max(0f, Math.min(Math.max(0, height - ph), p[1]));
                Overlay.get().setDragPosition(curX, curY);
            }
            return true;
        }
        return super.mouseDragged(event, dx, dy);
    }

    @Override
    public boolean mouseReleased(MouseButtonEvent event) {
        if (dragging) {
            dragging = false;
            float[] b = Overlay.get().bounds();
            if (b != null) {
                Placement.setFromPixels(ConfigManager.get(), curX, curY, width, height, Math.round(b[2]), Math.round(b[3]));
                ConfigManager.save(); // enregistrement automatique à chaque lâcher
            }
            Overlay.get().setDragPosition(null, null);
            return true;
        }
        return super.mouseReleased(event);
    }

    @Override
    public void removed() {
        Overlay.get().setDragPosition(null, null);
        super.removed();
    }
}
