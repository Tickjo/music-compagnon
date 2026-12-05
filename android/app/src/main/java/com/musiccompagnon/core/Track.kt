package com.musiccompagnon.core

/** Ce qui joue sur le téléphone, indépendamment d'Android (testable sur un simple JVM). */
data class Track(
    val provider: String,
    val title: String,
    val artist: String?,
    val album: String?,
    val cover: String?,
    val playing: Boolean,
    val positionMs: Long,
    val durationMs: Long,
) {
    /** Même morceau (changement de morceau ≠ simple lecture/pause) ? */
    fun sameSong(o: Track?): Boolean = o != null && provider == o.provider && title == o.title && artist == o.artist
}

/** Applications de musique reconnues. */
object Providers {
    /** Deezer existe en plusieurs variantes (deezer.android.app, deezer.android.app.hq…) : on reconnaît le préfixe. */
    fun forPackage(pkg: String): String? = when {
        pkg == "deezer.android.app" || pkg.startsWith("deezer.android.app.") -> "deezer"
        pkg == "com.spotify.music" || pkg == "com.spotify.lite" -> "spotify"
        else -> null
    }

    fun label(provider: String): String = when (provider) {
        "deezer" -> "Deezer"
        "spotify" -> "Spotify"
        else -> provider
    }
}

/** Choisit le morceau suivi : ce qui joue en premier, sinon ce qui est en pause ; rien sans titre. */
object Selector {
    fun pick(candidates: List<Track>): Track? {
        val usable = candidates.filter { it.title.isNotBlank() }
        return usable.firstOrNull { it.playing } ?: usable.firstOrNull()
    }
}
