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

    private fun dominant(c: String): Script? {
        val n = IntArray(Script.values().size)
        c.forEach { ch -> scriptOf(ch)?.let { n[it.ordinal]++ } }
        return n.indices.maxByOrNull { n[it] }?.takeIf { n[it] > 0 }?.let { Script.values()[it] }
    }

    private fun isAsian(s: Script?) = s == Script.CJK || s == Script.HANGUL

    private fun scriptFits(c: String, meta: String): Boolean = when (val best = dominant(c)) {
        null, Script.LATIN, Script.CJK, Script.HANGUL -> true
        else -> meta.any { scriptOf(it) == best }
    }

    private const val VOWELS = "aiueoāīūēō"
    private val ONSETS = listOf("sh", "ch", "ts", "ky", "gy", "ny", "hy", "by", "py", "my", "ry")

    /** Un mot est du romaji s'il se découpe entièrement en syllabes japonaises. */
    internal fun isRomajiWord(w: String): Boolean {
        if (w.isEmpty()) return false
        var i = 0
        while (i < w.length) {
            val ch = w[i]
            if (ch in VOWELS) { i++ }
            else if (ch == 'n' && (i + 1 >= w.length || (w[i + 1] !in VOWELS && w[i + 1] != 'y'))) { i++ }
            else {
                if (i + 1 < w.length && w[i + 1] == ch && ch != 'n') i++
                if (w.substring(i, minOf(i + 2, w.length)) in ONSETS) i += 2
                else if (w[i] in "kgsztdnhbpmyrwjf") i++
                else return false
                if (i >= w.length || w[i] !in VOWELS) return false
                i++
            }
        }
        return true
    }

    /** Surtout du romaji (japonais en lettres latines) : au moins 70 % de mots qui se découpent en syllabes japonaises. */
    internal fun looksLikeRomaji(lrc: String): Boolean {
        val text = StringBuilder()
        var inTag = false
        for (ch in lrc) when {
            ch == '[' -> inTag = true
            ch == ']' -> inTag = false
            !inTag -> text.append(ch)
        }
        val words = text.toString().lowercase().split(Regex("[^\\p{L}]+")).filter { it.isNotEmpty() }
        return words.size >= 8 && words.count { isRomajiWord(it) } * 10 >= words.size * 7
    }

    /** Faut-il chercher d'autres versions ? Oui tant qu'on n'a rien, ou seulement du japonais/coréen (un romaji peut exister à côté). */
    fun wantsMore(candidates: List<String>, meta: String): Boolean {
        val p = pick(candidates, meta) ?: return true
        return isAsian(dominant(p))
    }

    /**
     * Choisit les paroles parmi les candidats de LRCLIB (par ordre de préférence). LRCLIB contient aussi des TRADUCTIONS publiées
     * sous le même titre (un morceau japonais « en russe ») : on écarte celles dont l'écriture dominante n'apparaît ni dans le
     * titre, ni dans l'artiste, ni dans l'album, sauf latin, japonais/chinois et coréen (un artiste japonais a souvent un titre latin).
     * Quand le morceau existe en japonais/coréen ET en romaji, le romaji passe en premier.
     */
    fun pick(candidates: List<String>, meta: String): String? {
        val ok = candidates.filter { scriptFits(it, meta) }
        if (ok.any { isAsian(dominant(it)) }) {
            ok.firstOrNull { dominant(it) == Script.LATIN && looksLikeRomaji(it) }?.let { return it }
        }
        return ok.firstOrNull()
    }
}
