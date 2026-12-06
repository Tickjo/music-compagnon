package com.musiccompagnon.core

/** Ce qu'on affiche sur le profil Discord. */
data class PresenceModel(
    val details: String,
    val state: String,
    val largeImage: String?,
    val largeText: String?,
    /** Millisecondes depuis l'epoch ; permettent à Discord d'afficher la barre de progression. */
    val startMs: Long,
    val endMs: Long?,
)

object PresenceMapper {
    /** Discord exige 2 à 128 caractères pour les champs texte. */
    fun clip(s: String): String {
        val t = s.trim()
        return when {
            t.length > 128 -> t.take(127) + "…"
            t.length < 2 -> t.padEnd(2, ' ')
            else -> t
        }
    }

    /** Rien (null) tant que la musique est en pause : le statut disparaît, comme sur la version PC. */
    fun map(
        track: Track?, cover: String?, nowMs: Long,
        lines: LineTemplates = LineTemplates(), lyric: String = "",
    ): PresenceModel? {
        if (track == null || !track.playing || track.title.isBlank()) return null
        val start = nowMs - track.positionMs.coerceAtLeast(0)
        val end = if (track.durationMs > 0) start + track.durationMs else null
        // Discord n'affiche que des liens https pour les images externes.
        val image = cover?.takeIf { it.startsWith("https://") && it.length <= 300 }
        val service = Providers.label(track.provider)
        val values = mapOf(
            "title" to track.title,
            "artist" to (track.artist ?: ""),
            "album" to (track.album ?: ""),
            "service" to service,
            "lyric" to lyric,
        )
        // Une ligne vide ne doit jamais rester vide : on retombe sur le comportement d'origine.
        val details = Template.render(lines.details, values).ifBlank { track.title }
        val state = Template.render(lines.state, values).ifBlank { track.artist?.takeIf { it.isNotBlank() } ?: service }
        val tooltip = Template.render(lines.tooltip, values).ifBlank { track.album?.takeIf { it.isNotBlank() } ?: service }
        return PresenceModel(
            details = clip(details),
            state = clip(state),
            largeImage = image,
            largeText = clip(tooltip),
            startMs = start,
            endMs = end,
        )
    }

    /** Faut-il renvoyer la présence ? Oui si le morceau change, si on passe lecture/pause, ou si la position saute (seek). */
    fun needsUpdate(prev: Track?, next: Track?, nowMs: Long, prevAtMs: Long): Boolean {
        if (prev == null || next == null) return prev != next
        if (!prev.sameSong(next) || prev.playing != next.playing) return true
        if (!next.playing) return false
        val expected = prev.positionMs + (nowMs - prevAtMs)
        return kotlin.math.abs(next.positionMs - expected) > 3_000
    }
}
