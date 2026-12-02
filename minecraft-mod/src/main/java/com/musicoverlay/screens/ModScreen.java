package com.musicoverlay.screens;

import com.musicoverlay.config.ConfigManager;
import com.musicoverlay.ui.Anim;
import com.musicoverlay.ui.Theme;
import com.musicoverlay.ui.Ui;
import com.musicoverlay.ui.Widget;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.input.KeyEvent;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.network.chat.Component;

import java.util.ArrayList;
import java.util.List;

/** Base commune : fond assombri, animation d'ouverture, transmission des événements souris aux widgets. */
abstract class ModScreen extends Screen {
    protected final Screen parent;
    protected final List<Widget> widgets = new ArrayList<>();
    private final Anim open = new Anim();
    protected int px, py, pw, ph;

    protected ModScreen(Component title, Screen parent) {
        super(title);
        this.parent = parent;
    }

    /** Positionne le panneau centré ; à appeler au début de init(). */
    protected void layoutPanel(int wantW, int wantH) {
        pw = Math.min(wantW, width - 16);
        ph = Math.min(wantH, height - 16);
        px = (width - pw) / 2;
        py = (height - ph) / 2;
        widgets.clear();
    }

    /** Opacité du voile sombre derrière l'écran (0 = aucun). */
    protected float dim() { return 0.55f; }

    /** Petite animation de zoom à l'ouverture. */
    protected boolean zoomIn() { return true; }

    /** Dessine le contenu (déjà dans le repère animé). */
    protected abstract void draw(GuiGraphics g, int mx, int my);

    @Override
    public void render(GuiGraphics g, int mx, int my, float partialTick) {
        boolean anim = ConfigManager.get().animations;
        Theme.apply(ConfigManager.get()); // couleurs du preset choisi, identiques à l'overlay
        float t = open.update(1f, 11f, !anim);
        if (dim() > 0f) g.fill(0, 0, width, height, Ui.a(0xFF000000, dim() * t));
        g.pose().pushMatrix();
        float sc = zoomIn() ? 0.94f + 0.06f * t : 1f;
        g.pose().translate(width / 2f, height / 2f);
        g.pose().scale(sc, sc);
        g.pose().translate(-width / 2f, -height / 2f);
        draw(g, mx, my);
        for (Widget w : widgets) {
            if (w.visible && w.tooltip() != null && w.in(mx, my)) g.setTooltipForNextFrame(font, w.tooltip(), mx, my);
        }
        g.pose().popMatrix();
    }

    protected void renderWidgets(GuiGraphics g, int mx, int my) {
        for (Widget w : widgets) if (w.visible) w.render(g, font, mx, my);
    }

    @Override
    public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
        if (event.button() == 0) {
            for (Widget w : widgets) if (w.in(event.x(), event.y()) && w.click(event.x(), event.y())) return true;
            if (clickContent(event.x(), event.y())) return true;
        }
        return super.mouseClicked(event, doubleClick);
    }

    /** Clics sur le contenu non-widget (lignes de listes…). */
    protected boolean clickContent(double mx, double my) { return false; }

    @Override
    public boolean mouseDragged(MouseButtonEvent event, double dx, double dy) {
        for (Widget w : widgets) w.drag(event.x(), event.y());
        return super.mouseDragged(event, dx, dy);
    }

    @Override
    public boolean mouseReleased(MouseButtonEvent event) {
        for (Widget w : widgets) w.release();
        return super.mouseReleased(event);
    }

    @Override
    public boolean keyPressed(KeyEvent event) {
        return super.keyPressed(event);
    }

    @Override public boolean isPauseScreen() { return false; }

    @Override public void onClose() { minecraft.setScreen(parent); }

    @Override public void removed() { ConfigManager.save(); }
}
