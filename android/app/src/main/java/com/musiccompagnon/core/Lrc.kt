package com.musiccompagnon.core

data class LrcLine(val timeMs: Long, val text: String)

/** Paroles synchronisées au format LRC (« [mm:ss.xx] texte »), telles que renvoyées par LRCLIB. */
object Lrc {
    private val stamp = Regex("""\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?]""")

    fun parse(text: String?): List<LrcLine> {
        if (text.isNullOrBlank()) return emptyList()
        val out = ArrayList<LrcLine>()
        for (raw in text.lineSequence()) {
            val stamps = stamp.findAll(raw).toList()
            if (stamps.isEmpty()) continue
            val lyric = raw.substring(stamps.last().range.last + 1).trim()
            for (m in stamps) {
                val min = m.groupValues[1].toLong()
                val sec = m.groupValues[2].toLong()
                val frac = m.groupValues[3]
                val ms = when (frac.length) {
                    0 -> 0L
                    1 -> frac.toLong() * 100
                    2 -> frac.toLong() * 10
                    else -> frac.take(3).toLong()
                }
                out += LrcLine(min * 60_000 + sec * 1_000 + ms, lyric)
            }
        }
        return out.sortedBy { it.timeMs }
    }

    /** Indice de la ligne chantée à [positionMs] (la dernière dont l'heure est passée), -1 avant la première. */
    fun indexAt(lines: List<LrcLine>, positionMs: Long): Int {
        var lo = 0
        var hi = lines.size - 1
        var found = -1
        while (lo <= hi) {
            val mid = (lo + hi) ushr 1
            if (lines[mid].timeMs <= positionMs) { found = mid; lo = mid + 1 } else hi = mid - 1
        }
        return found
    }

    private enum class Script { LATIN, CJK, HANGUL, CYRILLIC, GREEK, ARABIC, HEBREW, THAI, DEVANAGARI }

    private fun scriptOf(c: Char): Script? {
        if (!c.isLetter()) return null
        return when (c.code) {
            in 0x3040..0x30FF, in 0x3400..0x4DBF, in 0x4E00..0x9FFF, in 0xFF66..0xFF9F -> Script.CJK
            in 0xAC00..0xD7AF, in 0x1100..0x11FF, in 0x3130..0x318F -> Script.HANGUL
            in 0x400..0x52F -> Script.CYRILLIC
            in 0x370..0x3FF -> Script.GREEK
            in 0x600..0x6FF, in 0x750..0x77F -> Script.ARABIC
            in 0x590..0x5FF -> Script.HEBREW
            in 0xE00..0xE7F -> Script.THAI
            in 0x900..0x97F -> Script.DEVANAGARI
            else -> Script.LATIN
        }
    }

    /**
     * Choisit les paroles parmi les candidats de LRCLIB (par ordre de préférence). LRCLIB contient aussi des TRADUCTIONS publiées
     * sous le même titre (un morceau japonais « en russe ») : on écarte celles dont l'écriture dominante n'apparaît ni dans le
     * titre, ni dans l'artiste, ni dans l'album, sauf latin, japonais/chinois et coréen (un artiste japonais a souvent un titre latin).
     */
    fun pick(candidates: List<String>, meta: String): String? = candidates.firstOrNull { c ->
        val n = IntArray(Script.values().size)
        c.forEach { ch -> scriptOf(ch)?.let { n[it.ordinal]++ } }
        val best = n.indices.maxByOrNull { n[it] }?.takeIf { n[it] > 0 }?.let { Script.values()[it] }
        when (best) {
            null, Script.LATIN, Script.CJK, Script.HANGUL -> true
            else -> meta.any { scriptOf(it) == best }
        }
    }
}
