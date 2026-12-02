package com.musicoverlay.core;

/** Instantané immuable de la lecture. La position est interpolée localement entre deux mises à jour. */
public record MusicState(
        String service,
        String title,
        String artist,
        String album,
        String coverUrl,
        boolean playing,
        double positionSec,
        double durationSec,
        double volume,       // 0..1, valide seulement si canVolume
        boolean canVolume,
        boolean canSeek,
        String diag,         // sources utilisées par l'extension (affiché dans Paramètres > Deezer)
        long receivedAtMs) {

    public boolean hasTrack() {
        return title != null && !title.isBlank();
    }

    /** Position estimée à l'instant donné (avance seulement en lecture, bornée par la durée). */
    public double positionAt(long nowMs) {
        double p = positionSec;
        if (playing) p += Math.max(0, nowMs - receivedAtMs) / 1000.0;
        return durationSec > 0 ? Math.min(p, durationSec) : p;
    }

    public double progressAt(long nowMs) {
        return durationSec > 0 ? Math.max(0, Math.min(1, positionAt(nowMs) / durationSec)) : 0;
    }

    /** Clé identifiant le morceau (pour détecter un changement de piste). */
    public String trackKey() {
        return hasTrack() ? title + "\u0000" + artist : "";
    }
}
