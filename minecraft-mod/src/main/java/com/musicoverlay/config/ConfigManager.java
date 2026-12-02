package com.musicoverlay.config;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.musicoverlay.MusicOverlayClient;
import net.fabricmc.loader.api.FabricLoader;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;

/** Charge / sauvegarde la configuration. Les erreurs d'E/S sont journalisées, jamais propagées. */
public final class ConfigManager {
    private static final Gson GSON = new GsonBuilder().setPrettyPrinting().create();
    private static Path file;
    private static ModConfig config = new ModConfig();

    private ConfigManager() {}

    public static ModConfig get() {
        return config;
    }

    public static void load() {
        file = FabricLoader.getInstance().getConfigDir().resolve("musicoverlay.json");
        try {
            if (Files.exists(file)) {
                ModConfig loaded = GSON.fromJson(Files.readString(file, StandardCharsets.UTF_8), ModConfig.class);
                if (loaded != null) config = loaded;
            }
        } catch (Exception e) {
            MusicOverlayClient.LOGGER.warn("Configuration illisible, valeurs par défaut utilisées : {}", e.toString());
            config = new ModConfig();
        }
        config.sanitize();
        save();
    }

    public static synchronized void save() {
        if (file == null) return;
        config.sanitize();
        try {
            Path tmp = file.resolveSibling(file.getFileName() + ".tmp");
            Files.writeString(tmp, GSON.toJson(config), StandardCharsets.UTF_8);
            Files.move(tmp, file, StandardCopyOption.REPLACE_EXISTING);
        } catch (IOException e) {
            MusicOverlayClient.LOGGER.warn("Impossible d'enregistrer la configuration : {}", e.toString());
        }
    }
}
