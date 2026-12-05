package com.musiccompagnon.app

import android.content.Context

/** Réglages de l'application : adresse du PC, jeton d'appairage, interrupteur du relais. */
class Prefs(context: Context) {
    private val sp = context.applicationContext.getSharedPreferences("relay", Context.MODE_PRIVATE)

    var address: String
        get() = sp.getString("address", "") ?: ""
        set(v) = sp.edit().putString("address", v.trim()).apply()

    var token: String
        get() = sp.getString("token", "") ?: ""
        set(v) = sp.edit().putString("token", v.trim()).apply()

    var enabled: Boolean
        get() = sp.getBoolean("enabled", false)
        set(v) = sp.edit().putBoolean("enabled", v).apply()
}
