package com.musicoverlay.ui;

import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GuiGraphics;
import net.minecraft.network.chat.Component;

import java.util.function.BooleanSupplier;
import java.util.function.Consumer;
import java.util.function.DoubleConsumer;
import java.util.function.DoubleFunction;
import java.util.function.DoubleSupplier;
import java.util.function.Supplier;

/** Boutons, interrupteurs, curseurs et sélecteurs au style du mod. */
public final class Widgets {
    private Widgets() {}

    /** Bouton rond à icône (l'icône peut changer : lecture ↔ pause). */
    public static final class IconButton extends Widget {
        private final Supplier<Icon> icon;
        private final Runnable action;
        private final Supplier<Component> tip;
        private final boolean primary;
        private final int iconSize;

        public IconButton(Supplier<Icon> icon, int iconSize, boolean primary, Runnable action, Supplier<Component> tip) {
            this.icon = icon; this.iconSize = iconSize; this.primary = primary; this.action = action; this.tip = tip;
        }

        @Override
        public void render(GuiGraphics g, Font font, int mx, int my) {
            float hv = hover.update(in(mx, my) ? 1f : 0f, 14f, false);
            int bg = primary ? Ui.lerp(Ui.ACCENT, Ui.ACCENT_HI, hv) : Ui.lerp(0x00FFFFFF, 0x30FFFFFF, hv);
            if (primary || hv > 0.01f) Ui.rrect(g, x, y, w, h, Math.min(w, h) / 2, bg);
            int fg = primary ? Ui.ON_ACCENT : Ui.lerp(Ui.MUTED, Ui.TEXT, hv);
            icon.get().draw(g, x + w / 2, y + h / 2, iconSize, fg);
        }

        @Override
        public boolean click(double mx, double my) {
            if (!in(mx, my)) return false;
            action.run();
            return true;
        }

        @Override public Component tooltip() { return tip == null ? null : tip.get(); }
    }

    /** Bouton rectangulaire arrondi avec texte. */
    public static final class TextButton extends Widget {
        private final Supplier<Component> label;
        private final Runnable action;
        private final boolean primary;
        private final java.util.function.BooleanSupplier enabled;

        public TextButton(Supplier<Component> label, boolean primary, Runnable action) {
            this(label, primary, action, () -> true);
        }

        /** Variante désactivable : grisée et sans effet tant que {@code enabled} renvoie faux. */
        public TextButton(Supplier<Component> label, boolean primary, Runnable action, java.util.function.BooleanSupplier enabled) {
            this.label = label; this.primary = primary; this.action = action; this.enabled = enabled;
        }

        @Override
        public void render(GuiGraphics g, Font font, int mx, int my) {
            boolean on = enabled.getAsBoolean();
            float hv = hover.update(on && in(mx, my) ? 1f : 0f, 14f, false);
            int bg = primary ? Ui.lerp(Ui.ACCENT, Ui.ACCENT_HI, hv) : Ui.lerp(Ui.PANEL_HI, 0xFF34344A, hv);
            Ui.rrect(g, x, y, w, h, 4, on ? bg : Ui.PANEL_HI);
            String s = Ui.fit(font, label.get().getString(), w - 8);
            Ui.textCentered(g, font, s, x + w / 2, y + (h - 8) / 2, !on ? Ui.MUTED : primary ? Ui.ON_ACCENT : Ui.TEXT);
        }

        @Override
        public boolean click(double mx, double my) {
            if (!in(mx, my)) return false;
            if (enabled.getAsBoolean()) action.run();
            return true;
        }
    }

    /** Interrupteur avec libellé ; le bouton coulisse en douceur. */
    public static final class Toggle extends Widget {
        private final Supplier<Component> label;
        private final BooleanSupplier get;
        private final Consumer<Boolean> set;
        private final Anim knob = new Anim();

        public Toggle(Supplier<Component> label, BooleanSupplier get, Consumer<Boolean> set) {
            this.label = label; this.get = get; this.set = set;
            knob.v = get.getAsBoolean() ? 1f : 0f;
        }

        @Override
        public void render(GuiGraphics g, Font font, int mx, int my) {
            float hv = hover.update(in(mx, my) ? 1f : 0f, 14f, false);
            if (hv > 0.01f) Ui.rrect(g, x, y, w, h, 4, Ui.a(0x20FFFFFF, hv));
            Ui.text(g, font, Ui.fit(font, label.get().getString(), w - 48), x + 6, y + (h - 8) / 2, Ui.TEXT);
            boolean on = get.getAsBoolean();
            float k = knob.update(on ? 1f : 0f, 16f, false);
            int sw = 24, sh = 12, sx = x + w - sw - 6, sy = y + (h - sh) / 2;
            Ui.rrect(g, sx, sy, sw, sh, sh / 2, Ui.lerp(Ui.TRACK, Ui.ACCENT, k));
            int kd = sh - 4;
            Ui.rrect(g, sx + 2 + Math.round((sw - kd - 4) * k), sy + 2, kd, kd, kd / 2, 0xFFFFFFFF);
        }

        @Override
        public boolean click(double mx, double my) {
            if (!in(mx, my)) return false;
            set.accept(!get.getAsBoolean());
            return true;
        }
    }

