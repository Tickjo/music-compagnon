package com.musiccompagnon.core

/** Mini écrivain JSON (l'API org.json d'Android n'existe pas dans les tests JVM). */
object Json {
    fun quote(s: String): String {
        val sb = StringBuilder("\"")
        for (c in s) {
            when {
                c == '"' -> sb.append("\\\"")
                c == '\\' -> sb.append("\\\\")
                c == '\n' -> sb.append("\\n")
                c == '\r' -> sb.append("\\r")
                c == '\t' -> sb.append("\\t")
                c < ' ' || c == '\u2028' || c == '\u2029' -> sb.append(String.format("\\u%04x", c.code))
                else -> sb.append(c)
            }
        }
        return sb.append('"').toString()
    }

    fun value(v: Any?): String = when (v) {
        null -> "null"
        is String -> quote(v)
        is Boolean -> v.toString()
        is Int, is Long -> v.toString()
        is Double -> if (v.isNaN() || v.isInfinite()) "0" else v.toString()
        else -> throw IllegalArgumentException("type JSON non pris en charge : ${v::class}")
    }

    fun obj(vararg pairs: Pair<String, Any?>): String =
        pairs.joinToString(",", "{", "}") { (k, v) -> quote(k) + ":" + value(v) }
}

/** Ce que le PC attend sur `POST /phone/state`. */
object Payload {
    private const val MAX = 200

    private fun clip(s: String?): String? = s?.trim()?.take(MAX)?.takeIf { it.isNotEmpty() }

    fun state(t: Track): String = Json.obj(
        "provider" to t.provider,
        "title" to clip(t.title).orEmpty(),
        "artist" to clip(t.artist),
        "album" to clip(t.album),
        // le PC n'accepte que des pochettes https de ses sites de confiance ; on n'envoie rien d'autre
        "cover" to t.cover?.takeIf { it.startsWith("https://") && it.length <= 512 },
        "playing" to t.playing,
        "position" to (t.positionMs.coerceAtLeast(0) / 1000.0),
        "duration" to (t.durationMs.coerceAtLeast(0) / 1000.0),
    )

    /** Plus rien ne joue pour cette plateforme. */
    fun cleared(provider: String): String = Json.obj("provider" to provider, "title" to "")
}
