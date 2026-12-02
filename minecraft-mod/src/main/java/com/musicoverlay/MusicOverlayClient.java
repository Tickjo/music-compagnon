package com.musicoverlay;

import com.musicoverlay.config.ConfigManager;
import com.musicoverlay.core.MusicManager;
import com.musicoverlay.hud.Overlay;
import com.musicoverlay.input.ModKeyBindings;
import com.musicoverlay.screens.MusicScreen;
import com.musicoverlay.screens.OverlayMoveScreen;
import com.musicoverlay.screens.PlaylistScreen;
import com.musicoverlay.screens.SettingsScreen;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientLifecycleEvents;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.rendering.v1.hud.HudElementRegistry;
import net.fabricmc.fabric.api.client.screen.v1.ScreenEvents;
import net.fabricmc.fabric.api.client.screen.v1.ScreenMouseEvents;
import net.minecraft.resources.Identifier;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class MusicOverlayClient implements ClientModInitializer {
    public static final String MOD_ID = "musicoverlay";
    public static final Logger LOGGER = LoggerFactory.getLogger("MusicOverlay");

    @Override
    public void onInitializeClient() {
        ConfigManager.load();
        com.musicoverlay.ui.Theme.apply(ConfigManager.get());
        ModKeyBindings.all(); // force l'enregistrement des raccourcis

        // Overlay HUD
        HudElementRegistry.addLast(Identifier.fromNamespaceAndPath(MOD_ID, "overlay"), (graphics, tickCounter) -> {
            try {
                Overlay.get().render(graphics, tickCounter);
            } catch (Exception e) { // un bug d'affichage ne doit jamais faire planter le jeu
                LOGGER.error("Erreur d'affichage de l'overlay", e);
            }
        });

        // Clics sur l'overlay quand un écran est ouvert (chat, inventaire, pause…) + survol
        ScreenEvents.AFTER_INIT.register((client, screen, w, h) -> {
            if (screen instanceof MusicScreen || screen instanceof PlaylistScreen || screen instanceof SettingsScreen || screen instanceof OverlayMoveScreen) return;
            ScreenMouseEvents.allowMouseClick(screen).register((s, event) -> !Overlay.get().handleClick(event.x(), event.y(), event.button()));
            ScreenEvents.afterRender(screen).register((s, graphics, mouseX, mouseY, delta) -> {
                Overlay.get().setMouse(mouseX, mouseY);
                // Hors partie (écran titre, options, multijoueur…) le HUD n'est pas dessiné par Minecraft : on dessine l'overlay ici,
                // par-dessus l'écran. En partie, le HUD s'en charge déjà (pas de double affichage).
                if (client.level == null && ConfigManager.get().showInMenus) {
                    try {
                        Overlay.get().render(graphics);
                    } catch (Exception e) {
                        LOGGER.error("Erreur d'affichage de l'overlay (menus)", e);
                    }
                }
            });
        });

        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            try {
                MusicManager.get().tick();
                ModKeyBindings.tick(client);
            } catch (Exception e) {
                LOGGER.error("Erreur Music Overlay (tick)", e);
            }
        });

        ClientLifecycleEvents.CLIENT_STOPPING.register(client -> {
            ConfigManager.save();
            MusicManager.get().shutdown();
        });
        LOGGER.info("Music Overlay initialisé (Deezer via Brave).");
    }
}
