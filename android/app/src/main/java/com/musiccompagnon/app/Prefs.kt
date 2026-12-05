package com.musiccompagnon.app

import android.content.Context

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

    var overlayEnabled: Boolean
        get() = sp.getBoolean("overlay_enabled", false)
        set(v) = sp.edit().putBoolean("overlay_enabled", v).apply()

    var overlayX: Int
        get() = sp.getInt("overlay_x", 24)
        set(v) = sp.edit().putInt("overlay_x", v).apply()

    var overlayY: Int
        get() = sp.getInt("overlay_y", 200)
        set(v) = sp.edit().putInt("overlay_y", v).apply()
}
