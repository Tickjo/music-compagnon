package com.musiccompagnon.core

import java.text.Normalizer

/** Nettoyage des titres et artistes pour retrouver une pochette quand la recherche exacte échoue. */
object Titles {
    private val brackets = Regex("\\s*[(\\[][^)\\]]*[)\\]]")
    private val dashSuffix = Regex("\\s+[-–—]\\s+.*$")
    private val feat = Regex("\\s+(feat\\.?|ft\\.?|featuring|avec|with)\\s+.*$", RegexOption.IGNORE_CASE)
    private val artistSplit = Regex("\\s*(,|&|;|\\bfeat\\.?\\b|\\bft\\.?\\b)\\s*", RegexOption.IGNORE_CASE)

    /** « Titre (feat. X) - Remastered 2011 » → « Titre ». Retourne l'original si le nettoyage viderait le titre. */
    fun clean(title: String): String {
        val c = title.replace(brackets, "").replace(dashSuffix, "").replace(feat, "").replace(Regex("\\s{2,}"), " ").trim()
        return c.ifBlank { title.trim() }
    }

    /** « Artiste A, Artiste B » → « Artiste A ». */
    fun firstArtist(artist: String?): String =
        artist?.split(artistSplit)?.firstOrNull { it.isNotBlank() }?.trim().orEmpty()

    /** Minuscules, sans accents ni ponctuation : pour comparer deux noms. */
    fun norm(s: String): String =
        Normalizer.normalize(s, Normalizer.Form.NFD).replace(Regex("\\p{M}+"), "").lowercase().filter { it.isLetterOrDigit() }

    /** Deux noms d'artistes désignent-ils (probablement) le même ? L'un contient l'autre, accents et casse ignorés. */
    fun sameArtist(a: String, b: String): Boolean {
        val x = norm(a); val y = norm(b)
        return x.isNotEmpty() && y.isNotEmpty() && (x == y || x in y || y in x)
    }
}
