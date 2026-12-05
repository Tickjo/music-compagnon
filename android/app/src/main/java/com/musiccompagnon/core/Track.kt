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
)

/** Applications de musique reconnues → identifiant de plateforme de Music Compagnon (PC). */
object Providers {
    private val byPackage = mapOf(
        "deezer.android.app" to "deezer",
        "com.spotify.music" to "spotify",
    )

    val packages: Set<String> get() = byPackage.keys

    fun forPackage(pkg: String): String? = byPackage[pkg]
}

/** Choisit ce qu'on envoie au PC : ce qui joue en premier, sinon ce qui est en pause ; rien sans titre. */
object Selector {
    fun pick(candidates: List<Track>): Track? {
        val usable = candidates.filter { it.title.isNotBlank() }
        return usable.firstOrNull { it.playing } ?: usable.firstOrNull()
    }
}
