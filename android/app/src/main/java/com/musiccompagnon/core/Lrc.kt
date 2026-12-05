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
}