    /** Curseur horizontal avec libellé et valeur formatée (réglages numériques). */
    public static final class ValueSlider extends Widget {
        private final Supplier<Component> label;
        private final DoubleSupplier get;
        private final DoubleConsumer set;
        private final double min, max;
        private final DoubleFunction<String> fmt;
        private boolean dragging;

        public ValueSlider(Supplier<Component> label, DoubleSupplier get, DoubleConsumer set, double min, double max, DoubleFunction<String> fmt) {
            this.label = label; this.get = get; this.set = set; this.min = min; this.max = max; this.fmt = fmt;
        }

        private int barX() { return x + w / 2; }

        private int barW() { return w / 2 - 54; }

        private void apply(double mx) {
            double f = Math.max(0, Math.min(1, (mx - barX()) / barW()));
            set.accept(min + (max - min) * f);
        }

        @Override
        public void render(GuiGraphics g, Font font, int mx, int my) {
            float hv = hover.update(in(mx, my) || dragging ? 1f : 0f, 14f, false);
            if (hv > 0.01f) Ui.rrect(g, x, y, w, h, 4, Ui.a(0x20FFFFFF, hv));
            Ui.text(g, font, Ui.fit(font, label.get().getString(), w / 2 - 12), x + 6, y + (h - 8) / 2, Ui.TEXT);
            double v = get.getAsDouble();
            Ui.bar(g, barX(), y + h / 2 - 2, barW(), 4, (float) ((v - min) / (max - min)), Ui.TRACK, Ui.ACCENT, hv, 1f);
            Ui.text(g, font, fmt.apply(v), barX() + barW() + 8, y + (h - 8) / 2, Ui.MUTED);
        }

        @Override
        public boolean click(double mx, double my) {
            if (!in(mx, my)) return false;
            dragging = true;
            apply(mx);
            return true;
        }

        @Override public void drag(double mx, double my) { if (dragging) apply(mx); }

        @Override public void release() { dragging = false; }
    }

    /** Sélecteur : un clic passe à la valeur suivante. */
    public static final class Cycle extends Widget {
        private final Supplier<Component> label;
        private final Supplier<String> value;
        private final Runnable next;

        public Cycle(Supplier<Component> label, Supplier<String> value, Runnable next) {
            this.label = label; this.value = value; this.next = next;
        }

        @Override
        public void render(GuiGraphics g, Font font, int mx, int my) {
            float hv = hover.update(in(mx, my) ? 1f : 0f, 14f, false);
            if (hv > 0.01f) Ui.rrect(g, x, y, w, h, 4, Ui.a(0x20FFFFFF, hv));
            Ui.text(g, font, Ui.fit(font, label.get().getString(), w / 2 - 12), x + 6, y + (h - 8) / 2, Ui.TEXT);
            int pw = w / 2 - 12, px = x + w - pw - 6;
            Ui.rrect(g, px, y + 3, pw, h - 6, 4, Ui.lerp(Ui.PANEL_HI, 0xFF34344A, hv));
            Ui.textCentered(g, font, Ui.fit(font, value.get(), pw - 8), px + pw / 2, y + (h - 8) / 2, Ui.TEXT);
        }

        @Override
        public boolean click(double mx, double my) {
            if (!in(mx, my)) return false;
            next.run();
            return true;
        }
    }

    /**
     * Curseur fin (progression, volume). Les modifications sont envoyées pendant le glissement,
     * ou seulement au relâchement si {@code commitOnRelease} (évite de saturer Deezer de « seek »).
     */
    public static final class BarSlider extends Widget {
        private final DoubleSupplier frac;
        private final DoubleConsumer onSet;
        private final BooleanSupplier enabled;
        private final boolean commitOnRelease;
        private boolean dragging;
        private double dragFrac;

        public BarSlider(DoubleSupplier frac, DoubleConsumer onSet, BooleanSupplier enabled, boolean commitOnRelease) {
            this.frac = frac; this.onSet = onSet; this.enabled = enabled; this.commitOnRelease = commitOnRelease;
        }

        private double fromMouse(double mx) { return Math.max(0, Math.min(1, (mx - x) / (double) w)); }

        @Override
        public void render(GuiGraphics g, Font font, int mx, int my) {
            boolean en = enabled.getAsBoolean();
            float hv = hover.update((in(mx, my) || dragging) && en ? 1f : 0f, 14f, false);
            double f = dragging ? dragFrac : frac.getAsDouble();
            Ui.bar(g, x, y + h / 2 - 2, w, 4, (float) f, Ui.TRACK, en ? Ui.ACCENT : Ui.MUTED, en ? hv : 0f, en ? 1f : 0.6f);
        }

        @Override
        public boolean click(double mx, double my) {
            if (!in(mx, my) || !enabled.getAsBoolean()) return false;
            dragging = true;
            dragFrac = fromMouse(mx);
            if (!commitOnRelease) onSet.accept(dragFrac);
            return true;
        }

        @Override
        public void drag(double mx, double my) {
            if (!dragging) return;
            dragFrac = fromMouse(mx);
            if (!commitOnRelease) onSet.accept(dragFrac);
        }

        @Override
        public void release() {
            if (dragging && commitOnRelease) onSet.accept(dragFrac);
            dragging = false;
        }
    }
}
