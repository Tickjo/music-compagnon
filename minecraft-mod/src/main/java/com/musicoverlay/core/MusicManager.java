package com.musicoverlay.core;

import com.musicoverlay.config.ConfigManager;
import com.musicoverlay.providers.DeezerProvider;

/**
 * Point d'entrée unique pour l'interface et les raccourcis. Choisit le fournisseur actif et suit
 * quelques événements utiles à l'affichage (changement de piste, dernière lecture).
 * Les autres services (Spotify) s'ajouteront en implémentant {@link MusicProvider}.
 */
public final class MusicManager {
    private static final MusicManager INSTANCE = new MusicManager();

    public static MusicManager get() { return INSTANCE; }

    private final DeezerProvider deezer = new DeezerProvider();
    private MusicProvider active = deezer;
    private boolean overlayVisibleToggle = true;
    private String lastTrackKey = "";
    private volatile long trackChangedAtMs;
    private volatile long lastPlayingAtMs;

    private MusicManager() {}

    public MusicProvider provider() { return active; }

    public boolean overlayToggle() { return overlayVisibleToggle; }

    public void toggleOverlay() { overlayVisibleToggle = !overlayVisibleToggle; }

    public long trackChangedAtMs() { return trackChangedAtMs; }

    public long lastPlayingAtMs() { return lastPlayingAtMs; }

    /** Appelé à chaque tick client : démarre / arrête la connexion selon la config, suit la piste. */
    public void tick() {
        boolean wantRunning = ConfigManager.get().enabled && ConfigManager.get().autoConnect;
        if (wantRunning && !deezer.isRunning()) deezer.start();
        else if (!wantRunning && deezer.isRunning() && !ConfigManager.get().enabled) deezer.stop();

        MusicState s = active.state();
        String key = s == null ? "" : s.trackKey();
        if (!key.equals(lastTrackKey)) { lastTrackKey = key; trackChangedAtMs = System.currentTimeMillis(); }
        if (s != null && s.playing()) lastPlayingAtMs = System.currentTimeMillis();
    }

    /** Démarre la connexion à la demande (bouton Reconnecter) même si la connexion auto est désactivée. */
    public void connectNow() {
        if (!ConfigManager.get().enabled) return;
        if (deezer.isRunning()) active.reconnect(); else active.start();
    }

    public boolean usable() { return ConfigManager.get().enabled; }

    public void toggle() { if (usable()) active.toggle(); }

    public void next() { if (usable()) active.next(); }

    public void previous() { if (usable()) active.previous(); }

    public void volumeStep(double delta) {
        if (!usable()) return;
        MusicState s = active.state();
        if (s == null || !s.canVolume()) { active.setVolume(0); return; } // déclenche l'erreur « volume non contrôlable »
        active.setVolume(Math.round((s.volume() + delta) * 100.0) / 100.0);
    }

    public void shutdown() { active.stop(); }
}
