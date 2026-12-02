package com.musicoverlay.input;

import com.mojang.blaze3d.platform.InputConstants;
import com.musicoverlay.config.ConfigManager;
import com.musicoverlay.core.MusicManager;
import com.musicoverlay.screens.MusicScreen;
import net.fabricmc.fabric.api.client.keybinding.v1.KeyBindingHelper;
import net.minecraft.client.KeyMapping;
import net.minecraft.client.Minecraft;
import net.minecraft.resources.Identifier;
import org.lwjgl.glfw.GLFW;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Raccourcis (KeyMapping Fabric, modifiables dans Options > Commandes). Ils ne sont traités que lorsqu'aucun
 * écran n'est ouvert : taper dans le chat, une enclume ou un champ de texte ne les déclenche donc jamais.
 * Valeurs par défaut demandées : O, K, J, L, I, U, P (L et P sont aussi pris par Minecraft : voir README).
 */
public final class ModKeyBindings {
    private static final KeyMapping.Category CATEGORY =
            KeyMapping.Category.register(Identifier.fromNamespaceAndPath("musicoverlay", "main"));

    public static final KeyMapping MENU = reg("menu", GLFW.GLFW_KEY_O);
    public static final KeyMapping TOGGLE = reg("toggle", GLFW.GLFW_KEY_K);
    public static final KeyMapping PREV = reg("prev", GLFW.GLFW_KEY_J);
    public static final KeyMapping NEXT = reg("next", GLFW.GLFW_KEY_L);
    public static final KeyMapping VOLUME_UP = reg("volume_up", GLFW.GLFW_KEY_I);
    public static final KeyMapping VOLUME_DOWN = reg("volume_down", GLFW.GLFW_KEY_U);
    public static final KeyMapping OVERLAY = reg("overlay", GLFW.GLFW_KEY_P);

    private ModKeyBindings() {}

    private static KeyMapping reg(String name, int key) {
        return KeyBindingHelper.registerKeyBinding(new KeyMapping("key.musicoverlay." + name, InputConstants.Type.KEYSYM, key, CATEGORY));
    }

    /** Actions pour l'affichage dans les paramètres (clé de traduction → touche). */
    public static Map<String, KeyMapping> all() {
        Map<String, KeyMapping> m = new LinkedHashMap<>();
        m.put("key.musicoverlay.menu", MENU);
        m.put("key.musicoverlay.toggle", TOGGLE);
        m.put("key.musicoverlay.prev", PREV);
        m.put("key.musicoverlay.next", NEXT);
        m.put("key.musicoverlay.volume_up", VOLUME_UP);
        m.put("key.musicoverlay.volume_down", VOLUME_DOWN);
        m.put("key.musicoverlay.overlay", OVERLAY);
        return m;
    }

    public static boolean isBoundTo(KeyMapping mapping, int keyCode) {
        return KeyBindingHelper.getBoundKeyOf(mapping).getValue() == keyCode;
    }

    /** À appeler à chaque tick client. */
    public static void tick(Minecraft mc) {
        if (mc.screen != null) { // on vide les appuis accumulés pour ne pas les rejouer à la fermeture de l'écran
            while (MENU.consumeClick() || TOGGLE.consumeClick() || PREV.consumeClick() || NEXT.consumeClick()
                    || VOLUME_UP.consumeClick() || VOLUME_DOWN.consumeClick() || OVERLAY.consumeClick()) { /* ignorer */ }
            return;
        }
        if (!ConfigManager.get().enabled) return;
        MusicManager m = MusicManager.get();
        while (MENU.consumeClick()) mc.setScreen(new MusicScreen(null));
        while (TOGGLE.consumeClick()) m.toggle();
        while (PREV.consumeClick()) m.previous();
        while (NEXT.consumeClick()) m.next();
        while (VOLUME_UP.consumeClick()) m.volumeStep(0.05);
        while (VOLUME_DOWN.consumeClick()) m.volumeStep(-0.05);
        while (OVERLAY.consumeClick()) m.toggleOverlay();
    }
}
