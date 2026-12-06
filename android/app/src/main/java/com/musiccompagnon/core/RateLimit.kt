package com.musiccompagnon.core

/**
 * Cadence des mises à jour du statut Discord (≈ 5 par fenêtre de 20 s). Avec les paroles en direct, on laisse partir
 * les envois en rafale (au plus un par 1,2 s) au lieu d'imposer 4 s entre chacun, ce qui faisait sauter des lignes.
 */
object RateLimit {
    const val MIN_GAP_MS = 4_000L
    const val LYRIC_MIN_GAP_MS = 1_200L
    const val BURST = 5
    const val WINDOW_MS = 20_250L

    /** Date (même horloge que [sends]) à partir de laquelle un envoi est permis. [sends] : envois récents, du plus ancien au plus récent. */
    fun nextAllowed(sends: List<Long>, lyricMode: Boolean): Long {
        val last = sends.lastOrNull() ?: return Long.MIN_VALUE
        if (!lyricMode) return last + MIN_GAP_MS
        var t = last + LYRIC_MIN_GAP_MS
        if (sends.size >= BURST) t = maxOf(t, sends[sends.size - BURST] + WINDOW_MS)
        return t
    }
}
