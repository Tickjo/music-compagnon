package com.musiccompagnon.app

import android.content.Context
import com.musiccompagnon.core.LineTemplates
import com.musiccompagnon.core.Template

/** Réglages de l'application, tous gardés sur le téléphone. */
class Prefs(context: Context) {
    private val sp = context.applicationContext.getSharedPreferences("settings", Context.MODE_PRIVATE)

    /** Identifiant de l'application Discord du lecteur (intégré à l'APK) ; vide = pas de statut Discord pour ce lecteur. */
    fun discordId(provider: String): Long? = when (provider) {
        "deezer" -> BuildConfig.DISCORD_DEEZER_ID
        "spotify" -> BuildConfig.DISCORD_SPOTIFY_ID
        else -> ""
    }.toLongOrNull()?.takeIf { it != 0L }

    // Activé d'office dès qu'un identifiant est intégré : l'ami n'a qu'à autoriser l'accès aux notifications.
    var discordEnabled: Boolean
        get() = sp.getBoolean("discord_enabled", true)
        set(v) = sp.edit().putBoolean("discord_enabled", v).apply()

    /** Lignes du statut Discord (variables {title} {artist} {album} {service} {lyric}). */
    var lines: LineTemplates
        get() = LineTemplates(
            sp.getString("line_details", null) ?: Template.DEFAULT_DETAILS,
            sp.getString("line_state", null) ?: Template.DEFAULT_STATE,
            sp.getString("line_tooltip", null) ?: Template.DEFAULT_TOOLTIP,
        )
        set(v) = sp.edit()
            .putString("line_details", v.details.take(Template.MAX_LEN))
            .putString("line_state", v.state.take(Template.MAX_LEN))
            .putString("line_tooltip", v.tooltip.take(Template.MAX_LEN))
            .apply()
}
