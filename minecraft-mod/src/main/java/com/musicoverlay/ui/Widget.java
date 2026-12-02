package com.musicoverlay.ui;

import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.network.chat.Component;

/** Widget minimal en mode immédiat, utilisé par les écrans du mod (style cohérent avec l'overlay). */
public abstract class Widget {
    public int x, y, w, h;
    public boolean visible = true;
    protected final Anim hover = new Anim();

    public Widget bounds(int x, int y, int w, int h) {
        this.x = x; this.y = y; this.w = w; this.h = h;
        return this;
    }

    public boolean in(double mx, double my) { return visible && Ui.in(mx, my, x, y, w, h); }

    public abstract void render(GuiGraphics g, Font font, int mx, int my);

    /** @return true si le clic a été utilisé */
    public boolean click(double mx, double my) { return false; }

    public void drag(double mx, double my) {}

    public void release() {}

    public Component tooltip() { return null; }
}
