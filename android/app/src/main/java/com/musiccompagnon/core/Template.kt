package com.musiccompagnon.core

/** Ce que l'utilisateur choisit d'afficher sur chaque ligne du statut Discord. Mêmes règles que la version PC. */
data class LineTemplates(
    val details: String = Template.DEFAULT_DETAILS,
    val state: String = Template.DEFAULT_STATE,
    val tooltip: String = Template.DEFAULT_TOOLTIP,
) {
    /** Vrai si une des lignes affiche les paroles en direct (il faut alors rafraîchir à chaque changement de ligne). */
    fun usesLyric(): Boolean = listOf(details, state, tooltip).any { Template.hasLyric(it) }
}

object Template {
    const val DEFAULT_DETAILS = "{title}"
    const val DEFAULT_STATE = "{artist}"
    const val DEFAULT_TOOLTIP = "{album}"
    const val MAX_LEN = 200

    /** Variables proposées à l'utilisateur. */
    val TOKENS = listOf("title", "artist", "album", "service", "lyric")

    private val token = Regex("\\{(title|artist|album|service|lyric)\\}", RegexOption.IGNORE_CASE)
    private val edgeSeparators = Regex("^[\\s\\-–—·|•:/,]+|[\\s\\-–—·|•:/,]+$")

    fun hasLyric(t: String): Boolean = token.findAll(t).any { it.groupValues[1].equals("lyric", true) }

    /**
     * Remplace les variables. Si la ligne contient {lyric} et qu'il n'y a pas (encore) de parole, les séparateurs
     * orphelins en bord de ligne (« — », « · »…) sont retirés pour ne pas laisser « Titre — ».
     */
    fun render(template: String, values: Map<String, String>): String {
        var out = token.replace(template.take(MAX_LEN)) { m -> values[m.groupValues[1].lowercase()].orEmpty().trim() }
        if (hasLyric(template) && values["lyric"].isNullOrBlank()) out = edgeSeparators.replace(out, "")
        return out.replace(Regex("\\s{2,}"), " ").trim()
    }
}
