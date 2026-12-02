package com.musicoverlay.core;

import java.util.List;
import java.util.concurrent.CompletableFuture;

/**
 * Interface commune des services musicaux (Deezer aujourd'hui ; Spotify pourra l'implémenter plus tard).
 * Toutes les méthodes sont non bloquantes et utilisables depuis le thread principal de Minecraft.
 */
public interface MusicProvider {
    String id();

    void start();

    void stop();

    /** Force une nouvelle tentative de connexion (ex. après changement de port ou de jeton). */
    void reconnect();

    ConnectionStatus status();

    /** Dernier état connu, ou null si aucune lecture n'est détectée. */
    MusicState state();

    /** Dernière erreur de commande (code), ou null ; effacée automatiquement après quelques secondes. */
    String lastError();

    void play();

    void pause();

    void toggle();

    void next();

    void previous();

    void seek(double seconds);

    /** @param volume 0..1 ; sans effet si {@link MusicState#canVolume()} est faux */
    void setVolume(double volume);

    /**
     * Ligne de paroles à afficher à cette position (secondes) : null = pas de paroles synchronisées pour ce morceau,
     * "" = passage instrumental ou avant la première ligne.
     */
    default String lyricAt(double positionSec) { return null; }

    boolean supportsPlaylists();

    CompletableFuture<List<PlaylistInfo>> playlists();

    CompletableFuture<List<TrackInfo>> tracks(String playlistId);

    void playTrack(String trackId);

    /** Lance une playlist, éventuellement à partir d'un titre précis (trackId peut être null). */
    void playPlaylist(String playlistId, String trackId);

    /** Lance une playlist en lecture aléatoire (départ et suite tirés au hasard). */
    void shufflePlaylist(String playlistId);
}
