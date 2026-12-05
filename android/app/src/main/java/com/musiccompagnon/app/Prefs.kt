package com.musiccompagnon.app

import android.content.Context

/** Réglages de l'application, tous gardés sur le téléphone. */
class Prefs(context: Context) {
    private val sp = context.applicationContext.getSharedPreferences("settings", Context.MODE_PRIVATE)

    /** Identifiant d'application Discord (portail développeur), chiffres uniquement. */
    var discordAppId: String
        get() = (sp.getString("discord_app_id", "") ?: "").ifEmpty { BuildConfig.DISCORD_APP_ID }
        set(v) = sp.edit().putString("discord_app_id", v.filter { it.isDigit() }).apply()

    var discordEnabled: Boolean
        // Activé d'office quand l'identifiant est intégré à l'APK : l'ami n'a qu'à autoriser l'accès aux notifications.
        get() = sp.getBoolean("discord_enabled", BuildConfig.DISCORD_APP_ID.isNotEmpty())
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
